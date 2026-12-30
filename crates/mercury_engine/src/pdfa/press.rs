use super::{icc, Problems};
use crate::optimize::each_dict;
use atlas_engine::structure as st;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::BTreeSet;

/// A press gets pages only: no links, and nothing that is drawn on top of them.
pub fn pages(doc: &mut Document, problems: &mut Problems) {
    if let Ok(c) = doc.catalog_mut() {
        c.remove(b"AcroForm");
    }
    for page in st::pages(doc) {
        let list = doc.get_dictionary(page).ok().and_then(|p| st::array(doc, p, "Annots")).into_iter().flatten();
        let kinds = list.filter_map(|a| st::name(doc, st::as_dict(st::resolve(doc, a))?, "Subtype"));
        if kinds.into_iter().any(|k| !matches!(k.as_str(), "Link" | "Popup")) {
            problems.insert("It has comments or form fields. Flatten them first.".into());
        }
        let media = st::page_box(doc, page, "MediaBox").unwrap_or(core_engine::Rect::new(0.0, 0.0, 612.0, 792.0));
        let area = |k: &str| st::page_box(doc, page, k).and_then(|b| b.intersect(&media));
        let crop = area("CropBox").unwrap_or(media);
        let trim = area("TrimBox").or(area("ArtBox")).unwrap_or(crop);
        let bleed = area("BleedBox").map(|b| b.union(&trim));
        let Ok(p) = doc.get_dictionary_mut(page) else { continue };
        p.remove(b"Annots");
        p.remove(b"ArtBox");
        p.set("MediaBox", st::rect_object(&media));
        p.set("CropBox", st::rect_object(&crop.union(&bleed.unwrap_or(trim))));
        p.set("TrimBox", st::rect_object(&trim));
        match bleed {
            Some(b) => p.set("BleedBox", st::rect_object(&b)),
            None => {
                p.remove(b"BleedBox");
            }
        }
    }
}

/// Says what screen colors mean, since the profile of the press only explains the inks.
pub fn colors(doc: &mut Document, profile: &[u8]) {
    let mut srgb = Stream::new(dictionary! { "N" => 3, "Alternate" => "DeviceRGB" }, icc::srgb());
    let _ = srgb.compress();
    let srgb: Object = vec!["ICCBased".into(), doc.add_object(srgb).into()].into();

    let own: BTreeSet<ObjectId> = doc
        .objects
        .iter()
        .filter(|(_, o)| {
            let same = |s: &Stream| s.get_plain_content_with_limit(profile.len() + 1).is_ok_and(|p| p == profile);
            o.as_stream().is_ok_and(|s| s.dict.has(b"N") && same(s))
        })
        .map(|(id, _)| *id)
        .collect();
    doc.objects.values_mut().for_each(|o| plain(o, &own, 0));

    let mut resources: BTreeSet<ObjectId> = BTreeSet::new();
    let mut spaces: BTreeSet<ObjectId> = BTreeSet::new();
    let mut explain = |d: &mut Dictionary| match d.get_mut(b"ColorSpace") {
        Ok(Object::Dictionary(s)) => {
            if !s.has(b"DefaultRGB") {
                s.set("DefaultRGB", srgb.clone());
            }
        }
        Ok(Object::Reference(id)) => {
            spaces.insert(*id);
        }
        _ => d.set("ColorSpace", dictionary! { "DefaultRGB" => srgb.clone() }),
    };
    each_dict(doc, &mut |d| {
        match d.get_mut(b"Resources") {
            Ok(Object::Dictionary(r)) => explain(r),
            Ok(Object::Reference(id)) => {
                resources.insert(*id);
            }
            _ => {}
        }
        let group = d.get(b"S").and_then(Object::as_name).is_ok_and(|n| n == b"Transparency");
        if group && d.get(b"CS").and_then(Object::as_name).is_ok_and(|n| n == b"DeviceRGB") {
            d.set("CS", srgb.clone());
        }
    });
    for id in resources {
        if let Ok(d) = doc.get_dictionary_mut(id) {
            explain(d);
        }
    }
    for id in spaces {
        if let Ok(d) = doc.get_dictionary_mut(id) {
            if !d.has(b"DefaultRGB") {
                d.set("DefaultRGB", srgb.clone());
            }
        }
    }
}

/// Colors that carry the profile of the press itself are the plain inks.
fn plain(o: &mut Object, own: &BTreeSet<ObjectId>, depth: u32) {
    if depth > 100 {
        return;
    }
    let is_own = |a: &[Object]| {
        matches!(a, [Object::Name(n), Object::Reference(id)] if n == b"ICCBased" && own.contains(id))
    };
    match o {
        Object::Array(a) if is_own(a) => *o = st::name_object("DeviceCMYK"),
        Object::Array(a) => a.iter_mut().for_each(|o| plain(o, own, depth + 1)),
        Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| plain(o, own, depth + 1)),
        Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| plain(o, own, depth + 1)),
        _ => {}
    }
}
