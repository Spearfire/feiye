//! How things on a page look while they are dragged: the page without them, and they alone.

use crate::{App, Registry};
use feiye_annot::{self as annot, Props};
use feiye_core::{Error, PageGeometry, Rect, Result};
use feiye_doc::lopdf::{Object, ObjectId};
use feiye_doc::{alone, structure as st, WorkingDoc};
use feiye_edit::content;
use feiye_render::{Bitmap, RenderOptions, Tile};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
struct Lift {
    doc: u32,
    page: usize,
    /// Device pixels per point.
    scale: f64,
    #[serde(default)]
    turns: u8,
    /// Comments or form fields.
    #[serde(default)]
    ids: Vec<String>,
    /// Text or a picture of the page itself.
    content: Option<String>,
    /// Only the things themselves, on nothing.
    #[serde(default)]
    only: bool,
    /// How the comments are being changed.
    patch: Option<Props>,
}

/// More pixels would arrive too late to look like movement.
const MOST: f64 = 6_000_000.0;
/// Edges are soft and may reach a little past the box, in pixels.
const EDGE: f64 = 2.0;

pub fn register(r: &mut Registry) {
    r.binary("page.lift", lift);
}

/// Little-endian `f32 scale, i32 left, i32 top, u32 width, u32 height`, then RGBA rows. The scale is
/// lower than asked for when the picture would be very large.
fn lift(app: &Arc<App>, a: Lift) -> Result<Vec<u8>> {
    let s = app.session(a.doc)?;
    let ids = a.ids.iter().map(|id| object(id)).collect::<Result<Vec<_>>>()?;
    let (bytes, geometry) = s.read(|d| {
        let page = st::page(d, a.page)?;
        let bytes = alone(d, page, |p| {
            let list = st::array(d, p, "Annots").cloned().unwrap_or_default();
            let chosen = |o: &Object| o.as_reference().is_ok_and(|r| ids.contains(&r));
            if a.content.is_none() {
                p.set("Annots", list.into_iter().filter(|o| chosen(o) == a.only).collect::<Vec<_>>());
                if a.only {
                    p.remove(b"Contents");
                    p.remove(b"Resources");
                }
            } else if a.only {
                p.remove(b"Annots");
            }
        })?;
        Ok((bytes, st::geometry(d, page)))
    })?;

    if let Some(id) = &a.content {
        let mut w = WorkingDoc::open(bytes, None)?;
        let area = content::list(w.doc()?, 0)?.into_iter().find(|o| &o.id == id).map(|o| o.rect).ok_or_else(gone)?;
        let with = a.only.then(|| w.display_bytes());
        w.edit("Lift", |tx| content::delete(tx, 0, std::slice::from_ref(id)))?;
        let (o, scale) = options(&a, &geometry, area);
        let draw = |bytes| app.engine.open(bytes, None)?.render(0, &o);
        let mut picture = draw(w.display_bytes())?;
        if let Some(with) = with {
            difference(&draw(with)?, &mut picture);
        }
        return Ok(pack(&picture, &o, scale));
    }

    let boxes = |d: &feiye_doc::lopdf::Document| {
        ids.iter().filter_map(|id| st::rect(d, d.get_dictionary(*id).ok()?, "Rect")).reduce(|a, b| a.union(&b)).ok_or_else(gone)
    };
    let (bytes, area) = match a.patch.as_ref().filter(|_| a.only) {
        Some(patch) => {
            let mut w = WorkingDoc::open(bytes, None)?;
            w.edit("Lift", |tx| annot::update(tx, &a.ids, patch))?;
            let area = boxes(w.doc()?)?;
            (w.display_bytes(), area)
        }
        None => (Arc::new(bytes), s.read(boxes)?),
    };
    let (mut o, scale) = options(&a, &geometry, area);
    o.transparent = a.only;
    Ok(pack(&app.engine.open(bytes, None)?.render(0, &o)?, &o, scale))
}

fn gone() -> Error {
    Error::NotFound("This item is no longer there.".into())
}
fn object(id: &str) -> Result<ObjectId> {
    let (n, g) = id.split_once(' ').ok_or_else(gone)?;
    Ok((n.parse().map_err(|_| gone())?, g.parse().map_err(|_| gone())?))
}

/// The part of the page the area covers.
fn options(a: &Lift, geometry: &PageGeometry, area: Rect) -> (RenderOptions, f64) {
    let crop = geometry.crop;
    let area = area.intersect(&crop).unwrap_or(Rect::new(crop.x0, crop.y0, crop.x0 + 1.0, crop.y0 + 1.0));
    let asked = a.scale.clamp(0.01, 64.0);
    let scale = asked * (MOST / (area.width() * area.height() * asked * asked).max(1.0)).sqrt().min(1.0);
    let (w, h) = (crop.width(), crop.height());
    let place = |[x, y]: [f64; 2]| {
        let (x, y) = (x - crop.x0, crop.y1 - y);
        match (geometry.rotate / 90 + i32::from(a.turns)).rem_euclid(4) {
            0 => [x, y],
            1 => [h - y, x],
            2 => [w - x, h - y],
            _ => [y, w - x],
        }
    };
    let (p, q) = (place([area.x0, area.y0]), place([area.x1, area.y1]));
    let low = |i: usize| (p[i].min(q[i]) * scale - EDGE).floor();
    let size = |i: usize| ((p[i].max(q[i]) * scale + EDGE).ceil() - low(i)).max(1.0) as u32;
    let tile = Tile { x: low(0) as i32, y: low(1) as i32, width: size(0), height: size(1) };
    (RenderOptions { scale, quarter_turns: a.turns, tile: Some(tile), ..Default::default() }, scale)
}

/// Turns `base` into what has to be laid over it to give `with`.
fn difference(with: &Bitmap, base: &mut Bitmap) {
    for (w, b) in with.data.chunks_exact(4).zip(base.data.chunks_exact_mut(4)) {
        let part = |i: usize| {
            let (w, b) = (f32::from(w[i]), f32::from(b[i]));
            if w < b { (b - w) / b } else if w > b { (w - b) / (255.0 - b) } else { 0.0 }
        };
        let alpha = part(0).max(part(1)).max(part(2));
        for i in 0..3 {
            let (w, o) = (f32::from(w[i]), f32::from(b[i]));
            b[i] = if alpha > 0.0 { ((w - o * (1.0 - alpha)) / alpha).round().clamp(0.0, 255.0) as u8 } else { 0 };
        }
        b[3] = (alpha * 255.0).round() as u8;
    }
}

fn pack(b: &Bitmap, o: &RenderOptions, scale: f64) -> Vec<u8> {
    let (x, y) = o.tile.map_or((0, 0), |t| (t.x, t.y));
    let mut out = Vec::with_capacity(20 + b.data.len());
    out.extend((scale as f32).to_le_bytes());
    out.extend(x.to_le_bytes());
    out.extend(y.to_le_bytes());
    out.extend(b.width.to_le_bytes());
    out.extend(b.height.to_le_bytes());
    out.extend_from_slice(&b.data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_laid_over_gives_the_picture_back() {
        let px = |v: [u8; 8]| Bitmap { width: 2, height: 1, data: v.to_vec() };
        let with = px([200, 40, 90, 255, 255, 255, 255, 255]);
        let base = px([255, 255, 120, 255, 255, 255, 255, 255]);
        let mut over = px([255, 255, 120, 255, 255, 255, 255, 255]);
        difference(&with, &mut over);
        assert_eq!(over.data[7], 0, "nothing where nothing changed");
        let a = f32::from(over.data[3]) / 255.0;
        for i in 0..3 {
            let seen = f32::from(over.data[i]) * a + f32::from(base.data[i]) * (1.0 - a);
            assert!((seen - f32::from(with.data[i])).abs() < 2.0);
        }
    }
}