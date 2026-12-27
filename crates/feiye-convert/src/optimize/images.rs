//! Downsampling and recompression of pictures.

use super::Settings;
use crate::colorspace::Space;
use crate::create::pack;
use crate::interpret::{self, Context, Visitor};
use crate::parallel::{self, ordered};
use crate::encode::{self, Header, Pixels};
use crate::{picture, Progress};
use lopdf::{Document, Object, ObjectId, Stream};
use feiye_core::{Error, Result};
use feiye_doc::structure as st;
use feiye_render::Engine;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The lowest resolution each image is shown at anywhere.
#[derive(Default)]
pub(crate) struct Uses {
    pub dpi: BTreeMap<ObjectId, f64>,
}

impl Uses {
    pub fn measure(doc: &Document, progress: Progress) -> Result<Uses> {
        let mut uses = Uses::default();
        let pages = st::pages(doc);
        for (n, p) in pages.iter().enumerate() {
            progress(n, pages.len())?;
            // An unreadable page only means its images keep their size.
            let _ = interpret::page(doc, *p, &mut uses);
        }
        Ok(uses)
    }
}

impl Visitor for Uses {
    fn image(&mut self, c: &Context, id: Option<ObjectId>, image: &Stream) {
        let Some(id) = id else { return };
        let (w, h) = picture::size(c.doc, image);
        let m = &c.state.ctm.0;
        let (iw, ih) = (m[0].hypot(m[1]) / 72.0, m[2].hypot(m[3]) / 72.0);
        let dpi = (w as f64 / iw.max(1e-6)).min(h as f64 / ih.max(1e-6));
        let e = self.dpi.entry(id).or_insert(f64::MAX);
        *e = e.min(dpi);
    }
}

pub fn recompress(engine: &Arc<Engine>, doc: &mut Document, s: &Settings, progress: Progress) -> Result<()> {
    let uses = Uses::measure(doc, &|n, total| progress(n, total * 4))?;
    let masks: BTreeSet<ObjectId> = doc
        .objects
        .values()
        .filter_map(st::as_dict)
        .flat_map(|d| [d.get(b"SMask"), d.get(b"Mask")])
        .filter_map(|o| o.ok()?.as_reference().ok())
        .collect();
    let elsewhere = drawn_elsewhere(doc);
    let ids: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter(|(id, o)| {
            !masks.contains(id) && matches!(o, Object::Stream(s) if s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Image"))
        })
        .map(|(id, _)| *id)
        .collect();
    let mut replaced: Vec<(ObjectId, Stream)> = vec![];
    let source = &*doc;
    let base = ids.len();
    ordered(
        ids.len(),
        parallel::cores().min(4),
        |i| {
            let Ok(image) = source.objects[&ids[i]].as_stream() else { return Ok(None) };
            let dpi = uses.dpi.get(&ids[i]).copied().filter(|_| !elsewhere.contains(&ids[i]));
            match smaller(engine, source, image, dpi, s) {
                Err(Error::Cancelled) => Err(Error::Cancelled),
                // A picture that cannot be decoded stays as it is.
                r => Ok(r.ok().flatten()),
            }
        },
        |i, new| {
            replaced.extend(new.map(|s| (ids[i], s)));
            progress(base + 3 * (i + 1), base * 4)
        },
    )?;
    for (id, s) in replaced {
        doc.objects.insert(id, s.into());
    }
    Ok(())
}

/// Images used by tiling patterns and Type 3 fonts, whose size on the page is not known.
/// Form XObjects are not listed: the page walk measured the pictures inside them.
fn drawn_elsewhere(doc: &Document) -> BTreeSet<ObjectId> {
    let mut out = BTreeSet::new();
    let drawers = doc.objects.values().filter_map(st::as_dict).filter(|d| d.has(b"PatternType") || d.has(b"CharProcs"));
    for d in drawers {
        let x = st::dict(doc, d, "Resources").and_then(|r| st::dict(doc, r, "XObject"));
        out.extend(x.into_iter().flat_map(|x| x.iter()).filter_map(|(_, o)| o.as_reference().ok()));
    }
    out
}

fn smaller(
    engine: &Arc<Engine>,
    doc: &Document,
    image: &Stream,
    dpi: Option<f64>,
    s: &Settings,
) -> Result<Option<Stream>> {
    let d = &image.dict;
    let (w, h) = picture::size(doc, image);
    let bits = st::int(doc, d, "BitsPerComponent").unwrap_or(8);
    let stencil = st::get(doc, d, "ImageMask").is_some_and(|o| o == &Object::Boolean(true));
    if stencil || bits < 2 || w < 2 || h < 2 || w as usize * h as usize > feiye_render::MAX_PIXELS {
        return Ok(None);
    }
    let space = st::get(doc, d, "ColorSpace").map_or(Space::Unknown, |o| Space::parse(doc, d, o, 0));
    let already_gray = matches!(space, Space::Gray);
    let to_gray = s.gray && !already_gray && !matches!(st::get(doc, d, "Mask"), Some(Object::Array(_)));
    let masked = ["SMask", "Mask"].iter().any(|k| st::get(doc, d, k).is_some());
    // Palettes are drawings and logos; other spaces (CMYK, spot colours) are for printing.
    let photo = matches!(space, Space::Gray | Space::Rgb) && !masked && !d.has(b"Decode") && !d.has(b"SMaskInData");
    if !to_gray && (!photo || image.content.len() < 4096) {
        return Ok(None);
    }
    let gray = already_gray || to_gray;
    let scale = match dpi {
        Some(dpi) if photo && dpi > 1.5 * s.image_dpi => s.image_dpi / dpi,
        _ => 1.0,
    };
    let is_jpeg = image.filters().is_ok_and(|f| f.last() == Some(&&b"DCTDecode"[..]));
    let (mut header, mut data) = picture::samples(engine, doc, image, gray)?;
    if photo && !is_jpeg && is_drawing(&data, if gray { 1 } else { 3 }) {
        // Screenshots and charts: JPEG would smear them.
        return if to_gray { lossless(image, &header, data).map(Some) } else { Ok(None) };
    }
    if !photo {
        return lossless(image, &header, data).map(Some);
    }
    if scale < 1.0 {
        let (nw, nh) = (((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1));
        let filter = image::imageops::FilterType::CatmullRom;
        let bad = || Error::Pdf("An image is incomplete.".into());
        data = if gray {
            let i = image::GrayImage::from_raw(w, h, data).ok_or_else(bad)?;
            image::imageops::resize(&i, nw, nh, filter).into_raw()
        } else {
            let i = image::RgbImage::from_raw(w, h, data).ok_or_else(bad)?;
            image::imageops::resize(&i, nw, nh, filter).into_raw()
        };
        (header.width, header.height) = (nw, nh);
    }
    let packed = encode::jpeg_bytes(&header, s.image_quality, data)?;
    // A few percent are not worth another generation of JPEG artefacts.
    if !to_gray && packed.len() as f64 > 0.9 * image.content.len() as f64 {
        return Ok(None);
    }
    Ok(Some(as_jpeg(image, &header, packed)))
}

fn as_jpeg(image: &Stream, h: &Header, packed: Vec<u8>) -> Stream {
    let mut out = replacement(image, h);
    out.dict.set("Filter", st::name_object("DCTDecode"));
    out.set_content(packed);
    out
}

/// New samples for `image`: photographs as JPEG, drawings without loss.
pub(crate) fn encode(image: &Stream, h: &Header, data: Vec<u8>, quality: u8) -> Result<Stream> {
    if is_drawing(&data, if h.pixels == Pixels::Gray { 1 } else { 3 }) {
        return lossless(image, h, data);
    }
    Ok(as_jpeg(image, h, encode::jpeg_bytes(h, quality, data)?))
}

/// The dictionary of the replaced image without what described its old samples.
fn replacement(image: &Stream, h: &Header) -> Stream {
    let mut s = Stream::new(image.dict.clone(), vec![]).with_compression(false);
    for k in ["DecodeParms", "Decode", "Filter", "Alternates", "SMaskInData", "Intent"] {
        s.dict.remove(k.as_bytes());
    }
    s.dict.set("Width", h.width as i64);
    s.dict.set("Height", h.height as i64);
    s.dict.set("BitsPerComponent", 8);
    s.dict.set("ColorSpace", st::name_object(if h.pixels == Pixels::Gray { "DeviceGray" } else { "DeviceRGB" }));
    s
}

pub(crate) fn lossless(image: &Stream, h: &Header, data: Vec<u8>) -> Result<Stream> {
    let (d, packed) = pack(h, data)?;
    let mut out = replacement(image, h);
    for k in ["Filter", "DecodeParms"] {
        if let Ok(v) = d.get(k.as_bytes()) {
            out.dict.set(k, v.clone());
        }
    }
    out.set_content(packed);
    Ok(out)
}

/// Few distinct colours or large flat areas.
fn is_drawing(data: &[u8], channels: usize) -> bool {
    let pixels = data.len() / channels;
    let step = (pixels / 20_000).max(1);
    let at = |i: usize| &data[i * channels..(i + 1) * channels];
    let (mut colors, mut flat, mut count) = (BTreeSet::new(), 0usize, 0usize);
    for i in (0..pixels.saturating_sub(1)).step_by(step) {
        colors.insert(at(i));
        flat += (at(i) == at(i + 1)) as usize;
        count += 1;
    }
    (channels == 3 && colors.len() < 64) || flat as f64 > 0.7 * count as f64
}
