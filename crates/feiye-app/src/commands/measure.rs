//! Measuring while drawing. See docs/COMMANDS.md.

use crate::Registry;
use feiye_annot::Measure;
use feiye_core::{Point, Result};
use feiye_doc::structure as st;
use feiye_measure::{Drawing, Quantity, Scale};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
struct Label {
    kind: Quantity,
    points: Vec<Point>,
    measure: Measure,
    /// Points per unit of the page, from `page.geometry`.
    unit: f64,
}
#[derive(Deserialize)]
struct Near {
    doc: u32,
    page: usize,
    at: Point,
    reach: f64,
}

pub fn register(r: &mut Registry) {
    r.json("measure.label", |_, a: Label| {
        let m = &a.measure;
        let scale = Scale { factor: m.scale * a.unit, unit: &m.unit, decimals: m.precision };
        Ok(feiye_measure::label(a.kind, &a.points, scale))
    });
    // The pointer stays on one page for a while, and reading a large drawing takes a moment.
    let last: parking_lot::Mutex<Option<((u32, u64, usize), Arc<Drawing>)>> = Default::default();
    r.json("measure.snap", move |app, a: Near| {
        let s = app.session(a.doc)?;
        let mut last = last.lock();
        let drawing = s.work(|w| -> Result<_> {
            let key = (a.doc, w.state().version, a.page);
            if let Some((_, d)) = last.as_ref().filter(|(k, _)| *k == key) {
                return Ok(d.clone());
            }
            let doc = w.doc()?;
            // What cannot be read has nothing to offer.
            let d = Arc::new(feiye_convert::outline(doc, st::page(doc, a.page)?).unwrap_or_default());
            *last = Some((key, d.clone()));
            Ok(d)
        })?;
        Ok(drawing.near(a.at, a.reach))
    });
}
