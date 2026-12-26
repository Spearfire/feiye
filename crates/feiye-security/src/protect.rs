//! Password protection (the standard security handler).
//!
//! Only AES is ever *chosen* here. A file that arrives with older protection keeps it until
//! the user picks something new: replacing it silently would change who can open the file.

use serde::{Deserialize, Serialize};
use feiye_core::{Error, Result};
use feiye_doc::lopdf::encryption::crypt_filters::{Aes128CryptFilter, Aes256CryptFilter, CryptFilter};
use feiye_doc::lopdf::encryption::encrypt_object;
use feiye_doc::lopdf::{
    dictionary, Dictionary, Document, EncryptionState, EncryptionVersion, LoadOptions, Object, ObjectId,
    Permissions as Bits,
};
use feiye_doc::{
    build_section, structure as st, NewProtection, ReuseSecurity, SaveStyle, SealedSource, SecurityChange, WorkingDoc,
};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Printing {
    None,
    Low,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Changing {
    None,
    Assemble,
    Fill,
    Comment,
    Any,
}

/// What people who only know the open password may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    pub print: Printing,
    pub change: Changing,
    pub copy: bool,
    #[serde(default = "yes")]
    pub accessibility: bool,
}
fn yes() -> bool {
    true
}

const PRINT: i32 = 1 << 2;
const MODIFY: i32 = 1 << 3;
const COPY: i32 = 1 << 4;
const ANNOTATE: i32 = 1 << 5;
const FILL: i32 = 1 << 8;
const ACCESS: i32 = 1 << 9;
const ASSEMBLE: i32 = 1 << 10;
const PRINT_HIGH: i32 = 1 << 11;
/// `/P` with nothing allowed: reserved bits set as the specification demands.
const NOTHING: i32 = -3904;

impl Permissions {
    pub const ALL: Permissions =
        Permissions { print: Printing::High, change: Changing::Any, copy: true, accessibility: true };

    /// The raw `/P` value.
    pub fn to_bits(self) -> i32 {
        NOTHING
            | match self.print {
                Printing::None => 0,
                Printing::Low => PRINT,
                Printing::High => PRINT | PRINT_HIGH,
            }
            | match self.change {
                Changing::None => 0,
                Changing::Assemble => ASSEMBLE,
                Changing::Fill => FILL,
                Changing::Comment => FILL | ANNOTATE,
                Changing::Any => MODIFY | FILL | ANNOTATE | ASSEMBLE,
            }
            | if self.copy { COPY } else { 0 }
            // Copying implies it, and PDF 2.0 readers ignore a cleared bit.
            | if self.accessibility || self.copy { ACCESS } else { 0 }
    }

    pub fn from_bits(p: i32, revision: i64) -> Permissions {
        let on = |b| p & b != 0;
        // Revision 2 has no bits 9 to 12; the broader bits decide.
        let old = revision <= 2;
        Permissions {
            print: match (on(PRINT), old || on(PRINT_HIGH)) {
                (false, _) => Printing::None,
                (true, false) => Printing::Low,
                (true, true) => Printing::High,
            },
            change: if on(MODIFY) {
                Changing::Any
            } else if on(ANNOTATE) {
                Changing::Comment
            } else if !old && on(FILL) {
                Changing::Fill
            } else if !old && on(ASSEMBLE) {
                Changing::Assemble
            } else {
                Changing::None
            },
            copy: on(COPY),
            accessibility: on(COPY) || old || on(ACCESS),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub protected: bool,
    pub has_open_password: bool,
    pub has_owner_password: bool,
    /// `aes256`, `aes128`, `rc4_128` or `rc4_40`.
    pub algorithm: Option<&'static str>,
    pub permissions: Permissions,
    /// Chosen but not saved yet.
    pub pending: bool,
}

pub fn report(w: &WorkingDoc) -> Report {
    let open = |pending| Report {
        protected: false,
        has_open_password: false,
        has_owner_password: false,
        algorithm: None,
        permissions: Permissions::ALL,
        pending,
    };
    let Some(s) = w.security() else { return open(false) };
    match (&s.change, &s.source) {
        (Some(SecurityChange::Remove), _) => open(s.pending),
        (Some(SecurityChange::Protect(p)), _) => Report {
            protected: true,
            has_open_password: !p.open_password.is_empty(),
            has_owner_password: p.owner_password != p.open_password,
            algorithm: Some(if p.aes128 { "aes128" } else { "aes256" }),
            permissions: Permissions::from_bits(p.permissions, 6),
            pending: s.pending,
        },
        (None, source) => {
            let int = |k: &[u8]| s.encrypt.get(k).and_then(Object::as_i64).unwrap_or(0);
            let probe = source.as_ref().map(probe);
            let user = |pw: &str| probe.as_ref().is_some_and(|d| d.authenticate_user_password(pw).is_ok());
            Report {
                protected: true,
                has_open_password: !user(""),
                // The one password we know opening both doors means no separate owner password.
                has_owner_password: !(s.owner && user(&s.password)),
                algorithm: Some(algorithm(&s.encrypt)),
                permissions: Permissions::from_bits(s.permissions, int(b"R")),
                pending: false,
            }
        }
    }
}

fn algorithm(encrypt: &Dictionary) -> &'static str {
    let int = |k: &[u8]| encrypt.get(k).and_then(Object::as_i64).unwrap_or(0);
    let aes = encrypt.get(b"CF").and_then(Object::as_dict).is_ok_and(|cf| {
        cf.iter().any(|(_, f)| f.as_dict().and_then(|f| f.get(b"CFM")).and_then(Object::as_name).is_ok_and(|m| m == b"AESV2"))
    });
    match int(b"V") {
        5.. => "aes256",
        4 if aes => "aes128",
        4 => "rc4_128",
        _ if int(b"Length") > 40 => "rc4_128",
        _ => "rc4_40",
    }
}

/// An empty document that answers password questions about `s`.
fn probe(s: &SealedSource) -> Document {
    let mut d = Document::new();
    d.trailer.set("ID", id_pair(&s.file_id));
    if let Ok(e) = s.state.encode() {
        let id = d.add_object(e);
        d.trailer.set("Encrypt", id);
    }
    d
}

fn id_pair(first: &[u8]) -> Vec<Object> {
    vec![hex(first), hex(&crate::random::<16>())]
}
fn hex(b: &[u8]) -> Object {
    Object::String(b.to_vec(), feiye_doc::lopdf::StringFormat::Hexadecimal)
}

#[derive(Debug, Clone, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub open_password: Option<String>,
    #[serde(default)]
    pub owner_password: Option<String>,
    pub permissions: Permissions,
    #[serde(default)]
    pub algorithm: Algorithm,
    #[serde(default = "yes")]
    pub encrypt_metadata: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Algorithm {
    #[default]
    Aes256,
    Aes128,
}

/// Records the protection to apply on the next save.
pub fn set(w: &mut WorkingDoc, r: Request) -> Result<()> {
    refuse_if_signed(w)?;
    if r.open_password.is_none() && report(w).has_open_password {
        return Err(Error::Invalid(
            "This document has a password for opening. Enter it again to keep it, or choose to remove it.".into(),
        ));
    }
    let open = r.open_password.unwrap_or_default();
    let owner = r.owner_password.unwrap_or_default();
    if open.is_empty() && owner.is_empty() {
        return Err(Error::Invalid("Enter a password for opening the document, for changing it, or both.".into()));
    }
    if open == owner {
        return Err(Error::Invalid("The open password and the permissions password must be different.".into()));
    }
    if owner.is_empty() && r.permissions.to_bits() != Permissions::ALL.to_bits() {
        return Err(Error::Invalid("Restrictions need a permissions password. Enter one, or allow everything.".into()));
    }
    let aes128 = r.algorithm == Algorithm::Aes128;
    for p in [&open, &owner] {
        check_password(p, aes128)?;
    }
    // With no separate owner password the open password carries every right. An *empty* owner
    // password would hand those rights to anyone.
    let owner = if owner.is_empty() { open.clone() } else { owner };
    let plan = NewProtection {
        permissions: r.permissions.to_bits(),
        open_password: open,
        owner_password: owner.clone(),
        aes128,
        encrypt_metadata: r.encrypt_metadata,
    };
    let mut blank = Document::new();
    blank.trailer.set("ID", id_pair(&crate::random::<16>()));
    let state = new_state(&plan, &blank)?;
    let source = w.security().and_then(|s| s.source.clone());
    w.set_security(Some(ReuseSecurity {
        source,
        encrypt: state.encode().map_err(Error::pdf)?,
        permissions: plan.permissions,
        password: owner,
        owner: true,
        change: Some(SecurityChange::Protect(plan)),
        pending: true,
    }));
    w.mark_unsaved();
    Ok(())
}

/// Takes protection off on the next save.
pub fn remove(w: &mut WorkingDoc) -> Result<()> {
    refuse_if_signed(w)?;
    let Some(mut s) = w.security().cloned() else { return Ok(()) };
    if s.source.is_none() {
        // Protection chosen in this session, perhaps already saved.
        let written = !s.pending;
        w.set_security(None);
        if written {
            w.mark_unsaved();
        }
        return Ok(());
    }
    s.change = Some(SecurityChange::Remove);
    s.pending = true;
    w.set_security(Some(s));
    w.mark_unsaved();
    Ok(())
}

fn refuse_if_signed(w: &mut WorkingDoc) -> Result<()> {
    if st::is_signed(w.doc()?) {
        return Err(Error::Signature(
            "This document is signed, and changing its protection would break the signature. Clear the signature first.".into(),
        ));
    }
    Ok(())
}

fn check_password(p: &str, aes128: bool) -> Result<()> {
    if aes128 {
        // Older readers use PDFDocEncoding and silently ignore everything after 32 characters.
        if p.chars().count() > 32 {
            return Err(Error::Invalid("With 128-bit encryption a password can have at most 32 characters.".into()));
        }
        if !p.chars().all(|c| matches!(c, ' '..='~' | '\u{A1}'..='\u{AC}' | '\u{AE}'..='\u{FF}')) {
            return Err(Error::Invalid(
                "128-bit encryption only supports Western letters in passwords. Use 256-bit encryption for this password.".into(),
            ));
        }
    } else if p.len() > 127 {
        return Err(Error::Invalid("That password is too long. Use at most 127 characters.".into()));
    }
    Ok(())
}

fn new_state(p: &NewProtection, doc: &Document) -> Result<EncryptionState> {
    let filter: Arc<dyn CryptFilter> = if p.aes128 { Arc::new(Aes128CryptFilter) } else { Arc::new(Aes256CryptFilter) };
    let crypt_filters = BTreeMap::from([(b"StdCF".to_vec(), filter)]);
    let permissions = Bits::from_bits_retain(p.permissions as i64 as u64);
    let (stream_filter, string_filter) = (b"StdCF".to_vec(), b"StdCF".to_vec());
    let key = zeroize::Zeroizing::new(crate::random::<32>());
    let version = if p.aes128 {
        EncryptionVersion::V4 {
            document: doc,
            encrypt_metadata: p.encrypt_metadata,
            crypt_filters,
            stream_filter,
            string_filter,
            owner_password: &p.owner_password,
            user_password: &p.open_password,
            permissions,
        }
    } else {
        EncryptionVersion::V5 {
            encrypt_metadata: p.encrypt_metadata,
            crypt_filters,
            file_encryption_key: key.as_ref(),
            stream_filter,
            string_filter,
            owner_password: &p.owner_password,
            user_password: &p.open_password,
            permissions,
        }
    };
    EncryptionState::try_from(version)
        .map_err(|_| Error::Invalid("That password contains characters that cannot be used.".into()))
}

/// The bytes that go to disk, protected whenever the document is supposed to be.
///
/// A document that arrived protected keeps its original key material, so *both* of its
/// passwords continue to work even if only the open password was ever typed. Unless content
/// had to be purged, changes are appended to the original encrypted file, which also keeps
/// its signatures valid.
pub fn seal(w: &mut WorkingDoc, style: SaveStyle) -> Result<Vec<u8>> {
    let Some(security) = w.security().cloned() else { return w.export(style) };
    match (security.change, security.source) {
        (Some(SecurityChange::Remove), _) => w.export(SaveStyle::Compact),
        (Some(SecurityChange::Protect(plan)), _) => {
            let mut doc = plain_copy(w)?;
            if !doc.trailer.has(b"ID") {
                doc.trailer.set("ID", id_pair(&crate::random::<16>()));
            }
            let state = new_state(&plan, &doc)?;
            write_encrypted(doc, &state)
        }
        (None, Some(source)) => {
            if source.state.version() >= 4
                && [source.state.default_stream_filter(), source.state.default_string_filter()].iter().all(|f| *f == b"Identity")
            {
                return Err(Error::Unsupported(
                    "Only the attachments of this file are encrypted. Saving that kind of protection is not supported.".into(),
                ));
            }
            let signed = st::is_signed(w.doc()?);
            if style == SaveStyle::Incremental && !w.must_purge() {
                match append(w, &source, &security.password)? {
                    Some(bytes) => return Ok(bytes),
                    None if signed => {
                        return Err(Error::Signature(
                            "This file is damaged and signed. Saving would repair it and break the signature.".into(),
                        ))
                    }
                    None => {}
                }
            }
            let mut doc = plain_copy(w)?;
            let second = st::array(&doc, &doc.trailer, "ID").and_then(|a| a.get(1).cloned());
            let mut ids = id_pair(&source.file_id);
            if let Some(o) = second {
                ids[1] = o;
            }
            doc.trailer.set("ID", ids);
            write_encrypted(doc, &source.state)
        }
        (None, None) => Err(Error::Unsupported("The protection of this document is no longer known, so it was not saved.".into())),
    }
}

/// Everything reachable, with old revisions left behind.
fn plain_copy(w: &mut WorkingDoc) -> Result<Document> {
    let plain = w.export(SaveStyle::Compact)?;
    Document::load_mem(&plain).map_err(Error::pdf)
}

fn write_encrypted(mut doc: Document, state: &EncryptionState) -> Result<Vec<u8>> {
    for k in [&b"Prev"[..], b"XRefStm", b"Encrypt"] {
        doc.trailer.remove(k);
    }
    // Containers of the plain file: their contents are written out as separate objects.
    doc.objects.retain(|_, o| {
        !o.as_stream().is_ok_and(|s| s.dict.has_type(b"ObjStm") || s.dict.has_type(b"XRef"))
    });
    if state.version() >= 5 {
        declare_aes256(&mut doc);
    } else if state.version() == 4 && doc.version.as_str() < "1.6" {
        doc.version = "1.6".into();
    }
    doc.encrypt(state).map_err(Error::pdf)?;
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    // Last line of defence: a protected document must never reach the disk in the clear.
    if !out.windows(8).any(|b| b == b"/Encrypt") {
        return Err(Error::Pdf("The document could not be protected, so it was not saved.".into()));
    }
    Ok(out)
}

/// Readers older than PDF 2.0 learn about 256-bit encryption from this extension entry.
fn declare_aes256(doc: &mut Document) {
    if doc.version.as_str() < "1.7" {
        doc.version = "1.7".into();
    }
    if let Ok(c) = doc.catalog_mut() {
        if !matches!(c.get(b"Extensions"), Ok(Object::Reference(_))) {
            let mut e = c.get(b"Extensions").and_then(Object::as_dict).cloned().unwrap_or_default();
            e.set("ADBE", dictionary! { "BaseVersion" => "1.7", "ExtensionLevel" => 8 });
            c.set("Extensions", e);
        }
    }
}

/// Appends whatever differs from the file on disk, encrypted with the same key.
/// `None` when the original cannot be appended to.
fn append(w: &mut WorkingDoc, source: &SealedSource, password: &str) -> Result<Option<Vec<u8>>> {
    let options = LoadOptions { password: Some(password.into()), ..Default::default() };
    let base = Document::load_mem_with_options(&source.original, options).map_err(Error::pdf)?;
    let now = w.doc()?;
    let Some(encrypt_id) = source.state.encrypt_object_id() else { return Ok(None) };
    if base.xref_recovery.is_some() || now.objects.contains_key(&encrypt_id) && !base.objects.contains_key(&encrypt_id) {
        return Ok(None);
    }
    let container = |o: &Object| o.as_stream().is_ok_and(|s| s.dict.has_type(b"ObjStm") || s.dict.has_type(b"XRef"));
    let mut changed: Vec<(ObjectId, Option<Object>)> = vec![];
    for (id, o) in &now.objects {
        if *id != encrypt_id && !container(o) && !base.objects.get(id).is_some_and(|b| same(b, o)) {
            let mut o = o.clone();
            encrypt_object(&source.state, *id, &mut o).map_err(Error::pdf)?;
            changed.push((*id, Some(o)));
        }
    }
    for (id, o) in &base.objects {
        if *id != encrypt_id && !container(o) && !now.objects.contains_key(id) {
            changed.push((*id, None));
        }
    }
    if changed.is_empty() {
        return Ok(Some(source.original.as_ref().clone()));
    }
    changed.sort_unstable_by_key(|c| c.0);
    let refs: Vec<_> = changed.iter().map(|(id, o)| (*id, o.as_ref())).collect();
    let mut trailer = now.trailer.clone();
    if let Ok(id) = base.trailer.get(b"ID") {
        trailer.set("ID", id.clone());
    }
    let max = now.max_id.max(base.max_id).max(encrypt_id.0);
    let tail = build_section(&source.original, &trailer, &refs, max, Some(Object::Reference(encrypt_id)))?;
    let mut out = source.original.as_ref().clone();
    out.extend_from_slice(&tail);
    Ok(Some(out))
}

/// Equal up to details that a write and re-read may change.
pub(crate) fn same(a: &Object, b: &Object) -> bool {
    match (a, b) {
        (Object::String(x, _), Object::String(y, _)) => x == y,
        (Object::Array(x), Object::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Object::Dictionary(x), Object::Dictionary(y)) => same_dict(x, y, &[]),
        (Object::Stream(x), Object::Stream(y)) => x.content == y.content && same_dict(&x.dict, &y.dict, &[b"Length"]),
        (Object::Integer(_) | Object::Real(_), Object::Integer(_) | Object::Real(_)) => {
            let n = |o| st::number(o).unwrap_or(0.0);
            (n(a) - n(b)).abs() <= 1e-6 * n(a).abs().max(1.0)
        }
        _ => a == b,
    }
}
pub(crate) fn same_dict(a: &Dictionary, b: &Dictionary, skip: &[&[u8]]) -> bool {
    let keys = |d: &Dictionary| d.iter().filter(|(k, _)| !skip.contains(&k.as_slice())).count();
    keys(a) == keys(b)
        && a.iter().filter(|(k, _)| !skip.contains(&k.as_slice())).all(|(k, v)| b.get(k).is_ok_and(|w| same(v, w)))
}
