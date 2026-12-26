//! Stamps: a piece of artwork plus a thin wrapper that sizes, turns and fades it.
//!
//! The artwork is kept as its own form. That lets any stamp, including one we did not make,
//! be resized, rotated or faded again and again without being redrawn or nested deeper.

use super::{normal_appearance, text_angle, Frame};
use crate::dict as x;
use crate::picture::Picture;
use feiye_content::{Blend, Canvas, Font, Paint};
use feiye_core::{Color, Matrix, PageGeometry, Point, Rect, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use feiye_doc::Tx;

pub struct Label {
    pub id: String,
    pub text: String,
    /// Small second line ("By … at …").
    pub sub: String,
}

const BIG: f64 = 18.0;
const SMALL: f64 = 7.5;
/// Space between the capitals, as on an engraved rubber stamp.
const TRACKING: f64 = 1.8;
/// From the outer frame to the lettering.
const PAD: f64 = 15.0;
const FLAG: f64 = 15.0;
const SYMBOL: f64 = 36.0;
const LOWER: f64 = 17.0;

fn title_width(text: &str) -> f64 {
    Font::SANS_BOLD.width(BIG, text) + TRACKING * text.chars().count().saturating_sub(1) as f64
}
/// Comfortable size for a label, in points.
pub fn natural_size(l: &Label) -> (f64, f64) {
    if is_symbol(l) {
        return (SYMBOL, SYMBOL);
    }
    let w = title_width(&l.text).max(Font::SANS.width(SMALL, &l.sub)) + 2.0 * PAD;
    (w + if is_flag(l) { FLAG } else { 0.0 }, if l.sub.is_empty() { 34.0 } else { 34.0 + LOWER })
}
fn is_symbol(l: &Label) -> bool {
    matches!(l.id.as_str(), "Accepted" | "Rejected")
}
fn is_flag(l: &Label) -> bool {
    matches!(l.id.as_str(), "SignHere" | "InitialHere" | "Witness")
}

/// One stroke or fill of a stamp, origin at the bottom left. The page and the picker draw the same list.
enum Shape {
    Frame { rect: Rect, radius: f64, line: f64 },
    Line { points: Vec<Point>, line: f64 },
    Solid(Vec<Point>),
    Text { font: Font, size: f64, tracking: f64, width: f64, at: Point, text: String, white: bool },
}

/// The artwork at scale `s`, spread over `w` x `h` points.
fn shapes(l: &Label, w: f64, h: f64) -> Vec<Shape> {
    let (nw, nh) = natural_size(l);
    let s = (w / nw).min(h / nh);
    let mut out = vec![];
    if is_symbol(l) {
        let (dx, dy) = ((w - nw * s) / 2.0, (h - nh * s) / 2.0);
        let mut stroke = |pts: &[Point]| {
            out.push(Shape::Line { points: pts.iter().map(|p| [dx + p[0] * s, dy + p[1] * s]).collect(), line: 4.5 * s });
        };
        if l.id == "Accepted" {
            stroke(&[[6.0, 17.5], [14.0, 9.5], [30.0, 27.0]]);
        } else {
            stroke(&[[8.0, 8.0], [28.0, 28.0]]);
            stroke(&[[8.0, 28.0], [28.0, 8.0]]);
        }
        return out;
    }
    let flag = is_flag(l);
    let left = if flag { FLAG * s } else { 0.0 };
    if flag {
        // A solid tab pointing at the place to sign.
        out.push(Shape::Solid(vec![[0.0, h / 2.0], [left, h], [w, h], [w, 0.0], [left, 0.0]]));
    } else {
        // A strong outer line with a hairline inside it.
        let (outer, inner, gap) = (2.0 * s, 0.6 * s, 1.8 * s);
        let all = Rect::new(0.0, 0.0, w, h);
        out.push(Shape::Frame { rect: all.inflate(-outer / 2.0), radius: 4.0 * s, line: outer });
        out.push(Shape::Frame { rect: all.inflate(-(outer + gap + inner / 2.0)), radius: 1.6 * s, line: inner });
    }
    let mut text = |font: Font, size: f64, tracking: f64, width: f64, y: f64, text: &str| {
        let x = left + (w - left - width * s) / 2.0;
        out.push(Shape::Text { font, size: size * s, tracking: tracking * s, width: width * s, at: [x, y], text: text.into(), white: flag });
    };
    // Capitals are 0.72 of the size tall; centring them needs half of that.
    let middle = if l.sub.is_empty() { h / 2.0 } else { h / 2.0 + (LOWER - 5.0) / 2.0 * s };
    text(Font::SANS_BOLD, BIG, TRACKING, title_width(&l.text), middle - BIG * 0.36 * s, &l.text);
    if !l.sub.is_empty() {
        text(Font::SANS, SMALL, 0.0, Font::SANS.width(SMALL, &l.sub), h / 2.0 - 14.5 * s, &l.sub);
    }
    out
}

/// The same artwork as a picture for the stamp picker.
pub fn label_svg(l: &Label, color: &str) -> String {
    use std::fmt::Write;
    let (w, h) = natural_size(l);
    let mut out = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.2} {h:.2}" width="{w:.2}" height="{h:.2}" fill="none" stroke-linecap="round" stroke-linejoin="round">"#);
    let path = |pts: &[Point]| pts.iter().map(|p| format!("{:.2},{:.2}", p[0], h - p[1])).collect::<Vec<_>>().join(" ");
    for shape in shapes(l, w, h) {
        let _ = match shape {
            Shape::Frame { rect: r, radius, line } => write!(
                out,
                r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{radius}" stroke="{color}" stroke-width="{line}"/>"#,
                r.x0, h - r.y1, r.width(), r.height()
            ),
            Shape::Line { points, line } => write!(out, r#"<polyline points="{}" stroke="{color}" stroke-width="{line}"/>"#, path(&points)),
            Shape::Solid(points) => write!(out, r#"<polygon points="{}" fill="{color}"/>"#, path(&points)),
            Shape::Text { font, size, width, at, text, white, .. } => write!(
                out,
                r#"<text x="{:.2}" y="{:.2}" fill="{}" font-family="Arial,Helvetica,sans-serif" font-weight="{}" font-size="{size}" textLength="{:.2}" lengthAdjust="spacing">{}</text>"#,
                at[0],
                h - at[1],
                if white { "#fff" } else { color },
                if font == Font::SANS_BOLD { 700 } else { 400 },
                width,
                text.replace('&', "&amp;").replace('<', "&lt;")
            ),
        };
    }
    out + "</svg>"
}

fn as_art(tx: &mut Tx, c: Canvas, w: f64, h: f64) -> ObjectId {
    let id = c.into_form(tx, &Rect::new(0.0, 0.0, w, h), &Matrix::IDENTITY);
    group(tx, id);
    id
}
/// Opacity set outside a form only fades it as a whole when it is a transparency group.
fn group(tx: &mut Tx, form: ObjectId) {
    let missing = tx.get_object(form).ok().and_then(st::as_dict).is_some_and(|d| !d.has(b"Group"));
    if missing {
        if let Ok(d) = tx.dict_mut(form) {
            d.set("Group", dictionary! { "Type" => "Group", "S" => "Transparency" });
        }
    }
}

/// Draws a text stamp `w` x `h` points large.
pub fn label_art(tx: &mut Tx, l: &Label, color: Color, w: f64, h: f64) -> ObjectId {
    let mut c = Canvas::new();
    c.stroke_color(color).fill_color(color).round_lines();
    for shape in shapes(l, w, h) {
        match shape {
            Shape::Frame { rect, radius, line } => c.line_width(line).rounded_rect(&rect, radius).paint(Paint::Stroke),
            Shape::Line { points, line } => c.line_width(line).polyline(&points).paint(Paint::Stroke),
            Shape::Solid(points) => c.polyline(&points).close().paint(Paint::Fill),
            Shape::Text { font, size, tracking, at, text, white, .. } => {
                c.fill_color(if white { Color::WHITE } else { color });
                c.raw(format!("{tracking:.3} Tc")).text(font, size, at, &text)
            }
        };
    }
    as_art(tx, c, w, h)
}

/// Artwork from a picture, with its size at 96 pixels per inch.
pub fn image_art(tx: &mut Tx, p: Picture) -> (ObjectId, f64, f64) {
    let (w, h) = (p.width as f64 * 0.75, p.height as f64 * 0.75);
    let image = p.embed(tx);
    let mut c = Canvas::new();
    c.image(image, &Rect::new(0.0, 0.0, w, h));
    (as_art(tx, c, w, h), w, h)
}

struct Art {
    form: ObjectId,
    /// Direction the artwork itself already faces.
    base: f64,
}

fn known_art(doc: &Document, d: &Dictionary) -> Option<Art> {
    let own = st::dict(doc, d, x::PRIVATE)?;
    let form = x::reference(own, "Art").filter(|id| doc.objects.contains_key(id))?;
    // Another program may have replaced the appearance since; then ours is out of date.
    let current = normal_appearance(doc, d).map(|a| a.0);
    (current.is_none() || current == x::reference(own, "Form"))
        .then(|| Art { form, base: st::num(doc, own, "Base").unwrap_or(0.0) })
}

pub fn direction(doc: &Document, d: &Dictionary, geo: &PageGeometry) -> f64 {
    text_angle(doc, d).unwrap_or(geo.rotate as f64)
}

/// Remembers the current appearance as the artwork, before the entries describing it change.
pub fn adopt(tx: &mut Tx, id: ObjectId, geo: &PageGeometry) -> Result<()> {
    let Ok(d) = tx.get_dictionary(id) else { return Ok(()) };
    if known_art(tx, d).is_some() {
        return Ok(());
    }
    let Some((form, _)) = normal_appearance(tx, d) else { return Ok(()) };
    let base = direction(tx, d, geo);
    let d = tx.dict_mut(id)?;
    d.set("Rotate", st::real(base));
    d.set(x::PRIVATE, dictionary! { "Art" => form, "Base" => st::real(base), "Form" => form });
    Ok(())
}

/// Gives a stamp new artwork.
pub fn set_art(d: &mut Dictionary, form: ObjectId, label: Option<&Label>) {
    let mut own = dictionary! { "Art" => form, "Base" => 0 };
    if let Some(l) = label {
        own.set("Text", feiye_doc::text::string(&l.text));
        own.set("Sub", feiye_doc::text::string(&l.sub));
    }
    d.set(x::PRIVATE, own);
    d.remove(b"AP");
}

/// The wording of a stamp we drew, so it can be redrawn in another colour.
pub fn label_of(doc: &Document, d: &Dictionary) -> Option<Label> {
    let own = st::dict(doc, d, x::PRIVATE)?;
    Some(Label {
        id: st::name(doc, d, "Name").unwrap_or_default(),
        text: st::text(doc, own, "Text")?,
        sub: st::text(doc, own, "Sub").unwrap_or_default(),
    })
}

fn art_bounds(doc: &Document, form: ObjectId) -> Option<Rect> {
    let d = st::as_dict(doc.get_object(form).ok()?)?;
    let b = st::rect(doc, d, "BBox")?;
    let m = match st::get(doc, d, "Matrix").map(|m| st::numbers(doc, m)).unwrap_or_default()[..] {
        [a, b, c, d, e, f] => Matrix([a, b, c, d, e, f]),
        _ => Matrix::IDENTITY,
    };
    Some(m.apply_rect(&b)).filter(|r| !r.is_empty())
}

fn turned(w: f64, h: f64, degrees: f64) -> (f64, f64) {
    let (s, c) = degrees.to_radians().sin_cos();
    (w * c.abs() + h * s.abs(), w * s.abs() + h * c.abs())
}

/// The rectangle a stamp needs after turning from `old` to `new` degrees without changing size.
pub fn turned_rect(doc: &Document, d: &Dictionary, rect: &Rect, old: f64, new: f64) -> Rect {
    let Some(art) = known_art(doc, d) else { return *rect };
    let Some(a) = art_bounds(doc, art.form) else { return *rect };
    let old = old - art.base;
    let (w, h) = if is_quarter(old) {
        let f = Frame::new(rect, old);
        (f.w, f.h)
    } else {
        let (bw, bh) = turned(a.width(), a.height(), old);
        let s = (rect.width() / bw).min(rect.height() / bh);
        (a.width() * s, a.height() * s)
    };
    let (w, h) = turned(w, h, new - art.base);
    let (cx, cy) = ((rect.x0 + rect.x1) / 2.0, (rect.y0 + rect.y1) / 2.0);
    Rect::new(cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0)
}
fn is_quarter(angle: f64) -> bool {
    let r = angle.rem_euclid(90.0);
    r < 0.05 || r > 89.95
}

/// Fits the artwork into `/Rect`: stretched at quarter turns, in proportion at other angles.
pub fn wrap(tx: &mut Tx, id: ObjectId, geo: &PageGeometry) -> Result<()> {
    adopt(tx, id, geo)?;
    let d = tx.get_dictionary(id).map_err(feiye_core::Error::pdf)?;
    let Some(art) = known_art(tx, d) else { return Ok(()) };
    let (Some(a), Some(rect)) = (art_bounds(tx, art.form), st::rect(tx, d, "Rect")) else { return Ok(()) };
    let total = direction(tx, d, geo);
    let opacity = st::num(tx, d, "CA").unwrap_or(1.0);
    let turn = total - art.base;
    let origin = Matrix::translate(-a.x0, -a.y0);
    let m = if is_quarter(turn) {
        let f = Frame::new(&rect, turn);
        origin.then(&Matrix::scale(f.w / a.width(), f.h / a.height())).then(&f.m)
    } else {
        let (bw, bh) = turned(a.width(), a.height(), turn);
        let s = (rect.width() / bw).min(rect.height() / bh);
        Matrix::translate(-(a.x0 + a.x1) / 2.0, -(a.y0 + a.y1) / 2.0)
            .then(&Matrix::scale(s, s))
            .then(&Matrix::rotate(turn))
            .then(&Matrix::translate((rect.x0 + rect.x1) / 2.0, (rect.y0 + rect.y1) / 2.0))
    };
    if opacity < 1.0 {
        group(tx, art.form);
    }
    let mut c = Canvas::new();
    c.save().opacity(opacity, Blend::Normal).transform(&m).xobject(art.form).restore();
    let form = c.into_form(tx, &rect, &Matrix::IDENTITY);
    let mut own = match st::dict(tx, tx.get_dictionary(id).map_err(feiye_core::Error::pdf)?, x::PRIVATE) {
        Some(o) => o.clone(),
        None => Dictionary::new(),
    };
    own.set("Form", form);
    let d = tx.dict_mut(id)?;
    d.set(x::PRIVATE, Object::Dictionary(own));
    d.set("Rotate", st::real(total.rem_euclid(360.0)));
    d.set("AP", dictionary! { "N" => form });
    d.remove(b"AS");
    Ok(())
}
