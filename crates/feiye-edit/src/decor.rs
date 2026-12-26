//! Headers and footers, watermarks, backgrounds and Bates numbers.
//!
//! Each decoration is a form XObject marked in its `/PieceInfo`, drawn inside an
//! `/Artifact` section. Listing and removing look for that mark, so nothing else is touched.

use crate::content::lexer;
use crate::picture;
use crate::util::{compressed, content_streams, own_resources, refs, stream_data};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use feiye_content::{Blend, Canvas, Font, Layer, Paint};
use feiye_core::{Color, Error, Matrix, PageGeometry, Rect, Result};
use feiye_doc::{structure as st, text, Tx};
use std::collections::{BTreeSet, HashMap, HashSet};

const APP: &str = "Feiye";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    HeaderFooter,
    Watermark,
    Background,
    Bates,
}

impl Kind {
    const ALL: [Kind; 4] = [Kind::HeaderFooter, Kind::Watermark, Kind::Background, Kind::Bates];
    fn tag(self) -> &'static str {
        match self {
            Kind::HeaderFooter => "HeaderFooter",
            Kind::Watermark => "Watermark",
            Kind::Background => "Background",
            Kind::Bates => "Bates",
        }
    }
    /// Standard artifact properties, so screen readers skip the decoration.
    fn artifact(self) -> &'static str {
        match self {
            Kind::HeaderFooter => "/Type /Pagination /Subtype /Header",
            Kind::Watermark => "/Type /Pagination /Subtype /Watermark",
            Kind::Background => "/Type /Background",
            Kind::Bates => "/Type /Pagination /Subtype /BatesN",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    #[default]
    Center,
    Tl,
    Tc,
    Tr,
    Cl,
    Cr,
    Bl,
    Bc,
    Br,
}

impl Position {
    /// Horizontal and vertical place: 0 left/bottom, 0.5 centre, 1 right/top.
    fn anchor(self) -> (f64, f64) {
        match self {
            Position::Center => (0.5, 0.5),
            Position::Tl => (0.0, 1.0),
            Position::Tc => (0.5, 1.0),
            Position::Tr => (1.0, 1.0),
            Position::Cl => (0.0, 0.5),
            Position::Cr => (1.0, 0.5),
            Position::Bl => (0.0, 0.0),
            Position::Bc => (0.5, 0.0),
            Position::Br => (1.0, 0.0),
        }
    }
}

// ---- finding and removing --------------------------------------------------

/// The mark on one of our forms: its kind and the text it shows.
fn mark(doc: &Document, form: &Dictionary) -> Option<(Kind, String)> {
    let private = st::dict(doc, st::dict(doc, st::dict(doc, form, "PieceInfo")?, APP)?, "Private")?;
    let kind = st::name(doc, private, "Kind")?;
    let kind = Kind::ALL.into_iter().find(|k| k.tag() == kind)?;
    Some((kind, st::text(doc, private, "Text").unwrap_or_default()))
}

/// Decorations on a page: resource name, kind, text.
fn on_page(doc: &Document, page: ObjectId) -> Vec<(Vec<u8>, Kind, String)> {
    let Some(res) = st::inherited(doc, page, "Resources").and_then(st::as_dict) else { return vec![] };
    let Some(x) = st::dict(doc, res, "XObject") else { return vec![] };
    x.iter()
        .filter_map(|(name, o)| {
            let (kind, text) = mark(doc, st::as_dict(st::resolve(doc, o))?)?;
            Some((name.clone(), kind, text))
        })
        .collect()
}

pub fn list(doc: &Document) -> Vec<Kind> {
    let found: BTreeSet<Kind> = st::pages(doc).into_iter().flat_map(|p| on_page(doc, p)).map(|d| d.1).collect();
    found.into_iter().collect()
}

/// Whether an XObject of a page is one of our decorations.
pub(crate) fn is_decoration(doc: &Document, form: &Dictionary) -> bool {
    mark(doc, form).is_some()
}

/// Removes every decoration of one kind. Returns how many pages changed.
pub fn remove(tx: &mut Tx, kind: Kind) -> Result<usize> {
    let mut n = 0;
    for page in st::pages(tx) {
        n += strip(tx, page, kind)? as usize;
    }
    Ok(n)
}

fn strip(tx: &mut Tx, page: ObjectId, kind: Kind) -> Result<bool> {
    let names: HashSet<Vec<u8>> =
        on_page(tx, page).into_iter().filter(|d| d.1 == kind).map(|d| d.0).collect();
    if names.is_empty() {
        return Ok(false);
    }
    let mut streams: Vec<(ObjectId, Option<Vec<u8>>)> = vec![];
    for id in content_streams(tx, page) {
        let data = stream_data(tx, id);
        streams.push((id, cut_out(&data, &names)));
    }
    // Drop what became empty, then the q/Q pair that shielded our drawing from the page's state.
    let trimmed = |tx: &Tx, s: &(ObjectId, Option<Vec<u8>>)| match &s.1 {
        Some(d) => d.trim_ascii().to_vec(),
        None => {
            let small = matches!(tx.get_object(s.0), Ok(Object::Stream(s)) if s.content.len() < 64);
            if small { stream_data(tx, s.0).trim_ascii().to_vec() } else { b"...".to_vec() }
        }
    };
    streams.retain(|s| s.1.is_none() || !trimmed(tx, s).is_empty());
    while streams.len() >= 2 && trimmed(tx, &streams[0]) == b"q" && trimmed(tx, &streams[streams.len() - 1]) == b"Q" {
        streams.pop();
        streams.remove(0);
    }
    let ids: Vec<ObjectId> = streams
        .into_iter()
        .map(|(id, new)| match new {
            Some(data) => tx.add(compressed(Dictionary::new(), data)),
            None => id,
        })
        .collect();
    let mut res = own_resources(tx, page);
    let mut x = st::dict(tx, &res, "XObject").cloned().unwrap_or_default();
    for n in &names {
        x.remove(n);
    }
    if x.is_empty() {
        res.remove(b"XObject");
    } else {
        res.set("XObject", x);
    }
    let d = tx.dict_mut(page)?;
    d.set("Resources", res);
    if ids.is_empty() {
        d.remove(b"Contents");
    } else {
        d.set("Contents", refs(&ids));
    }
    Ok(true)
}

/// Removes `/name Do` together with the artifact section or `q … Q` that wraps only it.
fn cut_out(data: &[u8], names: &HashSet<Vec<u8>>) -> Option<Vec<u8>> {
    let ops = lexer::parse(data);
    let mut cuts: Vec<(usize, usize)> = vec![];
    for (i, op) in ops.iter().enumerate() {
        if op.name != b"Do" || !op.name_arg(0).is_some_and(|n| names.contains(n)) {
            continue;
        }
        let (mut a, mut b) = (i, i);
        while a > 0 && b + 1 < ops.len() {
            let wraps = matches!(
                (ops[a - 1].name.as_slice(), ops[b + 1].name.as_slice()),
                (b"BDC", b"EMC") | (b"q", b"Q")
            ) && (ops[a - 1].name != b"BDC" || ops[a - 1].name_arg(0) == Some(b"Artifact"));
            if !wraps {
                break;
            }
            a -= 1;
            b += 1;
        }
        cuts.push((ops[a].start, ops[b].end));
    }
    if cuts.is_empty() {
        return None;
    }
    let mut out = vec![];
    let mut at = 0;
    for (a, b) in cuts {
        out.extend_from_slice(&data[at..a.max(at)]);
        at = b.max(at);
    }
    out.extend_from_slice(&data[at..]);
    Some(out)
}

// ---- placing ---------------------------------------------------------------

fn finish_form(tx: &mut Tx, c: Canvas, bbox: &Rect, kind: Kind, label: &str) -> Result<ObjectId> {
    let form = c.into_form(tx, bbox, &Matrix::IDENTITY);
    let now = Object::string_literal(text::now());
    let private = dictionary! { "Kind" => kind.tag(), "Text" => text::string(label) };
    let info = dictionary! { APP => dictionary! { "LastModified" => now.clone(), "Private" => private } };
    let d = tx.dict_mut(form)?;
    d.set("LastModified", now);
    d.set("PieceInfo", info);
    Ok(form)
}

fn place(tx: &mut Tx, page: ObjectId, form: ObjectId, kind: Kind, layer: Layer) -> Result<()> {
    let name = format!("SgX{}", form.0);
    let mut res = own_resources(tx, page);
    let mut x = st::dict(tx, &res, "XObject").cloned().unwrap_or_default();
    x.set(name.as_str(), form);
    res.set("XObject", x);
    let draw = format!("q /Artifact << {} >> BDC /{name} Do EMC Q\n", kind.artifact());
    let mut add = |s: String| tx.add(Stream::new(Dictionary::new(), s.into_bytes()));
    let mut contents;
    match layer {
        Layer::Under => {
            let draw = add(draw);
            contents = content_streams(tx, page);
            // A watermark behind the text still belongs in front of the background.
            let backgrounds: HashSet<Vec<u8>> =
                on_page(tx, page).into_iter().filter(|d| d.1 == Kind::Background).map(|d| d.0).collect();
            let at = if kind == Kind::Background || backgrounds.is_empty() {
                0
            } else {
                contents.iter().position(|c| cut_out(&stream_data(tx, *c), &backgrounds).is_some()).map_or(0, |i| i + 1)
            };
            contents.insert(at, draw);
        }
        Layer::Over => {
            contents = vec![add("q\n".into())];
            let (close, draw) = (add("\nQ\n".into()), add(draw));
            contents.extend(content_streams(tx, page));
            contents.extend([close, draw]);
        }
    }
    let d = tx.dict_mut(page)?;
    d.set("Resources", res);
    d.set("Contents", refs(&contents));
    Ok(())
}

struct Target {
    index: usize,
    id: ObjectId,
    geometry: PageGeometry,
    media: Rect,
}

fn targets(tx: &Tx, pages: &[usize]) -> Vec<Target> {
    let ids = st::pages(tx);
    pages
        .iter()
        .map(|&index| {
            let id = ids[index];
            let geometry = st::geometry(tx, id);
            Target { index, id, geometry, media: st::page_box(tx, id, "MediaBox").unwrap_or(geometry.crop) }
        })
        .collect()
}

fn check_size(size: f64) -> Result<f64> {
    if size.is_finite() && (0.0..=2000.0).contains(&size) {
        return Ok(size);
    }
    Err(Error::Invalid("Enter a font size between 1 and 2000.".into()))
}

// ---- header, footer, Bates -------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Texts {
    pub tl: String,
    pub tc: String,
    pub tr: String,
    pub bl: String,
    pub bc: String,
    pub br: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct HeaderFooter {
    #[serde(default)]
    pub texts: Texts,
    #[serde(default)]
    pub font: Font,
    pub size: Option<f64>,
    pub color: Option<Color>,
    /// Distance from the page edge: top, right, bottom, left.
    pub margins: Option<[f64; 4]>,
    /// Number of the first selected page. Without it pages show their position in the document.
    pub start: Option<i64>,
}

/// Values for `{title}` and `{file}`.
#[derive(Debug, Clone, Default)]
pub struct Names {
    pub title: String,
    pub file: String,
}

/// Replaces existing headers and footers on the given pages.
pub fn header_footer(tx: &mut Tx, pages: &[usize], h: &HeaderFooter, names: &Names) -> Result<()> {
    let t = &h.texts;
    let slots = [(&t.tl, 0.0, 1), (&t.tc, 0.5, 1), (&t.tr, 1.0, 1), (&t.bl, 0.0, 0), (&t.bc, 0.5, 0), (&t.br, 1.0, 0)];
    if slots.iter().all(|s| s.0.trim().is_empty()) {
        return Err(Error::Invalid("Enter some text for the header or footer.".into()));
    }
    let size = check_size(h.size.unwrap_or(10.0))?.max(1.0);
    let [mt, mr, mb, ml] = h.margins.unwrap_or([36.0, 72.0, 36.0, 72.0]);
    let total = st::pages(tx).len();
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut shared: HashMap<String, ObjectId> = HashMap::new();
    for (n, p) in targets(tx, pages).into_iter().enumerate() {
        let number = h.start.map_or(p.index as i64 + 1, |s| s + n as i64);
        let last = h.start.map_or(total as i64, |s| s + pages.len() as i64 - 1);
        let bates = on_page(tx, p.id).into_iter().find(|d| d.1 == Kind::Bates).map(|d| d.2);
        let fill = |s: &str| {
            expand(s, &|token| match token {
                "page" => Some(number.to_string()),
                "pages" => Some(last.to_string()),
                "date" => Some(date.clone()),
                "title" => Some(names.title.clone()),
                "file" => Some(names.file.clone()),
                "bates" => Some(bates.clone().unwrap_or_else(|| format!("{number:06}"))),
                _ => None,
            })
        };
        let texts = slots.map(|s| fill(s.0));
        strip(tx, p.id, Kind::HeaderFooter)?;
        let g = p.geometry;
        // Pages that end up looking the same share one drawing.
        let key = format!("{texts:?}{:?}{:?}{}", g.crop, p.media, g.rotate);
        let form = match shared.get(&key) {
            Some(f) => *f,
            None => {
                let mut c = Canvas::new();
                c.save().transform(&g.from_display()).fill_color(h.color.unwrap_or_default());
                for row in [1, 0] {
                    // Neighbours in a row must not run into each other.
                    let widths: Vec<f64> = (0..6)
                        .filter(|i| slots[*i].2 == row)
                        .map(|i| texts[i].lines().map(|l| h.font.width(size, l)).fold(0.0, f64::max))
                        .collect();
                    let k = row_scale(&widths, (g.width - ml - mr).max(10.0), size);
                    let size = size * k;
                    for (i, (_, across, _)) in slots.iter().enumerate().filter(|(_, s)| s.2 == row) {
                        let lines: Vec<&str> = texts[i].lines().collect();
                        for (l, line) in lines.iter().enumerate() {
                            let w = h.font.width(size, line);
                            let x = ml + (g.width - ml - mr - w) * across;
                            let y = if row == 1 {
                                g.height - mt - h.font.ascent() * size - l as f64 * size * 1.2
                            } else {
                                mb + h.font.descent() * size + (lines.len() - 1 - l) as f64 * size * 1.2
                            };
                            c.text(h.font, size, [x, y], line);
                        }
                    }
                }
                c.restore();
                let form = finish_form(tx, c, &p.media, Kind::HeaderFooter, "")?;
                shared.insert(key, form);
                form
            }
        };
        place(tx, p.id, form, Kind::HeaderFooter, Layer::Over)?;
    }
    Ok(())
}

/// Factor that makes left, centre and right text fit side by side.
fn row_scale(w: &[f64], room: f64, size: f64) -> f64 {
    let gap = size;
    let [l, c, r] = [w[0], w[1], w[2]];
    let needed = if c > 0.0 {
        // The centre text is centred, so the wider side decides.
        let side = l.max(r);
        c + if side > 0.0 { 2.0 * (side + gap) } else { 0.0 }
    } else {
        l + r + if l > 0.0 && r > 0.0 { gap } else { 0.0 }
    };
    if needed > room { (room / needed).max(0.2) } else { 1.0 }
}

/// Replaces `{token}`; unknown tokens stay as typed.
fn expand(s: &str, value: &impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('{') {
        out.push_str(&rest[..a]);
        rest = &rest[a..];
        match rest.find('}').and_then(|b| Some((b, value(&rest[1..b].to_lowercase())?))) {
            Some((b, v)) => {
                out.push_str(&v);
                rest = &rest[b + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Bates {
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    pub digits: Option<usize>,
    pub start: Option<u64>,
    pub position: Option<Position>,
    #[serde(default)]
    pub font: Font,
    pub size: Option<f64>,
    pub color: Option<Color>,
}

/// Numbers pages in the order given. Returns the next unused number.
pub fn bates(tx: &mut Tx, pages: &[usize], b: &Bates) -> Result<u64> {
    let digits = b.digits.unwrap_or(6);
    if !(1..=15).contains(&digits) {
        return Err(Error::Invalid("Bates numbers can have 1 to 15 digits.".into()));
    }
    let start = b.start.unwrap_or(1);
    let size = check_size(b.size.unwrap_or(10.0))?.max(1.0);
    let end = start.saturating_add(pages.len() as u64);
    if end > 10u64.pow(digits as u32) {
        return Err(Error::Invalid(format!("{digits} digits are not enough for these pages. Use more digits.")));
    }
    let (ax, ay) = b.position.unwrap_or(Position::Br).anchor();
    const EDGE: f64 = 20.0;
    for (n, p) in targets(tx, pages).into_iter().enumerate() {
        strip(tx, p.id, Kind::Bates)?;
        let g = p.geometry;
        let label = format!("{}{:0digits$}{}", b.prefix, start + n as u64, b.suffix);
        let size = size * ((g.width - 2.0 * EDGE).max(10.0) / b.font.width(size, &label).max(1.0)).min(1.0);
        let (w, h) = (b.font.width(size, &label), size * (b.font.ascent() + b.font.descent()));
        let x = EDGE + (g.width - 2.0 * EDGE - w) * ax;
        let y = EDGE + (g.height - 2.0 * EDGE - h) * ay + b.font.descent() * size;
        let mut c = Canvas::new();
        c.save().transform(&g.from_display()).fill_color(b.color.unwrap_or_default());
        c.text(b.font, size, [x, y], &label).restore();
        let form = finish_form(tx, c, &p.media, Kind::Bates, &label)?;
        place(tx, p.id, form, Kind::Bates, Layer::Over)?;
    }
    Ok(end)
}

// ---- watermark, background -------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Watermark {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub font: Font,
    /// 0 fits the text to the page.
    #[serde(default)]
    pub size: f64,
    pub color: Option<Color>,
    pub opacity: Option<f64>,
    /// Degrees, counter-clockwise.
    pub angle: Option<f64>,
    /// 1 = the size asked for, or as large as fits.
    pub scale: Option<f64>,
    #[serde(default)]
    pub position: Position,
    #[serde(default)]
    pub behind: bool,
    #[serde(default)]
    pub tile: bool,
}

/// Replaces the watermark on the given pages. An image takes precedence over text.
pub fn watermark(tx: &mut Tx, pages: &[usize], w: &Watermark, image: Option<&[u8]>) -> Result<()> {
    let words = w.text.as_deref().unwrap_or("").trim().to_string();
    if image.is_none() && words.is_empty() {
        return Err(Error::Invalid("Enter the watermark text or choose an image.".into()));
    }
    let size = check_size(w.size)?;
    let scale = w.scale.unwrap_or(1.0);
    if !(scale.is_finite() && scale > 0.0) {
        return Err(Error::Invalid("Enter a scale larger than zero.".into()));
    }
    let picture = image.map(|b| picture::embed(tx, b)).transpose()?;
    let angle = w.angle.unwrap_or(if picture.is_some() { 0.0 } else { 45.0 });
    let lines: Vec<&str> = words.lines().collect();
    // Natural size of the artwork; text at one point.
    let (nw, nh) = match &picture {
        Some(p) => (p.width, p.height),
        None => {
            (lines.iter().map(|l| w.font.width(1.0, l)).fold(0.01, f64::max), 0.9 + (lines.len() - 1) as f64 * 1.2)
        }
    };
    let (sin, cos) = (angle.to_radians().sin().abs(), angle.to_radians().cos().abs());
    // Bounds after turning, for artwork scaled by 1.
    let (bw, bh) = (nw * cos + nh * sin, nw * sin + nh * cos);

    let mut shared: HashMap<String, ObjectId> = HashMap::new();
    for p in targets(tx, pages) {
        let g = p.geometry;
        let key = format!("{:?}{:?}{}", g.crop, p.media, g.rotate);
        strip(tx, p.id, Kind::Watermark)?;
        let form = match shared.get(&key) {
            Some(f) => *f,
            None => {
                let room = if w.tile { 0.3 } else { 0.9 };
                let fit = (g.width * room / bw).min(g.height * room / bh);
                let k = scale * if size > 0.0 && picture.is_none() { size } else { fit };
                let (bw, bh) = (bw * k, bh * k);
                let mut c = Canvas::new();
                c.save().transform(&g.from_display()).opacity(w.opacity.unwrap_or(0.3), Blend::Normal);
                c.fill_color(w.color.unwrap_or(Color { r: 128, g: 128, b: 128 }));
                for centre in centres(w, &g, bw, bh) {
                    c.save().transform(&Matrix::rotate(angle).then(&Matrix::translate(centre[0], centre[1])));
                    match &picture {
                        Some(i) => {
                            let (hw, hh) = (nw * k / 2.0, nh * k / 2.0);
                            c.image(i.id, &Rect::new(-hw, -hh, hw, hh));
                        }
                        None => {
                            for (l, line) in lines.iter().enumerate() {
                                let x = -w.font.width(k, line) / 2.0;
                                let y = nh * k / 2.0 - w.font.ascent() * k - l as f64 * 1.2 * k;
                                c.text(w.font, k, [x, y], line);
                            }
                        }
                    }
                    c.restore();
                }
                c.restore();
                let form = finish_form(tx, c, &p.media, Kind::Watermark, &words)?;
                shared.insert(key, form);
                form
            }
        };
        place(tx, p.id, form, Kind::Watermark, if w.behind { Layer::Under } else { Layer::Over })?;
    }
    Ok(())
}

fn centres(w: &Watermark, g: &PageGeometry, bw: f64, bh: f64) -> Vec<[f64; 2]> {
    if !w.tile {
        const EDGE: f64 = 18.0;
        let (ax, ay) = w.position.anchor();
        let along = |side: f64, art: f64, a: f64| {
            if a == 0.5 { side / 2.0 } else { EDGE + art / 2.0 + (side - 2.0 * EDGE - art) * a }
        };
        return vec![[along(g.width, bw, ax), along(g.height, bh, ay)]];
    }
    // At most 40 x 40 copies, whatever size was asked for.
    let (dx, dy) = ((bw * 1.25).max(g.width / 40.0), (bh * 1.25).max(g.height / 40.0));
    let (nx, ny) = ((g.width / dx).ceil().max(1.0), (g.height / dy).ceil().max(1.0));
    let mut out = vec![];
    for j in 0..ny as usize {
        for i in 0..nx as usize {
            out.push([
                g.width / 2.0 + (i as f64 - (nx - 1.0) / 2.0) * dx,
                g.height / 2.0 + (j as f64 - (ny - 1.0) / 2.0) * dy,
            ]);
        }
    }
    out
}

/// Replaces the background on the given pages: a colour, an image that covers the page, or both.
pub fn background(tx: &mut Tx, pages: &[usize], color: Option<Color>, image: Option<&[u8]>, opacity: Option<f64>) -> Result<()> {
    if color.is_none() && image.is_none() {
        return Err(Error::Invalid("Choose a background colour or image.".into()));
    }
    let picture = image.map(|b| picture::embed(tx, b)).transpose()?;
    let mut shared: HashMap<String, ObjectId> = HashMap::new();
    for p in targets(tx, pages) {
        let g = p.geometry;
        strip(tx, p.id, Kind::Background)?;
        let key = format!("{:?}{:?}{}", g.crop, p.media, g.rotate);
        let form = match shared.get(&key) {
            Some(f) => *f,
            None => {
                let mut c = Canvas::new();
                c.save().opacity(opacity.unwrap_or(1.0), Blend::Normal);
                if let Some(color) = color {
                    c.fill_color(color).rect(&p.media).paint(Paint::Fill);
                }
                if let Some(i) = &picture {
                    let k = (g.width / i.width).max(g.height / i.height);
                    let (hw, hh) = (i.width * k / 2.0, i.height * k / 2.0);
                    c.rect(&g.crop).clip().transform(&g.from_display());
                    let (x, y) = (g.width / 2.0, g.height / 2.0);
                    c.image(i.id, &Rect::new(x - hw, y - hh, x + hw, y + hh));
                }
                c.restore();
                let form = finish_form(tx, c, &p.media, Kind::Background, "")?;
                shared.insert(key, form);
                form
            }
        };
        place(tx, p.id, form, Kind::Background, Layer::Under)?;
    }
    Ok(())
}
