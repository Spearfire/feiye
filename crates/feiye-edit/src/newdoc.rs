//! Building new files: blank, extracted, split and merged documents.

use crate::import::{Importer, Source};
use crate::outline::{self, Item};
use crate::tree::Tree;
use crate::{attach, info, labels, pages};
use lopdf::{dictionary, Object};
use feiye_core::{Error, Result};
use feiye_doc::{SaveStyle, Tx, WorkingDoc};
use std::collections::HashMap;

const EMPTY: &[u8] = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n\
2 0 obj\n<</Type/Pages/Kids[]/Count 0>>\nendobj\nxref\n0 3\n0000000000 65535 f \n0000000015 00000 n \n0000000060 00000 n \n\
trailer\n<</Size 3/Root 1 0 R>>\nstartxref\n106\n%%EOF\n";

/// Fills an empty document and returns it compact and without edit history.
fn build(f: impl FnOnce(&mut Tx) -> Result<()>) -> Result<WorkingDoc> {
    let mut w = WorkingDoc::open(EMPTY.to_vec(), None)?;
    w.edit("Create", |tx| {
        let now = feiye_doc::text::now();
        let info = tx.add(dictionary! {
            "Producer" => Object::string_literal("Feiye"),
            "CreationDate" => Object::string_literal(now.clone()), "ModDate" => Object::string_literal(now),
        });
        tx.trailer_mut().set("Info", info);
        f(tx)
    })?;
    let mut done = WorkingDoc::open(w.export(SaveStyle::Compact)?, None)?;
    done.mark_unsaved();
    Ok(done)
}

pub fn blank(width: f64, height: f64, count: usize) -> Result<WorkingDoc> {
    build(|tx| pages::insert_blank(tx, 0, width, height, count))
}

/// A new file with the given pages (in that order), their bookmarks, links, fields and labels.
pub fn extract(src: &Source, which: &[usize]) -> Result<WorkingDoc> {
    build(|tx| {
        let new = Importer::new(src).pages(tx, which, true)?;
        Tree::load(tx)?.reorder(tx, &new, &Default::default())?;
        let mut at: HashMap<usize, usize> = HashMap::new();
        for (i, p) in which.iter().enumerate() {
            at.entry(*p).or_insert(i);
        }
        let mut items = outline::remap(outline::get(src.doc), &|p| at.get(&p).copied());
        outline::detach(&mut items);
        outline::set(tx, &items)?;
        if let Some(r) = labels::ranges(src.doc) {
            labels::set(tx, &labels::keep_exact(&r, which))?;
        }
        info::copy_from(tx, src.doc)
    })
}

pub struct Part<'a> {
    pub source: Source<'a>,
    /// Shown as the bookmark that leads to this file.
    pub name: String,
    pub pages: Vec<usize>,
}

pub fn merge(parts: &[Part], bookmarks: bool) -> Result<WorkingDoc> {
    if parts.is_empty() {
        return Err(Error::Invalid("Add at least one file.".into()));
    }
    build(|tx| {
        let mut order = vec![];
        let mut items = vec![];
        let mut sections = vec![];
        let labelled = parts.iter().any(|p| labels::ranges(p.source.doc).is_some());
        for part in parts {
            let start = order.len();
            let mut importer = Importer::new(&part.source);
            order.extend(importer.pages(tx, &part.pages, true)?);
            attach::copy_all(tx, part.source.doc, &mut importer)?;
            if bookmarks {
                let mut at: HashMap<usize, usize> = HashMap::new();
                for (i, p) in part.pages.iter().enumerate() {
                    at.entry(*p).or_insert(start + i);
                }
                let mut children = outline::remap(outline::get(part.source.doc), &|p| at.get(&p).copied());
                outline::detach(&mut children);
                items.push(Item { title: part.name.clone(), page: Some(start), children, ..Default::default() });
            }
            if labelled {
                let plain = [labels::Range { from: 0, style: labels::Style::Decimal, prefix: None, start: None }];
                let ranges = labels::ranges(part.source.doc);
                let kept = labels::keep_exact(ranges.as_deref().unwrap_or(&plain), &part.pages);
                sections.extend(kept.into_iter().map(|r| labels::Range { from: r.from + start, ..r }));
            }
        }
        Tree::load(tx)?.reorder(tx, &order, &Default::default())?;
        outline::set(tx, &items)?;
        labels::set(tx, &sections)
    })
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitMode {
    Every(usize),
    MaxMb(f64),
    Bookmarks(bool),
    /// First and last page of each file, both included.
    Ranges(Vec<[usize; 2]>),
}

pub struct Piece {
    /// Set when splitting at bookmarks.
    pub title: Option<String>,
    pub doc: WorkingDoc,
}

/// Splits into new documents, handing each to `write` as soon as it is ready.
pub fn split(src: &Source, mode: &SplitMode, mut write: impl FnMut(Piece) -> Result<()>) -> Result<()> {
    let count = src.pages.len();
    let mut chunk = |title: Option<String>, from: usize, to: usize| {
        write(Piece { title, doc: extract(src, &(from..to).collect::<Vec<_>>())? })
    };
    match mode {
        SplitMode::Every(0) => Err(Error::Invalid("Enter how many pages each file should have.".into())),
        SplitMode::Every(n) => (0..count).step_by(*n).try_for_each(|a| chunk(None, a, (a + n).min(count))),
        SplitMode::Ranges(ranges) => {
            if ranges.is_empty() {
                return Err(Error::Invalid("Enter at least one page range.".into()));
            }
            for &[a, b] in ranges {
                if a > b || b >= count {
                    return Err(Error::Invalid(format!("Pages {}-{} are not a valid range.", a + 1, b + 1)));
                }
            }
            ranges.iter().try_for_each(|&[a, b]| chunk(None, a, b + 1))
        }
        SplitMode::Bookmarks(_) => {
            let mut starts: Vec<(usize, Option<String>)> = vec![];
            for i in outline::get(src.doc) {
                if let Some(p) = outline::first_page(&i) {
                    starts.push((p, Some(i.title)));
                }
            }
            if starts.is_empty() {
                return Err(Error::Invalid("This document has no bookmarks to split at.".into()));
            }
            starts.sort_by_key(|s| s.0);
            starts.dedup_by_key(|s| s.0);
            if starts[0].0 > 0 {
                starts.insert(0, (0, None));
            }
            for (i, (from, title)) in starts.iter().enumerate() {
                chunk(title.clone(), *from, starts.get(i + 1).map_or(count, |s| s.0))?;
            }
            Ok(())
        }
        SplitMode::MaxMb(mb) => {
            if !mb.is_finite() || *mb <= 0.0 {
                return Err(Error::Invalid("Enter a size larger than zero.".into()));
            }
            let limit = (mb * 1024.0 * 1024.0) as usize;
            let mut from = 0;
            // Pages that fitted last time are the best first guess for the next file.
            let mut guess = 8;
            while from < count {
                let (n, doc) = largest_fit(src, from, limit, guess)?;
                write(Piece { title: None, doc })?;
                from += n;
                guess = n;
            }
            Ok(())
        }
    }
}

/// Most pages from `from` whose file stays within `limit` bytes; one page at least.
/// Sizes are measured on real output, as shared fonts and images make estimates useless.
fn largest_fit(src: &Source, from: usize, limit: usize, guess: usize) -> Result<(usize, WorkingDoc)> {
    let most = src.pages.len() - from;
    let make = |n: usize| extract(src, &(from..from + n).collect::<Vec<_>>());
    let mut best: Option<(usize, WorkingDoc)> = None;
    let mut too_many = most + 1;
    let mut n = guess.clamp(1, most);
    loop {
        let doc = make(n)?;
        if doc.display_bytes().len() <= limit {
            best = Some((n, doc));
        } else {
            if n == 1 {
                return Ok((1, doc));
            }
            too_many = n;
        }
        let fits = best.as_ref().map_or(0, |b| b.0);
        if fits + 1 >= too_many {
            match best {
                Some(b) => return Ok(b),
                None => return Ok((1, make(1)?)),
            }
        }
        n = if too_many > most { (fits * 2).clamp(fits + 1, most) } else { fits + (too_many - fits) / 2 };
    }
}

/// A document whose only page shows an image, so images can be combined like PDFs.
pub fn from_image(bytes: &[u8]) -> Result<WorkingDoc> {
    build(|tx| pages::insert_image(tx, 0, bytes))
}
