//! A readable list of all comments, as a PDF, web page, plain text or spreadsheet.

mod pdf;

use crate::exchange::escape;
use crate::model::Annot;
use crate::read;
use serde::Deserialize;
use feiye_core::{Matrix, Result};
use feiye_doc::lopdf::Document;
use feiye_doc::structure as st;
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Pdf,
    Html,
    Txt,
    Csv,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Page,
    Author,
    Date,
    Kind,
}

pub struct Options<'a> {
    /// File name shown at the top.
    pub name: &'a str,
    pub sort: Sort,
    /// Document text under a highlight or other text markup, when the caller can extract it.
    pub marked: &'a dyn Fn(&Annot) -> Option<String>,
}

struct Item {
    annot: Annot,
    /// 0 for a comment, 1 and up for replies.
    depth: usize,
    marked: Option<String>,
}

impl Item {
    fn author(&self) -> &str {
        if self.annot.author.is_empty() { "Unknown author" } else { &self.annot.author }
    }
    fn date(&self) -> String {
        let a = &self.annot;
        let iso = if a.modified.is_empty() { &a.created } else { &a.modified };
        chrono::DateTime::parse_from_rfc3339(iso)
            .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|_| iso.replace('T', " "))
    }
    fn title(&self) -> &'static str {
        if self.depth > 0 { "Reply" } else { self.annot.kind.label() }
    }
    /// Comment text, or something to say when there is none.
    fn body(&self) -> String {
        let a = &self.annot;
        if !a.contents.trim().is_empty() {
            return a.contents.trim_end().to_string();
        }
        match (&a.file_name, &a.stamp) {
            (Some(f), _) => format!("Attached file: {f}"),
            (_, Some(s)) if s != "CustomImage" => crate::stamps::find(s).map_or_else(|| s.clone(), |i| i.label.into()),
            _ => String::new(),
        }
    }
    fn group(&self, sort: Sort) -> String {
        match sort {
            Sort::Page => format!("Page {}", self.annot.page + 1),
            Sort::Author => self.author().to_string(),
            Sort::Date => self.date().get(..10).unwrap_or("Undated").to_string(),
            Sort::Kind => self.annot.kind.label().to_string(),
        }
    }
    fn heading(&self, sort: Sort) -> String {
        let mut parts = vec![];
        if sort != Sort::Kind || self.depth > 0 {
            parts.push(self.title().to_string());
        }
        if sort != Sort::Page && self.depth == 0 {
            parts.push(format!("Page {}", self.annot.page + 1));
        }
        if sort != Sort::Author || self.depth > 0 {
            parts.push(self.author().to_string());
        }
        let date = self.date();
        if !date.is_empty() {
            parts.push(date);
        }
        parts.join("  ·  ")
    }
}

/// Sorted comments, each followed by its replies.
fn collect(doc: &Document, o: &Options) -> Result<Vec<Item>> {
    let all = read::list(doc, None)?;
    let known: std::collections::HashSet<String> = all.iter().map(|a| a.id.clone()).collect();
    let mut replies: HashMap<String, Vec<Annot>> = HashMap::new();
    let mut tops = vec![];
    for a in all {
        match &a.reply_to {
            Some(p) if known.contains(p) && *p != a.id => replies.entry(p.clone()).or_default().push(a),
            _ => tops.push(a),
        }
    }
    let when = |a: &Annot| read::sortable(if a.modified.is_empty() { &a.created } else { &a.modified });
    let shown: Vec<Matrix> = st::pages(doc).into_iter().map(|p| st::geometry(doc, p).to_display()).collect();
    let place = |a: &Annot| shown.get(a.page).map_or(a.rect, |m| m.apply_rect(&a.rect));
    match o.sort {
        // Reading order as the page is displayed: down, then across.
        Sort::Page => tops.sort_by(|a, b| {
            let (p, q) = (place(a), place(b));
            a.page.cmp(&b.page).then(q.y1.total_cmp(&p.y1)).then(p.x0.total_cmp(&q.x0))
        }),
        Sort::Author => tops.sort_by_cached_key(|a| (a.author.to_lowercase(), a.page)),
        Sort::Date => tops.sort_by_cached_key(when),
        Sort::Kind => tops.sort_by_key(|a| (a.kind.label(), a.page)),
    }
    let mut out = vec![];
    let mut stack: Vec<(Annot, usize)> = tops.into_iter().rev().map(|a| (a, 0)).collect();
    while let Some((annot, depth)) = stack.pop() {
        if let Some(mut r) = replies.remove(&annot.id) {
            r.sort_by_cached_key(when);
            stack.extend(r.into_iter().rev().map(|a| (a, depth + 1)));
        }
        let marked = (o.marked)(&annot).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty());
        out.push(Item { annot, depth, marked });
    }
    Ok(out)
}

pub fn summary(doc: &Document, format: Format, o: &Options) -> Result<Vec<u8>> {
    let items = collect(doc, o)?;
    match format {
        Format::Pdf => pdf::render(doc, &items, o),
        Format::Html => Ok(html(&items, o).into_bytes()),
        Format::Txt => Ok(txt(&items, o).into_bytes()),
        Format::Csv => Ok(csv(&items).into_bytes()),
    }
}

fn overview(items: &[Item]) -> String {
    let n = items.iter().filter(|i| i.depth == 0).count();
    let r = items.len() - n;
    let s = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    if r == 0 { s(n, "comment", "comments") } else { format!("{}, {}", s(n, "comment", "comments"), s(r, "reply", "replies")) }
}

fn txt(items: &[Item], o: &Options) -> String {
    // The byte-order mark keeps older Windows editors from guessing wrong.
    let mut out = format!("\u{FEFF}Comments on {}\r\n{}\r\n", o.name, overview(items));
    let mut group = String::new();
    for i in items {
        let g = i.group(o.sort);
        if i.depth == 0 && g != group {
            let _ = write!(out, "\r\n{g}\r\n{}\r\n", "-".repeat(g.chars().count()));
            group = g;
        }
        let pad = "    ".repeat(i.depth.min(8));
        let status = i.annot.status.as_ref().map(|s| format!("  [{s}]")).unwrap_or_default();
        let _ = write!(out, "\r\n{pad}{}{status}\r\n", i.heading(o.sort));
        if let Some(m) = &i.marked {
            let _ = write!(out, "{pad}  \"{m}\"\r\n");
        }
        for l in i.body().lines() {
            let _ = write!(out, "{pad}  {l}\r\n");
        }
    }
    out
}

fn csv(items: &[Item]) -> String {
    let mut out = String::from("\u{FEFF}No.,Reply to,Page,Type,Author,Created,Modified,Status,Marked text,Comment\r\n");
    let numbers: HashMap<&str, usize> = items.iter().enumerate().map(|(n, i)| (i.annot.id.as_str(), n + 1)).collect();
    let cell = |s: &str| {
        // Spreadsheets run cells that look like formulas.
        let risky = s.starts_with(['=', '+', '-', '@', '\t', '\r']) && s.parse::<f64>().is_err();
        format!("\"{}{}\"", if risky { "'" } else { "" }, s.replace('"', "\"\""))
    };
    for (n, i) in items.iter().enumerate() {
        let a = &i.annot;
        let parent = a.reply_to.as_deref().and_then(|p| numbers.get(p)).map(|n| n.to_string()).unwrap_or_default();
        let text = [i.title(), &a.author, &a.created, &a.modified, a.status.as_deref().unwrap_or("")];
        let marked = i.marked.as_deref().unwrap_or("");
        let cells: Vec<String> = text.iter().map(|s| cell(s)).chain([cell(marked), cell(&i.body())]).collect();
        let _ = write!(out, "{},{parent},{},{}\r\n", n + 1, a.page + 1, cells.join(","));
    }
    out
}

fn html(items: &[Item], o: &Options) -> String {
    let mut out = format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\
         <title>Comments on {0}</title>\n<style>\n\
         body{{font:15px/1.5 system-ui,sans-serif;max-width:46rem;margin:2.5rem auto;padding:0 1rem;color:#18181b;background:#fff}}\n\
         h1{{font-size:1.5rem;margin:0}}h2{{font-size:1.05rem;margin:2rem 0 .5rem;padding-bottom:.25rem;border-bottom:1px solid #d4d4d8}}\n\
         article{{border-left:4px solid var(--c);padding:.25rem 0 .25rem .75rem;margin:.75rem 0}}\n\
         .meta{{color:#52525b;font-size:.85rem}}.status{{border:1px solid #a1a1aa;border-radius:1rem;padding:0 .5rem;margin-left:.5rem}}\n\
         blockquote{{margin:.25rem 0;color:#52525b;font-style:italic}}p{{margin:.25rem 0;white-space:pre-wrap;overflow-wrap:anywhere}}\n\
         </style></head><body>\n<h1>Comments on {0}</h1>\n<div class=\"meta\">{1}</div>\n",
        escape(o.name),
        overview(items)
    );
    let mut group = String::new();
    for i in items {
        let g = i.group(o.sort);
        if i.depth == 0 && g != group {
            let _ = writeln!(out, "<h2>{}</h2>", escape(&g));
            group = g;
        }
        let color = i.annot.color.map_or("#a1a1aa".into(), |c| c.to_string());
        let status = i.annot.status.as_ref().map(|s| format!("<span class=\"status\">{}</span>", escape(s))).unwrap_or_default();
        let _ = write!(
            out,
            "<article style=\"--c:{color};margin-left:{}rem\"><div class=\"meta\">{}{status}</div>",
            i.depth.min(8) * 2,
            escape(&i.heading(o.sort))
        );
        if let Some(m) = &i.marked {
            let _ = write!(out, "<blockquote>{}</blockquote>", escape(m));
        }
        let body = i.body();
        if !body.is_empty() {
            let _ = write!(out, "<p>{}</p>", escape(&body));
        }
        out.push_str("</article>\n");
    }
    out.push_str("</body></html>\n");
    out
}
