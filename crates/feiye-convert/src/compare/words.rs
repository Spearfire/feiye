//! Word-level text comparison.

use super::{Change, Kind, PagePair};
use similar::{Algorithm, DiffOp};
use feiye_core::{Rect, Result};
use feiye_render::RenderDoc;
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

pub struct Word {
    pub text: String,
    /// Characters of the page text covered by this word.
    range: Range<usize>,
}

pub struct PageWords {
    pub words: Vec<Word>,
    text: std::sync::Arc<feiye_render::PageText>,
}

pub fn read(view: &RenderDoc, page: usize) -> Result<PageWords> {
    let text = view.text(page)?;
    let mut words: Vec<Word> = vec![];
    let mut open = false;
    let mut broken = false;
    for (i, &c) in text.chars.iter().enumerate() {
        if c == '\u{2}' {
            // A word split over two lines continues after the line break.
            broken = open;
            continue;
        }
        if broken && matches!(c, '\r' | '\n') {
            continue;
        }
        broken = false;
        if c.is_whitespace() || c == '\0' {
            open = false;
            continue;
        }
        // Chinese and Japanese have no spaces: every character is a word.
        let single = matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF);
        match words.last_mut() {
            Some(w) if open && !single => {
                w.text.push(c);
                w.range.end = i + 1;
            }
            _ => words.push(Word { text: c.to_string(), range: i..i + 1 }),
        }
        open = !single;
    }
    Ok(PageWords { words, text })
}

impl PageWords {
    fn rects(&self, r: Range<usize>) -> Vec<Rect> {
        if r.is_empty() {
            return vec![];
        }
        self.text.range_rects(self.words[r.start].range.start, self.words[r.end - 1].range.end)
    }
    fn string(&self, r: Range<usize>) -> String {
        self.words[r].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }
}

/// Words of several pages in a row, with the page pair each page belongs to.
struct Stream<'a> {
    ids: Vec<u32>,
    /// `(first word, pair index, page)`
    pages: Vec<(usize, usize, &'a PageWords)>,
}

impl<'a> Stream<'a> {
    fn new() -> Self {
        Stream { ids: vec![], pages: vec![] }
    }
    fn add(&mut self, pair: usize, p: &'a PageWords, dictionary: &mut HashMap<&'a str, u32>) {
        self.pages.push((self.ids.len(), pair, p));
        for w in &p.words {
            let next = dictionary.len() as u32;
            self.ids.push(*dictionary.entry(w.text.as_str()).or_insert(next));
        }
    }
    /// The parts of a word range on each page: `(pair, page, words on that page)`.
    fn split(&self, r: Range<usize>) -> Vec<(usize, &'a PageWords, Range<usize>)> {
        self.pages
            .iter()
            .filter_map(|&(first, pair, p)| {
                let from = r.start.max(first);
                let to = r.end.min(first + p.words.len());
                (from < to).then(|| (pair, p, from - first..to - first))
            })
            .collect()
    }
}

/// Fills in the changes of all pairs. Text that merely moved to the next page is not a change.
pub fn diff(
    a: &[PageWords],
    b: &[PageWords],
    pairs: &mut [PagePair],
    progress: &dyn Fn(usize) -> Result<()>,
) -> Result<()> {
    let same = |p: &PagePair| match (p.a, p.b) {
        (Some(i), Some(j)) => {
            a[i].words.len() == b[j].words.len() && a[i].words.iter().zip(&b[j].words).all(|(x, y)| x.text == y.text)
        }
        _ => false,
    };
    // Identical pages need no work and cut the rest into independent sections.
    let equal: Vec<bool> = pairs.iter().map(same).collect();
    let mut from = 0;
    while from < pairs.len() {
        progress(from)?;
        if equal[from] {
            from += 1;
            continue;
        }
        let to = (from..pairs.len()).find(|&i| equal[i]).unwrap_or(pairs.len());
        let mut dictionary = HashMap::new();
        let (mut sa, mut sb) = (Stream::new(), Stream::new());
        for (k, p) in pairs.iter().enumerate().take(to).skip(from) {
            if let Some(i) = p.a {
                sa.add(k, &a[i], &mut dictionary);
            }
            if let Some(j) = p.b {
                sb.add(k, &b[j], &mut dictionary);
            }
        }
        section(&sa, &sb, pairs);
        from = to;
    }
    Ok(())
}

fn section(sa: &Stream, sb: &Stream, pairs: &mut [PagePair]) {
    // Two entirely different long texts would take forever; past this the result is coarser.
    let deadline = Some(Instant::now() + Duration::from_secs(20));
    let ops = similar::capture_diff_slices_deadline(Algorithm::Myers, &sa.ids, &sb.ids, deadline);
    for (ra, rb) in merge(ops) {
        let (pa, pb) = (sa.split(ra), sb.split(rb));
        // Parts on the same pair of pages form one change; the rest stands on its own.
        let mut used = vec![false; pb.len()];
        for (pair, page, r) in &pa {
            let partner = pb.iter().position(|q| q.0 == *pair);
            let mut c = Change {
                kind: Kind::Removed,
                a_rects: page.rects(r.clone()),
                b_rects: vec![],
                a_text: Some(page.string(r.clone())),
                b_text: None,
            };
            if let Some(k) = partner {
                used[k] = true;
                c.kind = Kind::Changed;
                c.b_rects = pb[k].1.rects(pb[k].2.clone());
                c.b_text = Some(pb[k].1.string(pb[k].2.clone()));
            }
            pairs[*pair].changes.push(c);
        }
        for ((pair, page, r), _) in pb.iter().zip(used).filter(|(_, used)| !used) {
            pairs[*pair].changes.push(Change {
                kind: Kind::Added,
                a_rects: vec![],
                b_rects: page.rects(r.clone()),
                a_text: None,
                b_text: Some(page.string(r.clone())),
            });
        }
    }
}

/// Differences as word ranges. A lone common word inside a rewritten passage does not split it.
fn merge(ops: Vec<DiffOp>) -> Vec<(Range<usize>, Range<usize>)> {
    let mut out: Vec<(Range<usize>, Range<usize>)> = vec![];
    for op in ops {
        if matches!(op, DiffOp::Equal { .. }) {
            continue;
        }
        let (a, b) = (op.old_range(), op.new_range());
        if let Some((la, lb)) = out.last_mut() {
            let gap = a.start - la.end;
            let long = |x: &Range<usize>, y: &Range<usize>| x.len().max(y.len());
            if gap == 0 || (gap <= 1 && long(la, lb) >= 3 && long(&a, &b) >= 3) {
                (la.end, lb.end) = (a.end, b.end);
                continue;
            }
        }
        out.push((a, b));
    }
    out
}
