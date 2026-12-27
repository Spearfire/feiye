//! Erasing pixels.

use crate::fonts::MAX_STREAM;
use image::{ImageFormat, ImageReader, Limits};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use feiye_doc::structure as st;
use feiye_render::{Engine, RenderOptions};
use std::collections::HashSet;
use std::io::Cursor;
use std::sync::Arc;

/// Areas to erase as fractions of the image, measured from its top-left corner.
pub type Areas = [[f64; 4]];

/// Entries that say how to show the picture. Anything else (metadata, alternate versions,
/// print-shop copies) could hold the original and is left behind.
const KEEP: [&[u8]; 12] = [
    b"Type", b"Subtype", b"Width", b"Height", b"ColorSpace", b"BitsPerComponent", b"Decode", b"ImageMask", b"Interpolate",
    b"Intent", b"OC", b"StructParent",
];

/// What is left of a picture.
pub enum Erased {
    Rest(Stream),
    /// The areas touch every pixel.
    Nothing,
    /// Erasing part of it is not possible reliably, so it has to go altogether.
    Unreadable,
}

/// Copies a picture without what is in the areas. With `blend`, they take on the colours around them.
pub fn erase(doc: &mut Document, engine: &Arc<Engine>, src: &Stream, areas: &Areas, blend: bool) -> Erased {
    if size(doc, &src.dict).is_some_and(|(w, h)| areas.iter().any(|a| cells(a, w, h, block(doc, &src.dict)) == (0, 0, w, h))) {
        return Erased::Nothing;
    }
    rest(doc, engine, src, areas, blend).map_or(Erased::Unreadable, Erased::Rest)
}

fn rest(doc: &mut Document, engine: &Arc<Engine>, src: &Stream, areas: &Areas, blend: bool) -> Option<Stream> {
    let mut out = pixels(doc, engine, src, areas, blend)?;
    for key in ["SMask", "Mask"] {
        match st::get(doc, &src.dict, key).cloned() {
            Some(Object::Stream(m)) => {
                let m = pixels(doc, engine, &m, areas, blend)?;
                let id = doc.add_object(m);
                out.dict.set(key, id);
            }
            // A colour key only makes sense for untouched sample values.
            Some(Object::Array(a)) if key == "Mask" && out.dict.has(b"Raw") => out.dict.set(key, a),
            _ => {}
        }
    }
    out.dict.remove(b"Raw");
    Some(out)
}

fn size(doc: &Document, d: &Dictionary) -> Option<(usize, usize)> {
    let (w, h) = (st::int(doc, d, "Width")?, st::int(doc, d, "Height")?);
    ((1..=65_535).contains(&w) && (1..=65_535).contains(&h)).then_some((w as usize, h as usize))
}

/// Colour components per pixel.
fn components(doc: &Document, d: &Dictionary) -> Option<usize> {
    if st::get(doc, d, "ImageMask").and_then(|o| o.as_bool().ok()) == Some(true) {
        return Some(1);
    }
    match st::get(doc, d, "ColorSpace")? {
        Object::Name(n) => named(n),
        Object::Array(a) => match st::resolve(doc, a.first()?) {
            Object::Name(n) => match n.as_slice() {
                b"ICCBased" => st::int(doc, st::as_dict(st::resolve(doc, a.get(1)?))?, "N").and_then(|n| usize::try_from(n).ok()),
                b"Indexed" | b"I" | b"Separation" | b"CalGray" => Some(1),
                b"CalRGB" | b"Lab" => Some(3),
                b"DeviceN" => Some(st::resolve(doc, a.get(1)?).as_array().ok()?.len()),
                n => named(n),
            },
            _ => None,
        },
        _ => None,
    }
    .filter(|n| (1..=32).contains(n))
}

fn named(n: &[u8]) -> Option<usize> {
    Some(match n {
        b"DeviceGray" | b"G" => 1,
        b"DeviceRGB" | b"RGB" => 3,
        b"DeviceCMYK" | b"CMYK" => 4,
        _ => return None,
    })
}

fn is_picture_filter(f: &[u8]) -> bool {
    matches!(f, b"DCTDecode" | b"DCT" | b"JPXDecode" | b"JBIG2Decode" | b"CCITTFaxDecode" | b"CCF")
}

fn is_mask(doc: &Document, d: &Dictionary) -> bool {
    st::get(doc, d, "ImageMask").and_then(|o| o.as_bool().ok()) == Some(true)
}

fn is_one_bit(doc: &Document, d: &Dictionary) -> bool {
    is_mask(doc, d) || (st::int(doc, d, "BitsPerComponent") == Some(1) && components(doc, d) == Some(1))
}

/// Side of the blocks that are erased together. JPEG and its kin smear detail across up to 16 pixels.
fn block(doc: &Document, d: &Dictionary) -> usize {
    let last = match st::get(doc, d, "Filter") {
        Some(Object::Array(a)) => a.last().map(|o| st::resolve(doc, o)),
        o => o,
    };
    let lossy = last.and_then(|o| o.as_name().ok()).is_some_and(is_picture_filter) && !is_one_bit(doc, d);
    if lossy { 16 } else { 1 }
}

fn pixels(doc: &Document, engine: &Arc<Engine>, src: &Stream, areas: &Areas, blend: bool) -> Option<Stream> {
    let (w, h) = size(doc, &src.dict)?;
    let block = block(doc, &src.dict);
    let mut dict = Dictionary::new();
    for (k, v) in src.dict.iter().filter(|(k, _)| KEEP.contains(&k.as_slice())) {
        dict.set(k.clone(), v.clone());
    }
    let mask = is_mask(doc, &src.dict);
    // Stencils paint where the sample is 0 unless Decode says otherwise.
    let inverted = st::get(doc, &src.dict, "Decode").map(|o| st::numbers(doc, o)).and_then(|d| d.first().copied()) == Some(1.0);
    let blank = if mask && !inverted { 0xFF } else { 0 };

    let filters: Vec<Vec<u8>> = match st::get(doc, &src.dict, "Filter") {
        None => vec![],
        Some(Object::Name(n)) => vec![n.clone()],
        Some(Object::Array(a)) => a.iter().map(|o| st::resolve(doc, o).as_name().map(<[u8]>::to_vec).ok()).collect::<Option<_>>()?,
        Some(_) => return None,
    };
    match filters.iter().position(|f| is_picture_filter(f)) {
        None => {
            let bits = if mask { 1 } else { st::int(doc, &src.dict, "BitsPerComponent")? as usize };
            if !matches!(bits, 1 | 2 | 4 | 8 | 16) {
                return None;
            }
            let bpp = bits * components(doc, &src.dict)?;
            let row = (w * bpp).div_ceil(8);
            let mut data = unpack(doc, src, &filters)?;
            data.resize(row.checked_mul(h).filter(|n| *n <= MAX_STREAM)?, blank);
            Samples { data: &mut data, w, h, row, bpp }.wipe(areas, block, blank, blend);
            dict.set("Raw", true);
            Some(packed(dict, data))
        }
        Some(i) if i + 1 == filters.len() && matches!(filters[i].as_slice(), b"DCTDecode" | b"DCT") => {
            let jpeg = unpack(doc, src, &filters[..i])?;
            let mut reader = ImageReader::with_format(Cursor::new(jpeg), ImageFormat::Jpeg);
            let mut limits = Limits::default();
            limits.max_alloc = Some(MAX_STREAM as u64);
            reader.limits(limits);
            let img = reader.decode().ok()?;
            let (w, h) = (img.width() as usize, img.height() as usize);
            let original = components(doc, &src.dict);
            let (n, mut data) = match img {
                image::DynamicImage::ImageLuma8(b) => (1, b.into_raw()),
                other => (3, other.into_rgb8().into_raw()),
            };
            Samples { data: &mut data, w, h, row: w * n, bpp: 8 * n }.wipe(areas, block, 0, blend);
            if original != Some(n) {
                dict.set("ColorSpace", if n == 1 { "DeviceGray" } else { "DeviceRGB" });
                dict.remove(b"Decode");
            }
            dict.set("Width", w as i64);
            dict.set("Height", h as i64);
            dict.set("BitsPerComponent", 8);
            let kind = if n == 1 { image::ExtendedColorType::L8 } else { image::ExtendedColorType::Rgb8 };
            let mut out = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode(&data, w as u32, h as u32, kind).ok()?;
            dict.set("Filter", "DCTDecode");
            Some(Stream::new(dict, out))
        }
        Some(_) => {
            let mut data = draw(doc, engine, src, w, h)?;
            let one_bit = is_one_bit(doc, &src.dict);
            Samples { data: &mut data, w, h, row: w * 3, bpp: 24 }.wipe(areas, block, if mask { 255 } else { 0 }, blend);
            dict.remove(b"Decode");
            if one_bit {
                let row = w.div_ceil(8);
                let mut bits = vec![0u8; row * h];
                for (i, p) in data.chunks_exact(3).enumerate() {
                    if p[0] >= 128 {
                        bits[i / w * row + i % w / 8] |= 0x80 >> (i % w % 8);
                    }
                }
                data = bits;
            }
            dict.set("BitsPerComponent", if one_bit { 1 } else { 8 });
            if !mask {
                dict.set("ColorSpace", if one_bit { "DeviceGray" } else { "DeviceRGB" });
            }
            Some(packed(dict, data))
        }
    }
}

fn packed(dict: Dictionary, data: Vec<u8>) -> Stream {
    let mut s = Stream::new(dict, data);
    let _ = s.compress();
    s
}

/// Applies the leading general-purpose filters.
fn unpack(doc: &Document, src: &Stream, filters: &[Vec<u8>]) -> Option<Vec<u8>> {
    let mut d = Dictionary::new();
    d.set("Filter", filters.iter().map(|f| Object::Name(f.clone())).collect::<Vec<_>>());
    match st::get(doc, &src.dict, "DecodeParms") {
        Some(Object::Array(a)) => {
            d.set("DecodeParms", a.iter().map(|o| st::resolve(doc, o).clone()).collect::<Vec<_>>());
        }
        Some(o @ Object::Dictionary(_)) => d.set("DecodeParms", o.clone()),
        _ => {}
    }
    let s = Stream::new(d, src.content.clone());
    s.get_plain_content_with_limit(MAX_STREAM).ok()
}

/// Pixel range touched by an area, grown to whole blocks.
fn cells(a: &[f64; 4], w: usize, h: usize, block: usize) -> (usize, usize, usize, usize) {
    let low = |v: f64, n: usize| (v.clamp(0.0, 1.0) * n as f64).floor() as usize / block * block;
    let high = |v: f64, n: usize| ((v.clamp(0.0, 1.0) * n as f64).ceil() as usize).div_ceil(block).saturating_mul(block).min(n);
    let (x0, y0) = (low(a[0], w), low(a[1], h));
    (x0, y0, high(a[2], w).max(x0), high(a[3], h).max(y0))
}

/// Rows of pixels, each row starting on a whole byte.
struct Samples<'a> {
    data: &'a mut [u8],
    w: usize,
    h: usize,
    /// Bytes per row and bits per pixel.
    row: usize,
    bpp: usize,
}

impl Samples<'_> {
    /// Erases the areas in whole blocks. What that takes beyond an area stays in sight, so it is
    /// painted over with the nearest pixels that were not erased. With `blend`, so is the rest.
    fn wipe(&mut self, areas: &Areas, block: usize, blank: u8, blend: bool) {
        for a in areas {
            let (x0, y0, x1, y1) = cells(a, self.w, self.h, block);
            for y in y0..y1 {
                fill_bits(&mut self.data[y * self.row..(y + 1) * self.row], x0 * self.bpp, x1 * self.bpp, blank);
            }
        }
        for a in areas {
            self.mend(a, cells(a, self.w, self.h, block), blend);
        }
    }

    fn mend(&mut self, a: &[f64; 4], (x0, y0, x1, y1): (usize, usize, usize, usize), blend: bool) {
        // Pixels wholly inside the area are covered. The hundredth absorbs rounding.
        let first = |v: f64, n: usize| (v.clamp(0.0, 1.0) * n as f64 - 0.01).ceil() as usize;
        let end = |v: f64, n: usize| (v.clamp(0.0, 1.0) * n as f64 + 0.01).floor() as usize;
        let (left, top, right, bottom) = (first(a[0], self.w), first(a[1], self.h), end(a[2], self.w), end(a[3], self.h));
        for y in y0..y1 {
            let mut x = x0;
            while x < x1 {
                if !blend && (top..bottom).contains(&y) && (left..right).contains(&x) {
                    x = right;
                    continue;
                }
                let around = [
                    (x0 > 0).then(|| (x - x0, x0 - 1, y)),
                    (x1 < self.w).then(|| (x1 - 1 - x, x1, y)),
                    (y0 > 0).then(|| (y - y0, x, y0 - 1)),
                    (y1 < self.h).then(|| (y1 - 1 - y, x, y1)),
                ];
                if let Some((_, from_x, from_y)) = around.into_iter().flatten().min() {
                    self.copy((from_x, from_y), (x, y));
                }
                x += 1;
            }
        }
    }

    fn copy(&mut self, from: (usize, usize), to: (usize, usize)) {
        let bit = |(x, y): (usize, usize)| y * self.row * 8 + x * self.bpp;
        let (from, to) = (bit(from), bit(to));
        if self.bpp % 8 == 0 {
            self.data.copy_within(from / 8..(from + self.bpp) / 8, to / 8);
            return;
        }
        for i in 0..self.bpp {
            let on = self.data[(from + i) / 8] & (0x80 >> ((from + i) % 8)) != 0;
            let mask = 0x80 >> ((to + i) % 8);
            let byte = &mut self.data[(to + i) / 8];
            *byte = if on { *byte | mask } else { *byte & !mask };
        }
    }
}

fn fill_bits(row: &mut [u8], from: usize, to: usize, value: u8) {
    let mut i = from;
    while i < to {
        if i % 8 == 0 && to - i >= 8 {
            let end = to / 8;
            row[i / 8..end].fill(value);
            i = end * 8;
        } else {
            let bit = 0x80 >> (i % 8);
            row[i / 8] = row[i / 8] & !bit | value & bit;
            i += 1;
        }
    }
}

/// Lets PDFium decode formats we have no decoder for: a page showing nothing but the image,
/// one pixel per sample. RGB.
fn draw(doc: &Document, engine: &Arc<Engine>, src: &Stream, w: usize, h: usize) -> Option<Vec<u8>> {
    let mut mini = Document::with_version("1.7");
    let mut s = src.clone();
    for k in [&b"SMask"[..], b"Mask", b"OC", b"Alternates", b"OPI", b"Metadata", b"SMaskInData"] {
        s.dict.remove(k);
    }
    // Colour spaces and decoder tables live in other objects.
    let mut wanted: Vec<ObjectId> = vec![];
    references(&Object::Dictionary(s.dict.clone()), &mut wanted, 0);
    let mut seen = HashSet::new();
    while let Some(id) = wanted.pop() {
        if seen.insert(id) && seen.len() < 200 {
            if let Some(o) = doc.objects.get(&id) {
                references(o, &mut wanted, 0);
                mini.objects.insert(id, o.clone());
                mini.max_id = mini.max_id.max(id.0);
            }
        }
    }
    let image = mini.add_object(s);
    // Page sizes are limited to 14400 units.
    let unit = (14_000.0 / w.max(h) as f64).min(1.0);
    let (pw, ph) = (w as f64 * unit, h as f64 * unit);
    let content = format!("0 g {pw} 0 0 {ph} 0 0 cm /I Do");
    let content = mini.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
    let pages = mini.new_object_id();
    let page = mini.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => content,
        "MediaBox" => vec![0.into(), 0.into(), Object::Real(pw), Object::Real(ph)],
        "Resources" => dictionary! { "XObject" => dictionary! { "I" => image } } });
    mini.objects.insert(pages, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] }.into());
    let root = mini.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    mini.trailer.set("Root", root);
    let mut bytes = vec![];
    mini.save_to(&mut bytes).ok()?;
    let options = RenderOptions { scale: 1.0 / unit, annotations: false, antialias: false, ..Default::default() };
    let b = engine.open(Arc::new(bytes), None).ok()?.render(0, &options).ok()?;
    if (b.width as usize, b.height as usize) != (w, h) {
        return None;
    }
    Some(b.data.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect())
}

pub fn references(o: &Object, out: &mut Vec<ObjectId>, depth: usize) {
    if depth > 64 {
        return;
    }
    match o {
        Object::Reference(id) => out.push(*id),
        Object::Array(a) => a.iter().for_each(|o| references(o, out, depth + 1)),
        Object::Dictionary(d) => d.iter().for_each(|(_, o)| references(o, out, depth + 1)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, o)| references(o, out, depth + 1)),
        _ => {}
    }
}
