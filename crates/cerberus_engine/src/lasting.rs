//! Keeps with a document what shows that its signatures were good, for when their issuers no longer say so.

use crate::asn1::{self, context, tlv, Reader, Tlv, INTEGER, OCTETS, SEQUENCE};
use crate::identity::{display_name, now};
use crate::keys::{self, issued_by, Hash};
use crate::trust::TrustStore;
use crate::{cms, sign, timestamp, verify};
use atlas_engine::lopdf::{dictionary, Dictionary, Document, Object, Stream};
use atlas_engine::{structure as st, Tx, WorkingDoc};
use core_engine::{Error, Result};
use x509_cert::der::asn1::ObjectIdentifier as Oid;
use x509_cert::der::Decode;
use x509_cert::ext::pkix::crl::dp::IssuingDistributionPoint;
use x509_cert::ext::pkix::name::{DistributionPointName, GeneralName};
use x509_cert::ext::pkix::{AuthorityInfoAccessSyntax, CrlDistributionPoints, ExtendedKeyUsage};
use x509_cert::ext::Extensions;
use x509_cert::time::Time;
use x509_cert::Certificate;

const BASIC_ANSWER: Oid = Oid::new_unwrap("1.3.6.1.5.5.7.48.1.1");
const ASK: Oid = Oid::new_unwrap("1.3.6.1.5.5.7.48.1");
const ISSUERS: Oid = Oid::new_unwrap("1.3.6.1.5.5.7.48.2");
const ANSWERS: Oid = Oid::new_unwrap("1.3.6.1.5.5.7.3.9");
const LIST_SCOPE: Oid = Oid::new_unwrap("2.5.29.28");
const BITS: u8 = 0x03;
const ENUMERATED: u8 = 0x0A;
const LONGEST_PATH: usize = 10;
const MAX_LIST: u64 = 32 << 20;

/// The certificates, revocation lists and answers that a document carries.
#[derive(Default)]
pub struct Proofs {
    certificates: Vec<Certificate>,
    lists: Vec<Vec<u8>>,
    answers: Vec<Vec<u8>>,
}

struct Says {
    revoked: Option<i64>,
    until: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Good,
    Revoked,
    Unknown,
}

impl Proofs {
    pub fn read(doc: &Document) -> Proofs {
        let Some(dss) = doc.catalog().ok().and_then(|c| st::dict(doc, c, "DSS")) else { return Proofs::default() };
        let all = |key| -> Vec<Vec<u8>> {
            let list = st::array(doc, dss, key).into_iter().flatten();
            list.filter_map(|o| st::resolve(doc, o).as_stream().ok()).map(|s| s.get_plain_content().unwrap_or_default()).collect()
        };
        Proofs {
            certificates: all("Certs").iter().filter_map(|c| Certificate::from_der(c).ok()).collect(),
            lists: all("CRLs"),
            answers: all("OCSPs"),
        }
    }

    fn write(&self, tx: &mut Tx) -> Result<()> {
        let catalog = tx.catalog_id()?;
        let dss = tx.child(catalog, "DSS", Dictionary::new())?;
        let certificates = self.certificates.iter().map(asn1::encode).collect::<Result<Vec<_>>>()?;
        for (key, new) in [("Certs", &certificates), ("CRLs", &self.lists), ("OCSPs", &self.answers)] {
            if new.is_empty() {
                continue;
            }
            let mut list = st::array(tx, tx.get_dictionary(dss).map_err(Error::pdf)?, key).cloned().unwrap_or_default();
            for bytes in new {
                list.push(Object::Reference(tx.add(Stream::new(dictionary! {}, bytes.clone()))));
            }
            tx.dict_mut(dss)?.set(key, list);
        }
        Ok(())
    }

    fn standing(&self, cert: &Certificate, issuer: &Certificate, at: i64) -> Standing {
        let lists = self.lists.iter().filter_map(|l| list_says(l, cert, issuer));
        let answers = self.answers.iter().filter_map(|a| answer_says(a, cert, issuer));
        let mut best = Standing::Unknown;
        for s in lists.chain(answers) {
            if s.revoked.is_some_and(|t| t <= at) {
                return Standing::Revoked;
            }
            if s.until.is_none_or(|u| u >= at) {
                best = Standing::Good;
            }
        }
        best
    }

    /// What the document itself knows about a certificate and everybody above it.
    pub fn judge(&self, cert: &Certificate, others: &[Certificate], store: &dyn TrustStore, at: i64) -> Standing {
        let mut worst = Standing::Good;
        let mut last = cert.clone();
        for _ in 0..LONGEST_PATH {
            if issued_by(&last, &last) {
                return worst;
            }
            let near = others.iter().chain(&self.certificates).find(|c| issued_by(&last, c)).cloned();
            let Some(issuer) = near.or_else(|| store.issuer(&last)) else { return Standing::Unknown };
            match self.standing(&last, &issuer, at) {
                Standing::Revoked => return Standing::Revoked,
                Standing::Unknown => worst = Standing::Unknown,
                Standing::Good => {}
            }
            last = issuer;
        }
        Standing::Unknown
    }
}

fn time(t: &Tlv) -> Option<i64> {
    Some(Time::from_der(t.raw).ok()?.to_unix_duration().as_secs() as i64)
}

/// Lists and answers are both a body, an algorithm and a signature over the body.
fn signed_by(raw: &[u8], issuer: &Certificate) -> bool {
    let check = || -> Option<bool> {
        let mut r = Reader(raw).expect(SEQUENCE).ok()?.children();
        let body = r.expect(SEQUENCE).ok()?.raw;
        let (padding, hash) = keys::scheme(&r.expect(SEQUENCE).ok()?)?;
        let hash = hash.filter(|h| *h != Hash::Sha1)?;
        let signature = r.expect(BITS).ok()?.body.strip_prefix(&[0])?;
        keys::verify(issuer, padding, hash, &hash.digest(&[body]), signature).ok()
    };
    check().unwrap_or(false)
}

fn serial_matches(t: &Tlv, cert: &Certificate) -> bool {
    let ours = Tlv { tag: INTEGER, raw: &[], body: cert.tbs_certificate().serial_number().as_bytes() };
    t.tag == INTEGER && t.magnitude() == ours.magnitude()
}

fn list_says(raw: &[u8], cert: &Certificate, issuer: &Certificate) -> Option<Says> {
    let mut r = Reader(raw).expect(SEQUENCE).ok()?.children().expect(SEQUENCE).ok()?.children();
    r.optional(INTEGER).ok()?;
    r.expect(SEQUENCE).ok()?;
    let name = x509_cert::name::Name::from_der(r.expect(SEQUENCE).ok()?.raw).ok()?;
    if name != *cert.tbs_certificate().issuer() {
        return None;
    }
    time(&r.any().ok()?)?;
    let until = match r.peek() {
        Some(0x17 | 0x18) => Some(time(&r.any().ok()?)?),
        _ => None,
    };
    let entries = r.optional(SEQUENCE).ok()?;
    if let Some(x) = r.optional(context(0)).ok()? {
        for e in Extensions::from_der(x.body).ok()?.iter().filter(|e| e.critical) {
            // A list may cover only some certificates. Silence about the others means nothing.
            if e.extn_id != LIST_SCOPE || !covers(e.extn_value.as_bytes(), cert) {
                return None;
            }
        }
    }
    if !signed_by(raw, issuer) {
        return None;
    }
    let mut revoked = None;
    let mut entries = entries.map_or(Reader(&[]), |e| e.children());
    while !entries.is_empty() {
        let mut e = entries.expect(SEQUENCE).ok()?.children();
        if serial_matches(&e.any().ok()?, cert) {
            revoked = Some(time(&e.any().ok()?)?);
        }
    }
    Some(Says { revoked, until })
}

fn covers(scope: &[u8], cert: &Certificate) -> bool {
    let Ok(s) = IssuingDistributionPoint::from_der(scope) else { return false };
    if s.indirect_crl || s.only_contains_attribute_certs || s.only_some_reasons.is_some() {
        return false;
    }
    let theirs = list_addresses(cert);
    match s.distribution_point {
        Some(DistributionPointName::FullName(names)) => addresses(&names).iter().any(|a| theirs.contains(a)),
        Some(_) => false,
        None => !s.only_contains_user_certs && !s.only_contains_ca_certs,
    }
}

fn answer_says(raw: &[u8], cert: &Certificate, issuer: &Certificate) -> Option<Says> {
    let mut r = Reader(raw).expect(SEQUENCE).ok()?.children();
    if r.expect(ENUMERATED).ok()?.body != [0] {
        return None;
    }
    let mut kind = r.expect(context(0)).ok()?.children().expect(SEQUENCE).ok()?.children();
    if kind.any().ok()?.oid().ok()? != BASIC_ANSWER {
        return None;
    }
    let basic = kind.expect(OCTETS).ok()?.body;
    let mut outer = Reader(basic).expect(SEQUENCE).ok()?.children();
    let mut r = outer.expect(SEQUENCE).ok()?.children();
    r.optional(context(0)).ok()?;
    r.any().ok()?;
    let made = time(&r.any().ok()?)?;
    let answers = r.expect(SEQUENCE).ok()?;

    outer.expect(SEQUENCE).ok()?;
    outer.expect(BITS).ok()?;
    let helpers = match outer.optional(context(0)).ok()? {
        Some(c) => c.children().expect(SEQUENCE).ok()?.children().all().ok()?,
        None => vec![],
    };
    let may_answer = |c: &Certificate| {
        let purpose = matches!(c.tbs_certificate().get_extension::<ExtendedKeyUsage>(), Ok(Some((_, u))) if u.0.contains(&ANSWERS));
        purpose && crate::identity::not_before(c) <= made && made <= crate::identity::not_after(c) && issued_by(c, issuer)
    };
    let authentic = signed_by(basic, issuer)
        || helpers.iter().filter_map(|h| Certificate::from_der(h.raw).ok()).any(|c| may_answer(&c) && signed_by(basic, &c));
    if !authentic {
        return None;
    }
    for a in answers.children().all().ok()? {
        let mut a = a.children();
        let mut id = a.expect(SEQUENCE).ok()?.children();
        let hash = Hash::from_oid(&id.expect(SEQUENCE).ok()?.children().any().ok()?.oid().ok()?);
        let (name, key, serial) = (id.any().ok()?, id.any().ok()?, id.any().ok()?);
        let Some((our_name, our_key)) = hash.and_then(|h| issuer_id(issuer, h)) else { continue };
        if name.body != our_name || key.body != our_key || !serial_matches(&serial, cert) {
            continue;
        }
        let status = a.any().ok()?;
        let revoked = match status.tag {
            0x80 => None,
            0xA1 => Some(time(&status.children().any().ok()?)?),
            _ => return None,
        };
        time(&a.any().ok()?)?;
        let until = match a.optional(context(0)).ok()? {
            Some(t) => Some(time(&t.children().any().ok()?)?),
            None => None,
        };
        return Some(Says { revoked, until });
    }
    None
}

fn issuer_id(issuer: &Certificate, hash: Hash) -> Option<(Vec<u8>, Vec<u8>)> {
    let t = issuer.tbs_certificate();
    let name = asn1::encode(t.subject()).ok()?;
    let key = t.subject_public_key_info().subject_public_key.raw_bytes();
    Some((hash.digest(&[&name]), hash.digest(&[key])))
}

fn question(cert: &Certificate, issuer: &Certificate) -> Option<Vec<u8>> {
    // Many servers know certificates by their SHA-1 names only. Nothing depends on its strength here.
    let (name, key) = issuer_id(issuer, Hash::Sha1)?;
    let serial = tlv(INTEGER, &[cert.tbs_certificate().serial_number().as_bytes()]);
    let id = tlv(SEQUENCE, &[&Hash::Sha1.identifier(), &tlv(OCTETS, &[&name]), &tlv(OCTETS, &[&key]), &serial]);
    Some(tlv(SEQUENCE, &[&tlv(SEQUENCE, &[&tlv(SEQUENCE, &[&tlv(SEQUENCE, &[&id])])])]))
}

fn addresses(names: &[GeneralName]) -> Vec<String> {
    let web = |s: &str| s.get(..4).is_some_and(|h| h.eq_ignore_ascii_case("http"));
    names
        .iter()
        .filter_map(|n| match n {
            GeneralName::UniformResourceIdentifier(u) if web(u.as_str()) => Some(u.as_str().to_string()),
            _ => None,
        })
        .collect()
}

fn list_addresses(cert: &Certificate) -> Vec<String> {
    let Ok(Some((_, points))) = cert.tbs_certificate().get_extension::<CrlDistributionPoints>() else { return vec![] };
    let full = points.0.into_iter().filter_map(|p| match p.distribution_point {
        Some(DistributionPointName::FullName(n)) => Some(n),
        _ => None,
    });
    full.flat_map(|n| addresses(&n)).collect()
}

fn issuer_addresses(cert: &Certificate, what: Oid) -> Vec<String> {
    let Ok(Some((_, info))) = cert.tbs_certificate().get_extension::<AuthorityInfoAccessSyntax>() else { return vec![] };
    let named: Vec<GeneralName> = info.0.into_iter().filter(|a| a.access_method == what).map(|a| a.access_location).collect();
    addresses(&named)
}

fn fetch_issuer(cert: &Certificate) -> Option<Certificate> {
    issuer_addresses(cert, ISSUERS).iter().find_map(|url| {
        let bytes = timestamp::exchange(url, None, 1 << 20).ok()?;
        cms::certificates(&bytes).into_iter().find(|c| issued_by(cert, c))
    })
}

fn fetch_proof(cert: &Certificate, issuer: &Certificate, new: &mut Proofs) -> Option<()> {
    let ask = question(cert, issuer)?;
    for url in issuer_addresses(cert, ASK) {
        let answer = timestamp::exchange(&url, Some(("application/ocsp-request", &ask)), 1 << 20);
        if let Some(a) = answer.ok().filter(|a| answer_says(a, cert, issuer).is_some()) {
            new.answers.push(a);
            return Some(());
        }
    }
    for url in list_addresses(cert) {
        let list = timestamp::exchange(&url, None, MAX_LIST);
        if let Some(l) = list.ok().filter(|l| list_says(l, cert, issuer).is_some()) {
            new.lists.push(l);
            return Some(());
        }
    }
    None
}

/// Everything needed to check these signatures later, without what the document already has.
fn gather(parties: &[verify::Party], had: &Proofs, store: &dyn TrustStore) -> Result<Proofs> {
    let mut new = Proofs::default();
    for p in parties {
        let mut last = p.certificate.clone();
        for _ in 0..LONGEST_PATH {
            let known = |c: &Certificate, new: &Proofs| had.certificates.contains(c) || new.certificates.contains(c);
            if !known(&last, &new) {
                new.certificates.push(last.clone());
            }
            if issued_by(&last, &last) {
                break;
            }
            let who = display_name(last.tbs_certificate().subject());
            let near = p.others.iter().chain(&had.certificates).chain(&new.certificates).find(|c| issued_by(&last, c)).cloned();
            let issuer = near.or_else(|| store.issuer(&last)).or_else(|| fetch_issuer(&last)).ok_or_else(|| {
                Error::Signature(format!("The certificate that issued \"{who}\" could not be found. Nothing was saved."))
            })?;
            if had.standing(&last, &issuer, p.at) == Standing::Unknown && new.standing(&last, &issuer, p.at) == Standing::Unknown {
                fetch_proof(&last, &issuer, &mut new).ok_or_else(|| {
                    Error::Signature(format!("The issuer of \"{who}\" did not confirm that the certificate is good. Nothing was saved."))
                })?;
            }
            if new.standing(&last, &issuer, p.at) == Standing::Revoked {
                return Err(Error::Signature(format!("The certificate \"{who}\" was revoked. Nothing was saved.")));
            }
            last = issuer;
        }
    }
    Ok(new)
}

/// Stores the proofs for every signature in the document and seals them with a timestamp.
pub fn preserve(w: &mut WorkingDoc, url: &str, store: &dyn TrustStore) -> Result<Vec<u8>> {
    core_engine::net::check()?;
    let password = w.security().map(|s| s.password.clone());
    let bytes = crate::protect::seal(w, atlas_engine::SaveStyle::Incremental)?;
    let parties = verify::parties(&bytes, password.as_deref(), store, now())?;
    if parties.is_empty() {
        return Err(Error::NotFound("This document has not been signed.".into()));
    }
    let new = gather(&parties, &Proofs::read(w.doc()?), store)?;
    sign::stamp(w, url, |tx| new.write(tx))
}

#[cfg(test)]
mod tests;
