mod audit;
mod clean;
pub(crate) mod images;

pub use audit::{audit, Category};

use crate::parallel::{self, ordered};
use crate::{pdf_out, Progress};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::Deserialize;
use core_engine::Result;
use document_engine::structure as st;
use render_engine::Engine;
use std::io::{Read, Write};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    Light,
    #[default]
    Balanced,
    Strong,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub image_dpi: f64,
    pub image_quality: u8,
    pub gray: bool,
    pub remove_thumbnails: bool,
    pub remove_unused: bool,
}

impl From<Preset> for Settings {
    fn from(p: Preset) -> Self {
        let (image_dpi, image_quality) = match p {
            Preset::Light => (225.0, 85),
            Preset::Balanced => (150.0, 75),
            Preset::Strong => (96.0, 55),
        };
        Settings { image_dpi, image_quality, gray: false, remove_thumbnails: true, remove_unused: true }
    }
}

pub fn run(engine: &Arc<Engine>, mut doc: Document, s: &Settings, progress: Progress) -> Result<Vec<u8>> {
    if s.remove_thumbnails {
        clean::remove_key(&mut doc, b"Thumb");
    }
    if s.remove_unused {
        clean::remove_unused(&mut doc);
    }
    doc.prune_objects();
    if s.gray {
        crate::recolor::gray(&mut doc)?;
    }
    images::recompress(engine, &mut doc, s, progress)?;
    streams(&mut doc)?;
    clean::share_duplicates(&mut doc);
    progress(1, 1)?;
    pdf_out::save(&mut doc)
}

fn streams(doc: &mut Document) -> Result<()> {
    let ids: Vec<ObjectId> =
        doc.objects.iter().filter(|(_, o)| matches!(o, Object::Stream(_))).map(|(id, _)| *id).collect();
    let mut smaller: Vec<(ObjectId, Stream)> = vec![];
    let source = &*doc;
    ordered(
        ids.len(),
        parallel::cores(),
        |i| Ok(source.objects[&ids[i]].as_stream().ok().and_then(repack)),
        |i, new| {
            smaller.extend(new.map(|s| (ids[i], s)));
            Ok(())
        },
    )?;
    for (id, s) in smaller {
        doc.objects.insert(id, s.into());
    }
    Ok(())
}

pub(crate) fn deflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::with_capacity(data.len() / 3), flate2::Compression::best());
    z.write_all(data).ok()?;
    z.finish().ok()
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![];
    let n = flate2::read::ZlibDecoder::new(data).take(crate::MAX_INFLATE as u64 + 1).read_to_end(&mut out).ok()?;
    (n <= crate::MAX_INFLATE).then_some(out)
}

fn repack(s: &Stream) -> Option<Stream> {
    if s.content.len() < 64 || s.dict.has_type(b"Metadata") || s.dict.has(b"F") {
        return None;
    }
    let filters = if s.dict.has(b"Filter") { s.filters().ok()? } else { vec![] };
    let mut new = s.clone();
    let packed = match filters[..] {
        [b"FlateDecode"] => deflate(&inflate(&s.content)?)?,
        _ => {
            let known: [&[u8]; 5] =
                [b"FlateDecode", b"LZWDecode", b"ASCII85Decode", b"ASCIIHexDecode", b"RunLengthDecode"];
            if !filters.iter().all(|f| known.contains(f)) {
                return None;
            }
            let data = s.get_plain_content_with_limit(crate::MAX_INFLATE).ok()?;
            new.dict.remove(b"DecodeParms");
            new.dict.set("Filter", st::name_object("FlateDecode"));
            deflate(&data)?
        }
    };
    if packed.len() + 32 >= s.content.len() {
        return None;
    }
    new.set_content(packed);
    Some(new)
}

pub(crate) fn each_dict(doc: &mut Document, f: &mut impl FnMut(&mut Dictionary)) {
    fn go(o: &mut Object, f: &mut impl FnMut(&mut Dictionary), depth: usize) {
        if depth > 100 {
            return;
        }
        match o {
            Object::Array(a) => a.iter_mut().for_each(|o| go(o, f, depth + 1)),
            Object::Dictionary(d) => {
                f(d);
                d.iter_mut().for_each(|(_, o)| go(o, f, depth + 1));
            }
            Object::Stream(s) => {
                f(&mut s.dict);
                s.dict.iter_mut().for_each(|(_, o)| go(o, f, depth + 1));
            }
            _ => {}
        }
    }
    doc.objects.values_mut().for_each(|o| go(o, f, 0));
}
