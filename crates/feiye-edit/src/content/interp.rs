//! Runs a content stream far enough to know where every piece of text, image and path ends
//! up on the page, and what state it was drawn with.

use super::fonts::PdfFont;
use feiye_content::lexer::{self, Op};
use crate::util::stream_data;
use lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_core::{Color, Matrix, Point, Rect};
use feiye_doc::structure as st;
use std::collections::{HashMap, HashSet};

const MAX_FORM_DEPTH: u32 = 8;
/// Drawings can hold millions of paths; nobody edits those one by one.
const MAX_ITEMS: usize = 20_000;
const MAX_FORM_RUNS: usize = 5_000;

#[derive(Clone)]
pub struct State {
    pub ctm: Matrix,
    /// `None` for patterns and other colours without an RGB value.
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    /// Byte ranges of the operators that set the fill colour and the font.
    pub fill_src: Vec<(usize, usize)>,
    pub font_src: Option<(usize, usize)>,
    pub font: Option<usize>,
    /// Resource name of the font.
    pub font_name: Vec<u8>,
    pub size: f64,
    pub char_space: f64,
    pub word_space: f64,
    /// Horizontal scale, 1 = normal.
    pub stretch: f64,
    pub leading: f64,
    pub rise: f64,
    pub mode: i64,
    line_width: f64,
}

/// One text-showing operator.
#[derive(Clone)]
pub struct Show {
    pub op: usize,
    pub state: State,
    /// Text line matrix, after the line move `'` and `"` make.
    pub line: Matrix,
    /// Advance along the line before and by this operator, in text space.
    pub before: f64,
    pub advance: f64,
    pub text: String,
    /// The `BDC` whose `/ActualText` covers this text.
    pub actual: Option<usize>,
}

impl Show {
    pub fn tm(&self) -> Matrix {
        Matrix::translate(self.before, 0.0).then(&self.line)
    }
    fn at(&self, x: f64, y: f64) -> Point {
        self.tm().then(&self.state.ctm).apply([x, y + self.state.rise])
    }
    pub fn origin(&self) -> Point {
        self.at(0.0, 0.0)
    }
    pub fn end(&self) -> Point {
        self.at(self.advance, 0.0)
    }
    /// Unit vector of the writing direction and the size as seen on the page.
    pub fn axis(&self) -> (Point, f64) {
        let (o, x, y) = (self.at(0.0, 0.0), self.at(1.0, 0.0), self.at(0.0, 1.0));
        let d = [x[0] - o[0], x[1] - o[1]];
        let len = d[0].hypot(d[1]).max(1e-9);
        ([d[0] / len, d[1] / len], (y[0] - o[0]).hypot(y[1] - o[1]) * self.state.size.abs())
    }
    pub fn rect(&self, font: &PdfFont) -> Rect {
        let s = self.state.size;
        let (x, lo, hi) = (self.advance, font.descent * s, font.ascent * s);
        Rect::bounding([self.at(0.0, lo), self.at(x, lo), self.at(0.0, hi), self.at(x, hi)]).unwrap_or_default()
    }
}

pub enum Item {
    Text(Show),
    Image { op: usize, ctm: Matrix },
    Path { first: usize, last: usize, ctm: Matrix, rect: Rect, color: Option<Color>, clips: bool },
}

pub struct Drawn {
    pub item: Item,
    /// Drawn by a form XObject rather than by the page itself.
    pub nested: bool,
}

pub struct Program<'a> {
    pub ops: Vec<Op>,
    pub items: Vec<Drawn>,
    pub fonts: Vec<PdfFont<'a>>,
    /// Codes shown per font.
    pub seen: Vec<HashSet<u32>>,
    /// The stream ends with the graphics state it started with.
    pub clean: bool,
}

struct Machine<'a> {
    doc: &'a Document,
    fonts: Vec<PdfFont<'a>>,
    font_ids: HashMap<*const Dictionary, usize>,
    seen: Vec<HashSet<u32>>,
    items: Vec<Drawn>,
    /// Forms being run right now, to stop recursion, and how many ran in total.
    forms: Vec<ObjectId>,
    runs: usize,
}

pub fn run<'a>(doc: &'a Document, page: ObjectId, data: &[u8]) -> Program<'a> {
    let ops = lexer::parse(data);
    let mut m = Machine { doc, fonts: vec![], font_ids: HashMap::new(), seen: vec![], items: vec![], forms: vec![], runs: 0 };
    let res = st::inherited(doc, page, "Resources").and_then(st::as_dict);
    let start = State {
        ctm: Matrix::IDENTITY,
        fill: Some(Color::BLACK),
        stroke: Some(Color::BLACK),
        fill_src: vec![],
        font_src: None,
        font: None,
        font_name: vec![],
        size: 0.0,
        char_space: 0.0,
        word_space: 0.0,
        stretch: 1.0,
        leading: 0.0,
        rise: 0.0,
        mode: 0,
        line_width: 1.0,
    };
    let clean = m.execute(&ops, res, start, 0);
    Program { ops, items: m.items, fonts: m.fonts, seen: m.seen, clean }
}

impl<'a> Machine<'a> {
    fn push(&mut self, item: Item, depth: u32) {
        if self.items.len() < MAX_ITEMS {
            self.items.push(Drawn { item, nested: depth > 0 });
        }
    }

    fn font(&mut self, res: Option<&'a Dictionary>, name: &[u8]) -> Option<usize> {
        let fonts = st::dict(self.doc, res?, "Font")?;
        let d = st::as_dict(st::resolve(self.doc, fonts.get(name).ok()?))?;
        Some(self.load(d))
    }
    fn load(&mut self, d: &'a Dictionary) -> usize {
        if let Some(i) = self.font_ids.get(&(d as *const _)) {
            return *i;
        }
        self.fonts.push(PdfFont::load(self.doc, d));
        self.seen.push(HashSet::new());
        self.font_ids.insert(d, self.fonts.len() - 1);
        self.fonts.len() - 1
    }

    /// Returns whether the state is untouched at the end.
    fn execute(&mut self, ops: &[Op], res: Option<&'a Dictionary>, start: State, depth: u32) -> bool {
        let mut s = start;
        let mut stack: Vec<State> = vec![];
        let mut clean = true;
        let mut line = Matrix::IDENTITY;
        let mut x = 0.0;
        // Path under construction: first operator, bounds, whether it also clips.
        let mut path: Option<(usize, Option<Rect>, bool)> = None;
        let mut marked: Vec<Option<usize>> = vec![];

        for (i, op) in ops.iter().enumerate() {
            let src = (op.span.start, op.span.end);
            if stack.is_empty()
                && matches!(op.name.as_slice(), b"cm" | b"gs" | b"Tc" | b"Tw" | b"Tz" | b"Ts" | b"Tr" | b"W" | b"W*")
            {
                clean = false;
            }
            match op.name.as_slice() {
                b"q" => {
                    if stack.len() < 4096 {
                        stack.push(s.clone());
                    }
                }
                b"Q" => match stack.pop() {
                    Some(old) => s = old,
                    None => clean = false,
                },
                b"cm" => {
                    if let [a, b, c, d, e, f] = op.nums()[..] {
                        s.ctm = Matrix([a, b, c, d, e, f]).then(&s.ctm);
                    }
                }
                b"w" => s.line_width = op.num(0),
                b"gs" => {
                    let state = op.name_arg(0).and_then(|n| {
                        st::as_dict(st::resolve(self.doc, st::dict(self.doc, res?, "ExtGState")?.get(n).ok()?))
                    });
                    if let Some([f, size]) = state.and_then(|g| st::array(self.doc, g, "Font")).map(Vec::as_slice) {
                        if let Some(d) = st::as_dict(st::resolve(self.doc, f)) {
                            s.font = Some(self.load(d));
                            s.font_name.clear();
                            s.font_src = Some(src);
                            s.size = st::number(size).unwrap_or(0.0);
                        }
                    }
                }

                b"g" | b"rg" | b"k" => {
                    s.fill = Color::from_components(&op.nums());
                    s.fill_src = vec![src];
                }
                b"G" | b"RG" | b"K" => s.stroke = Color::from_components(&op.nums()),
                b"cs" => {
                    s.fill = self.initial_color(res, op);
                    s.fill_src = vec![src];
                }
                b"CS" => s.stroke = self.initial_color(res, op),
                b"sc" | b"scn" => {
                    s.fill = self.color(res, &s.fill_src, ops, op);
                    // Keep the colour space, replace an earlier colour in it.
                    let space = s.fill_src.first().copied();
                    s.fill_src = space.into_iter().chain([src]).collect();
                }
                b"SC" | b"SCN" => s.stroke = plain_color(op),

                b"BT" | b"ET" => {
                    line = Matrix::IDENTITY;
                    x = 0.0;
                }
                b"Tc" => s.char_space = op.num(0),
                b"Tw" => s.word_space = op.num(0),
                b"Tz" => s.stretch = op.num(0) / 100.0,
                b"TL" => s.leading = op.num(0),
                b"Ts" => s.rise = op.num(0),
                b"Tr" => s.mode = op.num(0) as i64,
                b"Tf" => {
                    let name = op.name_arg(0).unwrap_or_default();
                    s.font = self.font(res, name);
                    s.font_name = name.to_vec();
                    s.font_src = Some(src);
                    s.size = op.num(1);
                }
                b"Td" | b"TD" => {
                    if op.name == b"TD" {
                        s.leading = -op.num(1);
                    }
                    line = Matrix::translate(op.num(0), op.num(1)).then(&line);
                    x = 0.0;
                }
                b"Tm" => {
                    if let [a, b, c, d, e, f] = op.nums()[..] {
                        line = Matrix([a, b, c, d, e, f]);
                        x = 0.0;
                    }
                }
                b"T*" => {
                    line = Matrix::translate(0.0, -s.leading).then(&line);
                    x = 0.0;
                }
                b"Tj" | b"TJ" | b"'" | b"\"" => {
                    if matches!(op.name.as_slice(), b"'" | b"\"") {
                        if op.name == b"\"" {
                            (s.word_space, s.char_space) = (op.num(0), op.num(1));
                            clean &= !stack.is_empty();
                        }
                        line = Matrix::translate(0.0, -s.leading).then(&line);
                        x = 0.0;
                    }
                    let Some(font) = s.font else { continue };
                    let (text, advance) = self.show(font, &s, op.args.last());
                    let actual = marked.iter().rev().flatten().next().copied();
                    let show = Show { op: i, state: s.clone(), line, before: x, advance, text, actual };
                    x += advance;
                    self.push(Item::Text(show), depth);
                }

                b"m" | b"l" | b"c" | b"v" | b"y" | b"re" => {
                    let n = op.nums();
                    let mut points: Vec<Point> = n.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
                    if op.name == b"re" && points.len() == 2 {
                        let [[x, y], [w, h]] = [points[0], points[1]];
                        points = vec![[x, y], [x + w, y], [x, y + h], [x + w, y + h]];
                    }
                    let bounds = Rect::bounding(points.into_iter().map(|p| s.ctm.apply(p)));
                    let p = path.get_or_insert((i, None, false));
                    p.1 = match (p.1, bounds) {
                        (Some(a), Some(b)) => Some(a.union(&b)),
                        (a, b) => a.or(b),
                    };
                }
                b"W" | b"W*" => {
                    if let Some(p) = &mut path {
                        p.2 = true;
                    }
                }
                b"n" => path = None,
                b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"S" | b"s" => {
                    let Some((first, Some(rect), clips)) = path.take() else { continue };
                    let stroked = !matches!(op.name.as_slice(), b"f" | b"F" | b"f*");
                    let only_stroked = matches!(op.name.as_slice(), b"S" | b"s");
                    let m = &s.ctm.0;
                    let grow = if stroked { s.line_width / 2.0 * (m[0] * m[3] - m[1] * m[2]).abs().sqrt() } else { 0.0 };
                    let color = if only_stroked { s.stroke } else { s.fill };
                    self.push(Item::Path { first, last: i, ctm: s.ctm, rect: rect.inflate(grow), color, clips }, depth);
                }

                b"BI" => self.push(Item::Image { op: i, ctm: s.ctm }, depth),
                b"Do" => self.xobject(res, i, op, &s, depth),
                b"BDC" => {
                    let has = matches!(op.args.get(1), Some(Object::Dictionary(d)) if d.has(b"ActualText"));
                    marked.push(has.then_some(i));
                }
                b"BMC" => marked.push(None),
                b"EMC" => {
                    marked.pop();
                }
                _ => {}
            }
        }
        clean && stack.is_empty()
    }

    fn xobject(&mut self, res: Option<&'a Dictionary>, i: usize, op: &Op, s: &State, depth: u32) {
        let doc = self.doc;
        let entry = op.name_arg(0).and_then(|n| st::dict(doc, res?, "XObject")?.get(n).ok());
        let Some(Object::Reference(id)) = entry else { return };
        let Ok(Object::Stream(x)) = doc.get_object(*id) else { return };
        match st::name(doc, &x.dict, "Subtype").as_deref() {
            Some("Image") => self.push(Item::Image { op: i, ctm: s.ctm }, depth),
            // Headers, watermarks and the like are managed by their own commands.
            Some("Form") if !crate::decor::is_decoration(doc, &x.dict) => {
                if depth >= MAX_FORM_DEPTH || self.forms.contains(id) || self.runs >= MAX_FORM_RUNS {
                    return;
                }
                self.runs += 1;
                let mut inner = s.clone();
                if let Some([a, b, c, d, e, f]) = st::get(doc, &x.dict, "Matrix").map(|m| st::numbers(doc, m)).as_deref() {
                    inner.ctm = Matrix([*a, *b, *c, *d, *e, *f]).then(&inner.ctm);
                }
                self.forms.push(*id);
                let ops = lexer::parse(&stream_data(doc, *id));
                self.execute(&ops, st::dict(doc, &x.dict, "Resources").or(res), inner, depth + 1);
                self.forms.pop();
            }
            _ => {}
        }
    }

    fn show(&mut self, font: usize, s: &State, arg: Option<&Object>) -> (String, f64) {
        let mut text = String::new();
        let mut x = 0.0;
        let f = &self.fonts[font];
        let seen = &mut self.seen[font];
        let mut one = |o: &Object, text: &mut String| match o {
            Object::String(b, _) => {
                for code in f.split(b) {
                    seen.insert(code);
                    let word = if code == 32 && !f.is_wide() { s.word_space } else { 0.0 };
                    x += (f.width(code) * s.size + s.char_space + word) * s.stretch;
                    text.push_str(f.text(code).as_deref().unwrap_or("\u{FFFD}"));
                }
            }
            o => {
                let n = st::number(o).unwrap_or(0.0);
                x -= n / 1000.0 * s.size * s.stretch;
                // Many producers write spaces as gaps.
                if n < -180.0 && !text.is_empty() && !text.ends_with(' ') {
                    text.push(' ');
                }
            }
        };
        match arg {
            Some(Object::Array(a)) => a.iter().for_each(|o| one(o, &mut text)),
            Some(o @ Object::String(..)) => one(o, &mut text),
            _ => {}
        }
        (text, x)
    }

    fn space(&self, res: Option<&'a Dictionary>, name: &[u8]) -> Option<&'a Object> {
        let o = st::dict(self.doc, res?, "ColorSpace")?.get(name).ok()?;
        Some(st::resolve(self.doc, o))
    }
    fn initial_color(&self, res: Option<&'a Dictionary>, op: &Op) -> Option<Color> {
        match op.name_arg(0)? {
            b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK" | b"CalGray" | b"CalRGB" => Some(Color::BLACK),
            n => match self.space(res, n)? {
                Object::Array(a) if a.first()?.as_name().ok()? == b"ICCBased" => Some(Color::BLACK),
                _ => None,
            },
        }
    }
    /// Colour set by `sc`/`scn`, if the current space is one whose numbers mean what they say.
    fn color(&self, res: Option<&'a Dictionary>, src: &[(usize, usize)], ops: &[Op], op: &Op) -> Option<Color> {
        let set = src.first().and_then(|s| ops.binary_search_by_key(&s.0, |o| o.span.start).ok()).map(|i| &ops[i]);
        if let Some(space) = set.filter(|o| o.name == b"cs") {
            self.initial_color(res, space)?;
        }
        plain_color(op)
    }
}

fn plain_color(op: &Op) -> Option<Color> {
    if op.args.iter().any(|a| matches!(a, Object::Name(_))) {
        return None;
    }
    Color::from_components(&op.nums())
}
