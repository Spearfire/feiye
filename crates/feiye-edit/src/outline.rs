//! Bookmarks.

use crate::dest::{page_dest, url_target, Resolver, Target};
use crate::util::{id_string, parse_id};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use feiye_core::{Color, Error, Result};
use feiye_doc::{structure as st, text, Tx};
use std::collections::HashSet;

const MAX_DEPTH: usize = 64;
const MAX_ITEMS: usize = 200_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub color: Option<Color>,
    pub open: bool,
    pub children: Vec<Item>,
    /// The bookmark this came from. Sending it back keeps details the other fields cannot
    /// express, such as zoom levels and links into other files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

pub fn get(doc: &Document) -> Vec<Item> {
    if doc.catalog().is_ok_and(|c| c.has(b"Outlines")) { read(&Resolver::new(doc)) } else { vec![] }
}
pub(crate) fn read(r: &Resolver) -> Vec<Item> {
    let root = r.doc.catalog().ok().and_then(|c| st::dict(r.doc, c, "Outlines"));
    root.map_or(vec![], |root| level(r, root, &mut HashSet::new(), 0))
}

fn level(r: &Resolver, parent: &Dictionary, seen: &mut HashSet<ObjectId>, depth: usize) -> Vec<Item> {
    let mut out = vec![];
    let mut next = parent.get(b"First").and_then(Object::as_reference).ok();
    while let Some(id) = next {
        if seen.len() >= MAX_ITEMS || !seen.insert(id) {
            break;
        }
        let Ok(d) = r.doc.get_dictionary(id) else { break };
        let children = if depth < MAX_DEPTH { level(r, d, seen, depth + 1) } else { vec![] };
        out.push(Item { children, id: Some(id_string(id)), ..facts(r, d) });
        next = d.get(b"Next").and_then(Object::as_reference).ok();
    }
    out
}

/// Everything about one bookmark except its place in the tree.
fn facts(r: &Resolver, d: &Dictionary) -> Item {
    let (page, y, url) = match r.target(d) {
        Some(Target::Page { page, y }) => (Some(page), y, None),
        Some(Target::Url { url }) => (None, None, Some(url)),
        _ => (None, None, None),
    };
    let flags = st::int(r.doc, d, "F").unwrap_or(0);
    let color = st::get(r.doc, d, "C").and_then(|c| Color::from_components(&st::numbers(r.doc, c)));
    Item {
        title: st::text(r.doc, d, "Title").unwrap_or_default(),
        page,
        y,
        url,
        bold: flags & 2 != 0,
        italic: flags & 1 != 0,
        color: color.filter(|c| *c != Color::BLACK),
        open: st::int(r.doc, d, "Count").unwrap_or(0) > 0,
        children: vec![],
        id: None,
    }
}

/// Replaces the whole outline. Items that carry an `id` reuse that bookmark's object.
pub fn set(tx: &mut Tx, items: &[Item]) -> Result<()> {
    if items.is_empty() {
        if tx.catalog().map_err(Error::pdf)?.has(b"Outlines") {
            tx.catalog_mut()?.remove(b"Outlines");
        }
        return Ok(());
    }
    check(items, 0)?;
    // Which stored targets still say what the caller wants?
    let mut reuse: Vec<Option<Dictionary>> = vec![];
    {
        let r = Resolver::new(tx);
        collect_reuse(&r, items, &mut reuse);
    }
    let catalog = tx.catalog_id()?;
    let root = tx.child(catalog, "Outlines", dictionary! { "Type" => "Outlines" })?;
    let mut w = Writer { reuse: reuse.into_iter(), used: HashSet::from([root]) };
    let (first, last, visible) = w.level(tx, root, items)?;
    let mut d = tx.get_dictionary(root).map_err(Error::pdf)?.clone();
    d.set("First", first);
    d.set("Last", last);
    d.set("Count", visible);
    if tx.get_dictionary(root).ok() != Some(&d) {
        tx.set(root, d);
    }
    Ok(())
}

fn check(items: &[Item], depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(Error::Invalid("Bookmarks are nested too deeply.".into()));
    }
    items.iter().try_for_each(|i| check(&i.children, depth + 1))
}

fn collect_reuse(r: &Resolver, items: &[Item], out: &mut Vec<Option<Dictionary>>) {
    for i in items {
        let old = i.id.as_deref().and_then(parse_id).and_then(|id| r.doc.get_dictionary(id).ok());
        let keep = old.filter(|d| d.has(b"Title")).filter(|d| {
            let f = facts(r, d);
            f.page == i.page && f.y == i.y && f.url == i.url
        });
        out.push(keep.cloned());
        collect_reuse(r, &i.children, out);
    }
}

struct Writer {
    reuse: std::vec::IntoIter<Option<Dictionary>>,
    used: HashSet<ObjectId>,
}

impl Writer {
    /// Returns first, last and the number of items visible when this level is open.
    fn level(&mut self, tx: &mut Tx, parent: ObjectId, items: &[Item]) -> Result<(ObjectId, ObjectId, i64)> {
        let ids: Vec<ObjectId> = items
            .iter()
            .map(|i| {
                let old = i.id.as_deref().and_then(parse_id);
                let old = old.filter(|id| {
                    tx.get_dictionary(*id).is_ok_and(|d| d.has(b"Title") && !d.has(b"Type")) && self.used.insert(*id)
                });
                old.unwrap_or_else(|| tx.reserve())
            })
            .collect();
        let mut visible = items.len() as i64;
        for (n, item) in items.iter().enumerate() {
            let kept = self.reuse.next().flatten();
            let mut d = Dictionary::new();
            d.set("Title", text::string(&item.title));
            d.set("Parent", parent);
            if n > 0 {
                d.set("Prev", ids[n - 1]);
            }
            if let Some(next) = ids.get(n + 1) {
                d.set("Next", *next);
            }
            if !item.children.is_empty() {
                let (first, last, below) = self.level(tx, ids[n], &item.children)?;
                d.set("First", first);
                d.set("Last", last);
                d.set("Count", if item.open { below } else { -below });
                visible += if item.open { below } else { 0 };
            }
            match kept {
                Some(old) => {
                    for k in ["Dest", "A", "SE"] {
                        if let Ok(v) = old.get(k.as_bytes()) {
                            d.set(k, v.clone());
                        }
                    }
                }
                None => target(tx, &mut d, item)?,
            }
            if let Some(c) = item.color {
                d.set("C", c.rgb().map(st::real).to_vec());
            }
            let flags = item.italic as i64 | (item.bold as i64) << 1;
            if flags != 0 {
                d.set("F", flags);
            }
            if tx.get_dictionary(ids[n]).ok() != Some(&d) {
                tx.set(ids[n], d);
            }
        }
        Ok((ids[0], ids[ids.len() - 1], visible))
    }
}

fn target(tx: &Tx, d: &mut Dictionary, item: &Item) -> Result<()> {
    if let Some(page) = item.page {
        d.set("Dest", page_dest(tx, page, item.y)?);
    } else if let Some(url) = item.url.as_deref().filter(|u| !u.trim().is_empty()) {
        crate::dest::write_target(tx, d, &url_target(url))?;
    }
    Ok(())
}

/// Maps page numbers. Bookmarks whose page is gone disappear, unless they still hold others.
pub fn remap(items: Vec<Item>, map: &impl Fn(usize) -> Option<usize>) -> Vec<Item> {
    items
        .into_iter()
        .filter_map(|mut i| {
            i.children = remap(std::mem::take(&mut i.children), map);
            if let Some(p) = i.page {
                i.page = map(p);
                if i.page.is_none() {
                    i.y = None;
                    // The old target must not be kept for a page that no longer exists.
                    i.id = None;
                    if i.children.is_empty() {
                        return None;
                    }
                }
            }
            Some(i)
        })
        .collect()
}

/// Forgets which file the items came from, before writing them into another one.
pub fn detach(items: &mut [Item]) {
    for i in items {
        i.id = None;
        detach(&mut i.children);
    }
}

/// First page an item leads to, looking into its children.
pub fn first_page(item: &Item) -> Option<usize> {
    item.page.or_else(|| item.children.iter().find_map(first_page))
}
