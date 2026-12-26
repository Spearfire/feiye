//! Walking the form field tree.

use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use std::collections::{BTreeMap, HashSet};

pub struct Field {
    pub id: ObjectId,
    pub kind: String,
    /// Separate widget annotations; empty when field and widget share one dictionary.
    pub kids: Vec<ObjectId>,
}

impl Field {
    /// The first annotation that shows this field.
    pub fn widget(&self) -> ObjectId {
        self.kids.first().copied().unwrap_or(self.id)
    }
}

pub fn form(doc: &Document) -> Option<&Dictionary> {
    st::dict(doc, doc.catalog().ok()?, "AcroForm")
}

/// Terminal fields by full name.
pub fn all(doc: &Document) -> BTreeMap<String, Field> {
    let mut out = BTreeMap::new();
    let Some(roots) = form(doc).and_then(|f| st::array(doc, f, "Fields")) else { return out };
    // (object, name so far, inherited type)
    let mut queue: Vec<(ObjectId, String, Option<String>)> =
        roots.iter().rev().filter_map(|o| Some((o.as_reference().ok()?, String::new(), None))).collect();
    let mut seen = HashSet::new();
    while let Some((id, prefix, kind)) = queue.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Ok(d) = doc.get_dictionary(id) else { continue };
        let name = match (st::text(doc, d, "T"), prefix.is_empty()) {
            (Some(t), true) => t,
            (Some(t), false) => format!("{prefix}.{t}"),
            (None, _) => prefix,
        };
        let kind = st::name(doc, d, "FT").or(kind);
        let kids: Vec<ObjectId> =
            st::array(doc, d, "Kids").into_iter().flatten().filter_map(|k| k.as_reference().ok()).collect();
        let names_kids = |k: &ObjectId| doc.get_dictionary(*k).is_ok_and(|d| d.has(b"T"));
        if kids.iter().any(names_kids) {
            queue.extend(kids.into_iter().rev().map(|k| (k, name.clone(), kind.clone())));
        } else {
            // Two fields with one name must both be seen: a hidden duplicate is suspicious.
            let mut key = name.clone();
            while out.contains_key(&key) {
                key.push('\u{200B}');
            }
            out.insert(key, Field { id, kind: kind.unwrap_or_default(), kids });
        }
    }
    out
}

/// The signature dictionary a field holds.
pub fn signature<'a>(doc: &'a Document, f: &Field) -> Option<&'a Dictionary> {
    if f.kind != "Sig" {
        return None;
    }
    st::dict(doc, doc.get_dictionary(f.id).ok()?, "V")
}

/// Zero-based page and rectangle of a widget.
pub fn place(doc: &Document, widget: ObjectId) -> Option<(usize, feiye_core::Rect)> {
    let d = doc.get_dictionary(widget).ok()?;
    let r = st::rect(doc, d, "Rect").filter(|r| !r.is_empty())?;
    let named = d.get(b"P").and_then(Object::as_reference).ok();
    let pages = st::pages(doc);
    let holds = |p: &ObjectId| {
        let Ok(p) = doc.get_dictionary(*p) else { return false };
        st::array(doc, p, "Annots").is_some_and(|a| a.iter().any(|o| *o == Object::Reference(widget)))
    };
    let index = named.and_then(|n| pages.iter().position(|p| *p == n)).or_else(|| pages.iter().position(holds))?;
    Some((index, r))
}
