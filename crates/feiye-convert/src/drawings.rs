//! Finds charts, diagrams and logos that are drawn with lines and shapes.
//!
//! Exports that cannot carry such drawings show them as pictures. Table rules, underlines and
//! coloured boxes behind text are not drawings.

use crate::doc_model::Piece;
use crate::interpret::{self, Context, Visitor};
use feiye_core::{Matrix, PageGeometry, Point, Rect};
use feiye_doc::structure as st;
use lopdf::content::Operation;
use lopdf::{Document, ObjectId, Stream};

/// Shapes this close (points) belong together.
const NEAR: f64 = 12.0;
/// Labels this close belong to the drawing.
const LABEL: f64 = 16.0;
const RULE: f64 = 3.0;
const SMALLEST: f64 = 24.0;
/// More text than this inside, and it is a decorated page rather than a drawing with labels.
const MOST_TEXT: usize = 600;
/// Pages with more shapes are maps or plans; clustering them pair by pair would take too long.
const MOST_SHAPES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Rule,
    Box,
    /// Slanted or curved: nobody draws a table with these.
    Mark,
}

struct Shape {
    rect: Rect,
    kind: Kind,
}

struct Find {
    to_display: Matrix,
    page: Rect,
    clip: Rect,
    clips: Vec<Rect>,
    /// Points of the current path on the displayed page.
    points: Vec<Point>,
    slanted: bool,
    clipping: bool,
    shapes: Vec<Shape>,
}

/// Areas of drawings on the displayed page.
pub fn find(doc: &Document, page: ObjectId, g: &PageGeometry, texts: &[&Piece]) -> Vec<Rect> {
    let whole = Rect::new(0.0, 0.0, g.width, g.height);
    let mut f = Find {
        to_display: g.to_display(),
        page: whole,
        clip: whole,
        clips: vec![],
        points: vec![],
        slanted: false,
        clipping: false,
        shapes: vec![],
    };
    let _ = interpret::page(doc, page, &mut f);
    group(f.shapes, &whole, texts)
}

fn center(r: &Rect) -> Point {
    [(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0]
}
fn grown(r: &Rect, by: f64) -> Rect {
    Rect::new(r.x0 - by, r.y0 - by, r.x1 + by, r.y1 + by)
}
fn touches(a: &Rect, b: &Rect) -> bool {
    a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1
}

fn group(shapes: Vec<Shape>, page: &Rect, texts: &[&Piece]) -> Vec<Rect> {
    if shapes.len() > MOST_SHAPES {
        return vec![];
    }
    let (mut seeds, mut rest): (Vec<Shape>, Vec<Shape>) =
        shapes.into_iter().partition(|s| s.kind != Kind::Rule && !backs_text(&s.rect, texts));
    // Boxes with text only join drawings: a labelled part of a flow chart, say.
    rest.retain(|s| s.kind == Kind::Rule || s.rect.width() * s.rect.height() < 0.1 * page.width() * page.height());
    seeds.retain(|s| s.rect.width().max(s.rect.height()) > RULE);

    struct Cluster {
        rect: Rect,
        /// Different ones only: many programs fill and outline a box in two steps.
        boxes: Vec<Rect>,
        marks: usize,
    }
    let same = |a: f64, b: f64| (a - b).abs() < 1.5;
    // Bars of a chart stand further apart the wider they are.
    let near = |a: &Rect, b: &Rect| {
        let side = |r: &Rect| r.width().min(r.height());
        touches(&grown(a, (0.8 * side(a).min(side(b))).clamp(NEAR, 4.0 * NEAR)), b)
    };
    let mut all: Vec<Cluster> = vec![];
    for s in seeds {
        let is_box = s.kind == Kind::Box;
        let mut new =
            Cluster { rect: s.rect, boxes: if is_box { vec![s.rect] } else { vec![] }, marks: !is_box as usize };
        // Joining may bridge two clusters, and the larger one may reach a third.
        while let Some(i) = all.iter().position(|c| near(&c.rect, &new.rect)) {
            let c = all.swap_remove(i);
            for b in c.boxes {
                let known = |o: &Rect| same(o.x0, b.x0) && same(o.y0, b.y0) && same(o.x1, b.x1) && same(o.y1, b.y1);
                if new.boxes.len() < 50 && !new.boxes.iter().any(known) {
                    new.boxes.push(b);
                }
            }
            new.rect = new.rect.union(&c.rect);
            new.marks += c.marks;
        }
        all.push(new);
    }
    let mut out: Vec<Rect> = vec![];
    for c in all {
        // Equal boxes are blanks to fill in or cells of a table; the bars of a chart differ.
        let equal = c.boxes.iter().all(|b| {
            same(b.width(), c.boxes[0].width()) && same(b.height(), c.boxes[0].height())
        });
        if c.rect.width().max(c.rect.height()) < SMALLEST
            || c.rect.width().min(c.rect.height()) < SMALLEST / 2.0
            || (c.marks == 0 && (c.boxes.len() < 3 || equal))
        {
            continue;
        }
        let mut r = c.rect;
        // Axes and grid lines, then what they in turn reach.
        for _ in 0..3 {
            for s in &rest {
                let long = s.rect.width() > 2.5 * r.width().max(40.0) || s.rect.height() > 2.5 * r.height().max(40.0);
                if !long && touches(&grown(&r, NEAR / 2.0), &s.rect) {
                    r = r.union(&s.rect);
                }
            }
        }
        // Numbers along an axis, then its title further out.
        for _ in 0..2 {
            let shapes = r;
            for t in texts {
                let label = t.text().chars().count() <= 30 && t.rect.width() <= 0.6 * shapes.width().max(60.0);
                if shapes.contains(center(&t.rect)) || (label && grown(&shapes, LABEL).contains(center(&t.rect))) {
                    r = r.union(&t.rect);
                }
            }
        }
        out.push(r);
    }
    // Labels may have made neighbours overlap.
    let mut i = 0;
    while i < out.len() {
        match (i + 1..out.len()).find(|&j| touches(&out[i], &out[j])) {
            Some(j) => {
                out[i] = out[i].union(&out[j]);
                out.swap_remove(j);
                i = 0;
            }
            None => i += 1,
        }
    }
    out.retain(|r| {
        let inside = texts.iter().filter(|t| r.contains(center(&t.rect)));
        inside.map(|t| t.text().chars().count()).sum::<usize>() <= MOST_TEXT
    });
    out.iter().filter_map(|r| grown(r, 2.0).intersect(page)).collect()
}

/// A heading bar, a table cell or a note: the text is the content, the box is its background.
fn backs_text(r: &Rect, texts: &[&Piece]) -> bool {
    let (mut chars, mut width) = (0, 0.0f64);
    for t in texts.iter().filter(|t| r.contains(center(&t.rect))) {
        chars += t.text().chars().count();
        width = width.max(t.rect.width());
    }
    chars > 12 || (chars > 0 && (width > 0.4 * r.width() || r.width() > 3.0 * r.height()))
}

impl Find {
    fn add(&mut self, c: &Context, p: Point) {
        self.points.push(c.state.ctm.then(&self.to_display).apply(p));
    }

    fn painted(&mut self, c: &Context, fill: bool, stroke: bool) {
        let points = std::mem::take(&mut self.points);
        let slanted = std::mem::take(&mut self.slanted)
            || points.windows(2).any(|w| (w[0][0] - w[1][0]).abs() > 1.0 && (w[0][1] - w[1][1]).abs() > 1.0);
        let bounds = points.iter().fold(None, |r: Option<Rect>, p| {
            let q = Rect::new(p[0], p[1], p[0], p[1]);
            Some(r.map_or(q, |r| Rect::new(r.x0.min(p[0]), r.y0.min(p[1]), r.x1.max(p[0]), r.y1.max(p[1]))))
        });
        let seen = bounds.map(|b| {
            let c = &self.clip;
            Rect::new(b.x0.max(c.x0), b.y0.max(c.y0), b.x1.min(c.x1), b.y1.min(c.y1))
        });
        if std::mem::take(&mut self.clipping) {
            if let Some(r) = seen {
                // Nothing left to see: an area no shape can touch.
                self.clip = if r.x0 <= r.x1 && r.y0 <= r.y1 { r } else { Rect::new(-1e9, -1e9, -1e9, -1e9) };
            }
        }
        let s = c.state;
        let shows = |color: Option<feiye_core::Color>, alpha: f64| {
            alpha > 0.02 && color.is_none_or(|c| c.r.min(c.g).min(c.b) < 250)
        };
        let visible = (fill && shows(s.fill, s.fill_alpha)) || (stroke && shows(s.stroke, s.stroke_alpha));
        if let (true, Some(r)) = (visible, seen) {
            self.push(r, slanted);
        }
    }

    fn push(&mut self, r: Rect, slanted: bool) {
        let (w, h) = (r.x1 - r.x0, r.y1 - r.y0);
        if w < 0.0 || h < 0.0 || w * h > 0.85 * self.page.width() * self.page.height() {
            return;
        }
        let kind = match () {
            _ if w.min(h) <= RULE => Kind::Rule,
            _ if slanted => Kind::Mark,
            _ => Kind::Box,
        };
        self.shapes.push(Shape { rect: r, kind });
    }
}

impl Visitor for Find {
    fn op(&mut self, c: &Context, op: &Operation) {
        let v: Vec<f64> = op.operands.iter().filter_map(st::number).collect();
        match (op.operator.as_str(), &v[..]) {
            ("m" | "l", &[x, y]) => {
                // A move does not draw: without this, separate lines look like one slanted path.
                if op.operator == "m" && !self.points.is_empty() {
                    let p = c.state.ctm.then(&self.to_display).apply([x, y]);
                    let last = self.points[self.points.len() - 1];
                    self.points.push([last[0], p[1]]);
                }
                self.add(c, [x, y])
            }
            ("c", &[a, b, d, e, f, g]) => {
                self.slanted = true;
                [[a, b], [d, e], [f, g]].into_iter().for_each(|p| self.add(c, p));
            }
            ("v" | "y", &[a, b, d, e]) => {
                self.slanted = true;
                [[a, b], [d, e]].into_iter().for_each(|p| self.add(c, p));
            }
            ("re", &[x, y, w, h]) => {
                if !self.points.is_empty() {
                    let p = c.state.ctm.then(&self.to_display).apply([x, y]);
                    let last = self.points[self.points.len() - 1];
                    self.points.push([last[0], p[1]]);
                }
                [[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]].into_iter().for_each(|p| self.add(c, p));
            }
            ("W" | "W*", _) => self.clipping = true,
            ("n", _) => self.painted(c, false, false),
            ("f" | "F" | "f*", _) => self.painted(c, true, false),
            ("S" | "s", _) => self.painted(c, false, true),
            ("B" | "B*" | "b" | "b*", _) => self.painted(c, true, true),
            ("sh", _) => self.push(self.clip, false),
            _ => {}
        }
    }

    fn save(&mut self, saved: bool) {
        if saved {
            self.clips.push(self.clip);
        } else if let Some(c) = self.clips.pop() {
            self.clip = c;
        }
    }

    fn form(&mut self, c: &Context, form: &Stream, begin: bool) {
        self.save(begin);
        if let (true, Some(b)) = (begin, st::rect(c.doc, &form.dict, "BBox")) {
            let b = c.state.ctm.then(&self.to_display).apply_rect(&b);
            self.clip = b.intersect(&self.clip).unwrap_or(Rect::new(-1e9, -1e9, -1e9, -1e9));
        }
    }
}
