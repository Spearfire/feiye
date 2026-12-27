//! The page tree. Reordering touches only the nodes and pages that actually change, so
//! deleting one page of a 5000-page file stays a small edit.

use crate::util::refs;
use lopdf::{dictionary, Object, ObjectId};
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, Tx};
use std::collections::{HashMap, HashSet};

const INHERITED: [&str; 4] = ["Resources", "MediaBox", "CropBox", "Rotate"];
const MAX_DEPTH: usize = 256;

enum Kid {
    Node(usize),
    /// A run of neighbouring pages.
    Run(usize),
}
struct Node {
    id: ObjectId,
    kids: Vec<Kid>,
}

pub struct Tree {
    nodes: Vec<Node>,
    /// Owning node of each run, runs in document order.
    runs: Vec<usize>,
    /// Page and the run it lives in, in document order.
    pub pages: Vec<ObjectId>,
    home: HashMap<ObjectId, usize>,
}

impl Tree {
    /// Reads the tree in the order `structure::pages` reports, repairing pages that are listed
    /// twice or carry a wrong `/Parent` (inheritance would go astray otherwise).
    pub fn load(tx: &mut Tx) -> Result<Tree> {
        let root = tx.catalog().map_err(Error::pdf)?.get(b"Pages").and_then(Object::as_reference).map_err(Error::pdf)?;
        let mut t = Tree { nodes: vec![], runs: vec![], pages: vec![], home: HashMap::new() };
        t.visit(tx, root, None, &mut HashSet::new(), 0)?;
        Ok(t)
    }

    fn visit(
        &mut self,
        tx: &mut Tx,
        id: ObjectId,
        parent: Option<ObjectId>,
        seen: &mut HashSet<ObjectId>,
        depth: usize,
    ) -> Result<usize> {
        seen.insert(id);
        fix_parent(tx, id, parent)?;
        let me = self.nodes.len();
        self.nodes.push(Node { id, kids: vec![] });
        let kids = tx.get_dictionary(id).ok().and_then(|d| st::array(tx, d, "Kids")).cloned().unwrap_or_default();
        for kid in kids {
            let Ok(kid) = kid.as_reference() else { continue };
            let found = tx.get_dictionary(kid).ok();
            let kind = found.and_then(|d| d.get_type().ok().map(<[u8]>::to_vec));
            let kind = match (kind, found.map(|d| d.has(b"Kids"))) {
                // Some writers forget to say what a node is.
                (None, Some(has_kids)) => {
                    let kind = if has_kids { "Pages" } else { "Page" };
                    tx.dict_mut(kid)?.set("Type", st::name_object(kind));
                    Some(kind.as_bytes().to_vec())
                }
                (kind, _) => kind,
            };
            match kind.as_deref() {
                Some(b"Pages") => {
                    if depth < MAX_DEPTH && !seen.contains(&kid) {
                        let n = self.visit(tx, kid, Some(id), seen, depth + 1)?;
                        self.nodes[me].kids.push(Kid::Node(n));
                    }
                }
                Some(b"Page") | None => {
                    let page = if kind.is_none() {
                        // Viewers show a blank page for a missing one; make it a real one.
                        tx.set(kid, dictionary! { "Type" => "Page", "Parent" => id });
                        kid
                    } else if self.home.contains_key(&kid) {
                        let copy = tx.get_dictionary(kid).map_err(Error::pdf)?.clone();
                        tx.add(copy)
                    } else {
                        kid
                    };
                    fix_parent(tx, page, Some(id))?;
                    let run = match self.nodes[me].kids.last() {
                        Some(Kid::Run(r)) => *r,
                        _ => {
                            self.runs.push(me);
                            self.nodes[me].kids.push(Kid::Run(self.runs.len() - 1));
                            self.runs.len() - 1
                        }
                    };
                    self.pages.push(page);
                    self.home.insert(page, run);
                }
                Some(_) => {}
            }
        }
        Ok(me)
    }

    /// Writes the tree back with pages in `order`. Pages in `moved` (and pages the tree has
    /// never seen) join their new neighbours; all others stay with their parent.
    pub fn reorder(mut self, tx: &mut Tx, order: &[ObjectId], moved: &HashSet<ObjectId>) -> Result<()> {
        if order.is_empty() {
            return Err(Error::Invalid("A document needs at least one page.".into()));
        }
        if self.runs.is_empty() {
            self.runs.push(0);
            self.nodes[0].kids.push(Kid::Run(0));
        }
        let stays = |p: &ObjectId| (!moved.contains(p)).then(|| self.home.get(p).copied()).flatten();
        let mut run = order.iter().find_map(stays).unwrap_or(0);
        let mut content: Vec<Vec<ObjectId>> = vec![vec![]; self.runs.len()];
        for p in order {
            run = stays(p).map_or(run, |r| r.max(run));
            content[run].push(*p);
        }
        // Inherited attributes must be copied down before any parent changes.
        for (r, pages) in content.iter().enumerate() {
            let node = self.nodes[self.runs[r]].id;
            for &p in pages {
                let parent = tx.get_dictionary(p).ok().and_then(|d| d.get(b"Parent").and_then(Object::as_reference).ok());
                if parent != Some(node) {
                    materialise(tx, p)?;
                }
            }
        }
        for (r, pages) in content.iter().enumerate() {
            let node = self.nodes[self.runs[r]].id;
            for &p in pages {
                fix_parent(tx, p, Some(node))?;
            }
        }
        self.write(tx, 0, &content)?;
        Ok(())
    }

    /// Returns the number of pages below `node`.
    fn write(&self, tx: &mut Tx, node: usize, content: &[Vec<ObjectId>]) -> Result<usize> {
        let mut kids = vec![];
        let mut count = 0;
        for k in &self.nodes[node].kids {
            match *k {
                Kid::Run(r) => {
                    kids.extend(refs(&content[r]));
                    count += content[r].len();
                }
                Kid::Node(n) => {
                    let c = self.write(tx, n, content)?;
                    if c > 0 {
                        kids.push(Object::Reference(self.nodes[n].id));
                        count += c;
                    }
                }
            }
        }
        let id = self.nodes[node].id;
        let d = tx.get_dictionary(id).map_err(Error::pdf)?;
        let same = st::array(tx, d, "Kids") == Some(&kids) && st::int(tx, d, "Count") == Some(count as i64);
        if !same && (count > 0 || node == 0) {
            let d = tx.dict_mut(id)?;
            d.set("Kids", kids);
            d.set("Count", count as i64);
        }
        Ok(count)
    }
}

fn fix_parent(tx: &mut Tx, id: ObjectId, parent: Option<ObjectId>) -> Result<()> {
    let Some(parent) = parent else { return Ok(()) };
    let now = tx.get_dictionary(id).ok().and_then(|d| d.get(b"Parent").ok()).cloned();
    if now != Some(Object::Reference(parent)) {
        tx.dict_mut(id)?.set("Parent", parent);
    }
    Ok(())
}

/// Copies inherited attributes onto the page so it can live under any parent.
pub fn materialise(tx: &mut Tx, page: ObjectId) -> Result<()> {
    for key in INHERITED {
        if tx.get_dictionary(page).map_err(Error::pdf)?.has(key.as_bytes()) {
            continue;
        }
        let value = inherited_raw(tx, page, key).or_else(|| match key {
            "MediaBox" => Some(st::rect_object(&feiye_core::Rect::new(0.0, 0.0, 612.0, 792.0))),
            "Resources" => Some(Object::Dictionary(Default::default())),
            _ => None,
        });
        if let Some(v) = value {
            tx.dict_mut(page)?.set(key, v);
        }
    }
    Ok(())
}

/// Like `structure::inherited`, but keeps a reference a reference so nothing is duplicated.
pub fn inherited_raw(doc: &lopdf::Document, page: ObjectId, key: &str) -> Option<Object> {
    let mut node = doc.get_dictionary(page).ok()?;
    for _ in 0..64 {
        if st::get(doc, node, key).is_some() {
            return node.get(key.as_bytes()).ok().cloned();
        }
        node = st::dict(doc, node, "Parent")?;
    }
    None
}
