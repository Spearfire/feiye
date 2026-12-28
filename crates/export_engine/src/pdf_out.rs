use crate::export::Source;
use crate::parallel::{self, ordered};
use crate::raster::Raster;
use crate::encode::{self, Pixels};
use crate::{files, Progress};
use lopdf::{dictionary, Document, Object, SaveOptions, Stream};
use core_engine::{Error, Result};
use document_engine::{structure as st, text};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub fn info(doc: &Document, key: &str) -> Option<String> {
    st::text(doc, st::dict(doc, &doc.trailer, "Info")?, key)
}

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
    if let Ok(c) = doc.catalog_mut() {
        c.remove(b"PageLabels");
    }
    Ok(())
}

pub fn save(doc: &mut Document) -> Result<Vec<u8>> {
    for k in [&b"Prev"[..], b"XRefStm", b"Encrypt"] {
        doc.trailer.remove(k);
    }
    doc.prune_objects();
    doc.max_id = doc.objects.keys().map(|k| k.0).max().unwrap_or(0);
    doc.binary_mark = vec![0xE2, 0xE3, 0xCF, 0xD3];
    let mut out = vec![];
    let modern = doc.version.as_str() >= "1.5";
    if !modern {
        doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    }
    let o = SaveOptions { use_object_streams: modern, use_xref_streams: modern, ..Default::default() };
    doc.save_with_options(&mut out, o)?;
    Ok(out)
}

pub fn write_version(doc: &mut Document, version: &str) -> Result<Vec<u8>> {
    doc.version = version.into();
    if let Ok(c) = doc.catalog_mut() {
        c.remove(b"Version");
    }
    doc.objects.retain(|_, o| !o.as_stream().is_ok_and(|s| s.dict.has_type(b"ObjStm") || s.dict.has_type(b"XRef")));
    save(doc)
}

pub fn plain(doc: &Document, pages: &[usize], version: &str) -> Result<Vec<u8>> {
    let mut d = doc.clone();
    keep_pages(&mut d, pages)?;
    write_version(&mut d, version)
}

pub fn finish(d: &mut Document, tree: lopdf::ObjectId, kids: Vec<Object>, title: Option<&str>) -> Result<Vec<u8>> {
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
    save(d)
}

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
            encode::jpeg(&mut data, &rasters[i].header, 88, rasters[i].rows())?;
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
    let bytes = finish(&mut d, tree, kids, info(s.doc, "Title").as_deref())?;
    files::write(path, &bytes)?;
    Ok(vec![path.to_path_buf()])
}
