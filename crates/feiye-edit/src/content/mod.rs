//! Editing what is drawn on a page: text lines, images and vector shapes.
//!
//! Every edit replaces the operators of one object and restores the state later operators
//! rely on, so the rest of the page is drawn exactly as before.

mod fonts;
mod interp;
pub(crate) mod lexer;

use crate::picture;
use crate::util::{compressed, content_streams, merge_resources, own_resources, refs, stream_data};
use fonts::{PdfFont, Unit};
use interp::{Item, Program, Show};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, Writer};
use serde::Serialize;
use feiye_content::{Align, Canvas, Font};
use feiye_core::{Color, Error, Matrix, Rect, Result};
use feiye_doc::{structure as st, Tx};
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Image,
    Path,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageObject {
    /// Valid until the page changes.
    pub id: String,
    pub kind: Kind,
    pub rect: Rect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<Font>,
    /// Font size as seen on the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    pub editable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

const NESTED: &str = "This is part of a reusable graphic that may appear in several places.";

// ---- reading ---------------------------------------------------------------

/// The page's streams joined into one buffer, remembering where each came from.
struct Contents {
    data: Vec<u8>,
    parts: Vec<(ObjectId, usize, usize)>,
}

impl Contents {
    fn load(doc: &Document, page: ObjectId) -> Contents {
        let mut c = Contents { data: vec![], parts: vec![] };
        for id in content_streams(doc, page) {
            let from = c.data.len();
            c.data.extend(stream_data(doc, id));
            c.parts.push((id, from, c.data.len()));
            c.data.push(b'\n');
        }
        c
    }

    /// Applies replacements (sorted here) and points the page at the new streams. Streams may
    /// be shared with other pages, so they are never changed in place.
    fn replace(&self, tx: &mut Tx, page: ObjectId, mut edits: Vec<(usize, usize, Vec<u8>)>) -> Result<()> {
        edits.sort_by_key(|e| e.0);
        let whole = [(None, 0, self.data.len())];
        let fits = |e: &(usize, usize, Vec<u8>)| self.parts.iter().any(|p| p.1 <= e.0 && e.1 <= p.2);
        let parts: Vec<(Option<ObjectId>, usize, usize)> = if edits.iter().all(fits) {
            self.parts.iter().map(|p| (Some(p.0), p.1, p.2)).collect()
        } else {
            // An operator runs across a stream boundary: join them all.
            whole.to_vec()
        };
        let mut ids = vec![];
        for (old, from, to) in parts {
            let mine: Vec<_> = edits.iter().filter(|e| from <= e.0 && e.1 <= to).collect();
            if let (Some(old), true) = (old, mine.is_empty()) {
                ids.push(old);
                continue;
            }
            let mut out = vec![];
            let mut at = from;
            for (a, b, new) in mine {
                out.extend_from_slice(&self.data[at..(*a).max(at)]);
                out.push(b'\n');
                out.extend_from_slice(new);
                out.push(b'\n');
                at = (*b).max(at);
            }
            out.extend_from_slice(&self.data[at..to]);
            ids.push(tx.add(compressed(Dictionary::new(), out)));
        }
        tx.dict_mut(page)?.set("Contents", refs(&ids));
        Ok(())
    }
}

/// What an object is made of.
enum Part {
    Text(Vec<Show>),
    Image { op: usize, ctm: Matrix },
    Path { first: usize, last: usize, ctm: Matrix, clips: bool },
}
struct Found {
    info: PageObject,
    part: Part,
}

/// Groups text operators into lines; producers often write word by word or even letter by letter.
fn objects(p: &Program, data: &[u8]) -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    // Text continues the last text object even when a shape was drawn in between.
    let mut last_text: Option<(usize, bool)> = None;
    for (n, d) in p.items.iter().enumerate() {
        let (part, mut info) = match &d.item {
            Item::Text(s) => {
                let font = &p.fonts[s.state.font.unwrap_or(0)];
                if s.state.mode == 3 || s.text.is_empty() {
                    continue;
                }
                let rect = s.rect(font);
                if let Some((i, _)) = last_text.filter(|l| l.1 == d.nested) {
                    let f = &mut out[i];
                    if let Part::Text(line) = &mut f.part {
                        if let Some(space) = line.last().and_then(|a| continues(a, s)) {
                            let text = f.info.text.get_or_insert_default();
                            if space && !text.ends_with(' ') && !s.text.starts_with(' ') {
                                text.push(' ');
                            }
                            text.push_str(&s.text);
                            f.info.rect = f.info.rect.union(&rect);
                            line.push(s.clone());
                            continue;
                        }
                    }
                }
                if s.text.trim().is_empty() {
                    continue;
                }
                last_text = Some((out.len(), d.nested));
                let info = PageObject {
                    id: String::new(),
                    kind: Kind::Text,
                    rect,
                    text: Some(s.text.clone()),
                    font: Some(font.style),
                    size: Some((s.axis().1 * 100.0).round() / 100.0),
                    color: s.state.fill,
                    editable: font.problem.is_none() && s.state.mode < 4,
                    reason: match font.problem {
                        Some(r) => Some(r.into()),
                        None => (s.state.mode >= 4).then(|| "This text also cuts out what is drawn after it.".into()),
                    },
                };
                (Part::Text(vec![s.clone()]), info)
            }
            Item::Image { op, ctm } => {
                let rect = ctm.apply_rect(&Rect::new(0.0, 0.0, 1.0, 1.0));
                (Part::Image { op: *op, ctm: *ctm }, shape(Kind::Image, rect, None))
            }
            Item::Path { first, last, ctm, rect, color, clips } => {
                let mut info = shape(Kind::Path, *rect, *color);
                if *clips {
                    info.editable = false;
                    info.reason = Some("This shape also limits where later content is visible.".into());
                }
                (Part::Path { first: *first, last: *last, ctm: *ctm, clips: *clips }, info)
            }
        };
        if d.nested {
            info.editable = false;
            info.reason = Some(NESTED.into());
            info.id = format!("n{n}");
        }
        out.push(Found { info, part });
    }
    for f in &mut out {
        if f.info.id.is_empty() {
            f.info.id = identify(p, data, &f.part);
        }
    }
    out
}

fn shape(kind: Kind, rect: Rect, color: Option<Color>) -> PageObject {
    PageObject { id: String::new(), kind, rect, text: None, font: None, size: None, color, editable: true, reason: None }
}

/// Position plus a hash of the operators, so an outdated id is noticed instead of hitting
/// whatever moved into its place.
fn identify(p: &Program, data: &[u8], part: &Part) -> String {
    let (letter, ops): (char, Vec<usize>) = match part {
        Part::Text(line) => ('t', line.iter().map(|s| s.op).collect()),
        Part::Image { op, .. } => ('i', vec![*op]),
        Part::Path { first, last, .. } => ('p', vec![*first, *last]),
    };
    let mut h = 0xcbf29ce484222325u64;
    for op in &ops {
        for b in &data[p.ops[*op].start..p.ops[*op].end] {
            h = (h ^ *b as u64).wrapping_mul(0x100000001b3);
        }
    }
    format!("{letter}{}-{:08x}", p.ops[ops[0]].start, h as u32)
}

/// Whether `b` goes on in the line `a` started; the value says if a space lies between them.
fn continues(a: &Show, b: &Show) -> Option<bool> {
    let ((ua, sa), (ub, sb)) = (a.axis(), b.axis());
    let same = a.state.font == b.state.font
        && a.state.fill == b.state.fill
        && a.state.mode == b.state.mode
        && (sa - sb).abs() <= 0.02 * sa
        && ua[0] * ub[0] + ua[1] * ub[1] > 0.9998;
    if !same {
        return None;
    }
    let (from, to) = (a.end(), b.origin());
    let d = [to[0] - from[0], to[1] - from[1]];
    let along = (d[0] * ua[0] + d[1] * ua[1]) / sa.max(1e-6);
    let across = (d[0] * ua[1] - d[1] * ua[0]) / sa.max(1e-6);
    (across.abs() < 0.12 && (-0.3..1.2).contains(&along)).then_some(along > 0.15)
}

/// Objects on a page, in drawing order. Invisible text (the layer OCR adds) and our own
/// decorations are left out.
pub fn list(doc: &Document, page: usize) -> Result<Vec<PageObject>> {
    let id = st::page(doc, page)?;
    let c = Contents::load(doc, id);
    let p = interp::run(doc, id, &c.data);
    let crop = st::geometry(doc, id).crop;
    let touches = |r: &Rect| r.x1 >= crop.x0 && r.x0 <= crop.x1 && r.y1 >= crop.y0 && r.y0 <= crop.y1;
    Ok(objects(&p, &c.data).into_iter().map(|f| f.info).filter(|o| touches(&o.rect)).collect())
}

fn find(p: &Program, data: &[u8], id: &str) -> Result<Found> {
    let f = objects(p, data)
        .into_iter()
        .find(|f| f.info.id == id)
        .ok_or_else(|| Error::NotFound("The page has changed. Select the object again.".into()))?;
    if let (false, Some(why)) = (f.info.editable, &f.info.reason) {
        return Err(Error::Unsupported(why.clone()));
    }
    Ok(f)
}

// ---- writing operators -----------------------------------------------------

type Edit = (usize, usize, Vec<u8>);

fn matrix(m: &Matrix) -> String {
    m.0.map(|v| {
        let s = format!("{v:.6}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" { "0".to_string() } else { s.to_string() }
    })
    .join(" ")
}
fn operand(o: &Object) -> Vec<u8> {
    let mut v = vec![];
    // Writing to memory cannot fail.
    let _ = Writer::write_object(&mut v, o);
    v
}

/// Wraps operators so they are drawn through `t` (in page space), whatever the current matrix is.
fn wrapped(ctm: &Matrix, t: &Matrix, ops: &[u8]) -> Result<Vec<u8>> {
    let m = local(ctm, t)?;
    Ok([format!("q {} cm\n", matrix(&m)).as_bytes(), ops, b"\nQ"].concat())
}
/// The page-space transform `t` expressed in the coordinates `ctm` maps from.
fn local(ctm: &Matrix, t: &Matrix) -> Result<Matrix> {
    let back = ctm.invert().ok_or_else(|| Error::Unsupported("This object has no visible size.".into()))?;
    Ok(ctm.then(t).then(&back))
}

/// The parts of `'` and `"` that are not about showing text.
fn preamble(p: &Program, s: &Show) -> String {
    let op = &p.ops[s.op];
    match op.name.as_slice() {
        b"'" => "T*\n".into(),
        b"\"" => format!("{} Tw {} Tc T*\n", op.num(0), op.num(1)),
        _ => String::new(),
    }
}

/// Puts the text position where the original operator would have left it.
fn advance(s: &Show, x: f64) -> String {
    let unit = s.state.size * s.state.stretch;
    let n = if unit.abs() > 1e-9 { -x * 1000.0 / unit } else { 0.0 };
    if n.abs() < 1e-4 { String::new() } else { format!("[{n:.4}] TJ\n") }
}
fn back_in_line(s: &Show) -> String {
    format!("{} Tm\n{}", matrix(&s.line), advance(s, s.before + s.advance))
}

/// Removes a text operator without moving what follows it.
fn silence(p: &Program, s: &Show) -> Edit {
    let op = &p.ops[s.op];
    (op.start, op.end, (preamble(p, s) + &advance(s, s.advance)).into_bytes())
}

/// Stops screen readers and copying from returning the old text.
fn drop_actual_text(p: &Program, line: &[Show], edits: &mut Vec<Edit>) {
    let mut seen = std::collections::BTreeSet::new();
    for i in line.iter().filter_map(|s| s.actual).filter(|i| seen.insert(*i)) {
        let op = &p.ops[i];
        let [tag, Object::Dictionary(d)] = op.args.as_slice() else { continue };
        let mut d = d.clone();
        d.remove(b"ActualText");
        edits.push((op.start, op.end, [operand(tag), b" ".to_vec(), operand(&Object::Dictionary(d)), b" BDC".to_vec()].concat()));
    }
}

// ---- commands --------------------------------------------------------------

/// Changes the text of a line, and optionally its font, size or colour. The original font is
/// used when it certainly has every character; otherwise the closest standard font.
#[allow(clippy::too_many_arguments)]
pub fn edit_text(
    tx: &mut Tx,
    page: usize,
    id: &str,
    text: &str,
    font: Option<Font>,
    size: Option<f64>,
    color: Option<Color>,
) -> Result<()> {
    let page_id = st::page(tx, page)?;
    let c = Contents::load(tx, page_id);
    if text.trim().is_empty() {
        return delete(tx, page, &[id.to_string()]);
    }
    if size.is_some_and(|s| !(0.5..=2000.0).contains(&s)) {
        return Err(Error::Invalid("Enter a font size between 1 and 2000.".into()));
    }
    let (mut edits, mut extra) = (vec![], None);
    {
        let p = interp::run(tx, page_id, &c.data);
        let found = find(&p, &c.data, id)?;
        let Part::Text(line) = &found.part else { return Err(Error::Invalid("That object is not text.".into())) };
        let old = &found.info;
        let new_font = font.filter(|f| Some(*f) != old.font);
        let new_color = color.filter(|c| Some(*c) != old.color);
        let new_size = size.zip(old.size).filter(|(n, o)| (n - o).abs() > 0.01).map(|(n, o)| n / o.max(1e-6));
        if old.text.as_deref() == Some(text) && new_font.is_none() && new_color.is_none() && new_size.is_none() {
            return Ok(());
        }
        let first = &line[0];
        let index = first.state.font.unwrap_or(0);
        let original = &p.fonts[index];
        let size = first.state.size * new_size.unwrap_or(1.0);
        let lines: Vec<&str> = text.lines().collect();
        let row = |i: usize| Matrix::translate(0.0, -(i as f64) * 1.2 * size).then(&first.tm());
        let units: Option<Vec<Vec<Unit>>> = if new_font.is_none() && !first.state.font_name.is_empty() {
            lines.iter().map(|l| original.encode(l, &p.seen[index])).collect()
        } else {
            None
        };
        let mut out = preamble(&p, first).into_bytes();
        if let Some(c) = new_color {
            let [r, g, b] = c.rgb();
            write(&mut out, &format!("{r:.4} {g:.4} {b:.4} rg\n"));
        }
        let mut font_changed = false;
        if let Some(units) = &units {
            if new_size.is_some() {
                out.extend(operand(&Object::Name(first.state.font_name.clone())));
                write(&mut out, &format!(" {size:.4} Tf\n"));
                font_changed = true;
            }
            for (i, l) in units.iter().enumerate() {
                write(&mut out, &format!("{} Tm\n", matrix(&row(i))));
                out.extend(show_units(original, l));
            }
        } else {
            let mut canvas = Canvas::new();
            let flip = if size < 0.0 { -1.0 } else { 1.0 };
            for (i, l) in lines.iter().enumerate() {
                let m = Matrix::scale(flip * first.state.stretch, flip)
                    .then(&Matrix::translate(0.0, first.state.rise))
                    .then(&row(i));
                canvas.text_at(new_font.unwrap_or(original.style), size.abs(), &m, l);
            }
            extra = Some((canvas, std::mem::take(&mut out)));
            font_changed = true;
        }
        // Back to the state the following operators expect.
        let mut tail = vec![];
        if extra.is_some() {
            let s = &first.state;
            write(&mut tail, &format!("{} Tc {} Tw {} Tz {} Ts\n", s.char_space, s.word_space, s.stretch * 100.0, s.rise));
        }
        if font_changed {
            if let Some((a, b)) = first.state.font_src {
                tail.extend_from_slice(&c.data[a..b]);
                tail.push(b'\n');
            }
        }
        if new_color.is_some() {
            for &(a, b) in &first.state.fill_src {
                tail.extend_from_slice(&c.data[a..b]);
                tail.push(b'\n');
            }
            if first.state.fill_src.is_empty() {
                write(&mut tail, "0 g\n");
            }
        }
        write(&mut tail, &back_in_line(first));
        let op = &p.ops[first.op];
        match &mut extra {
            // The drawing needs the document to finish; filled in below.
            Some(_) => edits.push((op.start, op.end, tail)),
            None => {
                out.extend(tail);
                edits.push((op.start, op.end, out));
            }
        }
        edits.extend(line[1..].iter().map(|s| silence(&p, s)));
        drop_actual_text(&p, line, &mut edits);
    }
    if let Some((canvas, head)) = extra {
        let (ops, res) = canvas.finish(tx);
        let mut new = head;
        write(&mut new, "0 Tc 0 Tw 100 Tz 0 Ts\n");
        // We are inside a text object already, so the canvas's own BT and ET have to go.
        for l in ops.split(|b| *b == b'\n') {
            let l = l.strip_prefix(b"BT ").unwrap_or(l);
            new.extend_from_slice(l.strip_suffix(b" ET").unwrap_or(l));
            new.push(b'\n');
        }
        new.extend(std::mem::take(&mut edits[0].2));
        edits[0].2 = new;
        add_resources(tx, page_id, &res)?;
    }
    c.replace(tx, page_id, edits)
}

fn write(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
}

fn show_units(font: &PdfFont, units: &[Unit]) -> Vec<u8> {
    let mut parts: Vec<Object> = vec![];
    let mut run: Vec<u32> = vec![];
    let flush = |run: &mut Vec<u32>, parts: &mut Vec<Object>| {
        if !run.is_empty() {
            parts.push(Object::String(font.join(run), StringFormat::Hexadecimal));
            run.clear();
        }
    };
    for u in units {
        match u {
            Unit::Code(c) => run.push(*c),
            Unit::Gap => {
                flush(&mut run, &mut parts);
                parts.push(Object::Integer(-270));
            }
        }
    }
    flush(&mut run, &mut parts);
    [operand(&Object::Array(parts)), b" TJ\n".to_vec()].concat()
}

fn add_resources(tx: &mut Tx, page: ObjectId, extra: &Dictionary) -> Result<()> {
    if extra.is_empty() {
        return Ok(());
    }
    let mut res = own_resources(tx, page);
    merge_resources(tx, &mut res, extra);
    tx.dict_mut(page)?.set("Resources", res);
    Ok(())
}

/// Moves and stretches an object from its current rectangle to `rect`.
pub fn relocate(tx: &mut Tx, page: usize, id: &str, rect: Rect) -> Result<()> {
    if ![rect.x0, rect.y0, rect.x1, rect.y1].iter().all(|v| v.is_finite() && v.abs() < 1e6) {
        return Err(Error::Invalid("That position is outside the page.".into()));
    }
    let page_id = st::page(tx, page)?;
    let c = Contents::load(tx, page_id);
    let mut edits = vec![];
    {
        let p = interp::run(tx, page_id, &c.data);
        let found = find(&p, &c.data, id)?;
        let old = found.info.rect;
        let k = |new: f64, old: f64| if old > 1e-3 && new > 1e-3 { new / old } else { 1.0 };
        let t = Matrix::translate(-old.x0, -old.y0)
            .then(&Matrix::scale(k(rect.width(), old.width()), k(rect.height(), old.height())))
            .then(&Matrix::translate(rect.x0, rect.y0));
        match &found.part {
            Part::Image { op, ctm } => {
                let op = &p.ops[*op];
                edits.push((op.start, op.end, wrapped(ctm, &t, &c.data[op.start..op.end])?));
            }
            Part::Path { first, last, ctm, .. } => {
                let (a, b) = (p.ops[*first].start, p.ops[*last].end);
                edits.push((a, b, wrapped(ctm, &t, &c.data[a..b])?));
            }
            Part::Text(line) => {
                for s in line {
                    let op = &p.ops[s.op];
                    let tm = s.tm().then(&local(&s.state.ctm, &t)?);
                    let mut out = preamble(&p, s).into_bytes();
                    write(&mut out, &format!("{} Tm\n", matrix(&tm)));
                    if let Some(arg) = op.args.last() {
                        out.extend(operand(arg));
                        write(&mut out, if matches!(arg, Object::Array(_)) { " TJ\n" } else { " Tj\n" });
                    }
                    write(&mut out, &back_in_line(s));
                    edits.push((op.start, op.end, out));
                }
            }
        }
    }
    c.replace(tx, page_id, edits)
}

pub fn delete(tx: &mut Tx, page: usize, ids: &[String]) -> Result<()> {
    let page_id = st::page(tx, page)?;
    let c = Contents::load(tx, page_id);
    let mut edits: Vec<Edit> = vec![];
    {
        let p = interp::run(tx, page_id, &c.data);
        for id in ids {
            match find(&p, &c.data, id)?.part {
                Part::Image { op, .. } => edits.push((p.ops[op].start, p.ops[op].end, vec![])),
                Part::Path { first, last, clips, .. } if !clips => {
                    edits.push((p.ops[first].start, p.ops[last].end, vec![]))
                }
                Part::Path { .. } => {}
                Part::Text(line) => {
                    edits.extend(line.iter().map(|s| silence(&p, s)));
                    drop_actual_text(&p, &line, &mut edits);
                }
            }
        }
    }
    edits.sort_by_key(|e| e.0);
    edits.dedup_by_key(|e| e.0);
    c.replace(tx, page_id, edits)
}

/// Swaps the picture. The new one is fitted into the old one's place without distortion.
pub fn replace_image(tx: &mut Tx, page: usize, id: &str, image: &[u8]) -> Result<()> {
    let page_id = st::page(tx, page)?;
    let c = Contents::load(tx, page_id);
    let (span, box_w, box_h) = {
        let p = interp::run(tx, page_id, &c.data);
        let Part::Image { op, ctm } = find(&p, &c.data, id)?.part else {
            return Err(Error::Invalid("That object is not an image.".into()));
        };
        let m = ctm.0;
        ((p.ops[op].start, p.ops[op].end), m[0].hypot(m[1]), m[2].hypot(m[3]))
    };
    let pic = picture::embed(tx, image)?;
    let k = (box_w / pic.width).min(box_h / pic.height);
    let (sx, sy) = if box_w > 0.0 && box_h > 0.0 { (pic.width * k / box_w, pic.height * k / box_h) } else { (1.0, 1.0) };
    let m = Matrix([sx, 0.0, 0.0, sy, (1.0 - sx) / 2.0, (1.0 - sy) / 2.0]);
    let name = format!("SgX{}", pic.id.0);
    add_resources(tx, page_id, &xobject(&name, pic.id))?;
    c.replace(tx, page_id, vec![(span.0, span.1, format!("q {} cm /{name} Do Q", matrix(&m)).into_bytes())])
}

fn xobject(name: &str, id: ObjectId) -> Dictionary {
    let mut x = Dictionary::new();
    x.set(name, id);
    let mut res = Dictionary::new();
    res.set("XObject", x);
    res
}

/// Adds wrapped text inside `rect`, upright as the page is displayed.
pub fn add_text(tx: &mut Tx, page: usize, rect: Rect, text: &str, font: Font, size: f64, color: Color, align: Align) -> Result<()> {
    if text.trim().is_empty() {
        return Err(Error::Invalid("Enter some text.".into()));
    }
    if !(0.5..=2000.0).contains(&size) {
        return Err(Error::Invalid("Enter a font size between 1 and 2000.".into()));
    }
    let id = st::page(tx, page)?;
    let g = st::geometry(tx, id);
    let mut c = Canvas::new();
    c.save().transform(&g.from_display()).fill_color(color);
    c.paragraph(font, size, size * 1.2, &g.to_display().apply_rect(&rect), align, text);
    c.restore();
    let (ops, res) = c.finish(tx);
    append(tx, id, ops, &res)
}

/// Adds an image, fitted into `rect` and upright as the page is displayed.
pub fn add_image(tx: &mut Tx, page: usize, rect: Rect, image: &[u8]) -> Result<()> {
    if rect.is_empty() {
        return Err(Error::Invalid("Draw a larger area for the image.".into()));
    }
    let id = st::page(tx, page)?;
    let pic = picture::embed(tx, image)?;
    let g = st::geometry(tx, id);
    let r = g.to_display().apply_rect(&rect);
    let k = (r.width() / pic.width).min(r.height() / pic.height);
    let (w, h) = (pic.width * k, pic.height * k);
    let (x, y) = ((r.x0 + r.x1 - w) / 2.0, (r.y0 + r.y1 - h) / 2.0);
    let m = Matrix([w, 0.0, 0.0, h, x, y]).then(&g.from_display());
    let name = format!("SgX{}", pic.id.0);
    append(tx, id, format!("q {} cm /{name} Do Q\n", matrix(&m)).into_bytes(), &xobject(&name, pic.id))
}

/// Appends operators to the page itself (not as a form), so they can be edited again later.
fn append(tx: &mut Tx, page: ObjectId, ops: Vec<u8>, res: &Dictionary) -> Result<()> {
    let c = Contents::load(tx, page);
    let clean = interp::run(tx, page, &c.data).clean;
    let mut ids: Vec<ObjectId> = c.parts.iter().map(|p| p.0).collect();
    if !clean {
        let (_, open) = lexer::balance(&c.data);
        let mut tail = String::from("\n");
        for _ in 0..open + 1 {
            let _ = writeln!(tail, "Q");
        }
        ids.insert(0, tx.add(Stream::new(Dictionary::new(), b"q\n".to_vec())));
        ids.push(tx.add(Stream::new(Dictionary::new(), tail.into_bytes())));
    }
    ids.push(tx.add(compressed(Dictionary::new(), ops)));
    add_resources(tx, page, res)?;
    tx.dict_mut(page)?.set("Contents", refs(&ids));
    Ok(())
}
