//! Text markup, redaction marks and carets.

use super::{Drawing, Frame, Pen};
use crate::dict::distance;
use crate::model::Kind;
use feiye_content::{Blend, Canvas, Paint};
use feiye_core::{Color, Point, Quad, Rect};

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

pub fn draw(kind: Kind, pen: &Pen, quads: &[Quad]) -> Option<Drawing> {
    let bounds = Rect::bounding(quads.iter().flatten().copied())?;
    let mut c = Canvas::new();
    let color = pen.color.unwrap_or(Color::BLACK);
    let mut pad = 0.0f64;
    c.save();
    match kind {
        Kind::Highlight => {
            c.opacity(pen.opacity, Blend::Multiply).fill_color(color);
            for [tl, tr, bl, br] in quads {
                // Slightly bowed ends, like a real marker.
                // Areas taller than a line keep almost straight ends.
                let h = distance(*tl, *bl).min(15.0);
                let along = lerp([0.0; 2], [tr[0] - tl[0], tr[1] - tl[1]], h / 5.0 / distance(*tl, *tr).max(1e-6));
                let out = |p: Point, s: f64| [p[0] + along[0] * s, p[1] + along[1] * s];
                pad = pad.max(h / 5.0);
                c.move_to(*bl)
                    .curve_to(out(lerp(*bl, *tl, 0.25), -1.0), out(lerp(*bl, *tl, 0.75), -1.0), *tl)
                    .line_to(*tr)
                    .curve_to(out(lerp(*br, *tr, 0.75), 1.0), out(lerp(*br, *tr, 0.25), 1.0), *br)
                    .close()
                    .paint(Paint::Fill);
            }
        }
        Kind::Underline | Kind::Strikeout => {
            c.opacity(pen.opacity, Blend::Normal).stroke_color(color);
            let at = if kind == Kind::Underline { 0.08 } else { 0.42 };
            for [tl, tr, bl, br] in quads {
                let w = (distance(*tl, *bl) / 15.0).clamp(0.4, 6.0);
                pad = pad.max(w);
                c.line_width(w).move_to(lerp(*bl, *tl, at)).line_to(lerp(*br, *tr, at)).paint(Paint::Stroke);
            }
        }
        Kind::Squiggly => {
            c.opacity(pen.opacity, Blend::Normal).stroke_color(color).round_lines();
            for [tl, tr, bl, br] in quads {
                let h = distance(*tl, *bl);
                let w = (h / 22.0).clamp(0.35, 4.0);
                let length = distance(*bl, *br);
                let step = (h / 9.0).max(0.8).max(length / 4000.0);
                let n = (length / step).ceil().max(1.0) as usize;
                pad = pad.max(w);
                for i in 0..=n {
                    let t = i as f64 / n as f64;
                    let p = lerp(lerp(*bl, *br, t), lerp(*tl, *tr, t), if i % 2 == 0 { 0.03 } else { 0.13 });
                    if i == 0 { c.line_width(w).move_to(p) } else { c.line_to(p) };
                }
                c.paint(Paint::Stroke);
            }
        }
        _ => {
            // Redaction mark: clearly pending, with the text still readable.
            pad = 0.5;
            let outline = |c: &mut Canvas| {
                for [tl, tr, bl, br] in quads {
                    c.polyline(&[*tl, *tr, *br, *bl]).close();
                }
            };
            c.fill_color(color).opacity(0.12 * pen.opacity, Blend::Normal);
            outline(&mut c);
            c.paint(Paint::Fill).stroke_color(color).line_width(1.0).opacity(pen.opacity, Blend::Normal);
            outline(&mut c);
            c.paint(Paint::Stroke);
        }
    }
    c.restore();
    Some(Drawing::new(c, bounds.inflate(pad)))
}

pub fn caret(pen: &Pen, rect: Rect, angle: f64, paragraph: bool) -> Drawing {
    let f = Frame::new(&rect, angle);
    let (w, h) = (f.w, f.h);
    let mut c = Canvas::new();
    c.save().opacity(pen.opacity, Blend::Normal).fill_color(pen.color.unwrap_or(Color::BLACK)).transform(&f.m);
    c.move_to([0.0, 0.0])
        .curve_to([w * 0.3, h * 0.08], [w * 0.44, h * 0.4], [w * 0.5, h])
        .curve_to([w * 0.56, h * 0.4], [w * 0.7, h * 0.08], [w, 0.0])
        .curve_to([w * 0.75, h * 0.02], [w * 0.62, h * 0.16], [w * 0.5, h * 0.3])
        .curve_to([w * 0.38, h * 0.16], [w * 0.25, h * 0.02], [0.0, 0.0])
        .close()
        .paint(Paint::Fill);
    if paragraph {
        c.text(feiye_content::Font::SANS_BOLD, h * 0.5, [w * 0.7, h * 0.5], "¶");
    }
    c.restore();
    Drawing::new(c, rect)
}
