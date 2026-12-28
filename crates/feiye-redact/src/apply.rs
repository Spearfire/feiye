//! Permanent removal of page regions.

use crate::fonts::MAX_STREAM;
use crate::images::references;
use crate::scrub::{prune, Scrubber, PRUNED};
use crate::{remains, tags};
use feiye_core::{Color, Error, Matrix, Rect, Result};
use feiye_content::{append_to_page, Align, Canvas, Font, Layer, Paint};
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use feiye_doc::{structure as st, Tx, WorkingDoc};
use feiye_render::Engine;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// Regions by page index.
pub type Regions = BTreeMap<usize, Vec<Rect>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Applied {
    pub regions: usize,
    pub pages: usize,
}

/// One area with the box that will stand in for its content.
struct Marked {
    area: Rect,
    color: Color,
    overlay: Option<Overlay>,
}

#[derive(Clone)]
struct Overlay {
    text: String,
    repeat: bool,
    align: Align,
    font: Font,
    /// 0 picks a size that fits.
    size: f64,
    color: Color,
}

/// Applies every redaction mark in the document. `color` fills marks that have none.
pub fn apply(w: &mut WorkingDoc, engine: &Arc<Engine>, color: Color) -> Result<Applied> {
    let doc = w.doc()?;
    let mut marks: BTreeMap<usize, Vec<Marked>> = BTreeMap::new();
    for (i, page) in st::pages(doc).into_iter().enumerate() {
        let found: Vec<Marked> = annotations(doc, page)
            .iter()
            .filter_map(|o| st::as_dict(st::resolve(doc, o)))
            .filter(|a| st::name(doc, a, "Subtype").as_deref() == Some("Redact"))
            .flat_map(|a| marked(doc, a, color))
            .collect();
        if !found.is_empty() {
            marks.insert(i, found);
        }
    }
    if marks.is_empty() {
        return Err(Error::Invalid("There are no areas marked for redaction.".into()));
    }
    let regions: Regions = marks.iter().map(|(p, m)| (*p, m.iter().map(|m| m.area).collect())).collect();
    let done = Applied { regions: regions.values().map(Vec::len).sum(), pages: regions.len() };
    destroy(w, engine, "Apply Redactions", &regions, false, true, |tx, _| {
        for (page, marks) in &marks {
            let mut c = Canvas::new();
            for m in marks {
                draw(&mut c, m);
            }
            if !c.is_empty() {
                append_to_page(tx, st::page(tx, *page)?, c, Layer::Over)?;
            }
        }
        Ok(())
    })?;
    Ok(done)
}

fn marked(doc: &Document, a: &Dictionary, fallback: Color) -> Vec<Marked> {
    let quads = st::get(doc, a, "QuadPoints").map(|o| st::numbers(doc, o)).unwrap_or_default();
    let mut areas: Vec<Rect> =
        quads.chunks_exact(8).filter_map(|q| Rect::bounding(q.chunks_exact(2).map(|p| [p[0], p[1]]))).collect();
    areas.retain(|r| !r.is_empty());
    if areas.is_empty() {
        areas.extend(st::rect(doc, a, "Rect").filter(|r| !r.is_empty()));
    }
    let color = |k| st::get(doc, a, k).and_then(|o| Color::from_components(&st::numbers(doc, o)));
    let overlay = st::text(doc, a, "OverlayText").filter(|t| !t.trim().is_empty()).map(|text| {
        let look = st::text(doc, a, "DA").unwrap_or_default();
        let (font, size, color) = appearance(&look);
        Overlay {
            text,
            repeat: st::get(doc, a, "Repeat").and_then(|o| o.as_bool().ok()) == Some(true),
            align: match st::int(doc, a, "Q") {
                Some(1) => Align::Center,
                Some(2) => Align::Right,
                _ => Align::Left,
            },
            font,
            size,
            color,
        }
    });
    let color = color("IC").unwrap_or(fallback);
    areas.into_iter().map(|area| Marked { area, color, overlay: overlay.clone() }).collect()

}

/// Font, size and colour from a default appearance string.
fn appearance(da: &str) -> (Font, f64, Color) {
    let (mut font, mut size, mut color) = (Font::SANS, 0.0, Color::WHITE);
    for op in feiye_content::lexer::Lexer::new(da.as_bytes()) {
        let v: Vec<f64> = op.args.iter().filter_map(st::number).collect();
        match op.name.as_slice() {
            b"Tf" => {
                if let Some(Object::Name(n)) = op.args.first() {
                    font = Font::from_name(&String::from_utf8_lossy(n));
                }
                size = v.last().copied().unwrap_or(0.0).clamp(0.0, 1000.0);
            }
            b"g" | b"rg" | b"k" => color = Color::from_components(&v).unwrap_or(color),
            _ => {}
        }
    }
    (font, size, color)
}

fn draw(c: &mut Canvas, m: &Marked) {
    const LEADING: f64 = 1.18;
    c.fill_color(m.color).rect(&m.area).paint(Paint::Fill);

    let Some(o) = &m.overlay else { return };
    let area = m.area.inflate(-(m.area.height() * 0.05).min(2.0));
    let lines = |size: f64, text: &str| o.font.wrap(size, text, area.width()).len() as f64;
    let mut size = if o.size > 0.0 { o.size } else { 12.0 };
    while size > 1.0 && (lines(size, &o.text) * size * LEADING > area.height() || o.font.width(size, &o.text) > area.width() * lines(size, &o.text)) {
        size *= 0.93;
    }
    let mut text = o.text.clone();
    if o.repeat {
        while text.len() < 20_000 && lines(size, &format!("{text} {}", o.text)) * size * LEADING <= area.height() {
            text = format!("{text} {}", o.text);
        }
    }
    let slack = (area.height() - lines(size, &text) * size * LEADING).max(0.0) / 2.0;
    let place = Rect::new(area.x0, area.y0, area.x1, area.y1 - slack);
    c.save().rect(&m.area).clip().fill_color(o.color);
    c.paragraph(o.font, size, size * LEADING, &place, o.align, &text);
    c.restore();
}

/// Removes everything inside the regions, checks that it is gone, lets `cover` draw on top,
/// and only then replaces the document, as one step. `cover` also gets the boxes of pictures
/// that went altogether. `marks` says that the regions are the redaction marks of their pages.
pub(crate) fn destroy(
    w: &mut WorkingDoc,
    engine: &Arc<Engine>,
    label: &str,
    regions: &Regions,
    blend: bool,
    marks: bool,
    cover: impl FnOnce(&mut Tx, &[Rect]) -> Result<()>,
) -> Result<()> {
    // Positions computed from damaged fonts can be off; the second attempt removes whole strings.
    for strict in [false, true] {
        let mut gone = vec![];
        let draft = w.draft(|doc| {
            gone = remove(doc, engine, regions, strict, blend, marks)?;
            Ok(())
        })?;
        if remains::none(&draft.display_bytes(), engine, regions)? {
            return w.adopt(label, draft, |tx| cover(tx, &gone));
        }
    }
    Err(Error::Unsupported(
        "Some text in the marked area could not be removed, so nothing was changed. Printing the page to a new PDF first may help.".into(),
    ))
}

fn remove(doc: &mut Document, engine: &Arc<Engine>, regions: &Regions, strict: bool, blend: bool, applied: bool) -> Result<Vec<Rect>> {
    let pages = st::pages(doc);
    let mut retired = HashSet::new();
    let mut lost = vec![];
    for (index, areas) in regions {
        let page = *pages.get(*index).ok_or_else(|| Error::NotFound(format!("There is no page {}.", index + 1)))?;
        let contents = contents(doc, page)?;
        let res = st::inherited(doc, page, "Resources").and_then(st::as_dict).cloned().unwrap_or_default();
        let old: Vec<ObjectId> = {
            let mut v = vec![];
            if let Some(o) = doc.get_dictionary(page).ok().and_then(|d| d.get(b"Contents").ok()) {
                references(o, &mut v, 0);
                references(st::resolve(doc, o), &mut v, 0);
            }
            v
        };
        let mut s = Scrubber::new(doc, engine);
        s.regions = areas.clone();
        s.strict = strict;
        s.blend = blend;
        let clean = s.stream(&contents, &res, Matrix::IDENTITY, 0, None)?;
        let (marks, gone) = (std::mem::take(&mut s.marks), std::mem::take(&mut s.retired));
        retired.extend(gone);
        lost.append(&mut s.gone);
        if let Some(clean) = clean {
            retired.extend(old);
            let mut stream = Stream::new(Dictionary::new(), clean.content);
            let _ = stream.compress();
            let id = doc.add_object(stream);
            let d = doc.get_dictionary_mut(page).map_err(Error::pdf)?;
            d.set("Contents", id);
            d.set("Resources", clean.resources);
        }
        let d = doc.get_dictionary_mut(page).map_err(Error::pdf)?;
        for k in [&b"Thumb"[..], b"PieceInfo", b"Metadata"] {
            d.remove(k);
        }
        tags::strip(doc, page, &marks);
        remove_annotations(doc, page, areas, applied, &mut retired);
    }
    // Rewriting breaks every signature. An empty field is honest, a broken signature alarming.
    remove_signatures(doc);
    forget(doc, &pages, retired);
    Ok(lost)
}

pub(crate) fn contents(doc: &Document, page: ObjectId) -> Result<Vec<u8>> {
    let unreadable = || Error::Unsupported("The content of a marked page is damaged and cannot be redacted safely.".into());
    let d = doc.get_dictionary(page).map_err(Error::pdf)?;
    let mut out = vec![];
    let parts = match st::get(doc, d, "Contents") {
        Some(Object::Array(a)) => a.iter().map(|o| st::resolve(doc, o)).collect(),
        Some(o) => vec![o],
        None => vec![],
    };
    for p in parts {
        if let Object::Stream(s) = p {
            out.extend(s.get_plain_content_with_limit(MAX_STREAM).map_err(|_| unreadable())?);
            out.push(b'\n');
        }
    }
    Ok(out)
}

pub(crate) fn annotations(doc: &Document, page: ObjectId) -> Vec<Object> {
    doc.get_dictionary(page).ok().and_then(|d| st::array(doc, d, "Annots")).cloned().unwrap_or_default()
}

/// Comments, links and fields under a region hold copies of what is below them. A redaction mark that
/// waits to be applied holds none, and losing it would leave the rest of its area readable.
fn remove_annotations(doc: &mut Document, page: ObjectId, areas: &[Rect], applied: bool, retired: &mut HashSet<ObjectId>) {
    let list = annotations(doc, page);
    let mut gone: HashSet<usize> = HashSet::new();
    let mut fields = vec![];
    for (i, o) in list.iter().enumerate() {
        let Some(a) = st::as_dict(st::resolve(doc, o)) else { continue };
        let kind = st::name(doc, a, "Subtype").unwrap_or_default();
        let rect = st::rect(doc, a, "Rect").unwrap_or_default();
        let under = kind != "Popup"
            && areas.iter().any(|r| r.intersect(&rect.inflate(0.01)).is_some_and(|x| x.width().min(x.height()) > 0.5));
        let goes = if kind == "Redact" { applied || areas.iter().any(|r| r.union(&rect) == *r) } else { under };
        if goes {
            gone.insert(i);
            if let (true, Ok(id)) = (under && kind == "Widget", o.as_reference()) {
                fields.push(id);
            }
        }
    }
    // Replies and pop-ups follow the comment they belong to.
    loop {
        let ids: HashSet<ObjectId> = gone.iter().filter_map(|i| list[*i].as_reference().ok()).collect();
        let before = gone.len();
        for (i, o) in list.iter().enumerate() {
            let Some(a) = st::as_dict(st::resolve(doc, o)) else { continue };
            let follows = |k: &[u8]| a.get(k).and_then(Object::as_reference).is_ok_and(|r| ids.contains(&r));
            if follows(b"IRT") || follows(b"Parent") && st::name(doc, a, "Subtype").as_deref() == Some("Popup") {
                gone.insert(i);
            }
        }
        if gone.len() == before {
            break;
        }
    }
    if !gone.is_empty() {
        retired.extend(gone.iter().filter_map(|i| list[*i].as_reference().ok()));
        let kept: Vec<Object> = list.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|x| x.1).collect();
        if let Ok(d) = doc.get_dictionary_mut(page) {
            d.set("Annots", kept);
        }
    }
    for f in fields {
        remove_field(doc, f, retired);
    }
}

/// A field's value is stored once for all places that show it, so the whole field goes.
fn remove_field(doc: &mut Document, widget: ObjectId, retired: &mut HashSet<ObjectId>) {
    let mut top = widget;
    for _ in 0..32 {
        let Ok(d) = doc.get_dictionary(top) else { break };
        if d.has(b"T") {
            break;
        }
        let Ok(p) = d.get(b"Parent").and_then(Object::as_reference) else { break };
        top = p;
    }
    let mut all = vec![top];
    let mut i = 0;
    while i < all.len() && all.len() < 100_000 {
        if let Ok(d) = doc.get_dictionary(all[i]) {
            for k in st::array(doc, d, "Kids").into_iter().flatten().filter_map(|o| o.as_reference().ok()) {
                if !all.contains(&k) {
                    all.push(k);
                }
            }
        }
        i += 1;
    }
    let ids: HashSet<ObjectId> = all.into_iter().chain([widget]).collect();
    // Take the ids out of every list that names them: page annotations, field trees, orders.
    for o in doc.objects.values_mut() {
        drop_from_lists(o, &ids, 0);
    }
    if let Some(form) = form_mut(doc) {
        // The XML copy of the form repeats the values.
        form.remove(b"XFA");
    }
    for id in &ids {
        doc.objects.remove(id);
    }
    retired.extend(ids);
}

fn drop_from_lists(o: &mut Object, ids: &HashSet<ObjectId>, depth: usize) {
    if depth > 32 {
        return;
    }
    match o {
        Object::Array(a) => {
            a.retain(|x| !matches!(x, Object::Reference(r) if ids.contains(r)));
            a.iter_mut().for_each(|x| drop_from_lists(x, ids, depth + 1));
        }
        Object::Dictionary(d) => d.iter_mut().for_each(|(_, x)| drop_from_lists(x, ids, depth + 1)),
        Object::Stream(s) => s.dict.iter_mut().for_each(|(_, x)| drop_from_lists(x, ids, depth + 1)),
        _ => {}
    }
}

pub(crate) fn form_mut(doc: &mut Document) -> Option<&mut Dictionary> {
    let root = doc.trailer.get(b"Root").and_then(Object::as_reference).ok()?;
    let at = doc.get_dictionary(root).ok()?.get(b"AcroForm").ok()?.as_reference();
    match at {
        Ok(id) => doc.get_dictionary_mut(id).ok(),
        Err(_) => doc.get_dictionary_mut(root).ok()?.get_mut(b"AcroForm").ok()?.as_dict_mut().ok(),
    }
}

/// Empties signature fields and withdraws certification.
pub(crate) fn remove_signatures(doc: &mut Document) {
    let fields: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter(|(_, o)| {
            st::as_dict(o).is_some_and(|d| {
                d.has(b"V") && (st::name(doc, d, "FT").as_deref() == Some("Sig")
                    || st::dict(doc, d, "V").is_some_and(|v| v.has(b"ByteRange")))
            })
        })
        .map(|(id, _)| *id)
        .collect();
    if fields.is_empty() {
        return;
    }
    for id in fields {
        if let Ok(d) = doc.get_dictionary_mut(id) {
            d.remove(b"V");
            d.remove(b"AP");
        }
    }
    if let Ok(root) = doc.trailer.get(b"Root").and_then(Object::as_reference) {
        if let Ok(c) = doc.get_dictionary_mut(root) {
            c.remove(b"Perms");
            c.remove(b"DSS");
        }
    }
    if let Some(f) = form_mut(doc) {
        f.set("SigFlags", 1);
    }
}

/// Deletes the originals unless another page really shows them.
pub(crate) fn forget(doc: &mut Document, pages: &[ObjectId], retired: HashSet<ObjectId>) {
    if retired.is_empty() {
        return;
    }
    // Pages and forms often share one resource list that names every picture in the file.
    let named = |doc: &Document, res: &Dictionary| {
        let mut v = vec![];
        for k in PRUNED {
            if let Some(d) = st::dict(doc, res, k) {
                d.iter().for_each(|(_, o)| references(o, &mut v, 0));
            }
        }
        v.iter().any(|id| retired.contains(id))
    };
    for p in pages {
        let Some(mut res) = st::inherited(doc, *p, "Resources").and_then(st::as_dict).cloned() else { continue };
        if named(doc, &res) {
            if let Ok(c) = contents(doc, *p) {
                prune(doc, &c, &mut res);
                if let Ok(d) = doc.get_dictionary_mut(*p) {
                    d.set("Resources", res);
                }
            }
        }
    }
    let streams: Vec<ObjectId> = doc.objects.iter().filter(|(_, o)| o.as_stream().is_ok()).map(|x| *x.0).collect();
    for id in streams {
        let Ok(Object::Stream(s)) = doc.get_object(id) else { continue };
        let Some(mut res) = st::dict(doc, &s.dict, "Resources").cloned() else { continue };
        if named(doc, &res) {
            if let Ok(c) = s.get_plain_content_with_limit(MAX_STREAM) {
                prune(doc, &c, &mut res);
                if let Ok(Object::Stream(s)) = doc.get_object_mut(id) {
                    s.dict.set("Resources", res);
                }
            }
        }
    }
    let mut reached: HashSet<ObjectId> = HashSet::new();
    let mut queue: Vec<ObjectId> = pages.to_vec();
    while let Some(id) = queue.pop() {
        if !reached.insert(id) {
            continue;
        }
        let Some(o) = doc.objects.get(&id) else { continue };
        let Some(d) = st::as_dict(o) else {
            references(o, &mut queue, 0);
            continue;
        };
        // Follow only what a page shows. An inherited resource list was dealt with above.
        for (k, v) in d.iter() {
            if !matches!(k.as_slice(), b"Parent" | b"P" | b"Pg" | b"Dest" | b"A" | b"AA" | b"IRT" | b"Popup" | b"B") {
                references(v, &mut queue, 0);
            }
        }
    }
    for id in retired.difference(&reached) {
        doc.objects.remove(id);
    }
}
