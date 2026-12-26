//! Image encoders fed with bands of rows, top to bottom.

use feiye_core::{Error, Result};
use std::cell::RefCell;
use std::io::{Seek, SeekFrom, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pixels {
    Rgb,
    Rgba,
    Gray,
    /// One bit per pixel, rows padded to bytes, 1 = white.
    Mono,
}

#[derive(Debug, Clone, Copy)]
pub struct Header {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
    pub dpi: f64,
}

impl Header {
    pub fn row_bytes(&self) -> usize {
        let w = self.width as usize;
        match self.pixels {
            Pixels::Rgb => w * 3,
            Pixels::Rgba => w * 4,
            Pixels::Gray => w,
            Pixels::Mono => w.div_ceil(8),
        }
    }
}

type Rows<'a> = Box<dyn Iterator<Item = Result<Vec<u8>>> + 'a>;

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Io(std::io::Error::other(e.to_string()))
}

// ---- pixel conversion -----------------------------------------------------

pub fn rgba_to_rgb(mut d: Vec<u8>) -> Vec<u8> {
    let n = d.len() / 4;
    for i in 1..n {
        d.copy_within(i * 4..i * 4 + 3, i * 3);
    }
    d.truncate(n * 3);
    d
}

pub fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 19595 + g as u32 * 38470 + b as u32 * 7471 + 0x8000) >> 16) as u8
}

pub fn rgba_to_gray(mut d: Vec<u8>) -> Vec<u8> {
    let n = d.len() / 4;
    for i in 0..n {
        d[i] = luma(d[i * 4], d[i * 4 + 1], d[i * 4 + 2]);
    }
    d.truncate(n);
    d
}

/// Floyd-Steinberg error diffusion in alternating directions. Holds one row of errors, so
/// bands join without a seam.
pub struct Dither {
    width: usize,
    /// Error carried into the next row, with one spare cell on each side; 16ths of a level.
    next: Vec<i32>,
    leftwards: bool,
}

impl Dither {
    pub fn new(width: u32) -> Dither {
        Dither { width: width as usize, next: vec![0; width as usize + 2], leftwards: false }
    }

    pub fn pack(&mut self, gray: &[u8]) -> Vec<u8> {
        let w = self.width;
        let stride = w.div_ceil(8);
        let mut out = vec![0u8; stride * (gray.len() / w.max(1))];
        let mut below = vec![0i32; w + 2];
        for (row, bits) in gray.chunks_exact(w).zip(out.chunks_exact_mut(stride)) {
            let mut ahead = 0;
            let step: isize = if self.leftwards { -1 } else { 1 };
            for k in 0..w {
                let x = if self.leftwards { w - 1 - k } else { k };
                let v = row[x] as i32 * 16 + self.next[x + 1] + ahead;
                let white = v >= 128 * 16;
                if white {
                    bits[x / 8] |= 0x80 >> (x % 8);
                }
                let e = (v - if white { 255 * 16 } else { 0 }) / 16;
                ahead = e * 7;
                let at = (x + 1) as isize;
                below[(at - step) as usize] += e * 3;
                below[at as usize] += e * 5;
                below[(at + step) as usize] += e;
            }
            std::mem::swap(&mut self.next, &mut below);
            below.fill(0);
            self.leftwards = !self.leftwards;
        }
        out
    }
}

fn unpack(bits: &[u8], width: usize) -> Vec<u8> {
    let stride = width.div_ceil(8);
    let mut out = Vec::with_capacity(bits.len() / stride.max(1) * width);
    for row in bits.chunks_exact(stride) {
        out.extend((0..width).map(|x| if row[x / 8] & (0x80 >> (x % 8)) != 0 { 255 } else { 0 }));
    }
    out
}

// ---- PNG ------------------------------------------------------------------

pub fn png(w: impl Write, h: &Header, rows: Rows) -> Result<()> {
    let mut e = png::Encoder::new(w, h.width, h.height);
    e.set_color(match h.pixels {
        Pixels::Rgb => png::ColorType::Rgb,
        Pixels::Rgba => png::ColorType::Rgba,
        Pixels::Gray | Pixels::Mono => png::ColorType::Grayscale,
    });
    e.set_depth(if h.pixels == Pixels::Mono { png::BitDepth::One } else { png::BitDepth::Eight });
    if h.pixels == Pixels::Mono {
        e.set_compression(png::Compression::Balanced);
        // Filters work on bytes and only hurt packed bits.
        e.set_filter(png::Filter::NoFilter);
    } else {
        e.set_compression(png::Compression::Fast);
        e.set_filter(png::Filter::Adaptive);
    }
    let ppm = (h.dpi / 0.0254).round() as u32;
    e.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
    let mut writer = e.write_header().map_err(failed)?;
    let mut s = writer.stream_writer_with_size(1 << 16).map_err(failed)?;
    for band in rows {
        s.write_all(&band?)?;
    }
    s.finish().map_err(failed)?;
    writer.finish().map_err(failed)
}

// ---- JPEG -----------------------------------------------------------------

/// Lets the encoder pull rows while pages are still being drawn.
struct RowFeed<'a> {
    header: &'a Header,
    state: RefCell<FeedState<'a>>,
}
struct FeedState<'a> {
    rows: Rows<'a>,
    band: Vec<u8>,
    /// First row in `band`.
    start: usize,
    error: Option<Error>,
}

impl jpeg_encoder::ImageBuffer for &RowFeed<'_> {
    fn get_jpeg_color_type(&self) -> jpeg_encoder::JpegColorType {
        match self.header.pixels {
            Pixels::Rgb | Pixels::Rgba => jpeg_encoder::JpegColorType::Ycbcr,
            _ => jpeg_encoder::JpegColorType::Luma,
        }
    }
    fn width(&self) -> u16 {
        self.header.width as u16
    }
    fn height(&self) -> u16 {
        self.header.height as u16
    }
    fn fill_buffers(&self, y: u16, out: &mut [Vec<u8>; 4]) {
        let mut s = self.state.borrow_mut();
        let w = self.header.width as usize;
        let channels = match self.header.pixels {
            Pixels::Rgb => 3,
            Pixels::Rgba => 4,
            _ => 1,
        };
        let row = w * channels;
        while s.error.is_none() && y as usize >= s.start + s.band.len() / row {
            s.start += s.band.len() / row;
            match s.rows.next() {
                Some(Ok(b)) => s.band = if self.header.pixels == Pixels::Mono { unpack(&b, w) } else { b },
                Some(Err(e)) => s.error = Some(e),
                None => s.error = Some(Error::Pdf("The page ended early.".into())),
            }
        }
        if s.error.is_some() {
            // The encoder cannot stop half way; it gets blank rows and the error is raised after.
            for b in out.iter_mut().take(if channels == 1 { 1 } else { 3 }) {
                b.extend(std::iter::repeat_n(128, w));
            }
            return;
        }
        let at = (y as usize - s.start) * row;
        let line = &s.band[at..at + row];
        if channels == 1 {
            out[0].extend_from_slice(line);
            return;
        }
        let [a, b, c, _] = out;
        for p in line.chunks_exact(channels) {
            let (y, cb, cr) = jpeg_encoder::rgb_to_ycbcr(p[0], p[1], p[2]);
            a.push(y);
            b.push(cb);
            c.push(cr);
        }
    }
}

pub fn jpeg(w: impl Write, h: &Header, quality: u8, rows: Rows) -> Result<()> {
    if h.width > 65_535 || h.height > 65_535 {
        return Err(Error::Invalid("JPEG stops at 65,535 pixels per side.".into()));
    }
    let state = RefCell::new(FeedState { rows, band: vec![], start: 0, error: None });
    let feed = RowFeed { header: h, state };
    let quality = quality.clamp(1, 100);
    let mut e = jpeg_encoder::Encoder::new(w, quality);
    e.set_density(jpeg_encoder::PixelDensity::dpi(h.dpi.round().clamp(1.0, 65535.0) as u16));
    // Halved colour resolution blurs coloured text, so only low qualities use it.
    e.set_sampling_factor(if quality >= 80 {
        jpeg_encoder::SamplingFactor::F_1_1
    } else {
        jpeg_encoder::SamplingFactor::F_2_2
    });
    e.encode_image(&feed).map_err(failed)?;
    match feed.state.into_inner().error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Whole picture in memory to JPEG. `pixels` is RGB or gray.
pub fn jpeg_bytes(h: &Header, quality: u8, data: Vec<u8>) -> Result<Vec<u8>> {
    let mut out = vec![];
    jpeg(&mut out, h, quality, Box::new(std::iter::once(Ok(data))))?;
    Ok(out)
}

// ---- BMP ------------------------------------------------------------------

fn bmp_layout(h: &Header) -> (u64, u32, u16) {
    let (bits, palette) = match h.pixels {
        Pixels::Rgb | Pixels::Rgba => (24u16, 0u32),
        Pixels::Gray => (8, 256),
        Pixels::Mono => (1, 2),
    };
    ((h.width as u64 * bits as u64).div_ceil(32) * 4, palette, bits)
}

pub fn bmp_size(h: &Header) -> u64 {
    let (stride, palette, _) = bmp_layout(h);
    54 + palette as u64 * 4 + stride * h.height as u64
}

/// Rows are stored bottom-up, so every band is written at its final place.
pub fn bmp(mut w: impl Write + Seek, h: &Header, rows: Rows) -> Result<()> {
    let (stride, palette, bits) = bmp_layout(h);
    let start = 54 + palette as u64 * 4;
    let ppm = (h.dpi / 0.0254).round() as u32;
    w.write_all(b"BM")?;
    for v in [bmp_size(h) as u32, 0, start as u32, 40, h.width, h.height] {
        w.write_all(&v.to_le_bytes())?;
    }
    w.write_all(&1u16.to_le_bytes())?;
    w.write_all(&bits.to_le_bytes())?;
    for v in [0, (stride * h.height as u64) as u32, ppm, ppm, palette, 0] {
        w.write_all(&v.to_le_bytes())?;
    }
    for i in 0..palette {
        let v = (i * 255 / (palette - 1)) as u8;
        w.write_all(&[v, v, v, 0])?;
    }
    let row = h.row_bytes();
    let mut left = h.height as u64;
    for band in rows {
        let mut band = band?;
        let count = (band.len() / row) as u64;
        left = left.checked_sub(count).ok_or_else(|| failed("too many rows"))?;
        if bits == 24 {
            band.chunks_exact_mut(3).for_each(|p| p.swap(0, 2));
        }
        w.seek(SeekFrom::Start(start + left * stride))?;
        let pad = vec![0u8; stride as usize - row];
        for line in band.chunks_exact(row).rev() {
            w.write_all(line)?;
            w.write_all(&pad)?;
        }
    }
    Ok(())
}

// ---- WebP -----------------------------------------------------------------

/// Lossless WebP. The format needs the whole picture; callers check the size first.
pub fn webp(w: impl Write, h: &Header, rows: Rows) -> Result<()> {
    use image::ExtendedColorType as C;
    use image::ImageEncoder;
    let mut data = Vec::with_capacity(h.row_bytes() * h.height as usize);
    for b in rows {
        data.extend(b?);
    }
    let color = match h.pixels {
        Pixels::Rgb => C::Rgb8,
        Pixels::Rgba => C::Rgba8,
        Pixels::Gray => C::L8,
        Pixels::Mono => {
            data = unpack(&data, h.width as usize);
            C::L8
        }
    };
    let e = image::codecs::webp::WebPEncoder::new_lossless(w);
    e.write_image(&data, h.width, h.height, color).map_err(failed)
}

// ---- TIFF -----------------------------------------------------------------

/// Compresses one strip: CCITT Group 4 for 1-bit pages, Deflate with a predictor otherwise.
pub fn tiff_strip(h: &Header, mut data: Vec<u8>) -> Result<Vec<u8>> {
    let row = h.row_bytes();
    if h.pixels == Pixels::Mono && fits_fax(h) {
        let mut e = fax::encoder::Encoder::new(fax::VecWriter::new());
        for line in data.chunks_exact(row) {
            let bits = (0..h.width as usize).map(|x| match line[x / 8] & (0x80 >> (x % 8)) {
                0 => fax::Color::Black,
                _ => fax::Color::White,
            });
            let Ok(()) = e.encode_line(bits, h.width as u16);
        }
        let Ok(w) = e.finish();
        return Ok(w.finish());
    }
    let step = match h.pixels {
        Pixels::Rgb => 3,
        Pixels::Rgba => 4,
        Pixels::Gray => 1,
        Pixels::Mono => 0,
    };
    if step > 0 {
        for line in data.chunks_exact_mut(row) {
            for i in (step..row).rev() {
                line[i] = line[i].wrapping_sub(line[i - step]);
            }
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::with_capacity(data.len() / 4), flate2::Compression::new(6));
    z.write_all(&data)?;
    Ok(z.finish()?)
}

fn fits_fax(h: &Header) -> bool {
    h.width <= u16::MAX as u32
}

/// Little-endian classic TIFF with any number of pages.
pub struct Tiff<W: Write + Seek> {
    w: W,
    at: u64,
    /// Where the offset of the next directory goes.
    link: u64,
}

impl<W: Write + Seek> Tiff<W> {
    pub fn new(mut w: W) -> Result<Self> {
        w.write_all(b"II*\0\0\0\0\0")?;
        Ok(Tiff { w, at: 8, link: 4 })
    }

    fn put(&mut self, data: &[u8]) -> Result<u32> {
        if self.at + data.len() as u64 > u32::MAX as u64 {
            return Err(Error::Invalid(
                "TIFF files stop at 4 GB. Export fewer pages, one file per page, or a lower resolution.".into(),
            ));
        }
        let at = self.at as u32;
        self.w.write_all(data)?;
        self.at += data.len() as u64;
        Ok(at)
    }

    /// Writes compressed strip data; returns `(offset, length)` for [`Tiff::directory`].
    pub fn strip(&mut self, data: &[u8]) -> Result<(u32, u32)> {
        Ok((self.put(data)?, data.len() as u32))
    }

    pub fn page(&mut self, h: &Header, rows_per_strip: u32, strips: Vec<Vec<u8>>) -> Result<()> {
        let placed = strips.iter().map(|s| self.strip(s)).collect::<Result<Vec<_>>>()?;
        self.directory(h, rows_per_strip, &placed)
    }

    /// Ends a page whose strips are already written.
    pub fn directory(&mut self, h: &Header, rows_per_strip: u32, strips: &[(u32, u32)]) -> Result<()> {
        const SHORT: u16 = 3;
        const LONG: u16 = 4;
        const RATIONAL: u16 = 5;
        let (samples, bits, photometric) = match h.pixels {
            Pixels::Rgb => (3u16, 8u16, 2u32),
            Pixels::Rgba => (4, 8, 2),
            Pixels::Gray => (1, 8, 1),
            // Group 4 stores black runs, so 0 is white there.
            Pixels::Mono => (1, 1, if fits_fax(h) { 0 } else { 1 }),
        };
        let compression = if h.pixels == Pixels::Mono && fits_fax(h) { 4 } else { 8 };
        let longs = |v: Vec<u32>| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let shorts = |v: Vec<u16>| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let n = strips.len() as u32;
        let dpi = longs(vec![(h.dpi * 100.0).round() as u32, 100]);
        let mut tags: Vec<(u16, u16, u32, Vec<u8>)> = vec![
            (254, LONG, 1, longs(vec![if self.link == 4 { 0 } else { 2 }])),
            (256, LONG, 1, longs(vec![h.width])),
            (257, LONG, 1, longs(vec![h.height])),
            (258, SHORT, samples as u32, shorts(vec![bits; samples as usize])),
            (259, SHORT, 1, longs(vec![compression])),
            (262, SHORT, 1, longs(vec![photometric])),
            (273, LONG, n, longs(strips.iter().map(|s| s.0).collect())),
            (277, SHORT, 1, longs(vec![samples as u32])),
            (278, LONG, 1, longs(vec![rows_per_strip])),
            (279, LONG, n, longs(strips.iter().map(|s| s.1).collect())),
            (282, RATIONAL, 1, dpi.clone()),
            (283, RATIONAL, 1, dpi),
            (296, SHORT, 1, longs(vec![2])),
        ];
        if h.pixels != Pixels::Mono {
            tags.push((317, SHORT, 1, longs(vec![2])));
        }
        if h.pixels == Pixels::Rgba {
            tags.push((338, SHORT, 1, longs(vec![2])));
        }
        let mut entries = vec![];
        for (tag, kind, count, data) in &tags {
            entries.extend(tag.to_le_bytes());
            entries.extend(kind.to_le_bytes());
            entries.extend(count.to_le_bytes());
            if data.len() <= 4 {
                let mut v = data.clone();
                v.resize(4, 0);
                entries.extend(v);
            } else {
                if self.at % 2 == 1 {
                    self.put(&[0])?;
                }
                entries.extend(self.put(data)?.to_le_bytes());
            }
        }
        if self.at % 2 == 1 {
            self.put(&[0])?;
        }
        let here = self.put(&(tags.len() as u16).to_le_bytes())?;
        self.put(&entries)?;
        let next_link = self.at;
        self.put(&[0; 4])?;
        self.w.seek(SeekFrom::Start(self.link))?;
        self.w.write_all(&here.to_le_bytes())?;
        self.w.seek(SeekFrom::Start(self.at))?;
        self.link = next_link;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dithering_keeps_the_average_and_leaves_pure_tones_alone() {
        for level in [0u8, 64, 128, 200, 255] {
            let bits = Dither::new(64).pack(&vec![level; 64 * 64]);
            let white: u32 = bits.iter().map(|b| b.count_ones()).sum();
            assert!((white as f64 / 4096.0 - level as f64 / 255.0).abs() < 0.02, "{level}: {white}");
        }
    }
}
