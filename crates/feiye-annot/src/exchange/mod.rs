//! Exchanging comments with other programs as FDF or XFDF.

mod fdf;
mod objects;
mod xfdf;
mod xml;

pub use xml::{entity, escape};

use crate::dict as x;
use crate::edit::{append_annots, ensure_drawn, raw_annots, set_annots, unique_name};
use crate::model::Kind;
use serde::Deserialize;
use feiye_core::{Error, Result};
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use feiye_doc::Tx;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Xfdf,
    Fdf,
}

/// Writes all comments. `source` is the PDF's file name. Returns the file and how many
/// comments it holds, replies included.
pub fn export(doc: &Document, format: Format, source: &str) -> Result<(Vec<u8>, usize)> {
    match format {
        Format::Xfdf => Ok(xfdf::export(doc, source)),
        Format::Fdf => fdf::export(doc, source),
    }
}

/// Adds comments from an FDF or XFDF file. Comments that are already here (same unique name,
/// same page) are brought up to date instead of duplicated. Returns how many were read.
pub fn import(tx: &mut Tx, bytes: &[u8]) -> Result<usize> {
    let head = &bytes[..bytes.len().min(1024)];
    let has = |needle: &[u8]| head.windows(needle.len()).any(|w| w == needle);
    if has(b"%FDF-") {
        fdf::import(tx, bytes)
    } else if has(b"<\0") || has(b"\0<") || has(b"<") {
        xfdf::import(tx, bytes)
    } else {
        Err(Error::Invalid("This is not an FDF or XFDF comment file.".into()))
    }
}

/// Everything an exchange file carries for a page: comments, review marks and pop-ups.
fn exportable<'a>(doc: &'a Document, page: ObjectId) -> impl Iterator<Item = x::Entry<'a>> + 'a {
    x::entries(doc, page).into_iter().filter(|e| is_exchangeable(doc, e.dict))
}
fn is_exchangeable(doc: &Document, d: &Dictionary) -> bool {
    match x::kind(doc, d) {
        Some(Kind::Other) => false,
        Some(_) => true,
        None => x::subtype(doc, d) == "Popup",
    }
}
/// Counts what a person would call a comment.
fn is_comment(doc: &Document, d: &Dictionary) -> bool {
    x::subtype(doc, d) != "Popup" && !x::is_state(doc, d) && !x::is_group_member(doc, d)
}

/// Finds or creates the object an incoming comment is written to.
struct Slots {
    pages: Vec<ObjectId>,
    named: HashMap<(usize, String), ObjectId>,
    scanned: HashSet<usize>,
    added: BTreeMap<usize, Vec<ObjectId>>,
    written: Vec<(usize, ObjectId)>,
}

impl Slots {
    fn new(doc: &Document) -> Slots {
        Slots {
            pages: st::pages(doc),
            named: HashMap::new(),
            scanned: HashSet::new(),
            added: BTreeMap::new(),
            written: vec![],
        }
    }
    /// `None` when the document has no such page.
    fn take(&mut self, tx: &mut Tx, page: usize, name: Option<&str>) -> Option<ObjectId> {
        let page_id = *self.pages.get(page)?;
        if self.scanned.insert(page) {
            for e in x::entries(tx, page_id) {
                if let (Some(id), Some(n)) = (e.id, st::text(tx, e.dict, "NM")) {
                    self.named.entry((page, n)).or_insert(id);
                }
            }
        }
        if let Some(id) = name.and_then(|n| self.named.get(&(page, n.to_string()))) {
            return Some(*id);
        }
        let id = tx.reserve();
        self.added.entry(page).or_default().push(id);
        if let Some(n) = name {
            self.named.insert((page, n.to_string()), id);
        }
        Some(id)
    }
    fn find(&self, page: usize, name: &str) -> Option<ObjectId> {
        self.named.get(&(page, name.to_string())).copied()
    }
    /// Stores a comment, without anything that could run or reach out.
    fn put(&mut self, tx: &mut Tx, page: usize, id: ObjectId, mut d: Dictionary) {
        for key in ["A", "AA", "PA", "StructParent", "Page", "OC", "Dest"] {
            d.remove(key.as_bytes());
        }
        if x::subtype(tx, &d) != "Popup" {
            d.remove(b"Parent");
        }
        d.set("Type", "Annot");
        d.set("P", self.pages[page]);
        if !d.has(b"NM") {
            d.set("NM", Object::string_literal(unique_name()));
        }
        tx.set(id, d);
        self.written.push((page, id));
    }
    /// Lists the new comments on their pages and draws those that came without a picture.
    fn finish(self, tx: &mut Tx) -> Result<usize> {
        for (page, ids) in &self.added {
            let ids: Vec<ObjectId> = ids.iter().copied().filter(|id| tx.objects.contains_key(id)).collect();
            append_annots(tx, self.pages[*page], &ids)?;
        }
        let mut count = 0;
        for (page, id) in self.written {
            let geo = st::geometry(tx, self.pages[page]);
            let Ok(d) = tx.get_dictionary(id) else { continue };
            if !is_exchangeable(tx, d) {
                continue;
            }
            count += is_comment(tx, d) as usize;
            if x::subtype(tx, d) != "Popup" {
                ensure_drawn(tx, id, &geo)?;
            }
        }
        for page in self.scanned {
            drop_stray_popups(tx, self.pages[page])?;
        }
        Ok(count)
    }
}

/// Updating a comment that came with a new pop-up leaves its previous one without a purpose.
fn drop_stray_popups(tx: &mut Tx, page: ObjectId) -> Result<()> {
    let stray: HashSet<ObjectId> = x::entries(tx, page)
        .iter()
        .filter(|e| x::subtype(tx, e.dict) == "Popup")
        .filter(|e| {
            let owner = x::reference(e.dict, "Parent").and_then(|p| tx.get_dictionary(p).ok());
            owner.and_then(|o| x::reference(o, "Popup")).is_some_and(|p| Some(p) != e.id)
        })
        .filter_map(|e| e.id)
        .collect();
    if stray.is_empty() {
        return Ok(());
    }
    let mut list = raw_annots(tx, page);
    list.retain(|o| !o.as_reference().is_ok_and(|id| stray.contains(&id)));
    set_annots(tx, page, list)?;
    stray.into_iter().for_each(|id| tx.remove(id));
    Ok(())
}
