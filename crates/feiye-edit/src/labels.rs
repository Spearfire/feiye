//! Page labels ("iv", "A-3"): the numbering shown to the reader instead of 1, 2, 3.

use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, text, Tx};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Style {
    #[default]
    #[serde(rename = "decimal")]
    Decimal,
    #[serde(rename = "roman")]
    LowerRoman,
    #[serde(rename = "ROMAN")]
    UpperRoman,
    #[serde(rename = "alpha")]
    LowerAlpha,
    #[serde(rename = "ALPHA")]
    UpperAlpha,
    #[serde(rename = "none")]
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub from: usize,
    pub style: Style,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub start: Option<i64>,
}

impl Range {
    fn plain(from: usize) -> Range {
        Range { from, style: Style::Decimal, prefix: None, start: Some(from as i64 + 1) }
    }
    fn first(&self) -> i64 {
        self.start.unwrap_or(1).max(1)
    }
    fn label(&self, page: usize) -> String {
        let n = self.first().saturating_add((page - self.from) as i64);
        let body = match self.style {
            Style::Decimal => n.to_string(),
            Style::LowerRoman => roman(n).to_lowercase(),
            Style::UpperRoman => roman(n),
            Style::LowerAlpha => alpha(n).to_lowercase(),
            Style::UpperAlpha => alpha(n),
            Style::None => String::new(),
        };
        format!("{}{body}", self.prefix.as_deref().unwrap_or(""))
    }
}

fn roman(n: i64) -> String {
    const T: [(i64, &str); 13] = [
        (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"),
        (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I"),
    ];
    if n > 20_000 {
        return n.to_string();
    }
    let mut n = n;
    let mut s = String::new();
    for (v, r) in T {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}
/// A..Z, then AA, BB: the letter is repeated (ISO 32000 table 161).
fn alpha(n: i64) -> String {
    let i = n - 1;
    let c = (b'A' + (i % 26) as u8) as char;
    c.to_string().repeat((i / 26 + 1).min(50) as usize)
}

/// The ranges stored in the file, sorted, always starting at page 0. `None` without labels.
pub fn ranges(doc: &Document) -> Option<Vec<Range>> {
    let tree = st::dict(doc, doc.catalog().ok()?, "PageLabels")?;
    let mut out: Vec<Range> = vec![];
    st::walk_tree(doc, tree, "Nums", &mut |k, v| {
        let (Some(k), Some(d)) = (st::number(k), st::as_dict(st::resolve(doc, v))) else { return };
        out.push(Range {
            from: k.max(0.0) as usize,
            style: match st::name(doc, d, "S").as_deref() {
                Some("D") => Style::Decimal,
                Some("r") => Style::LowerRoman,
                Some("R") => Style::UpperRoman,
                Some("a") => Style::LowerAlpha,
                Some("A") => Style::UpperAlpha,
                _ => Style::None,
            },
            prefix: st::text(doc, d, "P"),
            start: st::int(doc, d, "St"),
        });
    });
    out.sort_by_key(|r| r.from);
    out.dedup_by_key(|r| r.from);
    if out.first().is_none_or(|r| r.from > 0) {
        out.insert(0, Range::plain(0));
    }
    Some(out)
}

pub fn list(doc: &Document) -> Vec<String> {
    let count = st::pages(doc).len();
    let ranges = ranges(doc).unwrap_or_else(|| vec![Range::plain(0)]);
    let mut at = 0;
    (0..count)
        .map(|p| {
            while ranges.get(at + 1).is_some_and(|r| r.from <= p) {
                at += 1;
            }
            ranges[at].label(p)
        })
        .collect()
}

/// Replaces all ranges; an empty list goes back to plain numbers.
pub fn set(tx: &mut Tx, ranges: &[Range]) -> Result<()> {
    let count = st::pages(tx).len();
    let mut ranges = ranges.to_vec();
    ranges.sort_by_key(|r| r.from);
    if let Some(r) = ranges.iter().find(|r| r.from >= count) {
        return Err(Error::NotFound(format!("There is no page {}.", r.from + 1)));
    }
    if ranges.windows(2).any(|w| w[0].from == w[1].from) {
        return Err(Error::Invalid("Two numbering sections start on the same page.".into()));
    }
    if ranges.is_empty() {
        if tx.catalog().map_err(Error::pdf)?.has(b"PageLabels") {
            tx.catalog_mut()?.remove(b"PageLabels");
        }
        return Ok(());
    }
    if ranges[0].from > 0 {
        ranges.insert(0, Range::plain(0));
    }
    let mut nums = vec![];
    for r in &ranges {
        let mut d = Dictionary::new();
        let s = match r.style {
            Style::Decimal => Some("D"),
            Style::LowerRoman => Some("r"),
            Style::UpperRoman => Some("R"),
            Style::LowerAlpha => Some("a"),
            Style::UpperAlpha => Some("A"),
            Style::None => None,
        };
        if let Some(s) = s {
            d.set("S", st::name_object(s));
        }
        if let Some(p) = r.prefix.as_deref().filter(|p| !p.is_empty()) {
            d.set("P", text::string(p));
        }
        if r.first() != 1 {
            d.set("St", r.first());
        }
        nums.push(Object::Integer(r.from as i64));
        nums.push(d.into());
    }
    let mut tree = Dictionary::new();
    tree.set("Nums", nums);
    tx.catalog_mut()?.set("PageLabels", tree);
    Ok(())
}

/// Ranges for a new page order. Each page keeps its section; sections renumber so they stay
/// gapless, and pages that are new (`None`) continue the section before them.
pub fn remap(old: &[Range], new_order: &[Option<usize>]) -> Vec<Range> {
    let section = |p: usize| old.iter().rposition(|r| r.from <= p).unwrap_or(0);
    let mut sections: Vec<Option<usize>> = new_order.iter().map(|p| p.map(section)).collect();
    let first = sections.iter().flatten().next().copied().unwrap_or(0);
    let mut last = first;
    for s in &mut sections {
        last = s.unwrap_or(last);
        *s = Some(last);
    }
    let mut used: HashMap<usize, i64> = HashMap::new();
    let mut out: Vec<Range> = vec![];
    let mut current = None;
    for (i, s) in sections.into_iter().enumerate() {
        let s = s.unwrap_or(first);
        let n = used.entry(s).or_insert(0);
        if current != Some(s) {
            out.push(Range { from: i, start: Some(old[s].first() + *n), ..old[s].clone() });
            current = Some(s);
        }
        *n += 1;
    }
    out
}

/// Ranges that keep each listed page's exact label, for pages taken out of a document.
pub fn keep_exact(old: &[Range], pages: &[usize]) -> Vec<Range> {
    let mut out: Vec<Range> = vec![];
    let mut previous: Option<(usize, usize)> = None;
    for (i, &p) in pages.iter().enumerate() {
        let s = old.iter().rposition(|r| r.from <= p).unwrap_or(0);
        if previous != Some((s, p.wrapping_sub(1))) {
            let r = &old[s];
            out.push(Range { from: i, start: Some(r.first() + (p - r.from) as i64), ..r.clone() });
        }
        previous = Some((s, p));
    }
    out
}

/// Keeps labels sensible after the page list changed from `before` to the current one.
pub(crate) fn follow(tx: &mut Tx, before: &[ObjectId], old: Option<Vec<Range>>) -> Result<()> {
    let Some(old) = old else { return Ok(()) };
    let index: HashMap<ObjectId, usize> = before.iter().enumerate().map(|(i, p)| (*p, i)).collect();
    let order: Vec<Option<usize>> = st::pages(tx).iter().map(|p| index.get(p).copied()).collect();
    set(tx, &remap(&old, &order))
}
