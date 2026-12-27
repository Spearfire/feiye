//! Plain text and CSV.

use super::Source;
use crate::doc_model::{Block, Model, Piece, Span};
use crate::layout::{self, Detail};
use crate::Progress;
use feiye_core::Result;
use feiye_doc::structure as st;

fn joined(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// Paragraphs in reading order, one per line, separated by blank lines.
pub fn plain(m: &Model, breaks: bool) -> String {
    let mut out = String::new();
    for (i, page) in m.pages.iter().enumerate() {
        if i > 0 {
            out.push_str(if breaks { "\u{c}" } else { "" });
        }
        for b in &page.blocks {
            match b {
                Block::Paragraph(p) => {
                    if p.bullet {
                        out.push_str("• ");
                    }
                    out.push_str(&p.text());
                    out.push_str("\n\n");
                }
                Block::Table(rows, _) => {
                    for r in rows {
                        out.push_str(r.iter().map(|c| joined(c)).collect::<Vec<_>>().join("\t").trim_end());
                        out.push('\n');
                    }
                    out.push('\n');
                }
                Block::Picture { .. } => {}
            }
        }
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

/// Text placed on a character grid so columns stay above each other in a fixed-width font.
pub fn with_layout(s: &Source, pages: &[usize], breaks: bool, progress: Progress) -> Result<String> {
    let ids = st::pages(s.doc);
    let mut out = String::new();
    for (n, &p) in pages.iter().enumerate() {
        progress(n, pages.len())?;
        if n > 0 {
            out.push_str(if breaks { "\u{c}" } else { "\n" });
        }
        let id = ids.get(p).copied();
        let g = id.map(|id| st::geometry(s.doc, id));
        let Some(g) = g else { continue };
        let pieces: Vec<Piece> = layout::pieces(s.view, s.doc, p, id, &g, Detail::Flow)?
            .into_iter()
            .filter(|p| p.angle.abs() < 5.0)
            .collect();
        grid(pieces, &mut out);
    }
    progress(pages.len(), pages.len())?;
    Ok(out)
}

fn grid(pieces: Vec<Piece>, out: &mut String) {
    let cell = |p: &Piece| p.rect.width() / p.text().chars().count().max(1) as f64;
    let Some(width) = layout::median(pieces.iter().map(cell)).map(|w| w.clamp(2.0, 40.0)) else { return };
    let left = pieces.iter().map(|p| p.rect.x0).fold(f64::MAX, f64::min);
    let lines = layout::lines(pieces);
    let pitch =
        layout::median(lines.windows(2).map(|w| w[0].baseline - w[1].baseline).filter(|d| *d > 2.0)).unwrap_or(12.0);
    let mut above: Option<f64> = None;
    for l in &lines {
        if let Some(y) = above {
            let gap = ((y - l.baseline) / pitch).round() as i64 - 1;
            (0..gap.clamp(0, 5)).for_each(|_| out.push('\n'));
        }
        above = Some(l.baseline);
        let mut column = 0;
        for (i, p) in l.pieces.iter().enumerate() {
            let target = ((p.rect.x0 - left) / width).round().max(0.0) as usize;
            let pad = target.saturating_sub(column).max(if i > 0 { 2 } else { 0 });
            out.extend(std::iter::repeat_n(' ', pad));
            let t = p.text();
            column += pad + t.chars().count();
            out.push_str(&t);
        }
        out.push('\n');
    }
}

/// Table rows become records; other text becomes records with a single field.
pub fn csv(m: &Model) -> String {
    // The mark tells Excel that the file is UTF-8.
    let mut out = String::from("\u{FEFF}");
    for b in m.pages.iter().flat_map(|p| &p.blocks) {
        match b {
            Block::Paragraph(p) => {
                let text = p.text();
                record(&mut out, text.split('\t'));
            }
            Block::Table(rows, _) => rows.iter().for_each(|r| {
                record(&mut out, r.iter().map(|c| joined(c)).collect::<Vec<_>>().iter().map(String::as_str))
            }),
            Block::Picture { .. } => {}
        }
    }
    out
}

fn record<'a>(out: &mut String, fields: impl Iterator<Item = &'a str>) {
    for (i, f) in fields.enumerate() {
        if i > 0 {
            out.push(',');
        }
        let f = f.trim();
        // Spreadsheets run cells that look like formulas; a document must not be able to do that.
        let numeric = f.chars().all(|c| c.is_ascii_digit() || " .,%+-()$€£¥".contains(c));
        let guard = f.starts_with(['=', '@']) || (f.starts_with(['+', '-']) && !numeric);
        let f = if guard { format!("'{f}") } else { f.to_string() };
        if f.contains([',', '"', '\n', ';']) {
            out.push('"');
            out.push_str(&f.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(&f);
        }
    }
    out.push_str("\r\n");
}
