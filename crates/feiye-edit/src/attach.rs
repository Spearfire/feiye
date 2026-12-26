//! Files stored in the document: the attachments list and paperclip annotations.

use crate::dest::file_name;
use crate::import::Importer;
use crate::util::{annots, compressed, id_string, parse_id};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, StringFormat};
use serde::Serialize;
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, text, Tx};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Serialize)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub description: String,
    pub size: u64,
    /// ISO date, empty when unknown.
    pub modified: String,
}

/// Where an attachment hangs in the document.
enum Place {
    /// Key in the `/EmbeddedFiles` name tree.
    Tree(Vec<u8>),
    /// Page and its paperclip annotation.
    Annotation(ObjectId, ObjectId),
}

struct Entry {
    id: String,
    place: Place,
    spec: Dictionary,
    fallback: String,
}

fn tree_entries(doc: &Document) -> Vec<(Vec<u8>, Object)> {
    let mut out = vec![];
    let root = doc.catalog().ok().and_then(|c| st::dict(doc, c, "Names")).and_then(|n| st::dict(doc, n, "EmbeddedFiles"));
    if let Some(root) = root {
        st::walk_tree(doc, root, "Names", &mut |k, v| {
            if let Ok(k) = k.as_str() {
                out.push((k.to_vec(), v.clone()));
            }
        });
    }
    out
}

fn entries(doc: &Document) -> Vec<Entry> {
    let mut out = vec![];
    for (i, (key, v)) in tree_entries(doc).into_iter().enumerate() {
        let Some(spec) = st::as_dict(st::resolve(doc, &v)) else { continue };
        let id = v.as_reference().map_or_else(|_| format!("name {i}"), id_string);
        out.push(Entry { id, fallback: text::decode(&key), place: Place::Tree(key), spec: spec.clone() });
    }
    for page in st::pages(doc) {
        for a in annots(doc, page) {
            let Ok(id) = a.as_reference() else { continue };
            let Ok(d) = doc.get_dictionary(id) else { continue };
            if st::name(doc, d, "Subtype").as_deref() != Some("FileAttachment") {
                continue;
            }
            let Some(spec) = st::dict(doc, d, "FS") else { continue };
            let mut spec = spec.clone();
            if !spec.has(b"Desc") {
                if let Some(c) = st::text(doc, d, "Contents") {
                    spec.set("Desc", text::string(&c));
                }
            }
            out.push(Entry { id: id_string(id), place: Place::Annotation(page, id), spec, fallback: "Attachment".into() });
        }
    }
    out
}

fn stream<'a>(doc: &'a Document, spec: &'a Dictionary) -> Option<&'a lopdf::Stream> {
    let ef = st::dict(doc, spec, "EF")?;
    ["UF", "F", "Unix", "DOS", "Mac"].iter().find_map(|k| st::get(doc, ef, k)?.as_stream().ok())
}

/// File names come from strangers: no folders, no characters Windows refuses.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String =
        last.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).take(180).collect();
    let clean = clean.trim().trim_end_matches('.').trim_start_matches("..").to_string();
    let stem = clean.split('.').next().unwrap_or_default().to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    match (clean.is_empty(), reserved) {
        (true, _) => "Untitled".into(),
        (_, true) => format!("_{clean}"),
        _ => clean,
    }
}

pub fn list(doc: &Document) -> Vec<Attachment> {
    entries(doc)
        .into_iter()
        .filter_map(|e| {
            let s = stream(doc, &e.spec)?;
            let params = st::dict(doc, &s.dict, "Params");
            let size = params.and_then(|p| st::int(doc, p, "Size")).or_else(|| st::int(doc, &s.dict, "DL"));
            let date = params.and_then(|p| st::text(doc, p, "ModDate").or_else(|| st::text(doc, p, "CreationDate")));
            Some(Attachment {
                id: e.id,
                name: safe_name(&file_name(doc, &Object::Dictionary(e.spec.clone())).unwrap_or(e.fallback)),
                description: st::text(doc, &e.spec, "Desc").unwrap_or_default(),
                size: size.map_or_else(|| s.get_plain_content().map_or(s.content.len(), |c| c.len()) as u64, |n| n.max(0) as u64),
                modified: date.map(|d| text::date_to_iso(&d)).unwrap_or_default(),
            })
        })
        .collect()
}

fn find(doc: &Document, id: &str) -> Result<Entry> {
    entries(doc)
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| Error::NotFound("That attachment no longer exists.".into()))
}

/// Decoded contents of one attachment.
pub fn data(doc: &Document, id: &str) -> Result<Vec<u8>> {
    let e = find(doc, id)?;
    let s = stream(doc, &e.spec).ok_or_else(|| Error::Pdf("this attachment has no data".into()))?;
    s.get_plain_content_with_limit(4 << 30).map_err(|_| Error::Pdf("this attachment is damaged".into()))
}

fn write_tree(tx: &mut Tx, entries: Vec<(Vec<u8>, Object)>) -> Result<()> {
    // One flat, sorted node: valid at any size and simple to keep valid.
    let sorted: BTreeMap<Vec<u8>, Object> = entries.into_iter().collect();
    let names: Vec<Object> =
        sorted.into_iter().flat_map(|(k, v)| [Object::String(k, StringFormat::Literal), v]).collect();
    let catalog = tx.catalog_id()?;
    let id = tx.child(catalog, "Names", Dictionary::new())?;
    if names.is_empty() {
        tx.dict_mut(id)?.remove(b"EmbeddedFiles");
    } else {
        let node = tx.add(dictionary! { "Names" => names });
        tx.dict_mut(id)?.set("EmbeddedFiles", node);
    }
    Ok(())
}

fn insert(tx: &mut Tx, name: &str, spec: Object) -> Result<()> {
    let mut all = tree_entries(tx);
    let taken: HashSet<Vec<u8>> = all.iter().map(|(k, _)| k.clone()).collect();
    let key = (1..)
        .map(|n| text::encode(&if n == 1 { name.to_string() } else { format!("{name} ({n})") }))
        .find(|k| !taken.contains(k))
        .unwrap_or_default();
    all.push((key, spec));
    write_tree(tx, all)
}

pub fn add(tx: &mut Tx, name: &str, description: Option<&str>, data: Vec<u8>, modified: Option<i64>) -> Result<String> {
    let name = safe_name(name);
    let mut params = dictionary! { "Size" => data.len() as i64 };
    let date = modified.map_or_else(text::now, text::date_from_unix);
    params.set("ModDate", Object::string_literal(date));
    let file = tx.add(compressed(dictionary! { "Type" => "EmbeddedFile", "Params" => params }, data));
    let mut spec = dictionary! {
        "Type" => "Filespec", "F" => text::string(&name), "UF" => text::string(&name),
        "EF" => dictionary! { "F" => file, "UF" => file },
    };
    if let Some(d) = description.filter(|d| !d.is_empty()) {
        spec.set("Desc", text::string(d));
    }
    let spec = tx.add(spec);
    insert(tx, &name, spec.into())?;
    Ok(id_string(spec))
}

pub fn delete(tx: &mut Tx, id: &str) -> Result<()> {
    let e = find(tx, id)?;
    let mut gone = HashSet::new();
    match e.place {
        Place::Tree(key) => {
            let mut all = tree_entries(tx);
            all.retain(|(k, _)| *k != key);
            write_tree(tx, all)?;
            gone.extend(parse_id(id));
        }
        Place::Annotation(page, annot) => {
            let d = tx.get_dictionary(annot).map_err(Error::pdf)?;
            gone.extend(d.get(b"Popup").and_then(Object::as_reference));
            gone.extend(d.get(b"FS").and_then(Object::as_reference));
            gone.insert(annot);
            let mut list = annots(tx, page);
            list.retain(|o| !o.as_reference().is_ok_and(|id| gone.contains(&id)));
            tx.dict_mut(page)?.set("Annots", list);
        }
    }
    // The data itself, unless another entry shares it.
    let files: Vec<ObjectId> = st::dict(tx, &e.spec, "EF")
        .into_iter()
        .flat_map(|ef| ef.iter().filter_map(|(_, v)| v.as_reference().ok()).collect::<Vec<_>>())
        .collect();
    for f in files {
        let users = tx
            .objects
            .iter()
            .filter(|(id, o)| !gone.contains(id) && crate::util::any(o, &|o| matches!(o, Object::Reference(r) if *r == f)))
            .count();
        if users == 0 {
            gone.insert(f);
        }
    }
    crate::util::remove_objects(tx, &gone)
}

/// Brings the attachments list of another document along when merging.
pub(crate) fn copy_all(tx: &mut Tx, from: &Document, importer: &mut Importer) -> Result<()> {
    for (key, v) in tree_entries(from) {
        let v = importer.value(tx, &v);
        if !matches!(v, Object::Null) {
            insert(tx, &text::decode(&key), v)?;
        }
    }
    Ok(())
}
