//! Reads the field tree into plain values: inheritance resolved, names joined,
//! fields that share a name merged, and widgets missing from the tree picked up from the pages.

use crate::calc::covers;
use crate::model::*;
use crate::script::{self, Scripts};
use feiye_content::Align;
use feiye_core::{Color, Error, Rect, Result};
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use feiye_doc::text;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const MAX_DEPTH: u32 = 64;

/// `/Ff` bits. The meaning of a bit depends on the field type.
pub mod flag {
    pub const READ_ONLY: i64 = 1;
    pub const REQUIRED: i64 = 1 << 1;
    pub const NO_EXPORT: i64 = 1 << 2;
    pub const MULTILINE: i64 = 1 << 12;
    pub const PASSWORD: i64 = 1 << 13;
    pub const NO_TOGGLE_TO_OFF: i64 = 1 << 14;
    pub const RADIO: i64 = 1 << 15;
    pub const PUSH: i64 = 1 << 16;
    pub const COMBO: i64 = 1 << 17;
    pub const EDIT: i64 = 1 << 18;
    pub const FILE_SELECT: i64 = 1 << 20;
    pub const MULTI_SELECT: i64 = 1 << 21;
    pub const COMB: i64 = 1 << 24;
    /// Buttons only.
    pub const UNISON: i64 = 1 << 25;
    /// Text only; the same bit as [`UNISON`].
    pub const RICH_TEXT: i64 = 1 << 25;
}
/// Annotation `/F`: hidden, or not shown on screen.
const F_HIDDEN: i64 = 1 << 1 | 1 << 5;

#[derive(Debug, Clone)]
pub struct Widget {
    pub id: ObjectId,
    /// Position among the field's kids, which `/Opt` of buttons refers to.
    pub index: usize,
    pub page: Option<usize>,
    /// Position in the page's `/Annots`.
    pub order: usize,
    pub rect: Rect,
    pub hidden: bool,
    /// Buttons: name of the on state, as stored.
    pub on: Vec<u8>,
    pub checked: bool,
    pub da: Da,
    pub align: Align,
}

#[derive(Debug, Clone)]
pub struct Node {
    /// Fully qualified.
    pub name: String,
    pub kind: Kind,
    pub flags: i64,
    /// Field dictionaries behind this name (more than one in files that repeat a name).
    pub dicts: Vec<ObjectId>,
    pub widgets: Vec<Widget>,
    pub label: String,
    /// `/V` as stored.
    pub value: Object,
    pub default: Object,
    pub options: Vec<Choice>,
    pub max_len: Option<u32>,
    pub scripts: Scripts,
    /// Holds a signature.
    pub signed: bool,
    /// Frozen by a signature elsewhere in the document.
    pub locked: bool,
}

#[derive(Debug, Default)]
pub struct Form {
    pub nodes: Vec<Node>,
    pub xfa: Xfa,
    pub need_appearances: bool,
    /// Calculation order as indexes into `nodes`.
    pub order: Vec<usize>,
    /// A certification that forbids any change.
    pub frozen: bool,
}

/// Default appearance: `/DA (/Helv 11 Tf 0 g)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Da {
    pub font: String,
    /// 0 = automatic.
    pub size: f64,
    pub color: Color,
}

impl Da {
    pub fn parse(s: &str) -> Da {
        let mut da = Da { font: "Helv".into(), size: 0.0, color: Color::BLACK };
        let spaced = s.replace('/', " /");
        let words: Vec<&str> = spaced.split_ascii_whitespace().collect();
        let nums = |i: usize, n: usize| -> Option<Vec<f64>> {
            words.get(i.checked_sub(n)?..i)?.iter().map(|w| w.parse::<f64>().ok().filter(|v| v.is_finite())).collect()
        };
        for (i, w) in words.iter().enumerate() {
            match *w {
                "Tf" if i >= 2 => {
                    da.font = words[i - 2].trim_start_matches('/').to_string();
                    da.size = nums(i, 1).map_or(0.0, |v| v[0].abs().min(1000.0));
                }
                "g" | "rg" | "k" => {
                    let n = [("g", 1), ("rg", 3), ("k", 4)].iter().find(|x| x.0 == *w).map_or(1, |x| x.1);
                    da.color = nums(i, n).and_then(|v| Color::from_components(&v)).unwrap_or(da.color);
                }
                _ => {}
            }
        }
        da
    }
    pub fn write(&self) -> Object {
        let [r, g, b] = self.color.rgb().map(|v| (v * 1000.0).round() / 1000.0);
        Object::string_literal(format!("/{} {} Tf {r} {g} {b} rg", self.font, self.size))
    }
}

pub fn parse_id(s: &str) -> Result<ObjectId> {
    let mut it = s.split_whitespace().map(str::parse::<u32>);
    match (it.next(), it.next(), it.next()) {
        (Some(Ok(n)), Some(Ok(g)), None) if g <= u16::MAX as u32 => Ok((n, g as u16)),
        _ => Err(Error::Invalid(format!("Not a field id: {s}"))),
    }
}
pub fn write_id(id: ObjectId) -> String {
    format!("{} {}", id.0, id.1)
}

/// State names are bytes; most are ASCII, some files use UTF-8 and others Latin-1.
pub fn state_text(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

/// Attributes handed down the tree.
#[derive(Clone, Copy, Default)]
struct Inherited<'a> {
    ft: Option<&'a Object>,
    ff: Option<&'a Object>,
    v: Option<&'a Object>,
    dv: Option<&'a Object>,
    da: Option<&'a Object>,
    q: Option<&'a Object>,
    max_len: Option<&'a Object>,
    opt: Option<&'a Object>,
}

impl<'a> Inherited<'a> {
    fn below(self, doc: &'a Document, d: &'a Dictionary) -> Inherited<'a> {
        let own = |key: &str, up: Option<&'a Object>| st::get(doc, d, key).or(up);
        Inherited {
            ft: own("FT", self.ft),
            ff: own("Ff", self.ff),
            v: own("V", self.v),
            dv: own("DV", self.dv),
            da: own("DA", self.da),
            q: own("Q", self.q),
            max_len: own("MaxLen", self.max_len),
            opt: own("Opt", self.opt),
        }
    }
}

struct Reader<'a> {
    doc: &'a Document,
    /// Widget id -> (page, position in /Annots).
    placed: HashMap<ObjectId, (usize, usize)>,
    seen: HashSet<ObjectId>,
    names: HashMap<(String, u8), usize>,
    nodes: Vec<Node>,
}

fn join(prefix: &str, part: &str) -> String {
    if prefix.is_empty() { part.to_string() } else { format!("{prefix}.{part}") }
}

fn is_widget(d: &Dictionary) -> bool {
    d.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Widget")
}

impl<'a> Reader<'a> {
    fn visit(&mut self, id: ObjectId, prefix: &str, up: Inherited<'a>, depth: u32) {
        let Ok(d) = self.doc.get_dictionary(id) else { return };
        if depth > MAX_DEPTH || !self.seen.insert(id) {
            return;
        }
        let name = st::text(self.doc, d, "T").map_or_else(|| prefix.to_string(), |t| join(prefix, &t));
        let attrs = up.below(self.doc, d);
        let kids: Vec<ObjectId> =
            st::array(self.doc, d, "Kids").into_iter().flatten().filter_map(|o| o.as_reference().ok()).collect();
        if kids.is_empty() {
            self.field(id, d, &name, attrs, is_widget(d).then_some((id, 0)));
            return;
        }
        for (i, kid) in kids.into_iter().enumerate() {
            let Ok(k) = self.doc.get_dictionary(kid) else { continue };
            if k.has(b"T") || k.has(b"Kids") {
                self.visit(kid, &name, attrs, depth + 1);
            } else if self.seen.insert(kid) {
                self.field(id, d, &name, attrs.below(self.doc, k), Some((kid, i)));
            }
        }
    }

    /// A widget on a page that the field tree does not lead to.
    fn orphan(&mut self, id: ObjectId, acroform: Inherited<'a>) {
        let mut chain = vec![];
        let mut at = Some(id);
        while let Some(d) = at.and_then(|i| self.doc.get_dictionary(i).ok()) {
            if chain.len() > MAX_DEPTH as usize || chain.iter().any(|(i, _)| Some(*i) == at) {
                break;
            }
            chain.extend(at.map(|i| (i, d)));
            at = d.get(b"Parent").and_then(Object::as_reference).ok();
        }
        let mut name = String::new();
        let mut attrs = acroform;
        let mut owner = chain.first().copied();
        for &(i, d) in chain.iter().rev() {
            attrs = attrs.below(self.doc, d);
            if let Some(t) = st::text(self.doc, d, "T") {
                name = join(&name, &t);
                owner = Some((i, d));
            }
        }
        let Some((owner_id, owner)) = owner else { return };
        let index = st::array(self.doc, owner, "Kids")
            .and_then(|k| k.iter().position(|o| o.as_reference().ok() == Some(id)))
            .unwrap_or(0);
        self.seen.insert(id);
        self.field(owner_id, owner, &name, attrs, Some((id, index)));
    }

    fn field(&mut self, id: ObjectId, d: &'a Dictionary, name: &str, a: Inherited<'a>, widget: Option<(ObjectId, usize)>) {
        let doc = self.doc;
        let flags = a.ff.and_then(st::number).unwrap_or(0.0) as i64;
        let has = |bit: i64| flags & bit != 0;
        let kind = match a.ft.and_then(|o| o.as_name().ok()) {
            Some(b"Tx") => Kind::Text,
            Some(b"Btn") if has(flag::PUSH) => Kind::Button,
            Some(b"Btn") if has(flag::RADIO) => Kind::Radio,
            Some(b"Btn") => Kind::Checkbox,
            Some(b"Ch") if has(flag::COMBO) => Kind::Combo,
            Some(b"Ch") => Kind::List,
            Some(b"Sig") => Kind::Signature,
            _ => return,
        };
        // Nameless fields are invalid but fillable all the same.
        let name = if name.is_empty() { format!("#{}", id.0) } else { name.to_string() };
        let index = *self.names.entry((name.clone(), kind as u8)).or_insert_with(|| {
            let null = Object::Null;
            self.nodes.push(Node {
                kind,
                flags,
                dicts: vec![],
                widgets: vec![],
                label: st::text(doc, d, "TU").unwrap_or_default(),
                value: a.v.unwrap_or(&null).clone(),
                default: a.dv.unwrap_or(&null).clone(),
                options: a.opt.map(|o| choices(doc, o)).unwrap_or_default(),
                max_len: a.max_len.and_then(st::number).filter(|n| (1.0..=100_000.0).contains(n)).map(|n| n as u32),
                scripts: Scripts::default(),
                signed: kind == Kind::Signature && a.v.is_some_and(|v| st::as_dict(v).is_some()),
                locked: false,
                name,
            });
            self.nodes.len() - 1
        });
        let node = &mut self.nodes[index];
        if !node.dicts.contains(&id) {
            node.dicts.push(id);
        }
        let mut owners = vec![d];
        if let Some((wid, kid_index)) = widget {
            let Ok(w) = doc.get_dictionary(wid) else { return };
            if wid != id {
                owners.push(w);
            }
            let at = self.placed.get(&wid);
            let on = if kind.is_mark() { on_state(doc, w, a.v, kid_index, kind) } else { vec![] };
            let checked = kind.is_mark() && {
                let selected = |o: Option<&Object>| o.is_some_and(|o| text_bytes(o).is_some_and(|b| b == on));
                match st::get(doc, w, "AS").and_then(text_bytes) {
                    Some(b"Off") => false,
                    Some(s) if s == on => true,
                    _ => selected(a.v),
                }
            };
            let label = st::text(doc, w, "TU").or_else(|| (kind == Kind::Button).then(|| caption(doc, w)).flatten());
            if node.label.is_empty() {
                node.label = label.unwrap_or_default();
            }
            node.widgets.push(Widget {
                id: wid,
                index: kid_index,
                page: at.map(|p| p.0),
                order: at.map_or(0, |p| p.1),
                rect: st::rect(doc, w, "Rect").unwrap_or_default(),
                hidden: st::int(doc, w, "F").unwrap_or(0) & F_HIDDEN != 0,
                on,
                checked,
                da: Da::parse(&a.da.and_then(text::of).unwrap_or_default()),
                align: match a.q.and_then(st::number).map(|n| n as i64) {
                    Some(1) => Align::Center,
                    Some(2) => Align::Right,
                    _ => Align::Left,
                },
            });
        }
        let s = script::read(doc, &owners);
        let t = &mut node.scripts;
        t.format = t.format.take().or(s.format);
        t.range = t.range.or(s.range);
        t.calculate = t.calculate.take().or(s.calculate);
        t.custom |= s.custom;
    }
}

fn text_bytes(o: &Object) -> Option<&[u8]> {
    match o {
        Object::Name(b) | Object::String(b, _) => Some(b),
        _ => None,
    }
}

pub fn caption(doc: &Document, widget: &Dictionary) -> Option<String> {
    st::text(doc, st::dict(doc, widget, "MK")?, "CA").filter(|s| !s.is_empty())
}

/// The on state is whichever appearance is not `Off`; its name is arbitrary.
fn on_state(doc: &Document, w: &Dictionary, value: Option<&Object>, index: usize, kind: Kind) -> Vec<u8> {
    let ap = st::dict(doc, w, "AP");
    let value = value.and_then(text_bytes);
    for key in ["N", "D"] {
        // A stream here means there are no states at all.
        let states = ap.and_then(|ap| st::get(doc, ap, key)).and_then(|o| o.as_dict().ok());
        let mut names = states.into_iter().flat_map(|d| d.iter().map(|(k, _)| k)).filter(|k| k.as_slice() != b"Off");
        if let Some(first) = names.clone().next() {
            return names.find(|n| Some(n.as_slice()) == value).unwrap_or(first).clone();
        }
    }
    match st::get(doc, w, "AS").and_then(text_bytes) {
        Some(s) if s != b"Off" && !s.is_empty() => s.to_vec(),
        _ if kind == Kind::Radio => index.to_string().into_bytes(),
        _ => value.filter(|v| *v != b"Off" && !v.is_empty()).unwrap_or(b"Yes").to_vec(),
    }
}

fn choices(doc: &Document, o: &Object) -> Vec<Choice> {
    let Object::Array(a) = o else { return vec![] };
    let one = |o: &Object| match st::resolve(doc, o) {
        Object::Array(pair) => {
            let part = |i: usize| pair.get(i).and_then(|o| text::of(st::resolve(doc, o)));
            let value = part(0)?;
            Some(Choice { label: part(1).unwrap_or_else(|| value.clone()), value })
        }
        o => text::of(o).map(|s| Choice { value: s.clone(), label: s }),
    };
    // Positions matter (`/I`, button `/Opt`), so unreadable entries stay as blanks.
    a.iter().map(|o| one(o).unwrap_or(Choice { value: String::new(), label: String::new() })).collect()
}

/// `/V` of text and choice fields. Long texts may be streams.
fn value_text(o: &Object) -> Option<String> {
    let s = match o {
        Object::Stream(s) => text::decode(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())),
        o => text::of(o)?,
    };
    Some(s.replace("\r\n", "\n").replace('\r', "\n"))
}

impl Node {
    pub fn has(&self, bit: i64) -> bool {
        self.flags & bit != 0
    }
    pub fn read_only(&self) -> bool {
        self.has(flag::READ_ONLY) || self.locked || self.signed
    }
    pub fn is_password(&self) -> bool {
        self.kind == Kind::Text && self.has(flag::PASSWORD)
    }
    pub fn is_comb(&self) -> bool {
        self.kind == Kind::Text
            && self.has(flag::COMB)
            && !self.has(flag::MULTILINE | flag::PASSWORD | flag::FILE_SELECT)
            && self.max_len.is_some()
    }

    /// The stored value; buttons report the on state that is showing.
    pub fn current(&self) -> FieldValue {
        match self.kind {
            // Never repeat a password stored by another program.
            Kind::Text if self.has(flag::PASSWORD) => FieldValue::One(String::new()),
            Kind::Checkbox | Kind::Radio => match self.widgets.iter().find(|w| w.checked) {
                Some(w) => FieldValue::One(state_text(&w.on)),
                None => FieldValue::Null,
            },
            _ => self.stored(&self.value),
        }
    }
    /// Reads `/V` or `/DV`.
    pub fn stored(&self, o: &Object) -> FieldValue {
        match self.kind {
            Kind::Text | Kind::Combo => {
                let first = match o {
                    Object::Array(a) => a.first().and_then(value_text),
                    o => value_text(o),
                };
                FieldValue::One(first.unwrap_or_default())
            }
            Kind::List => {
                let all: Vec<String> = match o {
                    Object::Array(a) => a.iter().filter_map(value_text).collect(),
                    o => value_text(o).into_iter().collect(),
                };
                if self.has(flag::MULTI_SELECT) {
                    FieldValue::Many(all)
                } else {
                    all.into_iter().next().map_or(FieldValue::Null, FieldValue::One)
                }
            }
            Kind::Checkbox | Kind::Radio => match text_bytes(o) {
                Some(b"Off" | b"") | None => FieldValue::Null,
                Some(b) => FieldValue::One(state_text(b)),
            },
            Kind::Button | Kind::Signature => FieldValue::Null,
        }
    }

    /// What data files carry: `/Opt` replaces on-state names for buttons.
    pub fn exported(&self) -> FieldValue {
        if self.kind.is_mark() {
            if let Some(w) = self.widgets.iter().find(|w| w.checked) {
                if let Some(o) = self.options.get(w.index).filter(|o| !o.value.is_empty()) {
                    return FieldValue::One(o.value.clone());
                }
            }
        }
        self.current()
    }
}

impl Form {
    pub fn read(doc: &Document) -> Form {
        let Ok(catalog) = doc.catalog() else { return Form::default() };
        let empty = Dictionary::new();
        let acroform = st::dict(doc, catalog, "AcroForm").unwrap_or(&empty);

        let mut placed = HashMap::new();
        let mut on_pages = vec![];
        for (n, page) in doc.page_iter().enumerate() {
            let Some(annots) = doc.get_dictionary(page).ok().and_then(|p| st::array(doc, p, "Annots")) else { continue };
            for (i, o) in annots.iter().enumerate() {
                let Ok(id) = o.as_reference() else { continue };
                if doc.get_dictionary(id).is_ok_and(is_widget) {
                    placed.entry(id).or_insert((n, i));
                    on_pages.push(id);
                }
            }
        }
        let mut r = Reader { doc, placed, seen: HashSet::new(), names: HashMap::new(), nodes: vec![] };
        let root = Inherited {
            da: st::get(doc, acroform, "DA"),
            q: st::get(doc, acroform, "Q"),
            ..Default::default()
        };
        for f in st::array(doc, acroform, "Fields").into_iter().flatten() {
            if let Ok(id) = f.as_reference() {
                r.visit(id, "", root, 0);
            }
        }
        for id in on_pages {
            if !r.seen.contains(&id) {
                r.orphan(id, root);
            }
        }
        let mut form = Form {
            nodes: r.nodes,
            xfa: Xfa::None,
            need_appearances: matches!(st::get(doc, acroform, "NeedAppearances"), Some(Object::Boolean(true))),
            order: vec![],
            frozen: false,
        };
        let by_dict: HashMap<ObjectId, usize> =
            form.nodes.iter().enumerate().flat_map(|(i, n)| n.dicts.iter().map(move |d| (*d, i))).collect();
        for o in st::array(doc, acroform, "CO").into_iter().flatten() {
            if let Some(&i) = o.as_reference().ok().and_then(|id| by_dict.get(&id)) {
                if !form.order.contains(&i) {
                    form.order.push(i);
                }
            }
        }
        form.apply_locks(doc, catalog);
        form.xfa = xfa(doc, catalog, acroform, &form.nodes);
        form
    }

    /// Signatures can freeze some or all fields.
    fn apply_locks(&mut self, doc: &Document, catalog: &Dictionary) {
        let mut locks: Vec<&Dictionary> = vec![];
        for id in self.nodes.iter().filter(|n| n.signed).flat_map(|n| &n.dicts) {
            let Ok(d) = doc.get_dictionary(*id) else { continue };
            locks.extend(st::dict(doc, d, "Lock"));
            let references = st::dict(doc, d, "V").and_then(|v| st::array(doc, v, "Reference"));
            for r in references.into_iter().flatten().filter_map(|r| st::as_dict(st::resolve(doc, r))) {
                if st::name(doc, r, "TransformMethod").as_deref() == Some("FieldMDP") {
                    locks.extend(st::dict(doc, r, "TransformParams"));
                }
            }
        }
        for l in locks {
            let names: Vec<String> =
                st::array(doc, l, "Fields").into_iter().flatten().filter_map(|o| text::of(st::resolve(doc, o))).collect();
            let action = st::name(doc, l, "Action").unwrap_or_default();
            for n in &mut self.nodes {
                let listed = names.iter().any(|w| covers(w, &n.name));
                n.locked |= match action.as_str() {
                    "All" => true,
                    "Include" => listed,
                    "Exclude" => !listed,
                    _ => false,
                };
            }
        }
        let certified = st::dict(doc, catalog, "Perms").and_then(|p| st::dict(doc, p, "DocMDP"));
        let level = certified.and_then(|sig| {
            let refs = st::array(doc, sig, "Reference")?;
            let params = refs.iter().find_map(|r| st::dict(doc, st::as_dict(st::resolve(doc, r))?, "TransformParams"))?;
            st::int(doc, params, "P")
        });
        self.frozen = certified.is_some() && level == Some(1);
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.name == name)
    }
    pub fn require(&self, name: &str) -> Result<usize> {
        self.find(name).ok_or_else(|| Error::NotFound(format!("There is no form field named “{name}”.")))
    }
    /// Node and widget position of a widget id.
    pub fn widget(&self, id: ObjectId) -> Option<(usize, usize)> {
        self.nodes.iter().enumerate().find_map(|(n, node)| Some((n, node.widgets.iter().position(|w| w.id == id)?)))
    }
    pub fn is_signed(&self) -> bool {
        self.nodes.iter().any(|n| n.signed)
    }

    /// Visible widgets in tab order.
    pub fn fields(&self, doc: &Document) -> Vec<Field> {
        let mut pages: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
        for (n, node) in self.nodes.iter().enumerate() {
            for (w, widget) in node.widgets.iter().enumerate() {
                if let Some(p) = widget.page.filter(|_| !widget.hidden && !widget.rect.is_empty()) {
                    pages.entry(p).or_default().push((n, w));
                }
            }
        }
        let ids = if pages.is_empty() { vec![] } else { st::pages(doc) };
        let mut out = vec![];
        for (p, mut list) in pages {
            let widget = |&(n, w): &(usize, usize)| &self.nodes[n].widgets[w];
            list.sort_by_key(|k| widget(k).order);
            let tabs = ids.get(p).and_then(|id| doc.get_dictionary(*id).ok()).and_then(|d| st::name(doc, d, "Tabs"));
            if let Some(by_row @ ("R" | "C")) = tabs.as_deref() {
                sort_visually(doc, ids[p], by_row == "R", &mut list, |k| widget(k).rect);
            }
            for (n, w) in list {
                out.push(self.field(doc, n, w, out.len()));
            }
        }
        out
    }

    fn field(&self, doc: &Document, n: usize, w: usize, tab_index: usize) -> Field {
        let (node, widget) = (&self.nodes[n], &self.nodes[n].widgets[w]);
        let look = crate::appearance::Look::read(doc, widget.id);
        let is = |kind: Kind, bit: i64| node.kind == kind && node.has(bit);
        let mut value = node.current();
        let on_value = node.kind.is_mark().then(|| state_text(&widget.on));
        // Radio buttons that repeat an on-value without acting in unison: only one of them is on.
        if node.kind == Kind::Radio && !widget.checked && value == FieldValue::One(on_value.clone().unwrap_or_default()) {
            value = FieldValue::Null;
        }
        let options = if node.kind.is_mark() {
            let pick = |w: &Widget| Some(Choice { value: state_text(&w.on), label: node.options.get(w.index)?.value.clone() });
            let mut seen = BTreeSet::new();
            node.widgets.iter().filter_map(pick).filter(|c| seen.insert(c.value.clone())).collect()
        } else {
            node.options.clone()
        };
        Field {
            id: write_id(widget.id),
            label: if node.label.is_empty() {
                node.name.rsplit('.').next().unwrap_or(&node.name).to_string()
            } else {
                node.label.clone()
            },
            name: node.name.clone(),
            kind: node.kind,
            page: widget.page.unwrap_or(0),
            rect: widget.rect,
            value,
            on_value,
            options,
            read_only: node.read_only() || self.frozen,
            required: node.has(flag::REQUIRED),
            multiline: is(Kind::Text, flag::MULTILINE),
            password: node.is_password(),
            comb: node.is_comb(),
            max_len: node.max_len.filter(|_| node.kind == Kind::Text),
            editable: is(Kind::Combo, flag::EDIT),
            multi_select: is(Kind::List, flag::MULTI_SELECT),
            font_size: widget.da.size,
            align: widget.align,
            text_color: widget.da.color,
            border_color: look.border,
            fill_color: look.fill,
            border_width: look.width,
            style: node.kind.is_mark().then(|| look.mark(node.kind)),
            format: node.scripts.format.clone(),
            range: node.scripts.range,
            calculate: node.scripts.calculate.clone(),
            has_custom_script: node.scripts.custom,
            signed: node.signed,
            tab_index,
        }
    }
}

/// Orders by displayed rows (or columns). Boxes whose centres fall inside the first box of a row belong to it.
fn sort_visually<K>(doc: &Document, page: ObjectId, rows: bool, list: &mut Vec<K>, rect: impl Fn(&K) -> Rect) {
    let to_display = st::geometry(doc, page).to_display();
    let right_to_left = doc
        .catalog()
        .ok()
        .and_then(|c| st::name(doc, st::dict(doc, c, "ViewerPreferences")?, "Direction"))
        .is_some_and(|d| d == "R2L");
    // (start, end) along the line direction and across it, both increasing in reading order.
    let spans = |k: &K| {
        let r = to_display.apply_rect(&rect(k));
        let x = if right_to_left { (-r.x1, -r.x0) } else { (r.x0, r.x1) };
        let y = (-r.y1, -r.y0);
        if rows { (y, x) } else { (x, y) }
    };
    let mut items: Vec<_> = list.drain(..).map(|k| (spans(&k), k)).collect();
    items.sort_by(|a, b| a.0 .0 .0.total_cmp(&b.0 .0 .0));
    let mut line = vec![];
    let mut end = f64::NEG_INFINITY;
    let mut flush = |line: &mut Vec<(((f64, f64), (f64, f64)), K)>| {
        line.sort_by(|a, b| a.0 .1 .0.total_cmp(&b.0 .1 .0));
        list.extend(line.drain(..).map(|i| i.1));
    };
    for item in items {
        let (from, to) = item.0 .0;
        if (from + to) / 2.0 > end {
            flush(&mut line);
            end = to;
        }
        line.push(item);
    }
    flush(&mut line);
}

fn xfa(doc: &Document, catalog: &Dictionary, acroform: &Dictionary, nodes: &[Node]) -> Xfa {
    if st::get(doc, acroform, "XFA").is_none() {
        return Xfa::None;
    }
    let needs_rendering = matches!(st::get(doc, catalog, "NeedsRendering"), Some(Object::Boolean(true)));
    if needs_rendering || nodes.is_empty() {
        return Xfa::Dynamic;
    }
    Xfa::Static
}
