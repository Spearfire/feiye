//! Draws annotations from their dictionaries.
//!
//! Every appearance is drawn in page coordinates (`BBox` = `Rect`, no matrix), so what is
//! recorded is what appears, and moving a comment only has to move its `Rect`.

mod icons;
mod lines;
mod markup;
mod stamp;
mod text;

pub use stamp::{adopt, direction, image_art, label_art, label_of, label_svg, natural_size, set_art, turned_rect, wrap, Label};
pub use text::{text_box_height, text_box_size};

use crate::dict as x;
use crate::model::Kind;
use feiye_content::{Canvas, Paint};
use feiye_core::{Color, Matrix, PageGeometry, Rect, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use feiye_doc::Tx;

/// A drawing and the area it needs.
pub struct Drawing {
    pub canvas: Canvas,
    pub rect: Rect,
    /// Text area inside `rect`, when a callout's leader sticks out.
    pub inner: Option<Rect>,
}
impl Drawing {
    fn new(canvas: Canvas, rect: Rect) -> Self {
        Drawing { canvas, rect, inner: None }
    }
}

/// An upright box for the reader: draw in `(0,0)-(w,h)`, transform with `m`.
pub struct Frame {
    pub m: Matrix,
    pub w: f64,
    pub h: f64,
}
impl Frame {
    /// `angle` is the text direction in user space, counter-clockwise, rounded to a quarter turn.
    pub fn new(r: &Rect, angle: f64) -> Frame {
        let quarter = (angle / 90.0).round().rem_euclid(4.0);
        let (w, h) = if quarter % 2.0 == 1.0 { (r.height(), r.width()) } else { (r.width(), r.height()) };
        let turn = Matrix::rotate(quarter * 90.0);
        let b = turn.apply_rect(&Rect::new(0.0, 0.0, w, h));
        Frame { m: turn.then(&Matrix::translate(r.x0 - b.x0, r.y0 - b.y0)), w, h }
    }
    pub fn area(&self) -> Rect {
        Rect::new(0.0, 0.0, self.w, self.h)
    }
}

/// Text direction in user space. Falls back to how the existing appearance is turned.
pub fn text_angle(doc: &Document, d: &Dictionary) -> Option<f64> {
    if let Some(r) = st::num(doc, d, "Rotate") {
        return Some(r.rem_euclid(360.0));
    }
    let matrix = st::get(doc, normal_appearance(doc, d)?.1, "Matrix").map(|m| st::numbers(doc, m))?;
    let [a, b, ..] = matrix[..] else { return None };
    Some(b.atan2(a).to_degrees().rem_euclid(360.0))
}

/// The form drawn for the annotation's current state.
pub fn normal_appearance<'a>(doc: &'a Document, d: &'a Dictionary) -> Option<(ObjectId, &'a Dictionary)> {
    let ap = st::dict(doc, d, "AP")?;
    let (id, n) = doc.dereference(ap.get(b"N").ok()?).ok()?;
    match n {
        Object::Stream(s) => Some((id?, &s.dict)),
        Object::Dictionary(states) => {
            let state = st::name(doc, d, "AS")?;
            let (id, o) = doc.dereference(states.get(state.as_bytes()).ok()?).ok()?;
            Some((id?, &o.as_stream().ok()?.dict))
        }
        _ => None,
    }
}

pub struct Pen {
    pub color: Option<Color>,
    pub fill: Option<Color>,
    pub width: f64,
    pub dash: Vec<f64>,
    pub opacity: f64,
}
impl Pen {
    fn of(doc: &Document, d: &Dictionary) -> Pen {
        let (width, dash) = x::border(doc, d);
        Pen {
            color: x::color(doc, d, "C"),
            fill: x::color(doc, d, "IC"),
            width,
            dash,
            opacity: st::num(doc, d, "CA").unwrap_or(1.0).clamp(0.0, 1.0),
        }
    }
    fn start(&self, c: &mut Canvas) {
        c.opacity(self.opacity, feiye_content::Blend::Normal).line_width(self.width);
        if let Some(k) = self.color {
            c.stroke_color(k);
        }
        if let Some(k) = self.fill {
            c.fill_color(k);
        }
        if !self.dash.is_empty() {
            c.dash(&self.dash);
        }
    }
    /// Paints the current closed path.
    fn paint(&self, c: &mut Canvas) {
        match (self.color.is_some() && self.width > 0.0, self.fill.is_some()) {
            (true, true) => c.paint(Paint::FillStroke),
            (true, false) => c.paint(Paint::Stroke),
            (false, true) => c.paint(Paint::Fill),
            _ => c.raw("n"),
        };
    }
}

fn draw(doc: &Document, d: &Dictionary, kind: Kind, geo: &PageGeometry) -> Option<Drawing> {
    let pen = Pen::of(doc, d);
    let rect = st::rect(doc, d, "Rect").unwrap_or_default();
    let reader = if x::flags(doc, d) & x::F_NO_ROTATE != 0 { 0.0 } else { geo.rotate as f64 };
    match kind {
        Kind::Highlight | Kind::Underline | Kind::Squiggly | Kind::Strikeout | Kind::Redact => {
            markup::draw(kind, &pen, &x::quads(doc, d))
        }
        Kind::Caret | Kind::Replace => {
            Some(markup::caret(&pen, rect, reader, st::name(doc, d, "Sy").as_deref() == Some("P")))
        }
        Kind::Textbox | Kind::Typewriter | Kind::Callout => Some(text::draw(doc, d, kind, &pen, rect)),
        Kind::Ink => lines::ink(&pen, &x::strokes(doc, d)),
        Kind::Line | Kind::Arrow | Kind::Distance => lines::line(doc, d, kind, &pen, geo),
        Kind::Polyline | Kind::Perimeter | Kind::Polygon | Kind::Cloud | Kind::Area | Kind::Angle => {
            lines::path(doc, d, kind, &pen, geo)
        }
        Kind::Square | Kind::Circle => Some(lines::shape(doc, d, kind, &pen, rect)),
        Kind::Note => Some(icons::note(&pen, rect, reader, &st::name(doc, d, "Name").unwrap_or_default())),
        Kind::File => Some(icons::file(&pen, rect, reader, &st::name(doc, d, "Name").unwrap_or_default())),
        Kind::Stamp | Kind::Other => None,
    }
}

/// Redraws the annotation and brings `/Rect`, `/RD` and `/AP` in line with its other entries.
pub fn refresh(tx: &mut Tx, id: ObjectId, geo: &PageGeometry) -> Result<()> {
    let d = tx.get_dictionary(id).map_err(feiye_core::Error::pdf)?.clone();
    let Some(kind) = x::kind(tx, &d) else { return Ok(()) };
    if kind == Kind::Stamp {
        return wrap(tx, id, geo);
    }
    let Some(drawing) = draw(tx, &d, kind, geo) else { return Ok(()) };
    let form = drawing.canvas.into_form(tx, &drawing.rect, &Matrix::IDENTITY);
    let turn = if kind.is_free_text() { text_angle(tx, &d) } else { None };
    let d = tx.dict_mut(id)?;
    d.set("Rect", st::rect_object(&drawing.rect));
    if let Some(inner) = &drawing.inner {
        x::set_inset(d, &drawing.rect, inner);
    }
    if let Some(a) = turn {
        // The new appearance has no matrix to read this from any more.
        d.set("Rotate", st::real(a));
    }
    d.set("AP", dictionary! { "N" => form });
    d.remove(b"AS");
    Ok(())
}
