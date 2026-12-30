use core_engine::{Error, Result};
use lopdf::encryption::crypt_filters::{Aes128CryptFilter, Aes256CryptFilter, CryptFilter, Rc4CryptFilter};
use lopdf::encryption::{decrypt_object, DecryptionError};
use lopdf::xref::XrefEntry;
use lopdf::{Dictionary, Document, EncryptionState, EncryptionVersion, LoadOptions, Object, ObjectId, ObjectStream, Permissions};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const HANDLER: &[u8] = b"/Adobe.PubSec";
const KEY: &str = "\0file key:";

/// A document that is locked to certificates has no password. Its file key and what it allows, written like this, take that place.
pub fn key_as_password(key: &[u8], permissions: i32, owner: bool) -> String {
    let head = format!("{KEY}{}{:08x}", owner as u8, permissions as u32);
    key.iter().fold(head, |s, b| s + &format!("{b:02x}"))
}
struct Key {
    key: Vec<u8>,
    permissions: i32,
    owner: bool,
}
fn key_in(password: &str) -> Option<Key> {
    let rest = password.strip_prefix(KEY)?;
    let (owner, permissions, hex) = (rest.get(..1)? == "1", u32::from_str_radix(rest.get(1..9)?, 16).ok()? as i32, &rest[9..]);
    let key = (0..hex.len() / 2).map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()).collect::<Option<_>>()?;
    Some(Key { key, permissions, owner })
}

/// The encryption dictionary of a document that is locked to certificates.
pub fn locked(bytes: &[u8]) -> Option<Dictionary> {
    memchr::memmem::find(bytes, HANDLER)?;
    let doc = Document::load_mem(bytes).ok()?;
    let d = doc.trailer.get(b"Encrypt").and_then(|e| doc.dereference(e)).ok()?.1.as_dict().ok()?;
    (d.get(b"Filter").and_then(Object::as_name).ok()? == &HANDLER[1..]).then(|| d.clone())
}

pub fn load(bytes: &[u8], password: Option<&str>) -> std::result::Result<Document, lopdf::Error> {
    if let Some(Key { key, .. }) = password.and_then(key_in) {
        if let Some(encrypt) = locked(bytes) {
            return unlock(bytes, &encrypt, &key).map(|(d, _)| d).map_err(|e| std::io::Error::other(e.to_string()).into());
        }
    }
    Document::load_mem_with_options(bytes, LoadOptions { password: password.map(String::from), ..Default::default() })
}

pub(crate) struct Opened {
    pub doc: Document,
    pub encrypt: Dictionary,
    pub encrypt_id: Option<ObjectId>,
    pub permissions: i32,
    pub owner: bool,
}

pub(crate) fn open(bytes: &[u8], password: &str) -> Option<Result<Opened>> {
    let encrypt = locked(bytes)?;
    let Some(Key { key, permissions, owner }) = key_in(password) else {
        return Some(Err(Error::Unsupported("This document is locked to certain people, and it was not opened with one of their certificates.".into())));
    };
    Some(unlock(bytes, &encrypt, &key).map(|(doc, encrypt_id)| Opened { doc, encrypt, encrypt_id, permissions, owner }))
}

/// Loads the objects as they are in the file, by covering the lock with one that opens for anyone and leaves them alone.
fn unlock(bytes: &[u8], encrypt: &Dictionary, key: &[u8]) -> Result<(Document, Option<ObjectId>)> {
    let found = Document::load_mem(bytes).map_err(Error::pdf)?;
    let encrypt_id = found.trailer.get(b"Encrypt").and_then(Object::as_reference).ok();
    let cover = state(BTreeMap::new(), "Identity", "Identity", true, &[0; 32])?.encode().map_err(Error::pdf)?;
    let id = (found.max_id + 1, 0);
    let section = crate::build_section(bytes, &found.trailer, &[(id, Some(&cover.into()))], id.0, Some(id.into()))?;
    let mut doc = Document::load_mem(&[bytes, &section].concat()).map_err(Error::pdf)?;
    if doc.is_encrypted() {
        return Err(Error::Pdf("The encryption of this document is damaged.".into()));
    }
    let state = state_of(encrypt, key)?;
    for gone in [Some(id), encrypt_id].into_iter().flatten() {
        doc.objects.remove(&gone);
    }
    for (id, o) in doc.objects.iter_mut() {
        // What cannot be decrypted stays as it is, as with a password.
        let _ = decrypt_object(&state, *id, o);
    }
    let mut packed: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for (n, e) in &doc.reference_table.entries {
        if let XrefEntry::Compressed { container, .. } = e {
            packed.entry(*container).or_default().insert(*n);
        }
    }
    for (container, members) in packed {
        let unpacked = doc.objects.get(&(container, 0)).and_then(|o| ObjectStream::new(o.as_stream().ok()?).ok());
        doc.objects.extend(unpacked.into_iter().flat_map(|s| s.objects).filter(|(id, _)| members.contains(&id.0)));
    }
    doc.max_id = found.max_id.max(doc.objects.keys().next_back().map_or(0, |k| k.0));
    doc.encryption_state = Some(state);
    Ok((doc, encrypt_id))
}

/// The keys of older ciphers are shorter than the state can hold, so they are padded there and cut again here.
#[derive(Debug)]
struct Short<F>(F, usize);
impl<F: CryptFilter> CryptFilter for Short<F> {
    fn method(&self) -> &[u8] {
        self.0.method()
    }
    fn compute_key(&self, key: &[u8], id: ObjectId) -> Result<Vec<u8>, DecryptionError> {
        self.0.compute_key(key.get(..self.1).ok_or(DecryptionError::InvalidKeyLength)?, id)
    }
    fn encrypt(&self, key: &[u8], plain: &[u8]) -> Result<Vec<u8>, DecryptionError> {
        self.0.encrypt(key, plain)
    }
    fn decrypt(&self, key: &[u8], sealed: &[u8]) -> Result<Vec<u8>, DecryptionError> {
        self.0.decrypt(key, sealed)
    }
}

/// How a document that is locked to certificates is encrypted, once its file key is known.
pub fn state_of(encrypt: &Dictionary, key: &[u8]) -> Result<EncryptionState> {
    let name = |k: &[u8]| encrypt.get(k).and_then(Object::as_name).map_or("Identity".into(), |n| String::from_utf8_lossy(n).into_owned());
    let mut filters: BTreeMap<Vec<u8>, Arc<dyn CryptFilter>> = BTreeMap::new();
    if encrypt.get(b"V").and_then(Object::as_i64).unwrap_or(0) < 4 {
        filters.insert(b"RC4".to_vec(), Arc::new(Short(Rc4CryptFilter, key.len())));
        return state(filters, "RC4", "RC4", true, key);
    }
    let mut metadata = true;
    for (n, f) in encrypt.get(b"CF").and_then(Object::as_dict).into_iter().flat_map(|d| d.iter()) {
        let Ok(f) = f.as_dict() else { continue };
        metadata &= f.get(b"EncryptMetadata").and_then(Object::as_bool).unwrap_or(true);
        let filter: Arc<dyn CryptFilter> = match f.get(b"CFM").and_then(Object::as_name) {
            Ok(b"AESV3") => Arc::new(Aes256CryptFilter),
            Ok(b"AESV2") => Arc::new(Short(Aes128CryptFilter, 16)),
            Ok(b"V2") => Arc::new(Short(Rc4CryptFilter, key.len())),
            _ => continue,
        };
        filters.insert(n.clone(), filter);
    }
    state(filters, &name(b"StmF"), &name(b"StrF"), metadata, key)
}

fn state(filters: BTreeMap<Vec<u8>, Arc<dyn CryptFilter>>, streams: &str, strings: &str, metadata: bool, key: &[u8]) -> Result<EncryptionState> {
    let mut long = key.to_vec();
    long.resize(32, 0);
    EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: metadata,
        crypt_filters: filters,
        file_encryption_key: &long,
        stream_filter: streams.into(),
        string_filter: strings.into(),
        owner_password: "",
        user_password: "",
        permissions: Permissions::all(),
    })
    .map_err(Error::pdf)
}
