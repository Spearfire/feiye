//! FDF: the same object syntax as PDF, so comments travel complete, artwork included.

use super::objects::Copier;
use super::{exportable, is_comment, is_exchangeable, Slots};
use feiye_core::{Error, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Writer};
use feiye_doc::structure as st;
use feiye_doc::text;
use feiye_doc::Tx;
use std::io::Write;

pub fn export(doc: &Document, source: &str) -> Result<(Vec<u8>, usize)> {
    let mut last = 1u32;
    let mut next = || {
        last += 1;
        (last, 0)
    };
    let mut copier = Copier::new(doc);
    let mut roots: Vec<(ObjectId, usize, Dictionary)> = vec![];
    let mut count = 0;
    for (page, page_id) in doc.page_iter().enumerate() {
        for e in exportable(doc, page_id) {
            let new = next();
            if let Some(id) = e.id {
                copier.map.insert(id, new);
            }
            count += is_comment(doc, e.dict) as usize;
            roots.push((new, page, e.dict.clone()));
        }
    }
    let mut objects: Vec<(ObjectId, Object)> = vec![];
    for (id, page, mut d) in roots.clone() {
        for key in ["P", "StructParent", "OC"] {
            d.remove(key.as_bytes());
        }
        let mut d = copier.dict(&d, &mut next);
        d.set("Page", page as i64);
        objects.push((id, Object::Dictionary(d)));
    }
    objects.extend(copier.drain(&mut next));
    let annots: Vec<Object> = roots.iter().map(|r| Object::Reference(r.0)).collect();
    let catalog = dictionary! { "FDF" => dictionary! { "F" => text::string(source), "Annots" => annots } };
    objects.push(((1, 0), Object::Dictionary(catalog)));
    objects.sort_by_key(|o| o.0);

    let mut out = b"%FDF-1.2\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![];
    for (id, o) in &objects {
        offsets.push(out.len());
        write!(out, "{} 0 obj\n", id.0)?;
        Writer::write_object(&mut out, o)?;
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1)?;
    for o in offsets {
        write!(out, "{o:010} 00000 n \n")?;
    }
    write!(out, "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1)?;
    Ok((out, count))
}

pub fn import(tx: &mut Tx, bytes: &[u8]) -> Result<usize> {
    let src = parse(bytes)?;
    let bad = || Error::Invalid("This FDF file holds no comments.".into());
    let root = src.trailer.get(b"Root").map(|o| st::resolve(&src, o)).ok().and_then(st::as_dict).ok_or_else(bad)?;
    let annots = st::dict(&src, root, "FDF").and_then(|f| st::array(&src, f, "Annots")).ok_or_else(bad)?;

    let mut slots = Slots::new(tx);
    let mut copier = Copier::new(&src);
    let mut chosen = vec![];
    for o in annots {
        let Ok((id, Object::Dictionary(d))) = src.dereference(o) else { continue };
        let page = st::int(&src, d, "Page").unwrap_or(0);
        if page < 0 || !is_exchangeable(&src, d) || st::rect(&src, d, "Rect").is_none() {
            continue;
        }
        let name = st::text(&src, d, "NM");
        let Some(target) = slots.take(tx, page as usize, name.as_deref()) else { continue };
        if let Some(id) = id {
            copier.map.insert(id, target);
        }
        chosen.push((page as usize, target, d));
    }
    for (page, target, d) in chosen {
        // Some programs name the parent instead of pointing at it.
        let parent = match st::get(&src, d, "IRT") {
            Some(Object::String(..)) => st::text(&src, d, "IRT").and_then(|n| slots.find(page, &n)),
            _ => None,
        };
        let mut copy = copier.dict(d, &mut || tx.reserve());
        if let Some(p) = parent {
            copy.set("IRT", p);
        }
        if !matches!(copy.get(b"IRT"), Ok(Object::Reference(_))) {
            copy.remove(b"IRT");
        }
        slots.put(tx, page, target, copy);
    }
    for (id, o) in copier.drain(&mut || tx.reserve()) {
        tx.set(id, o);
    }
    slots.finish(tx)
}

/// FDF files rarely carry a cross-reference table, so one is always built from the text.
fn parse(bytes: &[u8]) -> Result<Document> {
    let start = bytes.windows(5).position(|w| w == b"%FDF-").unwrap_or(0);
    let mut b = bytes[start..].to_vec();
    b[..5].copy_from_slice(b"%PDF-");
    let mut offsets = std::collections::BTreeMap::new();
    let mut at = 0;
    while let Some(i) = find(&b, b"obj", at) {
        at = i + 3;
        if b[..i].ends_with(b"end") {
            continue;
        }
        if let Some((id, gen, pos)) = header_before(&b, i) {
            offsets.insert(id, (gen, pos));
        }
        // Skip binary data, which may look like anything.
        let end = find(&b, b"endobj", at).unwrap_or(b.len());
        if let Some(s) = find(&b[..end], b"stream", at) {
            at = find(&b, b"endstream", s + 6).unwrap_or(end);
        }
    }
    let bad = || Error::Invalid("This FDF file is damaged.".into());
    let root = b.windows(5).rposition(|w| w == b"/Root").ok_or_else(bad)?;
    let digits: String = b[root + 5..]
        .iter()
        .skip_while(|c| c.is_ascii_whitespace())
        .take_while(|c| c.is_ascii_digit())
        .map(|c| *c as char)
        .collect();
    let root: u32 = digits.parse().map_err(|_| bad())?;
    let size = offsets.keys().last().ok_or_else(bad)? + 1;
    b.push(b'\n');
    let xref = b.len();
    b.extend_from_slice(b"xref\n0 1\n0000000000 65535 f \n");
    for (id, (gen, pos)) in &offsets {
        write!(b, "{id} 1\n{pos:010} {gen:05} n \n")?;
    }
    write!(b, "trailer\n<</Size {size}/Root {root} 0 R>>\nstartxref\n{xref}\n%%EOF\n")?;
    Document::load_mem(&b).map_err(|_| bad())
}

fn find(b: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    b.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

/// Reads "12 0 " backwards from the word `obj`.
fn header_before(b: &[u8], obj: usize) -> Option<(u32, u16, usize)> {
    let back = |mut end: usize| {
        while end > 0 && b[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        let mut start = end;
        while start > 0 && b[start - 1].is_ascii_digit() {
            start -= 1;
        }
        (start < end).then(|| (start, std::str::from_utf8(&b[start..end]).unwrap_or_default()))
    };
    let (at, gen) = back(obj)?;
    let (start, id) = back(at)?;
    Some((id.parse().ok().filter(|i| *i < 8_000_000)?, gen.parse().ok()?, start))
}
