//! Removing what nobody sees and storing equal things once.

use super::each_dict;
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::Hasher;

pub fn remove_key(doc: &mut Document, key: &[u8]) {
    each_dict(doc, &mut |d| {
        d.remove(key);
    });
}

/// Private data of other programs, alternate images, and fonts and images that a page lists
/// but never draws (typical for files made by splitting larger ones).
pub fn remove_unused(doc: &mut Document) {
    remove_key(doc, b"PieceInfo");
    remove_key(doc, b"Alternates");
    for page in st::pages(doc) {
        if let Some(res) = used_resources(doc, page) {
            if let Ok(d) = doc.get_dictionary_mut(page) {
                d.set("Resources", res);
            }
        }
    }
}

/// The page's resources without unused entries, or None when nothing can be dropped safely.
fn used_resources(doc: &Document, page: ObjectId) -> Option<Dictionary> {
    let res = st::inherited(doc, page, "Resources").and_then(st::as_dict)?;
    let data = doc.get_page_content_with_limit(page, crate::MAX_INFLATE).ok()?;
    let content = Content::decode(&data).ok()?;
    let mut used: BTreeSet<Vec<u8>> = BTreeSet::new();
    for op in &content.operations {
        if let ("Do" | "Tf", Some(Object::Name(n))) = (op.operator.as_str(), op.operands.first()) {
            used.insert(n.clone());
        }
    }
    let mut out = res.clone();
    let mut dropped = false;
    for kind in ["XObject", "Font"] {
        let Some(entries) = st::dict(doc, res, kind) else { continue };
        // Forms and Type 3 glyphs without their own resources borrow the page's.
        let borrows = entries.iter().filter(|(n, _)| used.contains(*n)).any(|(_, o)| {
            st::as_dict(st::resolve(doc, o)).is_some_and(|d| {
                let sub = st::name(doc, d, "Subtype");
                matches!(sub.as_deref(), Some("Form" | "Type3")) && !d.has(b"Resources")
            })
        });
        if borrows {
            return None;
        }
        let mut kept = Dictionary::new();
        for (k, v) in entries.iter() {
            if used.contains(k) {
                kept.set(k.clone(), v.clone());
            } else {
                dropped = true;
            }
        }
        out.set(kind, kept);
    }
    dropped.then_some(out)
}

fn sharable(o: &Object) -> bool {
    let kind = |d: &Dictionary| d.get(b"Type").and_then(Object::as_name).unwrap_or_default().to_vec();
    match o {
        // Small appearance streams belong to one comment or field and get edited in place.
        Object::Stream(s) => {
            let form = s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Form");
            !form || s.content.len() > 2048
        }
        Object::Dictionary(d) => matches!(kind(d).as_slice(), b"Font" | b"FontDescriptor" | b"ExtGState" | b"Encoding"),
        Object::Array(a) => a.first().is_some_and(|n| {
            n.as_name().is_ok_and(|n| {
                [&b"ICCBased"[..], b"Indexed", b"Separation", b"DeviceN", b"CalRGB", b"CalGray", b"Lab"].contains(&n)
            })
        }),
        _ => false,
    }
}

fn fingerprint(o: &Object) -> u64 {
    let mut h = DefaultHasher::new();
    let mut head = vec![];
    match o {
        Object::Stream(s) => {
            let _ = lopdf::Writer::write_object(&mut head, &Object::Dictionary(s.dict.clone()));
            h.write(&s.content);
        }
        o => {
            let _ = lopdf::Writer::write_object(&mut head, o);
        }
    }
    h.write(&head);
    h.finish()
}

/// Points all references to one copy of equal streams, fonts and colour spaces. Repeats
/// because merging two font files makes the fonts around them equal.
pub fn share_duplicates(doc: &mut Document) {
    for _ in 0..6 {
        let mut first: HashMap<u64, Vec<ObjectId>> = HashMap::new();
        let mut moved: HashMap<ObjectId, ObjectId> = HashMap::new();
        for (id, o) in doc.objects.iter().filter(|(_, o)| sharable(o)) {
            let same = first.entry(fingerprint(o)).or_default();
            match same.iter().find(|k| doc.objects.get(k) == Some(o)) {
                Some(k) => {
                    moved.insert(*id, *k);
                }
                None => same.push(*id),
            }
        }
        if moved.is_empty() {
            return;
        }
        let fix = |o: &mut Object| {
            if let Object::Reference(id) = o {
                if let Some(new) = moved.get(id) {
                    *id = *new;
                }
            }
        };
        doc.traverse_objects(fix);
        moved.keys().for_each(|id| {
            doc.objects.remove(id);
        });
    }
}
