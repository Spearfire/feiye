//! Text boxes, typewriter text and callouts.

use super::{text_angle, Drawing, Frame, Pen};
use crate::dict as x;
use crate::model::{Kind, LineEnd};
use feiye_content::{Blend, Canvas, Paint};
use feiye_core::Rect;
use feiye_doc::lopdf::{Dictionary, Document};
use feiye_doc::structure as st;

const LEADING: f64 = 1.2;

fn padding(kind: Kind, width: f64) -> f64 {
    if kind == Kind::Typewriter { 1.0 } else { width + 2.5 }
}

/// Height the text needs in a box `outer_width` wide.
pub fn text_box_height(kind: Kind, style: &x::TextStyle, border: f64, text: &str, outer_width: f64) -> f64 {
    let pad = padding(kind, border);
    let lines = style.font.wrap(style.size, text, (outer_width - 2.0 * pad).max(1.0)).len();
    lines as f64 * style.size * LEADING + 2.0 * pad
}

/// Size of a box that fits the text without wrapping, up to `max` wide.
pub fn text_box_size(kind: Kind, style: &x::TextStyle, border: f64, text: &str, max: f64) -> (f64, f64) {
    let longest = text.lines().map(|l| style.font.width(style.size, l)).fold(style.size, f64::max);
    // Hundredths are lost when the rectangle is stored: leave room so the text does not wrap.
    let w = (longest + 2.0 * padding(kind, border) + 0.5).min(max);
    (w, text_box_height(kind, style, border, text, w))
}

pub fn draw(doc: &Document, d: &Dictionary, kind: Kind, pen: &Pen, rect: Rect) -> Drawing {
    let style = x::text_style(doc, d);
    // For free text `/C` is the background and the outline comes from the text style.
    let background = pen.color;
    let outline = style.outline.filter(|_| pen.width > 0.0 && kind != Kind::Typewriter);
    let body = if kind == Kind::Callout { x::inset(doc, d).unwrap_or(rect) } else { rect };
    let mut c = Canvas::new();
    let mut bounds = body;
    c.save().opacity(pen.opacity, Blend::Normal).line_width(pen.width);
    let line = outline.unwrap_or(style.color);
    if kind == Kind::Callout {
        let p = x::point_list(doc, d, "CL");
        if p.len() >= 2 && pen.width > 0.0 {
            let end = Pen { color: Some(line), fill: Some(line), width: pen.width, dash: vec![], opacity: pen.opacity };
            let ends = [x::line_ends(doc, d)[0], LineEnd::None];
            c.stroke_color(line).fill_color(line);
            if !pen.dash.is_empty() {
                c.dash(&pen.dash);
            }
            bounds = bounds.union(&super::lines::open_path(&mut c, &p, ends, &end));
        }
    }
    let box_rect = body.inflate(-pen.width / 2.0);
    if background.is_some() || outline.is_some() {
        if let Some(b) = background {
            c.fill_color(b);
        }
        if let Some(o) = outline {
            c.stroke_color(o).dash(&pen.dash);
        }
        c.rect(&box_rect);
        c.paint(match (background, outline) {
            (Some(_), Some(_)) => Paint::FillStroke,
            (Some(_), None) => Paint::Fill,
            _ => Paint::Stroke,
        });
    }
    let text = st::text(doc, d, "Contents").unwrap_or_default();
    if !text.is_empty() {
        let f = Frame::new(&body, text_angle(doc, d).unwrap_or(0.0));
        let pad = padding(kind, pen.width);
        let area = f.area().inflate(-pad);
        c.save().transform(&f.m);
        c.rect(&f.area().inflate(-if outline.is_some() { pen.width } else { 0.0 })).clip();
        c.fill_color(style.color);
        c.paragraph(style.font, style.size, style.size * LEADING, &area, style.align, &text);
        c.restore();
    }
    c.restore();
    Drawing { canvas: c, rect: bounds, inner: (kind == Kind::Callout).then_some(body) }
}

