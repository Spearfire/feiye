//! PDF in, PDF out: page subsets, plain rewrites and pages turned into pictures.

use crate::export::Source;
use crate::parallel::{self, ordered};
use crate::raster::Raster;
use crate::write::{self, Pixels};
use crate::{files, Progress};
use lopdf::{dictionary, Document, Object, SaveOptions, Stream};
use song_core::{Error, Result};
use song_doc::{structure as st, text};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// A document information entry.
pub fn info(doc: &Document, key: &str) -> Option<String> {
    st::text(doc, st::dict(doc, &doc.trailer, "Info")?, key)
}

/// Drops all pages that are not in `pages`.
pub fn keep_pages(doc: &mut Document, pages: &[usize]) -> Result<()> {
    let total = st::pages(doc).len();
    let keep: BTreeSet<usize> = pages.iter().copied().collect();
    if keep.iter().any(|p| *p >= total) {
        return Err(Error::NotFound(format!("There are only {total} pages.")));
    }
    if keep.len() == total {
        return Ok(());
    }
    let drop: Vec<u32> = (0..total).filter(|p| !keep.contains(p)).map(|p| p as u32 + 1).collect();
    doc.delete_pages(&drop);
    // Labels count pages from the start of the file and would now name the wrong ones.
    if let Ok(c) = doc.catalog_mut() {
        c.remove(b"PageLabels");
    }
    Ok(())
}

/// Serialises everything reachable, with object streams.
pub fn save(doc: &mut Document) -> Result<Vec<u8>> {
    for k in [&b"Prev"[..], b"XRefStm", b"Encrypt"] {
        doc.trailer.remove(k);
    }
    doc.prune_objects();
    doc.binary_mark = vec![0xE2, 0xE3, 0xCF, 0xD3];
    let mut out = vec![];
    let o = SaveOptions { use_object_streams: true, use_xref_streams: true, ..Default::default() };
    doc.save_with_options(&mut out, o)?;
    Ok(out)
}

pub fn plain(doc: &Document, pages: &[usize], version: &str) -> Result<Vec<u8>> {
    let mut d = doc.clone();
    keep_pages(&mut d, pages)?;
    d.version = version.into();
    if let Ok(c) = d.catalog_mut() {
        // Would override the header.
        c.remove(b"Version");
    }
    save(&mut d)
}

/// Every page as one JPEG on a page of the same size. Comments and fields are drawn in.
pub fn pictures(s: &Source, path: &Path, pages: &[usize], dpi: f64, progress: Progress) -> Result<Vec<PathBuf>> {
    let rasters: Vec<Raster> =
        pages.iter().map(|&p| Raster::new(s.view, p, dpi, Pixels::Rgb, true)).collect::<Result<_>>()?;
    if rasters.iter().any(|r| r.header.width.max(r.header.height) > 65_535) {
        return Err(Error::Invalid("Some pages would be too large at this resolution. Choose a lower one.".into()));
    }
    let mut d = Document::with_version("1.7");
    let tree = d.new_object_id();
    let mut kids: Vec<Object> = vec![];
    progress(0, pages.len())?;
    ordered(
        pages.len(),
        parallel::cores().min(6),
        |i| {
            let mut data = vec![];
            write::jpeg(&mut data, &rasters[i].header, 88, rasters[i].rows())?;
            Ok(data)
        },
        |i, data| {
            let (w, h) = s.view.page_size(pages[i])?;
            let px = &rasters[i].header;
            let image = d.add_object(
                Stream::new(
                    dictionary! {
                    "Type" => "XObject", "Subtype" => "Image", "Width" => px.width as i64, "Height" => px.height as i64,
                    "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode" },
                    data,
                )
                .with_compression(false),
            );
            let draw = format!("{w} 0 0 {h} 0 0 cm /I Do");
            let content = d.add_object(Stream::new(dictionary! {}, draw.into_bytes()));
            kids.push(
                d.add_object(dictionary! {
                "Type" => "Page", "Parent" => tree, "Contents" => content,
                "MediaBox" => vec![0.into(), 0.into(), st::real(w), st::real(h)],
                "Resources" => dictionary! { "XObject" => dictionary! { "I" => image } } })
                    .into(),
            );
            progress(i + 1, pages.len())
        },
    )?;
    d.objects.insert(tree, dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids }.into());
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    d.trailer.set("Root", root);
    let mut about =
        dictionary! { "Producer" => text::string("Song PDF Viewer"), "CreationDate" => text::string(&text::now()) };
    if let Some(t) = info(s.doc, "Title") {
        about.set("Title", text::string(&t));
    }
    let about = d.add_object(about);
    d.trailer.set("Info", about);
    let bytes = save(&mut d)?;
    files::write(path, &bytes)?;
    Ok(vec![path.to_path_buf()])
}
