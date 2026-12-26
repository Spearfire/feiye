//! The printable summary.

use super::{overview, Item, Options};
use feiye_content::{append_to_page, Canvas, Font, Layer, Paint};
use feiye_core::{Color, Error, Rect, Result};
use feiye_doc::lopdf::{dictionary, Document, Object};
use feiye_doc::structure as st;
use feiye_doc::{text, SaveStyle, WorkingDoc};

const MARGIN: f64 = 54.0;
const INK: Color = Color { r: 24, g: 24, b: 27 };
const MUTED: Color = Color { r: 82, g: 82, b: 91 };
const RULE: Color = Color { r: 212, g: 212, b: 216 };
const ITALIC: Font = Font { family: feiye_content::Family::Sans, bold: false, italic: true };

struct Sheet {
    w: f64,
    h: f64,
    pages: Vec<Canvas>,
    y: f64,
}

impl Sheet {
    fn page(&mut self) -> &mut Canvas {
        if self.pages.is_empty() {
            self.pages.push(Canvas::new());
        }
        self.pages.last_mut().expect("just added")
    }
    /// Starts a new page unless `need` points are left.
    fn room(&mut self, need: f64) {
        if self.y - need < MARGIN {
            self.pages.push(Canvas::new());
            self.y = self.h - MARGIN;
        }
    }
    /// Text that may run over any number of pages, with an optional coloured bar beside it.
    fn text(&mut self, font: Font, size: f64, color: Color, x: f64, s: &str, bar: Option<(f64, Color)>) {
        let leading = size * 1.35;
        for line in font.wrap(size, s, self.w - MARGIN - x) {
            self.room(leading);
            let y = self.y;
            let c = self.page();
            if let Some((bx, k)) = bar {
                c.fill_color(k).rect(&Rect::new(bx, y - leading, bx + 3.0, y)).paint(Paint::Fill);
            }
            c.fill_color(color).text(font, size, [x, y - size * 0.95], &line);
            self.y -= leading;
        }
    }
}

pub fn render(doc: &Document, items: &[Item], o: &Options) -> Result<Vec<u8>> {
    // Match the document's paper family.
    let first = st::page(doc, 0).map(|p| st::geometry(doc, p));
    let us = first.is_ok_and(|g| [612.0, 792.0, 1224.0].iter().any(|v| (g.width.min(g.height) - v).abs() < 1.0));
    let (w, h) = if us { (612.0, 792.0) } else { (595.0, 842.0) };
    let mut s = Sheet { w, h, pages: vec![], y: h - MARGIN };

    s.text(Font::SANS_BOLD, 18.0, INK, MARGIN, &format!("Comments on {}", o.name), None);
    s.text(Font::SANS, 9.5, MUTED, MARGIN, &overview(items), None);
    let mut group = String::new();
    for i in items {
        let g = i.group(o.sort);
        if i.depth == 0 && g != group {
            // Keep a heading with at least the start of its first comment.
            s.y -= 16.0;
            s.room(70.0);
            s.text(Font::SANS_BOLD, 12.0, INK, MARGIN, &g, None);
            let (y, right) = (s.y - 2.0, s.w - MARGIN);
            s.page().stroke_color(RULE).line_width(0.75).polyline(&[[MARGIN, y], [right, y]]).paint(Paint::Stroke);
            s.y -= 4.0;
            group = g;
        }
        let x = MARGIN + 18.0 * i.depth.min(6) as f64;
        s.y -= 8.0;
        s.room(28.0);
        let bar = Some((x, i.annot.color.unwrap_or(RULE)));
        let mut head = i.heading(o.sort);
        if let Some(st) = &i.annot.status {
            head += &format!("  ·  {st}");
        }
        s.text(Font::SANS_BOLD, 8.5, MUTED, x + 10.0, &head, bar);
        if let Some(m) = &i.marked {
            s.text(ITALIC, 9.5, MUTED, x + 10.0, &format!("“{m}”"), bar);
        }
        let body = i.body();
        if !body.is_empty() {
            s.text(Font::SANS, 10.0, INK, x + 10.0, &body, bar);
        }
    }

    let total = s.pages.len();
    let mut out = blank(&format!("Comments on {}", o.name), total, w, h)?;
    out.edit("Summary", |tx| {
        for (n, mut c) in s.pages.into_iter().enumerate() {
            let label = format!("{} / {total}", n + 1);
            let at = [w - MARGIN - Font::SANS.width(8.0, &label), 30.0];
            c.fill_color(MUTED).text(Font::SANS, 8.0, at, &label);
            let page = st::page(tx, n)?;
            append_to_page(tx, page, c, Layer::Over)?;
        }
        Ok(())
    })?;
    out.export(SaveStyle::Compact)
}

fn blank(title: &str, pages: usize, w: f64, h: f64) -> Result<WorkingDoc> {
    let mut d = Document::with_version("1.7");
    let tree = d.new_object_id();
    let kids: Vec<Object> = (0..pages)
        .map(|_| {
            let page = dictionary! { "Type" => "Page", "Parent" => tree, "MediaBox" => vec![0.into(), 0.into(), st::real(w), st::real(h)] };
            d.add_object(page).into()
        })
        .collect();
    d.set_object(tree, dictionary! { "Type" => "Pages", "Count" => pages as i64, "Kids" => kids });
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    let info = d.add_object(dictionary! { "Title" => text::string(title), "CreationDate" => Object::string_literal(text::now()) });
    d.trailer.set("Root", root);
    d.trailer.set("Info", info);
    let mut bytes = vec![];
    d.save_to(&mut bytes).map_err(Error::pdf)?;
    WorkingDoc::open(bytes, None)
}
