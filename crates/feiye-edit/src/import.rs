//! Copying pages, within a document or from another one.
//!
//! Only what the pages need comes along. References to pages that are not copied, to the
//! page tree or to the structure tree are cut, otherwise one page would drag in the file.

use crate::dest::Resolver;
use crate::fields;
use crate::outline::{self, Item};
use crate::tree::{inherited_raw, materialise};
use crate::util::annots;
use lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, Tx};
use std::collections::{HashMap, HashSet, VecDeque};

/// Another document to copy from, with lookups shared by all copies made from it.
pub struct Source<'a> {
    pub doc: &'a Document,
    pub pages: Vec<ObjectId>,
    resolver: Resolver<'a>,
    pub(crate) outline: Vec<Item>,
}

impl<'a> Source<'a> {
    pub fn new(doc: &'a Document) -> Source<'a> {
        let resolver = Resolver::new(doc);
        Source { doc, pages: st::pages(doc), outline: outline::read(&resolver), resolver }
    }
}

pub struct Importer<'s, 'a> {
    src: &'s Source<'a>,
    /// Source object to copy. Shared resources are copied once however many pages use them.
    map: HashMap<ObjectId, ObjectId>,
    /// Objects that belong to one page copy: annotations and form fields.
    owned: HashSet<ObjectId>,
    pages: HashMap<ObjectId, ObjectId>,
    /// Field nodes with a widget on a copied page; other kids are left behind.
    keep: HashSet<ObjectId>,
    dropped: HashSet<ObjectId>,
    queue: VecDeque<(ObjectId, ObjectId)>,
}

impl<'s, 'a> Importer<'s, 'a> {
    pub fn new(src: &'s Source<'a>) -> Self {
        Importer {
            src,
            map: HashMap::new(),
            owned: HashSet::new(),
            pages: HashMap::new(),
            keep: HashSet::new(),
            dropped: HashSet::new(),
            queue: VecDeque::new(),
        }
    }

    /// Copies pages (a page may be listed more than once). The new pages have no parent yet;
    /// pass them to `Tree::reorder`. With `interactive` false, links, comments and fields stay behind.
    pub fn pages(&mut self, tx: &mut Tx, which: &[usize], interactive: bool) -> Result<Vec<ObjectId>> {
        let mut out = vec![None; which.len()];
        let mut todo: Vec<usize> = (0..which.len()).collect();
        while !todo.is_empty() {
            // A second copy of a page needs its own annotations, so it goes into another round.
            let mut seen = HashSet::new();
            let (now, later) = todo.into_iter().partition(|i| seen.insert(which[*i]));
            self.round(tx, which, now, interactive, &mut out)?;
            todo = later;
        }
        Ok(out.into_iter().flatten().collect())
    }

    fn round(&mut self, tx: &mut Tx, which: &[usize], now: Vec<usize>, interactive: bool, out: &mut [Option<ObjectId>]) -> Result<()> {
        let doc = self.src.doc;
        for id in self.owned.drain() {
            self.map.remove(&id);
        }
        self.keep.clear();
        self.dropped.clear();
        let mut jobs = vec![];
        for i in now {
            let old = *self.src.pages.get(which[i]).ok_or_else(|| Error::NotFound(format!("There is no page {}.", which[i] + 1)))?;
            let new = tx.reserve();
            self.pages.insert(old, new);
            out[i] = Some(new);
            jobs.push((old, new));
        }
        let mut roots = vec![];
        if interactive {
            for (old, _) in &jobs {
                for w in fields::widgets(doc, *old) {
                    let chain = fields::chain(doc, w);
                    if let Some(root) = chain.last() {
                        if !roots.contains(root) {
                            roots.push(*root);
                        }
                    }
                    self.owned.extend(&chain);
                    self.keep.extend(chain);
                }
                for a in annots(doc, *old) {
                    let Some(d) = st::as_dict(st::resolve(doc, &a)) else { continue };
                    let dead_link = st::name(doc, d, "Subtype").as_deref() == Some("Link") && self.is_dead_link(d);
                    if let Ok(id) = a.as_reference() {
                        self.owned.insert(id);
                        if dead_link {
                            self.dropped.insert(id);
                        }
                    }
                }
            }
        }
        for (old, new) in jobs {
            let mut page = doc.get_dictionary(old).cloned().unwrap_or_default();
            for key in ["Resources", "MediaBox", "CropBox", "Rotate"] {
                if let Some(v) = inherited_raw(doc, old, key) {
                    page.set(key, v);
                }
            }
            for key in ["Parent", "StructParents", "B", "Annots", "Thumb"] {
                page.remove(key.as_bytes());
            }
            page.set("Type", st::name_object("Page"));
            let mut page = self.translate(tx, Object::Dictionary(page));
            if interactive {
                let mut list = vec![];
                for a in annots(doc, old) {
                    let id = match a {
                        Object::Reference(id) => match self.reference(tx, id) {
                            Object::Reference(id) => id,
                            _ => continue,
                        },
                        Object::Dictionary(d) if !self.is_dead_link(&d) => {
                            let d = self.object(tx, None, Object::Dictionary(d));
                            tx.add(d)
                        }
                        _ => continue,
                    };
                    list.push(id);
                }
                self.drain(tx);
                for id in &list {
                    if let Ok(d) = tx.dict_mut(*id) {
                        d.set("P", new);
                    }
                }
                if let (Object::Dictionary(d), false) = (&mut page, list.is_empty()) {
                    d.set("Annots", crate::util::refs(&list));
                }
            }
            tx.set(new, page);
            materialise(tx, new)?;
        }
        self.drain(tx);
        self.attach_fields(tx, &roots)?;
        self.attach_layers(tx)
    }

    fn is_dead_link(&self, d: &Dictionary) -> bool {
        let r = &self.src.resolver;
        let is_local = d.has(b"Dest") || st::dict(r.doc, d, "A").and_then(|a| st::name(r.doc, a, "S")).as_deref() == Some("GoTo");
        is_local && !r.local(d).is_some_and(|t| self.pages.contains_key(&self.src.pages[t.page]))
    }

    /// Copies any value, bringing what it refers to.
    pub fn value(&mut self, tx: &mut Tx, o: &Object) -> Object {
        let o = self.translate(tx, o.clone());
        self.drain(tx);
        o
    }

    fn drain(&mut self, tx: &mut Tx) {
        while let Some((old, new)) = self.queue.pop_front() {
            if let Ok(o) = self.src.doc.get_object(old) {
                let o = self.object(tx, Some(old), o.clone());
                tx.set(new, o);
            }
        }
    }

    fn reference(&mut self, tx: &mut Tx, id: ObjectId) -> Object {
        if let Some(new) = self.pages.get(&id).or_else(|| self.map.get(&id)) {
            return (*new).into();
        }
        if self.dropped.contains(&id) {
            return Object::Null;
        }
        let Ok(o) = self.src.doc.get_object(id) else { return Object::Null };
        let kind = st::as_dict(o).and_then(|d| d.get_type().ok()).unwrap_or_default();
        if matches!(kind, b"Page" | b"Pages" | b"Catalog" | b"StructElem" | b"StructTreeRoot") {
            return Object::Null;
        }
        let new = tx.reserve();
        self.map.insert(id, new);
        self.queue.push_back((id, new));
        new.into()
    }

    fn translate(&mut self, tx: &mut Tx, o: Object) -> Object {
        match o {
            Object::Reference(id) => self.reference(tx, id),
            Object::Array(a) => Object::Array(a.into_iter().map(|o| self.translate(tx, o)).collect()),
            Object::Dictionary(d) => Object::Dictionary(self.dictionary(tx, d)),
            Object::Stream(mut s) => {
                s.dict = self.dictionary(tx, s.dict);
                Object::Stream(s)
            }
            o => o,
        }
    }
    fn dictionary(&mut self, tx: &mut Tx, d: Dictionary) -> Dictionary {
        let mut out = Dictionary::new();
        for (k, v) in d.iter() {
            let v = self.translate(tx, v.clone());
            if !matches!(v, Object::Null) {
                out.set(k.clone(), v);
            }
        }
        out
    }

    /// One top-level object, with the fix-ups fields and links need.
    fn object(&mut self, tx: &mut Tx, id: Option<ObjectId>, mut o: Object) -> Object {
        if let Object::Dictionary(d) = &mut o {
            let doc = self.src.doc;
            if st::name(doc, d, "Subtype").as_deref() == Some("Link") {
                // Named destinations live in the source's catalog: spell them out.
                if let Some(t) = self.src.resolver.local(d) {
                    d.remove(b"A");
                    d.set("Dest", t.array);
                }
            }
            d.remove(b"StructParent");
            if let Some(id) = id.filter(|id| self.keep.contains(id)) {
                if let Some(kids) = st::array(doc, d, "Kids") {
                    let kids: Vec<Object> =
                        kids.iter().filter(|k| k.as_reference().is_ok_and(|k| self.keep.contains(&k))).cloned().collect();
                    d.set("Kids", kids);
                }
                // A signature covers the file it was made in; the copy would only look forged.
                if fields::is_signature(doc, &fields::chain(doc, id)) {
                    d.remove(b"V");
                    d.remove(b"Lock");
                }
            }
        }
        self.translate(tx, o)
    }

    fn attach_fields(&mut self, tx: &mut Tx, roots: &[ObjectId]) -> Result<()> {
        if roots.is_empty() {
            return Ok(());
        }
        let doc = self.src.doc;
        let form = fields::acro_form(doc).cloned().unwrap_or_default();
        let new_roots: Vec<ObjectId> = roots.iter().filter_map(|r| self.map.get(r).copied()).collect();
        // Defaults the fields inherited from the old form.
        for key in ["DA", "Q"] {
            let Some(v) = st::get(doc, &form, key).cloned() else { continue };
            for r in &new_roots {
                let d = tx.dict_mut(*r)?;
                if !d.has(key.as_bytes()) {
                    d.set(key, v.clone());
                }
            }
        }
        let target = fields::form_id(tx)?;
        if let Some(dr) = st::dict(doc, &form, "DR") {
            let mut ours = fields::acro_form(tx).and_then(|f| st::dict(tx, f, "DR")).cloned().unwrap_or_default();
            let mut changed = false;
            for (category, entries) in dr.iter() {
                let Some(entries) = st::as_dict(st::resolve(doc, entries)) else { continue };
                let key = String::from_utf8_lossy(category).into_owned();
                let mut merged = st::dict(tx, &ours, &key).cloned().unwrap_or_default();
                for (name, v) in entries.iter().filter(|(n, _)| !merged.has(n)).map(|(n, v)| (n.clone(), v.clone())).collect::<Vec<_>>() {
                    merged.set(name, self.value(tx, &v));
                    changed = true;
                }
                ours.set(category.clone(), merged);
            }
            if changed {
                tx.dict_mut(target)?.set("DR", ours);
            }
        }
        if let Some(b @ Object::Boolean(true)) = st::get(doc, &form, "NeedAppearances") {
            tx.dict_mut(target)?.set("NeedAppearances", b.clone());
        }
        let all: Vec<ObjectId> = self.keep.iter().filter_map(|id| self.map.get(id).copied()).collect();
        fields::register(tx, &new_roots, &all, calculated(doc, &self.map))
    }

    /// Layers only work when the catalog lists them.
    fn attach_layers(&mut self, tx: &mut Tx) -> Result<()> {
        let is_layer = |id: &ObjectId| self.src.doc.get_dictionary(*id).is_ok_and(|d| d.has_type(b"OCG"));
        let mut layers: Vec<(ObjectId, ObjectId)> = self.map.iter().map(|(a, b)| (*a, *b)).filter(|(a, _)| is_layer(a)).collect();
        layers.sort_unstable();
        crate::layers::register(tx, self.src.doc, &layers)
    }
}

/// Copies of the fields that calculate, in the order they do.
fn calculated(doc: &Document, map: &HashMap<ObjectId, ObjectId>) -> Vec<Object> {
    let order = fields::acro_form(doc).and_then(|f| st::array(doc, f, "CO"));
    order.into_iter().flatten().filter_map(|o| Some((*map.get(&o.as_reference().ok()?)?).into())).collect()
}

/// Copies pages inside one document. Content and resources are shared, annotations are not.
pub fn duplicate(tx: &mut Tx, which: &[ObjectId]) -> Result<Vec<ObjectId>> {
    // Fields that span several of the copied pages stay one field, so handle all at once.
    let mut map: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut keep: HashSet<ObjectId> = HashSet::new();
    let mut signatures: HashSet<ObjectId> = HashSet::new();
    let mut roots: Vec<ObjectId> = vec![];
    let mut pages = vec![];
    for &page in which {
        materialise(tx, page)?;
        let mut d = tx.get_dictionary(page).map_err(Error::pdf)?.clone();
        for key in ["Parent", "StructParents", "B", "Thumb"] {
            d.remove(key.as_bytes());
        }
        for w in fields::widgets(tx, page) {
            let chain = fields::chain(tx, w);
            if fields::is_signature(tx, &chain) {
                signatures.extend(&chain);
            }
            if let Some(root) = chain.last() {
                if !roots.contains(root) {
                    roots.push(*root);
                }
            }
            for id in chain {
                keep.insert(id);
                map.entry(id).or_insert_with(|| tx.reserve());
            }
        }
        let mut list = vec![];
        for a in annots(tx, page) {
            let new = match &a {
                Object::Reference(id) if tx.has_object(*id) => *map.entry(*id).or_insert_with(|| tx.reserve()),
                Object::Dictionary(d) => tx.add(d.clone()),
                _ => continue,
            };
            list.push(new);
        }
        if !list.is_empty() {
            d.set("Annots", crate::util::refs(&list));
        }
        let new = tx.add(d);
        pages.push((new, list));
    }
    // Appearances are edited in place by some tools, so each copy gets its own.
    let owners: Vec<ObjectId> = map.keys().copied().collect();
    for id in owners {
        for ap in appearance_streams(tx, id) {
            map.entry(ap).or_insert_with(|| tx.reserve());
        }
    }
    for (&old, &new) in &map {
        let mut o = tx.get_object(old).map_err(Error::pdf)?.clone();
        if let Object::Dictionary(d) = &mut o {
            d.remove(b"StructParent");
            if keep.contains(&old) {
                if let Some(kids) = st::array(tx, d, "Kids") {
                    let kids: Vec<Object> =
                        kids.iter().filter(|k| k.as_reference().is_ok_and(|k| keep.contains(&k))).cloned().collect();
                    d.set("Kids", kids);
                }
                if signatures.contains(&old) {
                    d.remove(b"V");
                }
            }
        }
        crate::util::walk_mut(&mut o, &mut |o| {
            if let Object::Reference(id) = o {
                *id = *map.get(id).unwrap_or(id);
            }
        });
        tx.set(new, o);
    }
    for (page, list) in &pages {
        for id in list {
            tx.dict_mut(*id)?.set("P", *page);
        }
    }
    let copies = |ids: &[ObjectId]| ids.iter().map(|id| map[id]).collect::<Vec<_>>();
    let all = copies(&keep.iter().copied().collect::<Vec<_>>());
    let order = calculated(tx, &map);
    fields::register(tx, &copies(&roots), &all, order)?;
    Ok(pages.into_iter().map(|(p, _)| p).collect())
}

fn appearance_streams(doc: &Document, annot: ObjectId) -> Vec<ObjectId> {
    let Some(ap) = doc.get_dictionary(annot).ok().and_then(|d| st::dict(doc, d, "AP")) else { return vec![] };
    let mut out = vec![];
    for (_, v) in ap.iter() {
        let states: Vec<&Object> = match st::resolve(doc, v) {
            Object::Dictionary(d) => d.iter().map(|(_, v)| v).collect(),
            _ => vec![v],
        };
        out.extend(states.iter().filter_map(|o| o.as_reference().ok()).filter(|id| {
            matches!(doc.get_object(*id), Ok(Object::Stream(_)))
        }));
    }
    out
}

/// Gives `target` the look of `donor` while its links, comments and bookmarks stay.
pub fn replace_content(tx: &mut Tx, target: ObjectId, donor: ObjectId) -> Result<()> {
    let new = tx.get_dictionary(donor).map_err(Error::pdf)?.clone();
    let old = tx.get_dictionary(target).map_err(Error::pdf)?.clone();
    let mut page = new;
    for key in ["Parent", "Annots", "Tabs", "AA", "Dur", "Trans"] {
        page.remove(key.as_bytes());
        if let Ok(v) = old.get(key.as_bytes()) {
            page.set(key, v.clone());
        }
    }
    tx.set(target, page);
    tx.remove(donor);
    Ok(())
}
