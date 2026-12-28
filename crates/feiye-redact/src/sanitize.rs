//! Metadata in the widest sense, everything in a file that its pages do not show: finding it and taking it out.

use crate::apply::{annotations, contents, forget, form_mut, remove_signatures};
use crate::images::references;
use crate::scrub::Scrubber;
use serde::Serialize;
use feiye_core::{Error, Matrix, Rect, Result};
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use feiye_doc::{structure as st, WorkingDoc};
use feiye_render::Engine;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub id: &'static str,
    pub label: &'static str,
    pub count: usize,
    pub detail: &'static str,
}

struct Item {
    id: &'static str,
    label: &'static str,
    detail: &'static str,
    /// Removes the item and says how many there were.
    clean: fn(&mut Document, &Arc<Engine>) -> Result<usize>,
}

const REVISIONS: &str = "old_revisions";

const ITEMS: [Item; 13] = [
    Item { id: "metadata", label: "Document Properties", detail: "Title, author, dates and the program used.", clean: metadata },
    Item { id: "attachments", label: "Attached Files", detail: "Files embedded in the document or in comments.", clean: attachments },
    Item { id: "scripts", label: "Scripts and Automatic Actions", detail: "JavaScript, form submission and programs started by the document.", clean: scripts },
    Item { id: "links", label: "Links", detail: "Clickable areas. Visible text stays.", clean: |d, _| Ok(remove_annotations(d, |k| k == "Link")) },
    Item { id: "comments", label: "Comments", detail: "Notes, highlights, drawings and stamps.", clean: comments },
    Item { id: "form_data", label: "Form Fields", detail: "Fields are removed; what they show becomes part of the page.", clean: flatten },
    Item { id: "hidden_text", label: "Invisible Text", detail: "Includes the searchable text behind scanned pages.", clean: hidden_text },
    Item { id: "hidden_layers", label: "Hidden Layers", detail: "Content of layers that are switched off. Visible layers are merged.", clean: hidden_layers },
    Item { id: "bookmarks", label: "Bookmarks", detail: "The document outline.", clean: bookmarks },
    Item { id: "thumbnails", label: "Embedded Page Previews", detail: "They can show an older version of the page.", clean: |d, _| Ok(remove_key(d, b"Thumb")) },
    Item { id: "private_data", label: "Data of Other Programs", detail: "Private data left by editing software.", clean: private_data },
    Item { id: "signatures", label: "Digital Signatures", detail: "Any change to the file breaks them anyway.", clean: signatures },
    Item { id: REVISIONS, label: "Earlier Versions", detail: "Previous states and deleted objects still stored in the file.", clean: |d, _| Ok(unused(d)) },
];

/// Whether there is any metadata at all.
pub fn any(w: &mut WorkingDoc, engine: &Arc<Engine>) -> Result<bool> {
    let mut found = findings(w, engine)?;
    found.find_map(|f| f.map(|f| (f.count > 0).then_some(true)).transpose()).unwrap_or(Ok(false))
}
/// Every kind of metadata with how much of it there is.
pub fn inspect(w: &mut WorkingDoc, engine: &Arc<Engine>) -> Result<Vec<Finding>> {
    findings(w, engine)?.collect()
}
/// One kind after the other, each looked for only when asked for.
fn findings<'a>(w: &mut WorkingDoc, engine: &'a Arc<Engine>) -> Result<impl Iterator<Item = Result<Finding>> + 'a> {
    let versions = w.bytes().windows(9).filter(|w| w == b"startxref").count().saturating_sub(1);
    let mut doc = w.doc()?.clone();
    // Counted before the other items leave things unused.
    let unused = unused(&mut doc);
    Ok(ITEMS.iter().map(move |i| {
        let count = if i.id == REVISIONS { versions + unused } else { (i.clean)(&mut doc, engine)? };
        Ok(Finding { id: i.id, label: i.label, count, detail: i.detail })
    }))
}

/// Removes the chosen kinds. Earlier versions of the file always go with them. `prepare` may work on
/// the document first; it returns how much it has already removed.
pub fn apply(
    w: &mut WorkingDoc,
    engine: &Arc<Engine>,
    items: &[String],
    prepare: impl FnOnce(&mut Document) -> Result<usize>,
) -> Result<usize> {
    if let Some(unknown) = items.iter().find(|i| !ITEMS.iter().any(|x| x.id == *i)) {
        return Err(Error::Invalid(format!("There is nothing called \"{unknown}\" to remove.")));
    }
    if items.is_empty() {
        return Err(Error::Invalid("Choose what to remove first.".into()));
    }
    let mut id = [0u8; 16];
    getrandom::fill(&mut id).map_err(|_| Error::Unsupported("No secure random numbers are available.".into()))?;
    w.rewrite("Remove Metadata", true, |doc| {
        let mut removed = prepare(doc)?;
        for i in ITEMS.iter().filter(|i| items.iter().any(|x| x == i.id)) {
            removed += (i.clean)(doc, engine)?;
        }
        remove_signatures(doc);
        // The old identifier would tie the file to its original.
        let id = Object::String(id.to_vec(), StringFormat::Hexadecimal);
        doc.trailer.set("ID", vec![id.clone(), id]);
        Ok(removed)
    })
}

/// Drops objects nothing refers to. The file's own index structures do not count.
fn unused(doc: &mut Document) -> usize {
    let index = |o: &Object| st::as_dict(o).and_then(|d| d.get(b"Type").and_then(Object::as_name).ok()).is_some_and(|t| matches!(t, b"XRef" | b"ObjStm"));
    let kept: HashSet<ObjectId> = doc.objects.iter().filter(|(_, o)| index(o)).map(|x| *x.0).collect();
    doc.prune_objects().iter().filter(|id| !kept.contains(id)).count()
}

fn catalog(doc: &mut Document) -> Result<&mut Dictionary> {
    doc.catalog_mut().map_err(Error::pdf)
}

fn dict_mut(o: &mut Object) -> Option<&mut Dictionary> {
    match o {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&mut s.dict),
        _ => None,
    }
}

/// Visits every dictionary, nested ones included.
fn each_dict(doc: &mut Document, f: &mut impl FnMut(&mut Dictionary)) {
    fn walk(o: &mut Object, f: &mut impl FnMut(&mut Dictionary), depth: usize) {
        if depth > 64 {
            return;
        }
        if let Object::Array(a) = o {
            a.iter_mut().for_each(|o| walk(o, f, depth + 1));
        } else if let Some(d) = dict_mut(o) {
            f(d);
            d.iter_mut().for_each(|(_, o)| walk(o, f, depth + 1));
        }
    }
    doc.objects.values_mut().for_each(|o| walk(o, f, 0));
}

fn remove_key(doc: &mut Document, key: &[u8]) -> usize {
    let mut n = 0;
    each_dict(doc, &mut |d| n += d.remove(key).is_some() as usize);
    n
}

/// Removes annotations by subtype, with their pop-ups.
fn remove_annotations(doc: &mut Document, which: fn(&str) -> bool) -> usize {
    let mut n = 0;
    for p in st::pages(doc) {
        let list = annotations(doc, p);
        let gone = |o: &Object| {
            let d = st::as_dict(st::resolve(doc, o));
            d.is_some_and(|d| {
                let kind = st::name(doc, d, "Subtype").unwrap_or_default();
                // A pop-up belongs to a comment.
                let owner = st::dict(doc, d, "Parent").and_then(|p| st::name(doc, p, "Subtype"));
                which(if kind == "Popup" { owner.as_deref().unwrap_or("Popup") } else { &kind })
            })
        };
        let (out, kept): (Vec<Object>, Vec<Object>) = list.into_iter().partition(gone);
        if out.is_empty() {
            continue;
        }
        n += out.len();
        for id in out.iter().filter_map(|o| o.as_reference().ok()) {
            doc.objects.remove(&id);
        }
        if let Ok(d) = doc.get_dictionary_mut(p) {
            d.set("Annots", kept);
        }
    }
    n
}

fn metadata(doc: &mut Document, _: &Arc<Engine>) -> Result<usize> {
    let info = st::as_dict(st::resolve(doc, doc.trailer.get(b"Info").unwrap_or(&Object::Null))).map_or(0, |d| d.len());
    if let Some(id) = doc.trailer.remove(b"Info").and_then(|o| o.as_reference().ok()) {
        doc.objects.remove(&id);
    }
    Ok(info + remove_key(doc, b"Metadata"))
}

fn names_entry(doc: &mut Document, key: &str) -> Option<Object> {
    let root = doc.catalog().ok()?;
    match root.get(b"Names").and_then(Object::as_reference) {
        Ok(id) => doc.get_dictionary_mut(id).ok()?.remove(key.as_bytes()),
        Err(_) => doc.catalog_mut().ok()?.get_mut(b"Names").ok()?.as_dict_mut().ok()?.remove(key.as_bytes()),
    }
}

fn attachments(doc: &mut Document, _: &Arc<Engine>) -> Result<usize> {
    let mut n = remove_annotations(doc, |k| k == "FileAttachment");
    if let Some(tree) = names_entry(doc, "EmbeddedFiles") {
        if let Some(root) = st::as_dict(st::resolve(doc, &tree)) {
            st::walk_tree(doc, root, "Names", &mut |_, _| n += 1);
        }
    }
    // Associated files, portfolios, and whatever else still points at embedded data.
    n += remove_key(doc, b"AF");
    catalog(doc)?.remove(b"Collection");
    remove_key(doc, b"EF");
    Ok(n)
}

fn scripts(doc: &mut Document, _: &Arc<Engine>) -> Result<usize> {
    const ACTIVE: [&[u8]; 8] =
        [b"JavaScript", b"Launch", b"SubmitForm", b"ImportData", b"Rendition", b"RichMediaExecute", b"GoToE", b"ResetForm"];
    let mut n = names_entry(doc, "JavaScript").is_some() as usize;
    let is_active = |d: &Dictionary| {
        d.has(b"JS") || d.get(b"S").and_then(Object::as_name).is_ok_and(|s| ACTIVE.contains(&s))
    };
    let actions: HashSet<ObjectId> = doc.objects.iter().filter(|(_, o)| st::as_dict(o).is_some_and(is_active)).map(|x| *x.0).collect();
    each_dict(doc, &mut |d| {
        n += d.remove(b"AA").is_some() as usize;
        for k in [&b"A"[..], b"OpenAction", b"Next", b"PA"] {
            let active = match d.get(k) {
                Ok(Object::Reference(r)) => actions.contains(r),
                Ok(Object::Dictionary(x)) => is_active(x),
                Ok(Object::Array(a)) => a.iter().any(|o| match o {
                    Object::Reference(r) => actions.contains(r),
                    o => o.as_dict().is_ok_and(is_active),
                }),
                _ => false,
            };
            if active {
                d.remove(k);
                n += 1;
            }
        }
    });
    for id in actions {
        doc.objects.remove(&id);
    }
    if let Some(f) = form_mut(doc) {
        n += f.remove(b"XFA").is_some() as usize;
        f.remove(b"CO");
    }
    Ok(n)
}

fn comments(doc: &mut Document, _: &Arc<Engine>) -> Result<usize> {
    Ok(remove_annotations(doc, |k| !matches!(k, "Link" | "Widget" | "FileAttachment")))
}

fn bookmarks(doc: &mut Document, _: &Arc<Engine>) -> Result<usize> {
    let count = |doc: &Document| doc.objects.values().filter(|o| st::as_dict(o).is_some_and(|d| d.has(b"Title") && d.has(b"Parent"))).count();
    let n = count(doc);
    let had = catalog(doc)?.remove(b"Outlines").is_some();
    Ok(if had { n.max(1) } else { 0 })
}

fn private_data(doc: &mut Document, _: &Arc<Engine>) -> Result<usize> {
    let mut n = remove_key(doc, b"PieceInfo");
    n += catalog(doc)?.remove(b"SpiderInfo").is_some() as usize;
    Ok(n)
}

fn signatures(doc: &mut Document, _: &Arc<Engine>) -> Result<usize> {
    let n = doc.objects.values().filter(|o| st::as_dict(o).is_some_and(|d| d.has(b"ByteRange"))).count();
    remove_signatures(doc);
    Ok(n)
}

/// Runs a scrubber over every page and stores what it changed.
fn scrub_pages(doc: &mut Document, engine: &Arc<Engine>, setup: impl Fn(&mut Scrubber)) -> Result<usize> {
    let mut n = 0;
    let mut retired = HashSet::new();
    for p in st::pages(doc) {
        let content = contents(doc, p)?;
        let res = st::inherited(doc, p, "Resources").and_then(st::as_dict).cloned().unwrap_or_default();
        let mut s = Scrubber::new(doc, engine);
        setup(&mut s);
        let clean = s.stream(&content, &res, Matrix::IDENTITY, 0, None)?;
        n += s.removed;
        retired.extend(std::mem::take(&mut s.retired));
        if let Some(c) = clean {
            let mut stream = Stream::new(Dictionary::new(), c.content);
            let _ = stream.compress();
            let id = doc.add_object(stream);
            let d = doc.get_dictionary_mut(p).map_err(Error::pdf)?;
            d.set("Contents", id);
            d.set("Resources", c.resources);
        }
    }
    forget(doc, &st::pages(doc), retired);
    Ok(n)
}

fn hidden_text(doc: &mut Document, engine: &Arc<Engine>) -> Result<usize> {
    scrub_pages(doc, engine, |s| s.invisible = true)
}

fn hidden_layers(doc: &mut Document, engine: &Arc<Engine>) -> Result<usize> {
    let Some(oc) = st::dict(doc, doc.catalog().map_err(Error::pdf)?, "OCProperties") else { return Ok(0) };
    let ids = |d: &Dictionary, k: &str| -> Vec<ObjectId> {
        st::array(doc, d, k).into_iter().flatten().filter_map(|o| o.as_reference().ok()).collect()
    };
    let blank = Dictionary::new();
    let config = st::dict(doc, oc, "D").unwrap_or(&blank);
    let mut off: HashSet<ObjectId> = ids(config, "OFF").into_iter().collect();
    if st::name(doc, config, "BaseState").as_deref() == Some("OFF") {
        off.extend(ids(oc, "OCGs"));
        ids(config, "ON").iter().for_each(|id| {
            off.remove(id);
        });
    }
    if off.is_empty() {
        return Ok(0);
    }
    scrub_pages(doc, engine, |s| s.off = off.clone())?;
    for p in st::pages(doc) {
        let list = annotations(doc, p);
        let mut s = Scrubber::new(doc, engine);
        s.off = off.clone();
        let kept: Vec<Object> = list
            .iter()
            .filter(|o| !st::as_dict(st::resolve(s.doc, o)).and_then(|d| d.get(b"OC").ok()).is_some_and(|l| s.is_off(l)))
            .cloned()
            .collect();
        if kept.len() != list.len() {
            doc.get_dictionary_mut(p).map_err(Error::pdf)?.set("Annots", kept);
        }
    }
    remove_key(doc, b"OC");
    catalog(doc)?.remove(b"OCProperties");
    Ok(off.len())
}

/// Draws every field's current appearance onto its page and removes the form.
fn flatten(doc: &mut Document, _: &Arc<Engine>) -> Result<usize> {
    const HIDDEN: i64 = 2 | 32;
    let mut n = 0;
    for p in st::pages(doc) {
        let list = annotations(doc, p);
        let mut kept = vec![];
        let mut drawn: Vec<(String, ObjectId)> = vec![];
        let mut ops = String::from("\nQ\n");
        for o in list {
            let Some(a) = st::as_dict(st::resolve(doc, &o)).filter(|a| st::name(doc, a, "Subtype").as_deref() == Some("Widget")) else {
                kept.push(o);
                continue;
            };
            n += 1;
            if st::int(doc, a, "F").unwrap_or(0) & HIDDEN != 0 {
                continue;
            }
            let normal = st::dict(doc, a, "AP").and_then(|ap| {
                let o = ap.get(b"N").ok()?;
                match st::resolve(doc, o) {
                    Object::Stream(_) => o.as_reference().ok(),
                    Object::Dictionary(states) => states.get(st::name(doc, a, "AS")?.as_bytes()).ok()?.as_reference().ok(),
                    _ => None,
                }
            });
            let (Some(id), Some(rect)) = (normal, st::rect(doc, a, "Rect")) else { continue };
            let Ok(Object::Stream(s)) = doc.get_object(id) else { continue };
            // ISO 32000 12.5.5: fit the transformed bounding box into the rectangle.
            let m = st::get(doc, &s.dict, "Matrix").map(|o| st::numbers(doc, o)).filter(|v| v.len() == 6);
            let m = m.map_or(Matrix::IDENTITY, |v| Matrix([v[0], v[1], v[2], v[3], v[4], v[5]]));
            let b: Rect = m.apply_rect(&st::rect(doc, &s.dict, "BBox").unwrap_or_default());
            if b.is_empty() || rect.is_empty() {
                continue;
            }
            let (sx, sy) = (rect.width() / b.width(), rect.height() / b.height());
            let name = format!("SgF{}", id.0);
            ops += &format!("q {sx:.6} 0 0 {sy:.6} {:.4} {:.4} cm /{name} Do Q\n", rect.x0 - b.x0 * sx, rect.y0 - b.y0 * sy);
            drawn.push((name, id));
        }
        if !drawn.is_empty() {
            let mut content = b"q\n".to_vec();
            content.extend(contents(doc, p)?);
            content.extend(ops.bytes());
            let mut res = st::inherited(doc, p, "Resources").and_then(st::as_dict).cloned().unwrap_or_default();
            let mut x = st::dict(doc, &res, "XObject").cloned().unwrap_or_default();
            for (name, id) in drawn {
                if let Some(d) = doc.get_object_mut(id).ok().and_then(dict_mut) {
                    d.set("Type", "XObject");
                    d.set("Subtype", "Form");
                }
                x.set(name, id);
            }
            res.set("XObject", x);
            let mut s = Stream::new(Dictionary::new(), content);
            let _ = s.compress();
            let id = doc.add_object(s);
            let d = doc.get_dictionary_mut(p).map_err(Error::pdf)?;
            d.set("Contents", id);
            d.set("Resources", res);
        }
        doc.get_dictionary_mut(p).map_err(Error::pdf)?.set("Annots", kept);
    }
    // Fields can be reached from tags too, so delete the whole tree, keeping the appearances.
    let mut queue = vec![];
    if let Some(f) = st::dict(doc, doc.catalog().map_err(Error::pdf)?, "AcroForm") {
        st::array(doc, f, "Fields").into_iter().flatten().for_each(|o| references(o, &mut queue, 0));
    }
    while let Some(id) = queue.pop() {
        if let Some(d) = doc.objects.remove(&id).as_ref().and_then(st::as_dict) {
            if let Ok(k) = d.get(b"Kids") {
                references(k, &mut queue, 0);
            }
        }
    }
    let form = catalog(doc)?.remove(b"AcroForm").and_then(|o| o.as_reference().ok());
    if let Some(id) = form {
        doc.objects.remove(&id);
    }
    Ok(n)
}
