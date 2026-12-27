//! Picture files as PDF image objects.

use super::jpeg::Info;
use crate::encode::{self, Header, Pixels};
use image::{DynamicImage, ImageDecoder};
use lopdf::{dictionary, Dictionary, Object};
use feiye_core::{Error, Result};
use feiye_doc::structure as st;
use std::io::Cursor;
use std::path::Path;

/// Used when a file does not state its resolution.
const DEFAULT_DPI: f64 = 96.0;
const MAX_DECODED: u64 = 1 << 30;

pub struct Embedded {
    pub width: u32,
    pub height: u32,
    pub dpi: f64,
    /// EXIF orientation, 1 to 8.
    pub orientation: u8,
    pub dict: Dictionary,
    pub data: Vec<u8>,
    pub mask: Option<(Dictionary, Vec<u8>)>,
    pub icc: Option<Vec<u8>>,
}

pub fn load(path: &Path) -> Result<Vec<Embedded>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let bytes = std::fs::read(path).map_err(|e| Error::NotFound(format!("Cannot read {name}: {e}")))?;
    let unreadable = |e: &dyn std::fmt::Display| Error::Invalid(format!("{name} cannot be read as a picture ({e})."));
    if let Some(info) = Info::parse(&bytes).filter(|i| i.embeddable) {
        return Ok(vec![jpeg(info, bytes)]);
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return tiff(&bytes).map_err(|e| unreadable(&e));
    }
    if bytes.get(4..12).is_some_and(|b| b.starts_with(b"ftyphe") || b == b"ftypmif1") {
        return Err(Error::Unsupported(format!("{name} is a HEIC picture. Convert it to JPEG or PNG first.")));
    }
    let reader = image::ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
    let mut decoder = reader.into_decoder().map_err(|e| unreadable(&e))?;
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(MAX_DECODED);
    decoder.set_limits(limits).map_err(|e| unreadable(&e))?;
    let orientation = decoder.orientation().map_or(1, |o| o.to_exif());
    let icc = decoder.icc_profile().ok().flatten();
    let image = DynamicImage::from_decoder(decoder).map_err(|e| unreadable(&e))?;
    let dpi = png_dpi(&bytes).or_else(|| bmp_dpi(&bytes)).unwrap_or(DEFAULT_DPI);
    let mut e = decoded(image, dpi)?;
    e.orientation = orientation;
    let gray = e.dict.get(b"ColorSpace").and_then(Object::as_name).is_ok_and(|n| n == b"DeviceGray");
    e.icc = icc.filter(|p| p.get(16..20) == Some(if gray { b"GRAY" } else { b"RGB " }));
    Ok(vec![e])
}

fn jpeg(i: Info, data: Vec<u8>) -> Embedded {
    let space = match i.components {
        1 => "DeviceGray",
        3 => "DeviceRGB",
        _ => "DeviceCMYK",
    };
    let mut dict = image_dict(i.width, i.height, space, 8);
    dict.set("Filter", st::name_object("DCTDecode"));
    if i.components == 4 && i.adobe {
        dict.set("Decode", [1, 0, 1, 0, 1, 0, 1, 0].map(Object::Integer).to_vec());
    }
    Embedded {
        width: i.width,
        height: i.height,
        dpi: i.dpi.unwrap_or(DEFAULT_DPI),
        orientation: i.orientation,
        dict,
        data,
        mask: None,
        icc: i.icc,
    }
}

fn image_dict(w: u32, h: u32, space: &str, bits: i64) -> Dictionary {
    dictionary! {
    "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
    "ColorSpace" => space, "BitsPerComponent" => bits }
}

/// Compresses with PNG row filters, which PDF understands as predictor 15.
pub fn pack(h: &Header, data: Vec<u8>) -> Result<(Dictionary, Vec<u8>)> {
    let (space, colors, bits) = match h.pixels {
        Pixels::Mono => ("DeviceGray", 1, 1),
        Pixels::Gray => ("DeviceGray", 1, 8),
        _ => ("DeviceRGB", 3, 8),
    };
    let mut png = vec![];
    encode::png(&mut png, h, Box::new(std::iter::once(Ok(data))))?;
    let (mut out, mut at) = (vec![], 8);
    while let Some(head) = png.get(at..at + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if &head[4..] == b"IDAT" {
            out.extend_from_slice(png.get(at + 8..at + 8 + len).unwrap_or_default());
        }
        at += len + 12;
    }
    let mut d = image_dict(h.width, h.height, space, bits);
    d.set("Filter", st::name_object("FlateDecode"));
    d.set(
        "DecodeParms",
        dictionary! { "Predictor" => 15, "Colors" => colors, "BitsPerComponent" => bits, "Columns" => h.width as i64 },
    );
    Ok((d, out))
}

fn decoded(image: DynamicImage, dpi: f64) -> Result<Embedded> {
    let (width, height) = (image.width(), image.height());
    let header = |pixels| Header { width, height, pixels, dpi: 72.0 };
    let alpha = if image.color().has_alpha() {
        let a: Vec<u8> = image.to_luma_alpha8().pixels().map(|p| p.0[1]).collect();
        // An alpha channel that hides nothing only costs space.
        a.iter().any(|v| *v != 255).then_some(a)
    } else {
        None
    };
    let mask = alpha.map(|a| pack(&header(Pixels::Gray), a)).transpose()?;
    let (dict, data) = if image.color().has_color() {
        pack(&header(Pixels::Rgb), image.into_rgb8().into_raw())?
    } else {
        let luma = image.into_luma8().into_raw();
        // Decoders widen 1-bit scans to 8 bits. Going back is lossless, smaller, and keeps
        // later optimisation from treating line art as a photograph.
        if luma.iter().all(|v| matches!(v, 0 | 255)) {
            pack(&header(Pixels::Mono), bits(&luma, width as usize))?
        } else {
            pack(&header(Pixels::Gray), luma)?
        }
    };
    Ok(Embedded { width, height, dpi, orientation: 1, dict, data, mask, icc: None })
}

/// Black and white samples as rows of bits, 1 for white, each row starting on a new byte.
fn bits(luma: &[u8], width: usize) -> Vec<u8> {
    let byte = |c: &[u8]| c.iter().enumerate().fold(0, |b, (i, v)| b | (v & 0x80) >> i);
    luma.chunks(width.max(1)).flat_map(|row| row.chunks(8).map(byte)).collect()
}

fn valid_dpi(ppm: u32) -> Option<f64> {
    Some((ppm as f64 * 0.0254 * 100.0).round() / 100.0).filter(|d| (10.0..=10_000.0).contains(d))
}

fn png_dpi(b: &[u8]) -> Option<f64> {
    if !b.starts_with(b"\x89PNG") {
        return None;
    }
    let at = b.get(..b.len().min(1 << 20))?.windows(4).position(|w| w == b"pHYs")? + 4;
    let v = b.get(at..at + 9)?;
    if v[8] == 1 {
        valid_dpi(u32::from_be_bytes([v[0], v[1], v[2], v[3]]))
    } else {
        None
    }
}

fn bmp_dpi(b: &[u8]) -> Option<f64> {
    if !b.starts_with(b"BM") {
        return None;
    }
    valid_dpi(u32::from_le_bytes(b.get(38..42)?.try_into().ok()?))
}

/// Every page of a TIFF. 1-bit scans stay 1-bit.
fn tiff(bytes: &[u8]) -> Result<Vec<Embedded>> {
    use tiff::decoder::{Decoder, DecodingResult, Limits};
    use tiff::tags::Tag;
    use tiff::ColorType;
    let bad = |e: tiff::TiffError| match e {
        tiff::TiffError::UnsupportedError(_) => Error::Unsupported("this kind of TIFF is not supported".into()),
        e => Error::Invalid(e.to_string()),
    };
    let mut limits = Limits::default();
    limits.decoding_buffer_size = MAX_DECODED as usize;
    let mut d = Decoder::new(Cursor::new(bytes)).map_err(bad)?.with_limits(limits);
    let mut out = vec![];
    loop {
        let (width, height) = d.dimensions().map_err(bad)?;
        let color = d.colortype().map_err(bad)?;
        let number = |d: &mut Decoder<_>, t| d.find_tag_unsigned::<u32>(t).ok().flatten();
        let unit = number(&mut d, Tag::ResolutionUnit).unwrap_or(2);
        let x = d.find_tag(Tag::XResolution).ok().flatten().and_then(|v| match v {
            tiff::decoder::ifd::Value::Rational(a, b) if b > 0 => Some(a as f64 / b as f64),
            _ => None,
        });
        let dpi = match unit {
            2 => x,
            3 => x.map(|v| v * 2.54),
            _ => None,
        };
        let dpi = dpi.filter(|d| (10.0..=10_000.0).contains(d)).unwrap_or(DEFAULT_DPI);
        let orientation = number(&mut d, Tag::Orientation).filter(|o| (1..=8).contains(o)).unwrap_or(1) as u8;
        let data = match d.read_image().map_err(bad)? {
            DecodingResult::U8(v) => v,
            DecodingResult::U16(v) => v.iter().map(|x| (x >> 8) as u8).collect(),
            _ => return Err(Error::Unsupported("this kind of TIFF is not supported".into())),
        };
        let mut e = match color {
            ColorType::Gray(1) => {
                let h = Header { width, height, pixels: Pixels::Mono, dpi };
                if data.len() < h.row_bytes() * height as usize {
                    return Err(Error::Invalid("it is incomplete".into()));
                }
                let (dict, data) = pack(&h, data)?;
                Embedded { width, height, dpi, orientation, dict, data, mask: None, icc: None }
            }
            _ => {
                let image = match color {
                    ColorType::Gray(8 | 16) => image::GrayImage::from_raw(width, height, data).map(DynamicImage::from),
                    ColorType::GrayA(8 | 16) => {
                        image::GrayAlphaImage::from_raw(width, height, data).map(DynamicImage::from)
                    }
                    ColorType::RGB(8 | 16) | ColorType::YCbCr(8) => {
                        image::RgbImage::from_raw(width, height, data).map(DynamicImage::from)
                    }
                    ColorType::RGBA(8 | 16) => image::RgbaImage::from_raw(width, height, data).map(DynamicImage::from),
                    ColorType::CMYK(8) => {
                        let rgb = data.chunks_exact(4).flat_map(|p| {
                            let v = |i: usize| p[i] as f64 / 255.0;
                            let c = crate::colorspace::cmyk(v(0), v(1), v(2), v(3));
                            [c.r, c.g, c.b]
                        });
                        image::RgbImage::from_raw(width, height, rgb.collect()).map(DynamicImage::from)
                    }
                    _ => return Err(Error::Unsupported("this kind of TIFF is not supported".into())),
                };
                decoded(image.ok_or_else(|| Error::Invalid("it is incomplete".into()))?, dpi)?
            }
        };
        e.orientation = orientation;
        out.push(e);
        if !d.more_images() {
            return Ok(out);
        }
        if out.len() >= 10_000 {
            return Err(Error::Invalid("it has too many pages".into()));
        }
        d.next_image().map_err(bad)?;
    }
}
