use crate::font::{compressed, embed, segments, Align, Face, Font, Glyph, Segment};
use feiye_core::{Color, Matrix, Point, Rect, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};
use feiye_doc::structure as st;
use feiye_doc::Tx;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    Stroke,
    Fill,
    FillStroke,
    /// Even-odd fill.
    FillEvenOdd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Behind the existing page content.
    Under,
    Over,
}

enum Op {
    Raw(String),
    /// Glyphs whose final ids are only known after subsetting: face key, size, position matrix.
    Glyphs { face: String, size: f64, at: Matrix, glyphs: Vec<Glyph> },
}

/// Records drawing operations, then emits a content stream with exactly the resources it used.
#[derive(Default)]
pub struct Canvas {
    ops: Vec<Op>,
    fonts: BTreeSet<Font>,
    faces: BTreeMap<String, (Arc<Face>, BTreeMap<u16, String>)>,
    states: BTreeSet<(u16, Blend)>,
    xobjects: Vec<ObjectId>,
}

fn n(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

impl Canvas {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
    /// Escape hatch: literal operators.
    pub fn raw(&mut self, s: impl Into<String>) -> &mut Self {
        self.ops.push(Op::Raw(s.into()));
        self
    }
    fn op(&mut self, args: &[f64], op: &str) -> &mut Self {
        let mut s = String::new();
        for a in args {
            let _ = write!(s, "{} ", n(*a));
        }
        s.push_str(op);
        self.raw(s)
    }

    // state
    pub fn save(&mut self) -> &mut Self {
        self.raw("q")
    }
    pub fn restore(&mut self) -> &mut Self {
        self.raw("Q")
    }
    pub fn transform(&mut self, m: &Matrix) -> &mut Self {
        self.op(&m.0, "cm")
    }
    pub fn fill_color(&mut self, c: Color) -> &mut Self {
        self.op(&c.rgb(), "rg")
    }
    pub fn stroke_color(&mut self, c: Color) -> &mut Self {
        self.op(&c.rgb(), "RG")
    }
    pub fn line_width(&mut self, w: f64) -> &mut Self {
        self.op(&[w], "w")
    }
    /// Round caps and joins, for pen strokes.
    pub fn round_lines(&mut self) -> &mut Self {
        self.raw("1 J 1 j")
    }
    pub fn dash(&mut self, pattern: &[f64]) -> &mut Self {
        let p: Vec<String> = pattern.iter().map(|v| n(*v)).collect();
        self.raw(format!("[{}] 0 d", p.join(" ")))
    }
    /// Opacity (0..=1) for fills and strokes, with a blend mode.
    pub fn opacity(&mut self, alpha: f64, blend: Blend) -> &mut Self {
        let a = (alpha.clamp(0.0, 1.0) * 1000.0).round() as u16;
        self.states.insert((a, blend));
        self.raw(format!("/{} gs", state_name(a, blend)))
    }

    // paths
    pub fn move_to(&mut self, p: Point) -> &mut Self {
        self.op(&p, "m")
    }
    pub fn line_to(&mut self, p: Point) -> &mut Self {
        self.op(&p, "l")
    }
    pub fn curve_to(&mut self, a: Point, b: Point, c: Point) -> &mut Self {
        self.op(&[a[0], a[1], b[0], b[1], c[0], c[1]], "c")
    }
    pub fn close(&mut self) -> &mut Self {
        self.raw("h")
    }
    pub fn rect(&mut self, r: &Rect) -> &mut Self {
        self.op(&[r.x0, r.y0, r.width(), r.height()], "re")
    }
    pub fn polyline(&mut self, pts: &[Point]) -> &mut Self {
        for (i, p) in pts.iter().enumerate() {
            if i == 0 { self.move_to(*p) } else { self.line_to(*p) };
        }
        self
    }
    /// Smooth curve through all points (Catmull-Rom), for freehand strokes.
    pub fn smooth(&mut self, pts: &[Point]) -> &mut Self {
        if pts.len() < 3 {
            self.polyline(pts);
            if let [p] = pts {
                self.line_to(*p);
            }
            return self;
        }
        self.move_to(pts[0]);
        for i in 0..pts.len() - 1 {
            let (p0, p1) = (pts[i.saturating_sub(1)], pts[i]);
            let (p2, p3) = (pts[i + 1], pts[(i + 2).min(pts.len() - 1)]);
            let c = |a: Point, b: Point, d: Point, s: f64| [a[0] + s * (d[0] - b[0]) / 6.0, a[1] + s * (d[1] - b[1]) / 6.0];
            self.curve_to(c(p1, p0, p2, 1.0), c(p2, p1, p3, -1.0), p2);
        }
        self
    }
    pub fn ellipse(&mut self, r: &Rect) -> &mut Self {
        const K: f64 = 0.552_284_75;
        let (cx, cy) = ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
        let (rx, ry) = (r.width() / 2.0, r.height() / 2.0);
        self.move_to([r.x1, cy])
            .curve_to([r.x1, cy + ry * K], [cx + rx * K, r.y1], [cx, r.y1])
            .curve_to([cx - rx * K, r.y1], [r.x0, cy + ry * K], [r.x0, cy])
            .curve_to([r.x0, cy - ry * K], [cx - rx * K, r.y0], [cx, r.y0])
            .curve_to([cx + rx * K, r.y0], [r.x1, cy - ry * K], [r.x1, cy])
            .close()
    }
    pub fn rounded_rect(&mut self, r: &Rect, radius: f64) -> &mut Self {
        let q = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
        let k = q * (1.0 - 0.552_284_75);
        self.move_to([r.x0 + q, r.y0])
            .line_to([r.x1 - q, r.y0])
            .curve_to([r.x1 - k, r.y0], [r.x1, r.y0 + k], [r.x1, r.y0 + q])
            .line_to([r.x1, r.y1 - q])
            .curve_to([r.x1, r.y1 - k], [r.x1 - k, r.y1], [r.x1 - q, r.y1])
            .line_to([r.x0 + q, r.y1])
            .curve_to([r.x0 + k, r.y1], [r.x0, r.y1 - k], [r.x0, r.y1 - q])
            .line_to([r.x0, r.y0 + q])
            .curve_to([r.x0, r.y0 + k], [r.x0 + k, r.y0], [r.x0 + q, r.y0])
            .close()
    }
    pub fn paint(&mut self, p: Paint) -> &mut Self {
        self.raw(match p {
            Paint::Stroke => "S",
            Paint::Fill => "f",
            Paint::FillStroke => "B",
            Paint::FillEvenOdd => "f*",
        })
    }
    /// Clip to the current path.
    pub fn clip(&mut self) -> &mut Self {
        self.raw("W n")
    }

    // content
    /// Text with its baseline starting at `p`, in the current fill colour.
    pub fn text(&mut self, font: Font, size: f64, p: Point, text: &str) -> &mut Self {
        self.text_at(font, size, &Matrix::translate(p[0], p[1]), text)
    }
    /// Text with an arbitrary text matrix (rotation etc.).
    pub fn text_at(&mut self, font: Font, size: f64, m: &Matrix, text: &str) -> &mut Self {
        let mut x = 0.0;
        for seg in segments(font, text) {
            let at = Matrix::translate(x, 0.0).then(m);
            match seg {
                Segment::Standard(bytes) => {
                    self.fonts.insert(font);
                    let mut s = format!("BT /{} {} Tf ", font_name(font), n(size));
                    for v in at.0 {
                        let _ = write!(s, "{} ", n(v));
                    }
                    s.push_str("Tm <");
                    for b in &bytes {
                        let _ = write!(s, "{b:02X}");
                    }
                    s.push_str("> Tj ET");
                    self.raw(s);
                    let shown: String = bytes.iter().map(|&b| ansi_char(b)).collect();
                    x += font.width(size, &shown);
                }
                Segment::Fallback(face, glyphs) => {
                    let key = face.key.clone();
                    let used = &mut self.faces.entry(key.clone()).or_insert_with(|| (face, BTreeMap::new())).1;
                    for g in &glyphs {
                        let t = used.entry(g.id).or_default();
                        if t.is_empty() {
                            t.clone_from(&g.text);
                        }
                    }
                    let width: f64 = glyphs.iter().map(|g| g.advance).sum();
                    self.ops.push(Op::Glyphs { face: key, size, at, glyphs });
                    x += width * size / 1000.0;
                }
            }
        }
        self
    }
    /// Wrapped, aligned text from the top of `area`. Returns the height used.
    pub fn paragraph(&mut self, font: Font, size: f64, leading: f64, area: &Rect, align: Align, text: &str) -> f64 {
        let lines = font.wrap(size, text, area.width().max(1.0));
        let mut y = area.y1 - font.ascent() * size - (leading - size) / 2.0;
        for l in &lines {
            let w = font.width(size, l);
            let x = match align {
                Align::Left => area.x0,
                Align::Center => (area.x0 + area.x1 - w) / 2.0,
                Align::Right => area.x1 - w,
            };
            self.text(font, size, [x, y], l);
            y -= leading;
        }
        lines.len() as f64 * leading
    }
    /// Draws an image XObject stretched over `r`.
    pub fn image(&mut self, id: ObjectId, r: &Rect) -> &mut Self {
        self.save().transform(&Matrix([r.width(), 0.0, 0.0, r.height(), r.x0, r.y0])).xobject(id).restore()
    }
    /// Draws any XObject in the current coordinate system.
    pub fn xobject(&mut self, id: ObjectId) -> &mut Self {
        if !self.xobjects.contains(&id) {
            self.xobjects.push(id);
        }
        self.raw(format!("/{} Do", x_name(id)))
    }

    /// Writes fonts and states into the document. Returns operators and their resources.
    pub fn finish(self, tx: &mut Tx) -> (Vec<u8>, Dictionary) {
        let mut fonts = Dictionary::new();
        for f in &self.fonts {
            let font = dictionary! {
                "Type" => "Font", "Subtype" => "Type1", "BaseFont" => f.base_name(), "Encoding" => "WinAnsiEncoding" };
            fonts.set(font_name(*f), tx.add(font));
        }
        let mut embedded = BTreeMap::new();
        for (key, (face, glyphs)) in &self.faces {
            if let Some((id, map)) = embed(tx, face, glyphs) {
                let name = format!("SgU{}", id.0);
                fonts.set(name.as_str(), id);
                embedded.insert(key.clone(), (name, map));
            }
        }
        let mut out = String::new();
        for op in &self.ops {
            match op {
                Op::Raw(s) => out.push_str(s),
                Op::Glyphs { face, size, at, glyphs } => {
                    let (Some((name, map)), Some((font, _))) = (embedded.get(face), self.faces.get(face)) else { continue };
                    let _ = write!(out, "BT /{name} {} Tf ", n(*size));
                    for v in at.0 {
                        let _ = write!(out, "{} ", n(v));
                    }
                    out.push_str("Tm [<");
                    // Where the pen is, and where the shaper wants it.
                    let (mut pen, mut want, mut rise) = (0.0, 0.0, 0.0);
                    for g in glyphs {
                        let gap: f64 = want + g.offset[0] - pen;
                        if (g.offset[1] - rise).abs() > 0.5 {
                            rise = g.offset[1];
                            let _ = write!(out, ">] TJ {} Ts [<", n(rise * size / 1000.0));
                        }
                        if gap.abs() > 0.5 {
                            let _ = write!(out, "> {} <", n(-gap));
                            pen += gap;
                        }
                        let _ = write!(out, "{:04X}", map.get(g.id).unwrap_or(0));
                        pen += font.advance(g.id).round();
                        want += g.advance;
                    }
                    out.push_str(">] TJ");
                    out.push_str(if rise != 0.0 { " 0 Ts ET" } else { " ET" });
                }
            }
            out.push('\n');
        }
        let mut res = Dictionary::new();
        if !fonts.is_empty() {
            res.set("Font", fonts);
        }
        if !self.states.is_empty() {
            let mut d = Dictionary::new();
            for &(a, b) in &self.states {
                let v = st::real(a as f64 / 1000.0);
                let bm = if b == Blend::Multiply { "Multiply" } else { "Normal" };
                d.set(state_name(a, b), dictionary! { "Type" => "ExtGState", "ca" => v.clone(), "CA" => v, "BM" => bm });
            }
            res.set("ExtGState", d);
        }
        if !self.xobjects.is_empty() {
            let mut d = Dictionary::new();
            for id in &self.xobjects {
                d.set(x_name(*id), *id);
            }
            res.set("XObject", d);
        }
        (out.into_bytes(), res)
    }

    /// Turns the drawing into a form XObject (annotation appearance, stamp, watermark…).
    pub fn into_form(self, tx: &mut Tx, bbox: &Rect, matrix: &Matrix) -> ObjectId {
        let (data, res) = self.finish(tx);
        let mut d = dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "FormType" => 1, "BBox" => st::rect_object(bbox), "Resources" => res };
        if *matrix != Matrix::IDENTITY {
            d.set("Matrix", matrix.0.map(st::real).to_vec());
        }
        tx.add(compressed(d, data))
    }
}

fn ansi_char(b: u8) -> char {
    (0x80..0xA0u8)
        .contains(&b)
        .then(|| "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ".chars().find(|c| crate::font::win_ansi(*c) == Some(b)))
        .flatten()
        .unwrap_or(b as char)
}
fn font_name(f: Font) -> String {
    format!("Sg{}", f.base_name().replace('-', ""))
}
fn state_name(a: u16, b: Blend) -> String {
    format!("SgG{a}{}", if b == Blend::Multiply { "M" } else { "" })
}
fn x_name(id: ObjectId) -> String {
    format!("SgX{}", id.0)
}

/// Adds a drawing to a page, isolated from whatever graphics state the page leaves behind.
/// The drawing goes into one form XObject whose resources cannot clash with the page's.
/// Returns that form's id so callers can tag it and find it again.
pub fn append_to_page(tx: &mut Tx, page: ObjectId, canvas: Canvas, layer: Layer) -> Result<ObjectId> {
    let geometry = st::geometry(tx, page);
    let form = canvas.into_form(tx, &geometry.crop, &Matrix::IDENTITY);
    let name = x_name(form);

    // Resources may be inherited or shared between pages: give this page its own copy.
    let mut res = st::inherited(tx, page, "Resources").and_then(st::as_dict).cloned().unwrap_or_default();
    let mut xobjects = st::dict(tx, &res, "XObject").cloned().unwrap_or_default();
    xobjects.set(name.as_str(), form);
    res.set("XObject", xobjects);

    let old: Vec<Object> = match tx.get_dictionary(page).ok().and_then(|p| p.get(b"Contents").ok()) {
        Some(Object::Array(a)) => a.clone(),
        Some(Object::Reference(id)) => match tx.get_object(*id) {
            Ok(Object::Array(a)) => a.clone(),
            Ok(Object::Stream(_)) => vec![Object::Reference(*id)],
            _ => vec![],
        },
        _ => vec![],
    };
    let mut stream = |s: String| Object::Reference(tx.add(Stream::new(Dictionary::new(), s.into_bytes())));
    let contents = match layer {
        Layer::Under => {
            let mut v = vec![stream(format!("q /{name} Do Q\n"))];
            v.extend(old);
            v
        }
        Layer::Over => {
            let mut v = vec![stream("q\n".into())];
            v.extend(old);
            v.push(stream(format!("\nQ q /{name} Do Q\n")));
            v
        }
    };
    let d = tx.dict_mut(page)?;
    d.set("Resources", res);
    d.set("Contents", contents);
    Ok(form)
}
