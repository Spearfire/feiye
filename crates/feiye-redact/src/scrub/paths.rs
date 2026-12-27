//! Lines, shapes and clipping paths.

use super::{is_mesh, n, Clean, Run, Scrubber, MAX_DEPTH, MAX_TILES};
use crate::clip::{cut_fill, cut_lines, Ring};
use crate::fonts::MAX_STREAM;
use feiye_content::lexer::{Lexer, Op};
use feiye_core::{Matrix, Point, Rect, Result};
use feiye_doc::lopdf::{Dictionary, Object, Stream};
use feiye_doc::structure as st;

/// The path under construction, in page space with curves already flattened.
#[derive(Default)]
pub struct Path {
    parts: Vec<(Ring, bool)>,
    /// Segments that built it.
    segments: Vec<usize>,
    clip: Option<&'static str>,
    /// Consists of `re` operators only.
    boxes: bool,
}

impl Path {
    pub fn add(&mut self, op: &Op, ctm: &Matrix, segment: usize) {
        if self.segments.is_empty() {
            self.boxes = true;
        }
        self.segments.push(segment);
        let v: Vec<f64> = op.args.iter().filter_map(st::number).collect();
        let p = |i: usize| ctm.apply([v.get(i).copied().unwrap_or(0.0), v.get(i + 1).copied().unwrap_or(0.0)]);
        let current = |s: &Path| s.parts.last().and_then(|(r, closed)| if *closed { r.first() } else { r.last() }).copied();
        match op.name.as_slice() {
            b"W" => return self.clip = Some("W"),
            b"W*" => return self.clip = Some("W*"),
            b"re" => {
                let (x, y) = (v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0));
                let (w, h) = (v.get(2).copied().unwrap_or(0.0), v.get(3).copied().unwrap_or(0.0));
                let ring = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|p| ctm.apply(p));
                self.parts.push((ring.to_vec(), true));
                return;
            }
            _ => {}
        }
        self.boxes = false;
        let from = current(self).unwrap_or(p(0));
        let points: Vec<Point> = match op.name.as_slice() {
            b"m" => return self.parts.push((vec![p(0)], false)),
            b"l" => vec![p(0)],
            b"c" => curve(from, p(0), p(2), p(4)),
            b"v" => curve(from, from, p(0), p(2)),
            b"y" => curve(from, p(0), p(2), p(2)),
            _ => {
                if let Some(l) = self.parts.last_mut() {
                    l.1 = true;
                }
                return;
            }
        };
        if self.parts.last().is_none_or(|l| l.1) {
            self.parts.push((vec![from], false));
        }
        if let Some(l) = self.parts.last_mut() {
            l.0.extend(points);
        }
    }

    fn bounds(&self) -> Option<Rect> {
        Rect::bounding(self.parts.iter().flat_map(|p| p.0.iter().copied()))
    }
}

fn curve(a: Point, b: Point, c: Point, d: Point) -> Vec<Point> {
    let gap = |p: Point, q: Point| (p[0] - q[0]).hypot(p[1] - q[1]);
    let steps = ((gap(a, b) + gap(b, c) + gap(c, d)).sqrt() * 2.0).ceil().clamp(4.0, 48.0) as usize;
    (1..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let u = 1.0 - t;
            let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            [0, 1].map(|x| k[0] * a[x] + k[1] * b[x] + k[2] * c[x] + k[3] * d[x])
        })
        .collect()
}

fn emit(out: &mut String, rings: &[Ring], close: bool, back: &Matrix) {
    for r in rings {
        for (i, p) in r.iter().enumerate() {
            let p = back.apply(*p);
            *out += &format!("{} {} {} ", n(p[0]), n(p[1]), if i == 0 { "m" } else { "l" });
        }
        // A single point only shows with a line to itself.
        if let ([p], false) = (r.as_slice(), close) {
            let p = back.apply(*p);
            *out += &format!("{} {} l ", n(p[0]), n(p[1]));
        }
        if close {
            *out += "h ";
        }
    }
}

impl Scrubber<'_> {
    pub(super) fn paint(&mut self, r: &mut Run, op: &[u8]) -> Result<()> {
        let mut path = std::mem::take(&mut r.path);
        let Some(bounds) = path.bounds() else { return Ok(()) };
        if matches!(op, b"s" | b"b" | b"b*") {
            if let Some(l) = path.parts.last_mut() {
                l.1 = true;
            }
        }
        let hit: Vec<Rect> = self.regions.iter().filter(|x| x.intersect(&bounds.inflate(0.01)).is_some()).copied().collect();
        let clip_now = |r: &mut Run, c: Rect| {
            r.state.clip = Some(r.state.clip.map_or(c, |old| old.intersect(&c).unwrap_or(Rect::new(c.x0, c.y0, c.x0, c.y0))));
        };
        if hit.is_empty() {
            if path.clip.is_some() {
                clip_now(r, bounds);
            }
            return Ok(());
        }

        let fills = !matches!(op, b"S" | b"s" | b"n");
        let strokes = !matches!(op, b"f" | b"F" | b"f*" | b"n");
        // Rectangles around a region, such as page backgrounds and frames, reveal nothing.
        // One that ends inside it does: where it ends.
        let around = |x: &Rect| {
            path.boxes && path.parts.iter().all(|(ring, _)| {
                let b = Rect::bounding(ring.iter().copied()).unwrap_or_default();
                let straight = ring.iter().all(|p| (p[0] == b.x0 || p[0] == b.x1) && (p[1] == b.y0 || p[1] == b.y1));
                straight && b.intersect(x) == Some(*x)
            })
        };
        let harmless = hit.iter().all(around);
        let upright_clip = path.clip.is_some() && path.boxes && path.parts.len() == 1;
        let inside = self.regions.iter().copied().find(|x| x.inflate(0.01).intersect(&bounds) == Some(bounds));

        // Pattern cells are content of their own. The operator that chose the pattern is
        // redirected to the clean copy, so nothing refers to the original any more.
        for (i, used) in [fills, strokes].into_iter().enumerate() {
            let Some((name, segment)) = r.state.patterns[i].clone().filter(|_| used) else { continue };
            let Some(new) = self.pattern(r, &name, &bounds)? else { continue };
            let source = r.out[segment].text.clone().unwrap_or_else(|| r.src[r.out[segment].span.clone()].to_vec());
            let Some(op) = Lexer::new(&source).next() else { continue };
            let mut text = vec![];
            for a in op.args.iter().take(op.args.len().saturating_sub(1)) {
                super::write(a, &mut text);
                text.push(b' ');
            }
            text.extend(format!("/{new} ").bytes());
            text.extend(&op.name);
            r.out[segment].text = Some(text);
            r.removals += 1;
            for s in r.stack.iter_mut().chain([&mut r.state]) {
                for p in s.patterns.iter_mut().flatten().filter(|p| p.1 == segment) {
                    p.0 = new.clone().into_bytes();
                }
            }
        }
        let keep_paint = harmless || !(fills || strokes);
        let keep_clip = path.clip.is_none() || harmless || upright_clip && inside.is_none();
        if keep_paint && keep_clip {
            if path.clip.is_some() {
                clip_now(r, bounds);
            }
            return Ok(());
        }

        for &i in &path.segments {
            r.out[i].text = Some(vec![]);
        }
        let Some(back) = r.state.ctm.invert() else {
            r.replace(if path.clip.is_some() { b"0 0 0 0 re W n".to_vec() } else { vec![] });
            return Ok(());
        };
        let rings: Vec<Ring> = path.parts.iter().map(|p| p.0.clone()).collect();
        let cut = |rings: &[Ring]| hit.iter().fold(rings.to_vec(), |acc, x| cut_fill(&acc, x));
        let mut text = String::new();
        if fills {
            let left = if harmless { rings.clone() } else { cut(&rings) };
            if !left.is_empty() {
                emit(&mut text, &left, true, &back);
                text += if op.ends_with(b"*") { "f* " } else { "f " };
            }
        }
        if strokes {
            let lines: Vec<Ring> = path
                .parts
                .iter()
                .map(|(ring, closed)| {
                    let mut l = ring.clone();
                    if *closed {
                        l.push(ring[0]);
                    }
                    l
                })
                .collect();
            let left = hit.iter().fold(lines, |acc, x| cut_lines(&acc, x));
            if !left.is_empty() {
                emit(&mut text, &left, false, &back);
                text += "S ";
            }
        }
        if let Some(rule) = path.clip {
            // Whatever the clip leaves visible is inside the region and goes as well, so the
            // region itself can stand in for a shape that would give something away.
            let left = if harmless || upright_clip && inside.is_none() { rings } else { cut(&rings) };
            if left.is_empty() {
                let x = inside.unwrap_or(hit[0]);
                emit(&mut text, &[vec![[x.x0, x.y0], [x.x1, x.y0], [x.x1, x.y1], [x.x0, x.y1]]], true, &back);
                clip_now(r, x);
            } else {
                emit(&mut text, &left, true, &back);
                clip_now(r, bounds);
            }
            text += &format!("{rule} n");
        }
        r.replace(text.into_bytes());
        Ok(())
    }

    /// Cleans a pattern used inside `bounds`. Returns the name of the replacement.
    fn pattern(&mut self, r: &mut Run, name: &[u8], bounds: &Rect) -> Result<Option<String>> {
        let added = r.added.iter().find(|a| a.0 == "Pattern" && a.1.as_bytes() == name).map(|a| a.2.clone());
        let found = added
            .as_ref()
            .or_else(|| st::dict(self.doc, r.res, "Pattern").and_then(|p| p.get(name).ok()))
            .map(|o| (o.as_reference().ok(), st::resolve(self.doc, o).clone()));
        let (id, mut s) = match found {
            Some((id, Object::Stream(s))) => (id, s),
            Some((id, Object::Dictionary(mut d))) => {
                // Gradients are harmless, meshes can hold a picture.
                let mesh = st::dict(self.doc, &d, "Shading").is_some_and(|s| is_mesh(self.doc, s));
                self.retired.extend(d.get(b"Shading").and_then(Object::as_reference).ok().filter(|_| mesh));
                if !mesh {
                    return Ok(None);
                }
                self.retired.extend(id);
                d.remove(b"Shading");
                let new = self.doc.add_object(d);
                return Ok(Some(r.name("Pattern", new)));
            }
            _ => return Ok(None),
        };
        let m = st::get(self.doc, &s.dict, "Matrix").map(|o| st::numbers(self.doc, o)).filter(|v| v.len() == 6);
        let m = m.map_or(Matrix::IDENTITY, |v| Matrix([v[0], v[1], v[2], v[3], v[4], v[5]])).then(&r.base);
        let cell = st::rect(self.doc, &s.dict, "BBox").unwrap_or_default();
        let step = |k, full: f64| st::num(self.doc, &s.dict, k).map(f64::abs).filter(|v| *v > 1e-6).unwrap_or(full.max(1.0));
        let (dx, dy) = (step("XStep", cell.width()), step("YStep", cell.height()));
        let Some(back) = m.invert() else { return Ok(None) };

        let mut offsets = vec![];
        for x in self.regions.iter().filter_map(|x| x.intersect(&bounds.inflate(0.01))) {
            let x = back.apply_rect(&x);
            let range = |lo: f64, hi: f64, c0: f64, c1: f64, d: f64| (((lo - c1) / d).floor() as i64, ((hi - c0) / d).ceil() as i64);
            let (i0, i1) = range(x.x0, x.x1, cell.x0, cell.x1, dx);
            let (j0, j1) = range(x.y0, x.y1, cell.y0, cell.y1, dy);
            if (i1 - i0).saturating_add(1).saturating_mul((j1 - j0).saturating_add(1)) > MAX_TILES {
                return Ok(None);
            }
            offsets.extend((i0..=i1).flat_map(|i| (j0..=j1).map(move |j| (i, j))));
        }
        offsets.sort_unstable();
        offsets.dedup();
        let mut res = st::dict(self.doc, &s.dict, "Resources").cloned().unwrap_or_default();
        // One that cannot be read, or that goes on forever inside itself, is left blank.
        let (mut content, mut changed) = match s.get_plain_content_with_limit(MAX_STREAM) {
            Ok(c) if r.depth + 1 < MAX_DEPTH => (c, false),
            _ => {
                res = Dictionary::new();
                (vec![], true)
            }
        };
        for (i, j) in offsets {
            let at = Matrix::translate(i as f64 * dx, j as f64 * dy).then(&m);
            if let Some(Clean { content: c, resources }) = self.stream(&content, &res, at, r.depth + 1, None)? {
                (content, res, changed) = (c, resources, true);
            }
        }
        if !changed {
            return Ok(None);
        }
        self.retired.extend(id);
        s.dict.remove(b"Filter");
        s.dict.remove(b"DecodeParms");
        s.dict.set("Resources", res);
        let mut new = Stream::new(s.dict, content);
        let _ = new.compress();
        let new = self.doc.add_object(new);
        Ok(Some(r.name("Pattern", new)))
    }
}
