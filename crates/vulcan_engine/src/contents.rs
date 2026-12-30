use crate::{labels, links, outline, pages, Target};
use atlas_engine::{structure as st, Tx};
use content_engine::page::{append_to_page, Layer};
use content_engine::{Canvas, Family, Font};
use core_engine::{Color, Error, Rect, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub title: String,
    pub level: usize,
    pub page: usize,
    pub y: Option<f64>,
}

const TITLE: f64 = 20.0;
const SIZE: f64 = 11.0;
const LINE: f64 = 16.0;
const GAP: f64 = 6.0;
const INDENT: f64 = 16.0;
const LEADER: &str = " .";

pub fn entries(items: &[outline::Item]) -> Vec<Entry> {
    fn walk(items: &[outline::Item], level: usize, out: &mut Vec<Entry>) {
        for i in items {
            if let Some(page) = i.page {
                out.push(Entry { title: i.title.split_whitespace().collect::<Vec<_>>().join(" "), level, page, y: i.y });
            }
            walk(&i.children, level + 1, out);
        }
    }
    let mut out = vec![];
    walk(items, 1, &mut out);
    out
}

struct Row<'a> {
    entry: &'a Entry,
    lines: Vec<String>,
    /// The baseline of the first line.
    y: f64,
}

/// Adds as many pages as the list needs before page `at`, and says how many.
pub fn insert(tx: &mut Tx, title: &str, list: &[Entry], levels: usize, at: usize) -> Result<usize> {
    let list: Vec<&Entry> = list.iter().filter(|e| e.level <= levels.max(1) && !e.title.is_empty()).collect();
    if list.is_empty() {
        return Err(Error::Invalid("There is nothing to list on a contents page.".into()));
    }
    let all = st::pages(tx);
    let near = at.min(all.len() - 1);
    let g = st::geometry(tx, all[near]);
    let (width, height) = (g.width, g.height);
    let edge = (width * 0.1).clamp(18.0, 72.0);
    let family = Family::find("Inter").unwrap_or_default();
    let (plain, bold) = (Font { family, ..Font::SANS }, Font { family, ..Font::SANS_BOLD });
    let deep = list.iter().any(|e| e.level > 1);
    let font = |e: &Entry| if deep && e.level == 1 { bold } else { plain };
    let left = |e: &Entry| edge + (e.level - 1) as f64 * INDENT;

    let old = labels::list(tx);
    let digits = (all.len() + list.len()).to_string();
    let numbers = old.iter().chain([&digits]).map(|l| bold.width(SIZE, l)).fold(0.0, f64::max).min(width * 0.25) + GAP;
    let right = width - edge;

    let mut sheets: Vec<Vec<Row>> = vec![vec![]];
    let heading = !title.trim().is_empty();
    let top = height - edge;
    let mut y = top - if heading { TITLE + 2.0 * LINE } else { SIZE };
    for e in list {
        let lines = font(e).wrap(SIZE, &e.title, (right - numbers - GAP - left(e)).max(72.0));
        let tall = lines.len() as f64 * LINE;
        if y - tall + LINE < edge && sheets.last().is_some_and(|s| !s.is_empty()) {
            sheets.push(vec![]);
            y = top - SIZE;
        }
        sheets.last_mut().expect("never empty").push(Row { entry: e, lines, y });
        y -= tall + if deep && e.level == 1 { GAP } else { GAP / 2.0 };
    }

    pages::insert_blank(tx, at, width, height, sheets.len())?;
    let (now, names) = (st::pages(tx), labels::list(tx));
    let moved = |p: usize| if p >= at { p + sheets.len() } else { p };
    let dot = plain.width(SIZE, LEADER);
    for (n, rows) in sheets.iter().enumerate() {
        let mut c = Canvas::new();
        c.fill_color(Color::BLACK);
        if heading && n == 0 {
            c.text(bold, TITLE, [edge, top - TITLE], title.trim());
        }
        for r in rows {
            let font = font(r.entry);
            for (i, l) in r.lines.iter().enumerate() {
                c.text(font, SIZE, [left(r.entry), r.y - i as f64 * LINE], l);
            }
            let last = r.lines.last().map_or("", String::as_str);
            let base = r.y - (r.lines.len() - 1) as f64 * LINE;
            // The dots are counted from the right, so that they stand below each other on every line.
            let end = right - numbers;
            let count = ((end - left(r.entry) - font.width(SIZE, last)) / dot).floor().max(0.0) as usize;
            if count > 1 {
                c.text(plain, SIZE, [end - count as f64 * dot, base], &LEADER.repeat(count));
            }
            let label = names.get(moved(r.entry.page)).cloned().unwrap_or_default();
            c.text(font, SIZE, [right - font.width(SIZE, &label), base], &label);
        }
        append_to_page(tx, now[at + n], c, Layer::Over)?;
        for r in rows {
            let area = Rect::new(left(r.entry), r.y - (r.lines.len() - 1) as f64 * LINE - 3.0, right, r.y + SIZE);
            links::add(tx, at + n, area, &Target::Page { page: moved(r.entry.page), y: r.entry.y })?;
        }
    }
    Ok(sheets.len())
}
