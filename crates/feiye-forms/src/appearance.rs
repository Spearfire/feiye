//! Draws widgets. Every viewer then shows the same thing, and nothing depends on
//! `/NeedAppearances`, which makes each program redraw the form its own way.

use crate::model::{FieldValue, Kind, MarkStyle};
use crate::tree::{caption, flag, Da, Node, Widget};
use feiye_content::{Align, Canvas, Family, Font, Paint};
use feiye_core::{Color, Matrix, Rect, Result};
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use feiye_doc::Tx;

const SELECTION: Color = Color { r: 153, g: 193, b: 218 };
const RED: Color = Color { r: 255, g: 0, b: 0 };
const MIN_SIZE: f64 = 4.0;
/// Automatic size of multi-line text and lists before shrinking.
const FLOWING_SIZE: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderStyle {
    Solid,
    Dashed,
    Beveled,
    Inset,
    Underline,
}

/// Decoration of a widget: `/MK`, `/BS`, `/Border`.
#[derive(Debug, Clone)]
pub struct Look {
    pub border: Option<Color>,
    pub fill: Option<Color>,
    pub width: f64,
    pub style: BorderStyle,
    dash: Vec<f64>,
    /// Counter-clockwise quarter turns times 90.
    pub rotate: i64,
    caption: String,
    icon: Option<ObjectId>,
}

impl Look {
    pub fn read(doc: &Document, widget: ObjectId) -> Look {
        let empty = Dictionary::new();
        let w = doc.get_dictionary(widget).unwrap_or(&empty);
        let mk = st::dict(doc, w, "MK").unwrap_or(&empty);
        let color = |key: &str| Color::from_components(&st::numbers(doc, st::get(doc, mk, key)?));
        let bs = st::dict(doc, w, "BS").unwrap_or(&empty);
        let legacy = st::get(doc, w, "Border").map(|b| st::numbers(doc, b)).unwrap_or_default();
        let width = st::num(doc, bs, "W").or(legacy.get(2).copied()).unwrap_or(1.0);
        let icon_only = st::int(doc, mk, "TP") == Some(1);
        Look {
            border: color("BC"),
            fill: color("BG"),
            width: if width.is_finite() { width.clamp(0.0, 100.0) } else { 1.0 },
            style: match st::name(doc, bs, "S").as_deref() {
                Some("D") => BorderStyle::Dashed,
                Some("B") => BorderStyle::Beveled,
                Some("I") => BorderStyle::Inset,
                Some("U") => BorderStyle::Underline,
                _ => BorderStyle::Solid,
            },
            dash: st::get(doc, bs, "D").map(|d| st::numbers(doc, d)).filter(|d| d.iter().sum::<f64>() > 0.0).unwrap_or(vec![3.0]),
            rotate: st::int(doc, mk, "R").unwrap_or(0).rem_euclid(360) / 90 * 90,
            caption: caption(doc, w).unwrap_or_default(),
            icon: mk.get(b"I").and_then(Object::as_reference).ok().filter(|_| icon_only),
        }
    }

    /// The mark's ZapfDingbats character is how `/MK/CA` records the style.
    pub fn mark(&self, kind: Kind) -> MarkStyle {
        match self.caption.chars().next() {
            Some('l') => MarkStyle::Circle,
            Some('8') => MarkStyle::Cross,
            Some('u') => MarkStyle::Diamond,
            Some('n') => MarkStyle::Square,
            Some('H') => MarkStyle::Star,
            Some('4') => MarkStyle::Check,
            _ if kind == Kind::Radio => MarkStyle::Circle,
            _ => MarkStyle::Check,
        }
    }

    /// Space the border takes on each side.
    fn inset(&self) -> f64 {
        let doubled = matches!(self.style, BorderStyle::Beveled | BorderStyle::Inset);
        if self.border.is_none() && !doubled { 0.0 } else { self.width * if doubled { 2.0 } else { 1.0 } }
    }

    fn decorate(&self, c: &mut Canvas, r: &Rect, round: bool, pressed: bool) {
        let shape = |c: &mut Canvas, r: &Rect| {
            if round { c.ellipse(r) } else { c.rect(r) };
        };
        let r = if round { square(r) } else { *r };
        let fill = if pressed { Some(shade(self.fill.unwrap_or(Color::WHITE), 0.75)) } else { self.fill };
        if let Some(f) = fill {
            c.save().fill_color(f);
            shape(c, &r);
            c.paint(Paint::Fill).restore();
        }
        let w = self.width;
        if w <= 0.0 || r.width() <= 2.0 * w || r.height() <= 2.0 * w {
            return;
        }
        let edge = match (self.style, pressed) {
            (BorderStyle::Beveled, false) => Some((Color::WHITE, shade(self.fill.unwrap_or(Color::WHITE), 0.5))),
            (BorderStyle::Beveled, true) | (BorderStyle::Inset, _) => {
                Some((Color::from_rgb([0.5; 3]), Color::from_rgb([0.75; 3])))
            }
            _ => None,
        };
        if let (Some((top_left, bottom_right)), false) = (edge, round) {
            let (o, i) = (r.inflate(-w), r.inflate(-2.0 * w));
            if !i.is_empty() {
                c.save().fill_color(top_left);
                c.polyline(&[[o.x0, o.y0], [o.x0, o.y1], [o.x1, o.y1], [i.x1, i.y1], [i.x0, i.y1], [i.x0, i.y0]]);
                c.close().paint(Paint::Fill).fill_color(bottom_right);
                c.polyline(&[[o.x1, o.y1], [o.x1, o.y0], [o.x0, o.y0], [i.x0, i.y0], [i.x1, i.y0], [i.x1, i.y1]]);
                c.close().paint(Paint::Fill).restore();
            }
        }
        if let Some(b) = self.border {
            c.save().stroke_color(b).line_width(w);
            if self.style == BorderStyle::Dashed {
                c.dash(&self.dash);
            }
            if self.style == BorderStyle::Underline {
                c.move_to([r.x0, r.y0 + w / 2.0]).line_to([r.x1, r.y0 + w / 2.0]);
            } else {
                shape(c, &r.inflate(-w / 2.0));
            }
            c.paint(Paint::Stroke).restore();
        }
    }
}

fn shade(c: Color, k: f64) -> Color {
    Color::from_rgb(c.rgb().map(|v| v * k))
}
fn square(r: &Rect) -> Rect {
    let h = r.width().min(r.height()) / 2.0;
    let (x, y) = ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
    Rect::new(x - h, y - h, x + h, y + h)
}

/// Line distance as a fraction of the size: the font's bounding box, like Acrobat.
fn leading(f: Font) -> f64 {
    match f.family {
        Family::Sans => 1.156,
        Family::Serif => 1.116,
        Family::Mono => 1.055,
    }
}

/// The standard font closest to the one `/DA` names.
fn font_of(doc: &Document, da: &Da) -> Font {
    let named = || {
        let form = st::dict(doc, doc.catalog().ok()?, "AcroForm")?;
        let font = st::dict(doc, st::dict(doc, st::dict(doc, form, "DR")?, "Font")?, &da.font)?;
        st::name(doc, font, "BaseFont")
    };
    Font::from_name(&named().unwrap_or_else(|| da.font.clone()))
}

/// The space a widget draws in, upright, and the matrix that turns it into place.
fn frame(rect: &Rect, rotate: i64) -> (Rect, Matrix) {
    let (w, h) = (rect.width(), rect.height());
    match rotate {
        90 => (Rect::new(0.0, 0.0, h, w), Matrix([0.0, 1.0, -1.0, 0.0, w, 0.0])),
        180 => (Rect::new(0.0, 0.0, w, h), Matrix([-1.0, 0.0, 0.0, -1.0, w, h])),
        270 => (Rect::new(0.0, 0.0, h, w), Matrix([0.0, -1.0, 1.0, 0.0, 0.0, h])),
        _ => (Rect::new(0.0, 0.0, w, h), Matrix::IDENTITY),
    }
}

/// Redraws one widget from the field's current state. `password` is the text just typed into
/// a password field: only its length is shown and nothing of it is stored.
pub fn draw(tx: &mut Tx, node: &Node, widget: &Widget, password: Option<&str>) -> Result<()> {
    if node.signed || widget.rect.is_empty() {
        return Ok(());
    }
    if node.is_password() && password.is_none() {
        // Nothing to draw it from; what is there stays.
        if tx.get_dictionary(widget.id).is_ok_and(|w| st::dict(tx, w, "AP").is_some()) {
            return Ok(());
        }
    }
    let look = Look::read(tx, widget.id);
    let (area, matrix) = frame(&widget.rect, look.rotate);
    let mut ap = Dictionary::new();
    match node.kind {
        Kind::Checkbox | Kind::Radio => {
            for (key, pressed) in [("N", false), ("D", true)] {
                let mut states = Dictionary::new();
                for (state, on) in [(widget.on.as_slice(), true), (b"Off", false)] {
                    let mut c = Canvas::new();
                    draw_mark(&mut c, &look, node.kind, &area, widget.da.color, on, pressed);
                    states.set(state.to_vec(), c.into_form(tx, &area, &matrix));
                }
                ap.set(key, states);
            }
        }
        Kind::Button => {
            for (key, pressed) in [("N", false), ("D", true)] {
                let mut c = Canvas::new();
                draw_button(tx, &mut c, &look, &area, &widget.da, pressed);
                ap.set(key, c.into_form(tx, &area, &matrix));
            }
        }
        Kind::Text | Kind::Combo | Kind::List | Kind::Signature => {
            let mut c = Canvas::new();
            look.decorate(&mut c, &area, false, false);
            let pad = look.inset().max(1.0);
            let (clip, inner) = (area.inflate(-pad), area.inflate(-2.0 * pad));
            if node.kind != Kind::Signature && 2.0 * pad < area.width() && 2.0 * pad < area.height() {
                let font = font_of(tx, &widget.da);
                c.raw("/Tx BMC").save().rect(&clip).clip();
                if node.kind == Kind::List {
                    draw_list(tx, &mut c, node, widget, font, &clip);
                } else {
                    draw_value(&mut c, node, widget, font, &look, &area, &inner, password);
                }
                c.restore().raw("EMC");
            }
            ap.set("N", c.into_form(tx, &area, &matrix));
        }
    }
    tx.dict_mut(widget.id)?.set("AP", ap);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_value(
    c: &mut Canvas,
    node: &Node,
    widget: &Widget,
    font: Font,
    look: &Look,
    area: &Rect,
    inner: &Rect,
    password: Option<&str>,
) {
    let da = &widget.da;
    let (text, red) = match password {
        Some(p) => ("*".repeat(p.chars().count()), false),
        None => shown_text(node),
    };
    c.fill_color(if red { RED } else { da.color });
    let height = inner.height().max(1.0);

    if node.is_comb() {
        let cells = node.max_len.unwrap_or(1).max(1) as usize;
        let cell = area.width() / cells as f64;
        if let Some(b) = look.border.filter(|_| look.width > 0.0) {
            c.save().stroke_color(b).line_width(look.width);
            for i in 1..cells.min(1000) {
                let x = area.x0 + cell * i as f64;
                c.move_to([x, area.y0]).line_to([x, area.y1]);
            }
            c.paint(Paint::Stroke).restore();
        }
        let chars: Vec<char> = text.chars().filter(|c| !c.is_control()).take(cells).collect();
        let widest = chars.iter().map(|ch| font.width(1.0, &ch.to_string())).fold(0.0, f64::max);
        let size = if da.size > 0.0 { da.size } else { fit_height(font, height).min(cell / widest.max(0.1)).max(MIN_SIZE) };
        let first = match widget.align {
            Align::Left => 0,
            Align::Center => (cells - chars.len()) / 2,
            Align::Right => cells - chars.len(),
        };
        let y = baseline(font, size, inner);
        for (i, ch) in chars.iter().enumerate() {
            let s = ch.to_string();
            let x = area.x0 + cell * (first + i) as f64 + (cell - font.width(size, &s)) / 2.0;
            c.text(font, size, [x, y], &s);
        }
        return;
    }

    if node.kind == Kind::Text && node.has(flag::MULTILINE) && password.is_none() {
        let size = if da.size > 0.0 {
            da.size
        } else {
            let fits = |s: f64| font.wrap(s, &text, inner.width().max(1.0)).len() as f64 * s * leading(font) <= height;
            let mut s = FLOWING_SIZE;
            while s > MIN_SIZE && !fits(s) {
                s -= 0.5;
            }
            s
        };
        c.paragraph(font, size, size * leading(font), inner, widget.align, &text);
        return;
    }

    let text = text.replace('\n', " ");
    let size = if da.size > 0.0 {
        da.size
    } else {
        let by_width = inner.width().max(1.0) / font.width(1.0, &text).max(0.001);
        fit_height(font, height).min(by_width).max(MIN_SIZE)
    };
    let w = font.width(size, &text);
    // Text that does not fit shows its beginning.
    let x = match widget.align {
        Align::Center if w < inner.width() => (inner.x0 + inner.x1 - w) / 2.0,
        Align::Right if w < inner.width() => inner.x1 - w,
        _ => inner.x0,
    };
    c.text(font, size, [x, baseline(font, size, inner)], &text);
}

fn fit_height(font: Font, height: f64) -> f64 {
    height / leading(font)
}

/// Centres capitals; moves up when descenders would be cut off.
fn baseline(font: Font, size: f64, r: &Rect) -> f64 {
    let centred = (r.y0 + r.y1 - font.ascent() * size) / 2.0;
    centred.max((r.y0 + font.descent() * size).min(r.y1 - font.ascent() * size))
}

/// The formatted value and whether it is red.
pub fn shown_text(node: &Node) -> (String, bool) {
    let FieldValue::One(raw) = node.current() else { return (String::new(), false) };
    if node.kind == Kind::Combo {
        if let Some(o) = node.options.iter().find(|o| o.value == raw) {
            return (o.label.clone(), false);
        }
    }
    match &node.scripts.format {
        Some(f) if node.kind.is_typed() => f.display(&raw),
        _ => (raw, false),
    }
}

fn draw_list(doc: &Document, c: &mut Canvas, node: &Node, widget: &Widget, font: Font, clip: &Rect) {
    let value = node.current();
    let selected = value.parts();
    let size = if widget.da.size > 0.0 { widget.da.size } else { FLOWING_SIZE };
    let row = size * leading(font);
    let visible = (clip.height() / row).floor().max(1.0) as usize;
    let top = node.dicts.first().and_then(|d| st::int(doc, doc.get_dictionary(*d).ok()?, "TI")).unwrap_or(0).max(0) as usize;
    let mut top = top.min(node.options.len().saturating_sub(visible));
    if let Some(first) = node.options.iter().position(|o| selected.contains(&o.value.as_str())) {
        if first < top || first >= top + visible {
            top = first.min(node.options.len().saturating_sub(visible));
        }
    }
    for (i, o) in node.options.iter().skip(top).take(visible + 1).enumerate() {
        let y1 = clip.y1 - row * i as f64;
        if selected.contains(&o.value.as_str()) {
            c.save().fill_color(SELECTION).rect(&Rect::new(clip.x0, y1 - row, clip.x1, y1)).paint(Paint::Fill).restore();
        }
        let w = font.width(size, &o.label);
        let x = match widget.align {
            Align::Center => (clip.x0 + clip.x1 - w) / 2.0,
            Align::Right => clip.x1 - 1.0 - w,
            Align::Left => clip.x0 + 1.0,
        };
        c.fill_color(widget.da.color).text(font, size, [x, baseline(font, size, &Rect::new(0.0, y1 - row, 1.0, y1))], &o.label);
    }
}

fn draw_button(doc: &Document, c: &mut Canvas, look: &Look, area: &Rect, da: &Da, pressed: bool) {
    look.decorate(c, area, false, pressed);
    let inner = area.inflate(-2.0 * look.inset().max(1.0));
    if inner.is_empty() || 4.0 * look.inset().max(1.0) >= area.width().min(area.height()) {
        return;
    }
    if let Some((id, bbox)) = look.icon.and_then(|id| Some((id, form_bounds(doc, id)?))) {
        let k = (inner.width() / bbox.width()).min(inner.height() / bbox.height());
        let x = (inner.x0 + inner.x1 - bbox.width() * k) / 2.0 - bbox.x0 * k;
        let y = (inner.y0 + inner.y1 - bbox.height() * k) / 2.0 - bbox.y0 * k;
        c.save().transform(&Matrix([k, 0.0, 0.0, k, x, y])).xobject(id).restore();
        return;
    }
    let font = font_of(doc, da);
    let size = if da.size > 0.0 {
        da.size
    } else {
        let by_width = inner.width() / font.width(1.0, &look.caption).max(0.001);
        fit_height(font, inner.height()).min(by_width).clamp(MIN_SIZE, FLOWING_SIZE)
    };
    let x = (inner.x0 + inner.x1 - font.width(size, &look.caption)) / 2.0;
    c.save().rect(&inner).clip().fill_color(da.color);
    c.text(font, size, [x, baseline(font, size, &inner)], &look.caption).restore();
}

/// Bounds of a form XObject as drawn.
pub fn form_bounds(doc: &Document, id: ObjectId) -> Option<Rect> {
    let d = &doc.get_object(id).ok()?.as_stream().ok()?.dict;
    let m: Vec<f64> = st::get(doc, d, "Matrix").map(|m| st::numbers(doc, m)).unwrap_or_default();
    let m = <[f64; 6]>::try_from(m).map_or(Matrix::IDENTITY, Matrix);
    Some(m.apply_rect(&st::rect(doc, d, "BBox")?)).filter(|r| !r.is_empty())
}

fn draw_mark(c: &mut Canvas, look: &Look, kind: Kind, area: &Rect, color: Color, on: bool, pressed: bool) {
    let style = look.mark(kind);
    let round = kind == Kind::Radio && style == MarkStyle::Circle;
    look.decorate(c, area, round, pressed);
    if !on {
        return;
    }
    let b = square(area);
    let b = b.inflate(-(look.inset() + b.width() * 0.1).min(b.width() * 0.4));
    let p = |x: f64, y: f64| [b.x0 + x * b.width(), b.y0 + y * b.height()];
    c.save().fill_color(color);
    match style {
        MarkStyle::Circle => {
            c.ellipse(&b.inflate(-b.width() * 0.15));
        }
        MarkStyle::Square => {
            c.rect(&b.inflate(-b.width() * 0.08));
        }
        MarkStyle::Diamond => {
            c.polyline(&[p(0.5, 0.0), p(1.0, 0.5), p(0.5, 1.0), p(0.0, 0.5)]).close();
        }
        MarkStyle::Cross => {
            let t = 0.14;
            c.polyline(&[
                p(t, 0.0), p(0.5, 0.5 - t), p(1.0 - t, 0.0), p(1.0, t), p(0.5 + t, 0.5), p(1.0, 1.0 - t),
                p(1.0 - t, 1.0), p(0.5, 0.5 + t), p(t, 1.0), p(0.0, 1.0 - t), p(0.5 - t, 0.5), p(0.0, t),
            ])
            .close();
        }
        MarkStyle::Star => {
            let points: Vec<_> = (0..10)
                .map(|i| {
                    let a = (90.0 + 36.0 * i as f64).to_radians();
                    let r = if i % 2 == 0 { 0.52 } else { 0.2 };
                    p(0.5 + r * a.cos(), 0.47 + r * a.sin())
                })
                .collect();
            c.polyline(&points).close();
        }
        MarkStyle::Check => {
            c.move_to(p(0.02, 0.42))
                .line_to(p(0.16, 0.56))
                .line_to(p(0.37, 0.32))
                .curve_to(p(0.5, 0.58), p(0.66, 0.8), p(0.88, 1.0))
                .line_to(p(1.0, 0.94))
                .curve_to(p(0.74, 0.68), p(0.56, 0.38), p(0.42, 0.02))
                .line_to(p(0.32, 0.02))
                .close();
        }
    }
    c.paint(Paint::Fill).restore();
}

