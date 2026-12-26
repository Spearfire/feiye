mod common;
use common::*;
use lopdf::Document;
use feiye_convert::create::{self, ImagePages, PageSize};
use feiye_convert::export::{export_file, Format, Options, Source};
use feiye_convert::{compare, export_images, optimize, ImageColor, ImageExport, ImageFormat};
use feiye_core::{Error, Result};
use feiye_doc::structure as st;
use std::path::{Path, PathBuf};

fn export(bytes: &[u8], to: &Path, format: Format) -> Result<Vec<PathBuf>> {
    let (v, d) = (view(bytes), Document::load_mem(bytes).unwrap());
    let pages: Vec<usize> = (0..v.page_count()).collect();
    let e = engine();
    let source = Source { engine: &e, view: &v, doc: &d, name: "report" };
    export_file(&source, to, format, &pages, &Options::default(), &quiet)
}

fn layout(page: PageSize) -> ImagePages {
    ImagePages { page, orientation: Default::default(), margin: 0.0, fit: Default::default() }
}

#[test]
fn text_formats_keep_the_words() {
    let dir = Dir::new("text");
    let pdf = fixture("report.pdf");
    for (format, name) in [
        (Format::Txt, "a.txt"),
        (Format::Html, "a.html"),
        (Format::Md, "a.md"),
        (Format::Rtf, "a.rtf"),
        (Format::Csv, "a.csv"),
    ] {
        let files = export(&pdf, &dir.join(name), format).unwrap();
        let text = String::from_utf8(std::fs::read(&files[0]).unwrap()).unwrap();
        let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{name} lacks {s}"));
        assert!(at("Section 1") < at("small, fast reader") && at("small, fast reader") < at("Section 2"), "{name}");
    }
    let docx = export(&pdf, &dir.join("a.docx"), Format::Docx).unwrap();
    let bytes = std::fs::read(&docx[0]).unwrap();
    let pictures = |bytes: &[u8]| bytes.windows(17).filter(|w| *w == b"word/media/image0"[..].as_ref()).count();
    assert!(bytes.starts_with(b"PK") && bytes.windows(17).any(|w| w == b"word/document.xml"));
    assert!(pictures(&bytes) > 0, "the bar chart is drawn with shapes and must come along");
    let form = export(&fixture("form.pdf"), &dir.join("f.docx"), Format::Docx).unwrap();
    assert_eq!(pictures(&std::fs::read(&form[0]).unwrap()), 0, "blanks to fill in are no chart");
    assert_eq!(export(&pdf, &dir.join("a.svg"), Format::Svg).unwrap().len(), 6);
}

#[test]
fn pdf_copies_open_and_archives_are_honest() {
    let dir = Dir::new("pdf");
    let pdf = fixture("report.pdf");
    for format in [Format::Pdf17, Format::PdfImage] {
        let files = export(&pdf, &dir.join("copy.pdf"), format).unwrap();
        assert_eq!(view(&std::fs::read(&files[0]).unwrap()).page_count(), 6);
    }
    let e = export(&pdf, &dir.join("no.pdf"), Format::Pdfa2b).unwrap_err();
    assert!(e.to_string().contains("Helvetica"), "{e}");
    assert!(!dir.join("no.pdf").exists());
    for format in [Format::PdfLinear, Format::Ps] {
        assert!(matches!(export(&pdf, &dir.join("no.pdf"), format), Err(Error::Unsupported(_))));
    }
    photo(&dir.join("p.png"), 60, 40);
    let scan = create::from_images(&[dir.join("p.png")], &layout(PageSize::A4)).unwrap();
    let files = export(&scan, &dir.join("a.pdf"), Format::Pdfa2b).unwrap();
    let text = std::fs::read(&files[0]).unwrap();
    assert!(text.windows(11).any(|w| w == b"pdfaid:part"));
}

#[test]
fn pictures_shrink_and_text_does_not_change() {
    let dir = Dir::new("shrink");
    photo(&dir.join("p.png"), 1800, 1200);
    let pdf = create::from_images(&[dir.join("p.png")], &layout(PageSize::A4)).unwrap();
    let doc = Document::load_mem(&pdf).unwrap();
    let audit = optimize::audit(&doc, pdf.len() as u64);
    assert_eq!(audit.iter().map(|c| c.bytes).sum::<u64>(), pdf.len() as u64);
    assert_eq!(audit[0].category, "Images");
    let small = optimize::run(&engine(), doc, &optimize::Settings::from(optimize::Preset::Strong), &quiet).unwrap();
    assert!(small.len() * 4 < pdf.len(), "{} of {}", small.len(), pdf.len());
    let geo = |b: &[u8]| {
        let d = Document::load_mem(b).unwrap();
        st::pages(&d).into_iter().map(|p| st::geometry(&d, p)).collect::<Vec<_>>()
    };
    let (a, b) = (view(&pdf), view(&small));
    let (ga, gb) = (geo(&pdf), geo(&small));
    let (sa, sb) = (compare::Side { view: &a, geometry: &ga }, compare::Side { view: &b, geometry: &gb });
    let r = compare::compare(&sa, &sb, compare::Mode::Text, &quiet).unwrap();
    assert_eq!((r.pages.len(), r.summary.changed), (1, 0));
}

#[test]
fn text_files_become_pages_and_differences_are_found() {
    let dir = Dir::new("compare");
    let make = |name: &str, text: &str| {
        std::fs::write(dir.join(name), text).unwrap();
        create::from_text(&dir.join(name), feiye_content::Font::SANS, 11.0).unwrap()
    };
    let one = make("a.txt", "The brown fox jumps over the lazy dog.\nSecond line stays.\n");
    let two = make("b.txt", "The brown fox jumps over the sleepy dog.\nSecond line stays.\n");
    let (da, db) = (Document::load_mem(&one).unwrap(), Document::load_mem(&two).unwrap());
    let geo = |d: &Document| st::pages(d).into_iter().map(|p| st::geometry(d, p)).collect::<Vec<_>>();
    let (va, vb, ga, gb) = (view(&one), view(&two), geo(&da), geo(&db));
    let (a, b) = (compare::Side { view: &va, geometry: &ga }, compare::Side { view: &vb, geometry: &gb });
    let r = compare::compare(&a, &b, compare::Mode::Text, &quiet).unwrap();
    let c = &r.pages[0].changes;
    assert_eq!(c.len(), 1);
    assert_eq!((c[0].a_text.as_deref(), c[0].b_text.as_deref()), (Some("lazy"), Some("sleepy")));
    assert!(compare::compare(&a, &b, compare::Mode::Visual, &quiet).unwrap().summary.changed >= 1);
    assert_eq!(compare::compare(&a, &a, compare::Mode::Visual, &quiet).unwrap().summary.changed, 0);
}

#[test]
fn one_bit_scans_are_never_resampled() {
    let dir = Dir::new("scan");
    let o = ImageExport {
        format: ImageFormat::Png,
        pattern: "scan".into(),
        name: String::new(),
        dpi: 600.0,
        color: ImageColor::Mono,
        quality: 85,
        multipage: false,
        transparent: false,
        annotations: true,
    };
    let files = export_images(&view(&fixture("report.pdf")), &dir, &[0], &o, &quiet).unwrap();
    let pdf = create::from_images(&files, &layout(PageSize::A4)).unwrap();
    let doc = Document::load_mem(&pdf).unwrap();
    let small = optimize::run(&engine(), doc, &optimize::Settings::from(optimize::Preset::Strong), &quiet).unwrap();
    let small = Document::load_mem(&small).unwrap();
    let images: Vec<_> =
        small.objects.values().filter_map(|o| o.as_stream().ok()).filter(|s| s.dict.has(b"Width")).collect();
    assert_eq!(images.len(), 1);
    assert_eq!(st::int(&small, &images[0].dict, "BitsPerComponent"), Some(1));
    assert_eq!(st::int(&small, &images[0].dict, "Width"), Some(image::image_dimensions(&files[0]).unwrap().0 as i64));
}
