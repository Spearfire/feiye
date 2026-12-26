//! Adding a signature.
//!
//! The document is first brought into the exact form it will have on disk (protected if it is
//! protected). The signature is then appended to those bytes and never rewrites them, so every
//! earlier signature keeps covering what it covered.

use crate::appearance::{Appearance, Details};
use crate::cms::{self, Format};
use crate::identity::{display_name, Signer};
use crate::keys::KeyKind;
use crate::trust::NoStore;
use crate::{asn1, fields, protect, timestamp, verify};
use feiye_core::{Error, Rect, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, ObjectId, StringFormat, Writer};
use feiye_doc::{structure as st, text, SaveStyle, Tx, WorkingDoc};

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub page: usize,
    /// Where to show the signature. Without it (and without an existing field) it is invisible.
    pub rect: Option<Rect>,
    /// Name of an existing empty signature field.
    pub field: Option<String>,
    pub reason: Option<String>,
    pub location: Option<String>,
    pub contact: Option<String>,
    /// DocMDP level: 1 no changes, 2 form filling and signing, 3 also comments.
    pub certify: Option<u8>,
    pub timestamp_url: Option<String>,
    /// Lock every form field once signed.
    pub lock: bool,
    pub appearance: Appearance,
    pub format: Format,
}

const WIDE: i64 = 9_999_999_999;

/// Returns the signed file, ready to be written. Nothing is changed in `w`.
pub fn sign(w: &mut WorkingDoc, signer: &dyn Signer, o: &Options) -> Result<Vec<u8>> {
    let password = w.security().map(|s| s.password.clone());
    let base = protect::seal(w, SaveStyle::Incremental)?;
    let mut work = WorkingDoc::open(base.clone(), password.as_deref())?;
    check_allowed(work.doc()?, o)?;

    let cert_size = |c| asn1::encode(c).map_or(4096, |d| d.len());
    let mut room = 4096 + cert_size(signer.certificate()) + signer.chain().iter().map(cert_size).sum::<usize>();
    if o.timestamp_url.is_some() {
        room += 12 * 1024;
    }
    // A timestamp reply can be larger than expected; then make more room and sign again.
    for _ in 0..3 {
        let field = work.edit("Sign", |tx| place(tx, signer, o, room))?;
        let mut out = protect::seal(&mut work, SaveStyle::Incremental)?;
        work.undo()?;
        if !out.starts_with(&base) && st::is_signed(work.doc()?) {
            return Err(Error::Signature("This file is damaged. Signing it would break the signatures it already has.".into()));
        }
        match fill(&mut out, room, |a, b| signature(signer, o, a, b))? {
            Ok(()) => {
                check_result(&out, password.as_deref(), &field)?;
                return Ok(out);
            }
            Err(needed) => room = needed + 1024,
        }
    }
    Err(Error::Signature("The signature is too large.".into()))
}

fn check_allowed(doc: &Document, o: &Options) -> Result<()> {
    let signed = fields::all(doc).values().any(|f| fields::signature(doc, f).is_some());
    if let Some(level) = o.certify {
        if !(1..=3).contains(&level) {
            return Err(Error::Invalid("The certification level must be 1, 2 or 3.".into()));
        }
        if signed {
            return Err(Error::Signature("Only the first signature can certify a document, and this one is already signed.".into()));
        }
    }
    if verify::certification(doc) == Some(1) {
        return Err(Error::Signature("This document was certified with no changes allowed, so it cannot be signed again.".into()));
    }
    Ok(())
}

/// Final check with fresh eyes before anything reaches the disk.
fn check_result(out: &[u8], password: Option<&str>, field: &str) -> Result<()> {
    let list = verify::list(out, password, &NoStore)?;
    match list.iter().find(|s| s.field == field) {
        Some(s) if s.status != verify::Status::Invalid && s.covers_whole_file => Ok(()),
        s => Err(Error::Signature(format!(
            "The new signature did not pass its own check, so nothing was saved. {}",
            s.map_or("", |s| &s.message)
        ))),
    }
}

/// Adds field, widget and an empty signature. Returns the field name.
fn place(tx: &mut Tx, signer: &dyn Signer, o: &Options, room: usize) -> Result<String> {
    let cert = signer.certificate();
    let name = display_name(cert.tbs_certificate().subject());
    let now = chrono::Local::now();
    let given = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let (reason, location) = (given(&o.reason), given(&o.location));

    let form = {
        let catalog = tx.catalog_id()?;
        tx.child(catalog, "AcroForm", dictionary! { "Fields" => Vec::<Object>::new() })?
    };
    let known = fields::all(tx);
    let (field_name, field, widget) = match &o.field {
        Some(n) => {
            let f = known
                .get(n)
                .filter(|f| f.kind == "Sig")
                .ok_or_else(|| Error::NotFound(format!("There is no signature field called \"{n}\".")))?;
            if fields::signature(tx, f).is_some() {
                return Err(Error::Signature("That signature field is already signed.".into()));
            }
            (n.clone(), f.id, f.widget())
        }
        None => {
            let n = (1..).map(|i| format!("Signature{i}")).find(|n| !known.contains_key(n)).unwrap_or_default();
            let id = new_field(tx, form, &n, o)?;
            (n, id, id)
        }
    };

    if let Some((page, rect)) = fields::place(tx, widget) {
        let page = st::page(tx, page)?;
        let rotate = st::geometry(tx, page).rotate;
        let dn = cert.tbs_certificate().subject().to_string();
        let shown = now.format("%Y-%m-%d %H:%M:%S %:z").to_string();
        let details =
            Details { name: &name, dn: &dn, date: &shown, reason: reason.as_deref(), location: location.as_deref() };
        let look = o.appearance.draw(tx, &rect, rotate, &details)?;
        let d = tx.dict_mut(widget)?;
        d.set("AP", dictionary! { "N" => look });
        d.remove(b"AS");
    }

    let catalog = tx.catalog_id()?;
    let mut references: Vec<Object> = vec![];
    if let Some(level) = o.certify {
        references.push(
            dictionary! {
                "Type" => "SigRef", "TransformMethod" => "DocMDP",
                "TransformParams" => dictionary! { "Type" => "TransformParams", "P" => level as i64, "V" => "1.2" } }
            .into(),
        );
    }
    if o.lock {
        let lock = tx.add(dictionary! { "Type" => "SigFieldLock", "Action" => "All" });
        tx.dict_mut(field)?.set("Lock", lock);
    }
    // A field may arrive with instructions about what signing it locks.
    let lock = st::dict(tx, tx.get_dictionary(field).map_err(Error::pdf)?, "Lock").cloned();
    if let Some(l) = lock {
        let mut params = dictionary! { "Type" => "TransformParams", "V" => "1.2" };
        for k in ["Action", "Fields", "P"] {
            if let Some(v) = st::get(tx, &l, k) {
                params.set(k, v.clone());
            }
        }
        references.push(
            dictionary! {
                "Type" => "SigRef", "TransformMethod" => "FieldMDP", "Data" => catalog, "TransformParams" => params }
            .into(),
        );
    }

    let sub = if o.format == Format::Cades { "ETSI.CAdES.detached" } else { "adbe.pkcs7.detached" };
    let mut sig = dictionary! { "Type" => "Sig", "Filter" => "Adobe.PPKLite", "SubFilter" => sub };
    for (k, v) in placeholder(room).iter() {
        sig.set(k.clone(), v.clone());
    }
    let zone = now.format("%:z").to_string().replace(':', "'");
    sig.set("M", text::string(&format!("D:{}{zone}'", now.format("%Y%m%d%H%M%S"))));
    sig.set("Name", text::string(&name));
    for (k, v) in [("Reason", reason), ("Location", location), ("ContactInfo", given(&o.contact))] {
        if let Some(v) = v {
            sig.set(k, text::string(&v));
        }
    }
    if !references.is_empty() {
        sig.set("Reference", references);
    }
    let sig = tx.add(sig);
    tx.dict_mut(field)?.set("V", sig);
    tx.dict_mut(form)?.set("SigFlags", 3);
    if o.certify.is_some() {
        let perms = tx.child(catalog, "Perms", Dictionary::new())?;
        tx.dict_mut(perms)?.set("DocMDP", sig);
    }
    Ok(field_name)
}

fn new_field(tx: &mut Tx, form: ObjectId, name: &str, o: &Options) -> Result<ObjectId> {
    let page = st::page(tx, o.page)?;
    let rect = o.rect.unwrap_or_default();
    if o.rect.is_some() && (rect.width() < 4.0 || rect.height() < 4.0) {
        return Err(Error::Invalid("The area for the signature is too small.".into()));
    }
    let mut d = dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => text::string(name),
        // Print, locked.
        "F" => 132, "P" => page, "Rect" => st::rect_object(&rect) };
    let rotate = st::geometry(tx, page).rotate;
    if rotate != 0 {
        d.set("MK", dictionary! { "R" => rotate as i64 });
    }
    let id = tx.add(d);
    let append = |list: Option<&Vec<Object>>| {
        let mut v = list.cloned().unwrap_or_default();
        v.push(id.into());
        v
    };
    // Lists may be shared between pages, so each gets its own copy.
    let annots = append(st::array(tx, tx.get_dictionary(page).map_err(Error::pdf)?, "Annots"));
    tx.dict_mut(page)?.set("Annots", annots);
    let list = append(st::array(tx, tx.get_dictionary(form).map_err(Error::pdf)?, "Fields"));
    tx.dict_mut(form)?.set("Fields", list);
    Ok(id)
}

fn placeholder(room: usize) -> Dictionary {
    dictionary! {
        "ByteRange" => vec![Object::Integer(0), WIDE.into(), WIDE.into(), WIDE.into()],
        "Contents" => Object::String(vec![0; room], StringFormat::Hexadecimal) }
}

/// The CMS message for the file around the placeholder.
fn signature(signer: &dyn Signer, o: &Options, before: &[u8], after: &[u8]) -> Result<Vec<u8>> {
    let kind = KeyKind::of(signer.certificate())
        .ok_or_else(|| Error::Unsupported("Feiye can sign with RSA, P-256 and P-384 keys only.".into()))?;
    let digest = kind.hash().digest(&[before, after]);
    let fetch = |signature: &[u8]| timestamp::request(o.timestamp_url.as_deref().unwrap_or_default(), signature);
    let stamp: Option<cms::Stamp> = o.timestamp_url.as_ref().map(|_| &fetch as cms::Stamp);
    cms::sign(signer, &digest, o.format, stamp)
}

/// Adds a document timestamp (ISO 32000-2, 12.8.5): a timestamp authority confirms that this
/// exact file existed now. It names no signer and needs no certificate.
pub fn timestamp(w: &mut WorkingDoc, url: &str) -> Result<Vec<u8>> {
    let password = w.security().map(|s| s.password.clone());
    let base = protect::seal(w, SaveStyle::Incremental)?;
    let mut work = WorkingDoc::open(base, password.as_deref())?;
    if verify::certification(work.doc()?) == Some(1) {
        return Err(Error::Signature("This document was certified with no changes allowed, so a timestamp cannot be added.".into()));
    }
    let mut room = 16 * 1024;
    for _ in 0..3 {
        let field = work.edit("Timestamp", |tx| {
            let catalog = tx.catalog_id()?;
            let form = tx.child(catalog, "AcroForm", dictionary! { "Fields" => Vec::<Object>::new() })?;
            let known = fields::all(tx);
            let name = (1..).map(|i| format!("Timestamp{i}")).find(|n| !known.contains_key(n)).unwrap_or_default();
            let field = new_field(tx, form, &name, &Options::default())?;
            let mut d = dictionary! { "Type" => "DocTimeStamp", "Filter" => "Adobe.PPKLite", "SubFilter" => "ETSI.RFC3161" };
            for (k, v) in placeholder(room).iter() {
                d.set(k.clone(), v.clone());
            }
            let value = tx.add(d);
            tx.dict_mut(field)?.set("V", value);
            tx.dict_mut(form)?.set("SigFlags", 3);
            Ok(name)
        })?;
        let mut out = protect::seal(&mut work, SaveStyle::Incremental)?;
        work.undo()?;
        match fill(&mut out, room, |a, b| timestamp::request(url, &[a, b].concat()))? {
            Ok(()) => {
                check_result(&out, password.as_deref(), &field)?;
                return Ok(out);
            }
            Err(needed) => room = needed + 1024,
        }
    }
    Err(Error::Signature("The timestamp is too large.".into()))
}

/// Has `make` sign the file around the placeholder and puts the result in it.
/// `Ok(Err(n))` when the signature needs `n` bytes.
fn fill(out: &mut [u8], room: usize, make: impl Fn(&[u8], &[u8]) -> Result<Vec<u8>>) -> Result<std::result::Result<(), usize>> {
    let lost = || Error::Signature("The signature could not be placed in the file.".into());
    // The exact bytes the writer produced for the two entries.
    let mut text = Vec::new();
    Writer::write_object(&mut text, &placeholder(room).into())?;
    let needle = text.strip_prefix(b"<<").and_then(|t| t.strip_suffix(b">>")).ok_or_else(lost)?;
    let at = out.windows(needle.len()).rposition(|w| w == needle).ok_or_else(lost)?;
    let open = needle.iter().position(|b| *b == b'[').ok_or_else(lost)?;
    let close = needle.iter().position(|b| *b == b']').ok_or_else(lost)?;
    let hex = needle.iter().position(|b| *b == b'<').ok_or_else(lost)?;

    let start = at + hex;
    let end = at + needle.len();
    let range = format!("[0 {start} {end} {}", out.len() - end);
    let width = close - open;
    if range.len() > width {
        return Err(Error::Signature("This file is too large to sign.".into()));
    }
    out[at + open..at + close].copy_from_slice(format!("{range:<width$}").as_bytes());

    let message = make(&out[..start], &out[end..])?;
    if message.len() > room {
        return Ok(Err(message.len()));
    }
    for (i, b) in message.iter().enumerate() {
        out[start + 1 + 2 * i..start + 3 + 2 * i].copy_from_slice(format!("{b:02X}").as_bytes());
    }
    Ok(Ok(()))
}

/// Empties a signature field so it can be signed again.
pub fn clear(tx: &mut Tx, field: &str) -> Result<()> {
    let known = fields::all(tx);
    let f = known
        .get(field)
        .filter(|f| f.kind == "Sig")
        .ok_or_else(|| Error::NotFound(format!("There is no signature field called \"{field}\".")))?;
    let value = tx.get_dictionary(f.id).ok().and_then(|d| d.get(b"V").and_then(Object::as_reference).ok());
    if fields::signature(tx, f).is_none() {
        return Err(Error::NotFound("That field is not signed.".into()));
    }
    tx.dict_mut(f.id)?.remove(b"V");
    tx.dict_mut(f.widget())?.remove(b"AP");
    let catalog = tx.catalog_id()?;
    let certifies = st::dict(tx, tx.catalog().map_err(Error::pdf)?, "Perms")
        .is_some_and(|p| value.is_some() && p.get(b"DocMDP").and_then(Object::as_reference).ok() == value);
    if certifies {
        let perms = tx.child(catalog, "Perms", Dictionary::new())?;
        tx.dict_mut(perms)?.remove(b"DocMDP");
    }
    if let Some(v) = value {
        tx.remove(v);
    }
    let others = fields::all(tx).values().any(|f| fields::signature(tx, f).is_some());
    if !others {
        let form = tx.child(catalog, "AcroForm", Dictionary::new())?;
        tx.dict_mut(form)?.set("SigFlags", 1);
    }
    Ok(())
}
