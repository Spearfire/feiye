use crate::apply::Regions;
use core_engine::Result;
use render_engine::Engine;
use std::sync::Arc;

pub fn none(bytes: &Arc<Vec<u8>>, engine: &Arc<Engine>, regions: &Regions) -> Result<bool> {
    let view = engine.open(bytes.clone(), None)?;
    for (page, areas) in regions {
        let text = view.text(*page)?;
        for (c, b) in text.chars.iter().zip(&text.boxes) {
            let [x0, y0, x1, y1] = b.map(f64::from);
            if c.is_whitespace() || x1 <= x0 || y1 <= y0 {
                continue;
            }
            let center = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
            if areas.iter().any(|r| r.inflate(-0.12 * (y1 - y0)).contains(center) && r.width() > 0.5) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
