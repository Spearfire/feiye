//! Blur, pixelate and solid covers.
//!
//! The content below is destroyed exactly as by a redaction; the effect is a picture put in
//! its place. **Blur and pixelate are cosmetic.** Even a coarse mosaic can be matched against
//! guesses rendered the same way, so the picture is averaged over large cells, reduced to few
//! tones and roughened with random noise, except where there is nothing but one colour. For
//! secrets, use a redaction or a solid cover.

use crate::apply::{destroy, Regions};
use image::{imageops, imageops::FilterType, Rgb, RgbImage};
use serde::Deserialize;
use feiye_content::{append_to_page, Canvas, Layer, Paint};
use feiye_core::{Color, Error, Rect, Result};
use feiye_doc::lopdf::{dictionary, Stream};
use feiye_doc::{structure as st, WorkingDoc};
use feiye_render::{Engine, RenderOptions, Tile};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Blur,
    Pixelate,
    Blackout,
    Whiteout,
}

/// Smallest and largest cell, in points. Body text is about 5 points wide per letter.
const CELLS: (f64, f64) = (8.0, 36.0);
const TONES: f32 = 8.0;
const NOISE: f32 = 12.0;
/// Shades between the lightest and the darkest spot of a cell: up to the first it is empty, grain
/// of a scan included, and from the second on it is roughened in full.
const CONTRAST: (f32, f32) = (16.0, 64.0);

pub fn effect(w: &mut WorkingDoc, engine: &Arc<Engine>, page: usize, rect: Rect, effect: Effect, strength: u8) -> Result<()> {
    let doc = w.doc()?;
    let id = st::page(doc, page)?;
    let geometry = st::geometry(doc, id);
    let mut rect = rect
        .intersect(&geometry.crop)
        .filter(|r| r.width() >= 1.0 && r.height() >= 1.0)
        .ok_or_else(|| Error::Invalid("The selected area is too small or outside the page.".into()))?;
    let pictured = matches!(effect, Effect::Blur | Effect::Pixelate);
    if pictured {
        rect = whole_letters(engine, w, page, rect)?.intersect(&geometry.crop).unwrap_or(rect);
    }
    let before = w.display_bytes();
    let label = match effect {
        Effect::Blur => "Blur Area",
        Effect::Pixelate => "Pixelate Area",
        Effect::Blackout => "Black Out Area",
        Effect::Whiteout => "White Out Area",
    };
    destroy(w, engine, label, &Regions::from([(page, vec![rect])]), effect != Effect::Blackout, false, |tx, gone| {
        let mut c = Canvas::new();
        if !pictured {
            c.fill_color(if effect == Effect::Blackout { Color::BLACK } else { Color::WHITE }).rect(&rect).paint(Paint::Fill);
        } else {
            // An earlier effect that went completely was a little larger than this one.
            let near = rect.inflate(CELLS.1);
            let rect = gone.iter().filter(|g| near.union(g) == near).fold(rect, |all, g| all.union(g));
            let rect = rect.intersect(&geometry.crop).unwrap_or(rect);
            let strength = f64::from(strength.clamp(1, 100)) / 100.0;
            let cell = CELLS.0 + (CELLS.1 - CELLS.0) * strength;
            let p = scramble(engine, before, page, &geometry, &rect, cell, effect == Effect::Blur)?;
            let d = dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => p.width() as i64, "Height" => p.height() as i64,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 };
            let mut s = Stream::new(d, p.into_raw());
            let _ = s.compress();
            let image = tx.add(s);
            c.image(image, &rect);
        }
        append_to_page(tx, id, c, Layer::Over).map(|_| ())
    })
}

/// Letters are removed whole. The picture has to reach as far, or a white gap is left at its edge.
fn whole_letters(engine: &Arc<Engine>, w: &WorkingDoc, page: usize, rect: Rect) -> Result<Rect> {
    let text = engine.open(w.display_bytes(), None)?.text(page)?;
    let mut all = rect;
    for (c, b) in text.chars.iter().zip(&text.boxes) {
        let [x0, y0, x1, y1] = b.map(f64::from);
        if c.is_whitespace() || x1 <= x0 || y1 <= y0 {
            continue;
        }
        let letter = Rect::new(x0, y0, x1, y1);
        // The same share of a letter that gets it removed.
        let taken = rect.intersect(&letter).is_some_and(|o| {
            o.width() > 0.12 * letter.width().min(rect.width()) && o.height() > 0.2 * letter.height().min(rect.height())
        });
        if taken {
            all = all.union(&letter);
        }
    }
    Ok(all)
}

/// The region as it looks now, reduced to noisy cells of `cell` points.
fn scramble(
    engine: &Arc<Engine>,
    before: Arc<Vec<u8>>,
    page: usize,
    geometry: &feiye_core::PageGeometry,
    rect: &Rect,
    cell: f64,
    smooth: bool,
) -> Result<RgbImage> {
    // Upright in user space, whatever the page rotation.
    let turns = ((360 - geometry.rotate) / 90 % 4) as u8;
    let scale = 1.0f64.min(4000.0 / rect.width().max(rect.height())).max(0.05);
    let px = |v: f64| (v * scale).round() as i32;
    let tile = Tile {
        x: px(rect.x0 - geometry.crop.x0),
        y: px(geometry.crop.y1 - rect.y1),
        width: px(rect.width()).max(1) as u32,
        height: px(rect.height()).max(1) as u32,
    };
    let options = RenderOptions { scale, quarter_turns: turns, tile: Some(tile), ..Default::default() };
    let b = engine.open(before, None)?.render(page, &options)?;
    let rgb: Vec<u8> = b.data.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let img = RgbImage::from_raw(b.width, b.height, rgb).ok_or_else(|| Error::Pdf("The area could not be drawn.".into()))?;

    let count = |v: f64| (v / cell).round().max(1.0) as u32;
    let (nx, ny) = (count(rect.width()), count(rect.height()));
    let mut noise = vec![0u8; (nx * ny) as usize];
    getrandom::fill(&mut noise).map_err(|_| Error::Unsupported("No secure random numbers are available.".into()))?;
    let mut small = RgbImage::new(nx, ny);
    for y in 0..ny {
        for x in 0..nx {
            let range = |i: u32, n: u32, size: u32| (i * size / n, ((i + 1) * size / n).max(i * size / n + 1).min(size));
            let ((x0, x1), (y0, y1)) = (range(x, nx, img.width()), range(y, ny, img.height()));
            let mut sum = [0u64; 3];
            let mut n = 0u64;
            let (mut low, mut high) = ([255u8; 3], [0u8; 3]);
            for py in y0..y1 {
                for px in x0..x1 {
                    let p = img.get_pixel(px, py);
                    for i in 0..3 {
                        sum[i] += p[i] as u64;
                        (low[i], high[i]) = (low[i].min(p[i]), high[i].max(p[i]));
                    }
                    n += 1;
                }
            }
            let jitter = (noise[(y * nx + x) as usize] as f32 / 255.0 - 0.5) * 2.0 * NOISE;
            // An empty cell has nothing to hide. Changing its colour would only draw a box on the page.
            let contrast = (0..3).map(|i| high[i].saturating_sub(low[i])).max().map_or(0.0, f32::from);
            let rough = ((contrast - CONTRAST.0) / (CONTRAST.1 - CONTRAST.0)).clamp(0.0, 1.0);
            let tone = |s: u64| {
                let mean = s as f32 / n.max(1) as f32;
                let step = 255.0 / (TONES - 1.0);
                let hidden = (mean / step).round() * step + jitter;
                (mean + (hidden - mean) * rough).round().clamp(0.0, 255.0) as u8
            };
            small.put_pixel(x, y, Rgb(sum.map(tone)));
        }
    }
    let grow = |v: f64| ((v / 2.0).ceil() as u32).clamp(1, 1000);
    Ok(if smooth {
        imageops::resize(&small, grow(rect.width()).max(nx), grow(rect.height()).max(ny), FilterType::Gaussian)
    } else {
        imageops::resize(&small, nx * 4, ny * 4, FilterType::Nearest)
    })
}
