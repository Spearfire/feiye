//! Turning image files into image XObjects.

use crate::util::compressed;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};
use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};
use feiye_core::{Error, Result};
use feiye_doc::Tx;
use std::io::Cursor;

pub struct Picture {
    pub id: ObjectId,
    /// Pixels.
    pub width: f64,
    pub height: f64,
    /// Pixels per inch, when the file states it.
    pub dpi: Option<f64>,
}

pub fn is_image(bytes: &[u8]) -> bool {
    image::guess_format(bytes).is_ok()
}

fn unreadable(_: impl std::fmt::Display) -> Error {
    Error::Unsupported("This image could not be read. Use a PNG, JPEG, TIFF, BMP, GIF or WebP file.".into())
}

/// Adds the image. JPEGs keep their original data; transparency becomes a soft mask.
pub fn embed(tx: &mut Tx, bytes: &[u8]) -> Result<Picture> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(unreadable)?;
    let mut decoder = reader.into_decoder().map_err(unreadable)?;
    let jpeg = jpeg_facts(bytes);
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let dpi = stated_dpi(bytes);
    let (w, h) = decoder.dimensions();
    if turn == Orientation::NoTransforms {
        if let Some((components, adobe)) = jpeg {
            let mut d = image_dict(w, h, match components {
                1 => "DeviceGray",
                3 => "DeviceRGB",
                _ => "DeviceCMYK",
            });
            d.set("Filter", Object::Name(b"DCTDecode".to_vec()));
            if components == 4 && adobe {
                // Adobe stores CMYK inverted.
                d.set("Decode", [1, 0, 1, 0, 1, 0, 1, 0].map(Object::Integer).to_vec());
            }
            let id = tx.add(Stream::new(d, bytes.to_vec()).with_compression(false));
            return Ok(Picture { id, width: w as f64, height: h as f64, dpi });
        }
    }
    let mut img = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
    img.apply_orientation(turn);
    let (w, h) = (img.width(), img.height());
    let gray = !img.color().has_color();
    let mut mask = None;
    if img.color().has_alpha() {
        let alpha: Vec<u8> = img.to_rgba8().pixels().map(|p| p.0[3]).collect();
        if alpha.iter().any(|a| *a < 255) {
            mask = Some(tx.add(compressed(image_dict(w, h, "DeviceGray"), alpha)));
        }
    }
    let (space, data) = if gray { ("DeviceGray", img.to_luma8().into_raw()) } else { ("DeviceRGB", img.to_rgb8().into_raw()) };
    let mut d = image_dict(w, h, space);
    if let Some(m) = mask {
        d.set("SMask", m);
    }
    let id = if jpeg.is_some() {
        // A photo that had to be turned upright: lossless storage would be ten times larger.
        let color = if gray { image::ExtendedColorType::L8 } else { image::ExtendedColorType::Rgb8 };
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 93).encode(&data, w, h, color).map_err(unreadable)?;
        d.set("Filter", Object::Name(b"DCTDecode".to_vec()));
        tx.add(Stream::new(d, out).with_compression(false))
    } else {
        tx.add(compressed(d, data))
    };
    Ok(Picture { id, width: w as f64, height: h as f64, dpi })
}

fn image_dict(w: u32, h: u32, space: &str) -> Dictionary {
    dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
        "ColorSpace" => space, "BitsPerComponent" => 8,
    }
}

/// Component count and whether an Adobe marker is present, for 8-bit JPEGs a PDF can hold as is.
fn jpeg_facts(b: &[u8]) -> Option<(u8, bool)> {
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut adobe = false;
    let mut i = 2;
    while let Some(&[0xFF, marker, hi, lo]) = b.get(i..i + 4).and_then(|s| <&[u8; 4]>::try_from(s).ok()) {
        if marker == 0xFF {
            i += 1;
            continue;
        }
        match marker {
            0xEE => adobe |= b.get(i + 4..i + 9) == Some(b"Adobe"),
            0xC0..=0xC2 => {
                let (bits, components) = (*b.get(i + 4)?, *b.get(i + 9)?);
                return (bits == 8 && matches!(components, 1 | 3 | 4)).then_some((components, adobe));
            }
            0xC3..=0xCF if marker != 0xC4 && marker != 0xC8 && marker != 0xCC => return None,
            0xDA => return None,
            _ => {}
        }
        i += 2 + u16::from_be_bytes([hi, lo]) as usize;
    }
    None
}

/// Resolution from JFIF or PNG `pHYs`.
fn stated_dpi(b: &[u8]) -> Option<f64> {
    let dpi = if b.get(6..11) == Some(b"JFIF\0") {
        let v = u16::from_be_bytes([*b.get(14)?, *b.get(15)?]) as f64;
        match b.get(13)? {
            1 => v,
            2 => v * 2.54,
            _ => return None,
        }
    } else if b.starts_with(b"\x89PNG") {
        let at = b.windows(4).take(4096).position(|w| w == b"pHYs")? + 4;
        let v = u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as f64;
        (*b.get(at + 8)? == 1).then_some(v * 0.0254)?
    } else {
        return None;
    };
    (30.0..=2400.0).contains(&dpi).then_some(dpi)
}
