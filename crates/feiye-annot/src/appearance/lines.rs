//! Freehand strokes, lines with endings, polygons, clouds and measurements.

use super::{Drawing, Pen};
use crate::dict as x;
use crate::model::{Kind, LineEnd};
use feiye_content::{Blend, Canvas, Font, Paint};
use feiye_core::{Color, Matrix, PageGeometry, Point, Rect};
use feiye_doc::lopdf::{Dictionary, Document};
use feiye_doc::structure as st;
use feiye_measure::{distance, signed_area};

fn add(a: Point, d: Point, s: f64) -> Point {
    [a[0] + d[0] * s, a[1] + d[1] * s]
}
fn unit(from: Point, to: Point) -> Point {
    let l = distance(from, to);
    if l < 1e-9 { [1.0, 0.0] } else { [(to[0] - from[0]) / l, (to[1] - from[1]) / l] }
}
/// Arrow length and symbol size grow with the line, but stay visible on hairlines.
fn end_size(width: f64) -> f64 {
    5.0 + 3.5 * width
}

/// How far the line must stop before its end point so it does not show through the ending.
fn setback(e: LineEnd, width: f64) -> f64 {
    let s = end_size(width);
    match e {
        LineEnd::ClosedArrow => s * 0.95,
        LineEnd::OpenArrow => width * 0.9,
        LineEnd::Circle | LineEnd::Square | LineEnd::Diamond => s * 0.4,
        _ => 0.0,
    }
}

/// Draws an ending at `p`; `out` points away from the line.
fn draw_end(c: &mut Canvas, e: LineEnd, p: Point, out: Point, pen: &Pen) -> Rect {
    let s = end_size(pen.width);
    let side = [-out[1], out[0]];
    let at = |along: f64, across: f64| add(add(p, out, along * s), side, across * s);
    let (pts, closed): (Vec<Point>, bool) = match e {
        LineEnd::None => return Rect::new(p[0], p[1], p[0], p[1]),
        LineEnd::OpenArrow => {
            let q = add(p, out, -pen.width * 0.9);
            let w = |a: f64| add(add(q, out, -s), side, a * s);
            (vec![w(0.55), q, w(-0.55)], false)
        }
        LineEnd::ClosedArrow => {
            let q = add(p, out, -pen.width * 0.9);
            let w = |a: f64| add(add(q, out, -s), side, a * s);
            (vec![w(0.42), q, w(-0.42)], true)
        }
        LineEnd::OpenArrowReversed => (vec![at(1.0, 0.55), p, at(1.0, -0.55)], false),
        LineEnd::ClosedArrowReversed => (vec![at(1.0, 0.42), p, at(1.0, -0.42)], true),
        LineEnd::Square => (vec![at(0.4, 0.4), at(0.4, -0.4), at(-0.4, -0.4), at(-0.4, 0.4)], true),
        LineEnd::Diamond => (vec![at(0.5, 0.0), at(0.0, -0.5), at(-0.5, 0.0), at(0.0, 0.5)], true),
        LineEnd::Butt => (vec![at(0.0, 0.55), at(0.0, -0.55)], false),
        LineEnd::Slash => (vec![at(0.28, 0.5), at(-0.28, -0.5)], false),
        LineEnd::Circle => {
            let r = Rect::new(p[0], p[1], p[0], p[1]).inflate(s * 0.4);
            c.dash(&[]).ellipse(&r);
            pen.paint(c);
            return r.inflate(pen.width);
        }
    };
    c.dash(&[]).polyline(&pts);
    if closed {
        c.close();
        pen.paint(c);
    } else if pen.color.is_some() {
        c.paint(Paint::Stroke);
    }
    Rect::bounding(pts).unwrap_or_default().inflate(pen.width)
}

/// An open path with endings. The pen must already be set on the canvas. Returns what it covers.
pub fn open_path(c: &mut Canvas, pts: &[Point], ends: [LineEnd; 2], pen: &Pen) -> Rect {
    let mut p = pts.to_vec();
    let n = p.len();
    let mut bounds = Rect::bounding(p.iter().copied()).unwrap_or_default().inflate(pen.width / 2.0);
    if n < 2 {
        return bounds;
    }
    let (start_out, end_out) = (unit(p[1], p[0]), unit(p[n - 2], p[n - 1]));
    let room = |a: Point, b: Point, want: f64, share: f64| want.min(distance(a, b) * share);
    let share = if n == 2 { 0.49 } else { 0.95 };
    let first = room(p[0], p[1], setback(ends[0], pen.width), share);
    let last = room(p[n - 2], p[n - 1], setback(ends[1], pen.width), share);
    p[0] = add(p[0], start_out, -first);
    p[n - 1] = add(p[n - 1], end_out, -last);
    c.raw("1 j");
    if pen.color.is_some() && pen.width > 0.0 {
        c.polyline(&p).paint(Paint::Stroke);
    }
    for (e, at, out) in [(ends[0], pts[0], start_out), (ends[1], pts[n - 1], end_out)] {
        bounds = bounds.union(&draw_end(c, e, at, out, pen));
    }
    bounds
}

/// Smoothing may carry the curve slightly past the recorded points; this is how far.
/// Samples the same Catmull-Rom curve as [`Canvas::smooth`].
fn swing(p: &[Point]) -> Option<Rect> {
    if p.len() < 3 {
        return None;
    }
    let last = p.len() - 1;
    Rect::bounding((0..last).flat_map(|i| {
        let (a, b, c, d) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(last)]);
        (1..8).map(move |k| {
            let t = k as f64 / 8.0;
            [0, 1].map(|j| {
                let (m, n) = ((c[j] - a[j]) / 2.0, (d[j] - b[j]) / 2.0);
                let (t2, t3) = (t * t, t * t * t);
                (2.0 * t3 - 3.0 * t2 + 1.0) * b[j] + (t3 - 2.0 * t2 + t) * m + (3.0 * t2 - 2.0 * t3) * c[j] + (t3 - t2) * n
            })
        })
    }))
}

pub fn ink(pen: &Pen, strokes: &[Vec<Point>]) -> Option<Drawing> {
    let bounds = Rect::bounding(strokes.iter().flatten().copied())?;
    let mut c = Canvas::new();
    c.save();
    pen.start(&mut c);
    c.stroke_color(pen.color.unwrap_or(Color::BLACK)).round_lines();
    // One path, so overlapping strokes do not darken each other when translucent.
    for s in strokes {
        c.smooth(s);
    }
    c.paint(Paint::Stroke).restore();
    let bounds = strokes.iter().fold(bounds, |b, s| swing(s).map_or(b, |r| b.union(&r)));
    Some(Drawing::new(c, bounds.inflate(pen.width / 2.0 + 0.5)))
}

pub fn line(doc: &Document, d: &Dictionary, kind: Kind, pen: &Pen, geo: &PageGeometry) -> Option<Drawing> {
    let p = x::points(doc, d, kind);
    let [a, b, ..] = p[..] else { return None };
    let mut c = Canvas::new();
    c.save();
    pen.start(&mut c);
    // Dimension leaders: the line is drawn at a distance from the points it measures.
    let limit = |key| st::num(doc, d, key).unwrap_or(0.0).clamp(-2000.0, 2000.0);
    let (ll, lle, llo) = (limit("LL"), limit("LLE").abs(), limit("LLO").abs());
    let along = unit(a, b);
    let up = [-along[1], along[0]];
    let sign = if ll < 0.0 { -1.0 } else { 1.0 };
    let (from, to) = (add(a, up, ll), add(b, up, ll));
    let mut bounds = Rect::default();
    let mut started = false;
    if ll != 0.0 && pen.color.is_some() {
        for q in [a, b] {
            let (s, e) = (add(q, up, sign * llo), add(q, up, ll + sign * lle));
            c.polyline(&[s, e]).paint(Paint::Stroke);
            let r = Rect::new(s[0], s[1], e[0], e[1]).inflate(pen.width / 2.0);
            bounds = if started { bounds.union(&r) } else { r };
            started = true;
        }
    }
    let r = open_path(&mut c, &[from, to], x::line_ends(doc, d), pen);
    bounds = if started { bounds.union(&r) } else { r };
    c.restore();
    let caption = if kind == Kind::Distance {
        measurement(doc, d, kind, &p)
    } else {
        (st::get(doc, d, "Cap").and_then(|o| o.as_bool().ok()) == Some(true))
            .then(|| st::text(doc, d, "Contents"))
            .flatten()
    };
    if let Some(text) = caption.filter(|t| !t.is_empty()) {
        bounds = bounds.union(&label_along(&mut c, doc, d, pen, geo, from, to, &text));
    }
    Some(Drawing::new(c, bounds.inflate(0.5)))
}

pub fn path(doc: &Document, d: &Dictionary, kind: Kind, pen: &Pen, geo: &PageGeometry) -> Option<Drawing> {
    let p = x::points(doc, d, kind);
    if p.len() < 2 {
        return None;
    }
    let mut c = Canvas::new();
    c.save();
    pen.start(&mut c);
    let mut bounds;
    if !kind.is_closed() {
        // `/IC` only fills endings here.
        bounds = open_path(&mut c, &p, x::line_ends(doc, d), pen);
    } else {
        let edge = match x::cloud_intensity(doc, d) {
            Some(i) => cloud(&mut c, &p, cloud_chord(i, pen.width)),
            None => {
                c.raw("1 j").polyline(&p).close();
                0.0
            }
        };
        pen.paint(&mut c);
        bounds = Rect::bounding(p.iter().copied())?.inflate(pen.width / 2.0 + edge);
    }
    c.restore();
    if let Some(text) = measurement(doc, d, kind, &p) {
        if kind == Kind::Area {
            let mid = centroid(&p);
            let turn = Matrix::rotate(geo.rotate as f64);
            bounds = bounds.union(&label(&mut c, doc, d, pen, &turn.then(&Matrix::translate(mid[0], mid[1])), 0.0, &text));
        } else if let (Kind::Angle, &[a, o, b]) = (kind, &p[..]) {
            bounds = bounds.union(&arc(&mut c, pen, a, o, b));
            // Inside the arms, far enough out that their opening has room for it.
            let (u, v) = (unit(o, a), unit(o, b));
            let half = ((u[0] * v[0] + u[1] * v[1]).clamp(-1.0, 1.0).acos() / 2.0).max(0.1);
            let middle = if half > 1.57 { [-u[1], u[0]] } else { unit([0.0, 0.0], add(u, v, 1.0)) };
            let at = add(o, middle, arc_radius(a, o, b) + 6.0 + (14.0 / half.sin()).min(48.0));
            let turn = Matrix::rotate(geo.rotate as f64);
            bounds = bounds.union(&label(&mut c, doc, d, pen, &turn.then(&Matrix::translate(at[0], at[1])), 0.0, &text));
        } else {
            let longest = p.windows(2).max_by(|a, b| distance(a[0], a[1]).total_cmp(&distance(b[0], b[1])))?;
            bounds = bounds.union(&label_along(&mut c, doc, d, pen, geo, longest[0], longest[1], &text));
        }
    }
    Some(Drawing::new(c, bounds.inflate(0.5)))
}

pub fn shape(doc: &Document, d: &Dictionary, kind: Kind, pen: &Pen, rect: Rect) -> Drawing {
    let r = x::inset(doc, d).unwrap_or_else(|| {
        let half = (pen.width / 2.0).min(rect.width() / 2.0).min(rect.height() / 2.0);
        rect.inflate(-half)
    });
    let mut c = Canvas::new();
    c.save();
    pen.start(&mut c);
    let mut bounds = rect;
    match (kind, x::cloud_intensity(doc, d)) {
        (Kind::Circle, None) => {
            c.ellipse(&r);
        }
        (_, None) => {
            c.rect(&r);
        }
        (_, Some(i)) => {
            let chord = cloud_chord(i, pen.width);
            // Without room set aside for the scallops, take it from the shape itself.
            let r = if x::inset(doc, d).is_some() { r } else { r.inflate(-(chord / 2.0).min(r.width().min(r.height()) / 4.0)) };
            let outline: Vec<Point> = if kind == Kind::Circle {
                let (cx, cy) = ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
                let n = ((r.width() + r.height()) * 1.6 / chord).clamp(8.0, 720.0) as usize;
                (0..n)
                    .map(|i| {
                        let (s, k) = (i as f64 / n as f64 * std::f64::consts::TAU).sin_cos();
                        [cx + r.width() / 2.0 * k, cy + r.height() / 2.0 * s]
                    })
                    .collect()
            } else {
                vec![[r.x0, r.y0], [r.x1, r.y0], [r.x1, r.y1], [r.x0, r.y1]]
            };
            let edge = cloud(&mut c, &outline, chord);
            bounds = bounds.union(&r.inflate(edge + pen.width / 2.0));
        }
    }
    pen.paint(&mut c);
    c.restore();
    Drawing::new(c, bounds)
}

fn cloud_chord(intensity: f64, width: f64) -> f64 {
    (2.0 * (4.0 * intensity + 0.5 * width)).max(2.0)
}

/// Scalloped outline: outward half circles along every edge. Returns how far they reach out.
fn cloud(c: &mut Canvas, pts: &[Point], chord: f64) -> f64 {
    let mut p = pts.to_vec();
    if signed_area(&p) < 0.0 {
        p.reverse();
    }
    p.dedup_by(|a, b| distance(*a, *b) < 0.01);
    let total: f64 = (0..p.len()).map(|i| distance(p[i], p[(i + 1) % p.len()])).sum();
    // Bounds the work for enormous shapes.
    let chord = chord.max(total / 20_000.0);
    const K: f64 = 0.552_284_75;
    let mut reach = 0.0f64;
    c.raw("1 j");
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let length = distance(a, b);
        if length < 0.01 {
            continue;
        }
        let n = (length / chord).round().max(1.0);
        let r = length / n / 2.0;
        let along = unit(a, b);
        let out = [along[1], -along[0]];
        reach = reach.max(r);
        if i == 0 {
            c.move_to(a);
        }
        for k in 0..n as usize {
            let s = add(a, along, 2.0 * r * k as f64);
            let q = |t: f64, u: f64| add(add(s, along, r * t), out, r * u);
            c.curve_to(q(0.0, K), q(1.0 - K, 1.0), q(1.0, 1.0)).curve_to(q(1.0 + K, 1.0), q(2.0, K), q(2.0, 0.0));
        }
    }
    c.close();
    reach
}

fn arc_radius(a: Point, o: Point, b: Point) -> f64 {
    (distance(a, o).min(distance(b, o)) / 2.0).min(24.0)
}
/// The bow between the arms of an angle.
fn arc(c: &mut Canvas, pen: &Pen, a: Point, o: Point, b: Point) -> Rect {
    let r = arc_radius(a, o, b);
    let from = (a[1] - o[1]).atan2(a[0] - o[0]);
    let mut sweep = (b[1] - o[1]).atan2(b[0] - o[0]) - from;
    sweep -= (sweep / std::f64::consts::TAU).round() * std::f64::consts::TAU;
    let steps = (sweep.abs().to_degrees() / 5.0).ceil().max(1.0);
    let bow: Vec<Point> = (0..=steps as usize)
        .map(|i| {
            let (s, k) = (from + sweep * i as f64 / steps).sin_cos();
            [o[0] + r * k, o[1] + r * s]
        })
        .collect();
    c.save();
    pen.start(c);
    c.dash(&[]).polyline(&bow).paint(Paint::Stroke).restore();
    Rect::bounding(bow).unwrap_or_default().inflate(pen.width / 2.0)
}

fn centroid(p: &[Point]) -> Point {
    let area = signed_area(p);
    if area.abs() < 1e-6 {
        let r = Rect::bounding(p.iter().copied()).unwrap_or_default();
        return [(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0];
    }
    let mut s = [0.0; 2];
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let k = a[0] * b[1] - b[0] * a[1];
        s = [s[0] + (a[0] + b[0]) * k, s[1] + (a[1] + b[1]) * k];
    }
    [s[0] / (6.0 * area), s[1] / (6.0 * area)]
}

fn measurement(doc: &Document, d: &Dictionary, kind: Kind, p: &[Point]) -> Option<String> {
    if !kind.is_measurement() {
        return None;
    }
    match x::measure(doc, d) {
        Some(m) => Some(x::measure_label(&m, kind, p)),
        None => st::text(doc, d, "Contents"),
    }
}

/// Centred above the segment, never upside down for the reader.
#[allow(clippy::too_many_arguments)]
fn label_along(
    c: &mut Canvas,
    doc: &Document,
    d: &Dictionary,
    pen: &Pen,
    geo: &PageGeometry,
    a: Point,
    b: Point,
    text: &str,
) -> Rect {
    let mut angle = (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
    let seen = (angle - geo.rotate as f64 + 180.0).rem_euclid(360.0) - 180.0;
    if !(-89.0..=91.0).contains(&seen) {
        angle += 180.0;
    }
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    label(c, doc, d, pen, &Matrix::rotate(angle).then(&Matrix::translate(mid[0], mid[1])), 1.0, text)
}

/// `side`: 0 centres the text on the origin, 1 puts it above.
fn label(c: &mut Canvas, doc: &Document, d: &Dictionary, pen: &Pen, at: &Matrix, side: f64, text: &str) -> Rect {
    let (font, size, color) = if d.has(b"DA") {
        let s = x::text_style(doc, d);
        (s.font, s.size, s.color)
    } else {
        (Font::SANS, 9.0, pen.color.unwrap_or(Color::BLACK))
    };
    let w = font.width(size, text);
    let y = if side > 0.0 { pen.width / 2.0 + size * 0.35 } else { -size * 0.36 };
    // The value has to be read, however faint the shape is.
    c.save().opacity(1.0, Blend::Normal).fill_color(color);
    c.text_at(font, size, &Matrix::translate(-w / 2.0, y).then(at), text).restore();
    at.apply_rect(&Rect::new(-w / 2.0 - 1.0, y - size * 0.3, w / 2.0 + 1.0, y + size))
}
