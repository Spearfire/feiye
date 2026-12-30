use crate::Registry;
use siren_engine::Measure;
use core_engine::{Point, Result};
use atlas_engine::structure as st;
use argus_engine::{Drawing, Quantity, Scale};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
struct Label {
    kind: Quantity,
    points: Vec<Point>,
    measure: Measure,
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
        Ok(argus_engine::label(a.kind, &a.points, scale))
    });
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
            let d = Arc::new(mercury_engine::outline(doc, st::page(doc, a.page)?).unwrap_or_default());
            *last = Some((key, d.clone()));
            Ok(d)
        })?;
        Ok(drawing.near(a.at, a.reach))
    });
}
