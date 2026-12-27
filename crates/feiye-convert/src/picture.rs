//! Images inside PDFs as ordinary image files.
//!
//! Plain JPEGs are copied out untouched. Everything else (JBIG2, JPEG 2000, fax, palettes,
//! soft masks, CMYK...) is drawn by the engine at exactly one pixel per sample, which keeps
//! a second set of decoders and colour conversions out of the app.

use crate::encode::{self, Header, Pixels};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use feiye_core::{Color, Error, Result};
use feiye_doc::structure as st;
use feiye_render::{Engine, RenderDoc, RenderOptions};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Picture {
    /// "jpg" or "png".
    pub ext: &'static str,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Picture {
    pub fn mime(&self) -> &'static str {
        if self.ext == "jpg" {
            "image/jpeg"
        } else {
            "image/png"
        }
    }
}

pub fn size(doc: &Document, image: &Stream) -> (u32, u32) {
    let v = |k| st::int(doc, &image.dict, k).unwrap_or(0).clamp(0, 1 << 20) as u32;
    (v("Width"), v("Height"))
}

fn has(doc: &Document, d: &Dictionary, k: &str) -> bool {
    st::get(doc, d, k).is_some()
}

/// The stream itself is a complete file that shows the right colours in any viewer.
pub fn is_plain_jpeg(doc: &Document, image: &Stream) -> bool {
    let d = &image.dict;
    let only_dct = image.filters().is_ok_and(|f| f == [b"DCTDecode"]);
    if !only_dct || ["SMask", "Mask", "Decode", "DecodeParms", "ImageMask"].iter().any(|k| has(doc, d, k)) {
        return false;
    }
    let components = st::get(doc, d, "ColorSpace").map(|o| crate::colorspace::Space::parse(doc, d, o, 0));
    matches!(components, Some(crate::colorspace::Space::Gray | crate::colorspace::Space::Rgb))
        && jpeg_components(&image.content).is_some_and(|n| n != 4)
}

/// Component count from the frame header.
pub fn jpeg_components(data: &[u8]) -> Option<u8> {
    crate::create::jpeg::Info::parse(data).map(|i| i.components)
}

/// A one-page document that shows just this image, one point per sample. `ink` colours stencils.
pub fn as_page(engine: &Arc<Engine>, doc: &Document, image: &Stream, keep_mask: bool, ink: Color) -> Result<RenderDoc> {
    let (w, h) = size(doc, image);
    if w == 0 || h == 0 {
        return Err(Error::Pdf("An image has no size.".into()));
    }
    let [r, g, b] = ink.rgb();
    let mut mini = Document::with_version("1.7");
    let mut image = image.clone();
    for k in ["Alternates", "OC", "Metadata", "StructParent", "OPI", "SMaskInData"] {
        if k != "SMaskInData" || !keep_mask {
            image.dict.remove(k.as_bytes());
        }
    }
    if !keep_mask {
        image.dict.remove(b"SMask");
        image.dict.remove(b"Mask");
    }
    // Smoothing would blend neighbouring samples.
    image.dict.set("Interpolate", false);
    let mut copied = BTreeMap::new();
    copy_references(doc, &mut mini, &mut image.dict, &mut copied, 0);
    let image = mini.add_object(image);
    let content =
        mini.add_object(Stream::new(dictionary! {}, format!("{r} {g} {b} rg {w} 0 0 {h} 0 0 cm /I Do").into_bytes()));
    let pages = mini.new_object_id();
    let page = mini.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => content,
        "MediaBox" => vec![0.into(), 0.into(), Object::Integer(w as i64), Object::Integer(h as i64)],
        "Resources" => dictionary! { "XObject" => dictionary! { "I" => image } },
    });
    mini.objects.insert(pages, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] }.into());
    let root = mini.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    mini.trailer.set("Root", root);
    let mut bytes = vec![];
    mini.save_to(&mut bytes)?;
    engine.open(Arc::new(bytes), None)
}

fn copy_references(
    from: &Document,
    to: &mut Document,
    d: &mut Dictionary,
    done: &mut BTreeMap<ObjectId, ObjectId>,
    depth: usize,
) {
    d.iter_mut().for_each(|(_, v)| copy_object(from, to, v, done, depth));
}

fn copy_object(
    from: &Document,
    to: &mut Document,
    o: &mut Object,
    done: &mut BTreeMap<ObjectId, ObjectId>,
    depth: usize,
) {
    if depth > 16 {
        *o = Object::Null;
        return;
    }
    match o {
        Object::Reference(id) => {
            if let Some(new) = done.get(id) {
                *o = Object::Reference(*new);
                return;
            }
            let new = to.new_object_id();
            done.insert(*id, new);
            let mut copy = from.get_object(*id).cloned().unwrap_or(Object::Null);
            copy_object(from, to, &mut copy, done, depth + 1);
            to.objects.insert(new, copy);
            *o = Object::Reference(new);
        }
        Object::Array(a) => a.iter_mut().for_each(|v| copy_object(from, to, v, done, depth + 1)),
        Object::Dictionary(d) => copy_references(from, to, d, done, depth + 1),
        Object::Stream(s) => copy_references(from, to, &mut s.dict, done, depth + 1),
        _ => {}
    }
}

/// Has transparency of its own, so it needs an alpha channel when it leaves the PDF.
fn needs_alpha(doc: &Document, image: &Stream) -> bool {
    ["SMask", "Mask"].iter().any(|k| has(doc, &image.dict, k))
        || st::int(doc, &image.dict, "SMaskInData").is_some_and(|v| v > 0)
        || st::get(doc, &image.dict, "ImageMask").is_some_and(|o| o.as_bool().unwrap_or(false))
}

/// Drawn as gray only when the image is.
fn pixels(doc: &Document, image: &Stream) -> Pixels {
    if needs_alpha(doc, image) {
        return Pixels::Rgba;
    }
    let gray = st::get(doc, &image.dict, "ColorSpace")
        .is_some_and(|o| matches!(crate::colorspace::Space::parse(doc, &image.dict, o, 0), crate::colorspace::Space::Gray));
    if gray {
        Pixels::Gray
    } else {
        Pixels::Rgb
    }
}

/// Writes an image that is not a plain JPEG as PNG, in bands, at `scale` pixels per sample.
fn to_png(
    engine: &Arc<Engine>,
    doc: &Document,
    image: &Stream,
    scale: f64,
    ink: Color,
    w: impl std::io::Write,
) -> Result<Header> {
    let page = as_page(engine, doc, image, true, ink)?;
    let r = crate::raster::Raster::new(&page, 0, 72.0 * scale, pixels(doc, image), false)?;
    encode::png(w, &r.header, r.rows())?;
    Ok(r.header)
}

/// The image as a file. Anything over `max_pixels` that has to be redrawn is made smaller.
pub fn extract(engine: &Arc<Engine>, doc: &Document, image: &Stream, max_pixels: f64, ink: Color) -> Result<Picture> {
    let (width, height) = size(doc, image);
    if is_plain_jpeg(doc, image) {
        return Ok(Picture { ext: "jpg", width, height, data: image.content.clone() });
    }
    let scale = (max_pixels / (width as f64 * height as f64).max(1.0)).sqrt().min(1.0);
    let mut data = vec![];
    let h = to_png(engine, doc, image, scale, ink, &mut data)?;
    Ok(Picture { ext: "png", width: h.width, height: h.height, data })
}

/// Like [`extract`] at full size, streamed to a file.
pub fn write_file(engine: &Arc<Engine>, doc: &Document, image: &Stream, mut w: impl std::io::Write) -> Result<()> {
    if is_plain_jpeg(doc, image) {
        w.write_all(&image.content)?;
    } else {
        to_png(engine, doc, image, 1.0, Color::BLACK, &mut w)?;
    }
    Ok(w.flush()?)
}

/// Samples without any mask, for recompression. RGB or gray, packed.
pub fn samples(engine: &Arc<Engine>, doc: &Document, image: &Stream, gray: bool) -> Result<(Header, Vec<u8>)> {
    let page = as_page(engine, doc, image, false, Color::BLACK)?;
    let bmp = page.render(0, &RenderOptions { annotations: false, ..Default::default() })?;
    let pixels = if gray { Pixels::Gray } else { Pixels::Rgb };
    let header = Header { width: bmp.width, height: bmp.height, pixels, dpi: 72.0 };
    Ok((header, if gray { encode::rgba_to_gray(bmp.data) } else { encode::rgba_to_rgb(bmp.data) }))
}
