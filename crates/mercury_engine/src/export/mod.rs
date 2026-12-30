mod docx;
mod html;
mod markdown;
mod rtf;
mod svg;
mod text;
mod xlsx;
mod zip;

pub use xlsx::spreadsheet;

use crate::layout::Pictures;
use crate::{files, layout, pdfa, pdf_out, Progress};
use lopdf::Document;
use serde::Deserialize;
use core_engine::{Error, Result};
use apollo_engine::{Engine, RenderDoc};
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
    PdfImage,
    #[serde(rename = "pdf_17")]
    Pdf17,
    Pdfa2b,
    Pdfx4,
}

impl Format {
    pub fn is_pdf_copy(self) -> bool {
        matches!(self, Format::Pdf17 | Format::Pdfa2b | Format::Pdfx4)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Options {
    pub dpi: Option<f64>,
    pub layout: bool,
    pub page_breaks: Option<bool>,
    /// The color profile of the press that a PDF/X is for, instead of the one that the document was made for.
    pub profile: Option<PathBuf>,
    #[serde(skip)]
    pub intended: Option<Vec<u8>>,
}

pub struct Source<'a> {
    pub engine: &'a Arc<Engine>,
    pub view: &'a RenderDoc,
    pub doc: &'a Document,
    pub name: &'a str,
}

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
        Format::PdfImage => pdf_out::pictures(s, path, pages, o.dpi.unwrap_or(150.0), progress),
        Format::Pdf17 => single(pdf_out::plain(s.doc, pages, "1.7")?),
        Format::Pdfa2b => single(pdfa::convert(s.doc, pages, &title(s), None)?),
        Format::Pdfx4 => {
            let chosen = o.profile.as_ref().map(std::fs::read).transpose()?;
            let missing = || Error::Invalid("Choose the color profile of the press.".into());
            let profile = chosen.or_else(|| o.intended.clone()).ok_or_else(missing)?;
            crate::inks::press_profile(&profile)?;
            single(pdfa::convert(s.doc, pages, &title(s), Some(&profile))?)
        }
    }
}

fn title(s: &Source) -> String {
    pdf_out::info(s.doc, "Title").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| s.name.to_string())
}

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

fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}
