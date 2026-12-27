//! Everything that would make a PDF/A claim false and cannot be repaired here.

use super::Problems;
use crate::interpret::{self, Context, Visitor};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use feiye_doc::structure as st;
use std::collections::{BTreeMap, BTreeSet};

const CMYK: &str = "It uses CMYK colours without a colour profile.";

/// Rules about objects, whether or not a page draws them.
pub fn objects(doc: &Document, problems: &mut Problems) {
    fn walk(o: &Object, problems: &mut Problems, depth: usize) {
        match o {
            Object::Name(n) if n == b"DeviceCMYK" => {
                problems.insert(CMYK.into());
            }
            Object::Name(n) if n.len() > 127 => {
                problems.insert("It contains names longer than PDF/A allows.".into());
            }
            Object::String(s, _) if s.len() > 32_767 => {
                problems.insert("It contains text strings longer than PDF/A allows.".into());
            }
            Object::Array(a) if depth < 100 => a.iter().for_each(|o| walk(o, problems, depth + 1)),
            Object::Dictionary(d) if depth < 100 => d.iter().for_each(|(_, o)| walk(o, problems, depth + 1)),
            Object::Stream(s) if depth < 100 => s.dict.iter().for_each(|(_, o)| walk(o, problems, depth + 1)),
            _ => {}
        }
    }
    for o in doc.objects.values() {
        walk(o, problems, 0);
        let Some(d) = st::as_dict(o) else { continue };
        if d.has(b"EF") {
            problems.insert("It has file attachments. Save and remove them first.".into());
        }
        if st::name(doc, d, "Subtype").as_deref() == Some("PS") {
            problems.insert("It contains PostScript code.".into());
        }
        if d.has(b"OPM") && st::int(doc, d, "OPM") == Some(1) && uses_overprint(doc, d) {
            // Only relevant for calibrated CMYK; anything else ignores the mode.
            if doc
                .objects
                .values()
                .any(|o| st::as_dict(o).is_some_and(|d| st::int(doc, d, "N") == Some(4) && d.has(b"Alternate")))
            {
                problems.insert("It combines CMYK profiles with overprinting.".into());
            }
        }
        if let Object::Stream(s) = o {
            stream(doc, s, problems);
        }
    }
    for page in st::pages(doc) {
        for key in ["MediaBox", "CropBox"] {
            if let Some(b) = st::page_box(doc, page, key) {
                if b.width().min(b.height()) < 3.0 || b.width().max(b.height()) > 14_400.0 {
                    problems.insert("Some pages are smaller or larger than PDF/A allows.".into());
                }
            }
        }
    }
}

fn uses_overprint(doc: &Document, d: &Dictionary) -> bool {
    ["OP", "op"].iter().any(|k| st::get(doc, d, k).is_some_and(|o| o == &Object::Boolean(true)))
}

fn stream(doc: &Document, s: &Stream, problems: &mut Problems) {
    let filters = s.filters().unwrap_or_default();
    if filters.contains(&&b"Crypt"[..]) {
        problems.insert("Parts of it are encrypted.".into());
    }
    if filters.contains(&&b"JPXDecode"[..]) && !jpeg2000_ok(&s.content) {
        problems.insert("It contains JPEG 2000 images of a kind PDF/A does not allow.".into());
    }
    // An ICC profile must describe as many channels as the colour space around it says.
    if let (Some(n), false) = (st::int(doc, &s.dict, "N"), s.dict.has(b"Type") || s.dict.has(b"FunctionType")) {
        let Ok(p) = s.get_plain_content_with_limit(64 << 20) else { return };
        if p.get(36..40) == Some(b"acsp") {
            let channels = match p.get(16..20) {
                Some(b"GRAY") => 1,
                Some(b"RGB " | b"Lab ") => 3,
                Some(b"CMYK") => 4,
                _ => 0,
            };
            if channels != n || p[8] > 4 {
                problems.insert("One of its colour profiles is invalid.".into());
            }
        } else {
            problems.insert("One of its colour profiles is damaged.".into());
        }
    }
}

/// 1, 3 or 4 channels, one bit depth, and a colour space readers can agree on.
fn jpeg2000_ok(data: &[u8]) -> bool {
    let find = |tag: &[u8]| data.windows(4).take(4096).position(|w| w == tag).map(|i| i + 4);
    let Some(at) = find(b"ihdr") else { return false };
    let Some(&[hi, lo, depth]) = data.get(at + 8..at + 11) else { return false };
    let Some(colour) = find(b"colr").and_then(|i| data.get(i..i + 7)) else { return false };
    let known = match colour[0] {
        1 => matches!(u32::from_be_bytes([colour[3], colour[4], colour[5], colour[6]]), 16..=18),
        2 => true,
        _ => false,
    };
    matches!([hi, lo], [0, 1 | 3 | 4]) && depth != 255 && known
}

#[derive(Default)]
struct Scan {
    problems: Problems,
    /// Codes shown visibly per font.
    fonts: BTreeMap<ObjectId, BTreeSet<u16>>,
    unnamed: Vec<Dictionary>,
}

pub fn content(doc: &Document, problems: &mut Problems) {
    let mut scan = Scan::default();
    for page in st::pages(doc) {
        if interpret::page(doc, page, &mut scan).is_err() {
            scan.problems.insert("Some page content is damaged.".into());
        }
    }
    for o in doc.objects.values() {
        let Object::Stream(s) = o else { continue };
        let form = st::name(doc, &s.dict, "Subtype").as_deref() == Some("Form");
        // Includes appearances of comments and patterns, which no page content mentions.
        if (form || st::int(doc, &s.dict, "PatternType") == Some(1)) && interpret::form(doc, s, &mut scan).is_err() {
            scan.problems.insert("Some page content is damaged.".into());
        }
    }
    for (id, codes) in &scan.fonts {
        if let Ok(f) = doc.get_dictionary(*id) {
            font(doc, f, codes, &mut scan.problems);
        }
    }
    for f in &scan.unnamed {
        font(doc, f, &BTreeSet::new(), &mut scan.problems);
    }
    problems.append(&mut scan.problems);
}

const OPERATORS: &str = " b B b* B* BDC BI BMC BT BX c cm CS cs d d0 d1 Do DP EI EMC ET EX f F f* G g gs h i ID j J K k l m M MP n q Q re RG rg ri s S SC sc SCN scn sh T* Tc Td TD Tf Tj TJ TL Tm Tr Ts Tw Tz v w W W* y ' \" ";

impl Visitor for Scan {
    fn op(&mut self, c: &Context, op: &Operation) {
        if !OPERATORS.contains(&format!(" {} ", op.operator)) {
            self.problems.insert("Its pages contain unknown drawing commands.".into());
        }
        if c.saves > 28 {
            self.problems.insert("Its pages are nested more deeply than PDF/A allows.".into());
        }
        let named = |kind: &str| {
            let n = op.operands.first()?.as_name().ok()?;
            st::dict(c.doc, st::dict(c.doc, c.resources, kind)?, &String::from_utf8_lossy(n)).cloned()
        };
        match op.operator.as_str() {
            "k" | "K" => {
                self.problems.insert(CMYK.into());
            }
            "cs" | "CS" => {
                if op.operands.first().is_some_and(|o| o.as_name().is_ok_and(|n| n == b"DeviceCMYK")) {
                    self.problems.insert(CMYK.into());
                }
            }
            "ri" => {
                let ok = [&b"RelativeColorimetric"[..], b"AbsoluteColorimetric", b"Perceptual", b"Saturation"];
                if op.operands.first().is_some_and(|o| o.as_name().is_ok_and(|n| !ok.contains(&n))) {
                    self.problems.insert("Its pages contain unknown drawing commands.".into());
                }
            }
            "Tf" if named("Font").is_none() => {
                self.problems.insert("Its pages refer to fonts that are missing.".into());
            }
            "Tj" | "TJ" | "'" | "\"" if !matches!(c.state.mode, 3 | 7) => {
                let Some(f) = &c.state.font else { return };
                match f.id {
                    Some(id) => {
                        let wide = c
                            .doc
                            .get_dictionary(id)
                            .is_ok_and(|d| d.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Type0"));
                        let codes = self.fonts.entry(id).or_default();
                        op.operands.iter().for_each(|o| collect(o, wide, codes));
                    }
                    None => {
                        let fonts = st::dict(c.doc, c.resources, "Font");
                        let d = fonts.and_then(|d| st::dict(c.doc, d, &String::from_utf8_lossy(&f.name)));
                        if let Some(d) = d.filter(|d| !self.unnamed.contains(d)) {
                            self.unnamed.push(d.clone());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn image(&mut self, _c: &Context, id: Option<ObjectId>, image: &Stream) {
        if id.is_some() {
            return;
        }
        if image.filters().is_ok_and(|f| f.contains(&&b"LZWDecode"[..])) {
            self.problems.insert("It contains inline images with LZW compression.".into());
        }
        let cmyk = |o: &Object| o.as_name().is_ok_and(|n| n == b"DeviceCMYK");
        let space = image.dict.get(b"ColorSpace");
        if space.is_ok_and(|o| cmyk(o) || o.as_array().is_ok_and(|a| a.iter().any(cmyk))) {
            self.problems.insert(CMYK.into());
        }
    }
}

fn collect(o: &Object, wide: bool, codes: &mut BTreeSet<u16>) {
    match o {
        Object::String(s, _) if wide => codes.extend(s.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]))),
        Object::String(s, _) => codes.extend(s.iter().map(|b| *b as u16)),
        Object::Array(a) => a.iter().for_each(|o| collect(o, wide, codes)),
        _ => {}
    }
}

fn font(doc: &Document, f: &Dictionary, codes: &BTreeSet<u16>, problems: &mut Problems) {
    let kind = st::name(doc, f, "Subtype").unwrap_or_default();
    let base = st::name(doc, f, "BaseFont").unwrap_or_else(|| "unnamed".into());
    let name = base.split_once('+').map_or(base.as_str(), |(_, n)| n).to_string();
    if kind == "Type3" {
        type3(doc, f, problems);
        return;
    }
    let descendant = if kind == "Type0" {
        st::array(doc, f, "DescendantFonts").and_then(|a| st::as_dict(st::resolve(doc, a.first()?)))
    } else {
        Some(f)
    };
    let descriptor = descendant.and_then(|d| st::dict(doc, d, "FontDescriptor"));
    let file = descriptor.and_then(|d| {
        ["FontFile", "FontFile2", "FontFile3"]
            .into_iter()
            .find_map(|k| Some((k, st::get(doc, d, k)?.as_stream().ok()?)))
    });
    let (Some(own), Some(descriptor), Some((key, file))) = (descendant, descriptor, file) else {
        problems.insert(format!("The font {name} is not embedded."));
        return;
    };
    let Ok(data) = file.get_plain_content_with_limit(crate::MAX_INFLATE) else {
        problems.insert(format!("The font {name} is damaged."));
        return;
    };
    let wrong = || format!("The font {name} does not match the text that uses it.");
    if kind == "TrueType" {
        let flags = st::int(doc, descriptor, "Flags").unwrap_or(0);
        let symbolic = flags & 4 != 0;
        let base = match st::get(doc, f, "Encoding") {
            Some(Object::Name(n)) => Some(n.clone()),
            Some(Object::Dictionary(d)) => st::name(doc, d, "BaseEncoding").map(String::into_bytes),
            _ => None,
        };
        let standard = base.is_some_and(|b| b == b"WinAnsiEncoding" || b == b"MacRomanEncoding");
        if (symbolic && f.has(b"Encoding")) || (!symbolic && !standard) {
            problems.insert(format!("The font {name} has an encoding PDF/A does not allow."));
        }
    }
    let face = ttf_parser::Face::parse(&data, 0).ok();
    match kind.as_str() {
        "Type0" => {
            let identity = matches!(st::name(doc, f, "Encoding").as_deref(), Some("Identity-H" | "Identity-V"));
            if !identity {
                // Which glyphs such text uses depends on character maps that are not evaluated here.
                return;
            }
            let widths = cid_widths(doc, own);
            let default = st::num(doc, own, "DW").unwrap_or(1000.0);
            let map = match st::get(doc, own, "CIDToGIDMap") {
                Some(Object::Stream(s)) => s.get_plain_content_with_limit(1 << 20).ok(),
                _ => None,
            };
            let cff = if key == "FontFile3" && face.is_none() { ttf_parser::cff::Table::parse(&data) } else { None };
            // CID-keyed fonts number their glyphs differently from the text.
            let mut glyphs = std::collections::HashMap::new();
            if let Some(t) = &cff {
                for g in (0..t.number_of_glyphs()).map(ttf_parser::GlyphId) {
                    glyphs.entry(t.glyph_cid(g).unwrap_or(g.0)).or_insert(g);
                }
            }
            for &cid in codes {
                let gid = match &map {
                    Some(m) => {
                        let at = cid as usize * 2;
                        m.get(at..at + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]))
                    }
                    None => cid,
                };
                let actual = if let Some(t) = &cff {
                    glyphs.get(&cid).and_then(|g| t.glyph_width(*g)).map(|w| w as f64 * 1000.0 * t.matrix().sx as f64)
                } else {
                    face.as_ref().and_then(|f| advance(f, gid))
                };
                let stated = widths.get(&cid).copied().unwrap_or(default);
                if gid == 0 || actual.is_none_or(|a| (a - stated).abs() > 1.0) {
                    problems.insert(wrong());
                    return;
                }
            }
        }
        "TrueType" => {
            let Some(face) = face else {
                problems.insert(format!("The font {name} is damaged."));
                return;
            };
            let first = st::int(doc, f, "FirstChar").unwrap_or(0);
            let widths = st::get(doc, f, "Widths").map(|o| st::numbers(doc, o)).unwrap_or_default();
            let symbolic = st::int(doc, descriptor, "Flags").unwrap_or(0) & 4 != 0;
            for &code in codes {
                let gid = if symbolic {
                    symbolic_glyph(&face, code)
                } else if (0x20..0x7F).contains(&code) && matches!(st::get(doc, f, "Encoding"), Some(Object::Name(_))) {
                    face.glyph_index(code as u8 as char).map(|g| g.0)
                } else {
                    continue;
                };
                let stated = widths.get((code as i64 - first).max(0) as usize).copied();
                let actual = gid.filter(|g| *g != 0).and_then(|g| advance(&face, g));
                if actual.zip(stated).is_none_or(|(a, s)| (a - s).abs() > 1.0) {
                    problems.insert(wrong());
                    return;
                }
            }
        }
        _ => {
            if !f.has(b"Widths") || !f.has(b"FirstChar") || !f.has(b"LastChar") {
                problems.insert(format!("The font {name} does not state its character widths."));
            }
        }
    }
}

fn advance(f: &ttf_parser::Face, gid: u16) -> Option<f64> {
    f.glyph_hor_advance(ttf_parser::GlyphId(gid)).map(|w| w as f64 * 1000.0 / f.units_per_em() as f64)
}

fn symbolic_glyph(f: &ttf_parser::Face, code: u16) -> Option<u16> {
    let tables = f.tables().cmap?.subtables;
    tables.into_iter().find_map(|t| {
        [0xF000 + code as u32, code as u32].into_iter().find_map(|c| t.glyph_index(c)).filter(|g| g.0 != 0).map(|g| g.0)
    })
}

/// The `/W` array: `c [w1 w2 ...]` or `first last w`.
fn cid_widths(doc: &Document, f: &Dictionary) -> BTreeMap<u16, f64> {
    let mut out = BTreeMap::new();
    let Some(w) = st::array(doc, f, "W") else { return out };
    let mut i = 0;
    while let Some(first) = w.get(i).and_then(|o| st::number(st::resolve(doc, o))) {
        match w.get(i + 1).map(|o| st::resolve(doc, o)) {
            Some(list @ Object::Array(_)) => {
                for (k, v) in st::numbers(doc, list).into_iter().enumerate() {
                    out.insert((first as u32 + k as u32) as u16, v);
                }
                i += 2;
            }
            Some(last) => {
                let (Some(last), Some(v)) =
                    (st::number(last), w.get(i + 2).and_then(|o| st::number(st::resolve(doc, o))))
                else {
                    break;
                };
                (first as u32..=(last as u32).min(65_535)).for_each(|c| {
                    out.insert(c as u16, v);
                });
                i += 3;
            }
            None => break,
        }
    }
    out
}

/// Type 3 glyphs are small drawings; the colour rules apply to them too.
fn type3(doc: &Document, f: &Dictionary, problems: &mut Problems) {
    for (_, o) in st::dict(doc, f, "CharProcs").into_iter().flat_map(|d| d.iter()) {
        let Object::Stream(s) = st::resolve(doc, o) else { continue };
        let ops = s.get_plain_content_with_limit(16 << 20).ok().and_then(|d| Content::decode(&d).ok());
        match ops {
            Some(c) if c.operations.iter().any(|o| matches!(o.operator.as_str(), "k" | "K")) => {
                problems.insert(CMYK.into());
            }
            Some(_) => {}
            None => {
                problems.insert("Some page content is damaged.".into());
            }
        }
    }
}
