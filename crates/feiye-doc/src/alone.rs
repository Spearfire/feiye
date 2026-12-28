//! One page by itself, small enough to be drawn again and again.

use crate::structure as st;
use feiye_core::{Error, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};

/// A document of one page in which every object keeps its number. `shape` may take things off the
/// page first; only what is left is copied.
pub fn alone(doc: &Document, page: ObjectId, shape: impl FnOnce(&mut Dictionary)) -> Result<Vec<u8>> {
    let mut d = doc.get_dictionary(page).map_err(Error::pdf)?.clone();
    for k in ["Resources", "MediaBox", "CropBox", "Rotate"] {
        if let Some(o) = st::inherited(doc, page, k) {
            d.set(k, o.clone());
        }
    }
    let (tree, catalog) = ((doc.max_id + 1, 0), (doc.max_id + 2, 0));
    d.set("Parent", tree);
    for k in [&b"B"[..], b"AA", b"Thumb", b"PieceInfo", b"Metadata"] {
        d.remove(k);
    }
    shape(&mut d);

    let mut root = dictionary! { "Type" => "Catalog", "Pages" => tree };
    // Which layers are on is a matter of the whole document.
    if let Some(layers) = doc.catalog().ok().and_then(|c| c.get(b"OCProperties").ok()) {
        root.set("OCProperties", layers.clone());
    }
    // Fields that came without an appearance are drawn from what the form says about all of them.
    if let Some(form) = doc.catalog().ok().and_then(|c| st::dict(doc, c, "AcroForm")) {
        let mut form = form.clone();
        for k in [&b"Fields"[..], b"XFA", b"CO"] {
            form.remove(k);
        }
        root.set("AcroForm", form);
    }
    let mut out = Document::with_version("1.7");
    let mut next = vec![];
    references(&Object::Dictionary(d.clone()), &mut next);
    references(&Object::Dictionary(root.clone()), &mut next);
    out.objects.insert(page, d.into());
    out.objects.insert(tree, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] }.into());
    out.objects.insert(catalog, root.into());
    while let Some(id) = next.pop() {
        if out.objects.contains_key(&id) {
            continue;
        }
        let Some(o) = doc.objects.get(&id) else { continue };
        let mut o = o.clone();
        if let Object::Dictionary(d) = &mut o {
            // Links and fields lead to other pages, and from there to everything.
            if matches!(d.get(b"Type").and_then(Object::as_name), Ok(b"Page" | b"Pages")) {
                continue;
            }
            if d.has(b"T") {
                d.remove(b"Kids");
            }
        }
        references(&o, &mut next);
        out.objects.insert(id, o);
    }
    out.max_id = doc.max_id + 2;
    out.trailer.set("Root", catalog);
    let mut bytes = vec![];
    out.save_to(&mut bytes)?;
    Ok(bytes)
}

fn references(o: &Object, out: &mut Vec<ObjectId>) {
    match o {
        Object::Reference(id) => out.push(*id),
        Object::Array(a) => a.iter().for_each(|o| references(o, out)),
        Object::Dictionary(d) => d.iter().for_each(|(_, o)| references(o, out)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, o)| references(o, out)),
        _ => {}
    }
}