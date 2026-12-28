use crate::append::{build_section, last_startxref};
use lopdf::{Dictionary, Document, EncryptionState, LoadOptions, Object, ObjectId, SaveOptions};
use feiye_core::{Error, Result};
use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::{Arc, Mutex};

const MAX_UNDO: usize = 200;

/// The protected file as it was opened. Holding the key material means a save can keep
/// both passwords working even though only one of them was ever typed.
#[derive(Debug, Clone)]
pub struct SealedSource {
    pub state: EncryptionState,
    /// First element of `/ID`; older encryption mixes it into the key.
    pub file_id: Vec<u8>,
    /// The bytes on disk, still encrypted. Signatures cover these, not the working copy.
    pub original: Arc<Vec<u8>>,
}

/// Protection the user chose for the next save.
#[derive(Clone)]
pub struct NewProtection {
    pub open_password: String,
    pub owner_password: String,
    /// Raw `/P` value.
    pub permissions: i32,
    pub aes128: bool,
    pub encrypt_metadata: bool,
}

impl std::fmt::Debug for NewProtection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewProtection").field("permissions", &self.permissions).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub enum SecurityChange {
    Protect(NewProtection),
    Remove,
}

/// Security the file had when opened, so saving can put the same protection back.
#[derive(Debug, Clone)]
pub struct ReuseSecurity {
    /// Present when the file arrived protected.
    pub source: Option<SealedSource>,
    /// Replaces the protection the file came with.
    pub change: Option<SecurityChange>,
    /// `change` has not reached the disk yet.
    pub pending: bool,
    /// Password the user typed (may be empty).
    pub password: String,
    /// Raw `/P` value.
    pub permissions: i32,
    /// True when the password opened the file with owner rights.
    pub owner: bool,
    /// The original `/Encrypt` dictionary.
    pub encrypt: Dictionary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveStyle {
    /// Original bytes plus appended changes. Required for signed files.
    Incremental,
    /// Everything reachable, rewritten with object streams. Drops old revisions.
    Compact,
}

enum Change {
    /// Appended section: objects before/after, plus the bytes that were added.
    Delta {
        base_len: usize,
        tail: Vec<u8>,
        objects: Vec<(ObjectId, Option<Object>, Option<Object>)>,
        trailer: (Dictionary, Dictionary),
        max_id: (u32, u32),
    },
    /// Whole-file replacement.
    Full { before: Arc<Vec<u8>>, after: Arc<Vec<u8>> },
}

struct Step {
    label: String,
    change: Change,
    before: State,
    after: State,
}

/// Names what the document contains, so that work done for it can be recognised after an undo.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    /// Different after every edit, the same again when it is undone.
    pub version: u64,
    /// Differs whenever a page might read differently.
    pub text: u64,
    /// Pages that look different from the rest of this state, because only they were changed.
    pub looks: Arc<BTreeMap<usize, u64>>,
}

impl State {
    /// Equal numbers mean that the page looks the same.
    pub fn look(&self, page: usize) -> u64 {
        self.looks.get(&page).copied().unwrap_or(self.text)
    }
}

pub struct WorkingDoc {
    bytes: Arc<Vec<u8>>,
    /// Parsed on first structural access; opening a file never waits for it.
    parsed: Option<Document>,
    security: Option<ReuseSecurity>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    revision: u64,
    /// The version on disk.
    saved: Option<u64>,
    /// Content was destroyed (redaction, sanitising): old revisions must never reach disk.
    purge: bool,
    /// `bytes` still holds destroyed content in an earlier section.
    residue: bool,
    /// What [`WorkingDoc::bytes`] gives out meanwhile, and the revision it belongs to.
    clean: Mutex<Option<(u64, Arc<Vec<u8>>)>>,
    next_revision: u64,
    state: State,
}

/// A changed copy of a document, to be checked before it takes over.
pub struct Draft {
    doc: Document,
    bytes: Arc<Vec<u8>>,
}

impl Draft {
    /// For looking at it. The content that was removed is still in there, out of use.
    pub fn display_bytes(&self) -> Arc<Vec<u8>> {
        self.bytes.clone()
    }
}

impl WorkingDoc {
    /// Takes the file as is. Encrypted files are decrypted into memory and need `password`
    /// (empty string tries the "no open password" case).
    pub fn open(bytes: Vec<u8>, password: Option<&str>) -> Result<Self> {
        Self::open_shared(Arc::new(bytes), password)
    }

    /// Like [`WorkingDoc::open`], for bytes that something else uses as well.
    pub fn open_shared(bytes: Arc<Vec<u8>>, password: Option<&str>) -> Result<Self> {
        let mut w = WorkingDoc {
            bytes: strip_leading_junk(bytes),
            parsed: None,
            security: None,
            undo: vec![],
            redo: vec![],
            revision: 0,
            saved: Some(0),
            purge: false,
            residue: false,
            clean: Default::default(),
            next_revision: 1,
            state: State::default(),
        };
        if looks_encrypted(&w.bytes) {
            w.open_encrypted(password.unwrap_or(""), password.is_some())?;
        }
        Ok(w)
    }

    fn open_encrypted(&mut self, password: &str, given: bool) -> Result<()> {
        let options = LoadOptions { password: Some(password.to_string()), ..Default::default() };
        let mut doc = match Document::load_mem_with_options(&self.bytes, options) {
            Ok(d) => d,
            Err(lopdf::Error::Decryption(lopdf::encryption::DecryptionError::IncorrectPassword))
            | Err(lopdf::Error::InvalidPassword) => {
                return Err(if given && !password.is_empty() { Error::BadPassword } else { Error::PasswordRequired })
            }
            Err(e) => return Err(Error::pdf(e)),
        };
        // `/Encrypt` appeared in the bytes but not in the live trailer.
        let Some((encrypt, owner)) = encryption_facts(&doc, password) else {
            self.parsed = Some(doc);
            return Ok(());
        };
        let permissions = encrypt.get(b"P").and_then(Object::as_i64).unwrap_or(-1) as i32;
        let source = doc.encryption_state.take().map(|state| SealedSource {
            state,
            file_id: crate::structure::array(&doc, &doc.trailer, "ID")
                .and_then(|a| a.first()?.as_str().ok())
                .unwrap_or_default()
                .to_vec(),
            original: self.bytes.clone(),
        });
        self.security = Some(ReuseSecurity {
            source,
            change: None,
            pending: false,
            password: password.to_string(),
            permissions,
            owner,
            encrypt,
        });
        self.bytes = Arc::new(serialize(&mut doc, SaveStyle::Incremental)?);
        self.parsed = None;
        Ok(())
    }

    /// Plain (decrypted) bytes of the current state, without anything that was destroyed.
    pub fn bytes(&self) -> Arc<Vec<u8>> {
        if !self.residue {
            return self.bytes.clone();
        }
        let mut clean = self.clean.lock().unwrap_or_else(|e| e.into_inner());
        if clean.as_ref().is_none_or(|c| c.0 != self.revision) {
            let doc = self.parsed.clone().or_else(|| Document::load_mem(&self.bytes).ok());
            // Nothing is better than what must not get out.
            let bytes = doc.and_then(|mut d| serialize(&mut d, SaveStyle::Compact).ok()).unwrap_or_default();
            *clean = Some((self.revision, Arc::new(bytes)));
        }
        clean.as_ref().unwrap().1.clone()
    }
    /// For drawing only: may still hold destroyed content, out of use. Never write this anywhere.
    pub fn display_bytes(&self) -> Arc<Vec<u8>> {
        self.bytes.clone()
    }
    /// Changes on every edit, undo and redo.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Comes back to an earlier value when changes are undone.
    pub fn state(&self) -> State {
        self.state.clone()
    }
    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.state.version)
    }
    pub fn security(&self) -> Option<&ReuseSecurity> {
        self.security.as_ref()
    }
    pub fn set_security(&mut self, s: Option<ReuseSecurity>) {
        self.security = s;
    }
    pub fn must_purge(&self) -> bool {
        self.purge
    }
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|s| s.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|s| s.label.as_str())
    }
    /// Every step that is remembered, oldest first, and how many of them are in the document now.
    pub fn history(&self) -> (Vec<&str>, usize) {
        let steps = self.undo.iter().chain(self.redo.iter().rev());
        (steps.map(|s| s.label.as_str()).collect(), self.undo.len())
    }
    /// Undoes or redoes until `steps` of [`WorkingDoc::history`] are in the document.
    pub fn go_to(&mut self, steps: usize) -> Result<()> {
        while self.undo.len() > steps {
            self.undo()?;
        }
        while self.undo.len() < steps && self.redo()?.is_some() {}
        Ok(())
    }

    pub fn doc(&mut self) -> Result<&Document> {
        if self.parsed.is_none() {
            let mut doc = Document::load_mem(&self.bytes).map_err(Error::pdf)?;
            // The encryption entry is not part of the plain copy, but its number stays taken.
            if let Some(id) = self.security.as_ref().and_then(|s| s.source.as_ref()?.state.encrypt_object_id()) {
                doc.max_id = doc.max_id.max(id.0);
            }
            self.parsed = Some(doc);
        }
        Ok(self.parsed.as_ref().unwrap())
    }

    /// A damaged or rebuilt cross-reference table cannot be appended to; write a clean one first.
    fn normalise(&mut self) -> Result<()> {
        self.doc()?;
        let doc = self.parsed.as_mut().unwrap();
        let clean = doc.xref_recovery.is_none()
            && last_startxref(&self.bytes).is_some_and(|x| x > 0 && x < self.bytes.len());
        if !clean {
            self.bytes = Arc::new(serialize(doc, SaveStyle::Incremental)?);
            doc.xref_recovery = None;
        }
        Ok(())
    }

    /// Runs one undoable edit. On error everything is rolled back.
    /// An edit that touches nothing leaves no undo step.
    pub fn edit<T>(&mut self, label: &str, f: impl FnOnce(&mut Tx) -> Result<T>) -> Result<T> {
        self.normalise()?;
        let doc = self.parsed.as_mut().unwrap();
        let trailer_before = doc.trailer.clone();
        let max_before = doc.max_id;
        let mut tx = Tx { doc, before: BTreeMap::new() };
        let result = f(&mut tx);
        let before = tx.before;
        let rollback = |doc: &mut Document, before: BTreeMap<ObjectId, Option<Object>>| {
            for (id, old) in before {
                put(doc, id, old);
            }
            doc.trailer = trailer_before.clone();
            doc.max_id = max_before;
        };
        let value = match result {
            Ok(v) => v,
            Err(e) => {
                rollback(doc, before);
                return Err(e);
            }
        };
        if before.is_empty() && doc.trailer == trailer_before {
            return Ok(value);
        }
        let changed: Vec<_> = before.keys().map(|id| (*id, doc.objects.get(id))).collect();
        let tail = match build_section(&self.bytes, &doc.trailer, &changed, doc.max_id, None) {
            Ok(t) => t,
            Err(e) => {
                rollback(doc, before);
                return Err(e);
            }
        };
        let objects: Vec<_> = before.into_iter().map(|(id, old)| (id, old, doc.objects.get(&id).cloned())).collect();
        let small = doc.trailer == trailer_before && objects.iter().all(|(_, old, new)| beside_text(old, new));
        let pages = small.then(|| pages_showing(doc, &objects));
        let change = Change::Delta {
            base_len: self.bytes.len(),
            tail: tail.clone(),
            objects,
            trailer: (trailer_before, doc.trailer.clone()),
            max_id: (max_before, doc.max_id),
        };
        append(&mut self.bytes, &tail);
        self.push(label, change, pages);
        Ok(value)
    }

    /// First half of destroying content: `f` works on a copy, which can then be looked at.
    pub fn draft(&mut self, f: impl FnOnce(&mut Document) -> Result<()>) -> Result<Draft> {
        self.normalise()?;
        let now = self.parsed.as_ref().unwrap();
        let mut doc = now.clone();
        f(&mut doc)?;
        // What nothing refers to any more must not linger.
        doc.prune_objects();
        let changed = differences(now, &doc);
        let list: Vec<_> = changed.iter().map(|id| (*id, doc.objects.get(id))).collect();
        let tail = build_section(&self.bytes, &doc.trailer, &list, doc.max_id, None)?;
        let mut bytes = Vec::with_capacity(self.bytes.len() + tail.len());
        bytes.extend_from_slice(&self.bytes);
        bytes.extend_from_slice(&tail);
        Ok(Draft { doc, bytes: Arc::new(bytes) })
    }

    /// Second half: the draft takes over as one undoable step, after `last` has worked on it.
    /// From now on, previous revisions can never be written to disk again.
    pub fn adopt(&mut self, label: &str, draft: Draft, last: impl FnOnce(&mut Tx) -> Result<()>) -> Result<()> {
        let Draft { mut doc, bytes } = draft;
        drop(bytes);
        last(&mut Tx { doc: &mut doc, before: BTreeMap::new() })?;
        let mut old = self.parsed.take().ok_or_else(|| Error::Invalid("The document changed meanwhile.".into()))?;
        let changed = differences(&old, &doc);
        let list: Vec<_> = changed.iter().map(|id| (*id, doc.objects.get(id))).collect();
        let tail = match build_section(&self.bytes, &doc.trailer, &list, doc.max_id, None) {
            Ok(t) => t,
            Err(e) => {
                self.parsed = Some(old);
                return Err(e);
            }
        };
        let objects = changed.iter().map(|id| (*id, old.objects.remove(id), doc.objects.get(id).cloned())).collect();
        let change = Change::Delta {
            base_len: self.bytes.len(),
            tail: tail.clone(),
            objects,
            trailer: (old.trailer, doc.trailer.clone()),
            max_id: (old.max_id, doc.max_id),
        };
        append(&mut self.bytes, &tail);
        self.parsed = Some(doc);
        self.purge = true;
        self.residue = true;
        self.push(label, change, None);
        Ok(())
    }

    /// Edits that restructure the whole file (optimising, sanitising).
    /// With `purge`, previous revisions can never be written to disk again.
    pub fn rewrite<T>(
        &mut self,
        label: &str,
        purge: bool,
        f: impl FnOnce(&mut Document) -> Result<T>,
    ) -> Result<T> {
        self.doc()?;
        let mut doc = self.parsed.as_ref().unwrap().clone();
        let value = f(&mut doc)?;
        let after = serialize(&mut doc, SaveStyle::Compact)?;
        self.replace_bytes(label, after, purge);
        Ok(value)
    }

    /// Swaps in externally produced plain bytes as one undoable step.
    pub fn replace_bytes(&mut self, label: &str, after: Vec<u8>, purge: bool) {
        let after = Arc::new(after);
        let before = std::mem::replace(&mut self.bytes, after.clone());
        self.parsed = None;
        self.purge |= purge;
        self.push(label, Change::Full { before, after }, None);
    }

    /// `pages` lists the only pages that changed, when the text of the document did not.
    fn push(&mut self, label: &str, change: Change, pages: Option<Vec<usize>>) {
        // Numbers of revisions are never used twice, so neither are those of states.
        let new = self.next_revision;
        let before = self.state.clone();
        self.state = match pages {
            Some(list) => {
                let mut looks = before.looks.clone();
                Arc::make_mut(&mut looks).extend(list.into_iter().map(|p| (p, new)));
                State { version: new, text: before.text, looks }
            }
            None => State { version: new, text: new, looks: Default::default() },
        };
        self.undo.push(Step { label: label.to_string(), change, before, after: self.state.clone() });
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.bump();
    }
    fn bump(&mut self) {
        self.revision = self.next_revision;
        self.next_revision += 1;
    }

    /// Returns the label of the undone step.
    pub fn undo(&mut self) -> Result<Option<String>> {
        let Some(mut step) = self.undo.pop() else { return Ok(None) };
        match &mut step.change {
            Change::Delta { base_len, objects, trailer, max_id, .. } => {
                match Arc::get_mut(&mut self.bytes) {
                    Some(b) => b.truncate(*base_len),
                    None => self.bytes = Arc::new(self.bytes[..*base_len].to_vec()),
                }
                if let Some(doc) = self.parsed.as_mut() {
                    for (id, old, _) in objects.iter() {
                        put(doc, *id, old.clone());
                    }
                    doc.trailer = trailer.0.clone();
                    doc.max_id = max_id.0;
                }
            }
            Change::Full { before, .. } => {
                self.bytes = before.clone();
                self.parsed = None;
            }
        }
        let label = step.label.clone();
        self.state = step.before.clone();
        self.redo.push(step);
        self.bump();
        Ok(Some(label))
    }

    pub fn redo(&mut self) -> Result<Option<String>> {
        let Some(mut step) = self.redo.pop() else { return Ok(None) };
        match &mut step.change {
            Change::Delta { tail, objects, trailer, max_id, .. } => {
                append(&mut self.bytes, tail);
                if let Some(doc) = self.parsed.as_mut() {
                    for (id, _, new) in objects.iter() {
                        put(doc, *id, new.clone());
                    }
                    doc.trailer = trailer.1.clone();
                    doc.max_id = max_id.1;
                }
            }
            Change::Full { after, .. } => {
                self.bytes = after.clone();
                self.parsed = None;
            }
        }
        let label = step.label.clone();
        self.state = step.after.clone();
        self.undo.push(step);
        self.bump();
        Ok(Some(label))
    }

    /// Unencrypted bytes ready for disk. Purged documents are always compacted.
    pub fn export(&mut self, style: SaveStyle) -> Result<Vec<u8>> {
        if style == SaveStyle::Incremental && !self.purge {
            return Ok(self.bytes.as_ref().clone());
        }
        self.doc()?;
        let mut copy = self.parsed.as_ref().unwrap().clone();
        serialize(&mut copy, SaveStyle::Compact)
    }

    /// Keeps revision numbers increasing when a reopened file takes over from `old`.
    pub fn continue_from(&mut self, old: &WorkingDoc) {
        self.revision = old.next_revision;
        self.next_revision = self.revision + 1;
    }

    /// Call after a successful save. History is kept, so undo still works across saves.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.state.version);
        match self.security.as_mut() {
            Some(ReuseSecurity { change: Some(SecurityChange::Remove), .. }) => self.security = None,
            Some(s) => s.pending = false,
            None => {}
        }
    }
    /// Marks the document as never saved (new or recovered files).
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }
}

/// Objects that are new, gone or different.
fn differences(old: &Document, new: &Document) -> Vec<ObjectId> {
    let gone = old.objects.keys().filter(|id| !new.objects.contains_key(id));
    let other = new.objects.iter().filter(|(id, o)| old.objects.get(id) != Some(o)).map(|(id, _)| id);
    let mut all: Vec<ObjectId> = gone.chain(other).copied().collect();
    all.sort_unstable();
    all
}

/// Pages that were changed themselves or show a comment or field that was.
fn pages_showing(doc: &Document, changed: &[(ObjectId, Option<Object>, Option<Object>)]) -> Vec<usize> {
    let hit = |id: &ObjectId| changed.binary_search_by_key(id, |c| c.0).is_ok();
    let shows = |id: ObjectId| {
        let Some(d) = doc.get_dictionary(id).ok() else { return true };
        let Ok(annots) = d.get(b"Annots") else { return false };
        match crate::structure::resolve(doc, annots) {
            Object::Array(a) => a.iter().any(|o| o.as_reference().is_ok_and(|id| hit(&id))),
            _ => false,
        }
    };
    doc.page_iter().enumerate().filter(|(_, id)| hit(id) || shows(*id)).map(|(i, _)| i).collect()
}

/// The change adds an object, or touches a comment, a field or which of them a page has.
/// None of these is part of the text of a page.
fn beside_text(old: &Option<Object>, new: &Option<Object>) -> bool {
    let (Some(old), Some(new)) = (old, new) else { return old.is_none() };
    if old == new {
        return true;
    }
    let (Object::Dictionary(old), Object::Dictionary(new)) = (old, new) else { return false };
    let is = |d: &Dictionary, k: &[u8], v: &[u8]| d.get(k).and_then(Object::as_name).is_ok_and(|n| n == v);
    if is(old, b"Type", b"Page") && is(new, b"Type", b"Page") {
        let rest = |d: &Dictionary| {
            let mut d = d.clone();
            d.remove(b"Annots");
            d
        };
        return rest(old) == rest(new);
    }
    let marks = |d: &Dictionary| d.has(b"Subtype") && d.has(b"Rect") && !d.has(b"FontDescriptor");
    marks(old) && marks(new)
}

/// Lengthens the file. Whoever is still showing the old one keeps it, and nothing is copied twice.
fn append(bytes: &mut Arc<Vec<u8>>, tail: &[u8]) {
    if let Some(b) = Arc::get_mut(bytes) {
        return b.extend_from_slice(tail);
    }
    let mut longer = Vec::with_capacity(bytes.len() + tail.len());
    longer.extend_from_slice(bytes);
    longer.extend_from_slice(tail);
    *bytes = Arc::new(longer);
}

fn put(doc: &mut Document, id: ObjectId, o: Option<Object>) {
    match o {
        Some(o) => doc.objects.insert(id, o),
        None => doc.objects.remove(&id),
    };
}

pub(crate) fn serialize(doc: &mut Document, style: SaveStyle) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for k in [&b"Prev"[..], b"XRefStm"] {
        doc.trailer.remove(k);
    }
    match style {
        SaveStyle::Incremental => doc.save_to(&mut out)?,
        SaveStyle::Compact => {
            doc.prune_objects();
            // Object and cross-reference streams came with PDF 1.5.
            let new = doc.version.as_str() >= "1.5";
            if !new {
                doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
                doc.max_id = doc.objects.keys().map(|k| k.0).max().unwrap_or(0);
            }
            let modern = SaveOptions { use_object_streams: new, use_xref_streams: new, ..Default::default() };
            doc.save_with_options(&mut out, modern)?
        }
    }
    Ok(out)
}

fn strip_leading_junk(bytes: Arc<Vec<u8>>) -> Arc<Vec<u8>> {
    match bytes[..bytes.len().min(1024)].windows(5).position(|w| w == b"%PDF-") {
        Some(n) if n > 0 => Arc::new(bytes[n..].to_vec()),
        _ => bytes,
    }
}

fn looks_encrypted(bytes: &[u8]) -> bool {
    memchr::memmem::find(bytes, b"/Encrypt").is_some()
}

/// The original encryption dictionary and whether `password` carries owner rights.
fn encryption_facts(doc: &Document, password: &str) -> Option<(Dictionary, bool)> {
    let dict = doc.encryption_state.as_ref()?.encode().ok()?;
    // Password checks only need the trailer (for /ID) and an indirect /Encrypt.
    let mut probe = Document::new();
    probe.trailer = doc.trailer.clone();
    let id = probe.add_object(dict.clone());
    probe.trailer.set("Encrypt", id);
    let owner = probe.authenticate_owner_password(password).is_ok();
    Some((dict, owner))
}

/// One edit in progress. Reads go straight to the [`Document`] (via `Deref`);
/// writes go through these methods so the change can be saved and undone.
pub struct Tx<'a> {
    doc: &'a mut Document,
    before: BTreeMap<ObjectId, Option<Object>>,
}

impl Deref for Tx<'_> {
    type Target = Document;
    fn deref(&self) -> &Document {
        self.doc
    }
}

impl Tx<'_> {
    fn remember(&mut self, id: ObjectId) {
        if !self.before.contains_key(&id) {
            self.before.insert(id, self.doc.objects.get(&id).cloned());
        }
    }
    pub fn get_mut(&mut self, id: ObjectId) -> Result<&mut Object> {
        if !self.doc.objects.contains_key(&id) {
            return Err(Error::NotFound(format!("object {} {} is missing", id.0, id.1)));
        }
        self.remember(id);
        Ok(self.doc.objects.get_mut(&id).unwrap())
    }
    /// The dictionary of a dictionary or stream object.
    pub fn dict_mut(&mut self, id: ObjectId) -> Result<&mut Dictionary> {
        match self.get_mut(id)? {
            Object::Dictionary(d) => Ok(d),
            Object::Stream(s) => Ok(&mut s.dict),
            _ => Err(Error::Pdf(format!("object {} is not a dictionary", id.0))),
        }
    }
    pub fn add(&mut self, o: impl Into<Object>) -> ObjectId {
        let id = self.reserve();
        self.doc.objects.insert(id, o.into());
        id
    }
    /// An id to reference before its object exists. Fill it with [`Tx::set`].
    pub fn reserve(&mut self) -> ObjectId {
        self.doc.max_id += 1;
        let id = (self.doc.max_id, 0);
        self.before.insert(id, None);
        id
    }
    pub fn set(&mut self, id: ObjectId, o: impl Into<Object>) {
        self.remember(id);
        self.doc.objects.insert(id, o.into());
    }
    pub fn remove(&mut self, id: ObjectId) {
        self.remember(id);
        self.doc.objects.remove(&id);
    }
    pub fn trailer_mut(&mut self) -> &mut Dictionary {
        &mut self.doc.trailer
    }
    pub fn catalog_id(&self) -> Result<ObjectId> {
        self.doc.trailer.get(b"Root").and_then(Object::as_reference).map_err(Error::pdf)
    }
    pub fn catalog_mut(&mut self) -> Result<&mut Dictionary> {
        let id = self.catalog_id()?;
        self.dict_mut(id)
    }
    /// Makes `owner[key]` an indirect object (creating it from `default` when absent)
    /// and returns its id, so it can be edited on its own.
    pub fn child(&mut self, owner: ObjectId, key: &str, default: impl Into<Object>) -> Result<ObjectId> {
        let current = match self.doc.get_object(owner).map_err(Error::pdf)? {
            Object::Dictionary(d) => d.get(key.as_bytes()).ok().cloned(),
            Object::Stream(s) => s.dict.get(key.as_bytes()).ok().cloned(),
            _ => None,
        };
        let value = match current {
            Some(Object::Reference(id)) if self.doc.objects.contains_key(&id) => return Ok(id),
            Some(Object::Reference(_)) | Some(Object::Null) | None => default.into(),
            Some(o) => o,
        };
        let id = self.add(value);
        self.dict_mut(owner)?.set(key, Object::Reference(id));
        Ok(id)
    }
}
