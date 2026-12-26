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

const BIG: f64 = 22.0;
const SMALL: f64 = 8.0;

/// Comfortable size for a label, in points.
pub fn natural_size(l: &Label) -> (f64, f64) {
    if is_symbol(l) {
        return (36.0, 36.0);
    }
    let w = Font::SANS_BOLD.width(BIG, &l.text).max(Font::SANS.width(SMALL, &l.sub)) + 24.0;
    let flag = if is_flag(l) { 16.0 } else { 0.0 };
    (w + flag, if l.sub.is_empty() { 36.0 } else { 46.0 })
}
fn is_symbol(l: &Label) -> bool {
    matches!(l.id.as_str(), "Accepted" | "Rejected")
}
fn is_flag(l: &Label) -> bool {
    matches!(l.id.as_str(), "SignHere" | "InitialHere" | "Witness")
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
    let (nw, nh) = natural_size(l);
    let s = (w / nw).min(h / nh);
    let tint = Color::from_rgb(color.rgb().map(|v| 0.9 + v * 0.1));
    let mut c = Canvas::new();
    if is_symbol(l) {
        c.transform(&Matrix::scale(s, s).then(&Matrix::translate((w - nw * s) / 2.0, (h - nh * s) / 2.0)));
        c.stroke_color(color).line_width(6.0).round_lines();
        if l.id == "Accepted" {
            c.polyline(&[[6.0, 17.0], [14.0, 8.0], [30.0, 29.0]]);
        } else {
            c.polyline(&[[7.0, 7.0], [29.0, 29.0]]).polyline(&[[7.0, 29.0], [29.0, 7.0]]);
        }
        c.paint(Paint::Stroke);
        return as_art(tx, c, w, h);
    }
    let mut left = 0.0;
    if is_flag(l) {
        // A solid tab pointing at the place to sign.
        left = 16.0 * s;
        let i = 0.5 * s;
        let p: [Point; 5] = [[i, h / 2.0], [left, h - i], [w - i, h - i], [w - i, i], [left, i]];
        c.fill_color(color).polyline(&p).close().paint(Paint::Fill).fill_color(Color::WHITE);
    } else {
        let line = 2.2 * s;
        c.fill_color(tint).stroke_color(color).line_width(line);
        c.rounded_rect(&Rect::new(0.0, 0.0, w, h).inflate(-line / 2.0), 6.0 * s).paint(Paint::FillStroke);
        c.fill_color(color);
    }
    let mut line = |font: Font, size: f64, y: f64, text: &str| {
        let size = size * s;
        c.text(font, size, [left + (w - left - font.width(size, text)) / 2.0, h / 2.0 + y * s], text);
    };
    if l.sub.is_empty() {
        line(Font::SANS_BOLD, BIG, -BIG * 0.36, &l.text);
    } else {
        line(Font::SANS_BOLD, BIG, -3.0, &l.text);
        line(Font::SANS, SMALL, -15.0, &l.sub);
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
