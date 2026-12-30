use crate::colorspace::{Function, Space};
use crate::interpret::expand_inline;
use crate::optimize::images;
use crate::picture;
use crate::encode::{Header, Pixels};
use core_engine::{Color, Error, Matrix, Result};
use atlas_engine::structure as st;
use apollo_engine::{Engine, RenderOptions};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const LINE: f64 = 5.0;
const USUAL_DPI: f64 = 150.0;
const STEPS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Detail,
    Area,
}

pub struct Recolor<'a> {
    pub color: &'a dyn Fn(Color, Use) -> Color,
    pub pixels: &'a dyn Fn(&mut [u8], usize, f64),
}

pub fn document(engine: &Arc<Engine>, doc: &mut Document, r: &Recolor) -> Result<bool> {
    let masks = soft_masks(doc);
    let inline = |d: &Document, res: &Dictionary, s: &Stream| inline(engine, d, res, s, r);
    let color = |space: &Space, v: &[f64], used| space.rgb(v).map(|c| (r.color)(c, used));
    let whole = rewrite(doc, &Plan { color: &color, keeps: None, inline: Some(&inline) }, &masks)?;
    Ok(pictures(engine, doc, r, &masks)? && whole)
}

/// The picture that takes the place of one in the middle of a page's drawing. The outer nothing means that it failed.
pub fn inline(engine: &Arc<Engine>, doc: &Document, res: &Dictionary, s: &Stream, r: &Recolor) -> Option<Option<Stream>> {
    let full = expand_inline(s, res);
    if stencil(doc, &full) {
        return Some(None);
    }
    Some(image(engine, doc, &full, USUAL_DPI, r).ok()?.map(|new| new.0))
}

type Inline<'a> = &'a dyn Fn(&Document, &Dictionary, &Stream) -> Option<Option<Stream>>;

/// How to draw a document in other colors.
#[derive(Clone, Copy)]
pub struct Plan<'a> {
    pub color: &'a dyn Fn(&Space, &[f64], Use) -> Option<Color>,
    /// Whether something that overprints leaves the page as it is. The flag says that an ink of zero is no ink.
    pub keeps: Option<&'a dyn Fn(&Space, &[f64], bool) -> bool>,
    pub inline: Option<Inline<'a>>,
}

pub fn rewrite(doc: &mut Document, plan: &Plan, masks: &BTreeSet<ObjectId>) -> Result<bool> {
    let empty = Dictionary::new();
    let mut whole = true;
    let mut streams: Vec<(ObjectId, Stream)> = vec![];
    let glyphs = type3_glyphs(doc);
    for (id, o) in &doc.objects {
        let Object::Stream(s) = o else { continue };
        let pattern = st::int(doc, &s.dict, "PatternType") == Some(1);
        let form = st::name(doc, &s.dict, "Subtype").as_deref() == Some("Form");
        let glyph = glyphs.get(id);
        if masks.contains(id) || !(pattern || form || glyph.is_some()) {
            continue;
        }
        let res = st::dict(doc, &s.dict, "Resources").or(glyph.copied()).unwrap_or(&empty);
        let Ok(data) = s.get_plain_content_with_limit(crate::MAX_INFLATE) else {
            whole = false;
            continue;
        };
        let mut c = Rewrite::new(doc, res, *plan, true);
        match c.run(&data) {
            Some(new) => {
                let mut s = s.clone();
                s.set_plain_content(new);
                streams.push((*id, s));
            }
            None => c.whole = false,
        }
        whole &= c.whole;
    }
    let mut pages: Vec<(ObjectId, Vec<u8>)> = vec![];
    for page in st::pages(doc) {
        let res = st::inherited(doc, page, "Resources").and_then(st::as_dict).unwrap_or(&empty);
        let data = doc.get_page_content_with_limit(page, crate::MAX_INFLATE).map_err(Error::pdf)?;
        let mut c = Rewrite::new(doc, res, *plan, false);
        match c.run(&data) {
            Some(new) => pages.push((page, new)),
            None => c.whole = false,
        }
        whole &= c.whole;
    }
    whole &= gradients(doc, plan, masks);
    for (id, mut s) in streams {
        let _ = s.compress();
        doc.objects.insert(id, s.into());
    }
    for (page, data) in pages {
        let mut s = Stream::new(Dictionary::new(), data);
        let _ = s.compress();
        let id = doc.add_object(s);
        if let Ok(d) = doc.get_dictionary_mut(page) {
            d.set("Contents", id);
        }
    }
    Ok(whole)
}

pub fn soft_masks(doc: &Document) -> BTreeSet<ObjectId> {
    let mut open: Vec<ObjectId> = vec![];
    for d in doc.objects.values() {
        nested(d, &mut |d| {
            if let Some(Object::Dictionary(m)) = st::get(doc, d, "SMask") {
                open.extend(m.get(b"G").and_then(Object::as_reference).ok());
            } else if let Ok(id) = d.get(b"SMask").and_then(Object::as_reference) {
                open.push(id);
            }
            if let Ok(id) = d.get(b"Mask").and_then(Object::as_reference) {
                open.push(id);
            }
        });
    }
    let mut seen = BTreeSet::new();
    while let Some(id) = open.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Ok(o) = doc.get_object(id) else { continue };
        if st::as_dict(o).is_some_and(|d| d.has_type(b"Page") || d.has_type(b"Font")) {
            seen.remove(&id);
            continue;
        }
        references(o, &mut |id| open.push(id));
    }
    seen
}

fn references(o: &Object, f: &mut impl FnMut(ObjectId)) {
    match o {
        Object::Reference(id) => f(*id),
        Object::Array(a) => a.iter().for_each(|o| references(o, f)),
        Object::Dictionary(d) => d.iter().for_each(|(_, o)| references(o, f)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, o)| references(o, f)),
        _ => {}
    }
}

fn nested<'a>(o: &'a Object, f: &mut impl FnMut(&'a Dictionary)) {
    match o {
        Object::Array(a) => a.iter().for_each(|o| nested(o, f)),
        Object::Dictionary(d) => {
            f(d);
            d.iter().for_each(|(_, o)| nested(o, f));
        }
        Object::Stream(s) => {
            f(&s.dict);
            s.dict.iter().for_each(|(_, o)| nested(o, f));
        }
        _ => {}
    }
}

fn type3_glyphs(doc: &Document) -> BTreeMap<ObjectId, &Dictionary> {
    let mut out = BTreeMap::new();
    let empty: &Dictionary = {
        static E: std::sync::OnceLock<Dictionary> = std::sync::OnceLock::new();
        E.get_or_init(Dictionary::new)
    };
    for d in doc.objects.values().filter_map(st::as_dict) {
        let res = st::dict(doc, d, "Resources").unwrap_or(empty);
        for (_, o) in st::dict(doc, d, "CharProcs").into_iter().flat_map(|p| p.iter()) {
            out.extend(o.as_reference().ok().map(|id| (id, res)));
        }
    }
    out
}

fn stencil(doc: &Document, image: &Stream) -> bool {
    st::get(doc, &image.dict, "ImageMask").is_some_and(|o| o == &Object::Boolean(true))
}

#[derive(Clone)]
struct Paint {
    space: Space,
    color: Option<Vec<f64>>,
    written: Option<Color>,
    overprints: bool,
}

#[derive(Clone)]
struct State {
    paint: [Paint; 2],
    ctm: Matrix,
    width: f64,
    mode: i64,
    zero_is_nothing: bool,
}

struct Rewrite<'a> {
    doc: &'a Document,
    res: &'a Dictionary,
    plan: Plan<'a>,
    now: State,
    stack: Vec<State>,
    out: Vec<Operation>,
    path: Vec<Operation>,
    shape: Shape,
    whole: bool,
}

const FILL: usize = 0;
const STROKE: usize = 1;

impl<'a> Rewrite<'a> {
    fn new(doc: &'a Document, res: &'a Dictionary, plan: Plan<'a>, inherits: bool) -> Self {
        let black = (!inherits).then(|| Space::Gray.initial());
        let p = Paint { space: Space::Gray, color: black, written: None, overprints: false };
        let now = State { paint: [p.clone(), p], ctm: Matrix::IDENTITY, width: 1.0, mode: 0, zero_is_nothing: false };
        Rewrite {
            doc, res, plan, now,
            stack: vec![],
            out: vec![],
            path: vec![],
            shape: Shape::default(),
            whole: true,
        }
    }

    fn scale(&self) -> f64 {
        let m = &self.now.ctm.0;
        (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
    }

    fn paint(&mut self, which: usize, used: Use) {
        let p = &mut self.now.paint[which];
        let Some(new) = p.color.as_ref().and_then(|v| (self.plan.color)(&p.space, v, used)) else { return };
        if p.written == Some(new) {
            return;
        }
        p.written = Some(new);
        let v = [new.r, new.g, new.b].map(|v| st::real((v as f64 / 255.0 * 1e4).round() / 1e4));
        let gray = new.r == new.g && new.g == new.b;
        let name = [["rg", "g"], ["RG", "G"]][which][gray as usize];
        self.out.push(Operation::new(name, if gray { v[..1].to_vec() } else { v.to_vec() }));
    }

    fn stroke_use(&self) -> Use {
        if self.now.width.abs() * self.scale() <= LINE { Use::Detail } else { Use::Area }
    }

    fn keeps(&self, which: usize) -> bool {
        let p = &self.now.paint[which];
        match (&p.color, self.plan.keeps) {
            (Some(v), Some(keeps)) if p.overprints => keeps(&p.space, v, self.now.zero_is_nothing),
            _ => false,
        }
    }

    fn end_path(&mut self, mut op: Operation, mut fill: bool, mut stroke: bool) {
        if fill && self.keeps(FILL) || stroke && self.keeps(STROKE) {
            (fill, stroke) = (fill && !self.keeps(FILL), stroke && !self.keeps(STROKE));
            if matches!(op.operator.as_str(), "s" | "b" | "b*") {
                self.path.push(Operation::new("h", vec![]));
            }
            let name = match (fill, stroke) {
                (true, _) if op.operator.ends_with('*') => "f*",
                (true, _) => "f",
                (_, true) => "S",
                _ => "n",
            };
            op = Operation::new(name, vec![]);
        }
        if fill {
            let used = if self.shape.thickness() * self.scale() <= LINE { Use::Detail } else { Use::Area };
            self.paint(FILL, used);
        }
        if stroke {
            self.paint(STROKE, self.stroke_use());
        }
        self.out.append(&mut self.path);
        self.out.push(op);
        self.shape = Shape::default();
    }

    fn set_color(&mut self, which: usize, space: Option<Space>, op: Operation) {
        let v: Vec<f64> = op.operands.iter().filter_map(st::number).collect();
        let p = &mut self.now.paint[which];
        let initial = matches!(op.operator.as_str(), "cs" | "CS");
        if let Some(s) = space {
            p.space = s;
        }
        if matches!(p.space, Space::Pattern) {
            (p.color, p.written) = (None, None);
            // A pattern without colors of its own is drawn in this one.
            self.whole &= v.is_empty();
            self.out.push(op);
            return;
        }
        let v = if initial { p.space.initial() } else { v };
        if (self.plan.color)(&p.space, &v, Use::Detail).is_some() {
            p.color = Some(v);
        } else {
            self.whole = false;
            (p.color, p.written) = (None, None);
            self.out.push(op);
        }
    }

    fn run(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        let content = Content::decode(data).ok()?;
        for op in content.operations {
            self.step(op);
        }
        self.out.append(&mut self.path);
        Content { operations: std::mem::take(&mut self.out) }.encode().ok()
    }

    fn step(&mut self, op: Operation) {
        let v: Vec<f64> = op.operands.iter().filter_map(st::number).collect();
        let name = op.operator.clone();
        let which = name.starts_with(|c: char| c.is_ascii_uppercase()) as usize;
        match (name.as_str(), &v[..]) {
            ("m" | "l" | "c" | "v" | "y" | "re" | "h", _) => {
                self.shape.add(&name, &v);
                self.path.push(op);
            }
            ("W" | "W*", _) => self.path.push(op),
            ("n", _) => self.end_path(op, false, false),
            ("f" | "F" | "f*", _) => self.end_path(op, true, false),
            ("S" | "s", _) => self.end_path(op, false, true),
            ("B" | "B*" | "b" | "b*", _) => self.end_path(op, true, true),
            ("g" | "G", _) => self.set_color(which, Some(Space::Gray), op),
            ("rg" | "RG", _) => self.set_color(which, Some(Space::Rgb), op),
            ("k" | "K", _) => self.set_color(which, Some(Space::Cmyk), op),
            ("cs" | "CS", _) => {
                let s = op.operands.first().map_or(Space::Unknown, |o| Space::parse(self.doc, self.res, o, 0));
                self.set_color(which, Some(s), op)
            }
            ("sc" | "scn" | "SC" | "SCN", _) => self.set_color(which, None, op),
            ("Tj" | "TJ" | "'" | "\"", _) => {
                let mode = self.now.mode;
                let fill = matches!(mode, 0 | 2 | 4 | 6) && !self.keeps(FILL);
                let stroke = matches!(mode, 1 | 2 | 5 | 6) && !self.keeps(STROKE);
                if fill {
                    self.paint(FILL, Use::Detail);
                }
                if stroke {
                    self.paint(STROKE, Use::Detail);
                }
                let seen = match (fill, stroke) {
                    (true, true) => 2,
                    (true, false) => 0,
                    (false, true) => 1,
                    (false, false) => 3,
                } + if mode >= 4 { 4 } else { 0 };
                let switch = |m: i64| Operation::new("Tr", vec![m.into()]);
                if seen == mode || !(0..=7).contains(&mode) {
                    self.out.push(op);
                } else {
                    self.out.extend([switch(seen), op, switch(mode)]);
                }
            }
            ("Do", _) => {
                let object = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|n| st::dict(self.doc, self.res, "XObject")?.get(n).ok())
                    .map(|o| st::resolve(self.doc, o));
                if let Some(Object::Stream(s)) = object {
                    if stencil(self.doc, s) {
                        if self.keeps(FILL) {
                            return;
                        }
                        self.paint(FILL, Use::Area);
                    } else if st::name(self.doc, &s.dict, "Subtype").as_deref() == Some("Form") {
                        self.paint(FILL, Use::Detail);
                        self.paint(STROKE, Use::Detail);
                    }
                }
                self.out.push(op);
            }
            ("BI", _) => {
                let made = match (op.operands.first(), self.plan.inline) {
                    (Some(Object::Stream(s)), Some(f)) => f(self.doc, self.res, s),
                    _ => Some(None),
                };
                self.whole &= made.is_some();
                self.paint(FILL, Use::Area);
                self.out.push(match made.flatten() {
                    Some(s) => Operation::new("BI", vec![short_form(s).into()]),
                    None => op,
                });
            }
            _ => {
                match (name.as_str(), &v[..]) {
                    ("q", _) => self.stack.push(self.now.clone()),
                    ("Q", _) => self.now = self.stack.pop().unwrap_or(self.now.clone()),
                    ("cm", &[a, b, c, d, e, f]) => self.now.ctm = Matrix([a, b, c, d, e, f]).then(&self.now.ctm),
                    ("w", &[w]) => self.now.width = w,
                    ("Tr", &[m]) => self.now.mode = m as i64,
                    ("gs", _) => {
                        let gs = op.operands.first().and_then(|o| o.as_name().ok()).and_then(|n| {
                            st::dict(self.doc, st::dict(self.doc, self.res, "ExtGState")?, &String::from_utf8_lossy(n))
                        });
                        if let Some(d) = gs {
                            self.now.width = st::num(self.doc, d, "LW").unwrap_or(self.now.width);
                            let flag = |k| st::get(self.doc, d, k).and_then(|o| o.as_bool().ok());
                            if let Some(on) = flag("OP") {
                                self.now.paint[STROKE].overprints = on;
                            }
                            if let Some(on) = flag("op").or(flag("OP")) {
                                self.now.paint[FILL].overprints = on;
                            }
                            self.now.zero_is_nothing =
                                st::int(self.doc, d, "OPM").map_or(self.now.zero_is_nothing, |m| m == 1);
                        }
                    }
                    _ => {}
                }
                self.out.push(op);
            }
        }
    }
}

#[derive(Default)]
struct Shape {
    area: f64,
    length: f64,
    start: [f64; 2],
    at: [f64; 2],
}

impl Shape {
    fn line(&mut self, to: [f64; 2]) {
        self.area += (self.at[0] * to[1] - to[0] * self.at[1]) / 2.0;
        self.length += (to[0] - self.at[0]).hypot(to[1] - self.at[1]);
        self.at = to;
    }
    fn curve(&mut self, a: [f64; 2], b: [f64; 2], c: [f64; 2]) {
        let p = self.at;
        for t in [0.25, 0.5, 0.75, 1.0] {
            let u: f64 = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            self.line([0, 1].map(|i| w[0] * p[i] + w[1] * a[i] + w[2] * b[i] + w[3] * c[i]));
        }
    }
    fn add(&mut self, op: &str, v: &[f64]) {
        match (op, v) {
            ("m", &[x, y]) => {
                self.line(self.start);
                (self.start, self.at) = ([x, y], [x, y]);
            }
            ("l", &[x, y]) => self.line([x, y]),
            ("c", &[a, b, c, d, e, f]) => self.curve([a, b], [c, d], [e, f]),
            ("v", &[c, d, e, f]) => self.curve(self.at, [c, d], [e, f]),
            ("y", &[a, b, e, f]) => self.curve([a, b], [e, f], [e, f]),
            ("h", _) => self.line(self.start),
            ("re", &[x, y, w, h]) => {
                self.add("m", &[x, y]);
                [[x + w, y], [x + w, y + h], [x, y + h], [x, y]].into_iter().for_each(|p| self.line(p));
            }
            _ => {}
        }
    }
    fn thickness(&self) -> f64 {
        let (x, y) = (self.start, self.at);
        let area = self.area + (y[0] * x[1] - x[0] * y[1]) / 2.0;
        let length = self.length + (x[0] - y[0]).hypot(x[1] - y[1]);
        2.0 * area.abs() / length.max(1e-9)
    }
}

fn short_form(mut s: Stream) -> Stream {
    s.dict.remove(b"Type");
    s.dict.remove(b"Subtype");
    s
}

fn gradients(doc: &mut Document, plan: &Plan, masks: &BTreeSet<ObjectId>) -> bool {
    let mut whole = true;
    let mut todo: Vec<(ObjectId, Vec<Option<(Vec<u8>, Vec<Object>, Option<Vec<Object>>)>>)> = vec![];
    for (id, o) in &doc.objects {
        if masks.contains(id) {
            continue;
        }
        let mut found = vec![];
        nested(o, &mut |d| {
            if d.has(b"ShadingType") {
                let new = table(doc, d, plan);
                whole &= new.is_some();
                found.push(new);
            }
        });
        if !found.is_empty() {
            todo.push((*id, found));
        }
    }
    for (id, found) in todo {
        let mut new = found
            .into_iter()
            .map(|n| {
                let (samples, domain, background) = n?;
                let mut s = Stream::new(
                    dictionary! {
                    "FunctionType" => 0, "Domain" => domain, "Range" => [0, 1, 0, 1, 0, 1].map(Object::from).to_vec(),
                    "Size" => vec![(STEPS as i64).into()], "BitsPerSample" => 8 },
                    samples,
                );
                let _ = s.compress();
                Some((doc.add_object(s), background))
            })
            .collect::<Vec<_>>()
            .into_iter();
        let Some(o) = doc.objects.get_mut(&id) else { continue };
        let mut change = |d: &mut Dictionary| {
            if !d.has(b"ShadingType") {
                return;
            }
            if let Some((f, background)) = new.next().flatten() {
                d.set("Function", f);
                d.set("ColorSpace", st::name_object("DeviceRGB"));
                match background {
                    Some(b) => d.set("Background", b),
                    None => {
                        d.remove(b"Background");
                    }
                }
            }
        };
        nested_mut(o, &mut change);
    }
    whole
}

fn nested_mut(o: &mut Object, f: &mut impl FnMut(&mut Dictionary)) {
    match o {
        Object::Array(a) => a.iter_mut().for_each(|o| nested_mut(o, f)),
        Object::Dictionary(d) => {
            f(d);
            d.iter_mut().for_each(|(_, o)| nested_mut(o, f));
        }
        Object::Stream(s) => {
            f(&mut s.dict);
            s.dict.iter_mut().for_each(|(_, o)| nested_mut(o, f));
        }
        _ => {}
    }
}

type Table = (Vec<u8>, Vec<Object>, Option<Vec<Object>>);

fn table(doc: &Document, d: &Dictionary, plan: &Plan) -> Option<Table> {
    let kind = st::int(doc, d, "ShadingType")?;
    if kind < 2 {
        return None;
    }
    let space = Space::parse(doc, &Dictionary::new(), d.get(b"ColorSpace").ok()?, 0);
    let f = st::get(doc, d, "Function")?;
    let parts: Vec<Function> = match f {
        Object::Array(a) => a.iter().map(|f| Function::parse(doc, f, 0)).collect::<Option<_>>()?,
        f => vec![Function::parse(doc, f, 0)?],
    };
    let list = |k: &str| st::get(doc, d, k).map(|o| st::numbers(doc, o)).unwrap_or_default();
    let range = if kind <= 3 { list("Domain") } else { list("Decode").split_off(4.min(list("Decode").len())) };
    let (from, to) = if let [a, b, ..] = range[..] { (a, b) } else { (0.0, 1.0) };
    let new = |v: &[f64]| (plan.color)(&space, v, Use::Area);
    let mut samples = Vec::with_capacity(STEPS * 3);
    for i in 0..STEPS {
        let t = from + (to - from) * i as f64 / (STEPS - 1) as f64;
        let v: Vec<f64> = parts.iter().map(|f| f.eval(&[t])).collect::<Option<Vec<_>>>()?.concat();
        let c = new(&v)?;
        samples.extend([c.r, c.g, c.b]);
    }
    let background = match list("Background") {
        b if b.is_empty() => None,
        b => Some(new(&b)?.rgb().map(st::real).to_vec()),
    };
    Some((samples, vec![st::real(from), st::real(to)], background))
}

pub fn is_picture(doc: &Document, s: &Stream) -> bool {
    st::name(doc, &s.dict, "Subtype").as_deref() == Some("Image") && !stencil(doc, s)
}

fn pictures(engine: &Arc<Engine>, doc: &mut Document, r: &Recolor, masks: &BTreeSet<ObjectId>) -> Result<bool> {
    let uses = images::Uses::measure(doc, &|_, _| Ok(()))?;
    let ids: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter(|(id, o)| !masks.contains(id) && o.as_stream().is_ok_and(|s| is_picture(doc, s)))
        .map(|(id, _)| *id)
        .collect();
    let mut whole = true;
    for id in ids {
        let Ok(s) = doc.get_object(id).and_then(Object::as_stream) else { continue };
        let dpi = uses.dpi.get(&id).copied().filter(|d| d.is_finite() && *d < 1e6).unwrap_or(USUAL_DPI);
        match image(engine, doc, s, dpi, r) {
            Ok(Some((mut new, mask))) => {
                if let Some(m) = mask {
                    new.dict.set("SMask", doc.add_object(m));
                }
                doc.objects.insert(id, new.into());
            }
            Ok(None) => {}
            Err(_) => whole = false,
        }
    }
    Ok(whole)
}

pub fn image(
    engine: &Arc<Engine>,
    doc: &Document,
    s: &Stream,
    dpi: f64,
    r: &Recolor,
) -> Result<Option<(Stream, Option<Stream>)>> {
    let (w, h) = picture::size(doc, s);
    if w as usize * h as usize > apollo_engine::MAX_PIXELS {
        return Err(Error::Unsupported("This picture is too large.".into()));
    }
    let keyed = matches!(st::get(doc, &s.dict, "Mask"), Some(Object::Array(_)));
    let (header, mut data) = picture::samples(engine, doc, s, false)?;
    let old = data.clone();
    (r.pixels)(&mut data, header.width as usize, dpi);
    if data == old {
        return Ok(None);
    }
    let gray = data.chunks_exact(3).all(|p| p[0] == p[1] && p[1] == p[2]);
    let header = Header { pixels: if gray { Pixels::Gray } else { Pixels::Rgb }, ..header };
    if gray {
        data = data.chunks_exact(3).map(|p| p[0]).collect();
    }
    let mut new = images::encode(s, &header, data, 92)?;
    let mut mask = None;
    if keyed {
        new.dict.remove(b"Mask");
        let page = picture::as_page(engine, doc, s, true, Color::BLACK)?;
        let o = RenderOptions { annotations: false, transparent: true, ..Default::default() };
        let alpha: Vec<u8> = page.render(0, &o)?.data.chunks_exact(4).map(|p| p[3]).collect();
        let about = Header { pixels: Pixels::Gray, ..header };
        let plain = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image" }, vec![]);
        mask = Some(images::lossless(&plain, &about, alpha)?);
    }
    Ok(Some((new, mask)))
}

pub fn gray(doc: &mut Document) -> Result<()> {
    let masks = soft_masks(doc);
    let to_gray = |space: &Space, v: &[f64], _: Use| {
        let c = space.rgb(v)?;
        let v = crate::encode::luma(c.r, c.g, c.b);
        Some(Color { r: v, g: v, b: v })
    };
    rewrite(doc, &Plan { color: &to_gray, keeps: None, inline: None }, &masks).map(|_| ())
}
