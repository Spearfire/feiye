use lopdf::{Dictionary, Document, Object, ObjectId};
use core_engine::{Error, PageGeometry, Rect, Result};
use std::collections::BTreeSet;

pub fn resolve<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map(|(_, o)| o).unwrap_or(&Object::Null)
}

pub fn get<'a>(doc: &'a Document, dict: &'a Dictionary, key: &str) -> Option<&'a Object> {
    let o = resolve(doc, dict.get(key.as_bytes()).ok()?);
    (!matches!(o, Object::Null)).then_some(o)
}

pub fn as_dict(o: &Object) -> Option<&Dictionary> {
    match o {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}
pub fn dict<'a>(doc: &'a Document, d: &'a Dictionary, key: &str) -> Option<&'a Dictionary> {
    as_dict(get(doc, d, key)?)
}
pub fn array<'a>(doc: &'a Document, d: &'a Dictionary, key: &str) -> Option<&'a Vec<Object>> {
    get(doc, d, key)?.as_array().ok()
}
pub fn number(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    }
}
pub fn num(doc: &Document, d: &Dictionary, key: &str) -> Option<f64> {
    number(get(doc, d, key)?)
}
pub fn int(doc: &Document, d: &Dictionary, key: &str) -> Option<i64> {
    num(doc, d, key).map(|n| n as i64)
}
pub fn name(doc: &Document, d: &Dictionary, key: &str) -> Option<String> {
    get(doc, d, key)?.as_name().ok().map(|n| String::from_utf8_lossy(n).into_owned())
}
pub fn text(doc: &Document, d: &Dictionary, key: &str) -> Option<String> {
    crate::text::of(get(doc, d, key)?)
}
pub fn numbers(doc: &Document, o: &Object) -> Vec<f64> {
    match resolve(doc, o) {
        Object::Array(a) => a.iter().filter_map(|o| number(resolve(doc, o))).collect(),
        _ => vec![],
    }
}
pub fn rect(doc: &Document, d: &Dictionary, key: &str) -> Option<Rect> {
    match numbers(doc, get(doc, d, key)?)[..] {
        [a, b, c, e] => Some(Rect::new(a, b, c, e)),
        _ => None,
    }
}
pub fn rect_object(r: &Rect) -> Object {
    Object::Array([r.x0, r.y0, r.x1, r.y1].map(real).to_vec())
}
pub fn real(v: f64) -> Object {
    if v.fract() == 0.0 && v.abs() < 1e9 {
        Object::Integer(v as i64)
    } else {
        Object::Real((v * 1e4).round() / 1e4)
    }
}
pub fn exact(v: f64) -> Object {
    if v.fract() == 0.0 { real(v) } else { Object::Real(v) }
}
pub fn name_object(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}

pub fn pages(doc: &Document) -> Vec<ObjectId> {
    doc.page_iter().collect()
}
pub fn page(doc: &Document, index: usize) -> Result<ObjectId> {
    doc.page_iter().nth(index).ok_or_else(|| Error::NotFound(format!("There is no page {}", index + 1)))
}

pub fn inherited<'a>(doc: &'a Document, page: ObjectId, key: &str) -> Option<&'a Object> {
    let mut node = doc.get_dictionary(page).ok()?;
    for _ in 0..64 {
        if let Some(o) = get(doc, node, key) {
            return Some(o);
        }
        node = dict(doc, node, "Parent")?;
    }
    None
}

pub fn page_box(doc: &Document, page: ObjectId, key: &str) -> Option<Rect> {
    match numbers(doc, inherited(doc, page, key)?)[..] {
        [a, b, c, d] => Some(Rect::new(a, b, c, d)).filter(|r| !r.is_empty()),
        _ => None,
    }
}

pub fn geometry(doc: &Document, page: ObjectId) -> PageGeometry {
    let media = page_box(doc, page, "MediaBox").unwrap_or(Rect::new(0.0, 0.0, 612.0, 792.0));
    let crop = page_box(doc, page, "CropBox").and_then(|c| c.intersect(&media)).unwrap_or(media);
    let rotate = inherited(doc, page, "Rotate").and_then(number).unwrap_or(0.0) as i32;
    let unit = doc.get_dictionary(page).ok().and_then(|p| num(doc, p, "UserUnit")).filter(|u| u.is_finite() && *u > 0.0);
    PageGeometry { unit: unit.unwrap_or(1.0), ..PageGeometry::new(crop, rotate) }
}

pub fn walk_tree<'a>(doc: &'a Document, root: &'a Dictionary, leaf: &str, f: &mut impl FnMut(&'a Object, &'a Object)) {
    fn go<'a>(
        doc: &'a Document,
        node: &'a Dictionary,
        leaf: &str,
        depth: u32,
        seen: &mut BTreeSet<ObjectId>,
        f: &mut impl FnMut(&'a Object, &'a Object),
    ) {
        if let Some(items) = array(doc, node, leaf) {
            for pair in items.chunks_exact(2) {
                f(resolve(doc, &pair[0]), &pair[1]);
            }
        }
        if depth < 32 {
            for kid in array(doc, node, "Kids").into_iter().flatten() {
                if kid.as_reference().is_ok_and(|id| !seen.insert(id)) {
                    continue;
                }
                if let Some(k) = as_dict(resolve(doc, kid)) {
                    go(doc, k, leaf, depth + 1, seen, f);
                }
            }
        }
    }
    go(doc, root, leaf, 0, &mut BTreeSet::new(), f)
}

pub fn signature_references<'a>(doc: &'a Document, sig: &'a Dictionary, method: &str) -> Vec<&'a Dictionary> {
    let refs = array(doc, sig, "Reference").into_iter().flatten().filter_map(|o| as_dict(resolve(doc, o)));
    refs.filter(|r| name(doc, r, "TransformMethod").as_deref() == Some(method)).collect()
}

pub fn certifies(doc: &Document, sig: &Dictionary) -> Option<u8> {
    let r = *signature_references(doc, sig, "DocMDP").first()?;
    let level = dict(doc, r, "TransformParams").and_then(|p| int(doc, p, "P")).unwrap_or(2);
    Some(if (1..=3).contains(&level) { level as u8 } else { 1 })
}

pub fn certified_level(doc: &Document) -> Option<u8> {
    let sig = dict(doc, dict(doc, doc.catalog().ok()?, "Perms")?, "DocMDP")?;
    Some(certifies(doc, sig).unwrap_or(2))
}
pub fn is_signed(doc: &Document) -> bool {
    let signature = |d: &Dictionary| d.has(b"ByteRange") && d.has(b"Contents");
    doc.objects.values().filter_map(as_dict).any(|d| {
        signature(d) || d.get(b"V").ok().and_then(as_dict).is_some_and(signature)
    })
}
