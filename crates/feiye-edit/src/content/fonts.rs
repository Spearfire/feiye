//! What we need to know about a page's fonts to read text, measure it and write new text.

use lopdf::{dictionary, Dictionary, Document, Encoding, Object};
use feiye_content::{Family, Font};
use feiye_doc::structure as st;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

pub struct PdfFont<'a> {
    doc: &'a Document,
    dict: &'a Dictionary,
    pub style: Font,
    /// Fractions of the font size.
    pub ascent: f64,
    pub descent: f64,
    /// Why text in this font cannot be edited.
    pub problem: Option<&'static str>,
    codes: Codes<'a>,
    embedded: bool,
    subset: bool,
    program: OnceCell<Option<Vec<u8>>>,
}

enum Codes<'a> {
    /// One byte per character.
    Simple { widths: Vec<f64>, text: Vec<Option<String>>, names: HashMap<u8, String> },
    /// Two bytes per character, which are also the glyph's CID.
    Wide { widths: HashMap<u32, f64>, default: f64, encoding: Option<Encoding<'a>> },
}

/// One piece of new text: a code of the font, or a blank the font has no glyph for.
pub enum Unit {
    Code(u32),
    Gap,
}

impl<'a> PdfFont<'a> {
    pub fn load(doc: &'a Document, dict: &'a Dictionary) -> PdfFont<'a> {
        let kind = st::name(doc, dict, "Subtype").unwrap_or_default();
        let base = st::name(doc, dict, "BaseFont").unwrap_or_default();
        let child = st::array(doc, dict, "DescendantFonts").and_then(|a| st::as_dict(st::resolve(doc, a.first()?)));
        let descriptor = st::dict(doc, child.unwrap_or(dict), "FontDescriptor");
        let mut problem = None;
        let codes = match (kind.as_str(), child) {
            ("Type0", Some(child)) => {
                let name = st::name(doc, dict, "Encoding");
                problem = match name.as_deref() {
                    Some("Identity-H") if !dict.has(b"ToUnicode") => {
                        Some("The file does not say which characters this text is made of.")
                    }
                    Some("Identity-H") => None,
                    Some(n) if n.ends_with("-V") => Some("Vertical text cannot be edited."),
                    _ => Some("This text uses a special encoding that cannot be edited."),
                };
                let readable = dict.has(b"ToUnicode") || name.is_some_and(|n| n.contains("UCS2") || n.contains("UTF16"));
                Codes::Wide {
                    widths: cid_widths(doc, child),
                    default: st::num(doc, child, "DW").unwrap_or(1000.0) / 1000.0,
                    encoding: readable.then(|| dict.get_font_encoding_with_limit(doc, 32 << 20).ok()).flatten(),
                }
            }
            _ => simple(doc, dict, &kind, &base, descriptor),
        };
        let has_unicode = dict.has(b"ToUnicode");
        if !has_unicode && (base.contains("Symbol") || base.contains("Dingbats")) {
            problem = Some("Text in a symbol font cannot be edited.");
        }
        let mut style = Font::from_name(&base);
        if let Some(d) = descriptor {
            let flags = st::int(doc, d, "Flags").unwrap_or(0);
            if flags & 1 != 0 {
                style.family = Family::Mono;
            } else if flags & 2 != 0 && style.family == Family::Sans && !base.to_lowercase().contains("sans") {
                style.family = Family::Serif;
            }
            style.italic |= flags & 64 != 0;
            style.bold |= flags & (1 << 18) != 0 || st::num(doc, d, "FontWeight").is_some_and(|w| w >= 600.0);
        }
        let metric = |k: &str| descriptor.and_then(|d| st::num(doc, d, k)).map(|v| v / 1000.0);
        PdfFont {
            doc,
            dict,
            style,
            ascent: metric("Ascent").filter(|a| (0.4..1.3).contains(a)).unwrap_or(0.75),
            descent: metric("Descent").map(|d| -d.abs()).filter(|d| (-0.6..-0.05).contains(d)).unwrap_or(-0.22),
            problem,
            codes,
            embedded: kind == "Type3" || descriptor.is_some_and(|d| file(doc, d).is_some()),
            subset: kind == "Type3" || base.split_once('+').is_some_and(|(t, _)| t.len() == 6),
            program: OnceCell::new(),
        }
    }

    pub fn is_wide(&self) -> bool {
        matches!(self.codes, Codes::Wide { .. })
    }
    pub fn split(&self, s: &[u8]) -> Vec<u32> {
        match self.codes {
            Codes::Simple { .. } => s.iter().map(|b| *b as u32).collect(),
            Codes::Wide { .. } => s.chunks(2).map(|c| (c[0] as u32) << 8 | *c.get(1).unwrap_or(&0) as u32).collect(),
        }
    }
    pub fn join(&self, codes: &[u32]) -> Vec<u8> {
        match self.codes {
            Codes::Simple { .. } => codes.iter().map(|c| *c as u8).collect(),
            Codes::Wide { .. } => codes.iter().flat_map(|c| (*c as u16).to_be_bytes()).collect(),
        }
    }
    /// Advance as a fraction of the font size.
    pub fn width(&self, code: u32) -> f64 {
        match &self.codes {
            Codes::Simple { widths, .. } => widths.get(code as usize).copied().unwrap_or(0.0),
            Codes::Wide { widths, default, .. } => widths.get(&code).copied().unwrap_or(*default),
        }
    }
    pub fn text(&self, code: u32) -> Option<String> {
        match &self.codes {
            Codes::Simple { text, .. } => text.get(code as usize)?.clone(),
            Codes::Wide { encoding, .. } => {
                clean(encoding.as_ref()?.bytes_to_string(&(code as u16).to_be_bytes()).ok()?)
            }
        }
    }

    /// Codes for new text, or `None` when a character is not certain to have a glyph.
    /// `seen` are codes already shown on the page, which therefore work.
    pub fn encode(&self, s: &str, seen: &HashSet<u32>) -> Option<Vec<Unit>> {
        if self.problem.is_some() {
            return None;
        }
        let limit = if self.is_wide() { 0x1_0000 } else { 0x100 };
        let mut known: HashMap<char, u32> = HashMap::new();
        let mut wanted: HashSet<char> = s.chars().collect();
        // Codes in use first: when several codes give one character, the used one is right.
        let mut used: Vec<u32> = seen.iter().copied().collect();
        used.sort_unstable();
        let mut take = |code: u32, checked: bool| {
            if wanted.is_empty() {
                return;
            }
            let Some(t) = self.text(code) else { return };
            let mut chars = t.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                let c = if c == '\u{A0}' { ' ' } else { c };
                if wanted.contains(&c) && (checked || self.has_glyph(code, c)) {
                    wanted.remove(&c);
                    known.insert(c, code);
                }
            }
        };
        used.iter().for_each(|c| take(*c, true));
        (0..limit).for_each(|c| take(c, false));
        s.chars()
            .map(|c| match known.get(&c) {
                Some(code) => Some(Unit::Code(*code)),
                None => (c == ' ').then_some(Unit::Gap),
            })
            .collect()
    }

    fn has_glyph(&self, code: u32, c: char) -> bool {
        if self.width(code) <= 0.0 {
            return false;
        }
        if !self.embedded {
            return true;
        }
        if c == ' ' {
            // An empty glyph cannot be told from a missing one; a gap is always safe.
            return false;
        }
        let program = self.program.get_or_init(|| {
            let holder = st::array(self.doc, self.dict, "DescendantFonts")
                .and_then(|a| st::as_dict(st::resolve(self.doc, a.first()?)))
                .unwrap_or(self.dict);
            let d = st::dict(self.doc, holder, "FontDescriptor")?;
            file(self.doc, d)?.get_plain_content_with_limit(64 << 20).ok()
        });
        match program.as_deref().and_then(|p| self.look_up(p, code, c)) {
            Some(found) => found,
            // A program we cannot read: trust complete fonts only.
            None => !self.subset,
        }
    }

    /// Whether the embedded program draws something for `code`. `None` if it cannot be told.
    fn look_up(&self, program: &[u8], code: u32, c: char) -> Option<bool> {
        if let Ok(face) = ttf_parser::Face::parse(program, 0) {
            let gid = match &self.codes {
                Codes::Wide { .. } => self.cid_to_gid(code),
                Codes::Simple { names, .. } => {
                    let by_name = names.get(&(code as u8)).and_then(|n| face.glyph_index_by_name(n));
                    let by_code = || {
                        let tables = face.tables().cmap?.subtables;
                        tables.into_iter().find_map(|t| t.glyph_index(code).or_else(|| t.glyph_index(0xF000 + code)))
                    };
                    let symbolic = st::dict(self.doc, self.dict, "FontDescriptor")
                        .and_then(|d| st::int(self.doc, d, "Flags"))
                        .is_some_and(|f| f & 4 != 0);
                    if symbolic { by_code() } else { face.glyph_index(c).or(by_name).or_else(by_code) }?
                }
            };
            return Some(gid.0 != 0 && face.glyph_bounding_box(gid).is_some());
        }
        let cff = ttf_parser::cff::Table::parse(program)?;
        let gid = match &self.codes {
            Codes::Wide { .. } => (0..cff.number_of_glyphs())
                .map(ttf_parser::GlyphId)
                .find(|g| cff.glyph_cid(*g).map_or(g.0 as u32, |c| c as u32) == code),
            Codes::Simple { names, .. } => {
                let letter = c.is_ascii_alphabetic().then(|| c.to_string());
                let name = names.get(&(code as u8)).cloned().or(letter);
                match name {
                    Some(n) => cff.glyph_index_by_name(&n),
                    None => cff.glyph_index(code as u8),
                }
            }
        };
        struct Nothing;
        impl ttf_parser::OutlineBuilder for Nothing {
            fn move_to(&mut self, _: f32, _: f32) {}
            fn line_to(&mut self, _: f32, _: f32) {}
            fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
            fn close(&mut self) {}
        }
        Some(gid.is_some_and(|g| g.0 != 0 && cff.outline(g, &mut Nothing).is_ok()))
    }

    fn cid_to_gid(&self, cid: u32) -> ttf_parser::GlyphId {
        let child = st::array(self.doc, self.dict, "DescendantFonts").and_then(|a| st::as_dict(st::resolve(self.doc, a.first()?)));
        let map = child.and_then(|c| st::get(self.doc, c, "CIDToGIDMap")).and_then(|m| m.as_stream().ok());
        let Some(map) = map else { return ttf_parser::GlyphId(cid as u16) };
        let data = map.get_plain_content_with_limit(1 << 20).unwrap_or_default();
        let at = cid as usize * 2;
        ttf_parser::GlyphId(data.get(at..at + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]])))
    }
}

fn file<'a>(doc: &'a Document, descriptor: &'a Dictionary) -> Option<&'a lopdf::Stream> {
    ["FontFile", "FontFile2", "FontFile3"].iter().find_map(|k| st::get(doc, descriptor, k)?.as_stream().ok())
}

fn clean(s: String) -> Option<String> {
    (!s.is_empty() && !s.contains('\u{FFFD}') && !s.chars().all(char::is_control)).then_some(s)
}

fn cid_widths(doc: &Document, child: &Dictionary) -> HashMap<u32, f64> {
    let mut out = HashMap::new();
    let Some(w) = st::array(doc, child, "W") else { return out };
    let items: Vec<&Object> = w.iter().map(|o| st::resolve(doc, o)).collect();
    let mut i = 0;
    while let Some(first) = items.get(i).and_then(|o| st::number(o)) {
        let first = first.max(0.0) as u32;
        match items.get(i + 1) {
            Some(Object::Array(a)) => {
                for (n, w) in a.iter().enumerate().take(0x1_0000) {
                    out.insert(first + n as u32, st::number(st::resolve(doc, w)).unwrap_or(0.0) / 1000.0);
                }
                i += 2;
            }
            Some(last) => {
                let last = st::number(last).unwrap_or(0.0).clamp(0.0, 65535.0) as u32;
                let w = items.get(i + 2).and_then(|o| st::number(o)).unwrap_or(0.0) / 1000.0;
                (first..=last).for_each(|c| {
                    out.insert(c, w);
                });
                i += 3;
            }
            None => break,
        }
    }
    out
}

fn simple<'a>(doc: &Document, dict: &Dictionary, kind: &str, base: &str, descriptor: Option<&Dictionary>) -> Codes<'a> {
    let (mut text, names) = encoding_table(doc, dict);
    if dict.has(b"ToUnicode") {
        let mut only = dict.clone();
        only.set("Type", st::name_object("Font"));
        only.remove(b"Encoding");
        if let Ok(e) = only.get_font_encoding_with_limit(doc, 32 << 20) {
            for (code, slot) in text.iter_mut().enumerate() {
                if let Some(t) = e.bytes_to_string(&[code as u8]).ok().and_then(clean) {
                    *slot = Some(t);
                }
            }
        }
    }
    let unit = if kind == "Type3" {
        st::get(doc, dict, "FontMatrix").and_then(|m| st::numbers(doc, m).first().copied()).unwrap_or(0.001).abs()
    } else {
        0.001
    };
    let first = st::int(doc, dict, "FirstChar").unwrap_or(0).max(0) as usize;
    let listed = st::array(doc, dict, "Widths");
    let missing = descriptor.and_then(|d| st::num(doc, d, "MissingWidth")).unwrap_or(0.0) * unit;
    let standard = Font::from_name(base);
    let widths = (0..256usize)
        .map(|code| match listed {
            Some(w) => code
                .checked_sub(first)
                .and_then(|i| w.get(i))
                .and_then(|o| st::number(st::resolve(doc, o)))
                .map_or(missing, |w| w * unit),
            None => text[code].as_deref().map_or(0.0, |t| standard.width(1.0, t)),
        })
        .collect();
    Codes::Simple { widths, text, names }
}

/// Characters by code from `/Encoding`, plus the glyph names it spells out.
fn encoding_table(doc: &Document, dict: &Dictionary) -> (Vec<Option<String>>, HashMap<u8, String>) {
    let table = |encoding: Object| -> Vec<Option<String>> {
        let probe = dictionary! { "Type" => "Font", "Subtype" => "Type1", "Encoding" => encoding };
        let e = probe.get_font_encoding(doc);
        (0..=255u8).map(|c| clean(e.as_ref().ok()?.bytes_to_string(&[c]).ok()?)).collect()
    };
    let encoding = st::get(doc, dict, "Encoding");
    let base = match encoding {
        Some(Object::Name(n)) => n.clone(),
        Some(Object::Dictionary(d)) => {
            st::name(doc, d, "BaseEncoding").map_or_else(|| b"StandardEncoding".to_vec(), String::into_bytes)
        }
        _ if st::name(doc, dict, "Subtype").as_deref() == Some("TrueType") => b"WinAnsiEncoding".to_vec(),
        _ => b"StandardEncoding".to_vec(),
    };
    let known: [&[u8]; 4] = [b"StandardEncoding", b"MacRomanEncoding", b"MacExpertEncoding", b"WinAnsiEncoding"];
    let base = if known.contains(&base.as_slice()) { base } else { b"StandardEncoding".to_vec() };
    let mut out = table(Object::Name(base));
    let mut names = HashMap::new();
    if let Some(diff) = encoding.and_then(st::as_dict).and_then(|d| st::array(doc, d, "Differences")) {
        let mut code = 0usize;
        for o in diff {
            match st::resolve(doc, o) {
                Object::Name(n) if code < 256 => {
                    names.insert(code as u8, String::from_utf8_lossy(n).into_owned());
                    out[code] = glyph_text(doc, n);
                    code += 1;
                }
                o => code = st::number(o).map_or(code, |c| c.max(0.0) as usize),
            }
        }
    }
    (out, names)
}

/// Character behind a glyph name. One unknown name must not spoil the rest of the table, so
/// each is looked up by itself.
fn glyph_text(doc: &Document, name: &[u8]) -> Option<String> {
    let probe = dictionary! {
        "Type" => "Font", "Subtype" => "Type1",
        "Encoding" => dictionary! { "Differences" => vec![Object::Integer(1), Object::Name(name.to_vec())] },
    };
    let known = probe.get_font_encoding(doc).ok()?.bytes_to_string(&[1]).ok().and_then(clean);
    known.or_else(|| {
        let s = std::str::from_utf8(name).ok()?;
        let hex = s.strip_prefix("uni").filter(|h| h.len() == 4).or_else(|| s.strip_prefix('u'))?;
        char::from_u32(u32::from_str_radix(hex, 16).ok()?).map(String::from)
    })
}
