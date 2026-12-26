//! "Save as" for whole documents.

mod docx;
mod html;
mod markdown;
mod rtf;
mod svg;
mod text;
mod zip;

use crate::layout::Pictures;
use crate::{files, layout, pdfa, pdfout, Progress};
use lopdf::Document;
use serde::Deserialize;
use feiye_core::{Error, Result};
use feiye_render::{Engine, RenderDoc};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Txt,
    Html,
    Docx,
    Rtf,
    Md,
    Csv,
    Svg,
    /// Every page as a picture.
    PdfImage,
    PdfLinear,
    #[serde(rename = "pdf_17")]
    Pdf17,
    Pdfa2b,
    Ps,
}

impl Format {
    /// The result is an unprotected PDF with the original content in it.
    pub fn is_pdf_copy(self) -> bool {
        matches!(self, Format::PdfLinear | Format::Pdf17 | Format::Pdfa2b)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Resolution of pages that become pictures. Default 150.
    pub dpi: Option<f64>,
    /// Keep the position of the text on the page (text and HTML).
    pub layout: bool,
    /// Start a new page where the PDF did.
    pub page_breaks: Option<bool>,
}

/// The document to export.
pub struct Source<'a> {
    pub engine: &'a Arc<Engine>,
    pub view: &'a RenderDoc,
    pub doc: &'a Document,
    /// File name without extension; the title when the document has none.
    pub name: &'a str,
}

/// Writes `path` (replacing it) and returns every file made, the main one first.
pub fn export_file(
    s: &Source,
    path: &Path,
    format: Format,
    pages: &[usize],
    o: &Options,
    progress: Progress,
) -> Result<Vec<PathBuf>> {
    if pages.is_empty() {
        return Err(Error::Invalid("Choose at least one page.".into()));
    }
    let single = |data: Vec<u8>| {
        files::write(path, &data)?;
        Ok(vec![path.to_path_buf()])
    };
    let model = |pictures| {
        let mut m = layout::build(s.engine, s.view, s.doc, pages, if pictures { Pictures::Full } else { Pictures::None }, progress)?;
        m.title = title(s);
        Ok::<_, Error>(m)
    };
    let breaks = |default| o.page_breaks.unwrap_or(default);
    match format {
        Format::Txt if o.layout => single(text::with_layout(s, pages, breaks(false), progress)?.into_bytes()),
        Format::Txt => single(text::plain(&model(false)?, breaks(false)).into_bytes()),
        Format::Csv => single(text::csv(&model(false)?).into_bytes()),
        Format::Html if o.layout => single(svg::html(s, &title(s), pages, o, progress)?),
        Format::Html => single(html::write(&model(true)?, breaks(true))),
        Format::Docx => single(docx::write(&model(true)?, breaks(true))?),
        Format::Rtf => single(rtf::write(&model(true)?, breaks(true))),
        Format::Md => markdown::write(&model(true)?, path),
        Format::Svg => svg::files(s, path, pages, o, progress),
        Format::PdfImage => pdfout::pictures(s, path, pages, o.dpi.unwrap_or(150.0), progress),
        Format::Pdf17 => single(pdfout::plain(s.doc, pages, "1.7")?),
        Format::Pdfa2b => single(pdfa::convert(s.doc, pages, &title(s))?),
        Format::PdfLinear => Err(Error::Unsupported(
            "Fast web view is not available. Save as PDF 1.7 instead; it opens just as well from a disk.".into(),
        )),
        Format::Ps => {
            Err(Error::Unsupported("PostScript export is not available. Printers accept the PDF itself.".into()))
        }
    }
}

fn title(s: &Source) -> String {
    pdfout::info(s.doc, "Title").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| s.name.to_string())
}

/// Text for XML and HTML, without the control characters XML forbids.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' => out.push(c),
            c if c < ' ' || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
    out
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { T[(v >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Decimal without needless digits.
fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}
