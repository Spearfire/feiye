//! From positioned characters to paragraphs, headings, tables and pictures in reading order.
//!
//! PDFs do not say where a paragraph ends, so everything here is inference:
//! characters -> pieces (text without wide gaps) -> columns -> lines -> blocks.

use crate::doc_model::{push, Align, Block, Family, Model, Page, Paragraph, Piece, Span, Style};
use crate::interpret::{self, Context, Visitor};
use crate::encode::{self, Header, Pixels};
use crate::{drawings, parallel, picture};
use crate::Progress;
use lopdf::{Document, ObjectId, Stream};
use feiye_core::{Color, PageGeometry, Rect, Result};
use feiye_doc::structure as st;
use feiye_render::{Engine, RenderDoc, RenderOptions, TextRun, Tile};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// Pictures that have to be redrawn are limited to this many pixels each.
const PICTURE_PIXELS: f64 = 12_000_000.0;
/// Sharp in print, and small because drawings compress well.
const DRAWING_DPI: f64 = 220.0;
/// PDFium's mark for a hyphen that only exists because a word was broken.
const SOFT_HYPHEN: char = '\u{2}';

enum Item {
    Text(Piece),
    Picture { index: usize, rect: Rect },
}

impl Item {
    fn rect(&self) -> &Rect {
        match self {
            Item::Text(p) => &p.rect,
            Item::Picture { rect, .. } => rect,
        }
    }
}

pub struct Line {
    pub pieces: Vec<Piece>,
    pub rect: Rect,
    pub baseline: f64,
    pub size: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pictures {
    None,
    /// Only where they are; the model holds no picture data.
    Places,
    Full,
}

/// Builds the document model of the chosen pages.
pub fn build(
    engine: &Arc<Engine>,
    view: &RenderDoc,
    doc: &Document,
    pages: &[usize],
    pictures: Pictures,
    progress: Progress,
) -> Result<Model> {
    let ids = st::pages(doc);
    let mut model = Model::default();
    let mut known = HashMap::new();
    let mut raw: Vec<(PageGeometry, Vec<Item>, Vec<Piece>)> = vec![];
    let read = |n: usize| {
        let id = ids.get(pages[n]).copied();
        let g = id.map_or_else(|| PageGeometry::new(Rect::new(0.0, 0.0, 612.0, 792.0), 0), |id| st::geometry(doc, id));
        let parts: (Vec<Piece>, Vec<Piece>) =
            pieces(view, doc, pages[n], id, &g, Detail::Flow)?.into_iter().partition(|p| p.angle.abs() < 5.0);
        Ok((id, g, parts))
    };
    progress(0, pages.len())?;
    parallel::ordered(pages.len(), parallel::cores(), read, |n, (id, g, (mut flat, mut turned))| {
        let p = pages[n];
        let mut found = vec![];
        if let (true, Some(id)) = (pictures != Pictures::None, id) {
            let full = pictures == Pictures::Full;
            found = place_pictures(engine, doc, id, &g, !flat.is_empty(), &mut known, full.then_some(&mut model.pictures));
            for area in drawings::find(doc, id, &g, &flat.iter().chain(&turned).collect::<Vec<_>>()) {
                if full {
                    let Ok(picture) = snapshot(view, p, &area, g.height) else { continue };
                    model.pictures.push(picture);
                }
                // Labels and photographs inside are part of the picture now.
                let outside = |r: &Rect| !area.contains([(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0]);
                flat.retain(|p| outside(&p.rect));
                turned.retain(|p| outside(&p.rect));
                found.retain(|i| outside(i.rect()));
                found.push(Item::Picture { index: model.pictures.len().saturating_sub(1), rect: area });
            }
        }
        let mut items: Vec<Item> = flat.into_iter().map(Item::Text).collect();
        items.extend(found);
        raw.push((g, items, turned));
        progress(n, pages.len())
    })?;
    model.body_size = body_size(&raw);
    let raw: Vec<_> = raw.into_iter().map(|(g, items, turned)| (g, Mutex::new(Some(items)), turned)).collect();
    let mut ordered_blocks = Vec::with_capacity(raw.len());
    let arrange = |n: usize| {
        let items = raw[n].1.lock().ok().and_then(|mut i| i.take()).unwrap_or_default();
        Ok(reading_order(items, 0).into_iter().flat_map(region_blocks).collect::<Vec<Block>>())
    };
    parallel::ordered(raw.len(), parallel::cores(), arrange, |_, b| {
        ordered_blocks.push(b);
        Ok(())
    })?;
    for ((g, _, turned), mut blocks) in raw.into_iter().zip(ordered_blocks) {
        blocks.extend(turned.into_iter().map(|p| Block::Paragraph(Paragraph { rects: vec![p.rect], spans: p.spans, ..Default::default() })));
        model.pages.push(Page { width: g.width, height: g.height, blocks });
    }
    // Photographs that became part of a drawing are not needed on their own.
    let mut pictures: Vec<_> = std::mem::take(&mut model.pictures).into_iter().map(Some).collect();
    let mut moved = HashMap::new();
    for b in model.pages.iter_mut().flat_map(|p| &mut p.blocks) {
        let Block::Picture { index, .. } = b else { continue };
        if let Some(p) = pictures.get_mut(*index).and_then(Option::take) {
            moved.insert(*index, model.pictures.len());
            model.pictures.push(p);
        }
        *index = moved.get(index).copied().unwrap_or(*index);
    }
    mark_headings(&mut model);
    progress(pages.len(), pages.len())?;
    Ok(model)
}

// ---- characters to pieces -------------------------------------------------

struct Link {
    rect: Rect,
    url: String,
}

fn links(doc: &Document, page: Option<ObjectId>) -> Vec<Link> {
    let Some(d) = page.and_then(|id| doc.get_dictionary(id).ok()) else { return vec![] };
    st::array(doc, d, "Annots")
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let a = st::as_dict(st::resolve(doc, a))?;
            if st::name(doc, a, "Subtype")? != "Link" {
                return None;
            }
            let url = st::text(doc, st::dict(doc, a, "A")?, "URI")?;
            let safe = ["http://", "https://", "mailto:"].iter().any(|p| url.to_ascii_lowercase().starts_with(p));
            safe.then_some(Link { rect: st::rect(doc, a, "Rect")?, url })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// For flowing documents: styles are simplified and may change within a piece.
    Flow,
    /// For exact placement: one style per piece, colours and sizes as they are.
    Exact,
}

fn family(r: &TextRun) -> Family {
    if r.fixed_pitch {
        return Family::Mono;
    }
    if r.serif {
        return Family::Serif;
    }
    match feiye_content::Font::from_name(&r.font).family {
        feiye_content::Family::Serif => Family::Serif,
        feiye_content::Family::Mono => Family::Mono,
        feiye_content::Family::Sans => Family::Sans,
    }
}

/// Text of a page in the engine's order, split at wide gaps and line ends.
pub fn pieces(
    view: &RenderDoc,
    doc: &Document,
    page: usize,
    id: Option<ObjectId>,
    g: &PageGeometry,
    detail: Detail,
) -> Result<Vec<Piece>> {
    let exact = detail == Detail::Exact;
    let text = view.text(page)?;
    let runs = view.text_runs(page)?;
    let links = links(doc, id);
    let to_display = g.to_display();
    let families: Vec<Family> = runs.iter().map(family).collect();
    let run_chars: Vec<Vec<char>> = runs.iter().map(|r| r.text.chars().collect()).collect();
    let (mut run, mut at) = (0, 0);
    let mut out: Vec<Piece> = vec![];
    let mut fresh = true;
    // Bounds of the last visible character on the displayed page.
    let mut last = Rect::default();
    for (i, &c) in text.chars.iter().enumerate() {
        if matches!(c, '\r' | '\n') {
            fresh = true;
            continue;
        }
        if c == '\0' {
            continue;
        }
        let shown = if c == SOFT_HYPHEN { '-' } else { c };
        while run < runs.len() && at >= run_chars[run].len() {
            (run, at) = (run + 1, 0);
        }
        let b = Rect::from(text.boxes[i].map(f64::from));
        if run < runs.len() && run_chars[run][at] == shown {
            at += 1;
        } else if b.is_empty() {
            continue;
        }
        let Some(r) = runs.get(run).or(runs.last()) else { break };
        if b.is_empty() {
            if let (false, Some(p)) = (fresh, out.last_mut()) {
                if let Some(s) = p.spans.last_mut() {
                    s.text.push(shown);
                }
            }
            continue;
        }
        let center = [(b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0];
        let link = links.iter().find(|l| l.rect.contains(center)).map(|l| l.url.clone());
        let family = families[run.min(runs.len() - 1)];
        let style = Style {
            size: if exact { r.size } else { (r.size * 2.0).round() / 2.0 },
            bold: r.bold,
            italic: r.italic,
            family,
            // White text sat on a dark shape that the export does not carry over.
            color: if !exact && r.color.r.min(r.color.g).min(r.color.b) > 225 { Color::BLACK } else { r.color },
            link,
        };
        let rect = to_display.apply_rect(&b);
        let origin = to_display.apply(r.origin);
        let baseline = origin[1];
        let angle = (r.angle - g.rotate as f64 + 540.0).rem_euclid(360.0) - 180.0;
        let joins = !fresh
            && !(exact && out.last().is_some_and(|p| p.spans[0].style != style))
            && out.last().is_some_and(|p| {
                let gap = (rect.x0 - last.x1).max(last.x0 - rect.x1);
                let same_angle = (p.angle - angle).abs() < 2.0;
                same_angle
                    && (angle.abs() >= 5.0
                        || (gap <= p.size.max(r.size) && (p.baseline - baseline).abs() < 0.6 * p.size))
            });
        if joins {
            let p = out.last_mut().unwrap();
            // Bullets are often smaller than the text they stand before.
            if p.size != r.size && is_marker(&p.text()) {
                p.size = r.size;
            }
            push(&mut p.spans, &shown.to_string(), &style);
            p.rect = p.rect.union(&rect);
            p.hyphen = c == SOFT_HYPHEN;
        } else if !shown.is_whitespace() {
            let spans = vec![Span { text: shown.to_string(), style }];
            // The engine reports the origin of the run; a level piece may start further along it.
            let origin = if angle.abs() < 5.0 { [rect.x0, baseline] } else { origin };
            out.push(Piece { spans, rect, baseline, origin, size: r.size, angle, hyphen: false });
        } else {
            continue;
        }
        last = rect;
        fresh = false;
    }
    for p in &mut out {
        trim_end(&mut p.spans);
    }
    out.retain(|p| !p.spans.is_empty());
    Ok(out)
}

fn trim_end(spans: &mut Vec<Span>) {
    while let Some(s) = spans.last_mut() {
        s.text.truncate(s.text.trim_end().len());
        if !s.text.is_empty() {
            return;
        }
        spans.pop();
    }
}

// ---- pictures -------------------------------------------------------------

/// Part of a displayed page as a picture.
fn snapshot(view: &RenderDoc, page: usize, area: &Rect, height: f64) -> Result<picture::Picture> {
    let scale = (PICTURE_PIXELS / (area.width() * area.height()).max(1.0)).sqrt().min(DRAWING_DPI / 72.0);
    let px = |v: f64| (v * scale).round();
    let tile = Tile {
        x: px(area.x0) as i32,
        y: px(height - area.y1) as i32,
        width: px(area.width()).max(1.0) as u32,
        height: px(area.height()).max(1.0) as u32,
    };
    let o = RenderOptions { scale, tile: Some(tile), annotations: false, ..Default::default() };
    let b = view.render(page, &o)?;
    let header = Header { width: b.width, height: b.height, pixels: Pixels::Rgb, dpi: scale * 72.0 };
    let mut data = vec![];
    encode::png(&mut data, &header, Box::new(std::iter::once(Ok(encode::rgba_to_rgb(b.data)))))?;
    Ok(picture::Picture { ext: "png", width: header.width, height: header.height, data })
}

struct Placed {
    to_display: feiye_core::Matrix,
    page: Rect,
    has_text: bool,
    found: Vec<(Option<ObjectId>, Option<Stream>, Rect)>,
}

impl Visitor for Placed {
    fn image(&mut self, c: &Context, id: Option<ObjectId>, image: &Stream) {
        let unit = Rect::new(0.0, 0.0, 1.0, 1.0);
        let r = c.state.ctm.then(&self.to_display).apply_rect(&unit);
        let Some(seen) = r.intersect(&self.page) else { return };
        let (w, h) = picture::size(c.doc, image);
        // Rules, bullets and single-pixel fills are decoration.
        if w.min(h) < 8 || seen.width().min(seen.height()) < 8.0 {
            return;
        }
        // Behind text, a page-sized picture is the scan the text was read from.
        let covers = seen.width() * seen.height() > 0.85 * self.page.width() * self.page.height();
        if covers && self.has_text {
            return;
        }
        self.found.push((id, id.is_none().then(|| image.clone()), seen));
    }
}

fn place_pictures(
    engine: &Arc<Engine>,
    doc: &Document,
    page: ObjectId,
    g: &PageGeometry,
    has_text: bool,
    known: &mut HashMap<ObjectId, Option<usize>>,
    pictures: Option<&mut Vec<picture::Picture>>,
) -> Vec<Item> {
    let mut v =
        Placed { to_display: g.to_display(), page: Rect::new(0.0, 0.0, g.width, g.height), has_text, found: vec![] };
    // Whatever was found before an error is still worth keeping.
    let _ = interpret::page(doc, page, &mut v);
    let Some(pictures) = pictures else {
        return v.found.into_iter().map(|(_, _, rect)| Item::Picture { index: 0, rect }).collect();
    };
    let mut load = |image: &Stream| {
        let p = picture::extract(engine, doc, image, PICTURE_PIXELS, Color::BLACK).ok()?;
        pictures.push(p);
        Some(pictures.len() - 1)
    };
    v.found
        .into_iter()
        .filter_map(|(id, inline, rect)| {
            let index = match (id, inline) {
                (Some(id), _) => match known.get(&id) {
                    Some(i) => *i,
                    None => {
                        let i = doc.get_object(id).ok().and_then(|o| o.as_stream().ok()).and_then(&mut load);
                        known.insert(id, i);
                        i
                    }
                },
                (None, Some(s)) => load(&s),
                _ => None,
            }?;
            Some(Item::Picture { index, rect })
        })
        .collect()
}

// ---- columns --------------------------------------------------------------

/// Splits items into regions that are read one after another. Text next to other text stays
/// in one region unless both sides look like columns of prose; otherwise it is a table.
fn reading_order(items: Vec<Item>, depth: usize) -> Vec<Vec<Item>> {
    if items.is_empty() {
        return vec![];
    }
    let Some((top, bottom, gutter)) = (if depth < 8 { find_columns(&items) } else { None }) else {
        return vec![items];
    };
    let mut parts: [Vec<Item>; 4] = Default::default();
    for item in items {
        let r = item.rect();
        let (x, y) = ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
        let i = if y > top {
            0
        } else if y < bottom {
            3
        } else if x < gutter {
            1
        } else {
            2
        };
        parts[i].push(item);
    }
    parts.into_iter().flat_map(|p| reading_order(p, depth + 1)).collect()
}

/// The tallest horizontal slice of the page that has a gutter: `(top, bottom, x)`.
fn find_columns(items: &[Item]) -> Option<(f64, f64, f64)> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| items[b].rect().y1.total_cmp(&items[a].rect().y1));
    // Bands of items that overlap vertically.
    let mut bands: Vec<(f64, f64, Vec<usize>)> = vec![];
    for i in order {
        let r = items[i].rect();
        // Line boxes of adjacent lines often touch; shrink them so they still separate.
        let (y0, y1) = (r.y0 + r.height() * 0.2, r.y1 - r.height() * 0.2);
        match bands.last_mut() {
            Some(b) if y1 > b.1 => {
                b.1 = b.1.min(y0);
                b.2.push(i);
            }
            _ => bands.push((y1, y0, vec![i])),
        }
    }
    let n = bands.len();
    // Two or more bands of short pieces side by side are table rows, never part of columns.
    let short_row = |b: &(f64, f64, Vec<usize>)| {
        let mut texts = 0;
        b.2.iter().all(|&i| match &items[i] {
            Item::Text(p) => {
                texts += 1;
                p.text().chars().count() < 30
            }
            Item::Picture { .. } => false,
        }) && texts >= 2
    };
    let short: Vec<bool> = bands.iter().map(short_row).collect();
    let row = |i: usize| short[i] && ((i > 0 && short[i - 1]) || (i + 1 < n && short[i + 1]));
    // rows_before[i]: number of table rows above band i.
    let rows_before: Vec<usize> = (0..=n).map(|i| (0..i).filter(|&k| row(k)).count()).collect();
    let mut budget = 4000;
    for len in (1..=n).rev() {
        for from in 0..=n - len {
            if rows_before[from] != rows_before[from + len] {
                continue;
            }
            budget -= 1;
            if budget == 0 {
                return None;
            }
            let slice = &bands[from..from + len];
            let set: Vec<&Item> = slice.iter().flat_map(|b| &b.2).map(|&i| &items[i]).collect();
            if let Some(x) = gutter(&set) {
                return Some((slice[0].0 + 0.01, slice[len - 1].1 - 0.01, x));
            }
        }
    }
    None
}

fn gutter(set: &[&Item]) -> Option<f64> {
    if set.len() < 6 {
        return None;
    }
    let mut spans: Vec<(f64, f64)> = set.iter().map(|i| (i.rect().x0, i.rect().x1)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut clusters: Vec<(f64, f64)> = vec![];
    for s in spans {
        match clusters.last_mut() {
            Some(c) if s.0 <= c.1 => c.1 = c.1.max(s.1),
            _ => clusters.push(s),
        }
    }
    let size = median(set.iter().filter_map(|i| if let Item::Text(p) = i { Some(p.size) } else { None }))?;
    let mut best: Option<(f64, f64)> = None;
    for w in clusters.windows(2) {
        let (gap, x) = (w[1].0 - w[0].1, (w[0].1 + w[1].0) / 2.0);
        if gap < (0.7 * size).max(6.0) || best.is_some_and(|b| b.0 >= gap) {
            continue;
        }
        let (left, right): (Vec<&Item>, Vec<&Item>) = set.iter().copied().partition(|i| i.rect().x1 < x);
        if is_prose(&left, &clusters) && is_prose(&right, &clusters) {
            best = Some((gap, x));
        }
    }
    best.map(|b| b.1)
}

/// Lines of running text mostly fill their column; table cells mostly do not.
fn is_prose(side: &[&Item], clusters: &[(f64, f64)]) -> bool {
    let lines: Vec<&Piece> = side.iter().filter_map(|i| if let Item::Text(p) = i { Some(p) } else { None }).collect();
    if lines.len() < 3 {
        return false;
    }
    let full = lines
        .iter()
        .filter(|p| {
            let c = clusters.iter().find(|c| p.rect.x0 >= c.0 - 0.1 && p.rect.x1 <= c.1 + 0.1);
            c.is_some_and(|c| p.rect.width() >= 0.75 * (c.1 - c.0))
        })
        .count();
    let chars = median(lines.iter().map(|p| p.text().chars().count() as f64)).unwrap_or(0.0);
    chars >= 15.0 && full as f64 >= 0.4 * lines.len() as f64
}

pub fn median(v: impl Iterator<Item = f64>) -> Option<f64> {
    let mut v: Vec<f64> = v.collect();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied()
}

// ---- lines ----------------------------------------------------------------

pub fn lines(mut pieces: Vec<Piece>) -> Vec<Line> {
    pieces.sort_by(|a, b| b.baseline.total_cmp(&a.baseline));
    let mut out: Vec<Line> = vec![];
    for p in pieces {
        let home = out.iter_mut().rev().take(4).find(|l| {
            let near = (l.baseline - p.baseline).abs() < 0.35 * l.size.max(p.size);
            // Overprinted text must not be interleaved with what it covers.
            let clear = l.pieces.iter().all(|q| p.rect.x0.max(q.rect.x0) >= p.rect.x1.min(q.rect.x1) - 0.3 * p.size);
            near && clear
        });
        match home {
            Some(l) => {
                l.rect = l.rect.union(&p.rect);
                if p.size > l.size {
                    (l.size, l.baseline) = (p.size, p.baseline);
                }
                l.pieces.push(p);
            }
            None => out.push(Line { rect: p.rect, baseline: p.baseline, size: p.size, pieces: vec![p] }),
        }
    }
    for l in &mut out {
        l.pieces.sort_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
        // "1.      Text": a list marker belongs to its text, it is not a table column.
        if l.pieces.len() >= 2
            && l.pieces[1].rect.x0 - l.pieces[0].rect.x1 < 4.0 * l.size
            && is_marker(&l.pieces[0].text())
        {
            let marker = l.pieces.remove(0);
            let text = &mut l.pieces[0];
            let mut spans = marker.spans;
            push(&mut spans, " ", &text.spans[0].style.clone());
            text.spans.iter().for_each(|s| push(&mut spans, &s.text, &s.style));
            text.spans = spans;
            text.rect = text.rect.union(&marker.rect);
        }
    }
    out
}

const BULLETS: &str = "•◦▪▫‣●○■□–—*·\u{F0B7}\u{F0A7}";

fn is_marker(s: &str) -> bool {
    let s = s.trim();
    let n = s.chars().count();
    let core = s.trim_start_matches('(').trim_end_matches(['.', ')']);
    (n == 1 && s.chars().all(|c| BULLETS.contains(c) || c == '-'))
        || (n <= 5
            && core.len() < s.len()
            && !core.is_empty()
            && core.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
            && (core.len() <= 2 || core.chars().all(|c| c.is_ascii_digit() || "ivxIVX.".contains(c))))
}

fn starts_with_marker(l: &Line) -> bool {
    let t = l.pieces[0].text();
    let mut words = t.split_whitespace();
    words.next().is_some_and(is_marker) && words.next().is_some()
}

// ---- blocks ---------------------------------------------------------------

fn region_blocks(items: Vec<Item>) -> Vec<Block> {
    let (mut texts, mut pictures) = (vec![], vec![]);
    for i in items {
        match i {
            Item::Text(p) => texts.push(p),
            Item::Picture { index, rect } => pictures.push((index, rect)),
        }
    }
    pictures.sort_by(|a, b| b.1.y1.total_cmp(&a.1.y1));
    let lines = lines(texts);
    let tables = find_tables(&lines);
    let mut blocks: Vec<(f64, Block)> = vec![];
    let mut at = 0;
    for (from, to, columns) in tables {
        paragraphs(&lines[at..from], &pictures, &mut blocks);
        blocks.push((lines[from].rect.y1, table(&lines[from..to], &columns)));
        at = to;
    }
    paragraphs(&lines[at..], &pictures, &mut blocks);
    let mut out = vec![];
    let mut pictures = pictures.into_iter().peekable();
    for (y, b) in blocks {
        while let Some((index, r)) = pictures.next_if(|p| (p.1.y0 + p.1.y1) / 2.0 > y) {
            out.push(Block::Picture { index, width: r.width(), height: r.height(), rect: r });
        }
        out.push(b);
    }
    out.extend(pictures.map(|(index, r)| Block::Picture { index, width: r.width(), height: r.height(), rect: r }));
    out
}

type Columns = Vec<(f64, f64)>;

/// Runs of lines whose pieces fall into the same two or more columns: `(from, to, columns)`.
fn find_tables(lines: &[Line]) -> Vec<(usize, usize, Columns)> {
    let mut out = vec![];
    let mut i = 0;
    while i < lines.len() {
        if lines[i].pieces.len() < 2 {
            i += 1;
            continue;
        }
        let mut columns: Columns = lines[i].pieces.iter().map(|p| (p.rect.x0, p.rect.x1)).collect();
        // Lines after the last full row are not part of the table, nor are their columns.
        let mut settled = columns.clone();
        let (mut end, mut rows) = (i + 1, 1);
        let mut j = i + 1;
        while j < lines.len() {
            let (l, above) = (&lines[j], &lines[j - 1]);
            if above.baseline - l.baseline > 4.0 * l.size.max(above.size) {
                break;
            }
            let merged = merge_columns(&columns, l);
            // One piece continues a cell of the row above; a line across several columns ends the table.
            let fits = merged.len() >= 2 && l.pieces.len() <= merged.len() && merged.len() >= columns.len();
            if !fits || (l.pieces.len() == 1 && l.pieces[0].text().chars().count() > 60) {
                break;
            }
            columns = merged;
            j += 1;
            if l.pieces.len() >= 2 {
                rows += 1;
                end = j;
                settled = columns.clone();
            }
        }
        if rows >= 2 {
            out.push((i, end, settled));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

fn merge_columns(columns: &Columns, l: &Line) -> Columns {
    let mut all: Columns = columns.iter().copied().chain(l.pieces.iter().map(|p| (p.rect.x0, p.rect.x1))).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Columns = vec![];
    for c in all {
        match out.last_mut() {
            Some(o) if c.0 <= o.1 => o.1 = o.1.max(c.1),
            _ => out.push(c),
        }
    }
    out
}

fn table(lines: &[Line], columns: &Columns) -> Block {
    let mut rows: Vec<Vec<Vec<Span>>> = vec![];
    let mut places: Vec<Vec<Option<Rect>>> = vec![];
    for (n, l) in lines.iter().enumerate() {
        let continues = n > 0
            && l.pieces.len() < columns.len().min(2)
            && lines[n - 1].baseline - l.baseline < 1.5 * l.size
            && l.pieces[0].rect.x0 > columns[0].1;
        if !continues || rows.is_empty() {
            rows.push(vec![vec![]; columns.len()]);
            places.push(vec![None; columns.len()]);
        }
        let row = rows.last_mut().unwrap();
        for p in &l.pieces {
            let mid = (p.rect.x0 + p.rect.x1) / 2.0;
            let i = columns.iter().position(|c| mid <= c.1).unwrap_or(columns.len() - 1);
            if !row[i].is_empty() {
                push(&mut row[i], " ", &p.spans[0].style);
            }
            p.spans.iter().for_each(|s| push(&mut row[i], &s.text, &s.style));
            let place = &mut places.last_mut().unwrap()[i];
            *place = Some(place.map_or(p.rect, |r| r.union(&p.rect)));
        }
    }
    Block::Table(rows, places)
}

fn is_bold(l: &Line) -> bool {
    l.pieces.iter().flat_map(|p| &p.spans).all(|s| s.style.bold || s.text.trim().is_empty())
}

/// Groups lines into paragraphs. `blocks` receives each with the height it starts at.
fn paragraphs(lines: &[Line], pictures: &[(usize, Rect)], blocks: &mut Vec<(f64, Block)>) {
    if lines.is_empty() {
        return;
    }
    let bounds = lines.iter().skip(1).fold(lines[0].rect, |r, l| r.union(&l.rect));
    let same_size = |a: &Line, b: &Line| (a.size - b.size).abs() <= 0.08 * a.size.max(b.size);
    // Usual line distance, in multiples of the size, from lines that clearly follow each other.
    let pitch = median(
        lines
            .windows(2)
            .filter(|w| same_size(&w[0], &w[1]))
            .map(|w| (w[0].baseline - w[1].baseline) / w[0].size)
            .filter(|d| (0.8..2.2).contains(d)),
    )
    .unwrap_or(1.2);
    let mut start = 0;
    for i in 1..=lines.len() {
        if i < lines.len() && continues(lines, start, i, pitch, &same_size, pictures) {
            continue;
        }
        blocks.push((lines[start].rect.y1, Block::Paragraph(paragraph(&lines[start..i], &bounds))));
        start = i;
    }
}

/// Whether line `i` belongs to the paragraph that began at `start`.
fn continues(
    lines: &[Line],
    start: usize,
    i: usize,
    pitch: f64,
    same_size: &dyn Fn(&Line, &Line) -> bool,
    pictures: &[(usize, Rect)],
) -> bool {
    let (prev, l) = (&lines[i - 1], &lines[i]);
    let step = prev.baseline - l.baseline;
    if !same_size(prev, l)
        || step > (pitch * 1.25).max(1.05) * l.size
        || starts_with_marker(l)
        || is_bold(prev) != is_bold(l)
    {
        return false;
    }
    if pictures.iter().any(|p| p.1.y1 < prev.baseline + prev.size && p.1.y0 > l.baseline - l.size * 0.3) {
        return false;
    }
    let centred = |a: &Line, b: &Line| {
        ((a.rect.x0 + a.rect.x1) - (b.rect.x0 + b.rect.x1)).abs() < l.size && (a.rect.x0 - b.rect.x0).abs() > l.size
    };
    if centred(prev, l) {
        return true;
    }
    let first = &lines[start];
    let hanging = starts_with_marker(first);
    // Indented after a full line: a new paragraph in book style.
    let indent = l.rect.x0 - prev.rect.x0;
    if indent > 0.8 * l.size && !(hanging && i == start + 1) {
        return false;
    }
    // The first word would still have fitted above, so the break was deliberate. The right
    // edge comes from the neighbours set like this line, not from the whole page.
    let alike = |k: &usize| same_size(&lines[*k], l) && (lines[*k].rect.x0 - l.rect.x0).abs() < 3.0 * l.size;
    let before = (0..i).rev().take_while(alike).take(12);
    let after = (i..lines.len()).take_while(alike).take(12);
    let right = before.chain(after).map(|k| lines[k].rect.x1).fold(prev.rect.x1, f64::max);
    let text = l.pieces[0].text();
    let word = text.split_whitespace().next().unwrap_or("").chars().count() as f64;
    let per_char = l.pieces[0].rect.width() / text.chars().count().max(1) as f64;
    right - prev.rect.x1 <= (word + 2.0) * per_char
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// Adds the text of a following line, undoing hyphenation.
pub fn join_line(spans: &mut Vec<Span>, next: &[Span], soft_hyphen: bool) {
    let (Some(last), Some(first)) =
        (spans.last().and_then(|s| s.text.chars().last()), next.first().and_then(|s| s.text.chars().next()))
    else {
        spans.extend_from_slice(next);
        return;
    };
    if soft_hyphen {
        if let Some(s) = spans.last_mut() {
            s.text.pop();
        }
    } else if last != '-' && !(is_cjk(last) && is_cjk(first)) {
        let style = spans.last().unwrap().style.clone();
        push(spans, " ", &style);
    }
    next.iter().for_each(|s| push(spans, &s.text, &s.style));
}

fn paragraph(lines: &[Line], bounds: &Rect) -> Paragraph {
    let mut spans: Vec<Span> = vec![];
    let mut soft = false;
    for l in lines {
        for (k, p) in l.pieces.iter().enumerate() {
            if k == 0 {
                join_line(&mut spans, &p.spans, soft);
            } else {
                push(&mut spans, "\t", &p.spans[0].style);
                p.spans.iter().for_each(|s| push(&mut spans, &s.text, &s.style));
            }
            soft = p.hyphen;
        }
    }
    let size = lines[0].size;
    let sides = |l: &Line| (l.rect.x0 - bounds.x0, bounds.x1 - l.rect.x1);
    let align = if lines.iter().all(|l| {
        let (a, b) = sides(l);
        (a - b).abs() < size && a > 2.0 * size
    }) {
        Align::Center
    } else if lines.iter().all(|l| {
        let (a, b) = sides(l);
        b < 2.0 && a > 0.4 * bounds.width()
    }) {
        Align::Right
    } else {
        Align::Left
    };
    let mut p = Paragraph { spans, align, rects: lines.iter().map(|l| l.rect).collect(), ..Default::default() };
    let text = p.text();
    let mut chars = text.chars();
    if chars.next().is_some_and(|c| BULLETS.contains(c)) && chars.next().is_some_and(char::is_whitespace) {
        let cut = text.len() - text.trim_start_matches(|c: char| BULLETS.contains(c)).trim_start().len();
        drop_front(&mut p.spans, cut);
        p.bullet = true;
    }
    p
}

fn drop_front(spans: &mut Vec<Span>, mut bytes: usize) {
    while bytes > 0 && !spans.is_empty() {
        let n = spans[0].text.len().min(bytes);
        spans[0].text.drain(..n);
        bytes -= n;
        if spans[0].text.is_empty() {
            spans.remove(0);
        }
    }
}

// ---- headings -------------------------------------------------------------

fn body_size(raw: &[(PageGeometry, Vec<Item>, Vec<Piece>)]) -> f64 {
    let mut count: BTreeMap<i64, usize> = BTreeMap::new();
    for item in raw.iter().flat_map(|r| &r.1) {
        if let Item::Text(p) = item {
            for s in &p.spans {
                *count.entry((s.style.size * 2.0) as i64).or_default() += s.text.chars().count();
            }
        }
    }
    count.iter().max_by_key(|(_, n)| **n).map_or(11.0, |(s, _)| *s as f64 / 2.0)
}

/// Short paragraphs in larger type become headings; each distinct size is a level.
fn mark_headings(m: &mut Model) {
    let limit = m.body_size * 1.15;
    let size_of = |p: &Paragraph| p.spans.iter().map(|s| s.style.size).fold(0.0, f64::max);
    let is_heading = |p: &Paragraph| {
        let n = p.text().chars().count();
        size_of(p) >= limit && n <= 200 && p.spans.iter().any(|s| s.text.chars().any(char::is_alphabetic)) && !p.bullet
    };
    let paragraphs =
        |b: &Block| if let Block::Paragraph(p) = b { is_heading(p).then(|| (size_of(p) * 2.0) as i64) } else { None };
    let mut sizes: Vec<i64> = m.pages.iter().flat_map(|p| &p.blocks).filter_map(paragraphs).collect();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    sizes.dedup();
    for b in m.pages.iter_mut().flat_map(|p| &mut p.blocks) {
        if let Block::Paragraph(p) = b {
            if is_heading(p) {
                let size = (size_of(p) * 2.0) as i64;
                p.heading = sizes.iter().position(|s| *s == size).map(|i| (i + 1).min(6) as u8);
            }
        }
    }
}
