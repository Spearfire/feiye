//! Pages to image files.
//!
//! Pages are drawn in horizontal bands and every band goes to disk before the next few are
//! drawn, so a 2400 dpi poster needs no more memory than a thumbnail sheet. Only drawing holds
//! the engine lock; conversion and compression run on other cores meanwhile.

use crate::files::{self, Outputs};
use crate::parallel::{self, ordered};
use crate::encode::{self, Header, Pixels};
use crate::Progress;
use serde::Deserialize;
use feiye_core::{Error, Result};
use feiye_render::{RenderDoc, RenderOptions, Tile};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

/// Pixels drawn at once.
const BAND_PIXELS: usize = 4_000_000;
/// Formats that need the whole picture in memory stop here.
const MAX_WHOLE: usize = 100_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    Png,
    #[serde(alias = "jpeg")]
    Jpg,
    #[serde(alias = "tif")]
    Tiff,
    Webp,
    Bmp,
}

impl ImageFormat {
    fn ext(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpg => "jpg",
            ImageFormat::Tiff => "tif",
            ImageFormat::Webp => "webp",
            ImageFormat::Bmp => "bmp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageColor {
    #[default]
    Rgb,
    Gray,
    Mono,
}

#[derive(Debug, Clone)]
pub struct ImageExport {
    pub format: ImageFormat,
    /// File name pattern with `{name}` and `{page}`.
    pub pattern: String,
    /// Replaces `{name}`.
    pub name: String,
    pub dpi: f64,
    pub color: ImageColor,
    pub quality: u8,
    pub multipage: bool,
    pub transparent: bool,
    pub annotations: bool,
}

/// One page at a fixed resolution, readable in bands of rows from top to bottom.
pub(crate) struct Raster<'a> {
    doc: &'a RenderDoc,
    page: usize,
    options: RenderOptions,
    pub header: Header,
    band: u32,
}

impl<'a> Raster<'a> {
    pub fn new(doc: &'a RenderDoc, page: usize, dpi: f64, pixels: Pixels, annotations: bool) -> Result<Raster<'a>> {
        if !(1.0..=9600.0).contains(&dpi) {
            return Err(Error::Invalid("Choose a resolution between 1 and 9600 dpi.".into()));
        }
        let scale = dpi / 72.0;
        let (w, h) = doc.page_size(page)?;
        if w.max(h) * scale > 200_000.0 {
            return Err(too_big(page, "Choose a lower resolution."));
        }
        let options = RenderOptions { scale, annotations, transparent: pixels == Pixels::Rgba, ..Default::default() };
        let (width, height) = doc.output_size(page, &options)?;
        let band = (BAND_PIXELS / width as usize).clamp(16, height.max(16) as usize) as u32;
        Ok(Raster { doc, page, options, header: Header { width, height, pixels, dpi }, band })
    }
    pub fn bands(&self) -> usize {
        self.header.height.div_ceil(self.band) as usize
    }
    pub fn band_rows(&self) -> u32 {
        self.band
    }
    /// Rows `index * band_rows ..` as packed RGB, RGBA or gray (mono pages are dithered later,
    /// because dithering carries errors from one row to the next).
    pub fn band(&self, index: usize) -> Result<Vec<u8>> {
        let y = index as u32 * self.band;
        let height = self.band.min(self.header.height - y);
        let tile = Tile { x: 0, y: y as i32, width: self.header.width, height };
        let bmp = self.doc.render(self.page, &RenderOptions { tile: Some(tile), ..self.options.clone() })?;
        Ok(match self.header.pixels {
            Pixels::Rgba => bmp.data,
            Pixels::Rgb => encode::rgba_to_rgb(bmp.data),
            Pixels::Gray | Pixels::Mono => encode::rgba_to_gray(bmp.data),
        })
    }
    /// All rows in the final pixel format.
    pub fn rows(&'a self) -> Box<dyn Iterator<Item = Result<Vec<u8>>> + 'a> {
        let plain = (0..self.bands()).map(|i| self.band(i));
        if self.header.pixels != Pixels::Mono {
            return Box::new(plain);
        }
        let mut dither = encode::Dither::new(self.header.width);
        Box::new(plain.map(move |b| Ok(dither.pack(&b?))))
    }
}

fn too_big(page: usize, advice: &str) -> Error {
    Error::Invalid(format!("Page {} would be too large at this resolution. {advice}", page + 1))
}

/// Writes the chosen pages into `dir` and returns the files in page order.
pub fn export_images(
    doc: &RenderDoc,
    dir: &Path,
    pages: &[usize],
    o: &ImageExport,
    progress: Progress,
) -> Result<Vec<PathBuf>> {
    if pages.is_empty() {
        return Err(Error::Invalid("Choose at least one page.".into()));
    }
    let pixels = match (o.color, o.transparent && matches!(o.format, ImageFormat::Png | ImageFormat::Webp)) {
        (ImageColor::Rgb, true) => Pixels::Rgba,
        (ImageColor::Rgb, false) => Pixels::Rgb,
        // JPEG and WebP have no 1-bit mode; the dithered page is stored as gray.
        (ImageColor::Mono, _) => Pixels::Mono,
        (ImageColor::Gray, _) => Pixels::Gray,
    };
    let rasters: Vec<Raster> =
        pages.iter().map(|&p| Raster::new(doc, p, o.dpi, pixels, o.annotations)).collect::<Result<_>>()?;
    for r in &rasters {
        check_format(o.format, r)?;
    }
    files::check_dir(dir)?;
    if o.format == ImageFormat::Tiff && o.multipage {
        return multipage_tiff(doc, dir, &rasters, o, progress);
    }
    let several = pages.len() > 1;
    let names: Vec<String> = pages
        .iter()
        .map(|&p| files::page_name(&o.pattern, &o.name, p, doc.page_count(), several))
        .collect::<Result<_>>()?;

    let largest = rasters.iter().map(|r| r.header.width as usize * r.header.height as usize).max().unwrap_or(1);
    let workers = match o.format {
        // Keeps the whole-picture buffers of all workers under about half a gigabyte.
        ImageFormat::Webp => (64_000_000 / largest.max(1)).clamp(1, parallel::cores()),
        _ => parallel::cores().min(6),
    };
    let mut outputs = Outputs::default();
    progress(0, pages.len())?;
    ordered(
        pages.len(),
        workers,
        |i| {
            let (path, file) = files::create_new(dir, &names[i], o.format.ext())?;
            // Removes the file unless it is completely written.
            let mut guard = Outputs::default();
            guard.add(path);
            encode(&rasters[i], file, o)?;
            Ok(guard)
        },
        |i, one: Outputs| {
            one.finish().into_iter().for_each(|p| outputs.add(p));
            progress(i + 1, pages.len())
        },
    )?;
    Ok(outputs.finish())
}

fn check_format(f: ImageFormat, r: &Raster) -> Result<()> {
    let Header { width: w, height: h, .. } = r.header;
    let total = w as usize * h as usize;
    match f {
        ImageFormat::Jpg if w.max(h) > 65_535 => {
            Err(too_big(r.page, "JPEG stops at 65,535 pixels per side; use PNG or TIFF, or a lower resolution."))
        }
        ImageFormat::Webp if w.max(h) > 16_383 || total > MAX_WHOLE => {
            Err(too_big(r.page, "WebP stops at 16,383 pixels per side; use PNG or TIFF, or a lower resolution."))
        }
        ImageFormat::Bmp if encode::bmp_size(&r.header) > u32::MAX as u64 => {
            Err(too_big(r.page, "BMP files stop at 4 GB; use PNG or TIFF, or a lower resolution."))
        }
        _ => Ok(()),
    }
}

fn encode(r: &Raster, file: std::fs::File, o: &ImageExport) -> Result<()> {
    let mut w = BufWriter::with_capacity(1 << 18, file);
    let h = &r.header;
    match o.format {
        ImageFormat::Png => encode::png(&mut w, h, r.rows()),
        ImageFormat::Jpg => encode::jpeg(&mut w, h, o.quality, r.rows()),
        ImageFormat::Bmp => encode::bmp(&mut w, h, r.rows()),
        ImageFormat::Webp => encode::webp(&mut w, h, r.rows()),
        ImageFormat::Tiff => {
            let mut t = encode::Tiff::new(&mut w)?;
            let strips = r.rows().map(|b| t.strip(&encode::tiff_strip(h, b?)?)).collect::<Result<Vec<_>>>()?;
            t.directory(h, r.band_rows(), &strips)
        }
    }?;
    Ok(std::io::Write::flush(&mut w)?)
}

fn multipage_tiff(
    doc: &RenderDoc,
    dir: &Path,
    rasters: &[Raster],
    o: &ImageExport,
    progress: Progress,
) -> Result<Vec<PathBuf>> {
    // One file: page numbers and the separators around them would be meaningless.
    let pattern = o.pattern.replace("{page}", "");
    let name = files::page_name(pattern.trim_matches([' ', '-', '_', '.']), &o.name, 0, doc.page_count(), false)?;
    let (path, file) = files::create_new(dir, &name, "tif")?;
    let mut outputs = Outputs::default();
    outputs.add(path);
    let mut w = BufWriter::with_capacity(1 << 18, file);
    let mut tiff = encode::Tiff::new(&mut w)?;

    let jobs: Vec<(usize, usize)> =
        rasters.iter().enumerate().flat_map(|(p, r)| (0..r.bands()).map(move |b| (p, b))).collect();
    let mut dither = None;
    let mut strips = vec![];
    progress(0, rasters.len())?;
    ordered(
        jobs.len(),
        parallel::cores().min(6),
        |i| {
            let (r, band) = (&rasters[jobs[i].0], jobs[i].1);
            let rows = r.band(band)?;
            if r.header.pixels == Pixels::Mono {
                Ok(rows)
            } else {
                encode::tiff_strip(&r.header, rows)
            }
        },
        |i, mut data| {
            let (p, band) = jobs[i];
            let r = &rasters[p];
            if r.header.pixels == Pixels::Mono {
                if band == 0 {
                    dither = Some(encode::Dither::new(r.header.width));
                }
                data = encode::tiff_strip(&r.header, dither.as_mut().map(|d| d.pack(&data)).unwrap_or_default())?;
            }
            strips.push(tiff.strip(&data)?);
            if band + 1 == r.bands() {
                tiff.directory(&r.header, r.band_rows(), &std::mem::take(&mut strips))?;
                progress(p + 1, rasters.len())?;
            }
            Ok(())
        },
    )?;
    std::io::Write::flush(&mut w)?;
    Ok(outputs.finish())
}
