use crate::metrics as m;
use serde::{Deserialize, Serialize};
use feiye_doc::lopdf::{dictionary, Object, ObjectId, Stream};
use feiye_doc::Tx;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    #[default]
    Sans,
    Serif,
    Mono,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// One of the standard 14 text fonts. Characters they lack are drawn with an embedded
/// subset of a system font, automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(default)]
pub struct Font {
    pub family: Family,
    pub bold: bool,
    pub italic: bool,
}

impl Font {
    pub const SANS: Font = Font { family: Family::Sans, bold: false, italic: false };
    pub const SANS_BOLD: Font = Font { family: Family::Sans, bold: true, italic: false };

    /// Best match for a PDF BaseFont name.
    pub fn from_name(name: &str) -> Font {
        // The short names Acrobat gives its form fonts. Only their capitals tell some of them apart.
        let short = match name {
            "HeOb" => Some((Family::Sans, false, true)),
            "HeBO" => Some((Family::Sans, true, true)),
            "TiIt" => Some((Family::Serif, false, true)),
            "TiBI" => Some((Family::Serif, true, true)),
            "CoBo" => Some((Family::Mono, true, false)),
            "CoOb" => Some((Family::Mono, false, true)),
            "CoBO" => Some((Family::Mono, true, true)),
            _ => None,
        };
        if let Some((family, bold, italic)) = short {
            return Font { family, bold, italic };
        }
        let n = name.to_lowercase();
        let has = |keys: &[&str]| keys.iter().any(|k| n.contains(k));
        Font {
            family: if has(&["cour", "mono", "consol"]) {
                Family::Mono
            } else if has(&["sans", "helvetica", "avenir", "univers", "frutiger", "myriad", "futura"]) {
                // "Roman" is only the upright cut of these.
                Family::Sans
            } else if has(&["times", "tiro", "tibo", "serif", "georgia", "garamond", "roman", "cambria"]) {
                Family::Serif
            } else {
                Family::Sans
            },
            bold: has(&["bold", "black", "hebo", "tibo"]),
            italic: has(&["italic", "oblique"]),
        }
    }

    pub fn base_name(self) -> &'static str {
        match (self.family, self.bold, self.italic) {
            (Family::Sans, false, false) => "Helvetica",
            (Family::Sans, true, false) => "Helvetica-Bold",
            (Family::Sans, false, true) => "Helvetica-Oblique",
            (Family::Sans, true, true) => "Helvetica-BoldOblique",
            (Family::Serif, false, false) => "Times-Roman",
            (Family::Serif, true, false) => "Times-Bold",
            (Family::Serif, false, true) => "Times-Italic",
            (Family::Serif, true, true) => "Times-BoldItalic",
            (Family::Mono, false, false) => "Courier",
            (Family::Mono, true, false) => "Courier-Bold",
            (Family::Mono, false, true) => "Courier-Oblique",
            (Family::Mono, true, true) => "Courier-BoldOblique",
        }
    }
    fn widths(self) -> &'static [u16; 224] {
        match (self.family, self.bold, self.italic) {
            (Family::Sans, false, false) => &m::HELVETICA,
            (Family::Sans, true, false) => &m::HELVETICA_BOLD,
            (Family::Sans, false, true) => &m::HELVETICA_OBLIQUE,
            (Family::Sans, true, true) => &m::HELVETICA_BOLDOBLIQUE,
            (Family::Serif, false, false) => &m::TIMES_ROMAN,
            (Family::Serif, true, false) => &m::TIMES_BOLD,
            (Family::Serif, false, true) => &m::TIMES_ITALIC,
            (Family::Serif, true, true) => &m::TIMES_BOLDITALIC,
            (Family::Mono, ..) => &m::COURIER,
        }
    }
    /// Height above and below the baseline, as fractions of the size.
    pub fn ascent(self) -> f64 {
        if self.family == Family::Mono { 0.63 } else { 0.72 }
    }
    pub fn descent(self) -> f64 {
        0.21
    }

    pub fn width(self, size: f64, text: &str) -> f64 {
        segments(text).iter().map(|s| s.advance(self)).sum::<f64>() * size / 1000.0

    }

    /// Breaks text into lines no wider than `max`. Honours `\n`; splits words that cannot fit.
    pub fn wrap(self, size: f64, text: &str, max: f64) -> Vec<String> {
        let mut lines = vec![];
        for para in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
            let mut line = String::new();
            for word in para.split_inclusive(' ') {
                if line.is_empty() || self.width(size, (line.clone() + word).trim_end()) <= max {
                    line.push_str(word);
                } else {
                    lines.push(std::mem::take(&mut line).trim_end().to_string());
                    line.push_str(word);
                }
                while self.width(size, line.trim_end()) > max && line.trim_end().chars().count() > 1 {
                    // As many characters as fit, but at least one. A line is short, what follows may not be.
                    let ends: Vec<usize> = line.char_indices().map(|(i, c)| i + c.len_utf8()).collect();
                    let fits = |end: &usize| self.width(size, &line[..*end]) <= max;
                    let mut far = 1;
                    while far < ends.len() && fits(&ends[far]) {
                        far *= 2;
                    }
                    let near = far / 2 + 1;
                    let cut = near + ends[near..ends.len().min(far + 1)].partition_point(fits) - 1;
                    let rest = line.split_off(ends[cut]);
                    lines.push(std::mem::replace(&mut line, rest));
                }
            }
            lines.push(line.trim_end().to_string());
        }
        lines
    }
}

/// WinAnsiEncoding code for a character.
fn win_ansi(c: char) -> Option<u8> {
    const HIGH: [(char, u8); 27] = [
        ('€', 0x80), ('‚', 0x82), ('ƒ', 0x83), ('„', 0x84), ('…', 0x85), ('†', 0x86), ('‡', 0x87), ('ˆ', 0x88),
        ('‰', 0x89), ('Š', 0x8A), ('‹', 0x8B), ('Œ', 0x8C), ('Ž', 0x8E), ('‘', 0x91), ('’', 0x92), ('“', 0x93),
        ('”', 0x94), ('•', 0x95), ('–', 0x96), ('—', 0x97), ('˜', 0x98), ('™', 0x99), ('š', 0x9A), ('›', 0x9B),
        ('œ', 0x9C), ('ž', 0x9E), ('Ÿ', 0x9F),
    ];
    match c {
        '\t' => Some(b' '),
        ' '..='~' | '\u{A0}'..='\u{FF}' => Some(c as u32 as u8),
        _ => HIGH.iter().find(|h| h.0 == c).map(|h| h.1),
    }
}

pub(crate) enum Segment {
    Standard(Vec<u8>),
    Fallback(Arc<Face>, Vec<Glyph>),
}

impl Segment {
    /// Width in 1/1000 em when the standard characters are drawn with `font`.
    pub(crate) fn advance(&self, font: Font) -> f64 {
        match self {
            Segment::Standard(b) => b.iter().map(|&c| font.widths()[c.max(32) as usize - 32] as f64).sum(),
            Segment::Fallback(_, glyphs) => glyphs.iter().map(|g| g.advance).sum(),
        }
    }
}

/// One glyph of a fallback font, in the order it is drawn. Distances in 1/1000 em.
#[derive(Debug, Clone)]
pub(crate) struct Glyph {
    pub id: u16,
    /// What it stands for, for searching and copying. Empty for the later parts of a cluster.
    pub text: String,
    pub advance: f64,
    pub offset: [f64; 2],
}

/// Characters that are only instructions for joining and direction.
fn is_joiner(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}')
}
fn is_control(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FE0F}')
}

/// Text as it is drawn, from left to right.
pub(crate) fn segments(text: &str) -> Vec<Segment> {
    // Nothing below Hebrew runs backwards.
    if text.chars().all(|c| c < '\u{0590}') {
        return run(text, false);
    }
    let bidi = unicode_bidi::BidiInfo::new(text, None);
    let mut out = vec![];
    for p in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(p, p.range.clone());
        for r in runs {
            out.extend(run(&text[r.clone()], levels[r.start].is_rtl()));
        }
    }
    out
}

/// Text of one direction.
fn run(text: &str, rtl: bool) -> Vec<Segment> {
    enum Part {
        Standard(Vec<u8>),
        Fallback(Arc<Face>, String),
    }
    let mut parts: Vec<Part> = vec![];
    for c in text.chars().filter(|c| !is_control(*c)) {
        let c = if rtl { mirrored(c) } else { c };
        // Marks and joiners belong to the letter before them, if its font has them.
        if let Some(Part::Fallback(f, s)) = parts.last_mut() {
            if is_joiner(c) || (win_ansi(c).is_none() && f.parse().glyph_index(c).is_some_and(|g| g.0 != 0)) {
                s.push(c);
                continue;
            }
        }
        if is_joiner(c) {
            continue;
        }
        let byte = match win_ansi(c) {
            Some(b) => b,
            None => match fallback_for(c) {
                Some(face) => {
                    parts.push(Part::Fallback(face, c.into()));
                    continue;
                }
                None => b'?',
            },
        };
        match parts.last_mut() {
            Some(Part::Standard(v)) => v.push(byte),
            _ => parts.push(Part::Standard(vec![byte])),
        }
    }
    if rtl {
        parts.reverse();
    }
    parts
        .into_iter()
        .map(|p| match p {
            Part::Standard(mut v) => {
                if rtl {
                    v.reverse();
                }
                Segment::Standard(v)
            }
            Part::Fallback(f, s) => {
                let glyphs = f.shape(&s, rtl);
                Segment::Fallback(f, glyphs)
            }
        })
        .collect()
}

/// Brackets open towards the text they contain.
fn mirrored(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '‹' => '›',
        '›' => '‹',
        _ => c,
    }
}

// ---- system font fallback -------------------------------------------------

pub(crate) struct Face {
    data: Vec<u8>,
    index: u32,
    pub(crate) key: String,
}

impl Face {
    fn parse(&self) -> ttf_parser::Face<'_> {
        ttf_parser::Face::parse(&self.data, self.index).expect("validated on load")
    }
    /// Every character it has a glyph for, as sorted ranges.
    fn covers(&self) -> Vec<(u32, u32)> {
        let face = self.parse();
        let mut all = vec![];
        for table in face.tables().cmap.iter().flat_map(|m| m.subtables).filter(|t| t.is_unicode()) {
            table.codepoints(|c| {
                if table.glyph_index(c).is_some_and(|g| g.0 != 0) {
                    all.push(c);
                }
            });
        }
        all.sort_unstable();
        let mut ranges: Vec<(u32, u32)> = vec![];
        for c in all {
            match ranges.last_mut() {
                Some(r) if c <= r.1 + 1 => r.1 = c,
                _ => ranges.push((c, c)),
            }
        }
        ranges
    }
    /// Advance in 1/1000 em.
    pub(crate) fn advance(&self, gid: u16) -> f64 {
        let f = self.parse();
        f.glyph_hor_advance(ttf_parser::GlyphId(gid)).unwrap_or(0) as f64 * 1000.0 / f.units_per_em() as f64
    }

    /// Picks and places the glyphs of a run: joined letters, ligatures, stacked marks.
    fn shape(&self, text: &str, rtl: bool) -> Vec<Glyph> {
        let one_by_one = || {
            let glyph = |c: char| {
                let id = self.parse().glyph_index(c)?.0;
                Some(Glyph { id, text: c.into(), advance: self.advance(id), offset: [0.0; 2] })
            };
            let v: Vec<Glyph> = text.chars().filter_map(glyph).collect();
            if rtl { v.into_iter().rev().collect() } else { v }
        };
        let Some(face) = rustybuzz::Face::from_slice(&self.data, self.index) else { return one_by_one() };
        let k = 1000.0 / face.units_per_em() as f64;
        let mut b = rustybuzz::UnicodeBuffer::new();
        b.push_str(text);
        b.guess_segment_properties();
        b.set_direction(if rtl { rustybuzz::Direction::RightToLeft } else { rustybuzz::Direction::LeftToRight });
        let shaped = rustybuzz::shape(&face, &[], b);
        let clusters: Vec<usize> = shaped.glyph_infos().iter().map(|g| g.cluster as usize).collect();
        let mut starts = clusters.clone();
        starts.sort_unstable();
        starts.dedup();
        let mut told = std::collections::BTreeSet::new();
        shaped
            .glyph_infos()
            .iter()
            .zip(shaped.glyph_positions())
            .filter(|(g, _)| g.glyph_id != 0)
            .map(|(g, p)| {
                let from = g.cluster as usize;
                let to = starts.get(starts.partition_point(|s| *s <= from)).copied().unwrap_or(text.len());
                let text = if told.insert(from) { text[from..to].to_string() } else { String::new() };
                Glyph {
                    id: g.glyph_id as u16,
                    text,
                    advance: p.x_advance as f64 * k,
                    offset: [p.x_offset as f64 * k, p.y_offset as f64 * k],
                }
            })
            .collect()
    }
}

static FONT_DIRS: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// Where the OS keeps fonts. Set once at start-up by the platform layer.
pub fn set_font_dirs(dirs: Vec<PathBuf>) {
    let _ = FONT_DIRS.set(dirs);
}

/// Tried first, in order: broad coverage and present on common systems.
const PREFERRED: [&str; 14] = [
    "segoeui.ttf", "arial.ttf", "dejavusans.ttf", "msyh.ttc", "simsun.ttc", "yugothm.ttc", "msgothic.ttc",
    "malgun.ttf", "nirmala.ttc", "nirmala.ttf", "leelawui.ttf", "seguisym.ttf", "seguiemj.ttf", "notosans-regular.ttf",
];

/// A font file that has been looked at. The file itself stays in memory only once it is used.
struct Opened {
    path: PathBuf,
    /// Ranges of characters it says it has.
    covers: Vec<(u32, u32)>,
    face: Option<Arc<Face>>,
}

impl Opened {
    /// The font, if it has `c`.
    fn with(&mut self, c: char) -> Option<Arc<Face>> {
        let c = c as u32;
        if !self.covers.get(self.covers.partition_point(|r| r.1 < c)).is_some_and(|r| r.0 <= c) {
            return None;
        }
        if self.face.is_none() {
            self.face = load_face(&self.path).map(Arc::new);
        }
        self.face.clone()
    }
}

#[derive(Default)]
struct Fallbacks {
    /// Candidate files not opened yet, best first.
    pending: Option<std::collections::VecDeque<PathBuf>>,
    opened: Vec<Opened>,
    known: BTreeMap<char, Option<Arc<Face>>>,
}

fn fallback_for(c: char) -> Option<Arc<Face>> {
    static STATE: OnceLock<Mutex<Fallbacks>> = OnceLock::new();
    let mut s = STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(hit) = s.known.get(&c) {
        return hit.clone();
    }
    let mut found = s.opened.iter_mut().find_map(|f| f.with(c));
    if s.pending.is_none() {
        s.pending = Some(candidate_files());
    }
    while found.is_none() {
        let Some(path) = s.pending.as_mut().unwrap().pop_front() else { break };
        let Some(face) = load_face(&path) else { continue };
        let mut next = Opened { covers: face.covers(), path, face: None };
        if next.covers.iter().any(|r| (r.0..=r.1).contains(&(c as u32))) {
            next.face = Some(Arc::new(face));
        }
        found = next.with(c);
        s.opened.push(next);
    }
    s.known.insert(c, found.clone());
    found
}
fn candidate_files() -> std::collections::VecDeque<PathBuf> {
    let mut stack: Vec<PathBuf> = FONT_DIRS.get().cloned().unwrap_or_default();
    let mut files = vec![];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("ttc")) {
                files.push(p);
            }
        }
    }
    files.sort_by_cached_key(|p| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        (PREFERRED.iter().position(|x| *x == n).unwrap_or(PREFERRED.len()), n)
    });
    files.into()
}

fn load_face(path: &std::path::Path) -> Option<Face> {
    let data = std::fs::read(path).ok()?;
    let ok = {
        let f = ttf_parser::Face::parse(&data, 0).ok()?;
        // TrueType outlines we are allowed to embed.
        f.tables().glyf.is_some() && f.permissions() != Some(ttf_parser::Permissions::Restricted)
    };
    ok.then(|| Face { data, index: 0, key: path.to_string_lossy().into_owned() })
}

/// Writes a Type0 font holding just `glyphs`. Returns the font and the glyph renumbering.
pub(crate) fn embed(tx: &mut Tx, face: &Face, glyphs: &BTreeMap<u16, String>) -> Option<(ObjectId, subsetter::GlyphRemapper)> {
    let mut map = subsetter::GlyphRemapper::new();
    let ids: Vec<(u16, u16, &str)> = glyphs.iter().map(|(&g, t)| (map.remap(g), g, t.as_str())).collect();
    let data = subsetter::subset(&face.data, face.index, &map).ok()?;
    let f = face.parse();
    let k = 1000.0 / f.units_per_em() as f64;
    let name = f
        .names()
        .into_iter()
        .find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME && n.is_unicode())
        .and_then(|n| n.to_string())
        .unwrap_or_else(|| "Fallback".into());
    // The tag must differ between subsets of one font in a file.
    let mut h = ids.iter().fold(0xcbf29ce484222325u64, |h, i| (h ^ i.1 as u64).wrapping_mul(0x100000001b3));
    let tag: String = (0..6)
        .map(|_| {
            let c = (b'A' + (h % 26) as u8) as char;
            h /= 26;
            c
        })
        .collect();
    let base = Object::Name(format!("{tag}+{name}").into_bytes());

    let len = data.len() as i64;
    let file = tx.add(compressed(dictionary! { "Length1" => len }, data));
    let bb = f.global_bounding_box();
    let q = |v: i16| Object::Integer((v as f64 * k).round() as i64);
    let desc = tx.add(dictionary! {
        "Type" => "FontDescriptor", "FontName" => base.clone(), "Flags" => 4,
        "FontBBox" => vec![q(bb.x_min), q(bb.y_min), q(bb.x_max), q(bb.y_max)],
        "ItalicAngle" => 0, "Ascent" => q(f.ascender()), "Descent" => q(f.descender()),
        "CapHeight" => q(f.capital_height().unwrap_or(f.ascender())), "StemV" => 80, "FontFile2" => file,
    });
    let mut widths = vec![];
    for &(new, old, _) in &ids {
        widths.push(Object::Integer(new as i64));
        widths.push(Object::Array(vec![Object::Integer(face.advance(old).round() as i64)]));
    }
    let cid = tx.add(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => base.clone(), "CIDToGIDMap" => "Identity",
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 },
        "FontDescriptor" => desc, "DW" => 0, "W" => widths,
    });
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Feiye def /CMapType 2 def\n\
         1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
    );
    let named: Vec<_> = ids.iter().filter(|i| !i.2.is_empty()).collect();
    for chunk in named.chunks(100) {
        cmap += &format!("{} beginbfchar\n", chunk.len());
        for (new, _, t) in chunk {
            let hex: String = t.encode_utf16().map(|u| format!("{u:04X}")).collect();
            cmap += &format!("<{new:04X}> <{hex}>\n");
        }
        cmap += "endbfchar\n";
    }
    cmap += "endcmap CMapName currentdict /CMap defineresource pop end end";
    let to_unicode = tx.add(compressed(dictionary! {}, cmap.into_bytes()));
    let font = tx.add(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => base, "Encoding" => "Identity-H",
        "DescendantFonts" => vec![cid.into()], "ToUnicode" => to_unicode,
    });
    Some((font, map))
}

pub(crate) fn compressed(dict: feiye_doc::lopdf::Dictionary, data: Vec<u8>) -> Stream {
    let mut s = Stream::new(dict, data);
    let _ = s.compress();
    s
}
