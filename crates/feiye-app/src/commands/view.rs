//! Rendering, text, search and links.

use super::document::Doc;
use crate::{App, Permission, Registry};
use serde::{Deserialize, Serialize};
use feiye_core::{PageGeometry, Rect, Result};
use feiye_doc::structure as st;
use feiye_render::{RenderOptions, SearchHit, SearchQuery, Tile};
use std::sync::Arc;

#[derive(Deserialize)]
struct PageArg {
    doc: u32,
    page: usize,
}
#[derive(Deserialize)]
struct RenderArg {
    doc: u32,
    page: usize,
    /// Device pixels per point.
    scale: f64,
    #[serde(default)]
    turns: u8,
    /// `[x, y, width, height]` in output pixels.
    tile: Option<[i32; 4]>,
    #[serde(default = "yes")]
    annotations: bool,
    #[serde(default)]
    grayscale: bool,
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
struct SearchArg {
    doc: u32,
    query: SearchQuery,
    from: usize,
    to: usize,
    #[serde(default = "limit")]
    limit: usize,
}
fn limit() -> usize {
    2000
}
#[derive(Serialize)]
struct Text {
    text: Vec<char>,
    /// Flat `[x0, y0, x1, y1]` per character.
    boxes: Vec<f32>,
}
#[derive(Deserialize)]
struct RangeArg {
    doc: u32,
    /// `[page, start, end]`
    ranges: Vec<(usize, usize, usize)>,
}

pub fn register(r: &mut Registry) {
    // Displayed sizes; instant even for huge files.
    r.json("page.sizes", |app, a: Doc| Ok(app.session(a.doc)?.view().page_sizes()));
    // Exact boxes and rotation; parses the document structure.
    r.json("page.geometry", |app, a: Doc| {
        app.session(a.doc)?.read(|d| Ok(st::pages(d).into_iter().map(|p| st::geometry(d, p)).collect::<Vec<PageGeometry>>()))
    });
    r.binary("page.render", render);
    r.json("page.text", |app, a: PageArg| {
        let t = app.session(a.doc)?.view().text(a.page)?;
        Ok(Text { text: t.chars.clone(), boxes: t.boxes.iter().flatten().copied().collect() })
    });
    r.json("page.web_links", |app, a: PageArg| app.session(a.doc)?.view().web_links(a.page));
    r.json("text.copy", |app, a: RangeArg| {
        let s = app.session(a.doc)?;
        s.require(Permission::Copy)?;
        let v = s.view();
        let parts: Result<Vec<String>> = a.ranges.iter().map(|&(p, from, to)| Ok(v.text(p)?.range_string(from, to))).collect();
        Ok(parts?.join("\n"))
    });
    r.json("text.rects", |app, a: RangeArg| {
        let v = app.session(a.doc)?.view();
        a.ranges.iter().map(|&(p, from, to)| Ok(v.text(p)?.range_rects(from, to))).collect::<Result<Vec<Vec<Rect>>>>()
    });
    r.json("search.pages", |app, a: SearchArg| -> Result<Vec<SearchHit>> {
        app.session(a.doc)?.view().search(&a.query, a.from..a.to, a.limit)
    });
}

/// Little-endian `u32 width, u32 height`, then RGBA rows.
fn render(app: &Arc<App>, a: RenderArg) -> Result<Vec<u8>> {
    let view = app.session(a.doc)?.view();
    let bmp = view.render(
        a.page,
        &RenderOptions {
            scale: a.scale.clamp(0.01, 64.0),
            quarter_turns: a.turns,
            tile: a.tile.map(|[x, y, w, h]| Tile { x, y, width: w.max(0) as u32, height: h.max(0) as u32 }),
            annotations: a.annotations,
            grayscale: a.grayscale,
            ..Default::default()
        },
    )?;
    let mut out = Vec::with_capacity(bmp.data.len() + 8);
    out.extend_from_slice(&bmp.width.to_le_bytes());
    out.extend_from_slice(&bmp.height.to_le_bytes());
    out.extend_from_slice(&bmp.data);
    Ok(out)
}
