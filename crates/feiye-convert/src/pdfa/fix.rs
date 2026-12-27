//! Changes that make a file conform without altering what its pages show.

use super::Problems;
use crate::optimize::each_dict;
use lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_core::{Error, Result};
use feiye_doc::structure as st;
use std::collections::BTreeSet;

const INTENTS: [&[u8]; 4] = [b"RelativeColorimetric", b"AbsoluteColorimetric", b"Perceptual", b"Saturation"];

fn allowed_action(doc: &Document, d: &Dictionary) -> bool {
    match st::name(doc, d, "S").as_deref() {
        Some("GoTo" | "GoToR" | "GoToE" | "Thread" | "URI" | "SubmitForm") => true,
        Some("Named") => {
            matches!(st::name(doc, d, "N").as_deref(), Some("NextPage" | "PrevPage" | "FirstPage" | "LastPage"))
        }
        _ => false,
    }
}

/// Document-level entries: scripts, dynamic forms, layer settings.
pub fn catalog(doc: &mut Document, problems: &mut Problems) -> Result<()> {
    let root = doc.catalog().map_err(Error::pdf)?.clone();
    let attached = st::dict(doc, &root, "Names").and_then(|n| st::dict(doc, n, "EmbeddedFiles")).is_some();
    if attached || root.has(b"Collection") || root.has(b"AF") {
        problems.insert("It has file attachments. Save and remove them first.".into());
    }
    let xfa = st::dict(doc, &root, "AcroForm").is_some_and(|f| f.has(b"XFA"));
    if xfa && st::get(doc, &root, "NeedsRendering").is_some_and(|o| o == &Object::Boolean(true)) {
        problems.insert("It is a dynamic XFA form, which has no fixed pages.".into());
    }
    let open = st::get(doc, &root, "OpenAction").and_then(st::as_dict).is_some_and(|a| !allowed_action(doc, a));

    let mut names = st::dict(doc, &root, "Names").cloned();
    if let Some(n) = &mut names {
        n.remove(b"JavaScript");
        n.remove(b"AlternatePresentations");
    }
    let mut form = st::dict(doc, &root, "AcroForm").cloned();
    if let Some(f) = &mut form {
        f.remove(b"XFA");
        f.remove(b"NeedAppearances");
    }
    let layers = st::dict(doc, &root, "OCProperties").cloned().map(|p| self::layers(doc, p));

    let c = doc.catalog_mut().map_err(Error::pdf)?;
    for k in ["AA", "Requirements", "NeedsRendering", "Perms", "Version", "Metadata", "OutputIntents", "Legal"] {
        c.remove(k.as_bytes());
    }
    if open {
        c.remove(b"OpenAction");
    }
    for (k, v) in [("Names", names), ("AcroForm", form), ("OCProperties", layers)] {
        if let Some(v) = v {
            c.set(k, v);
        }
    }
    Ok(())
}

/// Every layer configuration needs a name, must not switch layers automatically, and has to
/// list all layers when it lists any.
fn layers(doc: &Document, mut p: Dictionary) -> Dictionary {
    let all: Vec<ObjectId> =
        st::array(doc, &p, "OCGs").into_iter().flatten().filter_map(|o| o.as_reference().ok()).collect();
    let tidy = |mut d: Dictionary, n: usize| {
        d.remove(b"AS");
        if st::text(doc, &d, "Name").is_none_or(|n| n.is_empty()) {
            d.set("Name", Object::string_literal(format!("Layers {n}")));
        }
        if let Some(order) = st::array(doc, &d, "Order").cloned() {
            let mut listed = BTreeSet::new();
            fn walk(doc: &Document, o: &Object, out: &mut BTreeSet<ObjectId>, depth: u32) {
                if let Ok(id) = o.as_reference() {
                    out.insert(id);
                }
                if let (Object::Array(a), true) = (st::resolve(doc, o), depth < 16) {
                    a.iter().for_each(|o| walk(doc, o, out, depth + 1));
                }
            }
            order.iter().for_each(|o| walk(doc, o, &mut listed, 0));
            let missing = all.iter().filter(|id| !listed.contains(id)).map(|id| Object::Reference(*id));
            d.set("Order", order.iter().cloned().chain(missing).collect::<Vec<_>>());
        }
        d
    };
    if let Some(d) = st::dict(doc, &p, "D").cloned() {
        p.set("D", tidy(d, 1));
    }
    if let Some(list) = st::array(doc, &p, "Configs").cloned() {
        let list: Vec<Object> = list
            .iter()
            .enumerate()
            .filter_map(|(i, c)| Some(tidy(st::as_dict(st::resolve(doc, c))?.clone(), i + 2).into()))
            .collect();
        p.set("Configs", list);
    }
    p
}

pub fn objects(doc: &mut Document, problems: &mut Problems) {
    let bad_actions: BTreeSet<ObjectId> = doc
        .objects
        .iter()
        .filter(|(_, o)| st::as_dict(o).is_some_and(|d| d.has(b"S") && !allowed_action(doc, d) && is_action(doc, d)))
        .map(|(id, _)| *id)
        .collect();
    let forbidden = |o: &Object| match o {
        Object::Reference(id) => bad_actions.contains(id),
        Object::Dictionary(d) => {
            let kind = d.get(b"S").and_then(Object::as_name).unwrap_or_default();
            let target = d.get(b"N").and_then(Object::as_name).unwrap_or_default();
            match kind {
                b"GoTo" | b"GoToR" | b"GoToE" | b"Thread" | b"URI" | b"SubmitForm" => false,
                b"Named" => !matches!(target, b"NextPage" | b"PrevPage" | b"FirstPage" | b"LastPage"),
                _ => true,
            }
        }
        _ => false,
    };
    let fonts: Vec<ObjectId> = cid_fonts_without_map(doc);
    each_dict(doc, &mut |d| {
        d.remove(b"AA");
        d.remove(b"PresSteps");
        d.remove(b"Metadata");
        // Incomplete glyph lists are forbidden, absent ones are not.
        d.remove(b"CIDSet");
        if d.has_type(b"FontDescriptor") {
            d.remove(b"CharSet");
        }
        let is_annotation = d.has(b"Rect") && d.has(b"Subtype");
        if d.get(b"A").is_ok_and(|a| forbidden(a)) && (is_annotation || d.has(b"Title")) {
            d.remove(b"A");
        }
        let next = match d.get(b"Next") {
            Ok(Object::Array(a)) if d.has(b"S") => a.iter().any(forbidden),
            Ok(o) if d.has(b"S") => forbidden(o),
            _ => false,
        };
        if next {
            d.remove(b"Next");
        }
        let sub = d.get(b"Subtype").and_then(Object::as_name).unwrap_or_default().to_vec();
        match sub.as_slice() {
            b"Image" => {
                for k in ["Alternates", "OPI", "Interpolate"] {
                    d.remove(k.as_bytes());
                }
                if d.get(b"Intent").and_then(Object::as_name).is_ok_and(|n| !INTENTS.contains(&n)) {
                    d.remove(b"Intent");
                }
            }
            b"Form" => {
                for k in ["OPI", "PS", "Subtype2", "Ref"] {
                    d.remove(k.as_bytes());
                }
            }
            _ => {}
        }
        if d.has_type(b"ExtGState")
            || (!d.has(b"Type") && (d.has(b"ca") || d.has(b"CA") || d.has(b"SMask")) && sub.is_empty())
        {
            for k in ["TR", "TR2", "HTP", "HT"] {
                d.remove(k.as_bytes());
            }
            if d.get(b"RI").and_then(Object::as_name).is_ok_and(|n| !INTENTS.contains(&n)) {
                d.remove(b"RI");
            }
        }
    });
    for id in fonts {
        if let Ok(d) = doc.get_dictionary_mut(id) {
            d.set("CIDToGIDMap", st::name_object("Identity"));
        }
    }
    for o in doc.objects.values_mut() {
        let Object::Stream(s) = o else { continue };
        if s.dict.has(b"F") || s.dict.has(b"FFilter") {
            problems.insert("Part of its content is stored in another file.".into());
        }
        if s.filters().is_ok_and(|f| f.contains(&&b"LZWDecode"[..])) {
            match s.get_plain_content_with_limit(crate::MAX_INFLATE) {
                Ok(data) => {
                    s.set_plain_content(data);
                    s.allows_compression = true;
                    let _ = s.compress();
                }
                Err(_) => {
                    problems.insert("It uses LZW compression that cannot be decoded.".into());
                }
            }
        }
    }
    annotations(doc, problems);
}

fn is_action(doc: &Document, d: &Dictionary) -> bool {
    let kind = st::name(doc, d, "S").unwrap_or_default();
    d.has_type(b"Action")
        || matches!(
            kind.as_str(),
            "JavaScript"
                | "Launch"
                | "Sound"
                | "Movie"
                | "ResetForm"
                | "ImportData"
                | "Hide"
                | "SetOCGState"
                | "Rendition"
                | "Trans"
                | "GoTo3DView"
                | "Named"
                | "RichMediaExecute"
        ) && !d.has_type(b"StructElem")
}

fn cid_fonts_without_map(doc: &Document) -> Vec<ObjectId> {
    let wanted = |d: &Dictionary| {
        st::name(doc, d, "Subtype").as_deref() == Some("CIDFontType2")
            && !d.has(b"CIDToGIDMap")
            && st::dict(doc, d, "FontDescriptor").is_some_and(|f| f.has(b"FontFile2"))
    };
    doc.objects.iter().filter(|(_, o)| st::as_dict(o).is_some_and(wanted)).map(|(id, _)| *id).collect()
}

fn annotations(doc: &mut Document, problems: &mut Problems) {
    const HIDDEN: i64 = 1 | 2 | 32 | 256;
    const PRINT: i64 = 4;
    for page in st::pages(doc) {
        let Some(list) = doc.get_dictionary(page).ok().and_then(|p| st::array(doc, p, "Annots")).cloned() else {
            continue;
        };
        let mut fixed: Vec<Object> = vec![];
        for entry in list {
            let Some(old) = st::as_dict(st::resolve(doc, &entry)) else { continue };
            let sub = st::name(doc, old, "Subtype").unwrap_or_default();
            match sub.as_str() {
                "3D" | "Sound" | "Screen" | "Movie" | "RichMedia" => {
                    problems.insert("It contains sound, video or 3D content.".into());
                }
                "FileAttachment" => {
                    problems.insert("It has file attachments. Save and remove them first.".into());
                }
                _ => {}
            }
            let mut d = old.clone();
            let flags = st::int(doc, old, "F").unwrap_or(0);
            if sub != "Popup" {
                if flags & HIDDEN != 0 {
                    problems.insert("It has hidden comments or form fields.".into());
                }
                d.set("F", flags | PRINT);
            }
            let area = st::rect(doc, old, "Rect").unwrap_or_default();
            match st::dict(doc, old, "AP") {
                Some(ap) => {
                    let mut only = Dictionary::new();
                    if let Ok(n) = ap.get(b"N") {
                        only.set("N", n.clone());
                    }
                    d.set("AP", only);
                }
                None if matches!(sub.as_str(), "Popup" | "Link") || area.is_empty() => {}
                None => {
                    problems
                        .insert("Some comments or form fields have no stored appearance. Flatten them first.".into());
                }
            }
            match entry {
                Object::Reference(id) => {
                    doc.objects.insert(id, d.into());
                    fixed.push(entry);
                }
                _ => fixed.push(d.into()),
            }
        }
        if let Ok(p) = doc.get_dictionary_mut(page) {
            p.set("Annots", fixed);
        }
    }
}

/// Pages must carry their resources themselves, and so must forms.
pub fn resources(doc: &mut Document) {
    let mut seen = BTreeSet::new();
    for page in st::pages(doc) {
        let res = match st::inherited(doc, page, "Resources") {
            Some(o) => st::as_dict(o).cloned().unwrap_or_default(),
            None => Dictionary::new(),
        };
        let mut open = vec![res.clone()];
        while let Some(outer) = open.pop() {
            let forms: Vec<ObjectId> = st::dict(doc, &outer, "XObject")
                .into_iter()
                .flat_map(|x| x.iter())
                .filter_map(|(_, o)| o.as_reference().ok())
                .filter(|id| {
                    doc.get_dictionary(*id).is_ok() || doc.get_object(*id).is_ok_and(|o| o.as_stream().is_ok())
                })
                .collect();
            for id in forms {
                let Ok(Object::Stream(s)) = doc.get_object_mut(id) else { continue };
                if !s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Form") || !seen.insert(id) {
                    continue;
                }
                if !s.dict.has(b"Resources") {
                    s.dict.set("Resources", outer.clone());
                }
                // Forms inside this one look here first.
                let own = doc.get_object(id).ok().and_then(st::as_dict).and_then(|d| st::dict(doc, d, "Resources")).cloned();
                open.extend(own);
            }
        }
        if let Ok(p) = doc.get_dictionary_mut(page) {
            p.set("Resources", res);
        }
    }
}
