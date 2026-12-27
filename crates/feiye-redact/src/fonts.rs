//! Glyph positions: how a string splits into character codes and how far each one advances.

use feiye_content::lexer::Lexer;
use feiye_content::Font;
use feiye_doc::lopdf::{Dictionary, Document, Object};
use feiye_doc::structure as st;
use std::collections::HashMap;

/// Largest stream we are willing to unpack.
pub const MAX_STREAM: usize = 1 << 30;

pub struct FontInfo {
    codes: Codes,
    widths: HashMap<u32, f64>,
    default: f64,
    pub ascent: f64,
    pub descent: f64,
    pub vertical: bool,
    /// False when positions are a guess. Strings are then removed whole.
    pub exact: bool,
}

enum Codes {
    Single,
    Double,
    Mapped(CMap),
}

pub struct Glyph {
    pub len: usize,
    /// Advance as a fraction of the font size, along the writing direction.
    pub advance: f64,
    /// Word spacing applies.
    pub space: bool,
}

impl FontInfo {
    pub fn unknown() -> FontInfo {
        FontInfo {
            codes: Codes::Single,
            widths: HashMap::new(),
            default: 0.6,
            ascent: 0.9,
            descent: -0.25,
            vertical: false,
            exact: false,
        }
    }

    pub fn load(doc: &Document, font: &Dictionary) -> FontInfo {
        match st::name(doc, font, "Subtype").as_deref() {
            Some("Type0") => composite(doc, font).unwrap_or_else(FontInfo::unknown),
            Some("Type3") => type3(doc, font),
            _ => simple(doc, font),
        }
    }

    pub fn split(&self, s: &[u8]) -> Vec<Glyph> {
        let mut out = vec![];
        let mut i = 0;
        while i < s.len() {
            let (len, code) = match &self.codes {
                Codes::Single => (1, s[i] as u32),
                Codes::Double => (2, (s[i] as u32) << 8 | *s.get(i + 1).unwrap_or(&0) as u32),
                Codes::Mapped(m) => m.read(&s[i..]),
            };
            let len = len.min(s.len() - i);
            let advance = self.widths.get(&code).copied().unwrap_or(self.default);
            out.push(Glyph { len, advance, space: len == 1 && s[i] == 32 });
            i += len;
        }
        out
    }
}

fn vertical_range(doc: &Document, descriptor: Option<&Dictionary>) -> (f64, f64) {
    let get = |k| descriptor.and_then(|d| st::num(doc, d, k)).map(|v| v / 1000.0);
    // Broken descriptors must not shrink the box until it misses the text.
    let up = get("Ascent").filter(|a| (0.5..1.5).contains(a)).unwrap_or(0.8);
    let down = get("Descent").map(|d| -d.abs()).filter(|d| (-0.6..=-0.1).contains(d)).unwrap_or(-0.22);
    (up, down)
}

fn listed(doc: &Document, font: &Dictionary) -> Option<HashMap<u32, f64>> {
    let first = st::int(doc, font, "FirstChar").unwrap_or(0).clamp(0, 255) as u32;
    let w = st::array(doc, font, "Widths").filter(|w| !w.is_empty())?;
    Some(w.iter().take(256).enumerate().filter_map(|(i, o)| Some((first + i as u32, st::number(st::resolve(doc, o))?))).collect())
}

fn simple(doc: &Document, font: &Dictionary) -> FontInfo {
    let descriptor = st::dict(doc, font, "FontDescriptor");
    let base = st::name(doc, font, "BaseFont").unwrap_or_default();
    let (ascent, descent) = vertical_range(doc, descriptor);
    let info = |widths, default, exact| FontInfo { codes: Codes::Single, widths, default, ascent, descent, vertical: false, exact };
    if let Some(w) = listed(doc, font) {
        let missing = descriptor.and_then(|d| st::num(doc, d, "MissingWidth")).unwrap_or(0.0) / 1000.0;
        return info(w.into_iter().map(|(c, w)| (c, w / 1000.0)).collect(), missing, true);
    }
    let face = Font::from_name(&base);
    let widths = (32..=255u32)
        .filter(|c| !(127..160).contains(c))
        .filter_map(|c| Some((c, face.width(1.0, &char::from_u32(c)?.to_string()))))
        .collect();
    let standard = ["Helvetica", "Arial", "Times", "Courier"].iter().any(|n| base.starts_with(n));
    info(widths, 0.6, standard)
}

fn type3(doc: &Document, font: &Dictionary) -> FontInfo {
    let m = st::get(doc, font, "FontMatrix").map(|o| st::numbers(doc, o)).unwrap_or_default();
    let (sx, sy) = (m.first().copied().unwrap_or(0.001), m.get(3).copied().unwrap_or(0.001));
    let bbox = st::rect(doc, font, "FontBBox").filter(|b| !b.is_empty());
    let (a, b) = bbox.map_or((0.9, -0.25), |b| (b.y0 * sy, b.y1 * sy));
    let w = listed(doc, font);
    let exact = w.is_some();
    FontInfo {
        codes: Codes::Single,
        widths: w.unwrap_or_default().into_iter().map(|(c, w)| (c, w * sx)).collect(),
        default: 0.0,
        ascent: a.max(b).max(0.1),
        descent: a.min(b).min(0.0),
        vertical: false,
        exact,
    }
}

fn composite(doc: &Document, font: &Dictionary) -> Option<FontInfo> {
    let child = st::as_dict(st::resolve(doc, st::array(doc, font, "DescendantFonts")?.first()?))?;
    let (ascent, descent) = vertical_range(doc, st::dict(doc, child, "FontDescriptor"));
    let mut exact;
    let (codes, vertical) = match st::get(doc, font, "Encoding")? {
        Object::Name(n) => {
            exact = n.starts_with(b"Identity");
            (Codes::Double, n.ends_with(b"V"))
        }
        Object::Stream(s) => {
            let text = s.get_plain_content_with_limit(MAX_STREAM).ok()?;
            let m = CMap::parse(&text);
            exact = !m.incomplete && !s.dict.has(b"UseCMap");
            (Codes::Mapped(m), st::int(doc, &s.dict, "WMode") == Some(1))
        }
        _ => return None,
    };
    let mut widths = HashMap::new();
    let mut default = st::num(doc, child, "DW").unwrap_or(1000.0) / 1000.0;
    if vertical {
        // Advance downwards; individual metrics (W2) are rare enough to treat as a guess.
        let dw2 = st::get(doc, child, "DW2").map(|o| st::numbers(doc, o)).unwrap_or_default();
        default = dw2.get(1).copied().unwrap_or(-1000.0) / 1000.0;
        exact &= !child.has(b"W2");
    } else if let Some(w) = st::array(doc, child, "W") {
        let mut i = 0;
        while i + 1 < w.len() {
            let num = |j: usize| w.get(j).and_then(|o| st::number(st::resolve(doc, o)));
            let Some(first) = num(i).map(|v| v as u32) else { break };
            if let Object::Array(list) = st::resolve(doc, &w[i + 1]) {
                for (k, o) in list.iter().enumerate().take(65536) {
                    if let Some(v) = st::number(st::resolve(doc, o)) {
                        widths.insert(first.saturating_add(k as u32), v / 1000.0);
                    }
                }
                i += 2;
            } else {
                let (Some(last), Some(v)) = (num(i + 1), num(i + 2)) else { break };
                for c in first..=(last as u32).min(first.saturating_add(65535)) {
                    widths.insert(c, v / 1000.0);
                }
                i += 3;
            }
        }
    }
    Some(FontInfo { codes, widths, default, ascent, descent, vertical, exact })
}

/// The part of an embedded CMap needed to split strings and find widths.
#[derive(Default)]
struct CMap {
    /// Code length, first and last code.
    spaces: Vec<(usize, u32, u32)>,
    /// First and last code, first CID.
    ranges: Vec<(u32, u32, u32)>,
    incomplete: bool,
}

impl CMap {
    fn parse(text: &[u8]) -> CMap {
        let mut m = CMap::default();
        let code = |o: &Object| {
            let s = o.as_str().ok().filter(|s| (1..=4).contains(&s.len()))?;
            Some((s.len(), s.iter().fold(0u32, |a, b| a << 8 | *b as u32)))
        };
        for op in Lexer::new(text) {
            match op.name.as_slice() {
                b"endcodespacerange" => {
                    for p in op.args.chunks_exact(2) {
                        if let (Some((n, a)), Some((_, b))) = (code(&p[0]), code(&p[1])) {
                            m.spaces.push((n, a, b));
                        }
                    }
                }
                b"endcidrange" => {
                    // The operand list is capped.
                    m.incomplete |= op.args.len() >= 1024;
                    for p in op.args.chunks_exact(3) {
                        if let (Some((_, a)), Some((_, b)), Ok(c)) = (code(&p[0]), code(&p[1]), p[2].as_i64()) {
                            m.ranges.push((a, b, c as u32));
                        }
                    }
                }
                b"endcidchar" => {
                    m.incomplete |= op.args.len() >= 1024;
                    for p in op.args.chunks_exact(2) {
                        if let (Some((_, a)), Ok(c)) = (code(&p[0]), p[1].as_i64()) {
                            m.ranges.push((a, a, c as u32));
                        }
                    }
                }
                b"usecmap" => m.incomplete = true,
                _ => {}
            }
        }
        m.incomplete |= m.spaces.is_empty();
        m
    }

    /// Length and CID of the first code.
    fn read(&self, s: &[u8]) -> (usize, u32) {
        let mut code = 0u32;
        for n in 1..=s.len().min(4) {
            code = code << 8 | s[n - 1] as u32;
            if self.spaces.iter().any(|(l, a, b)| *l == n && (0..n).all(|i| {
                let byte = |v: u32| (v >> (8 * i)) & 255;
                (byte(*a)..=byte(*b)).contains(&byte(code))
            })) {
                let cid = self.ranges.iter().find(|(a, b, _)| (*a..=*b).contains(&code)).map_or(0, |(a, _, c)| c + code - a);
                return (n, cid);
            }
        }
        (self.spaces.iter().map(|s| s.0).min().unwrap_or(1), 0)
    }
}
