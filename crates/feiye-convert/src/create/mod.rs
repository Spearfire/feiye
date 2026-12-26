//! New PDFs from pictures.

mod decode;
pub(crate) use decode::pack;
pub mod jpeg;

use crate::parallel::{self, ordered};
use crate::pdfout;
use decode::Embedded;
use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use serde::Deserialize;
use feiye_core::{Error, Matrix, Rect, Result};
use feiye_doc::{structure as st, text};
use std::path::PathBuf;

const A4: (f64, f64) = (595.28, 841.89);
const LETTER: (f64, f64) = (612.0, 792.0);
/// Largest page Acrobat opens, in points.
const MAX_SIDE: f64 = 14_400.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageSize {
    /// As large as the picture.
    #[default]
    Image,
    A4,
    Letter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    #[default]
    Auto,
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    #[default]
    Fit,
    /// Covers the page and cuts off what sticks out.
    Fill,
    /// Real size according to the picture's resolution.
    Actual,
}

#[derive(Debug, Clone, Default)]
pub struct ImagePages {
    pub page: PageSize,
    pub orientation: Orientation,
    /// Points on every side.
    pub margin: f64,
    pub fit: Fit,
}

/// One page per picture, or per frame of a multi-page TIFF.
pub fn from_images(paths: &[PathBuf], o: &ImagePages) -> Result<Vec<u8>> {
    if paths.is_empty() {
        return Err(Error::Invalid("Choose at least one picture.".into()));
    }
    let mut d = Document::with_version("1.7");
    let tree = d.new_object_id();
    let mut kids: Vec<Object> = vec![];
    ordered(
        paths.len(),
        parallel::cores().min(4),
        |i| decode::load(&paths[i]),
        |_, frames: Vec<Embedded>| {
            for f in frames {
                kids.push(image_page(&mut d, tree, f, o).into());
            }
            Ok(())
        },
    )?;
    let title = (paths.len() == 1).then(|| crate::files::stem(&paths[0]));
    finish(&mut d, tree, kids, title.as_deref())
}

fn finish(d: &mut Document, tree: lopdf::ObjectId, kids: Vec<Object>, title: Option<&str>) -> Result<Vec<u8>> {
    d.objects.insert(tree, dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids }.into());
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    d.trailer.set("Root", root);
    let mut info = dictionary! {
    "Producer" => text::string("Feiye"), "CreationDate" => text::string(&text::now()) };
    if let Some(t) = title {
        info.set("Title", text::string(t));
    }
    let info = d.add_object(info);
    d.trailer.set("Info", info);
    pdfout::save(d)
}

fn image_page(d: &mut Document, tree: lopdf::ObjectId, f: Embedded, o: &ImagePages) -> lopdf::ObjectId {
    // Orientations 5 to 8 swap width and height.
    let (pw, ph) = if f.orientation >= 5 { (f.height, f.width) } else { (f.width, f.height) };
    let mut size = (pw as f64 * 72.0 / f.dpi, ph as f64 * 72.0 / f.dpi);
    let margin = o.margin.clamp(0.0, 1000.0);
    let (w, h) = match o.page {
        PageSize::Image => {
            let k = ((MAX_SIDE - 2.0 * margin) / size.0.max(size.1)).min(1.0);
            size = (size.0 * k, size.1 * k);
            ((size.0 + 2.0 * margin).max(3.0), (size.1 + 2.0 * margin).max(3.0))
        }
        PageSize::A4 | PageSize::Letter => {
            let (w, h) = if o.page == PageSize::A4 { A4 } else { LETTER };
            let landscape = match o.orientation {
                Orientation::Auto => size.0 > size.1,
                Orientation::Portrait => false,
                Orientation::Landscape => true,
            };
            if landscape {
                (h, w)
            } else {
                (w, h)
            }
        }
    };
    // A margin that leaves no room is ignored rather than producing an empty page.
    let margin = if w - 2.0 * margin < 10.0 || h - 2.0 * margin < 10.0 { 0.0 } else { margin };
    let area = Rect::new(margin, margin, w - margin, h - margin);
    let (kx, ky) = (area.width() / size.0, area.height() / size.1);
    let k = match o.fit {
        _ if o.page == PageSize::Image => kx.min(ky),
        Fit::Fit => kx.min(ky),
        Fit::Fill => kx.max(ky),
        Fit::Actual => 1.0,
    };
    let (iw, ih) = (size.0 * k, size.1 * k);
    let at = ((area.x0 + area.x1 - iw) / 2.0, (area.y0 + area.y1 - ih) / 2.0);
    let turn = Matrix(match f.orientation {
        2 => [-1.0, 0.0, 0.0, 1.0, 1.0, 0.0],
        3 => [-1.0, 0.0, 0.0, -1.0, 1.0, 1.0],
        4 => [1.0, 0.0, 0.0, -1.0, 0.0, 1.0],
        5 => [0.0, -1.0, -1.0, 0.0, 1.0, 1.0],
        6 => [0.0, -1.0, 1.0, 0.0, 0.0, 1.0],
        7 => [0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        8 => [0.0, 1.0, -1.0, 0.0, 1.0, 0.0],
        _ => Matrix::IDENTITY.0,
    });
    let m = turn.then(&Matrix::scale(iw, ih)).then(&Matrix::translate(at.0, at.1)).0;
    let v: Vec<String> = m.iter().map(|v| format!("{v:.4}")).collect();
    let clip = format!("{:.4} {:.4} {:.4} {:.4} re W n", area.x0, area.y0, area.width(), area.height());
    let content = format!("q {clip} {} cm /Im Do Q", v.join(" "));

    let mut dict = f.dict;
    if let Some(profile) = f.icc {
        let n = if dict.get(b"ColorSpace").and_then(Object::as_name).is_ok_and(|n| n == b"DeviceGray") { 1 } else { 3 };
        let id = d.add_object(compressed(dictionary! { "N" => n }, profile));
        dict.set("ColorSpace", vec![st::name_object("ICCBased"), id.into()]);
    }
    if let Some((mask, data)) = f.mask {
        let id = d.add_object(Stream::new(mask, data).with_compression(false));
        dict.set("SMask", id);
    }
    let image = d.add_object(Stream::new(dict, f.data).with_compression(false));
    let content = d.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
    d.add_object(dictionary! {
    "Type" => "Page", "Parent" => tree, "Contents" => content,
    "MediaBox" => vec![0.into(), 0.into(), st::real(w), st::real(h)],
    "Resources" => dictionary! { "XObject" => dictionary! { "Im" => image } } })
}

fn compressed(d: Dictionary, data: Vec<u8>) -> Stream {
    let mut s = Stream::new(d, data);
    let _ = s.compress();
    s
}
