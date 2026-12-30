use super::write;
use crate::appearance::{self as ap, Frame};
use crate::dict as x;
use crate::model::{Kind, Props};
use core_engine::{Error, Matrix, PageGeometry, Point, Quad, Rect, Result};
use atlas_engine::lopdf::{Dictionary, Object, ObjectId};
use atlas_engine::structure as st;
use atlas_engine::{text, Tx};

fn center(r: &Rect) -> Point {
    [(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0]
}
fn finite(r: &Rect) -> bool {
    [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite() && v.abs() < 1e7)
}
fn around(c: Point, w: f64, h: f64) -> Rect {
    Rect::new(c[0] - w / 2.0, c[1] - h / 2.0, c[0] + w / 2.0, c[1] + h / 2.0)
}

fn hanging(geo: &PageGeometry, p: Point, w: f64, h: f64) -> Rect {
    let [x, y] = geo.to_display().apply(p);
    geo.from_display().apply_rect(&Rect::new(x, y - h, x + w, y))
}

pub fn stamp_rect(given: Option<Rect>, w: f64, h: f64, rotation: Option<f64>, geo: &PageGeometry) -> Rect {
    if let Some(r) = given.filter(|r| !r.is_empty() && finite(r)) {
        return r;
    }
    let (s, c) = (geo.rotate as f64 - rotation.unwrap_or(0.0)).to_radians().sin_cos();
    let at = given.filter(finite).unwrap_or(geo.crop);
    around(center(&at), w * c.abs() + h * s.abs(), w * s.abs() + h * c.abs())
}

pub fn place(kind: Kind, p: &mut Props, geo: &PageGeometry) {
    let given = p.rect.filter(finite);
    let fallback = given.filter(|r| !r.is_empty()).unwrap_or_else(|| {
        around(center(&given.unwrap_or(geo.crop)), geo.crop.width().min(144.0), geo.crop.height().min(72.0))
    });
    let good = |pts: &Option<Vec<Point>>, n: usize| {
        pts.as_ref().is_some_and(|p| p.len() >= n && p.iter().flatten().all(|v| v.is_finite()))
    };
    if kind.has_quads() && !p.quads.as_ref().is_some_and(|q| !q.is_empty()) {
        p.quads = Some(vec![fallback.quad()]);
    }
    match kind {
        Kind::Note | Kind::File => {
            const S: f64 = 20.0;
            if given.is_none_or(|r| r.is_empty()) {
                let at = given.map_or_else(|| center(&geo.crop), |r| [r.x0, r.y1]);
                p.rect = Some(hanging(geo, at, S, S));
            }
        }
        Kind::Caret => {
            if given.is_none_or(|r| r.is_empty()) {
                let at = p.points.as_ref().and_then(|p| p.first().copied());
                let at = at.or(given.map(|r| [r.x0, r.y0])).unwrap_or(center(&geo.crop));
                let [x, y] = geo.to_display().apply(at);
                p.rect = Some(geo.from_display().apply_rect(&Rect::new(x - 5.0, y - 3.0, x + 5.0, y + 9.0)));
            }
        }
        Kind::Replace => p.rect = p.quads.as_ref().and_then(|q| q.last()).map(caret_after),
        Kind::Ink => {
            if !p.strokes.as_ref().is_some_and(|s| s.iter().any(|s| !s.is_empty())) {
                let r = fallback;
                p.strokes = Some(vec![p.points.clone().unwrap_or_else(|| vec![[r.x0, r.y0], [r.x1, r.y1]])]);
            }
        }
        k if k.is_two_point() && !good(&p.points, 2) => {
            p.points = Some(vec![[fallback.x0, fallback.y0], [fallback.x1, fallback.y1]]);
        }
        k if k.has_vertices() && !good(&p.points, if k.is_closed() || k == Kind::Angle { 3 } else { 2 }) => {
            let [tl, tr, bl, br] = fallback.quad();
            p.points = Some(if kind == Kind::Angle { vec![tl, bl, br] } else { vec![tl, tr, br, bl] });
        }
        Kind::Textbox | Kind::Typewriter | Kind::Callout => {
            if given.is_none_or(|r| r.is_empty()) {
                p.rect = Some(text_rect(kind, p, geo, given));
            }
            if kind == Kind::Callout && !good(&p.points, 2) {
                let body = p.rect.unwrap_or(fallback);
                let tip = p.points.as_ref().and_then(|p| p.first().copied()).unwrap_or([body.x0 - 40.0, body.y0 - 30.0]);
                p.points = Some(leader(&body, tip));
            }
        }
        Kind::Square | Kind::Circle => p.rect = Some(fallback),
        _ => {}
    }
}

/// The rectangle of text that starts at `given`, which is at the side the text is aligned to.
fn text_rect(kind: Kind, p: &Props, geo: &PageGeometry, given: Option<Rect>) -> Rect {
    let mut style = x::text_style(&atlas_engine::lopdf::Document::new(), &Dictionary::new());
    style.font = p.font.unwrap_or_default();
    style.size = p.font_size.unwrap_or(style.size);
    let at = given.map_or_else(|| center(&geo.crop), |r| [r.x0, r.y1]);
    let [x, y] = geo.to_display().apply(at);
    let align = p.align.unwrap_or_default();
    let border = if p.color.flatten().is_some() { p.width.unwrap_or(1.0) } else { 0.0 };
    let room = align.room(x, geo.width - 6.0).max(72.0);
    let (w, h) = ap::text_box_size(kind, &style, border, p.contents.as_deref().unwrap_or(""), room);
    let sideways = p.rotation.is_some_and(|r| (r / 90.0).round().rem_euclid(2.0) == 1.0);
    let (w, h) = if sideways { (h, w) } else { (w, h) };
    let x = x - w * align.before();
    geo.from_display().apply_rect(&Rect::new(x, y - h, x + w, y))
}

fn leader(body: &Rect, tip: Point) -> Vec<Point> {
    let [cx, cy] = center(body);
    let sides = [([body.x0, cy], [-1.0, 0.0]), ([body.x1, cy], [1.0, 0.0]), ([cx, body.y0], [0.0, -1.0]), ([cx, body.y1], [0.0, 1.0])];
    let (at, out) = sides
        .into_iter()
        .min_by(|a, b| x::distance(a.0, tip).total_cmp(&x::distance(b.0, tip)))
        .unwrap_or(([cx, cy], [0.0, 0.0]));
    let d = (x::distance(at, tip) / 3.0).min(16.0);
    vec![tip, [at[0] + out[0] * d, at[1] + out[1] * d], at]
}

fn caret_after(q: &Quad) -> Rect {
    let [tl, _, bl, br] = *q;
    let (up, h) = ([tl[0] - bl[0], tl[1] - bl[1]], x::distance(tl, bl));
    let l = x::distance(bl, br).max(1e-6);
    let along = [(br[0] - bl[0]) / l * h * 0.35, (br[1] - bl[1]) / l * h * 0.35];
    let at = |a: f64, u: f64| [br[0] + along[0] * a + up[0] * u, br[1] + along[1] * a + up[1] * u];
    Rect::bounding([at(-1.0, -0.15), at(1.0, 0.55)]).unwrap_or_default()
}

pub fn transform(doc: &atlas_engine::lopdf::Document, d: &mut Dictionary, m: &Matrix) {
    let map = |o: &Object| {
        let n = st::numbers(doc, o);
        Object::Array(n.chunks_exact(2).flat_map(|p| m.apply([p[0], p[1]])).map(st::exact).collect())
    };
    for key in ["L", "Vertices", "QuadPoints", "CL"] {
        if let Ok(o) = d.get(key.as_bytes()) {
            let v = map(o);
            d.set(key, v);
        }
    }
    for key in ["InkList", "Path"] {
        if let Some(list) = st::array(doc, d, key) {
            let v: Vec<Object> = list.iter().map(map).collect();
            d.set(key, v);
        }
    }
    if let Some(r) = st::rect(doc, d, "Rect") {
        d.set("Rect", st::rect_object(&m.apply_rect(&r)));
    }
}

fn extent(tx: &Tx, d: &Dictionary, kind: Kind) -> Option<Rect> {
    let pts: Vec<Point> = match kind {
        Kind::Ink => x::strokes(tx, d).into_iter().flatten().collect(),
        k if k.has_quads() => x::quads(tx, d).into_iter().flatten().collect(),
        k => x::points(tx, d, k),
    };
    Rect::bounding(pts)
}

fn mapping(from: &Rect, to: &Rect) -> Matrix {
    let s = |a: f64, b: f64| if a > 0.01 && b > 0.01 { b / a } else { 1.0 };
    let (sx, sy) = (s(from.width(), to.width()), s(from.height(), to.height()));
    let (a, b) = (center(from), center(to));
    Matrix([sx, 0.0, 0.0, sy, b[0] - a[0] * sx, b[1] - a[1] * sy])
}

pub(super) fn same_size(a: &Rect, b: &Rect) -> bool {
    (a.width() - b.width()).abs() < 0.01 && (a.height() - b.height()).abs() < 0.01
}

pub fn change(
    tx: &mut Tx,
    d: &mut Dictionary,
    kind: Kind,
    p: &mut Props,
    geo: &PageGeometry,
    strike: Option<ObjectId>,
) -> Result<bool> {
    let numbers = p.quads.iter().flatten().flatten().chain(p.points.iter().flatten()).chain(p.strokes.iter().flatten().flatten());
    if !numbers.flatten().all(|v| v.is_finite()) || p.rect.is_some_and(|r| !finite(&r)) {
        return Err(Error::Invalid("Not a valid position.".into()));
    }
    let current = st::rect(tx, d, "Rect").unwrap_or_default();
    let body = if kind == Kind::Callout { x::inset(tx, d).unwrap_or(current) } else { current };
    if let (Some(r), None, true) = (p.rotation, p.rect, kind.is_free_text()) {
        let old = ap::text_angle(tx, d).unwrap_or(0.0);
        let turned = ((geo.rotate as f64 - r - old) / 90.0).round().rem_euclid(2.0) == 1.0;
        if turned {
            p.rect = Some(around(center(&body), body.height(), body.width()));
        }
    }
    let explicit = p.quads.is_some() || p.points.is_some() || p.strokes.is_some();
    if kind.is_measurement() && (explicit || p.rect.is_some()) {
        write::forget_label(tx, d, kind);
    }
    if explicit {
        if !matches!(kind, Kind::Callout) {
            p.rect = None;
        }
        if p.quads.as_ref().is_some_and(Vec::is_empty) {
            p.quads = None;
        }
        if kind == Kind::Replace {
            p.rect = p.quads.as_ref().and_then(|q| q.last()).map(caret_after);
        }
        if kind == Kind::Callout {
            p.rect.get_or_insert(body);
            d.remove(b"RD");
        }
        return Ok(true);
    }
    let Some(to) = p.rect.filter(|r| kind != Kind::Stamp && !r.is_empty()) else { return Ok(p.rotation.is_some()) };

    if let Some(s) = strike {
        let mut sd = tx.get_dictionary(s).map_err(Error::pdf)?.clone();
        let whole = st::rect(tx, &sd, "Rect").map_or(current, |r| r.union(&current));
        transform(tx, &mut sd, &mapping(&whole, &to));
        p.rect = x::quads(tx, &sd).last().map(caret_after);
        tx.set(s, sd);
        return Ok(true);
    }
    if same_size(&body, &to) {
        transform(tx, d, &Matrix::translate(to.x0 - body.x0, to.y0 - body.y0));
        p.rect = None;
        return Ok(p.rotation.is_some());
    }
    match kind {
        Kind::Callout => {
            if let Some(tip) = x::point_list(tx, d, "CL").first() {
                p.points = Some(leader(&to, *tip));
            }
            d.remove(b"RD");
        }
        _ => {
            if let Some(inner) = extent(tx, d, kind) {
                let pad = [inner.x0 - current.x0, inner.y0 - current.y0, current.x1 - inner.x1, current.y1 - inner.y1].map(|v| v.max(0.0));
                let target = Rect {
                    x0: to.x0 + pad[0],
                    y0: to.y0 + pad[1],
                    x1: (to.x1 - pad[2]).max(to.x0 + pad[0] + 0.1),
                    y1: (to.y1 - pad[3]).max(to.y0 + pad[1] + 0.1),
                };
                transform(tx, d, &mapping(&inner, &target));
                p.rect = None;
            }
        }
    }
    Ok(true)
}

/// The smallest box that typed text may get when it changes, if its box holds every line as it was typed.
/// A box that somebody made larger does not shrink.
pub fn hugs(tx: &Tx, d: &Dictionary, kind: Kind, geo: &PageGeometry) -> Option<(f64, f64)> {
    if kind != Kind::Typewriter {
        return None;
    }
    let f = Frame::new(&st::rect(tx, d, "Rect").unwrap_or_default(), ap::text_angle(tx, d).unwrap_or(geo.rotate as f64));
    let (style, words) = (x::text_style(tx, d), st::text(tx, d, "Contents").unwrap_or_default());
    let (w, h) = ap::text_box_size(kind, &style, 0.0, &words, geo.width.max(geo.height) * 2.0);
    let tight = (f.w - w).abs() < 0.1 && (f.h - h).abs() < 0.1;
    ap::unbroken(kind, &style, &words, f.w).then_some(if tight { (0.0, 0.0) } else { (f.w, f.h) })
}

/// `follow`, the smallest box, lets the box of typed text follow it instead of breaking its lines.
pub fn settle(tx: &Tx, d: &mut Dictionary, kind: Kind, geo: &PageGeometry, follow: Option<(f64, f64)>) {
    if kind == Kind::Typewriter {
        let style = x::text_style(tx, d);
        let rect = st::rect(tx, d, "Rect").unwrap_or_default();
        let f = Frame::new(&rect, ap::text_angle(tx, d).unwrap_or(geo.rotate as f64));
        let words = st::text(tx, d, "Contents").unwrap_or_default();
        let left = geo.to_display().apply_rect(&rect).x0;
        let room = (geo.width - left - 6.0).max(f.w);
        let wide = follow.map_or(f.w, |(least, _)| ap::text_box_size(kind, &style, 0.0, &words, room).0.max(least));
        let need = ap::text_box_height(kind, &style, 0.0, &words, wide).max(follow.map_or(f.h, |(_, least)| least));
        if (need - f.h).abs() > 0.01 || (wide - f.w).abs() > 0.01 {
            let x0 = (f.w - wide) * style.align.before();
            d.set("Rect", st::rect_object(&f.m.apply_rect(&Rect::new(x0, f.h - need, x0 + wide, f.h))));
        }
    }
    if kind.is_measurement() && st::text(tx, d, "Contents").is_none_or(|c| c.is_empty()) {
        if let Some(m) = x::measure(tx, d) {
            d.set("Contents", text::string(&x::measure_label(&m, kind, &x::points(tx, d, kind))));
        }
    }
}
