use super::document::Doc;
use crate::{App, Permission, Registry};
use serde::{Deserialize, Serialize};
use core_engine::{PageGeometry, Result};
use atlas_engine::structure as st;
use platform_engine::guard::{copy_quietly, Copied};
use apollo_engine::{RenderOptions, SearchHit, SearchQuery, Tile};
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
    scale: f64,
    #[serde(default)]
    turns: u8,
    tile: Option<[i32; 4]>,
    #[serde(default = "yes")]
    annotations: bool,
    #[serde(default)]
    grayscale: bool,
    #[serde(default)]
    packed: bool,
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
    boxes: Vec<f32>,
}
#[derive(Deserialize)]
struct TextArg {
    text: String,
}
#[derive(Deserialize)]
struct RangeArg {
    doc: u32,
    ranges: Vec<(usize, usize, usize)>,
}

pub fn register(r: &mut Registry) {
    r.json("page.sizes", |app, a: Doc| Ok(app.session(a.doc)?.view().page_sizes()));
    r.json("page.geometry", |app, a: Doc| {
        app.session(a.doc)?.read(|d| Ok(st::pages(d).into_iter().map(|p| st::geometry(d, p)).collect::<Vec<PageGeometry>>()))
    });
    r.binary("page.render", render);
    r.json("page.copy_quietly", |app, a: RenderArg| {
        let b = app.session(a.doc)?.view().render(a.page, &options(&a))?;
        copy_quietly(Copied::Picture { width: b.width, height: b.height, bgra: &b.data })
    });
    r.json("text.copy_quietly", |_, a: TextArg| copy_quietly(Copied::Text(&a.text)));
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
    r.json("search.pages", |app, a: SearchArg| -> Result<Vec<SearchHit>> {
        app.session(a.doc)?.view().search(&a.query, a.from..a.to, a.limit)
    });
}

fn options(a: &RenderArg) -> RenderOptions {
    RenderOptions {
        scale: a.scale.clamp(0.01, 64.0),
        quarter_turns: a.turns,
        tile: a.tile.map(|[x, y, w, h]| Tile { x, y, width: w.max(0) as u32, height: h.max(0) as u32 }),
        annotations: a.annotations,
        grayscale: a.grayscale,
        ..Default::default()
    }
}
fn render(app: &Arc<App>, a: RenderArg) -> Result<Vec<u8>> {
    let view = app.session(a.doc)?.view();
    let o = options(&a);
    if a.packed { view.render_packed(a.page, &o) } else { view.render_block(a.page, &o) }
}
