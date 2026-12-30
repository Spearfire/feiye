//! Documents that only the holders of certain certificates can open.

use crate::envelope::{seal, Envelope};
use crate::identity::Signer;
use crate::keys::Hash;
use crate::protect::{refuse_if_signed, Permissions};
use atlas_engine::lopdf::{dictionary, Dictionary, Object, StringFormat};
use atlas_engine::{key_as_password, state_of, Lock, ReuseSecurity, SecurityChange, WorkingDoc};
use core_engine::{Error, Result};
use x509_cert::Certificate;
use zeroize::Zeroizing;

const FILTER: &str = "DefaultCryptFilter";
const SEED: usize = 20;
/// Set for people who may also change the lock itself.
const OWNER: i32 = 1 << 1;

/// The people a document is locked to.
pub struct Locked {
    encrypt: Dictionary,
    sealed: Vec<Vec<u8>>,
    envelopes: Vec<Envelope>,
}

fn filter(encrypt: &Dictionary) -> Option<&Dictionary> {
    let name = encrypt.get(b"StmF").and_then(Object::as_name).ok()?;
    encrypt.get(b"CF").and_then(Object::as_dict).ok()?.get(name).and_then(Object::as_dict).ok()
}

impl Locked {
    pub fn read(bytes: &[u8]) -> Result<Option<Locked>> {
        atlas_engine::locked(bytes).map(Self::of).transpose()
    }

    pub(crate) fn of(encrypt: Dictionary) -> Result<Locked> {
        let list = filter(&encrypt).unwrap_or(&encrypt).get(b"Recipients");
        let sealed: Vec<Vec<u8>> = match list {
            Ok(Object::Array(a)) => a.iter().filter_map(|o| o.as_str().ok()).map(<[u8]>::to_vec).collect(),
            Ok(Object::String(s, _)) => vec![s.clone()],
            _ => vec![],
        };
        if sealed.is_empty() {
            return Err(Error::Unsupported("This document is locked in a way that Feiye does not support.".into()));
        }
        let envelopes = sealed.iter().map(|s| Envelope::parse(s)).collect::<Result<_>>()?;
        Ok(Locked { encrypt, sealed, envelopes })
    }

    pub fn count(&self) -> usize {
        self.envelopes.iter().map(Envelope::len).sum()
    }
    pub fn opens_for(&self, cert: &Certificate) -> bool {
        self.envelopes.iter().any(|e| e.opens_for(cert))
    }

    fn message(&self, holder: &dyn Signer) -> Result<Zeroizing<Vec<u8>>> {
        let mut last = Error::NotFound("This document is not locked to that certificate.".into());
        for e in self.envelopes.iter().filter(|e| e.opens_for(holder.certificate())) {
            match e.open(holder) {
                Ok(m) if m.len() >= SEED => return Ok(m),
                Ok(_) => {}
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// What opens the document in place of a password.
    pub fn unlock(&self, holder: &dyn Signer) -> Result<String> {
        let message = self.message(holder)?;
        let permissions = message.get(SEED..SEED + 4).map_or(-1, |p| i32::from_be_bytes([p[0], p[1], p[2], p[3]]));
        Ok(key_as_password(&self.key(&message[..SEED]), permissions, permissions & OWNER != 0))
    }

    fn key(&self, seed: &[u8]) -> Zeroizing<Vec<u8>> {
        let int = |d: &Dictionary, k: &[u8]| d.get(k).and_then(Object::as_i64).unwrap_or(0) as usize;
        let f = filter(&self.encrypt);
        let method = f.and_then(|f| f.get(b"CFM").and_then(Object::as_name).ok()).unwrap_or(b"V2");
        let open_metadata = f.is_some_and(|f| f.get(b"EncryptMetadata").and_then(Object::as_bool).is_ok_and(|v| !v));
        let mut parts: Vec<&[u8]> = vec![seed];
        parts.extend(self.sealed.iter().map(Vec::as_slice));
        if open_metadata {
            parts.push(&[0xFF; 4]);
        }
        let (hash, size) = match method {
            b"AESV3" => (Hash::Sha256, 32),
            b"AESV2" => (Hash::Sha1, 16),
            _ => (Hash::Sha1, match (int(&self.encrypt, b"V"), int(&self.encrypt, b"Length")) {
                (4.., _) => 16,
                (_, bits @ 40..=128) => bits / 8,
                _ => 5,
            }),
        };
        let mut key = Zeroizing::new(hash.digest(&parts));
        key.truncate(size);
        key
    }
}

/// Locks the document to these people when it is saved next. Owners may do everything, others what is allowed here.
pub fn lock(w: &mut WorkingDoc, owners: &[Certificate], others: &[Certificate], allowed: Permissions) -> Result<()> {
    refuse_if_signed(w)?;
    if owners.is_empty() && others.is_empty() {
        return Err(Error::Invalid("Choose at least one person.".into()));
    }
    let seed = Zeroizing::new(crate::random::<SEED>());
    let mut sealed = vec![];
    for (people, permissions) in [(owners, Permissions::ALL.to_bits() | OWNER), (others, allowed.to_bits())] {
        if !people.is_empty() {
            sealed.push(seal(&[&seed[..], &permissions.to_be_bytes()].concat(), people)?);
        }
    }
    let recipients: Vec<Object> = sealed.iter().map(|s| Object::String(s.clone(), StringFormat::Hexadecimal)).collect();
    let encrypt = dictionary! {
        "Filter" => "Adobe.PubSec", "SubFilter" => "adbe.pkcs7.s5", "V" => 5, "R" => 5, "Length" => 256,
        "CF" => dictionary! { FILTER => dictionary! {
            "Type" => "CryptFilter", "CFM" => "AESV3", "AuthEvent" => "DocOpen", "Length" => 32, "EncryptMetadata" => true,
            "Recipients" => recipients } },
        "StmF" => FILTER, "StrF" => FILTER };
    let key = Locked::of(encrypt.clone())?.key(&seed[..]);
    let state = state_of(&encrypt, &key)?;
    let source = w.security().and_then(|s| s.source.clone());
    let permissions = Permissions::ALL.to_bits();
    w.set_security(Some(ReuseSecurity {
        source,
        encrypt: encrypt.clone(),
        permissions,
        password: key_as_password(&key, permissions, true),
        owner: true,
        change: Some(SecurityChange::Lock(Lock { state, encrypt })),
        pending: true,
    }));
    w.mark_unsaved();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::FileIdentity;
    use atlas_engine::SaveStyle;

    #[test]
    fn older_kinds_of_locks_open_too() {
        let rita = FileIdentity::read(include_bytes!("../tests/data/rsa-modern.p12"), "t\u{eb}st1").unwrap();
        // Sealed by Windows. The first 20 bytes are the seed, the last 4 what is allowed.
        let message = include_bytes!("../tests/data/windows-3des.p7m").to_vec();
        let list: Vec<Object> = vec![Object::String(message, StringFormat::Hexadecimal)];
        let filter = |method: &str| dictionary! {
            "V" => 4, "Length" => 128, "StmF" => FILTER, "StrF" => FILTER, "SubFilter" => "adbe.pkcs7.s5",
            "CF" => dictionary! { FILTER => dictionary! { "CFM" => method, "Recipients" => list.clone() } } };
        let old = dictionary! { "V" => 2, "Length" => 128, "SubFilter" => "adbe.pkcs7.s4", "Recipients" => list.clone() };
        for (mut encrypt, name) in [(filter("AESV2"), "aes128"), (filter("V2"), "rc4_128"), (old, "rc4_128")] {
            encrypt.set("Filter", "Adobe.PubSec");
            let seed: Vec<u8> = (1..=20).collect();
            let key = Locked::of(encrypt.clone()).unwrap().key(&seed);
            assert_eq!(key.len(), 16);
            let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/report.pdf")).unwrap();
            let mut w = WorkingDoc::open(bytes, None).unwrap();
            let state = state_of(&encrypt, &key).unwrap();
            let change = Some(SecurityChange::Lock(Lock { state, encrypt: encrypt.clone() }));
            w.set_security(Some(ReuseSecurity { source: None, change, pending: true, password: String::new(), permissions: -1, owner: true, encrypt }));
            let out = crate::protect::seal(&mut w, SaveStyle::Compact).unwrap();
            assert!(!out.windows(16).any(|w| w == b"Quarterly report"));

            let password = Locked::read(&out).unwrap().unwrap().unlock(&rita).unwrap();
            let mut w = WorkingDoc::open(out, Some(&password)).unwrap();
            assert_eq!(crate::protect::report(&w).algorithm, Some(name));
            assert_eq!(w.security().unwrap().permissions, i32::from_be_bytes([21, 22, 23, 24]));
            let title = w.doc().unwrap().objects.values().any(|o| {
                o.as_dict().and_then(|d| d.get(b"Title")).and_then(Object::as_str).is_ok_and(|s| s.ends_with(b"report"))
            });
            assert!(title, "{name}");
        }
    }
}