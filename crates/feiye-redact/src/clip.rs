//! Cutting rectangles out of vector shapes.

use feiye_core::{Point, Rect};

/// A point list, implicitly closed when it is filled.
pub type Ring = Vec<Point>;

/// Keeps the part of a filled shape that lies outside `r`.
///
/// The plane outside a rectangle splits into four convex bands. Clipping every ring against a
/// half plane keeps winding numbers intact, so both fill rules still give the same picture.
/// What does not reach into `r` stays in one piece, and pieces without any area are left out:
/// otherwise a shape beside an area that is covered again and again doubles every time.
pub fn cut_fill(rings: &[Ring], r: &Rect) -> Vec<Ring> {
    let left = |p: &Point| r.x0 - p[0];
    let right = |p: &Point| p[0] - r.x1;
    let inside_left = |p: &Point| p[0] - r.x0;
    let inside_right = |p: &Point| r.x1 - p[0];
    let below = |p: &Point| r.y0 - p[1];
    let above = |p: &Point| p[1] - r.y1;
    let mut out = vec![];
    for ring in rings {
        let b = bounds(ring);
        if b.x1 <= r.x0 + EDGE || b.x0 >= r.x1 - EDGE || b.y1 <= r.y0 + EDGE || b.y0 >= r.y1 - EDGE {
            out.push(ring.clone());
            continue;
        }
        let middle = half(&half(ring, inside_left), inside_right);
        for part in [half(ring, left), half(ring, right), half(&middle, below), half(&middle, above)] {
            let p = bounds(&part);
            let flat = p.width() < EDGE && b.width() >= EDGE || p.height() < EDGE && b.height() >= EDGE;
            if part.len() > 2 && !flat {
                out.push(part);
            }
        }
    }
    out
}

/// Two edges this close, in points, are the same edge.
const EDGE: f64 = 1e-4;

fn bounds(ring: &Ring) -> Rect {
    let of = |i: usize| ring.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])));
    let ((x0, x1), (y0, y1)) = (of(0), of(1));
    Rect { x0, y0, x1, y1 }
}

/// Sutherland–Hodgman against one half plane (`side` >= 0 is kept).
fn half(ring: &Ring, side: impl Fn(&Point) -> f64) -> Ring {
    let mut out = vec![];
    for (i, b) in ring.iter().enumerate() {
        let a = &ring[(i + ring.len() - 1) % ring.len()];
        let (sa, sb) = (side(a), side(b));
        if (sa >= 0.0) != (sb >= 0.0) {
            let t = sa / (sa - sb);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
        if sb >= 0.0 {
            out.push(*b);
        }
    }
    out
}

/// Keeps the parts of open lines that lie outside `r`.
pub fn cut_lines(lines: &[Ring], r: &Rect) -> Vec<Ring> {
    let mut out: Vec<Ring> = vec![];
    for line in lines {
        let mut run: Ring = vec![];
        if line.len() == 1 && !r.contains(line[0]) {
            out.push(line.clone());
        }
        for s in line.windows(2) {
            let (a, b) = (s[0], s[1]);
            let at = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            match inside(a, b, r) {
                None => {
                    if run.is_empty() {
                        run.push(a);
                    }
                    run.push(b);
                }
                Some((from, to)) => {
                    if from > 0.0 {
                        if run.is_empty() {
                            run.push(a);
                        }
                        run.push(at(from));
                    }
                    if run.len() > 1 {
                        out.push(std::mem::take(&mut run));
                    }
                    run.clear();
                    if to < 1.0 {
                        run.extend([at(to), b]);
                    }
                }
            }
        }
        if run.len() > 1 {
            out.push(run);
        }
    }
    out
}

/// Parameter range of a segment inside the rectangle.
fn inside(a: Point, b: Point, r: &Rect) -> Option<(f64, f64)> {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (p, d, lo, hi) in [(a[0], b[0] - a[0], r.x0, r.x1), (a[1], b[1] - a[1], r.y0, r.y1)] {
        if d.abs() < 1e-12 {
            if p < lo || p > hi {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((lo - p) / d, (hi - p) / d);
        from = from.max(t0.min(t1));
        to = to.min(t0.max(t1));
    }
    (from <= to).then_some((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(rings: &[Ring]) -> f64 {
        let one = |r: &Ring| (0..r.len()).map(|i| {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            (a[0] * b[1] - b[0] * a[1]) / 2.0
        }).sum::<f64>();
        rings.iter().map(one).sum()
    }

    #[test]
    fn cutting_removes_exactly_the_rectangle() {
        let square = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let hole = Rect::new(2.0, 2.0, 5.0, 12.0);
        assert!((area(&cut_fill(&[square.clone()], &hole)) - (100.0 - 24.0)).abs() < 1e-9);
        assert!(cut_fill(&[square], &Rect::new(-1.0, -1.0, 11.0, 11.0)).is_empty());
        let l = cut_lines(&[vec![[0.0, 3.0], [10.0, 3.0]]], &hole);
        assert_eq!(l, vec![vec![[0.0, 3.0], [2.0, 3.0]], vec![[5.0, 3.0], [10.0, 3.0]]]);
        assert!(cut_lines(&[vec![[3.0, 3.0], [4.0, 4.0]]], &hole).is_empty());
        // A line without width inside the area goes too.
        assert!(cut_fill(&[vec![[3.0, 3.0], [3.0, 4.0], [3.0, 3.0]]], &hole).is_empty());
    }

    #[test]
    fn cutting_again_changes_nothing() {
        let shapes = [vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], vec![[2.0, 2.0], [9.0, 5.0], [4.0, 14.0]]];
        for hole in [Rect::new(2.0, 2.0, 5.0, 12.0), Rect::new(0.0, 0.0, 5.0, 5.0), Rect::new(3.0, 3.0, 4.0, 4.0)] {
            let once = cut_fill(&shapes, &hole);
            assert_eq!((0..50).fold(once.clone(), |s, _| cut_fill(&s, &hole)), once);
        }
    }
}
