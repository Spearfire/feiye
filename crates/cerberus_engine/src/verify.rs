use crate::changes::{self, Lock, Policy, Severity};
use crate::cms::{Message, Problem, DATA};
use crate::fields;
use crate::identity::{display_name, email, iso, now};
use crate::keys::{self, Hash, KeyKind, Padding};
use crate::lasting::{Proofs, Standing};
use crate::timestamp;
use crate::trust::{self, assess, ChainEntry, Trust, TrustStore};
use serde::Serialize;
use core_engine::{Error, Rect, Result};
use atlas_engine::lopdf::{Dictionary, Document, Object};
use atlas_engine::{load, structure as st, text};
use x509_cert::der::Decode;
use x509_cert::Certificate;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Valid,
    Unknown,
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeSource {
    Timestamp,
    Claimed,
}

#[derive(Debug, Clone, Serialize)]
pub struct Signature {
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect: Option<Rect>,
    pub signer: String,
    pub issuer: String,
    pub email: String,
    pub time: String,
    pub time_source: TimeSource,
    pub reason: String,
    pub location: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certified: Option<u8>,
    pub status: Status,
    pub trust: Trust,
    pub covers_whole_file: bool,
    /// Whether the document itself has what shows that the signature was good.
    pub lasting: bool,
    pub changes: Vec<String>,
    pub message: String,
    pub algorithm: String,
    pub chain: Vec<ChainEntry>,
}

pub fn list(bytes: &[u8], password: Option<&str>, store: &dyn TrustStore) -> Result<Vec<Signature>> {
    let doc = load(bytes, password).map_err(Error::pdf)?;
    let blank = Dictionary::new();
    let mut found: Vec<(i64, &Dictionary, &Object, Signature)> = vec![];
    for (name, f) in fields::all(&doc) {
        if f.kind != "Sig" {
            continue;
        }
        let Some(v) = doc.get_dictionary(f.id).ok().and_then(|d| d.get(b"V").ok()) else { continue };
        let sig = st::as_dict(st::resolve(&doc, v)).unwrap_or(&blank);
        let field = name.trim_end_matches('\u{200B}').to_string();
        let place = fields::place(&doc, f.widget());
        let text = |k| st::text(&doc, sig, k).unwrap_or_default();
        let s = Signature {
            field,
            page: place.map(|p| p.0),
            rect: place.map(|p| p.1),
            signer: text("Name"),
            issuer: String::new(),
            email: String::new(),
            time: st::text(&doc, sig, "M").map(|m| text::date_to_iso(&m)).unwrap_or_default(),
            time_source: TimeSource::Claimed,
            reason: text("Reason"),
            location: text("Location"),
            certified: None,
            status: Status::Invalid,
            trust: Trust::Untrusted,
            covers_whole_file: false,
            lasting: false,
            changes: vec![],
            message: String::new(),
            algorithm: String::new(),
            chain: vec![],
        };
        let order = numbers(&doc, sig).map_or(i64::MAX, |r| r[2]);
        found.push((order, sig, v, s));
    }
    found.sort_by_key(|f| f.0);
    let proofs = Proofs::read(&doc);
    // The latest comes first: a timestamp shows that everything before it already existed.
    let mut existed: Option<i64> = None;
    for (_, sig, v, s) in found.iter_mut().rev() {
        match check(bytes, password, &doc, sig, v, store, &proofs, existed, s) {
            Ok(Some(t)) => existed = Some(existed.map_or(t, |e| e.min(t))),
            Ok(None) => {}
            Err(p) => {
                (s.status, s.message) = match p {
                    Problem::Broken(m) => (Status::Invalid, m.to_string()),
                    Problem::Unsupported(m) => (Status::Unknown, m.to_string()),
                }
            }
        }
    }
    Ok(found.into_iter().map(|f| f.3).collect())
}

/// Somebody whose certificate a signature in the document depends on, and when it had to be good.
pub struct Party {
    pub certificate: Certificate,
    pub others: Vec<Certificate>,
    pub at: i64,
}

pub fn parties(bytes: &[u8], password: Option<&str>, store: &dyn TrustStore, now: i64) -> Result<Vec<Party>> {
    let doc = load(bytes, password).map_err(Error::pdf)?;
    let mut out = vec![];
    for (name, f) in fields::all(&doc) {
        let Some(sig) = fields::signature(&doc, &f) else { continue };
        let signed = covered(bytes, &doc, sig).and_then(|(a, b, _)| open_signature(sig, &doc, a, b)).map_err(|p| {
            let (Problem::Broken(m) | Problem::Unsupported(m)) = p;
            Error::Signature(format!("The signature {name} cannot be kept. {m}"))
        })?;
        let mut at = now;
        if let Some(Ok(t)) = signed.timestamp {
            let authority = &t.certificates[t.signer];
            if assess(store, authority, &t.certificates, t.time) == Trust::Trusted {
                at = t.time;
            }
            if !signed.is_timestamp {
                out.push(Party { certificate: authority.clone(), others: t.certificates, at });
            }
        }
        out.push(Party { certificate: signed.certificate, others: signed.others, at });
    }
    Ok(out)
}

fn numbers(doc: &Document, sig: &Dictionary) -> Option<[i64; 4]> {
    let a = st::array(doc, sig, "ByteRange")?;
    let v: Vec<i64> = a.iter().map(|o| o.as_i64().ok()).collect::<Option<_>>()?;
    v.try_into().ok()
}

fn covered<'a>(bytes: &'a [u8], doc: &Document, sig: &Dictionary) -> std::result::Result<(&'a [u8], &'a [u8], usize), Problem> {
    const RANGE: Problem = Problem::Broken("The signature does not say correctly which part of the file it covers.");
    let r = numbers(doc, sig).ok_or(RANGE)?;
    let [from, first, second, rest] = r.map(|n| usize::try_from(n).unwrap_or(usize::MAX));
    let end = second.checked_add(rest).filter(|e| *e <= bytes.len()).ok_or(RANGE)?;
    if from != 0 || first == 0 || rest == 0 || second <= first {
        return Err(RANGE);
    }
    let hole = bytes[first..second].strip_prefix(b"<").and_then(|h| h.strip_suffix(b">")).ok_or(RANGE)?;
    let digits: Vec<u8> = hole.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut decoded = Vec::with_capacity(digits.len() / 2);
    for p in digits.chunks(2) {
        let d = |i: usize| p.get(i).map_or(Some(0), |b| (*b as char).to_digit(16));
        decoded.push((d(0).ok_or(RANGE)? * 16 + d(1).ok_or(RANGE)?) as u8);
    }
    let contents = st::get(doc, sig, "Contents").and_then(|o| o.as_str().ok()).filter(|c| !c.is_empty());
    if contents != Some(&decoded[..]) {
        return Err(RANGE);
    }
    if !bytes[..end].trim_ascii_end().ends_with(b"%%EOF") {
        return Err(RANGE);
    }
    Ok((&bytes[..first], &bytes[second..end], end))
}

struct Signed {
    certificate: Certificate,
    others: Vec<Certificate>,
    hash: Hash,
    timestamp: Option<std::result::Result<timestamp::Timestamp, Problem>>,
    is_timestamp: bool,
}

fn open_signature(sig: &Dictionary, doc: &Document, a: &[u8], b: &[u8]) -> std::result::Result<Signed, Problem> {
    let contents = st::get(doc, sig, "Contents").and_then(|o| o.as_str().ok()).unwrap_or_default();
    let digest = |h: Hash| h.digest(&[a, b]);
    let split = |mut c: Vec<Certificate>, i: usize| (c.remove(i), c);
    match st::name(doc, sig, "SubFilter").as_deref() {
        Some("ETSI.CAdES.detached" | "adbe.pkcs7.detached") => {
            let m = Message::parse(contents)?;
            if m.content_type != DATA {
                return Err(Problem::Broken("The signature data is of the wrong kind."));
            }
            let v = m.verify(digest)?;
            let timestamp = m.timestamp.as_ref().map(|t| timestamp::verify(t, |h| h.digest(&[&m.signature])));
            let (certificate, others) = split(m.certificates, v.signer);
            Ok(Signed { certificate, others, hash: v.hash, timestamp, is_timestamp: false })
        }
        Some("adbe.pkcs7.sha1") => {
            let m = Message::parse(contents)?;
            let content = m.content.clone().unwrap_or_default();
            if content != digest(Hash::Sha1) {
                return Err(Problem::Broken("The document was changed after it was signed."));
            }
            let v = m.verify(|h| h.digest(&[&content]))?;
            let (certificate, others) = split(m.certificates, v.signer);
            Ok(Signed { certificate, others, hash: Hash::Sha1, timestamp: None, is_timestamp: false })
        }
        Some("adbe.x509.rsa_sha1") => {
            let damaged = Problem::Broken("The signature data is damaged.");
            let (der, _) = crate::asn1::normalise(contents).map_err(|_| damaged.clone())?;
            let value = crate::asn1::Reader(&der).expect(crate::asn1::OCTETS).map_err(|_| damaged.clone())?.body;
            let raw: Vec<&[u8]> = match st::get(doc, sig, "Cert") {
                Some(Object::Array(l)) => l.iter().filter_map(|o| st::resolve(doc, o).as_str().ok()).collect(),
                Some(o) => o.as_str().into_iter().collect(),
                None => vec![],
            };
            let certs: Vec<Certificate> = raw.iter().filter_map(|c| Certificate::from_der(c).ok()).collect();
            if certs.is_empty() {
                return Err(Problem::Broken("The signature does not include the signer's certificate."));
            }
            match keys::verify(&certs[0], Padding::Pkcs1, Hash::Sha1, &digest(Hash::Sha1), value) {
                Ok(true) => {}
                Ok(false) => return Err(Problem::Broken("The document was changed after it was signed.")),
                Err(_) => return Err(Problem::Unsupported("The signature uses an algorithm that Feiye cannot check.")),
            }
            let (certificate, others) = split(certs, 0);
            Ok(Signed { certificate, others, hash: Hash::Sha1, timestamp: None, is_timestamp: false })
        }
        Some("ETSI.RFC3161") => {
            let t = timestamp::verify(contents, digest)?;
            let (certificate, others) = split(t.certificates.clone(), t.signer);
            Ok(Signed { certificate, others, hash: t.hash, timestamp: Some(Ok(t)), is_timestamp: true })
        }
        Some(_) => Err(Problem::Unsupported("This kind of signature is not supported.")),
        None => Err(Problem::Broken("The signature does not say how it was made.")),
    }
}

#[allow(clippy::too_many_arguments)]
fn check(
    bytes: &[u8],
    password: Option<&str>,
    doc: &Document,
    sig: &Dictionary,
    value: &Object,
    store: &dyn TrustStore,
    proofs: &Proofs,
    existed: Option<i64>,
    s: &mut Signature,
) -> std::result::Result<Option<i64>, Problem> {
    let (a, b, end) = covered(bytes, doc, sig)?;
    s.covers_whole_file = bytes[end..].iter().all(|b| b.is_ascii_whitespace());
    let signed = open_signature(sig, doc, a, b)?;

    let revision = load(&bytes[..end], password)
        .map_err(|_| Problem::Broken("The signed version of the document cannot be read."))?;
    let original = match value {
        Object::Reference(id) => revision.get_dictionary(*id).ok(),
        o => o.as_dict().ok(),
    };
    let Some(original) = original.filter(|o| crate::protect::same_dict(o, sig, &[])) else {
        return Err(Problem::Broken("The signature details were changed after signing."));
    };
    s.certified = st::certifies(&revision, original);

    let cert = &signed.certificate;
    let t = cert.tbs_certificate();
    s.signer = display_name(t.subject());
    s.issuer = display_name(t.issuer());
    s.email = email(cert);
    s.chain = trust::chain(cert, &signed.others);
    let kind = match KeyKind::of(cert) {
        Some(KeyKind::Rsa) => "RSA",
        Some(KeyKind::P256) => "ECDSA P-256",
        Some(KeyKind::P384) => "ECDSA P-384",
        None => "Unknown",
    };
    s.algorithm = format!("{kind}, {}", signed.hash.name());

    let mut notes: Vec<&str> = vec![];
    let mut proven = existed;
    match &signed.timestamp {
        Some(Ok(ts)) => {
            if assess(store, &ts.certificates[ts.signer], &ts.certificates, ts.time) == Trust::Trusted {
                s.time = iso(ts.time);
                s.time_source = TimeSource::Timestamp;
                proven = Some(ts.time);
            } else {
                if s.time.is_empty() {
                    s.time = iso(ts.time);
                }
                notes.push("The timestamp authority is not known to this computer.");
            }
        }
        Some(Err(Problem::Broken(_))) => {
            return Err(Problem::Broken("The timestamp of this signature is not valid."));
        }
        Some(Err(Problem::Unsupported(m))) => notes.push(m),
        None => {}
    }
    let at = proven.unwrap_or_else(now);
    s.trust = assess(store, cert, &signed.others, at);
    match proofs.judge(cert, &signed.others, store, at) {
        Standing::Revoked if s.trust == Trust::Trusted => s.trust = Trust::Revoked,
        Standing::Good => s.lasting = s.trust == Trust::Trusted && proven.is_some(),
        _ => {}
    }

    let mut worst = Severity::Allowed;
    if !s.covers_whole_file {
        for (severity, text) in changes::compare(&revision, doc, &policy(&revision, original)) {
            worst = worst.max(severity);
            s.changes.push(text);
        }
    }

    let who = if signed.is_timestamp { "The document timestamp" } else { "The signature" };
    let (status, main) = match (worst, s.trust) {
        (Severity::Forbidden, _) => (Status::Invalid, "The document was changed after signing in a way the signature does not allow.".into()),
        (_, Trust::Revoked) => (Status::Invalid, "The signer's certificate has been revoked.".into()),
        (Severity::Questionable, _) => (Status::Unknown, "The signed version is intact, but the document was changed afterwards.".into()),
        (_, Trust::Expired) => (Status::Unknown, "The document is intact, but the signer's certificate is outside its validity period.".into()),
        (_, Trust::SelfSigned) => (
            Status::Unknown,
            "The document is intact. The signer vouches for their own identity, so confirm it with them.".into(),
        ),
        (_, Trust::Untrusted) => (Status::Unknown, "The document is intact, but the signer's identity could not be confirmed.".into()),
        (_, Trust::Trusted) if signed.hash == Hash::Sha1 => (Status::Unknown, "The document appears intact.".to_string()),
        (_, Trust::Trusted) => (Status::Valid, format!("{who} is valid and the signer's identity is confirmed.")),
    };
    if signed.hash == Hash::Sha1 {
        notes.push("It uses SHA-1, an outdated algorithm that can be forged.");
    }
    s.status = status;
    s.message = std::iter::once(main.as_str()).chain(notes).collect::<Vec<_>>().join(" ");
    let proves = signed.is_timestamp && s.time_source == TimeSource::Timestamp && worst < Severity::Forbidden;
    Ok(proven.filter(|_| proves))
}

fn policy(doc: &Document, sig: &Dictionary) -> Policy {
    let mut p = Policy { level: [st::certified_level(doc), st::certifies(doc, sig)].into_iter().flatten().min(), locks: vec![] };
    for r in st::signature_references(doc, sig, "FieldMDP") {
        let Some(t) = st::dict(doc, r, "TransformParams") else {
            p.locks.push(Lock::All);
            continue;
        };
        let names = || -> Vec<String> {
            st::array(doc, t, "Fields").into_iter().flatten().filter_map(|o| text::of(st::resolve(doc, o))).collect()
        };
        p.locks.push(match st::name(doc, t, "Action").as_deref() {
            Some("Include") => Lock::Include(names()),
            Some("Exclude") => Lock::Exclude(names()),
            _ => Lock::All,
        });
        if let Some(l) = st::int(doc, t, "P").filter(|l| (1..=3).contains(l)) {
            p.level = Some(p.level.map_or(l as u8, |x| x.min(l as u8)));
        }
    }
    p
}
