use crate::doc_model::Block;
use crate::layout::{self, Pictures};
use crate::Progress;
use apollo_engine::{Engine, RenderDoc};
use atlas_engine::structure as st;
use core_engine::Result;
use lopdf::Document;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub struct Heading {
    pub title: String,
    /// 1 for the largest headings of the document, and never more than one deeper than the one before.
    pub level: usize,
    pub page: usize,
    /// The top of the heading in the page's own coordinates.
    pub y: f64,
}

pub fn find(engine: &Arc<Engine>, view: &RenderDoc, doc: &Document, progress: Progress) -> Result<Vec<Heading>> {
    let pages = st::pages(doc);
    let model = layout::build(engine, view, doc, &(0..pages.len()).collect::<Vec<_>>(), Pictures::None, progress)?;
    let mut found: Vec<Heading> = vec![];
    for (page, p) in model.pages.iter().enumerate() {
        let to_page = st::geometry(doc, pages[page]).from_display();
        for b in &p.blocks {
            let Block::Paragraph(t) = b else { continue };
            let (Some(level), Some(rect)) = (t.heading, t.rects.first()) else { continue };
            let title = t.text().split_whitespace().collect::<Vec<_>>().join(" ");
            // The lines of a printed table of contents point to headings but are none.
            if title.contains("....") {
                continue;
            }
            found.push(Heading { title, level: level as usize, page, y: to_page.apply_rect(rect).y1 });
        }
    }
    drop_repeated(&mut found, pages.len());
    let mut open: Vec<usize> = vec![];
    for h in &mut found {
        open.retain(|l| *l < h.level);
        open.push(h.level);
        h.level = open.len();
    }
    Ok(found)
}

/// A title at the head of every page is not a heading each time.
fn drop_repeated(found: &mut Vec<Heading>, pages: usize) {
    let key = |h: &Heading| h.title.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
    let mut on: HashMap<String, HashSet<usize>> = HashMap::new();
    for h in found.iter() {
        on.entry(key(h)).or_default().insert(h.page);
    }
    let mut seen = HashSet::new();
    found.retain(|h| {
        let (k, plain) = (key(h), !h.title.contains(|c: char| c.is_ascii_digit()));
        let n = on[&k].len();
        !(plain && n >= 3 && n * 2 >= pages) || seen.insert(k)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_title_counts_once() {
        let h = |title: &str, page| Heading { title: title.into(), level: 1, page, y: 0.0 };
        let mut list = vec![h("Report", 0), h("Chapter 1", 0), h("Report", 1), h("Chapter 2", 1), h("Report", 2), h("Chapter 3", 2)];
        drop_repeated(&mut list, 3);
        assert_eq!(list.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Report", "Chapter 1", "Chapter 2", "Chapter 3"]);
    }
}
