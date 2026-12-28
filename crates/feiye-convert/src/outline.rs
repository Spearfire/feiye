//! The lines a page is drawn with, for measuring from their exact ends.

use crate::interpret::{self, Context, Visitor};
use feiye_core::{Point, Result};
use feiye_doc::structure as st;
use feiye_measure::Drawing;
use lopdf::content::Operation;
use lopdf::{Document, ObjectId};

/// Everything painted on the page, in user space. Clipping paths and other unseen ones are left out.
pub fn outline(doc: &Document, page: ObjectId) -> Result<Drawing> {
    let mut o = Outline::default();
    interpret::page(doc, page, &mut o)?;
    Ok(o.drawing)
}

#[derive(Default)]
struct Outline {
    drawing: Drawing,
    lines: Vec<[Point; 2]>,
    corners: Vec<Point>,
    start: Point,
    at: Point,
}

impl Outline {
    fn line_to(&mut self, p: Point) {
        self.lines.push([self.at, p]);
        self.at = p;
    }
    fn curve_to(&mut self, p: Point) {
        self.corners.extend([self.at, p]);
        self.at = p;
    }
}

impl Visitor for Outline {
    fn op(&mut self, c: &Context, op: &Operation) {
        let v: Vec<f64> = op.operands.iter().filter_map(st::number).collect();
        let to = |x, y| c.state.ctm.apply([x, y]);
        match (op.operator.as_str(), &v[..]) {
            ("m", &[x, y]) => (self.start, self.at) = (to(x, y), to(x, y)),
            ("l", &[x, y]) => self.line_to(to(x, y)),
            ("c" | "v" | "y", &[.., x, y]) => self.curve_to(to(x, y)),
            ("re", &[x, y, w, h]) => {
                (self.start, self.at) = (to(x, y), to(x, y));
                for p in [to(x + w, y), to(x + w, y + h), to(x, y + h), to(x, y)] {
                    self.line_to(p);
                }
            }
            ("h", _) => self.line_to(self.start),
            ("S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*", _) => {
                if op.operator != "S" {
                    // Closed by the operator, or by being filled.
                    self.line_to(self.start);
                }
                self.lines.drain(..).for_each(|[a, b]| self.drawing.line(a, b));
                self.corners.drain(..).for_each(|p| self.drawing.corner(p));
            }
            ("n", _) => {
                self.lines.clear();
                self.corners.clear();
            }
            _ => {}
        }
    }
}
