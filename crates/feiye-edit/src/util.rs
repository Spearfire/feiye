use lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, Tx};
use std::collections::HashSet;

const MAX_DEPTH: u32 = 64;

/// Turns the optional `pages` argument into valid, unique indexes in the given order.
pub fn selection(pages: Option<&[usize]>, count: usize) -> Result<Vec<usize>> {
    let Some(p) = pages else { return Ok((0..count).collect()) };
    let mut seen = HashSet::new();
    let mut out = vec![];
    for &i in p {
        if i >= count {
            return Err(Error::NotFound(format!("There is no page {}.", i + 1)));
        }
        if seen.insert(i) {
            out.push(i);
        }
    }
    if out.is_empty() {
        return Err(Error::Invalid("Select at least one page.".into()));
    }
    Ok(out)
}

/// `"12 0"`, the form object ids have outside this crate.
pub fn id_string(id: ObjectId) -> String {
    format!("{} {}", id.0, id.1)
}
pub fn parse_id(s: &str) -> Option<ObjectId> {
    let (a, b) = s.split_once(' ')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// True when `test` holds for any nested value of `o` (references are not followed).
pub fn any(o: &Object, test: &impl Fn(&Object) -> bool) -> bool {
    fn go(o: &Object, test: &impl Fn(&Object) -> bool, depth: u32) -> bool {
        test(o)
            || depth < MAX_DEPTH
                && match o {
                    Object::Array(a) => a.iter().any(|o| go(o, test, depth + 1)),
                    Object::Dictionary(d) => d.iter().any(|(_, o)| go(o, test, depth + 1)),
                    Object::Stream(s) => s.dict.iter().any(|(_, o)| go(o, test, depth + 1)),
                    _ => false,
                }
    }
    go(o, test, 0)
}

/// Visits every nested value, outermost first.
pub fn walk_mut(o: &mut Object, f: &mut impl FnMut(&mut Object)) {
    fn go(o: &mut Object, f: &mut impl FnMut(&mut Object), depth: u32) {
        f(o);
        if depth >= MAX_DEPTH {
            return;
        }
        match o {
            Object::Array(a) => a.iter_mut().for_each(|o| go(o, f, depth + 1)),
            Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| go(o, f, depth + 1)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| go(o, f, depth + 1)),
            _ => {}
        }
    }
    go(o, f, 0)
}

/// Removes objects and every reference to them. A dangling reference would silently start
/// pointing at something else once a later rewrite reuses the number.
pub fn remove_objects(tx: &mut Tx, gone: &HashSet<ObjectId>) -> Result<()> {
    if gone.is_empty() {
        return Ok(());
    }
    let hit = |o: &Object| matches!(o, Object::Reference(id) if gone.contains(id));
    let touched: Vec<ObjectId> =
        tx.objects.iter().filter(|(id, o)| !gone.contains(id) && any(o, &hit)).map(|(id, _)| *id).collect();
    for id in touched {
        walk_mut(tx.get_mut(id)?, &mut |o| match o {
            Object::Dictionary(d) => remove_keys(d, &hit),
            Object::Stream(s) => remove_keys(&mut s.dict, &hit),
            o if hit(o) => *o = Object::Null,
            _ => {}
        });
    }
    for id in gone {
        tx.remove(*id);
    }
    Ok(())
}

pub fn remove_keys(d: &mut Dictionary, test: &impl Fn(&Object) -> bool) {
    let keys: Vec<Vec<u8>> = d.iter().filter(|(_, v)| test(v)).map(|(k, _)| k.clone()).collect();
    for k in keys {
        d.remove(&k);
    }
}

/// References and inline dictionaries in a page's `/Annots`.
pub fn annots(doc: &Document, page: ObjectId) -> Vec<Object> {
    doc.get_dictionary(page).ok().and_then(|p| st::array(doc, p, "Annots")).cloned().unwrap_or_default()
}

/// The page's own copy of its resources: they may be inherited or shared with other pages.
pub fn own_resources(doc: &Document, page: ObjectId) -> Dictionary {
    st::inherited(doc, page, "Resources").and_then(st::as_dict).cloned().unwrap_or_default()
}

/// Merges `extra` into `res`, category by category, resolving indirect categories first.
pub fn merge_resources(doc: &Document, res: &mut Dictionary, extra: &Dictionary) {
    for (category, entries) in extra.iter() {
        let Ok(entries) = entries.as_dict() else { continue };
        let key = String::from_utf8_lossy(category).into_owned();
        let mut merged = st::dict(doc, res, &key).cloned().unwrap_or_default();
        for (k, v) in entries.iter() {
            merged.set(k.clone(), v.clone());
        }
        res.set(category.clone(), merged);
    }
}

/// Stream references of a page's `/Contents`.
pub fn content_streams(doc: &Document, page: ObjectId) -> Vec<ObjectId> {
    let refs = |a: &[Object]| a.iter().filter_map(|o| o.as_reference().ok()).collect();
    match doc.get_dictionary(page).ok().and_then(|p| p.get(b"Contents").ok()) {
        Some(Object::Array(a)) => refs(a),
        Some(Object::Reference(id)) => match doc.get_object(*id) {
            Ok(Object::Array(a)) => refs(a),
            Ok(Object::Stream(_)) => vec![*id],
            _ => vec![],
        },
        _ => vec![],
    }
}

/// Decoded stream data. Undecodable streams read as empty, as viewers do.
pub fn stream_data(doc: &Document, id: ObjectId) -> Vec<u8> {
    const MAX: usize = 512 << 20;
    match doc.get_object(id) {
        Ok(Object::Stream(s)) => s.get_plain_content_with_limit(MAX).unwrap_or_default(),
        _ => vec![],
    }
}

pub fn compressed(dict: Dictionary, data: Vec<u8>) -> lopdf::Stream {
    let mut s = lopdf::Stream::new(dict, data);
    let _ = s.compress();
    s
}

pub fn refs(ids: &[ObjectId]) -> Vec<Object> {
    ids.iter().map(|id| Object::Reference(*id)).collect()
}
