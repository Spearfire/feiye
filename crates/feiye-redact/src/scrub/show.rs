//! Text: which glyphs go, and where the remaining ones are put.
//!
//! The space left by removed glyphs would give away their exact width, and with it often the
//! word. Text after a gap is therefore moved onto a coarse grid measured from where the gap
//! began, and everything else on the line moves along with it.

use super::{matrix, n, write, Run, Scrubber};
use crate::fonts::FontInfo;
use feiye_content::lexer::Op;
use feiye_core::{Matrix, Point, Rect};
use feiye_doc::lopdf::{Object, StringFormat};
use feiye_doc::structure as st;
use std::rc::Rc;

/// Grid for text after a gap, as a fraction of the font size.
const GRID: f64 = 0.2;
/// A jump this wide starts a new column, whose position says nothing about the text before it.
const COLUMN: f64 = 2.0;

#[derive(Clone)]
pub struct TextState {
    pub font: Option<Rc<FontInfo>>,
    pub size: f64,
    spacing: f64,
    word: f64,
    scale: f64,
    leading: f64,
    rise: f64,
    invisible: bool,
}

impl Default for TextState {
    fn default() -> Self {
        TextState { font: None, size: 0.0, spacing: 0.0, word: 0.0, scale: 1.0, leading: 0.0, rise: 0.0, invisible: false }
    }
}

/// A line of text with a gap in it, in page space.
pub struct Line {
    direction: Point,
    across: f64,
    em: f64,
    /// Where the gap began, after any earlier shift.
    gap: Option<f64>,
    /// Original position up to which the line has been followed.
    end: f64,
    shift: f64,
}

struct Placed {
    item: usize,
    from: usize,
    len: usize,
    /// Distance from the start of the string, and advance.
    at: f64,
    advance: f64,
    hit: bool,
}

/// What a glyph takes up along the line.
struct Cell {
    from: f64,
    to: f64,
    combining: bool,
}

impl Cell {
    /// Without what kerning makes it share with its neighbours. More than half is no kerning.
    fn own(&self, before: Option<&Cell>, after: Option<&Cell>) -> (f64, f64) {
        let (mut from, mut to) = (self.from, self.to);
        for o in [before, after].into_iter().flatten().filter(|o| !o.combining && !self.combining) {
            let shared = self.to.min(o.to) - self.from.max(o.from);
            if shared <= 0.0 || shared > 0.5 * (self.to - self.from).min(o.to - o.from) {
                continue;
            }
            if o.from < self.from {
                from = from.max(o.to);
            } else {
                to = to.min(o.from);
            }
        }
        if from < to { (from, to) } else { (self.from, self.to) }
    }
}

impl Scrubber<'_> {
    pub(super) fn text(&mut self, r: &mut Run, op: &Op) {
        let num = |i: usize| op.args.get(i).and_then(st::number).unwrap_or(0.0);
        let moved = |r: &mut Run, m: Matrix, fresh: Vec<u8>| {
            r.tlm = m;
            r.tm = m;
            r.last().fresh = Some(fresh);
        };
        let t = &mut r.state.text;
        match op.name.as_slice() {
            b"BT" => {
                self.end_text(r);
                r.text_start = r.out.len() - 1;
                r.tm = Matrix::IDENTITY;
                r.tlm = Matrix::IDENTITY;
            }
            b"ET" => self.end_text(r),
            b"Tf" => {
                t.size = num(1);
                let font = op.args.first().and_then(|o| o.as_name().ok()).and_then(|n| {
                    st::dict(self.doc, r.res, "Font")?.get(n).ok().cloned()
                });
                r.state.text.font = Some(font.map_or_else(|| Rc::new(FontInfo::unknown()), |f| self.font(&f)));
            }
            b"Tc" => t.spacing = num(0),
            b"Tw" => t.word = num(0),
            b"Tz" => t.scale = num(0) / 100.0,
            b"TL" => t.leading = num(0),
            b"Ts" => t.rise = num(0),
            b"Tr" => t.invisible = num(0) == 3.0,
            b"Tm" => {
                if let Some(m) = matrix(&op.args) {
                    moved(r, m, vec![]);
                }
            }
            b"Td" => {
                let m = Matrix::translate(num(0), num(1)).then(&r.tlm);
                moved(r, m, vec![]);
            }
            b"TD" => {
                t.leading = -num(1);
                let m = Matrix::translate(num(0), num(1)).then(&r.tlm);
                moved(r, m, format!("{} TL", n(-num(1))).into_bytes());
            }
            b"T*" => {
                let m = Matrix::translate(0.0, -t.leading).then(&r.tlm);
                moved(r, m, vec![]);
            }
            b"Tj" | b"TJ" => {
                let items = match op.args.last() {
                    Some(Object::Array(a)) => a.clone(),
                    Some(o) => vec![o.clone()],
                    None => vec![],
                };
                self.show(r, &items, String::new());
            }
            _ => {
                let mut before = String::new();
                if op.name == b"\"" {
                    t.word = num(0);
                    t.spacing = num(1);
                    before = format!("{} Tw {} Tc ", n(num(0)), n(num(1)));
                }
                r.tlm = Matrix::translate(0.0, -t.leading).then(&r.tlm);
                r.tm = r.tlm;
                self.show(r, &op.args.last().cloned().into_iter().collect::<Vec<_>>(), before);
            }
        }
    }

    pub(super) fn end_text(&mut self, r: &mut Run) {
        if std::mem::take(&mut r.text_dirty) {
            let from = r.text_start;
            for s in &mut r.out[from..] {
                if let Some(f) = s.fresh.take() {
                    s.text = Some(f);
                }
            }
        }
        r.text_start = r.out.len();
    }

    fn show(&mut self, r: &mut Run, items: &[Object], before: String) {
        let t = r.state.text.clone();
        let font = t.font.clone().unwrap_or_else(|| Rc::new(FontInfo::unknown()));
        let vertical = font.vertical;
        let scale = if vertical { 1.0 } else { t.scale };
        let to_page = r.tm.then(&r.state.ctm);
        let (low, high) = (t.rise + font.descent * t.size, t.rise + font.ascent * t.size);
        let area = |from: f64, to: f64| {
            to_page.apply_rect(&if vertical {
                Rect::new(-0.55 * t.size, from, 0.55 * t.size, to)
            } else {
                Rect::new(from, low, to, high)
            })
        };

        let mut glyphs: Vec<Placed> = vec![];
        let mut cells: Vec<Cell> = vec![];
        let mut at = 0.0;
        for (item, o) in items.iter().enumerate() {
            if let Object::String(s, _) = o {
                let mut from = 0;
                for g in font.split(s) {
                    let word = if g.space { t.word } else { 0.0 };
                    let ink = g.advance * t.size * scale;
                    let advance = ink + (t.spacing + word) * scale;
                    // Combining marks sit on the glyph before them.
                    let combining = ink.abs() < 0.01 * t.size.abs();
                    let (a, b) = if combining { (at - 0.4 * t.size, at + 0.1 * t.size) } else { (at, at + ink) };
                    cells.push(Cell { from: a.min(b), to: a.max(b), combining });
                    glyphs.push(Placed { item, from, len: g.len, at, advance, hit: false });
                    from += g.len;
                    at += advance;
                }
            } else if let Some(k) = st::number(o) {
                at -= k / 1000.0 * t.size * scale;
            }
        }
        for (i, g) in glyphs.iter_mut().enumerate() {
            let c = &cells[i];
            let own = c.own(i.checked_sub(1).and_then(|p| cells.get(p)), cells.get(i + 1));
            g.hit = self.hits(&area(c.from, c.to), &area(own.0, own.1));
        }
        // Without reliable widths, judge the string as a whole and assume it may be longer.
        if (!font.exact || self.strict) && !glyphs.is_empty() {
            let bytes: usize = glyphs.iter().map(|g| g.len).sum();
            let reach = if font.exact { at } else { at.abs().max(bytes as f64 * t.size.abs()).copysign(if at < 0.0 { -1.0 } else { 1.0 }) };
            if self.touches(&area(0.0, reach)) {
                glyphs.iter_mut().for_each(|g| g.hit = true);
            }
        }

        let hidden = self.invisible && t.invisible || r.marks.iter().any(|m| m.off);
        if hidden {
            glyphs.iter_mut().for_each(|g| g.hit = true);
        }

        let removed = glyphs.iter().any(|g| g.hit);
        let mut out = before.into_bytes();
        let mut i = 0;
        while i < glyphs.len() {
            let hit = glyphs[i].hit;
            let end = (i..glyphs.len()).find(|&j| glyphs[j].hit != hit).unwrap_or(glyphs.len());
            let (first, last) = (&glyphs[i], &glyphs[end - 1]);
            let shift = if vertical || hidden || t.size == 0.0 {
                [0.0, 0.0]
            } else {
                self.follow(r, &to_page, (first.at, last.at + last.advance), t.size * scale, hit)
            };
            if !hit {
                let mut m = Matrix::translate(if vertical { 0.0 } else { first.at }, if vertical { first.at } else { 0.0 }).then(&r.tm);
                if shift != [0.0, 0.0] {
                    r.text_dirty = true;
                    let page = m.then(&r.state.ctm).then(&Matrix::translate(shift[0], shift[1]));
                    if let Some(back) = r.state.ctm.invert() {
                        m = page.then(&back);
                    }
                }
                out.extend(m.0.iter().flat_map(|v| format!("{} ", n(*v)).into_bytes()));
                out.extend(b"Tm ");
                write(&Object::Array(rebuild(items, &glyphs[i..end])), &mut out);
                out.extend(b" TJ ");
            }
            i = end;
        }
        r.tm = if vertical { Matrix::translate(0.0, at) } else { Matrix::translate(at, 0.0) }.then(&r.tm);
        let s = r.last();
        s.fresh = Some(out);
        if removed {
            r.text_dirty = true;
            r.removals += 1;
        }
    }

    /// Whether a region covers a real part of a glyph, not just the touching edge of a neighbour:
    /// a little of what is its `own`, or half of all of it.
    fn hits(&self, all: &Rect, own: &Rect) -> bool {
        let part = |a: f64, whole: f64, region: f64, least: f64| a > least * whole.min(region).max(1e-6);
        // Lines may run in any direction, so the share is one of both sides.
        let covers = |r: &Rect, g: &Rect, least: f64| {
            r.intersect(&g.inflate(1e-4))
                .is_some_and(|o| part(o.width(), g.width(), r.width(), least) && part(o.height(), g.height(), r.height(), least.max(0.2)))
        };
        self.regions.iter().any(|r| if self.strict { r.intersect(&all.inflate(1e-4)).is_some() } else { covers(r, own, 0.12) || covers(r, all, 0.5) })
    }

    /// Tracks gaps line by line. Returns how far this run has to move, in page space.
    fn follow(&mut self, r: &mut Run, to_page: &Matrix, (from, to): (f64, f64), size: f64, hit: bool) -> Point {
        let (a, b, unit) = (to_page.apply([from, 0.0]), to_page.apply([to, 0.0]), to_page.apply([from + size, 0.0]));
        let d = [unit[0] - a[0], unit[1] - a[1]];
        let em = d[0].hypot(d[1]);
        if em < 1e-6 || !em.is_finite() {
            return [0.0, 0.0];
        }
        let direction = [d[0] / em, d[1] / em];
        let along = |p: Point| p[0] * direction[0] + p[1] * direction[1];
        let across = a[1] * direction[0] - a[0] * direction[1];
        let (start, stop) = (along(a), along(b));
        let same = |l: &&mut Line| {
            (l.direction[0] - direction[0]).abs() + (l.direction[1] - direction[1]).abs() < 1e-3
                && (l.across - across).abs() < 0.4 * l.em
                && start > l.end - 0.5 * l.em
                && start < l.end + COLUMN * l.em
        };
        let line = r.lines.iter_mut().rev().find(same);
        if hit {
            match line {
                Some(l) => {
                    l.gap.get_or_insert(start + l.shift);
                    l.end = l.end.max(stop);
                }
                None => r.lines.push(Line { direction, across, em, gap: Some(start), end: stop, shift: 0.0 }),
            }
            return [0.0, 0.0];
        }
        let Some(l) = line else { return [0.0, 0.0] };
        if let Some(gap) = l.gap.take() {
            let grid = GRID * l.em;
            l.shift = gap + ((start - gap) / grid).round() * grid - start;
        }
        l.end = l.end.max(stop);
        [direction[0] * l.shift, direction[1] * l.shift]
    }
}

/// The TJ array for a run of neighbouring glyphs, with the kerning between them.
fn rebuild(items: &[Object], run: &[Placed]) -> Vec<Object> {
    let mut out: Vec<Object> = vec![];
    let mut current: Option<(usize, Vec<u8>)> = None;
    let push = |out: &mut Vec<Object>, s: Vec<u8>| out.push(Object::String(s, StringFormat::Hexadecimal));
    for g in run {
        let Object::String(s, _) = &items[g.item] else { continue };
        let bytes = &s[g.from..g.from + g.len];
        match &mut current {
            Some((item, buffer)) if *item == g.item => buffer.extend_from_slice(bytes),
            other => {
                if let Some((item, buffer)) = other.take() {
                    push(&mut out, buffer);
                    out.extend(items[item + 1..g.item].iter().filter(|o| st::number(o).is_some()).cloned());
                }
                *other = Some((g.item, bytes.to_vec()));
            }
        }
    }
    if let Some((_, buffer)) = current {
        push(&mut out, buffer);
    }
    out
}
