//! The eraser: cuts freehand strokes where it passed.

use crate::appearance as ap;
use crate::dict::{self as x, distance, Handle};
use crate::edit::{raw_annots, remove_with_dependents, set_annots};
use crate::model::Kind;
use feiye_core::{Error, Point, Rect, Result};
use feiye_doc::lopdf::Object;
use feiye_doc::structure as st;
use feiye_doc::{text, Tx};

/// Returns the ids of comments that changed or disappeared. Locked ones are left alone.
pub fn erase(tx: &mut Tx, page: usize, path: &[Point], radius: f64) -> Result<Vec<String>> {
    if !(radius > 0.0 && radius < 1000.0) || !path.iter().flatten().all(|v| v.is_finite()) {
        return Err(Error::Invalid("Not a valid eraser stroke.".into()));
    }
    let Some(reach) = Rect::bounding(path.iter().copied()) else { return Ok(vec![]) };
    let page_id = st::page(tx, page)?;
    let geo = st::geometry(tx, page_id);

    let mut hits = vec![];
    for e in x::entries(tx, page_id) {
        if x::kind(tx, e.dict) != Some(Kind::Ink) || x::flags(tx, e.dict) & (x::F_LOCKED | x::F_READ_ONLY) != 0 {
            continue;
        }
        let strokes = x::strokes(tx, e.dict);
        let r = radius + x::border(tx, e.dict).0 / 2.0;
        let near = Rect::bounding(strokes.iter().flatten().copied()).is_some_and(|b| {
            let (a, b) = (reach.inflate(r), b);
            a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1
        });
        if !near {
            continue;
        }
        let dots = discs(path, r);
        let mut changed = false;
        let mut left = vec![];
        for s in &strokes {
            match cut(s, &dots, r) {
                Some(parts) => {
                    changed = true;
                    left.extend(parts);
                }
                None => left.push(s.clone()),
            }
        }
        if changed {
            hits.push((e.index, e.id, left));
        }
    }

    // Comments stored inside the page's array become objects first: removing one moves the others.
    let mut out = vec![];
    let mut list = raw_annots(tx, page_id);
    let mut found = vec![];
    for (index, id, left) in hits {
        out.push(id.map_or(Handle::Inline { page, index }, Handle::Object).to_string());
        let id = id.unwrap_or_else(|| {
            let id = tx.add(std::mem::replace(&mut list[index], Object::Null));
            list[index] = Object::Reference(id);
            id
        });
        found.push((id, left));
    }
    if !found.is_empty() {
        set_annots(tx, page_id, list)?;
    }
    for (id, left) in found {
        if left.is_empty() {
            remove_with_dependents(tx, page_id, vec![id])?;
            continue;
        }
        let d = tx.dict_mut(id)?;
        let list = left.iter().map(|s| Object::Array(s.iter().flatten().map(|v| st::real(*v)).collect()));
        d.set("InkList", list.collect::<Vec<_>>());
        // PDF 2.0's curve version of the same strokes would no longer match.
        d.remove(b"Path");
        d.set("M", Object::string_literal(text::now()));
        ap::refresh(tx, id, &geo)?;
    }
    Ok(out)
}

/// The swept area as overlapping circles, close enough together to leave no ridges.
fn discs(path: &[Point], r: f64) -> Vec<Point> {
    let mut out = vec![path[0]];
    for w in path.windows(2) {
        let n = (distance(w[0], w[1]) / (r * 0.4)).ceil().clamp(1.0, 10_000.0);
        out.extend((1..=n as usize).map(|i| {
            let t = i as f64 / n;
            [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]
        }));
    }
    out
}

/// What remains of a stroke, or `None` when the eraser missed it.
fn cut(stroke: &[Point], discs: &[Point], r: f64) -> Option<Vec<Vec<Point>>> {
    if let [p] = stroke {
        return discs.iter().any(|c| distance(*c, *p) <= r).then(Vec::new);
    }
    let mut touched = false;
    let mut parts: Vec<Vec<Point>> = vec![];
    let mut open: Vec<Point> = vec![];
    for w in stroke.windows(2) {
        let (a, b) = (w[0], w[1]);
        let at = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        let mut gaps: Vec<(f64, f64)> = discs.iter().filter_map(|c| inside(a, b, *c, r)).collect();
        gaps.sort_by(|p, q| p.0.total_cmp(&q.0));
        let mut from = 0.0;
        for (s, e) in gaps {
            touched = true;
            if s > from {
                if open.is_empty() {
                    open.push(at(from));
                }
                open.push(at(s));
            }
            if s > from || from == 0.0 {
                parts.push(std::mem::take(&mut open));
            }
            from = from.max(e);
        }
        if from < 1.0 {
            if open.is_empty() {
                open.push(at(from));
            }
            open.push(b);
        } else {
            parts.push(std::mem::take(&mut open));
        }
    }
    parts.push(open);
    // Crumbs smaller than the pen look like dirt.
    parts.retain(|p| p.windows(2).map(|w| distance(w[0], w[1])).sum::<f64>() > 0.5);
    touched.then_some(parts)
}

/// The stretch of segment `a`-`b` (as 0..=1) that lies within the circle.
fn inside(a: Point, b: Point, c: Point, r: f64) -> Option<(f64, f64)> {
    let (d, f) = ([b[0] - a[0], b[1] - a[1]], [a[0] - c[0], a[1] - c[1]]);
    let qa = d[0] * d[0] + d[1] * d[1];
    let qc = f[0] * f[0] + f[1] * f[1] - r * r;
    if qa < 1e-12 {
        return (qc <= 0.0).then_some((0.0, 1.0));
    }
    let qb = 2.0 * (f[0] * d[0] + f[1] * d[1]);
    let disc = qb * qb - 4.0 * qa * qc;
    if disc <= 0.0 {
        return None;
    }
    let (s, e) = ((-qb - disc.sqrt()) / (2.0 * qa), (-qb + disc.sqrt()) / (2.0 * qa));
    (e > 0.0 && s < 1.0).then_some((s.max(0.0), e.min(1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cuts_exactly_at_the_eraser_edge() {
        let s = [[0.0, 0.0], [100.0, 0.0]];
        assert_eq!(cut(&s, &[[50.0, 0.0]], 10.0).unwrap(), vec![vec![[0.0, 0.0], [40.0, 0.0]], vec![[60.0, 0.0], [100.0, 0.0]]]);
        assert!(cut(&s, &[[50.0, 20.0]], 10.0).is_none());
        assert_eq!(cut(&s, &discs(&[[0.0, 0.0], [100.0, 0.0]], 10.0), 10.0).unwrap().len(), 0);
        // A corner inside the eraser leaves the two arms.
        let l = [[0.0, 0.0], [50.0, 0.0], [50.0, 50.0]];
        let parts = cut(&l, &[[50.0, 0.0]], 5.0).unwrap();
        assert_eq!(parts, vec![vec![[0.0, 0.0], [45.0, 0.0]], vec![[50.0, 5.0], [50.0, 50.0]]]);
    }
}
