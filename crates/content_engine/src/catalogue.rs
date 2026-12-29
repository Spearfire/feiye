use crate::font::{Face, Family, Font};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use ttf_parser::{cmap, fvar, name, name_id, PlatformId, Tag};

const WEIGHT: Tag = Tag::from_bytes(b"wght");
const ENGLISH: u16 = 0x0409;

/// A family that can be chosen by name.
#[derive(Serialize)]
pub struct Typeface {
    pub name: &'static str,
    pub bundled: bool,
    pub bold: bool,
    pub italic: bool,
    #[serde(skip)]
    generic: Family,
    #[serde(skip)]
    styles: [Option<Source>; 4],
}

struct Source {
    path: PathBuf,
    index: u32,
    weight: Option<f32>,
    face: OnceLock<Option<Arc<Face>>>,
}

static BUNDLED: OnceLock<PathBuf> = OnceLock::new();
static INSTALLED: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// The fonts that come with Feiye. They come first when an installed font has the same name.
pub fn set_bundled_fonts(dir: PathBuf) {
    let _ = BUNDLED.set(dir);
}
/// Where installed fonts are, also used for characters no chosen font has.
pub fn set_font_dirs(dirs: Vec<PathBuf>) {
    let _ = INSTALLED.set(dirs);
}

fn bundled() -> &'static [Typeface] {
    static LIST: OnceLock<Vec<Typeface>> = OnceLock::new();
    BUNDLED.get().map_or(&[], |dir| LIST.get_or_init(|| read_all(std::slice::from_ref(dir), true)))
}
fn installed() -> &'static [Typeface] {
    static LIST: OnceLock<Vec<Typeface>> = OnceLock::new();
    INSTALLED.get().map_or(&[], |dirs| LIST.get_or_init(|| read_all(dirs, false)))
}

pub fn typefaces() -> Vec<&'static Typeface> {
    let own = bundled();
    let others = installed().iter().filter(|t| !own.iter().any(|o| same(o.name, t.name)));
    own.iter().chain(others).collect()
}

fn letters(s: &str) -> impl Iterator<Item = char> + '_ {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase)
}
fn same(a: &str, b: &str) -> bool {
    letters(a).eq(letters(b))
}
pub(crate) fn find(name: &str) -> Option<&'static Typeface> {
    let hit = |list: &'static [Typeface]| list.iter().find(|t| same(t.name, name));
    letters(name).next()?;
    hit(bundled()).or_else(|| hit(installed()))
}

impl Typeface {
    pub(crate) fn generic(&self) -> Family {
        self.generic
    }
    pub(crate) fn face(&self, font: Font) -> Option<Arc<Face>> {
        let wanted = font.bold as usize + 2 * font.italic as usize;
        let source = [wanted, wanted & 2, wanted & 1, 0].iter().find_map(|i| self.styles[*i].as_ref())?;
        let style = ["Regular", "Bold", "Italic", "BoldItalic"][wanted];
        let plain: String = self.name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let load = || Face::load(&source.path, source.index, source.weight, Some(format!("{plain}-{style}"))).map(Arc::new);
        source.face.get_or_init(load).clone()
    }
    /// The file of one style, for showing the font in the interface.
    pub fn file(&self, italic: bool, bold: bool) -> Option<&Path> {
        self.styles[bold as usize + 2 * italic as usize].as_ref().map(|s| s.path.as_path())
    }
}

pub(crate) fn font_files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut stack = dirs.to_vec();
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
    files
}
pub(crate) fn installed_files() -> Vec<PathBuf> {
    font_files(INSTALLED.get().map_or(&[], |d| d))
}

fn read_all(dirs: &[PathBuf], bundled: bool) -> Vec<Typeface> {
    let mut files = font_files(dirs);
    files.sort();
    let mut all: BTreeMap<String, Typeface> = BTreeMap::new();
    for path in files {
        for (index, f) in facts(&path).unwrap_or_default().into_iter().enumerate().filter_map(|(i, f)| Some((i, f?))) {
            let t = all.entry(letters(&f.family).collect()).or_insert_with(|| Typeface {
                name: Box::leak(f.family.clone().into_boxed_str()),
                bundled,
                bold: false,
                italic: false,
                generic: f.generic,
                styles: Default::default(),
            });
            let styles = if f.variable { vec![(false, Some(400.0)), (true, Some(700.0))] } else { vec![(f.bold, None)] };
            for (bold, weight) in styles {
                let slot = &mut t.styles[bold as usize + 2 * f.italic as usize];
                if slot.is_none() {
                    *slot = Some(Source { path: path.clone(), index: index as u32, weight, face: OnceLock::new() });
                }
            }
        }
    }
    let mut list: Vec<Typeface> = all.into_values().collect();
    for t in &mut list {
        t.bold = t.styles[1].is_some();
        t.italic = t.styles[2].is_some();
    }
    list
}

struct Facts {
    family: String,
    bold: bool,
    italic: bool,
    variable: bool,
    generic: Family,
}

/// Reads only the tables that describe a font, since the files can be very large.
fn facts(path: &Path) -> Option<Vec<Option<Facts>>> {
    let mut f = File::open(path).ok()?;
    let head = part(&mut f, 0, 12)?;
    let starts: Vec<u64> = if &head[..4] == b"ttcf" {
        let n = u32_at(&head, 8)?.min(64) as usize;
        part(&mut f, 12, n * 4)?.chunks_exact(4).filter_map(|c| u32_at(c, 0)).map(u64::from).collect()
    } else {
        vec![0]
    };
    Some(starts.into_iter().map(|s| face_facts(&mut f, s)).collect())
}

fn part(f: &mut File, at: u64, len: usize) -> Option<Vec<u8>> {
    let mut v = vec![0; len];
    f.seek(SeekFrom::Start(at)).ok()?;
    f.read_exact(&mut v).ok()?;
    Some(v)
}
fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn face_facts(f: &mut File, start: u64) -> Option<Facts> {
    let count = u16_at(&part(f, start + 4, 2)?, 0)? as usize;
    let tables = part(f, start + 12, count * 16)?;
    let entry = |tag: &[u8; 4]| {
        let e = tables.chunks_exact(16).find(|e| &e[..4] == tag)?;
        Some((u32_at(e, 8)? as u64, u32_at(e, 12)? as usize)).filter(|e| e.1 <= 4 << 20)
    };
    tables.chunks_exact(16).find(|e| &e[..4] == b"glyf")?;
    let mut table = |tag: &[u8; 4]| entry(tag).and_then(|(at, len)| part(f, at, len));

    let os2 = table(b"OS/2")?;
    // Restricted, view-only, whole-font-only and bitmap-only fonts may not be put into a document that stays editable.
    if u16_at(&os2, 8)? & 0x0306 != 0 {
        return None;
    }
    let cmap = table(b"cmap")?;
    let map = cmap::Table::parse(&cmap)?;
    let has = |c: char| map.subtables.into_iter().any(|t| t.is_unicode() && t.glyph_index(c as u32).is_some_and(|g| g.0 != 0));
    if !"AZaz09".chars().all(has) {
        return None;
    }
    let axes = table(b"fvar");
    let variable = axes
        .as_deref()
        .and_then(fvar::Table::parse)
        .is_some_and(|t| t.axes.into_iter().any(|a| a.tag == WEIGHT && a.min_value <= 400.0 && a.max_value >= 700.0));
    let names = table(b"name")?;
    let names = name::Table::parse(&names)?.names;
    let called = |id: u16| {
        let mut of = names.into_iter().filter(|n| n.name_id == id && n.is_unicode() && n.platform_id == PlatformId::Windows).collect::<Vec<_>>();
        of.sort_by_key(|n| n.language_id != ENGLISH);
        of.first().and_then(|n| n.to_string())
    };
    let whole = if variable { called(name_id::TYPOGRAPHIC_FAMILY) } else { None };
    let family = whole.or_else(|| called(name_id::FAMILY)).filter(|n| !n.trim().is_empty())?;
    let selection = u16_at(&os2, 62)?;
    let fixed = table(b"post").and_then(|p| u32_at(&p, 12)).is_some_and(|v| v != 0);
    Some(Facts { generic: generic(&family, os2.get(32..34)?, fixed), bold: selection & 0x20 != 0, italic: selection & 1 != 0, variable, family })
}

fn generic(family: &str, panose: &[u8], fixed: bool) -> Family {
    const SERIF: [&str; 5] = ["lora", "playfair", "baskerville", "caladea", "gelasio"];
    let n = family.to_lowercase();
    if fixed {
        Family::Mono
    } else if (panose[0] == 2 && (2..=10).contains(&panose[1])) || SERIF.iter().any(|s| n.contains(s)) {
        Family::Serif
    } else {
        Font::from_name(family).family
    }
}
