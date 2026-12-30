use super::*;
use crate::asn1::{integer, set, SET};
use crate::identity::Signer;
use crate::keys::KeyKind;
use crate::trust::{NoStore, Trust, TrustStore};
use crate::{Options, Status, Wrapping};
use p256::ecdsa::signature::hazmat::PrehashSigner;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use x509_cert::der::Encode;
use zeroize::Zeroizing;

const DAY: i64 = 86_400;

#[derive(Clone)]
struct Holder {
    key: p256::ecdsa::SigningKey,
    certificate: Certificate,
    chain: Vec<Certificate>,
}

fn seal(key: &p256::ecdsa::SigningKey, body: &[u8], extra: &[u8]) -> Vec<u8> {
    let s: p256::ecdsa::Signature = key.sign_prehash(&Hash::Sha256.digest(&[body])).unwrap();
    tlv(SEQUENCE, &[body, &KeyKind::P256.identifier(), &tlv(BITS, &[&[0], s.to_der().as_bytes()]), extra])
}

impl Signer for Holder {
    fn certificate(&self) -> &Certificate {
        &self.certificate
    }
    fn chain(&self) -> &[Certificate] {
        &self.chain
    }
    fn sign_digest(&self, digest: &[u8]) -> Result<Vec<u8>> {
        let s: p256::ecdsa::Signature = self.key.sign_prehash(digest).unwrap();
        Ok(s.to_der().as_bytes().to_vec())
    }
    fn unwrap_key(&self, _: &[u8], _: Wrapping) -> Result<Zeroizing<Vec<u8>>> {
        unreachable!()
    }
}

fn oid(s: &str) -> Vec<u8> {
    asn1::oid(&Oid::new_unwrap(s))
}
fn when(t: i64) -> Vec<u8> {
    let t = chrono::DateTime::from_timestamp(t, 0).unwrap().format("%Y%m%d%H%M%SZ").to_string();
    tlv(0x18, &[t.as_bytes()])
}
fn short(t: i64) -> Vec<u8> {
    let t = chrono::DateTime::from_timestamp(t, 0).unwrap().format("%y%m%d%H%M%SZ").to_string();
    tlv(0x17, &[t.as_bytes()])
}
fn name(n: &str) -> Vec<u8> {
    tlv(SEQUENCE, &[&tlv(SET, &[&tlv(SEQUENCE, &[&oid("2.5.4.3"), &tlv(0x0C, &[n.as_bytes()])])])])
}
fn extension(id: &str, critical: bool, value: &[u8]) -> Vec<u8> {
    let critical: &[u8] = if critical { &[1, 1, 0xFF] } else { &[] };
    tlv(SEQUENCE, &[&oid(id), critical, &tlv(OCTETS, &[value])])
}
fn web(url: &str) -> Vec<u8> {
    tlv(0x86, &[url.as_bytes()])
}

/// Makes a certificate, signed by itself when nobody issues it.
fn issue(serial: u32, who: &str, issuer: Option<&Holder>, from: i64, to: i64, extensions: &[Vec<u8>]) -> Holder {
    let key = p256::ecdsa::SigningKey::from_bytes(&crate::random::<32>().into()).unwrap();
    let point = key.verifying_key().to_sec1_point(false);
    let public = tlv(
        SEQUENCE,
        &[&tlv(SEQUENCE, &[&oid("1.2.840.10045.2.1"), &oid("1.2.840.10045.3.1.7")]), &tlv(BITS, &[&[0], point.as_bytes()])],
    );
    let issuer_name = issuer.map_or_else(|| name(who), |i| i.certificate.tbs_certificate().subject().to_der().unwrap());
    let list: Vec<&[u8]> = extensions.iter().map(Vec::as_slice).collect();
    let body = tlv(
        SEQUENCE,
        &[
            &tlv(context(0), &[&integer(2)]),
            &integer(serial),
            &KeyKind::P256.identifier(),
            &issuer_name,
            &tlv(SEQUENCE, &[&short(from), &short(to)]),
            &name(who),
            &public,
            &tlv(context(3), &[&tlv(SEQUENCE, &list)]),
        ],
    );
    let der = seal(issuer.map_or(&key, |i| &i.key), &body, &[]);
    let chain = issuer.map(|i| std::iter::once(i.certificate.clone()).chain(i.chain.clone()).collect()).unwrap_or_default();
    Holder { key, certificate: Certificate::from_der(&der).unwrap(), chain }
}

fn token(authority: &Holder, query: &[u8], time: i64) -> Vec<u8> {
    let mut q = Reader(query).expect(SEQUENCE).unwrap().children();
    q.any().unwrap();
    let (imprint, nonce) = (q.any().unwrap().raw, q.any().unwrap().raw);
    let info = tlv(SEQUENCE, &[&integer(1), &oid("1.2.3"), imprint, &integer(1), &when(time), nonce]);
    let kind = oid("1.2.840.113549.1.9.16.1.4");
    let attribute = |o: &str, v: &[u8]| tlv(SEQUENCE, &[&oid(o), &tlv(SET, &[v])]);
    let attributes = vec![
        attribute("1.2.840.113549.1.9.3", &kind),
        attribute("1.2.840.113549.1.9.4", &tlv(OCTETS, &[&Hash::Sha256.digest(&[&info])])),
    ];
    let signature = authority.sign_digest(&Hash::Sha256.digest(&[&set(SET, attributes.clone())])).unwrap();
    let hash = Hash::Sha256.identifier();
    let signer = tlv(
        SEQUENCE,
        &[
            &integer(1),
            &cms::serial_of(&authority.certificate).unwrap(),
            &hash,
            &set(context(0), attributes),
            &KeyKind::P256.identifier(),
            &tlv(OCTETS, &[&signature]),
        ],
    );
    let signed = tlv(
        SEQUENCE,
        &[
            &integer(3),
            &tlv(SET, &[&hash]),
            &tlv(SEQUENCE, &[&kind, &tlv(context(0), &[&tlv(OCTETS, &[&info])])]),
            &tlv(context(0), &[&authority.certificate.to_der().unwrap()]),
            &tlv(SET, &[&signer]),
        ],
    );
    let token = tlv(SEQUENCE, &[&oid("1.2.840.113549.1.7.2"), &tlv(context(0), &[&signed])]);
    tlv(SEQUENCE, &[&tlv(SEQUENCE, &[&integer(0)]), &token])
}

fn answer(by: &Holder, query: &[u8], revoked: Option<i64>, helper: bool) -> Vec<u8> {
    let mut r = Reader(query).expect(SEQUENCE).unwrap();
    for _ in 0..3 {
        r = r.children().expect(SEQUENCE).unwrap();
    }
    let id = r.children().any().unwrap().raw;
    let status = revoked.map_or(vec![0x80, 0], |t| tlv(context(1), &[&when(t)]));
    let one = tlv(SEQUENCE, &[id, &status, &when(now() - 60), &tlv(context(0), &[&when(now() + DAY)])]);
    let who = tlv(context(1), &[&by.certificate.tbs_certificate().subject().to_der().unwrap()]);
    let body = tlv(SEQUENCE, &[&who, &when(now() - 60), &tlv(SEQUENCE, &[&one])]);
    let mine = tlv(context(0), &[&tlv(SEQUENCE, &[&by.certificate.to_der().unwrap()])]);
    let basic = seal(&by.key, &body, if helper { &mine } else { &[] });
    let inner = tlv(SEQUENCE, &[&asn1::oid(&BASIC_ANSWER), &tlv(OCTETS, &[&basic])]);
    tlv(SEQUENCE, &[&[ENUMERATED, 1, 0], &tlv(context(0), &[&inner])])
}

fn revocation_list(by: &Holder, entries: &[(u32, i64)], scope: Option<&str>) -> Vec<u8> {
    let list: Vec<Vec<u8>> = entries.iter().map(|(n, t)| tlv(SEQUENCE, &[&integer(*n), &short(*t)])).collect();
    let list = if list.is_empty() { vec![] } else { tlv(SEQUENCE, &list.iter().map(Vec::as_slice).collect::<Vec<_>>()) };
    let scope = scope.map_or(vec![], |url| {
        let point = tlv(SEQUENCE, &[&tlv(context(0), &[&tlv(context(0), &[&web(url)])])]);
        tlv(context(0), &[&tlv(SEQUENCE, &[&extension("2.5.29.28", true, &point)])])
    });
    let who = by.certificate.tbs_certificate().subject().to_der().unwrap();
    let kind = KeyKind::P256.identifier();
    seal(&by.key, &tlv(SEQUENCE, &[&integer(1), &kind, &who, &short(now() - 60), &short(now() + DAY), &list, &scope]), &[])
}

struct World {
    base: String,
    root: Holder,
    middle: Holder,
    ada: Holder,
    revoked: Arc<Mutex<Option<i64>>>,
}

/// An issuer with its own web server that answers about certificates and gives timestamps.
fn world() -> World {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let (from, to) = (now() - 100 * DAY, now() + 900 * DAY);
    let ca = || vec![extension("2.5.29.19", true, &tlv(SEQUENCE, &[&[1, 1, 0xFF]]))];
    let root = issue(1, "Test Root", None, from, to, &ca());
    let points = |url: &str| {
        let full = tlv(context(0), &[&tlv(context(0), &[&web(url)])]);
        extension("2.5.29.31", false, &tlv(SEQUENCE, &[&tlv(SEQUENCE, &[&full])]))
    };
    let access = |list: &[(&str, &str)]| {
        let all: Vec<Vec<u8>> = list.iter().map(|(o, p)| tlv(SEQUENCE, &[&oid(o), &web(&format!("{base}/{p}"))])).collect();
        extension("1.3.6.1.5.5.7.1.1", false, &tlv(SEQUENCE, &all.iter().map(Vec::as_slice).collect::<Vec<_>>()))
    };
    let purpose = |o: &str| extension("2.5.29.37", true, &tlv(SEQUENCE, &[&oid(o)]));
    let issuers = "1.3.6.1.5.5.7.48.2";
    let mut extensions = ca();
    extensions.extend([points(&format!("{base}/root.crl")), access(&[(issuers, "root.cer")])]);
    let middle = issue(2, "Test Middle", Some(&root), from, to, &extensions);
    let ada = issue(3, "Ada", Some(&middle), from, to, &[access(&[("1.3.6.1.5.5.7.48.1", "ask")])]);
    let helper = issue(4, "Answers", Some(&middle), from, to, &[purpose("1.3.6.1.5.5.7.3.9")]);
    let clock = issue(5, "Clock", Some(&root), from, to, &[purpose("1.3.6.1.5.5.7.3.8"), points(&format!("{base}/clock.crl")), access(&[(issuers, "root.cer")])]);

    let revoked = Arc::new(Mutex::new(None));
    let (r, state, own) = (root.clone(), revoked.clone(), base.clone());
    std::thread::spawn(move || {
        for s in server.incoming() {
            let mut s = s.unwrap();
            let (mut got, mut chunk) = (vec![], [0; 4096]);
            let (path, body) = loop {
                let n = s.read(&mut chunk).unwrap();
                got.extend_from_slice(&chunk[..n]);
                let Some(head) = got.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let text = String::from_utf8_lossy(&got[..head]).to_ascii_lowercase();
                let length = text.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |l| l.trim().parse().unwrap());
                if got.len() >= head + 4 + length {
                    break (text.split(' ').nth(1).unwrap().to_string(), got[head + 4..].to_vec());
                }
            };
            let reply = match path.as_str() {
                "/root.cer" => r.certificate.to_der().unwrap(),
                "/root.crl" => revocation_list(&r, &[(77, now() - DAY)], None),
                "/clock.crl" => revocation_list(&r, &[], Some(&format!("{own}/clock.crl"))),
                "/ask" => answer(&helper, &body, *state.lock().unwrap(), true),
                "/time" => token(&clock, &body, now()),
                _ => vec![],
            };
            write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reply.len()).unwrap();
            s.write_all(&reply).unwrap();
        }
    });
    World { base, root, middle, ada, revoked }
}

/// Trusts everything below one root, like Windows does with the roots it has.
struct Roots(Certificate);
impl TrustStore for Roots {
    fn evaluate(&self, c: &Certificate, others: &[Certificate], _: i64) -> Option<Trust> {
        let below = |c: &Certificate| issued_by(c, &self.0);
        (below(c) || others.iter().any(|o| issued_by(c, o) && below(o))).then_some(Trust::Trusted)
    }
}

fn report() -> WorkingDoc {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/report.pdf");
    WorkingDoc::open(std::fs::read(path).unwrap(), None).unwrap()
}

#[test]
fn a_signature_carries_what_is_needed_to_check_it_later() {
    let w = world();
    // The certificate of the root is missing from the file, so it has to be fetched.
    let ada = Holder { chain: vec![w.middle.certificate.clone()], ..w.ada.clone() };
    let store = Roots(w.root.certificate.clone());
    let url = format!("{}/time", w.base);
    let signed = crate::sign(&mut report(), &ada, &Options { timestamp_url: Some(url.clone()), ..Default::default() }).unwrap();
    let before = verify::list(&signed, None, &store).unwrap();
    assert_eq!((before[0].status, before[0].lasting), (Status::Valid, false), "{}", before[0].message);

    let mut doc = WorkingDoc::open(signed.clone(), None).unwrap();
    let kept = preserve(&mut doc, &url, &store).unwrap();
    if let Ok(dir) = std::env::var("KEEP_OUTPUT") {
        std::fs::write(format!("{dir}/lasting.pdf"), &kept).unwrap();
    }
    assert!(kept.starts_with(&signed));
    let after = verify::list(&kept, None, &store).unwrap();
    let seen: Vec<_> = after.iter().map(|s| (s.field.as_str(), s.status, s.lasting)).collect();
    assert_eq!(seen, [("Signature1", Status::Valid, true), ("Timestamp1", Status::Valid, true)], "{}", after[0].message);
    assert!(after[0].changes.iter().all(|c| c.contains("Timestamp1")), "{:?}", after[0].changes);
    assert_eq!(verify::list(&kept, None, &NoStore).unwrap()[0].status, Status::Unknown);

    // Again, years later: what is there already is not fetched twice.
    let mut doc = WorkingDoc::open(kept.clone(), None).unwrap();
    let again = preserve(&mut doc, &url, &store).unwrap();
    assert!(again.starts_with(&kept) && again.len() - kept.len() < 60_000);
    assert!(verify::list(&again, None, &store).unwrap().iter().all(|s| s.status == Status::Valid && s.lasting));
}

#[test]
fn a_revoked_certificate_counts_from_the_day_it_was_revoked() {
    let w = world();
    let store = Roots(w.root.certificate.clone());
    let url = format!("{}/time", w.base);
    let signed = crate::sign(&mut report(), &w.ada, &Options::default()).unwrap();
    *w.revoked.lock().unwrap() = Some(now() - DAY);
    let e = preserve(&mut WorkingDoc::open(signed, None).unwrap(), &url, &store).unwrap_err();
    assert!(e.to_string().contains("\"Ada\" was revoked"), "{e}");

    let (cert, issuer) = (&w.ada.certificate, &w.middle.certificate);
    let list = revocation_list(&w.middle, &[(9, now() - 9 * DAY), (3, now() - DAY)], None);
    let p = Proofs { lists: vec![list], ..Default::default() };
    assert_eq!(p.standing(cert, issuer, now() - 2 * DAY), Standing::Good, "it was still good then");
    assert_eq!(p.standing(cert, issuer, now()), Standing::Revoked);
    assert_eq!(p.standing(cert, issuer, now() + 2 * DAY), Standing::Revoked);
}

#[test]
fn proofs_that_prove_nothing_are_ignored() {
    let w = world();
    let (cert, issuer) = (&w.ada.certificate, &w.middle.certificate);
    let judge = |lists: Vec<Vec<u8>>, answers: Vec<Vec<u8>>| Proofs { lists, answers, ..Default::default() }.standing(cert, issuer, now());
    let ask = question(cert, issuer).unwrap();
    assert_eq!(judge(vec![], vec![answer(&w.middle, &ask, None, false)]), Standing::Good);
    let good = revocation_list(&w.middle, &[], None);
    assert_eq!(judge(vec![good.clone()], vec![]), Standing::Good);

    let impostor = issue(2, "Test Middle", None, now() - DAY, now() + DAY, &[]);
    let mut changed = good.clone();
    let at = changed.len() / 3;
    changed[at] ^= 1;
    let lists = [
        ("made by somebody else", revocation_list(&impostor, &[], None)),
        ("changed", changed),
        ("about other certificates", revocation_list(&w.middle, &[], Some("http://example.com/other.crl"))),
        ("cut off", good[..good.len() - 4].to_vec()),
        ("nothing", vec![]),
    ];
    for (what, list) in lists {
        assert_eq!(judge(vec![list], vec![]), Standing::Unknown, "{what}");
    }
    // Ada's own certificate comes from the same issuer, but may not answer for it.
    let other = question(&w.middle.certificate, &w.root.certificate).unwrap();
    for (what, a) in [
        ("made by somebody else", answer(&impostor, &ask, None, true)),
        ("not allowed to answer", answer(&w.ada, &ask, None, true)),
        ("about another certificate", answer(&w.middle, &other, None, false)),
    ] {
        assert_eq!(judge(vec![], vec![a]), Standing::Unknown, "{what}");
    }
    assert_eq!(judge(vec![good], vec![]), Standing::Good);
    let stale = Proofs { lists: vec![revocation_list(&w.middle, &[], None)], ..Default::default() };
    assert_eq!(stale.standing(cert, issuer, now() + 2 * DAY), Standing::Unknown, "it ran out before then");
}
