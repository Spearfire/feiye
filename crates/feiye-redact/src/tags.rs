//! Accessibility tags can repeat redacted words as replacement text.

use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use std::collections::HashSet;

/// Removes replacement text from every element that contains one of the marks.
pub fn strip(doc: &mut Document, page: ObjectId, marks: &HashSet<(Option<ObjectId>, i64)>) {
    if marks.is_empty() {
        return;
    }
    let Some(root) = doc.catalog().ok().and_then(|c| c.get(b"StructTreeRoot").and_then(Object::as_reference).ok()) else {
        return;
    };
    let mut hit = HashSet::new();
    let mut seen = HashSet::new();
    // (element, page it inherits, ancestors)
    let mut queue: Vec<(ObjectId, Option<ObjectId>, Vec<ObjectId>)> = vec![(root, None, vec![])];
    while let Some((id, inherited, mut path)) = queue.pop() {
        if !seen.insert(id) || path.len() > 200 {
            continue;
        }
        let Ok(d) = doc.get_dictionary(id) else { continue };
        let on = d.get(b"Pg").and_then(Object::as_reference).ok().or(inherited);
        path.push(id);
        let kids: Vec<&Object> = match st::get(doc, d, "K") {
            Some(Object::Array(a)) => a.iter().collect(),
            Some(_) => d.get(b"K").into_iter().collect(),
            None => vec![],
        };
        for k in kids {
            let marked = |d: Option<&Dictionary>, mcid: i64| {
                let page_of = d.and_then(|d| d.get(b"Pg").and_then(Object::as_reference).ok()).or(on);
                match d.and_then(|d| d.get(b"Stm").and_then(Object::as_reference).ok()) {
                    Some(form) => marks.contains(&(Some(form), mcid)),
                    None => page_of.is_none_or(|p| p == page) && marks.contains(&(None, mcid)),
                }
            };
            let found = match st::resolve(doc, k) {
                Object::Integer(n) => marked(None, *n),
                Object::Dictionary(m) if m.has(b"MCID") => marked(Some(m), st::int(doc, m, "MCID").unwrap_or(-1)),
                Object::Dictionary(_) => {
                    if let Ok(r) = k.as_reference() {
                        queue.push((r, on, path.clone()));
                    }
                    false
                }
                _ => false,
            };
            if found {
                hit.extend(path.iter().copied());
            }
        }
    }
    for id in hit {
        if let Ok(d) = doc.get_dictionary_mut(id) {
            for k in [&b"ActualText"[..], b"Alt", b"E", b"T"] {
                d.remove(k);
            }
        }
    }
}
