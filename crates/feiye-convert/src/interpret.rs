//! Walks page content with full graphics state and reports what it meets.
//!
//! Used wherever an export needs to know *where* and *how* something is drawn: image
//! positions, vector paths, which fonts are really used.

use crate::colorspace::Space;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use feiye_core::{Color, Error, Matrix, Result};
use feiye_doc::structure as st;
use std::collections::BTreeSet;

const MAX_FORM_DEPTH: usize = 12;
/// Operators processed per page, nested forms included.
const MAX_OPS: usize = 4_000_000;

#[derive(Clone)]
pub struct State {
    pub ctm: Matrix,
    /// None when the paint is a pattern or cannot be evaluated.
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    fill_space: Space,
    stroke_space: Space,
    pub fill_alpha: f64,
    pub stroke_alpha: f64,
    pub blend: String,
    pub soft_mask: bool,
    pub line_width: f64,
    pub cap: i64,
    pub join: i64,
    pub miter: f64,
    pub dash: (Vec<f64>, f64),
    pub text: Matrix,
    line: Matrix,
    leading: f64,
    /// Text rendering mode (3 = invisible).
    pub mode: i64,
    pub font: Option<FontRef>,
}

#[derive(Clone, PartialEq)]
pub struct FontRef {
    pub name: Vec<u8>,
    /// None for fonts written directly into the resources.
    pub id: Option<ObjectId>,
}

impl State {
    fn new() -> State {
        State {
            ctm: Matrix::IDENTITY,
            fill: Some(Color::BLACK),
            stroke: Some(Color::BLACK),
            fill_space: Space::Gray,
            stroke_space: Space::Gray,
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            blend: "Normal".into(),
            soft_mask: false,
            line_width: 1.0,
            cap: 0,
            join: 0,
            miter: 10.0,
            dash: (vec![], 0.0),
            text: Matrix::IDENTITY,
            line: Matrix::IDENTITY,
            leading: 0.0,
            mode: 0,
            font: None,
        }
    }
}

pub struct Context<'a> {
    pub doc: &'a Document,
    pub resources: &'a Dictionary,
    pub state: &'a State,
    /// Depth of `q` nesting.
    pub saves: usize,
}

/// All methods have empty defaults; implement what is needed.
pub trait Visitor {
    /// Every operator, before it changes the state.
    fn op(&mut self, _c: &Context, _op: &Operation) {}
    /// After `q` (true) and `Q` (false) took effect.
    fn save(&mut self, _saved: bool) {}
    /// A drawn image: an XObject with its id, or an inline image without one.
    fn image(&mut self, _c: &Context, _id: Option<ObjectId>, _image: &Stream) {}
    /// Around the content of a form XObject. The state already includes the form's matrix.
    fn form(&mut self, _c: &Context, _form: &Stream, _begin: bool) {}
}

pub fn page(doc: &Document, page: ObjectId, visitor: &mut dyn Visitor) -> Result<()> {
    let empty = Dictionary::new();
    let resources = st::inherited(doc, page, "Resources").and_then(st::as_dict).unwrap_or(&empty);
    let data = doc.get_page_content_with_limit(page, crate::MAX_INFLATE).map_err(Error::pdf)?;
    let mut w = Walker { doc, hidden_layers: hidden_layers(doc), visitor, ops: 0, open_forms: vec![] };
    w.content(&data, resources, State::new())
}

/// Content that is not part of a page, such as an annotation appearance.
pub fn form(doc: &Document, form: &Stream, visitor: &mut dyn Visitor) -> Result<()> {
    let mut w = Walker { doc, hidden_layers: hidden_layers(doc), visitor, ops: 0, open_forms: vec![] };
    w.run_form(form, &Dictionary::new(), &State::new(), 0)
}

/// Layers that are off when the document opens.
fn hidden_layers(doc: &Document) -> BTreeSet<ObjectId> {
    let Some(oc) = doc.catalog().ok().and_then(|c| st::dict(doc, c, "OCProperties")) else { return Default::default() };
    let Some(d) = st::dict(doc, oc, "D") else { return Default::default() };
    let ids = |d: &Dictionary, k: &str| -> BTreeSet<ObjectId> {
        st::array(doc, d, k).into_iter().flatten().filter_map(|o| o.as_reference().ok()).collect()
    };
    let mut off = ids(d, "OFF");
    if st::name(doc, d, "BaseState").as_deref() == Some("OFF") {
        off = ids(oc, "OCGs").difference(&ids(d, "ON")).copied().collect();
    }
    off
}

struct Walker<'a, 'v> {
    doc: &'a Document,
    hidden_layers: BTreeSet<ObjectId>,
    visitor: &'v mut dyn Visitor,
    ops: usize,
    open_forms: Vec<ObjectId>,
}

impl Walker<'_, '_> {
    fn is_hidden(&self, oc: Option<&Object>) -> bool {
        let Some(oc) = oc else { return false };
        if self.hidden_layers.is_empty() {
            return false;
        }
        if oc.as_reference().is_ok_and(|id| self.hidden_layers.contains(&id)) {
            return true;
        }
        let Some(d) = st::as_dict(st::resolve(self.doc, oc)) else { return false };
        let groups: Vec<ObjectId> = match d.get(b"OCGs") {
            Ok(Object::Reference(id)) if self.doc.get_object(*id).is_ok_and(|o| o.as_array().is_err()) => vec![*id],
            Ok(o) => {
                let a = st::resolve(self.doc, o).as_array();
                a.into_iter().flatten().filter_map(|o| o.as_reference().ok()).collect()
            }
            Err(_) => vec![],
        };
        if groups.is_empty() {
            return false;
        }
        let off = |id: &ObjectId| self.hidden_layers.contains(id);
        match st::name(self.doc, d, "P").as_deref() {
            Some("AllOn") => groups.iter().any(off),
            Some("AnyOff") => !groups.iter().any(off),
            Some("AllOff") => !groups.iter().all(off),
            _ => groups.iter().all(off),
        }
    }

    fn content(&mut self, data: &[u8], res: &Dictionary, start: State) -> Result<()> {
        let content = Content::decode(data).map_err(Error::pdf)?;
        let mut s = start;
        let mut stack: Vec<State> = vec![];
        // One entry per open marked-content section: is it a hidden layer?
        let mut marked: Vec<bool> = vec![];
        for op in &content.operations {
            self.ops += 1;
            if self.ops > MAX_OPS {
                return Err(Error::Pdf("This page is too complex to convert.".into()));
            }
            let a = &op.operands;
            let v: Vec<f64> = a.iter().filter_map(st::number).collect();
            let hidden = marked.contains(&true);
            if !hidden {
                self.visitor.op(&Context { doc: self.doc, resources: res, state: &s, saves: stack.len() }, op);
            }
            match (op.operator.as_str(), &v[..]) {
                ("q", _) => {
                    stack.push(s.clone());
                    self.visitor.save(true);
                }
                ("Q", _) => {
                    if let Some(old) = stack.pop() {
                        s = old;
                        self.visitor.save(false);
                    }
                }
                ("cm", &[a, b, c, d, e, f]) => s.ctm = Matrix([a, b, c, d, e, f]).then(&s.ctm),
                ("w", &[w]) => s.line_width = w,
                ("J", &[v]) => s.cap = v as i64,
                ("j", &[v]) => s.join = v as i64,
                ("M", &[v]) => s.miter = v,
                ("d", v) => {
                    s.dash =
                        (a.first().map(|o| st::numbers(self.doc, o)).unwrap_or_default(), *v.last().unwrap_or(&0.0))
                }
                ("gs", _) => self.ext_state(res, a.first(), &mut s),
                ("g" | "rg" | "k", v) => {
                    s.fill_space = device(op.operator.len(), &op.operator);
                    s.fill = s.fill_space.rgb(v);
                }
                ("G" | "RG" | "K", v) => {
                    s.stroke_space = device(op.operator.len(), &op.operator);
                    s.stroke = s.stroke_space.rgb(v);
                }
                ("cs", _) => {
                    s.fill_space = a.first().map_or(Space::Unknown, |o| Space::parse(self.doc, res, o, 0));
                    s.fill = s.fill_space.initial();
                }
                ("CS", _) => {
                    s.stroke_space = a.first().map_or(Space::Unknown, |o| Space::parse(self.doc, res, o, 0));
                    s.stroke = s.stroke_space.initial();
                }
                ("sc" | "scn", v) => s.fill = s.fill_space.rgb(v),
                ("SC" | "SCN", v) => s.stroke = s.stroke_space.rgb(v),
                ("BT", _) => (s.text, s.line) = (Matrix::IDENTITY, Matrix::IDENTITY),
                ("Tr", &[m]) => s.mode = m as i64,
                ("TL", &[v]) => s.leading = v,
                ("Tf", _) => {
                    if let Some(Ok(name)) = a.first().map(Object::as_name) {
                        let entry = st::dict(self.doc, res, "Font").and_then(|f| f.get(name).ok());
                        s.font = Some(FontRef { name: name.to_vec(), id: entry.and_then(|o| o.as_reference().ok()) });
                    }
                }
                ("Td", &[x, y]) => next_line(&mut s, x, y),
                ("TD", &[x, y]) => {
                    s.leading = -y;
                    next_line(&mut s, x, y);
                }
                ("Tm", &[a, b, c, d, e, f]) => {
                    (s.text, s.line) = (Matrix([a, b, c, d, e, f]), Matrix([a, b, c, d, e, f]))
                }
                ("T*" | "'" | "\"", _) => {
                    let y = -s.leading;
                    next_line(&mut s, 0.0, y);
                }
                ("BDC", _) => marked.push(
                    a.first().is_some_and(|t| t.as_name().is_ok_and(|n| n == b"OC"))
                        && self.is_hidden(match a.get(1) {
                            Some(Object::Name(n)) => st::dict(self.doc, res, "Properties").and_then(|p| p.get(n).ok()),
                            o => o,
                        }),
                ),
                ("BMC", _) => marked.push(false),
                ("EMC", _) => {
                    marked.pop();
                }
                ("BI", _) if !hidden => {
                    if let Some(Object::Stream(image)) = a.first() {
                        let image = expand_inline(image, res);
                        self.visitor.image(
                            &Context { doc: self.doc, resources: res, state: &s, saves: stack.len() },
                            None,
                            &image,
                        );
                    }
                }
                ("Do", _) if !hidden => {
                    if let Some(Ok(name)) = a.first().map(Object::as_name) {
                        self.xobject(name, res, &s, stack.len())?;
                    }
                }
                _ => {}
            }
        }
        // Unbalanced content must not leave a visitor's own stack out of step.
        stack.iter().for_each(|_| self.visitor.save(false));
        Ok(())
    }

    fn xobject(&mut self, name: &[u8], res: &Dictionary, s: &State, saves: usize) -> Result<()> {
        let Some(entry) = st::dict(self.doc, res, "XObject").and_then(|d| d.get(name).ok()) else { return Ok(()) };
        let Object::Stream(stream) = st::resolve(self.doc, entry) else { return Ok(()) };
        if self.is_hidden(stream.dict.get(b"OC").ok()) {
            return Ok(());
        }
        let id = entry.as_reference().ok();
        match st::name(self.doc, &stream.dict, "Subtype").as_deref() {
            Some("Image") => {
                self.visitor.image(&Context { doc: self.doc, resources: res, state: s, saves }, id, stream);
                Ok(())
            }
            Some("Form") => {
                if self.open_forms.len() >= MAX_FORM_DEPTH || id.is_some_and(|id| self.open_forms.contains(&id)) {
                    return Ok(());
                }
                self.open_forms.push(id.unwrap_or_default());
                let result = self.run_form(stream, res, s, saves);
                self.open_forms.pop();
                result
            }
            _ => Ok(()),
        }
    }

    fn run_form(&mut self, form: &Stream, outer: &Dictionary, s: &State, saves: usize) -> Result<()> {
        let mut inner = s.clone();
        let m = st::get(self.doc, &form.dict, "Matrix").map(|o| st::numbers(self.doc, o)).unwrap_or_default();
        if let Ok(m) = <[f64; 6]>::try_from(m) {
            inner.ctm = Matrix(m).then(&s.ctm);
        }
        let res = st::dict(self.doc, &form.dict, "Resources").unwrap_or(outer);
        let data = form.get_plain_content_with_limit(crate::MAX_INFLATE).map_err(Error::pdf)?;
        self.visitor.form(&Context { doc: self.doc, resources: res, state: &inner, saves }, form, true);
        let result = self.content(&data, res, inner.clone());
        self.visitor.form(&Context { doc: self.doc, resources: res, state: &inner, saves }, form, false);
        result
    }

    fn ext_state(&self, res: &Dictionary, name: Option<&Object>, s: &mut State) {
        let gs = name
            .and_then(|n| n.as_name().ok())
            .and_then(|n| st::dict(self.doc, st::dict(self.doc, res, "ExtGState")?, &String::from_utf8_lossy(n)));
        let Some(gs) = gs else { return };
        let num = |k| st::num(self.doc, gs, k);
        s.fill_alpha = num("ca").unwrap_or(s.fill_alpha).clamp(0.0, 1.0);
        s.stroke_alpha = num("CA").unwrap_or(s.stroke_alpha).clamp(0.0, 1.0);
        s.line_width = num("LW").unwrap_or(s.line_width);
        s.cap = num("LC").map_or(s.cap, |v| v as i64);
        s.join = num("LJ").map_or(s.join, |v| v as i64);
        s.miter = num("ML").unwrap_or(s.miter);
        if let Some([pattern, phase]) = st::array(self.doc, gs, "D").map(Vec::as_slice) {
            s.dash = (st::numbers(self.doc, pattern), st::number(phase).unwrap_or(0.0));
        }
        if let Some(m) = st::get(self.doc, gs, "SMask") {
            s.soft_mask = m.as_name().map_or(true, |n| n != b"None");
        }
        match st::get(self.doc, gs, "BM") {
            Some(Object::Name(n)) => s.blend = String::from_utf8_lossy(n).into_owned(),
            Some(Object::Array(a)) => {
                if let Some(n) = a.first().and_then(|n| n.as_name().ok()) {
                    s.blend = String::from_utf8_lossy(n).into_owned();
                }
            }
            _ => {}
        }
    }
}

fn device(len: usize, op: &str) -> Space {
    match (len, op) {
        (2, _) => Space::Rgb,
        (_, "k" | "K") => Space::Cmyk,
        _ => Space::Gray,
    }
}

fn next_line(s: &mut State, x: f64, y: f64) {
    s.line = Matrix::translate(x, y).then(&s.line);
    s.text = s.line;
}

/// Rewrites the abbreviated keys and names of an inline image as an image XObject.
pub fn expand_inline(image: &Stream, res: &Dictionary) -> Stream {
    let long = |v: &Object, colours: bool| -> Object {
        let one = |n: &[u8]| -> Vec<u8> {
            match (n, colours) {
                (b"G", true) => b"DeviceGray".to_vec(),
                (b"RGB", true) => b"DeviceRGB".to_vec(),
                (b"CMYK", true) => b"DeviceCMYK".to_vec(),
                (b"I", true) => b"Indexed".to_vec(),
                (b"AHx", _) => b"ASCIIHexDecode".to_vec(),
                (b"A85", _) => b"ASCII85Decode".to_vec(),
                (b"LZW", _) => b"LZWDecode".to_vec(),
                (b"Fl", _) => b"FlateDecode".to_vec(),
                (b"RL", _) => b"RunLengthDecode".to_vec(),
                (b"CCF", _) => b"CCITTFaxDecode".to_vec(),
                (b"DCT", _) => b"DCTDecode".to_vec(),
                _ => n.to_vec(),
            }
        };
        match v {
            Object::Name(n) => {
                let named = res.get(b"ColorSpace").ok().and_then(|d| d.as_dict().ok()).and_then(|d| d.get(n).ok());
                match named {
                    Some(o) if colours => o.clone(),
                    _ => Object::Name(one(n)),
                }
            }
            Object::Array(a) => Object::Array(
                a.iter().map(|o| if let Object::Name(n) = o { Object::Name(one(n)) } else { o.clone() }).collect(),
            ),
            o => o.clone(),
        }
    };
    let mut d = Dictionary::new();
    for (k, v) in image.dict.iter() {
        match k.as_slice() {
            b"BPC" | b"BitsPerComponent" => d.set("BitsPerComponent", v.clone()),
            b"CS" | b"ColorSpace" => d.set("ColorSpace", long(v, true)),
            b"D" | b"Decode" => d.set("Decode", v.clone()),
            b"DP" | b"DecodeParms" => d.set("DecodeParms", v.clone()),
            b"F" | b"Filter" => d.set("Filter", long(v, false)),
            b"H" | b"Height" => d.set("Height", v.clone()),
            b"IM" | b"ImageMask" => d.set("ImageMask", v.clone()),
            b"W" | b"Width" => d.set("Width", v.clone()),
            _ => {}
        }
    }
    d.set("Type", st::name_object("XObject"));
    d.set("Subtype", st::name_object("Image"));
    Stream::new(d, image.content.clone())
}
