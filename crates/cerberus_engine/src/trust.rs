use crate::identity::{display_name, iso, not_after, not_before};
use crate::keys;
use serde::Serialize;
use x509_cert::ext::pkix::{BasicConstraints, ExtendedKeyUsage, KeyUsage};
use x509_cert::der::oid::ObjectIdentifier;
use x509_cert::Certificate;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    Trusted,
    SelfSigned,
    Untrusted,
    Expired,
    Revoked,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChainEntry {
    pub subject: String,
    pub issuer: String,
    pub from: String,
    pub to: String,
}

pub trait TrustStore {
    fn evaluate(&self, certificate: &Certificate, others: &[Certificate], at: i64) -> Option<Trust>;
    fn issuer(&self, _: &Certificate) -> Option<Certificate> {
        None
    }
}

pub struct NoStore;

impl TrustStore for NoStore {
    fn evaluate(&self, _: &Certificate, _: &[Certificate], _: i64) -> Option<Trust> {
        None
    }
}

pub fn system() -> Box<dyn TrustStore> {
    #[cfg(windows)]
    return Box::new(crate::windows::SystemStore);
    #[cfg(not(windows))]
    Box::new(NoStore)
}

const SERVER_AUTH: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.1");
const DOCUMENTS: [ObjectIdentifier; 4] = [
    ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.4"),
    ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.36"),
    ObjectIdentifier::new_unwrap("1.3.6.1.4.1.311.10.3.12"),
    ObjectIdentifier::new_unwrap("1.2.840.113583.1.1.5"),
];

pub fn assess(store: &dyn TrustStore, cert: &Certificate, others: &[Certificate], at: i64) -> Trust {
    if at < not_before(cert) || at > not_after(cert) {
        return Trust::Expired;
    }
    let may_sign = match cert.tbs_certificate().get_extension::<KeyUsage>() {
        Ok(Some((_, u))) => u.digital_signature() || u.non_repudiation(),
        Ok(None) => true,
        Err(_) => false,
    };
    let website = match cert.tbs_certificate().get_extension::<ExtendedKeyUsage>() {
        Ok(Some((_, u))) => u.0.contains(&SERVER_AUTH) && !u.0.iter().any(|o| DOCUMENTS.contains(o)),
        Ok(None) => false,
        Err(_) => true,
    };
    if !may_sign || website {
        return Trust::Untrusted;
    }
    match store.evaluate(cert, others, at) {
        Some(t) => t,
        None if keys::issued_by(cert, cert) => Trust::SelfSigned,
        None => Trust::Untrusted,
    }
}

pub fn chain(cert: &Certificate, others: &[Certificate]) -> Vec<ChainEntry> {
    let mut path = vec![cert];
    while path.len() < 10 {
        let last = path[path.len() - 1];
        let is_ca = |c: &Certificate| matches!(c.tbs_certificate().get_extension::<BasicConstraints>(), Ok(Some((_, b))) if b.ca);
        match others.iter().find(|c| !path.contains(c) && is_ca(c) && keys::issued_by(last, c)) {
            Some(next) => path.push(next),
            None => break,
        }
    }
    path.into_iter()
        .map(|c| ChainEntry {
            subject: display_name(c.tbs_certificate().subject()),
            issuer: display_name(c.tbs_certificate().issuer()),
            from: iso(not_before(c)),
            to: iso(not_after(c)),
        })
        .collect()
}
