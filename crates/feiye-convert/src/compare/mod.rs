//! Finds the differences between two documents.
//!
//! Pages are matched first, so one inserted page does not make every later page look changed.
//! Text is then compared word by word across page ends; pictures of pages region by region.

mod align;
mod visual;
mod words;

use crate::parallel::{self, ordered};
use crate::Progress;
use serde::{Deserialize, Serialize};
use feiye_core::{PageGeometry, Rect, Result};
use feiye_render::RenderDoc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Text,
    Visual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Added,
    Removed,
    Changed,
}

/// Rectangles are in user space of the page on their side.
#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub kind: Kind,
    pub a_rects: Vec<Rect>,
    pub b_rects: Vec<Rect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b_text: Option<String>,
}

/// A matched pair, or a page that exists on one side only.
#[derive(Debug, Clone, Default, Serialize)]
pub struct PagePair {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b: Option<usize>,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Summary {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub pages_added: usize,
    pub pages_removed: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    pub summary: Summary,
    pub pages: Vec<PagePair>,
}

/// One side of the comparison. `geometry` holds one entry per page.
pub struct Side<'a> {
    pub view: &'a RenderDoc,
    pub geometry: &'a [PageGeometry],
}

pub fn compare(a: &Side, b: &Side, mode: Mode, progress: Progress) -> Result<Comparison> {
    let (na, nb) = (a.view.page_count(), b.view.page_count());
    // Reading the pages is the first half of the work, comparing them the second.
    let total = 2 * (na + nb);
    progress(0, total)?;
    // The words of every page, and its look where words are not enough to recognise it.
    let read = |s: &Side, from: usize| -> Result<(Vec<words::PageWords>, Vec<Vec<u8>>)> {
        let (mut all, mut looks) = (vec![], vec![]);
        ordered(
            s.view.page_count(),
            parallel::cores().min(4),
            |i| {
                let w = words::read(s.view, i)?;
                let look = if mode == Mode::Visual || w.words.len() < 8 { visual::thumbnail(s.view, i)? } else { vec![] };
                Ok((w, look))
            },
            |i, (w, look)| {
                all.push(w);
                looks.push(look);
                progress(from + i + 1, total)
            },
        )?;
        Ok((all, looks))
    };
    let ((wa, ta), (wb, tb)) = (read(a, 0)?, read(b, na)?);
    let sketch_a: Vec<Vec<u64>> = wa.iter().map(|p| align::sketch(&p.words)).collect();
    let sketch_b: Vec<Vec<u64>> = wb.iter().map(|p| align::sketch(&p.words)).collect();
    let pairs = align::pages(na, nb, |i, j| {
        let by_look = if ta[i].is_empty() || tb[j].is_empty() { None } else { Some(visual::likeness(&ta[i], &tb[j])) };
        let by_text = (sketch_a[i].len() + sketch_b[j].len() > 0).then(|| align::overlap(&sketch_a[i], &sketch_b[j]));
        match (by_text, by_look) {
            (Some(t), Some(l)) => (0.7 * t + 0.3 * l).max(if mode == Mode::Visual { 0.9 * l * l } else { 0.0 }),
            (Some(t), None) => t,
            (None, Some(l)) => l,
            (None, None) => 1.0,
        }
    });
    let mut pages: Vec<PagePair> = pairs.iter().map(|&(a, b)| PagePair { a, b, changes: vec![] }).collect();
    match mode {
        Mode::Text => {
            words::diff(&wa, &wb, &mut pages, &|n| progress(na + nb + n * (na + nb) / pairs.len().max(1), total))?
        }
        Mode::Visual => {
            let both: Vec<(usize, usize, usize)> =
                pairs.iter().enumerate().filter_map(|(i, p)| Some((i, p.0?, p.1?))).collect();
            ordered(
                both.len(),
                parallel::cores().min(4),
                |k| visual::diff(a, b, both[k].1, both[k].2),
                |k, changes| {
                    pages[both[k].0].changes = changes;
                    progress(na + nb + (k + 1) * (na + nb) / both.len(), total)
                },
            )?;
        }
    }
    let mut summary = Summary::default();
    for p in &pages {
        summary.pages_added += p.a.is_none() as usize;
        summary.pages_removed += p.b.is_none() as usize;
        for c in &p.changes {
            *match c.kind {
                Kind::Added => &mut summary.added,
                Kind::Removed => &mut summary.removed,
                Kind::Changed => &mut summary.changed,
            } += 1;
        }
    }
    progress(total, total)?;
    Ok(Comparison { summary, pages })
}
