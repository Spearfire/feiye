//! What each ink of a printing press puts on a page.

use crate::colorspace::Space;
use crate::pdfa::icc;
use crate::recolor::{self, Plan, Recolor};
use crate::{pdf_out, picture};
use apollo_engine::{Engine, RenderOptions};
use atlas_engine::structure as st;
use core_engine::{Color, Error, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const PROCESS: [(&str, [u8; 3]); 4] =
    [("Cyan", [0, 158, 224]), ("Magenta", [226, 0, 122]), ("Yellow", [255, 237, 0]), ("Black", [26, 23, 27])];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ink {
    pub name: String,
    pub color: [u8; 3],
}

/// One byte for every pixel and ink, from 0 for none to 255 for all of it.
#[derive(Debug, Serialize)]
pub struct Plates {
    pub inks: Vec<Ink>,
    pub width: u32,
    pub height: u32,
    /// False when parts of the page have colors that cannot be taken apart.
    pub complete: bool,
    #[serde(skip)]
    pub data: Vec<u8>,
}

/// Turns the colors of a screen into the four inks of a press.
#[derive(Default)]
pub struct Press(Option<Vec<[f64; 4]>>);

impl Press {
    /// `table` turns two profiles, sRGB and that of the press, into the inks for a grid of colors.
    pub fn new(profile: &[u8], table: impl Fn(&[u8], &[u8]) -> Option<Vec<[f64; 4]>>) -> Press {
        let mut table = table(&icc::srgb(), profile).filter(|t| t.len() == steps(t).pow(3));
        // White is bare paper, whatever a profile rounds it to.
        if let Some(white) = table.as_mut().and_then(|t| t.last_mut()) {
            *white = [0.0; 4];
        }
        Press(table)
    }

    fn inks(&self, c: Color) -> [f64; 4] {
        let rgb = c.rgb();
        let Some(table) = &self.0 else {
            let k = 1.0 - rgb.iter().copied().fold(0.0, f64::max);
            let ink = |v: f64| if k >= 1.0 { 0.0 } else { (1.0 - v - k) / (1.0 - k) };
            return [ink(rgb[0]), ink(rgb[1]), ink(rgb[2]), k];
        };
        let n = steps(table);
        let at = rgb.map(|v| v * (n - 1) as f64);
        let mut out = [0.0; 4];
        for corner in 0..8usize {
            let (mut weight, mut index, mut stride) = (1.0, 0, 1);
            for (i, v) in at.iter().enumerate() {
                let up = corner >> i & 1;
                weight *= if up == 1 { v.fract() } else { 1.0 - v.fract() };
                index += (v.floor() as usize + up).min(n - 1) * stride;
                stride *= n;
            }
            for (o, v) in out.iter_mut().zip(table[index]) {
                *o += weight * v;
            }
        }
        out
    }
}

fn steps<T>(table: &[T]) -> usize {
    (table.len() as f64).cbrt().round() as usize
}

struct Plate<'a> {
    name: &'a str,
    process: Option<usize>,
    press: &'a Press,
}

fn process(name: &str) -> Option<usize> {
    PROCESS.iter().position(|(n, _)| *n == name)
}

impl Plate<'_> {
    /// How much of this ink a color needs.
    fn amount(&self, space: &Space, v: &[f64]) -> Option<f64> {
        let of = |inks: [f64; 4]| self.process.map_or(0.0, |i| inks[i]).clamp(0.0, 1.0);
        match space {
            Space::Gray => Some(of([0.0, 0.0, 0.0, 1.0 - v.first()?])),
            Space::Cmyk => Some(of(v.get(..4)?.try_into().ok()?)),
            Space::Rgb | Space::Lab { .. } => Some(of(self.press.inks(space.rgb(v)?))),
            Space::Indexed { base, .. } => self.amount(base, &space.entry(v)?),
            Space::Tint { names, .. } => {
                Some(self.places(names).first().map_or(Some(0.0), |i| v.get(*i).copied())?.clamp(0.0, 1.0))
            }
            Space::Pattern | Space::Unknown => None,
        }
    }

    fn places(&self, names: &[String]) -> Vec<usize> {
        names.iter().enumerate().filter(|(_, n)| *n == self.name || *n == "All").map(|(i, _)| i).collect()
    }

    /// Whether an object that overprints leaves what is already on this plate.
    fn keeps(&self, space: &Space, v: &[f64], zero_is_nothing: bool) -> bool {
        match space {
            Space::Tint { names, .. } => self.places(names).is_empty(),
            Space::Cmyk => self.process.is_none_or(|i| zero_is_nothing && v.get(i) == Some(&0.0)),
            _ => self.process.is_none(),
        }
    }

    fn gray(&self, space: &Space, v: &[f64]) -> Option<Color> {
        let level = ((1.0 - self.amount(space, v)?) * 255.0).round() as u8;
        Some(Color { r: level, g: level, b: level })
    }

    /// Colors for a picture that show this ink instead, whatever way its pixels are stored.
    fn space(&self, doc: &mut Document, old: &Object) -> Option<Object> {
        let space = Space::parse(doc, &Dictionary::new(), old, 0);
        let n = space.components()?;
        let function = match &space {
            Space::Indexed { base, table } => {
                let count = (table.len() / base.components()?).min(256);
                let grays = (0..count).map(|i| Some(self.gray(&space, &[i as f64])?.r)).collect::<Option<Vec<u8>>>()?;
                let table = Object::String(grays, StringFormat::Hexadecimal);
                return Some(vec!["Indexed".into(), "DeviceGray".into(), (count as i64 - 1).into(), table].into());
            }
            Space::Rgb => {
                const N: usize = 17;
                let level = |i: usize| i as f64 / (N - 1) as f64;
                let samples = (0..N * N * N)
                    .map(|i| Some(self.gray(&space, &[level(i % N), level(i / N % N), level(i / N / N)])?.r))
                    .collect::<Option<Vec<u8>>>()?;
                let size = vec![Object::Integer(N as i64); 3];
                Stream::new(dictionary! { "FunctionType" => 0, "Size" => size, "BitsPerSample" => 8 }, samples)
            }
            Space::Gray | Space::Cmyk | Space::Tint { .. } => {
                let place = match &space {
                    Space::Tint { names, .. } => self.places(names).first().copied(),
                    Space::Gray => (self.process == Some(3)).then_some(0),
                    _ => self.process,
                };
                let clear = format!("{} 1 roll {}", n + 1, "pop ".repeat(n));
                let code = match place {
                    Some(i) if matches!(space, Space::Gray) => format!("{{ {i} index {clear}}}"),
                    Some(i) => format!("{{ {} index 1 exch sub {clear}}}", n - 1 - i),
                    None => format!("{{ 1 {clear}}}"),
                };
                Stream::new(dictionary! { "FunctionType" => 4 }, code.into_bytes())
            }
            _ => return None,
        };
        let mut function = function;
        function.dict.set("Domain", [0, 1].repeat(n).into_iter().map(Object::from).collect::<Vec<_>>());
        function.dict.set("Range", vec![0.into(), 1.into()]);
        let function = doc.add_object(function);
        let names: Vec<Object> = (0..n).map(|i| st::name_object(&format!("Ink{i}"))).collect();
        Some(vec!["DeviceN".into(), names.into(), "DeviceGray".into(), function.into()].into())
    }
}

/// The spot colors that a document mentions, each with how it looks.
fn spots(doc: &Document) -> BTreeMap<String, [u8; 3]> {
    fn walk(doc: &Document, o: &Object, out: &mut BTreeMap<String, [u8; 3]>, depth: u32) {
        let inside: Vec<&Object> = match o {
            Object::Array(a) => {
                if a.first().and_then(|o| o.as_name().ok()).is_some_and(|n| n == b"Separation" || n == b"DeviceN") {
                    let space = Space::parse(doc, &Dictionary::new(), o, 0);
                    let Space::Tint { names, .. } = &space else { return };
                    for (i, name) in names.iter().enumerate() {
                        if process(name).is_none() && name != "All" && name != "None" {
                            let alone: Vec<f64> = (0..names.len()).map(|k| (k == i) as u8 as f64).collect();
                            let c = space.rgb(&alone).unwrap_or(Color::BLACK);
                            out.insert(name.clone(), [c.r, c.g, c.b]);
                        }
                    }
                }
                a.iter().collect()
            }
            Object::Dictionary(d) => d.iter().map(|(_, o)| o).collect(),
            Object::Stream(s) => s.dict.iter().map(|(_, o)| o).collect(),
            _ => return,
        };
        if depth < 32 {
            inside.into_iter().for_each(|o| walk(doc, o, out, depth + 1));
        }
    }
    let mut out = BTreeMap::new();
    doc.objects.values().for_each(|o| walk(doc, o, &mut out, 0));
    out
}

/// Takes the only page of `doc` apart into its inks. Inks that it does not use are left out, except the usual four.
pub fn plates(engine: &Arc<Engine>, doc: &Document, press: &Press, width: f64) -> Result<Plates> {
    let mut inks: Vec<Ink> = PROCESS.iter().map(|(n, c)| Ink { name: n.to_string(), color: *c }).collect();
    inks.extend(spots(doc).into_iter().map(|(name, color)| Ink { name, color }));
    let mut out = Plates { inks: vec![], width: 0, height: 0, complete: true, data: vec![] };
    for ink in inks {
        let plate = Plate { name: &ink.name, process: process(&ink.name), press };
        let (bytes, complete) = separate(engine, doc.clone(), &plate)?;
        let view = engine.open(Arc::new(bytes), None)?;
        let scale = width / view.page_size(0)?.0.max(1.0);
        let picture = view.render(0, &RenderOptions { scale, annotations: false, ..Default::default() })?;
        let amounts: Vec<u8> = picture.data.chunks_exact(4).map(|p| 255 - p[0]).collect();
        out.complete &= complete;
        if plate.process.is_none() && amounts.iter().all(|a| *a == 0) {
            continue;
        }
        (out.width, out.height) = (picture.width, picture.height);
        out.data.extend(amounts);
        out.inks.push(ink);
    }
    Ok(out)
}

fn separate(engine: &Arc<Engine>, mut doc: Document, plate: &Plate) -> Result<(Vec<u8>, bool)> {
    let masks = recolor::soft_masks(&doc);
    // What a picture keeps in other ways than plain pixels is taken apart from how it looks.
    let pixels = |rgb: &mut [u8], _: usize, _: f64| {
        for p in rgb.chunks_exact_mut(3) {
            let level = 1.0 - plate.process.map_or(0.0, |i| plate.press.inks(Color { r: p[0], g: p[1], b: p[2] })[i]);
            p.fill((level.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    };
    let seen = Recolor { color: &|c, _| c, pixels: &pixels };
    let inline = |d: &Document, res: &Dictionary, s: &Stream| recolor::inline(engine, d, res, s, &seen);
    let plan = Plan {
        color: &|space, v, _| plate.gray(space, v),
        keeps: Some(&|space, v, zero| plate.keeps(space, v, zero)),
        inline: Some(&inline),
    };
    let mut complete = recolor::rewrite(&mut doc, &plan, &masks)?;

    let pictures: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter(|(id, o)| !masks.contains(id) && o.as_stream().is_ok_and(|s| recolor::is_picture(&doc, s)))
        .map(|(id, _)| *id)
        .collect();
    for id in pictures {
        let Ok(s) = doc.get_object(id).and_then(Object::as_stream) else { continue };
        let old = st::get(&doc, &s.dict, "ColorSpace").cloned();
        let s = s.clone();
        if picture::size(&doc, &s) == (0, 0) {
            continue;
        }
        if let Some(new) = old.and_then(|o| plate.space(&mut doc, &o)) {
            if let Ok(Object::Stream(s)) = doc.get_object_mut(id) {
                s.dict.set("ColorSpace", new);
            }
            continue;
        }
        match recolor::image(engine, &doc, &s, 72.0, &seen) {
            Ok(Some((mut new, mask))) => {
                if let Some(m) = mask {
                    new.dict.set("SMask", doc.add_object(m));
                }
                doc.objects.insert(id, new.into());
            }
            Ok(None) => {}
            Err(_) => complete = false,
        }
    }
    let version = doc.version.clone();
    Ok((pdf_out::write_version(&mut doc, &version)?, complete))
}

#[derive(Debug, Clone, Serialize)]
pub struct Profile {
    pub name: String,
}

/// Reads a color profile, if it is one for a press with the four usual inks.
pub fn press_profile(bytes: &[u8]) -> Result<Profile> {
    let about = icc::read(bytes).ok_or_else(|| Error::Invalid("That is not a color profile.".into()))?;
    if !about.press {
        return Err(Error::Invalid(format!("\"{}\" is not a profile for printing in four inks.", about.name)));
    }
    Ok(Profile { name: about.name })
}

/// The profile of the press that a document was made for.
pub fn intended(doc: &Document) -> Option<Vec<u8>> {
    let intents = st::array(doc, doc.catalog().ok()?, "OutputIntents")?;
    let profile = |o: &Object| {
        let s = st::get(doc, st::as_dict(st::resolve(doc, o))?, "DestOutputProfile")?.as_stream().ok()?;
        s.get_plain_content_with_limit(64 << 20).ok().filter(|p| press_profile(p).is_ok())
    };
    intents.iter().find_map(profile)
}
