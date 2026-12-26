//! PNG and JPEG pictures for custom stamps and drawn signatures.

use ::image::{metadata::Orientation, ColorType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use base64::Engine;
use feiye_core::{Error, Result};
use feiye_doc::lopdf::{dictionary, ObjectId, Stream};
use feiye_doc::Tx;
use std::io::Cursor;

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pixels: Pixels,
}
enum Pixels {
    /// The file's own JPEG data, untouched. The flag marks grayscale.
    Jpeg(Vec<u8>, bool),
    Rgb(Vec<u8>, Option<Vec<u8>>),
}

pub fn from_base64(s: &str) -> Result<Picture> {
    let data = s.rsplit_once("base64,").map_or(s, |p| p.1);
    let compact: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(compact)
        .map_err(|_| Error::Invalid("The picture data is damaged.".into()))?;
    decode(bytes)
}

pub fn decode(bytes: Vec<u8>) -> Result<Picture> {
    let bad = |_| Error::Invalid("This picture cannot be read. Use a PNG or JPEG file.".into());
    let mut reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    let is_jpeg = reader.format() == Some(ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder().map_err(bad)?;
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let (width, height) = decoder.dimensions();
    let color = decoder.color_type();
    if is_jpeg && turn == Orientation::NoTransforms && jpeg_components(&bytes).is_some_and(|n| n == 1 || n == 3) {
        drop(decoder);
        return Ok(Picture { width, height, pixels: Pixels::Jpeg(bytes, color == ColorType::L8) });
    }
    let mut img = DynamicImage::from_decoder(decoder).map_err(bad)?;
    img.apply_orientation(turn);
    let (width, height) = (img.width(), img.height());
    let alpha = img.color().has_alpha().then(|| img.to_rgba8().pixels().map(|p| p.0[3]).collect::<Vec<u8>>());
    let alpha = alpha.filter(|a| a.iter().any(|v| *v != 255));
    Ok(Picture { width, height, pixels: Pixels::Rgb(img.to_rgb8().into_raw(), alpha) })
}

/// Colour channels according to the frame header. CMYK files need converting.
fn jpeg_components(b: &[u8]) -> Option<u8> {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        match b[i + 1] {
            0xFF => i += 1,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return Some(b[i + 9]),
            _ => i += 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize,
        }
    }
    None
}

impl Picture {
    pub fn embed(self, tx: &mut Tx) -> ObjectId {
        let mut d = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "BitsPerComponent" => 8,
            "Width" => self.width as i64, "Height" => self.height as i64, "ColorSpace" => "DeviceRGB" };
        match self.pixels {
            Pixels::Jpeg(data, gray) => {
                d.set("Filter", "DCTDecode");
                if gray {
                    d.set("ColorSpace", "DeviceGray");
                }
                tx.add(Stream::new(d, data).with_compression(false))
            }
            Pixels::Rgb(rgb, alpha) => {
                if let Some(a) = alpha {
                    let mut m = d.clone();
                    m.set("ColorSpace", "DeviceGray");
                    d.set("SMask", tx.add(deflated(m, a)));
                }
                tx.add(deflated(d, rgb))
            }
        }
    }
}

pub fn deflated(d: feiye_doc::lopdf::Dictionary, data: Vec<u8>) -> Stream {
    let mut s = Stream::new(d, data);
    // Failing to compress leaves the plain data in place, which is still valid.
    let _ = s.compress();
    s
}
