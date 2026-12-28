//! Finds the drawing's own corners and lines near the pointer. A hand is off by a pixel, which
//! at 1 to 100 is a few centimetres; the drawing itself is not.

use crate::distance;
use feiye_core::Point;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SnapKind {
    Corner,
    Crossing,
    Middle,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Snap {
    pub at: Point,
    pub kind: SnapKind,
}

/// The lines of a page.
#[derive(Debug, Default)]
pub struct Drawing {
    lines: Vec<[Point; 2]>,
    /// Ends of curves.
    corners: Vec<Point>,
}

/// Lines looked at for crossings. Where more meet, a corner is near enough.
const CROWD: usize = 64;

impl Drawing {
    pub fn line(&mut self, a: Point, b: Point) {
        if a != b && [a, b].iter().flatten().all(|v| v.is_finite()) {
            self.lines.push([a, b]);
        }
    }
    pub fn corner(&mut self, p: Point) {
        if p.iter().all(|v| v.is_finite()) {
            self.corners.push(p);
        }
    }

    /// The best place within `reach`: a corner, else a crossing, else the middle of a line, else
    /// the nearest point of one.
    pub fn near(&self, p: Point, reach: f64) -> Option<Snap> {
        let hits: Vec<[Point; 2]> =
            self.lines.iter().copied().filter(|l| distance(foot(*l, p), p) <= reach).collect();
        let best = |kind, all: &mut dyn Iterator<Item = Point>| {
            all.map(|at| (distance(at, p), at))
                .filter(|(d, _)| *d <= reach)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, at)| Snap { at, kind })
        };
        let few = &hits[..hits.len().min(CROWD)];
        best(SnapKind::Corner, &mut hits.iter().flatten().chain(&self.corners).copied())
            .or_else(|| {
                let pairs = few.iter().enumerate().flat_map(|(i, a)| few[i + 1..].iter().map(move |b| (*a, *b)));
                best(SnapKind::Crossing, &mut pairs.filter_map(|(a, b)| crossing(a, b)))
            })
            .or_else(|| {
                let middle = |[a, b]: &[Point; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                best(SnapKind::Middle, &mut hits.iter().map(middle))
            })
            .or_else(|| best(SnapKind::Line, &mut hits.iter().map(|l| foot(*l, p))))
    }
}

/// The point of the line nearest to `p`.
fn foot([a, b]: [Point; 2], p: Point) -> Point {
    let d = [b[0] - a[0], b[1] - a[1]];
    let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]);
    match t {
        t if t <= 0.0 => a,
        t if t >= 1.0 => b,
        t => [a[0] + d[0] * t, a[1] + d[1] * t],
    }
}

fn crossing([a, b]: [Point; 2], [c, d]: [Point; 2]) -> Option<Point> {
    let (u, v, w) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]], [c[0] - a[0], c[1] - a[1]]);
    let cross = |p: Point, q: Point| p[0] * q[1] - p[1] * q[0];
    let det = cross(u, v);
    // Nearly parallel lines meet nowhere in particular.
    if det.abs() < 1e-6 * u[0].hypot(u[1]) * v[0].hypot(v[1]) {
        return None;
    }
    let (t, s) = (cross(w, v) / det, cross(w, u) / det);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s)).then(|| [a[0] + u[0] * t, a[1] + u[1] * t])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_telling_place_wins() {
        let mut d = Drawing::default();
        d.line([0.1, 0.0], [100.0, 0.0]);
        d.line([30.0, -20.0], [30.0, 20.5]);
        d.corner([70.0, 9.0]);
        let near = |x, y| d.near([x, y], 3.0).map(|s| (s.at, s.kind));
        assert_eq!(near(1.0, 1.0), Some(([0.1, 0.0], SnapKind::Corner)));
        assert_eq!(near(70.5, 8.0), Some(([70.0, 9.0], SnapKind::Corner)));
        assert_eq!(near(31.0, 1.0), Some(([30.0, 0.0], SnapKind::Crossing)));
        assert_eq!(near(50.0, 1.0), Some(([50.05, 0.0], SnapKind::Middle)));
        assert_eq!(near(80.0, -2.0), Some(([80.0, 0.0], SnapKind::Line)));
        assert_eq!(near(80.0, 4.0), None);
        // A point is not a line.
        let mut d = Drawing::default();
        d.line([200.0, 200.0], [200.0, 200.0]);
        assert_eq!(d.near([200.0, 200.0], 3.0), None);
    }
}
