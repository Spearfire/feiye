//! Where the bytes of a file go.

use lopdf::{Dictionary, Document, Object, ObjectId, Writer};
use serde::Serialize;
use feiye_doc::structure as st;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Category {
    pub category: &'static str,
    pub bytes: u64,
}

const OTHER: &str = "Other";
const OVERHEAD: &str = "File structure and earlier versions";

/// Bytes per category, largest first. The sum is the size of the file.
pub fn audit(doc: &Document, file_size: u64) -> Vec<Category> {
    let mut owner: BTreeMap<ObjectId, &'static str> = BTreeMap::new();
    // Things that say what they are.
    for (id, o) in &doc.objects {
        let Some(d) = st::as_dict(o) else { continue };
        let name = |k| st::name(doc, d, k).unwrap_or_default();
        let c = match (name("Type").as_str(), name("Subtype").as_str()) {
            (_, "Image") => "Images",
            ("Font" | "FontDescriptor" | "CMap", _) => "Fonts",
            ("Metadata", _) => "Metadata",
            ("EmbeddedFile" | "Filespec", _) => "Attachments",
            ("StructElem" | "StructTreeRoot", _) => "Accessibility tags",
            ("Page" | "Pages", _) | (_, "Form") => "Page content",
            (_, "Widget") => "Form fields",
            _ if d.has(b"Rect") && d.has(b"Subtype") => "Comments and links",
            _ => continue,
        };
        owner.insert(*id, c);
    }
    // Things only known by who points at them.
    let mut point = |d: &Dictionary, key: &str, c: &'static str| {
        let mut stack: Vec<(Object, u32)> = d.get(key.as_bytes()).ok().cloned().map(|o| (o, 0)).into_iter().collect();
        while let Some((o, depth)) = stack.pop() {
            if depth > 24 {
                continue;
            }
            match o {
                Object::Reference(id) if !owner.contains_key(&id) => {
                    owner.insert(id, c);
                    match doc.get_object(id) {
                        Ok(Object::Stream(s)) => stack.push((s.dict.clone().into(), depth + 1)),
                        Ok(o) => stack.push((o.clone(), depth + 1)),
                        Err(_) => {}
                    }
                }
                Object::Array(a) => stack.extend(a.into_iter().map(|o| (o, depth + 1))),
                Object::Dictionary(d) => stack.extend(d.iter().map(|(_, o)| (o.clone(), depth + 1))),
                _ => {}
            }
        }
    };
    for d in doc.objects.values().filter_map(st::as_dict) {
        for (key, c) in [
            ("FontFile", "Fonts"),
            ("FontFile2", "Fonts"),
            ("FontFile3", "Fonts"),
            ("ToUnicode", "Fonts"),
            ("CharProcs", "Fonts"),
            ("Widths", "Fonts"),
            ("W", "Fonts"),
            ("Encoding", "Fonts"),
            ("CIDToGIDMap", "Fonts"),
            ("CIDSet", "Fonts"),
            ("Thumb", "Page thumbnails"),
            ("Contents", "Page content"),
            ("AP", "Comments and links"),
            ("ColorSpace", "Colour profiles"),
            ("Shading", "Page content"),
            ("Pattern", "Page content"),
            ("ExtGState", "Page content"),
        ] {
            point(d, key, c);
        }
    }
    if let Ok(root) = doc.catalog() {
        point(root, "Outlines", "Bookmarks");
        point(root, "OutputIntents", "Colour profiles");
        point(root, "StructTreeRoot", "Accessibility tags");
        point(root, "AcroForm", "Form fields");
        point(root, "Names", "Links and names");
        point(root, "Dests", "Links and names");
    }

    let mut data: BTreeMap<&'static str, f64> = BTreeMap::new();
    let mut structure: BTreeMap<&'static str, f64> = BTreeMap::new();
    for (id, o) in &doc.objects {
        let c = owner.get(id).copied().unwrap_or(OTHER);
        let mut text = vec![];
        let _ = match o {
            Object::Stream(s) => {
                *data.entry(c).or_default() += s.content.len() as f64;
                Writer::write_object(&mut text, &Object::Dictionary(s.dict.clone()))
            }
            o => Writer::write_object(&mut text, o),
        };
        *structure.entry(c).or_default() += text.len() as f64 + 20.0;
    }
    // Objects may sit compressed inside object streams; then their plain size is only a weight.
    let total = file_size as f64;
    let streams: f64 = data.values().sum();
    let plain: f64 = structure.values().sum();
    let room = (total - streams).max(0.0) * 0.95;
    let k = if plain > room { room / plain.max(1.0) } else { 1.0 };
    for (c, v) in structure {
        *data.entry(c).or_default() += v * k;
    }
    let mut out: Vec<Category> =
        data.into_iter().map(|(category, b)| Category { category, bytes: b as u64 }).filter(|c| c.bytes > 0).collect();
    let sum: u64 = out.iter().map(|c| c.bytes).sum();
    out.push(Category { category: OVERHEAD, bytes: file_size.saturating_sub(sum) });
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    out
}
