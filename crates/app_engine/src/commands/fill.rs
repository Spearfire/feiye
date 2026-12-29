use crate::{App, Registry};
use accuracy_engine::Picture;
use content_engine::Font;
use core_engine::{Point, Rect, Result};
use document_engine::structure as st;
use render_engine::{RenderOptions, Tile};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Pixels per point: enough for hairlines, small enough to answer while clicking.
const SCALE: f64 = 4.0;
const AROUND: f64 = 60.0;

#[derive(Deserialize)]
struct Near {
    doc: u32,
    page: usize,
    at: Point,
    /// How far below the click a line to write on may be, in points.
    reach: f64,
    #[serde(default)]
    font: Font,
}
#[derive(Serialize)]
struct Place {
    /// The inside of the printed box around the point.
    inside: Option<Rect>,
    /// The upper edge of the printed line below it, without height.
    line: Option<Rect>,
    /// How tall capital letters are, as a part of the font size.
    capitals: f64,
}
#[derive(Deserialize)]
struct Style {
    name: String,
    bold: bool,
    italic: bool,
}

pub fn register(r: &mut Registry) {
    r.json("fill.place", place);
    r.json("font.list", |_, _: serde_json::Value| Ok(content_engine::typefaces()));
    r.binary("font.file", |_, a: Style| {
        let file = content_engine::typefaces().into_iter().find(|t| t.bundled && t.name == a.name).and_then(|t| t.file(a.italic, a.bold));
        Ok(std::fs::read(file.ok_or_else(|| core_engine::Error::NotFound("That font does not come with Feiye.".into()))?)?)
    });
}

fn place(app: &Arc<App>, a: Near) -> Result<Place> {
    let s = app.session(a.doc)?;
    let g = s.read(|d| Ok(st::geometry(d, st::page(d, a.page)?)))?;
    let [x, y] = g.to_display().apply(a.at);
    let down = g.height - y;
    // A page is drawn on whole pixels, which stretches it a little.
    let (wide, high) = ((g.width * SCALE).round(), (g.height * SCALE).round());
    let (sx, sy) = (wide / g.width, high / g.height);
    let top = ((down - AROUND) * sy).round().max(0.0);
    let bottom = ((down + AROUND) * sy).round().min(high);
    let tile = Tile { x: 0, y: top as i32, width: wide as u32, height: (bottom - top).max(1.0) as u32 };
    let o = RenderOptions { scale: SCALE / g.unit, tile: Some(tile), annotations: false, grayscale: true, ..Default::default() };
    let drawn = s.view().render(a.page, &o)?;
    let gray: Vec<u8> = drawn.data.chunks_exact(4).map(|p| p[1]).collect();
    let picture = Picture { width: drawn.width as usize, height: drawn.height as usize, gray: &gray, scale: SCALE };
    let (px, py) = (x * sx, down * sy - top);
    let user = |r: Rect| {
        let flat = |v: f64| g.height - (v + top) / sy;
        g.from_display().apply_rect(&Rect::new(r.x0 / sx, flat(r.y1), r.x1 / sx, flat(r.y0)))
    };
    let inside = picture.box_around(px, py).map(user);
    let line = if inside.is_none() { picture.rule_below(px, py, a.reach) } else { None };
    Ok(Place { inside, line: line.map(|l| user(Rect::new(l.x0, l.y, l.x1, l.y))), capitals: a.font.ascent() })
}
