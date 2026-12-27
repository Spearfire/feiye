//! Accessibility tags: what is a heading, a paragraph, a table or a picture, and in which
//! order to read it. The page looks the same; only its content is wrapped in marks that a
//! tree of elements refers to.

use crate::doc_model::{Block, Model};
use crate::layout::{self, Pictures};
use crate::Progress;
use feiye_core::{Error, Matrix, PageGeometry, Point, Rect, Result};
use feiye_doc::{structure as st, text, Tx};
use feiye_render::{Engine, RenderDoc};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Reads the pages and works out their structure. The slow part; changes nothing.
pub fn plan(engine: &Arc<Engine>, view: &RenderDoc, doc: &Document, progress: Progress) -> Result<Model> {
    let pages: Vec<usize> = (0..st::pages(doc).len()).collect();
    layout::build(engine, view, doc, &pages, Pictures::Places, progress)
}

pub fn is_tagged(doc: &Document) -> bool {
    doc.catalog().ok().and_then(|c| st::dict(doc, c, "StructTreeRoot")).is_some_and(|r| {
        st::get(doc, r, "K").is_some_and(|k| k.as_array().map_or(true, |a| !a.is_empty()))
    })
}

/// Where a piece of content belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Target {
    /// Index into the page's blocks; one past the end for text no block claims.
    block: usize,
    cell: Option<(usize, usize)>,
    /// Index into the page's links.
    link: Option<usize>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mark {
    Content(Target),
    /// Lines, backgrounds, running heads: nothing to read out.
    Artifact,
}

/// Something interactive on the page.
struct Widget {
    id: ObjectId,
    /// "Link", "Form" or "Annot".
    kind: &'static str,
    rect: Rect,
    url: Option<String>,
    /// A link to another place in the document.
    inside: bool,
}

struct PagePlan<'a> {
    blocks: &'a [Block],
    /// Blocks that repeat on most pages.
    running: HashSet<usize>,
    links: Vec<Rect>,
}

/// Writes the tags. An existing tree is replaced.
pub fn apply(tx: &mut Tx, model: &Model, language: &str) -> Result<usize> {
    let pages = st::pages(tx);
    if pages.len() != model.pages.len() {
        return Err(Error::Invalid("The document changed meanwhile. Try again.".into()));
    }
    forget_old(tx)?;
    let running = running_heads(model);
    let root = tx.reserve();
    let document = tx.reserve();
    let mut tree = Tree { document, parents: BTreeMap::new(), next: pages.len() as i64, kids: vec![], level: 0, count: 0 };
    for (i, (&id, page)) in pages.iter().zip(&model.pages).enumerate() {
        let g = st::geometry(tx, id);
        let widgets = widgets(tx, id, &g);
        let plan = PagePlan {
            blocks: &page.blocks,
            running: running[i].clone(),
            links: widgets.iter().filter(|w| w.kind == "Link").map(|w| w.rect).collect(),
        };
        let marks = rewrite(tx, id, &g, &plan)?;
        tree.page(tx, id, i as i64, &g, &plan, &marks, &widgets)?;
        let d = tx.dict_mut(id)?;
        d.set("StructParents", i as i64);
        d.set("Tabs", "S");
    }
    let nums: Vec<Object> = tree.parents.into_iter().flat_map(|(k, v)| [k.into(), v]).collect();
    let parents = tx.add(dictionary! { "Nums" => nums });
    tx.set(document, dictionary! { "Type" => "StructElem", "S" => "Document", "P" => root, "K" => tree.kids });
    tx.set(
        root,
        dictionary! { "Type" => "StructTreeRoot", "K" => vec![Object::from(document)], "ParentTree" => parents,
        "ParentTreeNextKey" => tree.next },
    );
    let mut view = st::dict(tx, tx.catalog().map_err(Error::pdf)?, "ViewerPreferences").cloned().unwrap_or_default();
    view.set("DisplayDocTitle", true);
    let c = tx.catalog_mut()?;
    c.set("StructTreeRoot", root);
    c.set("MarkInfo", dictionary! { "Marked" => true });
    c.set("ViewerPreferences", view);
    set_language(tx, language)?;
    Ok(tree.count)
}

pub fn set_language(tx: &mut Tx, language: &str) -> Result<()> {
    let ok = !language.is_empty() && language.len() < 36 && language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !ok {
        return Err(Error::Invalid("Choose the language of the document.".into()));
    }
    tx.catalog_mut()?.set("Lang", Object::string_literal(language));
    Ok(())
}

fn forget_old(tx: &mut Tx) -> Result<()> {
    let has = |d: &Dictionary| d.has(b"StructParent") || d.has(b"StructParents");
    let ids: Vec<ObjectId> = tx
        .objects
        .iter()
        .filter(|(_, o)| match o {
            Object::Dictionary(d) => has(d),
            Object::Stream(s) => has(&s.dict),
            _ => false,
        })
        .map(|(id, _)| *id)
        .collect();
    for id in ids {
        let d = match tx.get_mut(id)? {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &mut s.dict,
            _ => continue,
        };
        d.remove(b"StructParent");
        d.remove(b"StructParents");
    }
    tx.catalog_mut()?.remove(b"StructTreeRoot");
    Ok(())
}

/// Page numbers and running titles: small text at the very top or bottom that comes back,
/// numbers aside, on most pages.
fn running_heads(model: &Model) -> Vec<HashSet<usize>> {
    let key = |p: &crate::doc_model::Page, b: &Block| -> Option<(bool, String)> {
        let Block::Paragraph(t) = b else { return None };
        let (top, bottom) = (t.rects.first()?.y0 > 0.9 * p.height, t.rects.last()?.y1 < 0.1 * p.height);
        if t.heading.is_some() || t.rects.len() > 2 || !(top || bottom) {
            return None;
        }
        let words: String = t.text().chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect();
        let mut short = String::new();
        // "9" and "10" are the same page number.
        words.chars().for_each(|c| if !(c == '#' && short.ends_with('#')) { short.push(c) });
        Some((top, short))
    };
    let mut seen: HashMap<(bool, String), usize> = HashMap::new();
    for p in &model.pages {
        let here: HashSet<_> = p.blocks.iter().filter_map(|b| key(p, b)).collect();
        here.into_iter().for_each(|k| *seen.entry(k).or_default() += 1);
    }
    let often = |k: &(bool, String)| seen[k] >= 3 && seen[k] * 2 >= model.pages.len();
    model
        .pages
        .iter()
        .map(|p| (0..p.blocks.len()).filter(|&i| key(p, &p.blocks[i]).as_ref().is_some_and(often)).collect())
        .collect()
}

fn widgets(doc: &Document, page: ObjectId, g: &PageGeometry) -> Vec<Widget> {
    let Ok(d) = doc.get_dictionary(page) else { return vec![] };
    let list = st::array(doc, d, "Annots").into_iter().flatten();
    list.filter_map(|a| {
        // Tags can only point at annotations that are objects of their own.
        let id = a.as_reference().ok()?;
        let a = doc.get_dictionary(id).ok()?;
        let kind = match st::name(doc, a, "Subtype")?.as_str() {
            "Link" => "Link",
            "Widget" => "Form",
            "Popup" => return None,
            _ => "Annot",
        };
        if st::int(doc, a, "F").unwrap_or(0) & 2 != 0 {
            return None;
        }
        let url = st::dict(doc, a, "A").and_then(|a| st::text(doc, a, "URI"));
        let inside = kind == "Link" && url.is_none();
        Some(Widget { id, kind, rect: g.to_display().apply_rect(&st::rect(doc, a, "Rect")?), url, inside })
    })
    .collect()
}

// ---- which block --------------------------------------------------------------

fn distance(r: &Rect, p: Point) -> f64 {
    let dx = (r.x0 - p[0]).max(p[0] - r.x1).max(0.0);
    let dy = (r.y0 - p[1]).max(p[1] - r.y1).max(0.0);
    dx.hypot(dy)
}

/// All places of a block, each with its table cell.
fn places(b: &Block) -> Vec<(Rect, Option<(usize, usize)>)> {
    match b {
        Block::Paragraph(p) => p.rects.iter().map(|r| (*r, None)).collect(),
        Block::Table(_, cells) => cells
            .iter()
            .enumerate()
            .flat_map(|(y, row)| row.iter().enumerate().filter_map(move |(x, r)| Some(((*r)?, Some((y, x))))))
            .collect(),
        Block::Picture { rect, .. } => vec![(*rect, None)],
    }
}

impl PagePlan<'_> {
    /// The block nearest to a point, if any is within `reach`.
    fn at(&self, p: Point, reach: f64) -> Option<Mark> {
        let mut best: Option<(f64, Target)> = None;
        for (i, b) in self.blocks.iter().enumerate() {
            for (r, cell) in places(b) {
                // Labels inside a chart are part of it, so a picture wins over nothing only.
                let d = distance(&r, p) + if matches!(b, Block::Picture { .. }) { 0.01 } else { 0.0 };
                if d <= reach && best.is_none_or(|b| d < b.0) {
                    best = Some((d, Target { block: i, cell, link: None }));
                }
            }
        }
        let mut t = best?.1;
        if self.running.contains(&t.block) {
            return Some(Mark::Artifact);
        }
        if !matches!(self.blocks[t.block], Block::Picture { .. }) {
            t.link = self.links.iter().position(|l| l.contains(p));
        }
        Some(Mark::Content(t))
    }
    fn picture(&self, r: &Rect) -> Option<Mark> {
        let c = [(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0];
        self.blocks.iter().enumerate().find_map(|(block, b)| match b {
            Block::Picture { rect, .. } if distance(rect, c) < 1.0 && r.width() <= rect.width() + 4.0 && r.height() <= rect.height() + 4.0 => {
                Some(Mark::Content(Target { block, cell: None, link: None }))
            }
            _ => None,
        })
    }
}

// ---- marking the content --------------------------------------------------------

#[derive(Clone)]
struct State {
    ctm: Matrix,
    size: f64,
    stretch: f64,
    leading: f64,
}

struct Writer<'a> {
    doc: &'a Document,
    res: &'a Dictionary,
    plan: &'a PagePlan<'a>,
    to_display: Matrix,
    now: State,
    stack: Vec<State>,
    text: Matrix,
    line: Matrix,
    /// The text position was set since the last text was shown.
    moved: bool,
    last: Option<Mark>,
    open: Option<Mark>,
    /// Marked sections the document came with: (kept, artifact).
    given: Vec<(bool, bool)>,
    path: Vec<Operation>,
    bounds: Option<Rect>,
    out: Vec<Operation>,
    marks: Vec<Target>,
}

/// Marks one page and returns what each mark (by number) belongs to.
fn rewrite(tx: &mut Tx, page: ObjectId, g: &PageGeometry, plan: &PagePlan) -> Result<Vec<Target>> {
    let data = tx.get_page_content_with_limit(page, crate::MAX_INFLATE).map_err(Error::pdf)?;
    let content = Content::decode(&data).map_err(Error::pdf)?;
    let empty = Dictionary::new();
    let (bytes, marks) = {
        let doc: &Document = tx;
        let res = st::inherited(doc, page, "Resources").and_then(|o| st::as_dict(st::resolve(doc, o))).unwrap_or(&empty);
        let mut w = Writer {
            doc,
            res,
            plan,
            to_display: g.to_display(),
            now: State { ctm: Matrix::IDENTITY, size: 1.0, stretch: 1.0, leading: 0.0 },
            stack: vec![],
            text: Matrix::IDENTITY,
            line: Matrix::IDENTITY,
            moved: true,
            last: None,
            open: None,
            given: vec![],
            path: vec![],
            bounds: None,
            out: vec![],
            marks: vec![],
        };
        content.operations.into_iter().for_each(|op| w.step(op));
        w.close();
        w.out.append(&mut w.path);
        (Content { operations: w.out }.encode().map_err(Error::pdf)?, w.marks)
    };
    let mut s = Stream::new(Dictionary::new(), bytes);
    let _ = s.compress();
    let id = tx.add(s);
    tx.dict_mut(page)?.set("Contents", id);
    Ok(marks)
}

impl Writer<'_> {
    fn close(&mut self) {
        if self.open.take().is_some() {
            self.out.push(Operation::new("EMC", vec![]));
        }
    }

    /// Everything written from here on belongs to `m`.
    fn mark(&mut self, m: Mark) {
        // What the document itself calls an artifact stays one.
        if self.given.iter().any(|g| g.0 && g.1) || self.open == Some(m) {
            return;
        }
        self.close();
        self.open = Some(m);
        self.out.push(match m {
            Mark::Artifact => Operation::new("BMC", vec!["Artifact".into()]),
            Mark::Content(t) => {
                self.marks.push(t);
                let tag = match self.plan.blocks.get(t.block) {
                    Some(Block::Picture { .. }) => "Figure",
                    _ if t.link.is_some() => "Link",
                    Some(Block::Table(..)) => "TD",
                    _ => "P",
                };
                let mcid = dictionary! { "MCID" => self.marks.len() as i64 - 1 };
                Operation::new("BDC", vec![tag.into(), mcid.into()])
            }
        });
    }

    fn next_line(&mut self, x: f64, y: f64) {
        self.line = Matrix([1.0, 0.0, 0.0, 1.0, x, y]).then(&self.line);
        self.text = self.line;
        self.moved = true;
    }

    fn show(&mut self) -> Mark {
        // Text that goes on where the last one ended belongs with it.
        if let (false, Some(m)) = (self.moved, self.last) {
            return m;
        }
        self.moved = false;
        let m = self.text.then(&self.now.ctm).then(&self.to_display);
        // A little into the first letter: its corner may touch the line above or the cell before.
        let p = m.apply([0.3 * self.now.size * self.now.stretch, 0.25 * self.now.size]);
        let o = m.apply([0.0, 0.0]);
        let height = {
            let up = m.apply([0.0, self.now.size]);
            (up[0] - o[0]).hypot(up[1] - o[1])
        };
        let none = Mark::Content(Target { block: self.plan.blocks.len(), cell: None, link: None });
        let found = self.plan.at(p, 1.5 * height).unwrap_or(none);
        self.last = Some(found);
        found
    }

    fn object(&mut self, op: &Operation) -> Mark {
        let object = op.operands.first().and_then(|o| o.as_name().ok()).and_then(|n| {
            let o = st::dict(self.doc, self.res, "XObject")?.get(n).ok()?;
            st::resolve(self.doc, o).as_stream().ok()
        });
        let form = object.filter(|s| st::name(self.doc, &s.dict, "Subtype").as_deref() == Some("Form"));
        let m = self.now.ctm.then(&self.to_display);
        let Some(form) = form else {
            return self.plan.picture(&m.apply_rect(&Rect::new(0.0, 0.0, 1.0, 1.0))).unwrap_or(Mark::Artifact);
        };
        // A form is one unit: it is read with the first block it contains.
        let own = st::get(self.doc, &form.dict, "Matrix").map(|o| st::numbers(self.doc, o)).unwrap_or_default();
        let own = <[f64; 6]>::try_from(own).map_or(Matrix::IDENTITY, Matrix);
        let Some(b) = st::rect(self.doc, &form.dict, "BBox") else { return Mark::Artifact };
        let area = own.then(&m).apply_rect(&b);
        let inside = |r: &Rect| area.contains([(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0]);
        let first = self.plan.blocks.iter().enumerate().find(|(i, b)| {
            !self.plan.running.contains(i) && places(b).iter().any(|p| inside(&p.0)) && holds(self.doc, form, matches!(b, Block::Picture { .. }), 0)
        });
        first.map_or(Mark::Artifact, |(block, _)| Mark::Content(Target { block, cell: None, link: None }))
    }

    fn paint(&mut self, op: Operation) {
        let m = self.bounds.take().and_then(|b| self.plan.picture(&b)).unwrap_or(Mark::Artifact);
        self.mark(m);
        self.out.append(&mut self.path);
        self.out.push(op);
    }

    fn step(&mut self, op: Operation) {
        let v: Vec<f64> = op.operands.iter().filter_map(st::number).collect();
        match (op.operator.as_str(), &v[..]) {
            ("m" | "l" | "c" | "v" | "y" | "re" | "h", v) => {
                let corner = |x: f64, y: f64| Rect::new(x, y, x, y);
                let m = self.now.ctm.then(&self.to_display);
                let r = match (op.operator.as_str(), v) {
                    ("re", &[x, y, w, h]) => Some(m.apply_rect(&Rect::new(x, y, x + w, y + h))),
                    (_, &[.., x, y]) => Some(m.apply([x, y])).map(|p| corner(p[0], p[1])),
                    _ => None,
                };
                if let Some(r) = r {
                    self.bounds = Some(self.bounds.map_or(r, |b| b.union(&r)));
                }
                return self.path.push(op);
            }
            ("W" | "W*", _) => return self.path.push(op),
            ("n", _) => {
                self.bounds = None;
                self.out.append(&mut self.path);
            }
            ("f" | "F" | "f*" | "S" | "s" | "B" | "B*" | "b" | "b*", _) => return self.paint(op),
            ("sh", _) => {
                self.mark(Mark::Artifact);
            }
            ("BI", _) => {
                let r = self.now.ctm.then(&self.to_display).apply_rect(&Rect::new(0.0, 0.0, 1.0, 1.0));
                let m = self.plan.picture(&r).unwrap_or(Mark::Artifact);
                self.mark(m);
            }
            ("Do", _) => {
                let m = self.object(&op);
                self.mark(m);
            }
            ("BT", _) => {
                // A mark must not begin outside a text object and end inside.
                self.close();
                (self.text, self.line) = (Matrix::IDENTITY, Matrix::IDENTITY);
                self.moved = true;
            }
            ("ET", _) => self.close(),
            ("Tj" | "TJ", _) => {
                let m = self.show();
                self.mark(m);
            }
            ("'" | "\"", _) => {
                let y = -self.now.leading;
                self.next_line(0.0, y);
                let m = self.show();
                self.mark(m);
            }
            ("T*", _) => {
                let y = -self.now.leading;
                self.next_line(0.0, y);
            }
            ("Td", &[x, y]) => self.next_line(x, y),
            ("TD", &[x, y]) => {
                self.now.leading = -y;
                self.next_line(x, y);
            }
            ("Tm", &[a, b, c, d, e, f]) => {
                (self.text, self.line) = (Matrix([a, b, c, d, e, f]), Matrix([a, b, c, d, e, f]));
                self.moved = true;
            }
            ("TL", &[l]) => self.now.leading = l,
            ("Tz", &[z]) => self.now.stretch = z / 100.0,
            ("Tf", &[size]) => self.now.size = size,
            ("cm", &[a, b, c, d, e, f]) => self.now.ctm = Matrix([a, b, c, d, e, f]).then(&self.now.ctm),
            ("q", _) => self.stack.push(self.now.clone()),
            ("Q", _) => self.now = self.stack.pop().unwrap_or(self.now.clone()),
            ("BMC" | "BDC", _) => {
                self.close();
                let artifact = op.operands.first().is_some_and(|t| t.as_name().is_ok_and(|n| n == b"Artifact"));
                // Numbers of an older set of tags would clash with the new ones.
                let old = op.operands.get(1).is_some_and(|p| self.numbered(p));
                self.given.push((!old, artifact));
                if old {
                    return;
                }
            }
            ("EMC", _) => {
                self.close();
                match self.given.pop() {
                    Some((true, _)) => {}
                    // Dropped with its beginning, or it never had one.
                    _ => return,
                }
            }
            _ => {}
        }
        self.out.push(op);
    }

    fn numbered(&self, properties: &Object) -> bool {
        match properties {
            Object::Name(n) => st::dict(self.doc, self.res, "Properties")
                .and_then(|p| st::dict(self.doc, p, &String::from_utf8_lossy(n)))
                .is_some_and(|d| d.has(b"MCID")),
            o => st::as_dict(o).is_some_and(|d| d.has(b"MCID")),
        }
    }
}

/// Whether a form draws text, or for pictures anything at all.
fn holds(doc: &Document, form: &Stream, anything: bool, depth: usize) -> bool {
    if anything {
        return true;
    }
    let Ok(data) = form.get_plain_content_with_limit(crate::MAX_INFLATE) else { return false };
    let Ok(content) = Content::decode(&data) else { return false };
    let inner = |op: &Operation| {
        let name = op.operands.first()?.as_name().ok()?;
        let o = st::dict(doc, st::dict(doc, &form.dict, "Resources")?, "XObject")?.get(name).ok()?;
        let s = st::resolve(doc, o).as_stream().ok()?;
        (st::name(doc, &s.dict, "Subtype")? == "Form").then_some(s)
    };
    content.operations.iter().any(|op| match op.operator.as_str() {
        "Tj" | "TJ" | "'" | "\"" => true,
        "Do" => depth < 6 && inner(op).is_some_and(|s| holds(doc, s, false, depth + 1)),
        _ => false,
    })
}

// ---- the tree --------------------------------------------------------------------

struct Tree {
    document: ObjectId,
    /// Mark numbers of a page, or a single annotation, to their elements.
    parents: BTreeMap<i64, Object>,
    next: i64,
    kids: Vec<Object>,
    /// Level of the last heading, so that none is skipped.
    level: u8,
    count: usize,
}

impl Tree {
    fn element(&mut self, tx: &mut Tx, id: ObjectId, tag: &str, parent: ObjectId, page: ObjectId, kids: Vec<Object>) -> ObjectId {
        self.count += 1;
        let e = dictionary! { "Type" => "StructElem", "S" => tag, "P" => parent, "Pg" => page, "K" => kids };
        tx.set(id, e);
        id
    }

    fn widget(&mut self, tx: &mut Tx, w: &Widget, parent: ObjectId, page: ObjectId, mut kids: Vec<Object>, id: ObjectId) -> Result<Object> {
        kids.push(dictionary! { "Type" => "OBJR", "Obj" => w.id, "Pg" => page }.into());
        self.element(tx, id, w.kind, parent, page, kids);
        self.parents.insert(self.next, id.into());
        let described = tx.get_dictionary(w.id).is_ok_and(|d| d.has(b"Contents"));
        let d = tx.dict_mut(w.id)?;
        d.set("StructParent", self.next);
        match &w.url {
            Some(url) if !described => d.set("Contents", text::string(url)),
            None if w.inside && !described => d.set("Contents", text::string("Go to another place in this document")),
            _ => {}
        }
        self.next += 1;
        Ok(id.into())
    }

    #[allow(clippy::too_many_arguments)]
    fn page(&mut self, tx: &mut Tx, page: ObjectId, key: i64, g: &PageGeometry, plan: &PagePlan, marks: &[Target], widgets: &[Widget]) -> Result<()> {
        let links: Vec<&Widget> = widgets.iter().filter(|w| w.kind == "Link").collect();
        let mut owner: Vec<Option<ObjectId>> = vec![None; marks.len()];
        let mut placed: HashSet<usize> = marks.iter().filter_map(|m| m.link).collect();
        // Anything interactive that no text belongs to goes with the nearest block.
        let mut near: BTreeMap<usize, Vec<&Widget>> = BTreeMap::new();
        for (n, w) in widgets.iter().enumerate() {
            let link = widgets[..n].iter().filter(|w| w.kind == "Link").count();
            if w.kind == "Link" && !placed.insert(link) {
                continue;
            }
            // A field follows its label, which is on the same line more often than above.
            let apart = |r: &Rect| {
                let dx = (r.x0 - w.rect.x1).max(w.rect.x0 - r.x1).max(0.0);
                let dy = (r.y0 - w.rect.y1).max(w.rect.y0 - r.y1).max(0.0);
                dx.hypot(4.0 * dy)
            };
            let block = (0..plan.blocks.len())
                .filter(|i| !plan.running.contains(i))
                .filter_map(|i| Some((places(&plan.blocks[i]).iter().map(|p| apart(&p.0)).min_by(f64::total_cmp)?, i)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map_or(plan.blocks.len(), |b| b.1);
            near.entry(block).or_default().push(w);
        }
        // Marks of one element, with those inside a link gathered in a Link element.
        let mut kids_of = |tree: &mut Tree, tx: &mut Tx, id: ObjectId, block: usize, cell: Option<(usize, usize)>| -> Result<Vec<Object>> {
            let mut kids: Vec<Object> = vec![];
            let mut linked: BTreeMap<usize, (usize, ObjectId, Vec<Object>)> = BTreeMap::new();
            for (n, m) in marks.iter().enumerate().filter(|(_, m)| m.block == block && m.cell == cell) {
                match m.link {
                    None => {
                        owner[n] = Some(id);
                        kids.push((n as i64).into());
                    }
                    Some(l) => {
                        let e = linked.entry(l).or_insert_with(|| {
                            kids.push(Object::Null);
                            (kids.len() - 1, tx.reserve(), vec![])
                        });
                        owner[n] = Some(e.1);
                        e.2.push((n as i64).into());
                    }
                }
            }
            for (l, (at, link, inside)) in linked {
                kids[at] = tree.widget(tx, links[l], id, page, inside, link)?;
            }
            Ok(kids)
        };
        let document = self.document;
        let mut list: Option<(ObjectId, Vec<Object>)> = None;
        for block in 0..=plan.blocks.len() {
            let b = plan.blocks.get(block);
            let bullet = matches!(b, Some(Block::Paragraph(p)) if p.bullet);
            if let (false, Some((id, items))) = (bullet, list.take_if(|_| !bullet)) {
                self.element(tx, id, "L", document, page, items);
            }
            let used = marks.iter().any(|m| m.block == block);
            if !used {
                // Text inside a form that belongs to an earlier block, or nothing at all.
            } else if bullet {
                let l = match &list {
                    Some(l) => l.0,
                    None => {
                        let id = tx.reserve();
                        self.kids.push(id.into());
                        list = Some((id, vec![]));
                        id
                    }
                };
                let (item, body) = (tx.reserve(), tx.reserve());
                let kids = kids_of(self, tx, body, block, None)?;
                self.element(tx, body, "LBody", item, page, kids);
                self.element(tx, item, "LI", l, page, vec![body.into()]);
                if let Some(l) = &mut list {
                    l.1.push(item.into());
                }
            } else {
                let id = tx.reserve();
                match b {
                    Some(Block::Table(rows, _)) => {
                        let bold = |r: &Vec<Vec<crate::doc_model::Span>>| r.iter().flatten().all(|s| s.style.bold);
                        let digits = |r: &Vec<Vec<crate::doc_model::Span>>| {
                            r.iter().flatten().any(|s| s.text.contains(|c: char| c.is_ascii_digit()))
                        };
                        let head = rows.len() > 1
                            && rows[0].iter().all(|c| !c.is_empty())
                            && (bold(&rows[0]) && !bold(&rows[1]) || !digits(&rows[0]) && rows[1..].iter().all(digits));
                        let mut trs = vec![];
                        for (y, row) in rows.iter().enumerate() {
                            let tr = tx.reserve();
                            let mut cells = vec![];
                            for x in 0..row.len() {
                                let td = tx.reserve();
                                let mut kids = kids_of(self, tx, td, block, Some((y, x)))?;
                                if y == 0 && x == 0 {
                                    // A form drawn as one piece has no cells of its own.
                                    kids.extend(kids_of(self, tx, td, block, None)?);
                                }
                                self.element(tx, td, if head && y == 0 { "TH" } else { "TD" }, tr, page, kids);
                                if head && y == 0 {
                                    tx.dict_mut(td)?.set("A", dictionary! { "O" => "Table", "Scope" => "Column" });
                                }
                                cells.push(td.into());
                            }
                            trs.push(self.element(tx, tr, "TR", id, page, cells).into());
                        }
                        self.element(tx, id, "Table", document, page, trs);
                    }
                    Some(Block::Picture { rect, .. }) => {
                        let kids = kids_of(self, tx, id, block, None)?;
                        self.element(tx, id, "Figure", document, page, kids);
                        let bbox = st::rect_object(&g.from_display().apply_rect(rect));
                        let a = dictionary! { "O" => "Layout", "Placement" => "Block", "BBox" => bbox };
                        tx.dict_mut(id)?.set("A", a);
                    }
                    _ => {
                        let tag = match b {
                            Some(Block::Paragraph(p)) if p.heading.is_some() => {
                                self.level = p.heading.unwrap_or(1).min(self.level + 1);
                                format!("H{}", self.level)
                            }
                            _ => "P".into(),
                        };
                        let kids = kids_of(self, tx, id, block, None)?;
                        self.element(tx, id, &tag, document, page, kids);
                    }
                }
                self.kids.push(id.into());
            }
            for w in near.remove(&block).unwrap_or_default() {
                let id = tx.reserve();
                let made = self.widget(tx, w, document, page, vec![], id)?;
                self.kids.push(made);
            }
        }
        if let Some((id, items)) = list {
            self.element(tx, id, "L", document, page, items);
        }
        let owners = owner.into_iter().map(|o| o.map_or(Object::Null, Object::from)).collect::<Vec<_>>();
        self.parents.insert(key, owners.into());
        Ok(())
    }
}

// ---- checking ----------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct Figure {
    pub id: String,
    pub page: Option<usize>,
    /// In page space.
    pub rect: Option<Rect>,
    pub alt: String,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub tagged: bool,
    pub language: String,
    pub figures: Vec<Figure>,
    pub headings: usize,
}

pub fn check(doc: &Document) -> Report {
    let mut r = Report { tagged: is_tagged(doc), language: String::new(), figures: vec![], headings: 0 };
    let Ok(c) = doc.catalog() else { return r };
    r.language = st::text(doc, c, "Lang").unwrap_or_default();
    let Some(root) = c.get(b"StructTreeRoot").and_then(Object::as_reference).ok() else { return r };
    let pages: HashMap<ObjectId, usize> = st::pages(doc).into_iter().enumerate().map(|(i, id)| (id, i)).collect();
    let roles = doc.get_dictionary(root).ok().and_then(|d| st::dict(doc, d, "RoleMap"));
    let mut seen = HashSet::new();
    let mut queue = vec![root];
    while let Some(id) = queue.pop() {
        let Ok(d) = doc.get_dictionary(id) else { continue };
        if !seen.insert(id) {
            continue;
        }
        let own = st::name(doc, d, "S").unwrap_or_default();
        let tag = roles.and_then(|r| st::name(doc, r, &own)).unwrap_or(own);
        if tag == "Figure" {
            let a = st::dict(doc, d, "A");
            r.figures.push(Figure {
                id: format!("{} {}", id.0, id.1),
                page: d.get(b"Pg").and_then(Object::as_reference).ok().and_then(|p| pages.get(&p).copied()),
                rect: a.and_then(|a| st::rect(doc, a, "BBox")),
                alt: st::text(doc, d, "Alt").unwrap_or_default(),
            });
        }
        let level = tag.strip_prefix('H');
        r.headings += level.is_some_and(|n| n.is_empty() || n.parse::<u8>().is_ok()) as usize;
        match d.get(b"K") {
            // Last first, because the queue is read from its end.
            Ok(k) => match st::resolve(doc, k) {
                Object::Array(a) => queue.extend(a.iter().rev().filter_map(|o| o.as_reference().ok())),
                _ => queue.extend(k.as_reference().ok()),
            },
            Err(_) => {}
        }
    }
    r
}

/// Describes a picture for people who cannot see it.
pub fn describe(tx: &mut Tx, id: &str, alt: &str) -> Result<()> {
    let gone = || Error::NotFound("That picture is no longer there.".into());
    let (n, g) = id.split_once(' ').ok_or_else(gone)?;
    let id = (n.parse().map_err(|_| gone())?, g.parse().map_err(|_| gone())?);
    let d = tx.dict_mut(id).map_err(|_| gone())?;
    if d.get(b"S").is_err() {
        return Err(gone());
    }
    if alt.trim().is_empty() {
        d.remove(b"Alt");
    } else {
        d.set("Alt", text::string(alt.trim()));
    }
    Ok(())
}
