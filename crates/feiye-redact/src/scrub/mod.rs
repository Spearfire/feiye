//! Rewrites content streams so that nothing inside the given regions remains.
//!
//! Operators that do not touch a region are copied byte for byte. The rest is replaced:
//! glyphs leave their strings, shapes are cut geometrically, pixels are overwritten, and
//! nested forms, patterns and soft masks are copied and cleaned the same way.

mod paths;
mod show;

use crate::fonts::{FontInfo, MAX_STREAM};
use crate::images::{self, Erased};
use feiye_content::lexer::{Lexer, Op};
use paths::Path;
use show::{Line, TextState};
use feiye_core::{Error, Matrix, Rect, Result};
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId, Stream, Writer};
use feiye_doc::structure as st;
use feiye_render::Engine;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

const MAX_DEPTH: usize = 12;
/// Upper bound on work for one document, against files built to explode.
const MAX_OPS: usize = 50_000_000;
/// A pattern repeated more often than this inside a region is texture, not information.
const MAX_TILES: i64 = 64;

pub struct Scrubber<'d> {
    pub doc: &'d mut Document,
    pub engine: &'d Arc<Engine>,
    pub regions: Vec<Rect>,
    /// Second attempt: any contact removes the whole string.
    pub strict: bool,
    /// Give erased pixels the colours around them. Black would show through at the edge of a lighter cover.
    pub blend: bool,
    /// Originals of everything that was replaced or dropped.
    pub retired: HashSet<ObjectId>,
    /// Marked content that lost something: the form it is in, if any, and its id.
    pub marks: HashSet<(Option<ObjectId>, i64)>,
    /// Remove text drawn with the invisible render mode, wherever it is.
    pub invisible: bool,
    /// Remove everything on these layers, wherever it is.
    pub off: HashSet<ObjectId>,
    /// Boxes of pictures that lost every pixel, although they reach beyond the regions.
    pub gone: Vec<Rect>,
    /// Number of operators removed or replaced.
    pub removed: usize,
    fonts: HashMap<ObjectId, Rc<FontInfo>>,
    ops: usize,
}

/// A cleaned stream.
pub struct Clean {
    pub content: Vec<u8>,
    pub resources: Dictionary,
}

enum Outcome {
    Keep,
    Drop,
    New(ObjectId),
}

#[derive(Clone)]
struct State {
    ctm: Matrix,
    clip: Option<Rect>,
    line_width: f64,
    text: TextState,
    /// Current pattern for fill and stroke: its name and the segment that selected it.
    patterns: [Option<(Vec<u8>, usize)>; 2],
}

struct Segment {
    span: Range<usize>,
    /// Replaces the source when set.
    text: Option<Vec<u8>>,
    /// Used instead when the text object had to be laid out afresh.
    fresh: Option<Vec<u8>>,
}

struct Mark {
    segment: usize,
    removals: usize,
    tag: Vec<u8>,
    properties: Option<Dictionary>,
    /// Where they are stored, unless in the content itself.
    source: Option<ObjectId>,
    id: Option<i64>,
    /// Belongs to a layer that is being removed.
    off: bool,
}

/// Progress through one stream.
struct Run<'r> {
    src: &'r [u8],
    res: &'r Dictionary,
    base: Matrix,
    depth: usize,
    container: Option<ObjectId>,
    out: Vec<Segment>,
    state: State,
    stack: Vec<State>,
    tm: Matrix,
    tlm: Matrix,
    text_start: usize,
    text_dirty: bool,
    lines: Vec<Line>,
    path: Path,
    marks: Vec<Mark>,
    removals: usize,
    added: Vec<(&'static str, String, Object)>,
}

impl Run<'_> {
    fn last(&mut self) -> &mut Segment {
        self.out.last_mut().expect("a segment is pushed before each operator is handled")
    }
    fn replace(&mut self, text: Vec<u8>) {
        self.last().text = Some(text);
        self.removals += 1;
    }
    fn name(&mut self, category: &'static str, id: ObjectId) -> String {
        let name = format!("SgR{}", id.0);
        self.added.push((category, name.clone(), id.into()));
        name
    }
}

pub fn write(o: &Object, out: &mut Vec<u8>) {
    // Writing to memory cannot fail.
    let _ = Writer::write_object(out, o);
}
pub fn n(v: f64) -> String {
    let s = format!("{v:.7}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.into() }
}

fn matrix(args: &[Object]) -> Option<Matrix> {
    let v: Vec<f64> = args.iter().map(st::number).collect::<Option<_>>()?;
    let v = &v[v.len().checked_sub(6)?..];
    Some(Matrix([v[0], v[1], v[2], v[3], v[4], v[5]]))
}

impl<'d> Scrubber<'d> {
    pub fn new(doc: &'d mut Document, engine: &'d Arc<Engine>) -> Self {
        Scrubber {
            doc,
            engine,
            regions: vec![],
            strict: false,
            blend: false,
            retired: HashSet::new(),
            marks: HashSet::new(),
            invisible: false,
            off: HashSet::new(),
            gone: vec![],
            removed: 0,
            fonts: HashMap::new(),
            ops: 0,
        }
    }

    fn touches(&self, r: &Rect) -> bool {
        // Lines have no area, so give everything a little.
        let r = r.inflate(0.01);
        self.regions.iter().any(|x| x.intersect(&r).is_some())
    }

    /// Cleans one stream. `None` when nothing in it touches a region.
    pub fn stream(
        &mut self,
        src: &[u8],
        res: &Dictionary,
        ctm: Matrix,
        depth: usize,
        container: Option<ObjectId>,
    ) -> Result<Option<Clean>> {
        let state = State { ctm, clip: None, line_width: 1.0, text: TextState::default(), patterns: [None, None] };
        let mut r = Run {
            src,
            res,
            base: ctm,
            depth,
            container,
            out: vec![],
            state,
            stack: vec![],
            tm: Matrix::IDENTITY,
            tlm: Matrix::IDENTITY,
            text_start: 0,
            text_dirty: false,
            lines: vec![],
            path: Path::default(),
            marks: vec![],
            removals: 0,
            added: vec![],
        };
        for op in Lexer::new(src) {
            self.ops += 1;
            if self.ops > MAX_OPS {
                return Err(Error::Unsupported("This page is too complex to redact.".into()));
            }
            r.out.push(Segment { span: op.span.clone(), text: None, fresh: None });
            self.op(&mut r, &op)?;
        }
        self.end_text(&mut r);
        self.removed += r.removals;
        while !r.marks.is_empty() {
            self.end_mark(&mut r);
        }
        if r.out.iter().all(|s| s.text.is_none()) {
            return Ok(None);
        }
        let mut content = Vec::with_capacity(src.len());
        for s in &r.out {
            content.extend_from_slice(s.text.as_deref().unwrap_or(&src[s.span.clone()]));
            content.push(b'\n');
        }
        let mut resources = res.clone();
        for (category, name, value) in r.added {
            let mut d = st::dict(self.doc, &resources, category).cloned().unwrap_or_default();
            d.set(name, value);
            resources.set(category, d);
        }
        prune(self.doc, &content, &mut resources);
        Ok(Some(Clean { content, resources }))
    }

    fn op(&mut self, r: &mut Run, op: &Op) -> Result<()> {
        if r.marks.iter().any(|m| m.off) {
            match op.name.as_slice() {
                b"Do" | b"sh" | b"BI" => {
                    let id = op.args.last().and_then(|o| o.as_name().ok()).and_then(|n| {
                        st::dict(self.doc, r.res, "XObject")?.get(n).ok()?.as_reference().ok()
                    });
                    self.retired.extend(id);
                    return Ok(r.replace(vec![]));
                }
                b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"S" | b"s" => return Ok(r.replace(b"n".to_vec())),
                _ => {}
            }
        }
        let num = |i: usize| op.args.get(i).and_then(st::number);
        let name = || op.args.last().and_then(|o| o.as_name().ok());
        match op.name.as_slice() {
            b"q" => {
                if r.stack.len() < 512 {
                    r.stack.push(r.state.clone());
                }
            }
            b"Q" => {
                if let Some(s) = r.stack.pop() {
                    r.state = s;
                }
            }
            b"cm" => {
                if let Some(m) = matrix(&op.args) {
                    r.state.ctm = m.then(&r.state.ctm);
                }
            }
            b"w" => r.state.line_width = num(0).unwrap_or(1.0),
            b"gs" => self.graphics_state(r, name())?,
            b"scn" | b"sc" | b"SCN" | b"SC" => {
                let stroke = op.name[0] == b'S';
                let segment = r.out.len() - 1;
                r.state.patterns[stroke as usize] = name().map(|p| (p.to_vec(), segment));
            }
            b"g" | b"rg" | b"k" | b"cs" => r.state.patterns[0] = None,
            b"G" | b"RG" | b"K" | b"CS" => r.state.patterns[1] = None,
            b"BT" | b"ET" | b"Tf" | b"Tc" | b"Tw" | b"Tz" | b"TL" | b"Ts" | b"Tr" | b"Tm" | b"Td" | b"TD" | b"T*" | b"Tj" | b"TJ"
            | b"'" | b"\"" => self.text(r, op),
            b"m" | b"l" | b"c" | b"v" | b"y" | b"h" | b"re" | b"W" | b"W*" => {
                let at = r.out.len() - 1;
                r.path.add(op, &r.state.ctm, at);
            }
            b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"S" | b"s" | b"n" => self.paint(r, &op.name)?,
            b"sh" => self.shading(r, name()),
            b"Do" => self.object(r, name())?,
            b"BI" => {
                if let Some((d, data)) = &op.inline {
                    let s = self.inline_image(r, d, data.clone());
                    match self.image(&s, &r.state.ctm) {
                        Outcome::Keep => {}
                        Outcome::Drop => r.replace(vec![]),
                        Outcome::New(id) => {
                            let n = r.name("XObject", id);
                            r.replace(format!("/{n} Do").into_bytes());
                        }
                    }
                }
            }
            b"BMC" | b"BDC" => {
                let named = match op.args.get(1) {
                    Some(Object::Name(n)) => st::dict(self.doc, r.res, "Properties").and_then(|p| p.get(n).ok()),
                    _ => None,
                };
                let properties = named.map(|o| st::resolve(self.doc, o)).or(op.args.get(1)).and_then(st::as_dict).cloned();
                let source = named.and_then(|o| o.as_reference().ok());
                let id = properties.as_ref().and_then(|p| st::int(self.doc, p, "MCID"));
                let off = named.is_some_and(|l| self.is_off(l));
                if off {
                    // The mark has to stay balanced, but no longer names the layer.
                    r.last().text = Some(b"/Span BMC".to_vec());
                }
                let tag = op.args.first().and_then(|o| o.as_name().ok()).unwrap_or(b"Span").to_vec();
                r.marks.push(Mark { segment: r.out.len() - 1, removals: r.removals, tag, properties, source, id, off });
            }
            b"EMC" => self.end_mark(r),
            _ => {}
        }
        Ok(())
    }

    /// Replacement text attached to content that is gone must go too.
    fn end_mark(&mut self, r: &mut Run) {
        let Some(m) = r.marks.pop() else { return };
        if m.removals == r.removals {
            return;
        }
        if let Some(id) = m.id {
            self.marks.insert((r.container, id));
        }
        let Some(mut p) = m.properties else { return };
        let secrets = [&b"ActualText"[..], b"Alt", b"E"];
        if !secrets.iter().any(|k| p.has(k)) {
            return;
        }
        for k in secrets {
            p.remove(k);
        }
        self.retired.extend(m.source);
        let id = self.doc.add_object(p);
        let name = r.name("Properties", id);
        let mut text = vec![];
        write(&Object::Name(m.tag), &mut text);
        text.extend(format!(" /{name} BDC").bytes());
        r.out[m.segment].text = Some(text);
    }

    fn graphics_state(&mut self, r: &mut Run, name: Option<&[u8]>) -> Result<()> {
        let found = name.and_then(|n| {
            let g = st::dict(self.doc, r.res, "ExtGState")?.get(n).ok()?;
            Some((g.as_reference().ok(), st::as_dict(st::resolve(self.doc, g))?.clone()))
        });
        let Some((id, mut g)) = found else { return Ok(()) };
        if let Some(f) = st::array(self.doc, &g, "Font").cloned() {
            if let (Some(font), Some(size)) = (f.first(), f.get(1).and_then(st::number)) {
                r.state.text.font = Some(self.font(font));
                r.state.text.size = size;
            }
        }
        if let Some(w) = st::num(self.doc, &g, "LW") {
            r.state.line_width = w;
        }
        let Some(mut mask) = st::dict(self.doc, &g, "SMask").cloned() else { return Ok(()) };
        let Ok(form) = mask.get(b"G").and_then(Object::as_reference) else { return Ok(()) };
        match self.form(form, &r.state.ctm, r.res, r.depth + 1)? {
            Outcome::Keep => {}
            outcome => {
                match outcome {
                    Outcome::New(clean) => {
                        mask.set("G", clean);
                        g.set("SMask", mask);
                    }
                    _ => g.set("SMask", "None"),
                }
                self.retired.extend(id);
                let id = self.doc.add_object(g);
                let n = r.name("ExtGState", id);
                r.replace(format!("/{n} gs").into_bytes());
            }
        }
        Ok(())
    }

    fn shading(&mut self, r: &mut Run, name: Option<&[u8]>) {
        let clip = r.state.clip.unwrap_or(Rect::new(-1e6, -1e6, 1e6, 1e6));
        let covered = self.regions.iter().any(|x| x.inflate(0.5).intersect(&clip) == Some(clip));
        let found = name.and_then(|n| st::dict(self.doc, r.res, "Shading")?.get(n).ok());
        let mesh = || Some(is_mesh(self.doc, st::as_dict(st::resolve(self.doc, found?))?));
        if covered || self.touches(&clip) && mesh().unwrap_or(true) {
            self.retired.extend(found.and_then(|o| o.as_reference().ok()));
            r.replace(vec![]);
        }
    }

    fn object(&mut self, r: &mut Run, name: Option<&[u8]>) -> Result<()> {
        let id = name.and_then(|n| st::dict(self.doc, r.res, "XObject")?.get(n).ok()?.as_reference().ok());
        let Some(id) = id else { return Ok(()) };
        let Ok(Object::Stream(s)) = self.doc.get_object(id) else { return Ok(()) };
        let off = s.dict.get(b"OC").is_ok_and(|l| self.is_off(l));
        let outcome = match st::name(self.doc, &s.dict, "Subtype").as_deref() {
            _ if off => Outcome::Drop,
            Some("Image") => {
                let s = s.clone();
                self.image(&s, &r.state.ctm)
            }
            Some("Form") => self.form(id, &r.state.ctm, r.res, r.depth + 1)?,
            // PostScript and unknown kinds do not show up, so nobody would notice them.
            _ if !self.regions.is_empty() => Outcome::Drop,
            _ => Outcome::Keep,
        };
        match outcome {
            Outcome::Keep => return Ok(()),
            Outcome::Drop => r.replace(vec![]),
            Outcome::New(new) => {
                let n = r.name("XObject", new);
                r.replace(format!("/{n} Do").into_bytes());
            }
        }
        self.retired.insert(id);
        Ok(())
    }

    fn form(&mut self, id: ObjectId, ctm: &Matrix, parent: &Dictionary, depth: usize) -> Result<Outcome> {
        let Ok(Object::Stream(s)) = self.doc.get_object(id) else { return Ok(Outcome::Keep) };
        let mut dict = s.dict.clone();
        let m = st::get(self.doc, &dict, "Matrix").and_then(|o| matrix(o.as_array().ok()?)).unwrap_or(Matrix::IDENTITY);
        let ctm = m.then(ctm);
        let content = s.get_plain_content_with_limit(MAX_STREAM);
        let (Ok(content), true) = (content, depth < MAX_DEPTH) else {
            let bbox = st::rect(self.doc, &dict, "BBox").map(|b| ctm.apply_rect(&b));
            return Ok(if bbox.is_some_and(|b| !self.touches(&b)) { Outcome::Keep } else { Outcome::Drop });
        };
        let res = st::dict(self.doc, &dict, "Resources").unwrap_or(parent).clone();
        let Some(clean) = self.stream(&content, &res, ctm, depth, Some(id))? else { return Ok(Outcome::Keep) };
        for k in ["Filter", "DecodeParms", "Length", "Metadata", "PieceInfo", "OPI", "Ref", "PS"] {
            dict.remove(k.as_bytes());
        }
        dict.set("Resources", clean.resources);
        let mut s = Stream::new(dict, clean.content);
        let _ = s.compress();
        Ok(Outcome::New(self.doc.add_object(s)))
    }

    /// Erases the pixels of an image drawn with `ctm`.
    fn image(&mut self, s: &Stream, ctm: &Matrix) -> Outcome {
        let shown = ctm.apply_rect(&Rect::new(0.0, 0.0, 1.0, 1.0));
        if !self.touches(&shown) {
            return Outcome::Keep;
        }
        let Some(back) = ctm.invert() else { return Outcome::Drop };
        let mut areas = vec![];
        for r in &self.regions {
            let b = back.apply_rect(r);
            let a = [b.x0.max(0.0), (1.0 - b.y1).max(0.0), b.x1.min(1.0), (1.0 - b.y0).min(1.0)];
            if a[0] < a[2] && a[1] < a[3] {
                areas.push(a);
            }
        }
        if areas.is_empty() {
            return Outcome::Keep;
        }
        if areas.iter().any(|a| a[0] <= 0.001 && a[1] <= 0.001 && a[2] >= 0.999 && a[3] >= 0.999) {
            return Outcome::Drop;
        }
        match images::erase(self.doc, self.engine, s, &areas, self.blend) {
            Erased::Rest(new) => Outcome::New(self.doc.add_object(new)),
            Erased::Nothing => {
                self.gone.push(shown);
                Outcome::Drop
            }
            Erased::Unreadable => Outcome::Drop,
        }
    }

    /// An inline image as the ordinary image it could have been.
    fn inline_image(&self, r: &Run, d: &Dictionary, data: Range<usize>) -> Stream {
        const LONG: [(&[u8], &str); 9] = [
            (b"BPC", "BitsPerComponent"), (b"CS", "ColorSpace"), (b"D", "Decode"), (b"DP", "DecodeParms"), (b"F", "Filter"),
            (b"H", "Height"), (b"IM", "ImageMask"), (b"I", "Interpolate"), (b"W", "Width"),
        ];
        let mut out = Dictionary::new();
        out.set("Type", "XObject");
        out.set("Subtype", "Image");
        for (k, v) in d.iter() {
            let key = LONG.iter().find(|l| l.0 == k.as_slice()).map_or(k.clone(), |l| l.1.into());
            out.set(key, v.clone());
        }
        if let Ok(Object::Name(cs)) = out.get(b"ColorSpace") {
            let known = match cs.as_slice() {
                b"G" => Some(Object::Name(b"DeviceGray".to_vec())),
                b"RGB" => Some(Object::Name(b"DeviceRGB".to_vec())),
                b"CMYK" => Some(Object::Name(b"DeviceCMYK".to_vec())),
                n => st::dict(self.doc, r.res, "ColorSpace").and_then(|c| c.get(n).ok()).cloned(),
            };
            if let Some(k) = known {
                out.set("ColorSpace", k);
            }
        }
        let long = |n: &[u8]| -> &'static str {
            match n {
                b"AHx" => "ASCIIHexDecode",
                b"A85" => "ASCII85Decode",
                b"LZW" => "LZWDecode",
                b"Fl" => "FlateDecode",
                b"RL" => "RunLengthDecode",
                b"CCF" => "CCITTFaxDecode",
                b"DCT" => "DCTDecode",
                _ => "",
            }
        };
        let expand = |o: &Object| match o {
            Object::Name(n) if !long(n).is_empty() => Object::Name(long(n).into()),
            o => o.clone(),
        };
        match out.get(b"Filter").cloned() {
            Ok(Object::Array(a)) => out.set("Filter", a.iter().map(expand).collect::<Vec<_>>()),
            Ok(o) => out.set("Filter", expand(&o)),
            Err(_) => {}
        }
        Stream::new(out, r.src[data].to_vec())
    }

    /// Whether a layer, or a group of layers, is among those being removed.
    pub fn is_off(&self, layer: &Object) -> bool {
        let known = |o: &Object| o.as_reference().is_ok_and(|id| self.off.contains(&id));
        if self.off.is_empty() || known(layer) {
            return !self.off.is_empty();
        }
        let Some(d) = st::as_dict(st::resolve(self.doc, layer)) else { return false };
        let members: Vec<&Object> = match st::get(self.doc, d, "OCGs") {
            Some(Object::Array(a)) => a.iter().collect(),
            _ => d.get(b"OCGs").into_iter().collect(),
        };
        let off = members.iter().filter(|o| known(o)).count();
        match st::name(self.doc, d, "P").as_deref() {
            _ if members.is_empty() => false,
            Some("AllOn") => off > 0,
            Some("AnyOff") => off == 0,
            Some("AllOff") => off < members.len(),
            _ => off == members.len(),
        }
    }

    fn font(&mut self, o: &Object) -> Rc<FontInfo> {
        let load = |doc: &Document| {
            st::as_dict(st::resolve(doc, o)).map_or_else(FontInfo::unknown, |d| FontInfo::load(doc, d))
        };
        match o.as_reference() {
            Ok(id) => {
                let doc = &*self.doc;
                self.fonts.entry(id).or_insert_with(|| Rc::new(load(doc))).clone()
            }
            Err(_) => Rc::new(load(self.doc)),
        }
    }
}

fn is_mesh(doc: &Document, shading: &Dictionary) -> bool {
    !matches!(st::int(doc, shading, "ShadingType"), Some(1..=3))
}

/// Kinds of resources that can hold what was removed.
pub const PRUNED: [&str; 5] = ["XObject", "Pattern", "ExtGState", "Properties", "Shading"];

/// Removes resources the content no longer mentions, so nothing keeps the originals alive.
pub fn prune(doc: &Document, content: &[u8], res: &mut Dictionary) {
    let mut used = HashSet::new();
    names(doc, content, res, &mut used, 0);
    for category in PRUNED {
        let Some(old) = st::dict(doc, res, category) else { continue };
        let mut d = Dictionary::new();
        for (k, v) in old.iter().filter(|(k, _)| used.contains(&(category, (*k).clone()))) {
            d.set(k.clone(), v.clone());
        }
        res.set(category, d);
    }
}

/// Resource names used by a stream, including by forms that borrow its resources.
fn names(doc: &Document, content: &[u8], res: &Dictionary, used: &mut HashSet<(&'static str, Vec<u8>)>, depth: usize) {
    for op in Lexer::new(content) {
        let category = match op.name.as_slice() {
            b"Do" => "XObject",
            b"scn" | b"SCN" => "Pattern",
            b"gs" => "ExtGState",
            b"sh" => "Shading",
            b"BDC" | b"DP" => "Properties",
            _ => continue,
        };
        let Some(Object::Name(n)) = op.args.last() else { continue };
        if !used.insert((category, n.clone())) || category != "XObject" || depth > MAX_DEPTH {
            continue;
        }
        let form = st::dict(doc, res, "XObject").and_then(|x| x.get(n).ok()).map(|o| st::resolve(doc, o));
        if let Some(Object::Stream(s)) = form {
            if st::name(doc, &s.dict, "Subtype").as_deref() == Some("Form") && !s.dict.has(b"Resources") {
                if let Ok(c) = s.get_plain_content_with_limit(MAX_STREAM) {
                    names(doc, &c, res, used, depth + 1);
                }
            }
        }
    }
}
