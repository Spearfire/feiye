//! What a signature looks like on the page.
//!
//! The picture proves nothing, so it never contains a tick mark or anything else that could
//! be mistaken for a verification result.

use base64::Engine;
use image::{imageops::FilterType, DynamicImage, GenericImageView, ImageReader, Limits};
use serde::Deserialize;
use feiye_content::{Align, Canvas, Font};
use feiye_core::{Color, Error, Matrix, Rect, Result};
use feiye_doc::lopdf::{dictionary, Object, ObjectId, Stream};
use feiye_doc::Tx;
use std::io::Cursor;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub show_name: bool,
    pub show_date: bool,
    pub show_reason: bool,
    pub show_location: bool,
    pub show_dn: bool,
    /// "Reason: …" instead of just the reason.
    pub show_labels: bool,
    pub image_path: Option<PathBuf>,
    /// Base64 PNG or JPEG, with or without a `data:` prefix.
    pub image_data: Option<String>,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            show_name: true,
            show_date: true,
            show_reason: true,
            show_location: true,
            show_dn: false,
            show_labels: true,
            image_path: None,
            image_data: None,
        }
    }
}

pub struct Details<'a> {
    pub name: &'a str,
    pub dn: &'a str,
    pub date: &'a str,
    pub reason: Option<&'a str>,
    pub location: Option<&'a str>,
}

const MAX_PICTURE: u32 = 1200;

impl Appearance {
    pub(crate) fn picture(&self) -> Result<Option<DynamicImage>> {
        let unusable = |_| Error::Invalid("The signature image could not be read. Use a PNG or JPEG file.".into());
        let bytes = if let Some(d) = self.image_data.as_deref().filter(|d| !d.is_empty()) {
            let d = d.split_once("base64,").map_or(d, |x| x.1);
            base64::engine::general_purpose::STANDARD
                .decode(d.trim())
                .map_err(|_| Error::Invalid("The signature image could not be read. Use a PNG or JPEG file.".into()))?
        } else if let Some(p) = &self.image_path {
            std::fs::read(p).map_err(|_| Error::NotFound(format!("The signature image {} cannot be found.", p.display())))?
        } else {
            return Ok(None);
        };
        let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(20_000);
        limits.max_image_height = Some(20_000);
        limits.max_alloc = Some(512 << 20);
        reader.limits(limits);
        let img = reader.decode().map_err(unusable)?;
        Ok(Some(if img.width().max(img.height()) > MAX_PICTURE {
            img.resize(MAX_PICTURE, MAX_PICTURE, FilterType::Lanczos3)
        } else {
            img
        }))
    }

    fn lines(&self, d: &Details) -> String {
        let label = |l: &str, v: &str| if self.show_labels { format!("{l}{v}") } else { v.to_string() };
        let mut out = vec![];
        if self.show_name {
            out.push(label("Digitally signed by ", d.name));
        }
        if self.show_dn {
            out.push(label("DN: ", d.dn));
        }
        for (on, l, v) in [(self.show_reason, "Reason: ", d.reason), (self.show_location, "Location: ", d.location)] {
            if let Some(v) = v.filter(|v| on && !v.trim().is_empty()) {
                out.push(label(l, v));
            }
        }
        if self.show_date {
            out.push(label("Date: ", d.date));
        }
        out.join("\n")
    }

    /// Draws into a form that sits upright on a page turned by `rotate` degrees.
    pub(crate) fn draw(&self, tx: &mut Tx, rect: &Rect, rotate: i32, d: &Details) -> Result<ObjectId> {
        let (w, h) = if rotate % 180 == 0 { (rect.width(), rect.height()) } else { (rect.height(), rect.width()) };
        let area = Rect::new(0.0, 0.0, w, h);
        let pad = (w.min(h) * 0.06).min(6.0);
        let inner = area.inflate(-pad);
        let text = self.lines(d);
        let picture = self.picture()?;
        let mut c = Canvas::new();

        let graphic = picture.is_some() || self.show_name;
        let wide = w >= h * 1.2;
        let (left, right) = match (graphic, text.is_empty()) {
            (_, true) => (inner, None),
            (false, false) => (Rect::default(), Some(inner)),
            (true, false) if wide => {
                let x = inner.x0 + inner.width() * 0.45;
                (Rect::new(inner.x0, inner.y0, x - pad, inner.y1), Some(Rect::new(x + pad, inner.y0, inner.x1, inner.y1)))
            }
            (true, false) => {
                let y = inner.y0 + inner.height() * 0.5;
                (Rect::new(inner.x0, y + pad, inner.x1, inner.y1), Some(Rect::new(inner.x0, inner.y0, inner.x1, y - pad)))
            }
        };
        if let Some(img) = &picture {
            let k = (left.width() / img.width() as f64).min(left.height() / img.height() as f64);
            let (iw, ih) = (img.width() as f64 * k, img.height() as f64 * k);
            let (x, y) = (left.x0 + (left.width() - iw) / 2.0, left.y0 + (left.height() - ih) / 2.0);
            let id = embed(tx, img)?;
            c.image(id, &Rect::new(x, y, x + iw, y + ih));
        } else if graphic {
            c.fill_color(Color::BLACK);
            fit(&mut c, &left, d.name, 28.0, Align::Center);
        }
        if let Some(r) = right {
            c.fill_color(Color::BLACK);
            fit(&mut c, &r, &text, 11.0, Align::Left);
        }
        Ok(c.into_form(tx, &area, &Matrix::rotate(rotate as f64)))
    }
}

/// Largest size at which the text fits, vertically centred.
fn fit(c: &mut Canvas, area: &Rect, text: &str, largest: f64, align: Align) {
    const LEADING: f64 = 1.18;
    let widest_word = |size: f64| text.split_whitespace().map(|w| Font::SANS.width(size, w)).fold(0.0, f64::max);
    let mut size = largest;
    let mut height = f64::MAX;
    while size >= 1.0 {
        height = Font::SANS.wrap(size, text, area.width().max(1.0)).len() as f64 * size * LEADING;
        if height <= area.height() && (widest_word(size) <= area.width() || size < 4.0) {
            break;
        }
        size *= 0.93;
    }
    let slack = ((area.height() - height) / 2.0).max(0.0);
    let r = Rect::new(area.x0, area.y0, area.x1, area.y1 - slack);
    c.paragraph(Font::SANS, size, size * LEADING, &r, align, text);
}

fn embed(tx: &mut Tx, img: &DynamicImage) -> Result<ObjectId> {
    let (w, h) = img.dimensions();
    let rgba = img.to_rgba8();
    let mut stream = |cs: &str, data: Vec<u8>, mask: Option<ObjectId>| -> ObjectId {
        let mut d = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
            "ColorSpace" => cs, "BitsPerComponent" => 8 };
        if let Some(m) = mask {
            d.set("SMask", Object::Reference(m));
        }
        let mut s = Stream::new(d, data);
        let _ = s.compress();
        tx.add(s)
    };
    let mask = rgba.pixels().any(|p| p[3] != 255).then(|| rgba.pixels().map(|p| p[3]).collect::<Vec<u8>>());
    let mask = mask.map(|m| stream("DeviceGray", m, None));
    Ok(stream("DeviceRGB", rgba.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect(), mask))
}
