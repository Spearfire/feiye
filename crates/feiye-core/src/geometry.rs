use serde::{Deserialize, Serialize};

/// `[x, y]` in user space.
pub type Point = [f64; 2];

/// Four corners in reading order: top-left, top-right, bottom-left, bottom-right.
/// This is the order Acrobat writes in `/QuadPoints` (the ISO text says otherwise,
/// but every viewer follows Acrobat).
pub type Quad = [Point; 4];

/// Travels as `[x0, y0, x1, y1]`, always normalised so x0<=x1 and y0<=y1.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "[f64; 4]", into = "[f64; 4]")]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl From<[f64; 4]> for Rect {
    fn from(v: [f64; 4]) -> Self {
        Rect::new(v[0], v[1], v[2], v[3])
    }
}
impl From<Rect> for [f64; 4] {
    fn from(r: Rect) -> Self {
        [r.x0, r.y0, r.x1, r.y1]
    }
}

impl Rect {
    pub fn new(xa: f64, ya: f64, xb: f64, yb: f64) -> Rect {
        Rect { x0: xa.min(xb), y0: ya.min(yb), x1: xa.max(xb), y1: ya.max(yb) }
    }
    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }
    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }
    pub fn is_empty(&self) -> bool {
        self.width() <= 0.0 || self.height() <= 0.0
    }
    /// Grow on every side (negative shrinks).
    pub fn inflate(&self, d: f64) -> Rect {
        Rect::new(self.x0 - d, self.y0 - d, self.x1 + d, self.y1 + d)
    }
    pub fn union(&self, o: &Rect) -> Rect {
        Rect { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let r = Rect { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) };
        (r.x1 > r.x0 && r.y1 > r.y0).then_some(r)
    }
    pub fn contains(&self, p: Point) -> bool {
        p[0] >= self.x0 && p[0] <= self.x1 && p[1] >= self.y0 && p[1] <= self.y1
    }
    pub fn bounding(points: impl IntoIterator<Item = Point>) -> Option<Rect> {
        points.into_iter().fold(None, |acc, p| {
            let r = Rect { x0: p[0], y0: p[1], x1: p[0], y1: p[1] };
            Some(acc.map_or(r, |a: Rect| a.union(&r)))
        })
    }
    pub fn quad(&self) -> Quad {
        [[self.x0, self.y1], [self.x1, self.y1], [self.x0, self.y0], [self.x1, self.y0]]
    }
}

/// PDF transformation matrix `[a b c d e f]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [f64; 6]);

impl Matrix {
    pub const IDENTITY: Matrix = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn translate(x: f64, y: f64) -> Matrix {
        Matrix([1.0, 0.0, 0.0, 1.0, x, y])
    }
    pub fn scale(x: f64, y: f64) -> Matrix {
        Matrix([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    /// Counter-clockwise, in degrees.
    pub fn rotate(deg: f64) -> Matrix {
        let (s, c) = deg.to_radians().sin_cos();
        Matrix([c, s, -s, c, 0.0, 0.0])
    }
    /// The matrix that applies `self` first and `next` afterwards.
    pub fn then(&self, next: &Matrix) -> Matrix {
        let (a, b) = (&self.0, &next.0);
        Matrix([
            a[0] * b[0] + a[1] * b[2],
            a[0] * b[1] + a[1] * b[3],
            a[2] * b[0] + a[3] * b[2],
            a[2] * b[1] + a[3] * b[3],
            a[4] * b[0] + a[5] * b[2] + b[4],
            a[4] * b[1] + a[5] * b[3] + b[5],
        ])
    }
    pub fn apply(&self, p: Point) -> Point {
        let m = &self.0;
        [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
    }
    pub fn invert(&self) -> Option<Matrix> {
        let m = &self.0;
        let det = m[0] * m[3] - m[1] * m[2];
        if det.abs() < 1e-12 {
            return None;
        }
        Some(Matrix([
            m[3] / det,
            -m[1] / det,
            -m[2] / det,
            m[0] / det,
            (m[2] * m[5] - m[3] * m[4]) / det,
            (m[1] * m[4] - m[0] * m[5]) / det,
        ]))
    }
    pub fn apply_rect(&self, r: &Rect) -> Rect {
        Rect::bounding(r.quad().map(|p| self.apply(p))).unwrap_or_default()
    }
}

/// Everything the UI needs to map user space to the displayed page.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PageGeometry {
    /// Visible area (CropBox clipped to MediaBox) in user space.
    pub crop: Rect,
    /// 0, 90, 180 or 270, clockwise.
    pub rotate: i32,
    /// Displayed size in points, rotation applied.
    pub width: f64,
    pub height: f64,
    /// Real points (1/72 inch) per unit of all of these. Only very large sheets differ from 1.
    pub unit: f64,
}

impl PageGeometry {
    pub fn new(crop: Rect, rotate: i32) -> Self {
        let rotate = rotate.rem_euclid(360) / 90 * 90;
        let (w, h) = (crop.width(), crop.height());
        let (width, height) = if rotate % 180 == 0 { (w, h) } else { (h, w) };
        PageGeometry { crop, rotate, width, height, unit: 1.0 }
    }
    /// User space -> displayed page: origin bottom-left of what the reader sees, y up,
    /// points. Its inverse places upright artwork (watermarks, stamps) on rotated pages.
    pub fn to_display(&self) -> Matrix {
        let c = &self.crop;
        match self.rotate {
            90 => Matrix([0.0, -1.0, 1.0, 0.0, -c.y0, c.x1]),
            180 => Matrix([-1.0, 0.0, 0.0, -1.0, c.x1, c.y1]),
            270 => Matrix([0.0, 1.0, -1.0, 0.0, c.y1, -c.x0]),
            _ => Matrix::translate(-c.x0, -c.y0),
        }
    }
    pub fn from_display(&self) -> Matrix {
        self.to_display().invert().unwrap_or(Matrix::IDENTITY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_transform_maps_crop_onto_origin_for_every_rotation() {
        let crop = Rect::new(10.0, 20.0, 110.0, 220.0);
        for rotate in [0, 90, 180, 270] {
            let g = PageGeometry::new(crop, rotate);
            let r = g.to_display().apply_rect(&crop);
            assert_eq!([r.x0, r.y0, r.x1, r.y1], [0.0, 0.0, g.width, g.height], "rotate {rotate}");
            let back = g.from_display().apply(g.to_display().apply([33.0, 44.0]));
            assert!((back[0] - 33.0).abs() < 1e-9 && (back[1] - 44.0).abs() < 1e-9);
        }
        // Clockwise 90: the user-space top-left corner is displayed top-right.
        let g = PageGeometry::new(crop, 90);
        assert_eq!(g.to_display().apply([10.0, 220.0]), [200.0, 100.0]);
    }

    #[test]
    fn matrix_order() {
        let m = Matrix::scale(2.0, 2.0).then(&Matrix::translate(5.0, 0.0));
        assert_eq!(m.apply([1.0, 1.0]), [7.0, 2.0]);
    }
}
