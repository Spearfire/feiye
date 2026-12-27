//! Writes the laid-out sheets as a PDF.
//!
//! Pages are placed as form XObjects, so text stays text. Only pages this module cannot
//! reproduce faithfully, and jobs with colour effects, become images.

use crate::job::Job;
use crate::layout::{Mark, Placed, Plan, Side};
use crate::settings::ColorMode;
use feiye_content::{Blend, Canvas, Font, Paint};
use feiye_core::{Color, Error, Matrix, Rect, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use feiye_doc::{structure as st, text, Tx, WorkingDoc};
use std::collections::BTreeMap;
use std::sync::Arc;

const HIDDEN: i64 = 1 << 1;
const PRINT: i64 = 1 << 2;
/// Pixels of one page image. Larger paper gets a lower resolution instead of a huge file.
const MAX_IMAGE_PIXELS: f64 = 140_000_000.0;
const JPEG_QUALITY: u8 = 90;

fn blank() -> Result<WorkingDoc> {
    let mut d = Document::with_version("1.7");
    let pages = d.add_object(dictionary! { "Type" => "Pages", "Kids" => Object::Array(vec![]), "Count" => 0 });
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    d.trailer.set("Root", root);
    let mut bytes = vec![];
    d.save_to(&mut bytes)?;
    WorkingDoc::open(bytes, None)
}

fn draw_marks(c: &mut Canvas, side: &Side) {
    if side.marks.is_empty() {
        return;
    }
    c.save().stroke_color(Color::BLACK).fill_color(Color::BLACK);
    for m in &side.marks {
        match m {
            Mark::Line { from, to, width } => c.line_width(*width).move_to(*from).line_to(*to).paint(Paint::Stroke),
            Mark::Outline { rect, width } => c.line_width(*width).rect(rect).paint(Paint::Stroke),
            Mark::Label { at, size, text } => c.text(Font::SANS, *size, *at, text),
        };
    }
    c.restore();
}

/// Replaces the page tree with one page per canvas.
fn set_pages(tx: &mut Tx, sheets: Vec<((f64, f64), Canvas)>) -> Result<()> {
    let tree = tx.reserve();
    let mut kids = Vec::with_capacity(sheets.len());
    for ((w, h), canvas) in sheets {
        let (data, resources) = canvas.finish(tx);
        let mut s = Stream::new(Dictionary::new(), data);
        let _ = s.compress();
        let contents = tx.add(s);
        let page = tx.add(dictionary! {
            "Type" => "Page", "Parent" => tree, "MediaBox" => st::rect_object(&Rect::new(0.0, 0.0, w, h)),
            "Resources" => resources, "Contents" => contents,
        });
        kids.push(Object::Reference(page));
    }
    let count = kids.len() as i64;
    tx.set(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count });
    tx.catalog_mut()?.set("Pages", tree);
    Ok(())
}

/// Borders, cut marks and labels of every side, for the rasteriser to lay over the pages.
pub(crate) fn marks_only(plan: &Plan) -> Result<Arc<Vec<u8>>> {
    let mut w = blank()?;
    w.edit("Marks", |tx| {
        let sheets = plan.sides.iter().map(|s| {
            let mut c = Canvas::new();
            draw_marks(&mut c, s);
            (s.size(), c)
        });
        set_pages(tx, sheets.collect())
    })?;
    Ok(w.bytes())
}

pub(crate) fn build(job: &Job, step: &dyn Fn(usize, usize) -> Result<()>) -> Result<WorkingDoc> {
    let raster = job.settings.as_image || !job.effects.is_none();
    let total = job.plan.sides.len();
    let mut w = if raster { blank()? } else { WorkingDoc::open(job.doc.bytes.as_ref().clone(), None)? };
    w.edit("Print", |tx| {
        let source = if raster { vec![] } else { st::pages(tx) };
        let mut forms: BTreeMap<usize, Option<ObjectId>> = BTreeMap::new();
        let mut sheets = Vec::with_capacity(total);
        for (i, side) in job.plan.sides.iter().enumerate() {
            step(i, total)?;
            let mut c = Canvas::new();
            if raster {
                let id = side_image(tx, job, i, &|| step(i, total))?;
                let (width, height) = side.size();
                c.image(id, &Rect::new(0.0, 0.0, width, height));
            } else {
                for item in &side.items {
                    let form = match forms.get(&item.page) {
                        Some(f) => *f,
                        None => {
                            let f = source.get(item.page).and_then(|p| page_form(tx, *p));
                            *forms.entry(item.page).or_insert(f)
                        }
                    };
                    place(tx, job, &mut c, item, form, side.size())?;
                }
                draw_marks(&mut c, side);
            }
            sheets.push((side.size(), c));
        }
        set_pages(tx, sheets)?;
        clean_catalog(tx, job)?;
        step(total, total)
    })?;
    Ok(w)
}

/// Everything that describes the old pages would now point nowhere.
fn clean_catalog(tx: &mut Tx, job: &Job) -> Result<()> {
    let root = tx.catalog_id()?;
    let old = tx.get_dictionary(root).map_err(Error::pdf)?.clone();
    let mut new = dictionary! { "Type" => "Catalog" };
    for key in ["Pages", "OCProperties", "OutputIntents", "Lang", "Version"] {
        if let Ok(v) = old.get(key.as_bytes()) {
            new.set(key, v.clone());
        }
    }
    tx.set(root, new);
    let title = job.settings.job_name.clone().unwrap_or_default();
    let info = tx.add(dictionary! {
        "Title" => text::string(&title), "Creator" => text::string("Feiye"),
        "CreationDate" => text::string(&text::now()),
    });
    tx.trailer_mut().set("Info", info);
    Ok(())
}

fn place(tx: &mut Tx, job: &Job, c: &mut Canvas, item: &Placed, form: Option<ObjectId>, sheet: (f64, f64)) -> Result<()> {
    c.save();
    // Clipping exactly along the edge of the paper leaves a pale line in some readers.
    let k = &item.clip;
    if k.x0 > 0.01 || k.y0 > 0.01 || k.x1 < sheet.0 - 0.01 || k.y1 < sheet.1 - 0.01 {
        c.rect(k).clip();
    }
    match form {
        Some(id) => {
            c.transform(&item.matrix()).xobject(id);
        }
        None => {
            let b = job.page_bitmap(item, job.settings.dpi as f64)?;
            let rgb: Vec<u8> = b.data.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            let id = image(tx, b.width, b.height, rgb, ColorMode::Color)?;
            c.image(id, &item.rect);
        }
    }
    c.restore();
    Ok(())
}

fn side_image(tx: &mut Tx, job: &Job, side: usize, step: &dyn Fn() -> Result<()>) -> Result<ObjectId> {
    let (w, h) = job.plan.sides[side].size();
    let most = (MAX_IMAGE_PIXELS / (w * h)).sqrt() * 72.0;
    let (pw, ph, rgb) = job.whole(side, (job.settings.dpi as f64).clamp(36.0, most.max(36.0)), step)?;
    image(tx, pw, ph, rgb, job.settings.color)
}

/// Text pages stay lossless; photographs become JPEG when that is much smaller.
fn image(tx: &mut Tx, w: u32, h: u32, rgb: Vec<u8>, color: ColorMode) -> Result<ObjectId> {
    let gray = |rgb: Vec<u8>| rgb.chunks_exact(3).map(|p| p[0]).collect::<Vec<u8>>();
    let (space, bits, raw) = match color {
        ColorMode::Color => ("DeviceRGB", 8, rgb),
        ColorMode::Gray => ("DeviceGray", 8, gray(rgb)),
        ColorMode::Mono => ("DeviceGray", 1, pack(&gray(rgb), w as usize)),
    };
    let head = || {
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
            "ColorSpace" => space, "BitsPerComponent" => bits,
        }
    };
    let jpeg = if color == ColorMode::Mono || w > 65_535 || h > 65_535 { None } else { jpeg(&raw, w, h, color) };
    let mut lossless = Stream::new(head(), raw);
    lossless.compress().map_err(Error::pdf)?;
    if let Some(j) = jpeg.filter(|j| j.len() * 3 < lossless.content.len() * 2) {
        let mut d = head();
        d.set("Filter", "DCTDecode");
        return Ok(tx.add(Stream::new(d, j).with_compression(false)));
    }
    Ok(tx.add(lossless))
}

fn jpeg(raw: &[u8], w: u32, h: u32, color: ColorMode) -> Option<Vec<u8>> {
    let kind = if color == ColorMode::Color { image::ExtendedColorType::Rgb8 } else { image::ExtendedColorType::L8 };
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).encode(raw, w, h, kind).ok()?;
    Some(out)
}

/// One bit per pixel, rows padded to bytes.
fn pack(gray: &[u8], w: usize) -> Vec<u8> {
    gray.chunks_exact(w)
        .flat_map(|row| row.chunks(8).map(|c| c.iter().enumerate().fold(0u8, |b, (i, v)| b | u8::from(*v > 127) << (7 - i))))
        .collect()
}

/// A page with its comments and fields as one form in displayed coordinates.
/// `None` when that cannot be done exactly; the caller then uses an image.
fn page_form(tx: &mut Tx, page: ObjectId) -> Option<ObjectId> {
    let g = st::geometry(tx, page);
    let looks = appearances(tx, page)?;
    let content = content_form(tx, page, &g.crop)?;
    let mut c = Canvas::new();
    c.xobject(content);
    for l in looks {
        c.save();
        if l.multiply {
            c.opacity(1.0, Blend::Multiply);
        }
        c.transform(&l.matrix).xobject(l.form).restore();
    }
    Some(c.into_form(tx, &g.crop, &g.to_display()))
}

/// `dict[key]` on the page or its ancestors, references kept so shared resources stay shared.
fn inherited_raw(doc: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut node = doc.get_dictionary(page).ok()?;
    for _ in 0..64 {
        if let Ok(o) = node.get(key) {
            return Some(o.clone());
        }
        node = st::dict(doc, node, "Parent")?;
    }
    None
}

fn content_form(tx: &mut Tx, page: ObjectId, crop: &Rect) -> Option<ObjectId> {
    let doc: &Document = tx;
    let dict = doc.get_dictionary(page).ok()?;
    let parts: Vec<&Stream> = match st::get(doc, dict, "Contents") {
        Some(Object::Stream(s)) => vec![s],
        Some(Object::Array(a)) => a.iter().filter_map(|o| st::resolve(doc, o).as_stream().ok()).collect(),
        _ => vec![],
    };
    let mut stream = match parts[..] {
        // A single stream can keep its compression untouched.
        [one] => {
            let mut s = Stream::new(Dictionary::new(), one.content.clone()).with_compression(false);
            for key in ["Filter", "DecodeParms"] {
                if let Ok(v) = one.dict.get(key.as_bytes()) {
                    s.dict.set(key, v.clone());
                }
            }
            s
        }
        _ => {
            let mut all = Vec::new();
            for p in parts {
                // Tokens never continue across streams, but a separator may be missing.
                let plain = if p.dict.has(b"Filter") { p.decompressed_content().ok()? } else { p.content.clone() };
                all.extend_from_slice(&plain);
                all.push(b'\n');
            }
            let mut s = Stream::new(Dictionary::new(), all);
            let _ = s.compress();
            s
        }
    };
    let group = st::dict(doc, dict, "Group").filter(|g| st::name(doc, g, "S").as_deref() == Some("Transparency")).cloned();
    let resources = inherited_raw(doc, page, b"Resources").unwrap_or_else(|| Object::Dictionary(Dictionary::new()));
    let d = &mut stream.dict;
    d.set("Type", "XObject");
    d.set("Subtype", "Form");
    d.set("BBox", st::rect_object(crop));
    d.set("Resources", resources);
    if let Some(g) = group {
        d.set("Group", g);
    }
    Some(tx.add(stream))
}

struct Look {
    form: ObjectId,
    /// Appearance space to page space, on top of the form's own matrix.
    matrix: Matrix,
    multiply: bool,
}

/// Normal appearances of all printable annotations, or `None` if the renderer would invent one.
fn appearances(tx: &mut Tx, page: ObjectId) -> Option<Vec<Look>> {
    let doc: &Document = tx;
    let dict = doc.get_dictionary(page).ok()?;
    let form = doc.catalog().ok().and_then(|c| st::dict(doc, c, "AcroForm"));
    let regenerate = form.and_then(|f| st::get(doc, f, "NeedAppearances")).is_some_and(|o| o.as_bool().unwrap_or(false));
    let mut found: Vec<(Object, Matrix, bool)> = vec![];
    for a in st::array(doc, dict, "Annots").into_iter().flatten() {
        let Some(a) = st::as_dict(st::resolve(doc, a)) else { continue };
        let kind = st::name(doc, a, "Subtype").unwrap_or_default();
        let flags = st::int(doc, a, "F").unwrap_or(0);
        if kind == "Popup" || kind == "Link" || flags & HIDDEN != 0 || flags & PRINT == 0 {
            continue;
        }
        let Some(rect) = st::rect(doc, a, "Rect").filter(|r| !r.is_empty()) else { continue };
        // Layers on annotations and fields the viewer must format itself.
        if a.has(b"OC") || (kind == "Widget" && regenerate) {
            return None;
        }
        let Some((raw, stream)) = normal_look(doc, a) else {
            let field_value = kind == "Widget" && (a.has(b"V") || st::dict(doc, a, "Parent").is_some_and(|p| p.has(b"V")));
            if kind == "Widget" && !field_value || a.has(b"AP") {
                // An empty field, or a state without a picture such as an unticked box.
                continue;
            }
            return None;
        };
        let own = match st::get(doc, &stream.dict, "Matrix").map(|m| st::numbers(doc, m)).as_deref() {
            Some(&[a, b, c, d, e, f]) => Matrix([a, b, c, d, e, f]),
            _ => Matrix::IDENTITY,
        };
        let Some(bbox) = st::rect(doc, &stream.dict, "BBox") else { continue };
        // ISO 32000 §12.5.5: map the transformed box onto the annotation rectangle.
        let b = own.apply_rect(&bbox);
        if b.is_empty() {
            continue;
        }
        let (sx, sy) = (rect.width() / b.width(), rect.height() / b.height());
        let m = Matrix([sx, 0.0, 0.0, sy, rect.x0 - b.x0 * sx, rect.y0 - b.y0 * sy]);
        found.push((raw, m, kind == "Highlight"));
    }
    let looks = found.into_iter().map(|(raw, matrix, multiply)| {
        let form = match raw {
            Object::Reference(id) => id,
            o => tx.add(o),
        };
        Look { form, matrix, multiply }
    });
    Some(looks.collect())
}

/// `/AP /N`, with the current state picked for check boxes. Returns the entry and its stream.
fn normal_look<'a>(doc: &'a Document, a: &'a Dictionary) -> Option<(Object, &'a Stream)> {
    let ap = st::dict(doc, a, "AP")?;
    let mut raw = ap.get(b"N").ok()?;
    if let Object::Dictionary(states) = st::resolve(doc, raw) {
        raw = states.get(st::name(doc, a, "AS")?.as_bytes()).ok()?;
    }
    Some((raw.clone(), st::resolve(doc, raw).as_stream().ok()?))
}
