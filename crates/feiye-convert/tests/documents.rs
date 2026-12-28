mod common;
use common::*;
use lopdf::Document;
use feiye_convert::create::{self, ImagePages, PageSize};
use feiye_convert::export::{export_file, Format, Options, Source};
use feiye_convert::{compare, export_images, optimize, ImageColor, ImageExport, ImageFormat};
use feiye_core::Result;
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

/// What is drawn is found at its exact place, and what is not drawn is not found at all.
#[test]
fn outlines_have_the_drawings_own_numbers() {
    let mut d = Document::load_mem(&page_saying("", "")).unwrap();
    let page = d.page_iter().next().unwrap();
    let content = b"q 0.24 0 0 0.24 10 20 cm 100.5 200.25 m 1100.5 200.25 l S 0 0 500 500 re W n Q 300 300 50 40 re f 5 5 m 6 6 7 7 400 400 c S".to_vec();
    let id = d.get_dictionary(page).unwrap().get(b"Contents").unwrap().as_reference().unwrap();
    d.set_object(id, lopdf::Stream::new(Default::default(), content));
    let o = feiye_convert::outline(&d, page).unwrap();
    let near = |x: f64, y: f64| o.near([x, y], 2.0).map(|s| s.at);
    assert_eq!(near(35.0, 67.0), Some([0.24 * 100.5 + 10.0, 0.24 * 200.25 + 20.0]));
    assert_eq!(near(350.4, 341.0), Some([350.0, 340.0]));
    assert_eq!(near(399.0, 400.0), Some([400.0, 400.0]));
    assert_eq!(near(130.0, 140.0), None, "a clipping path is not a line");
}

fn page_saying(first: &str, second: &str) -> Vec<u8> {
    use lopdf::{dictionary, Object, Stream};
    let mut d = Document::with_version("1.7");
    let tree = d.new_object_id();
    let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let text = format!("BT /F 11 Tf 14 TL 72 760 Td ({first}) Tj T* ({second}) Tj ET");
    let content = d.add_object(Stream::new(Default::default(), text.into_bytes()));
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "Contents" => content, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F" => font } } });
    d.set_object(tree, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::from(page)] });
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    d.trailer.set("Root", root);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    out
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

    photo(&dir.join("p.png"), 60, 40);
    let scan = create::from_images(&[dir.join("p.png")], &layout(PageSize::A4), &|_, _| Ok(())).unwrap();
    let files = export(&scan, &dir.join("a.pdf"), Format::Pdfa2b).unwrap();
    let text = std::fs::read(&files[0]).unwrap();
    assert!(text.windows(11).any(|w| w == b"pdfaid:part"));
}

#[test]
fn archives_are_complete_all_the_way_down() {
    use lopdf::{dictionary, Object, Stream};
    let dir = Dir::new("nested");
    photo(&dir.join("p.png"), 60, 40);
    let scan = create::from_images(&[dir.join("p.png")], &layout(PageSize::A4), &|_, _| Ok(())).unwrap();
    let mut d = Document::load_mem(&scan).unwrap();
    let page = st::pages(&d)[0];
    let form = |more: lopdf::Dictionary| {
        let mut dict = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 9.into(), 9.into()] };
        more.into_iter().for_each(|(k, v)| dict.set(k, v));
        Stream::new(dict, b"0 0 5 5 re f".to_vec())
    };
    let inner = d.add_object(form(dictionary! { "Inner" => true }));
    let outer = d.add_object(form(dictionary! { "Resources" => dictionary! { "XObject" => dictionary! { "B" => inner } } }));
    let mut res = st::inherited(&d, page, "Resources").and_then(st::as_dict).cloned().unwrap();
    let mut x = st::dict(&d, &res, "XObject").cloned().unwrap();
    x.set("A", outer);
    res.set("XObject", x);
    let link = |name: &str| -> Object {
        dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()],
            "A" => dictionary! { "S" => "Named", "N" => name } }
        .into()
    };
    let p = d.get_dictionary_mut(page).unwrap();
    p.set("Resources", res);
    p.set("Annots", vec![link("Print"), link("NextPage")]);
    let mut bytes = vec![];
    d.save_to(&mut bytes).unwrap();
    let files = export(&bytes, &dir.join("a.pdf"), Format::Pdfa2b).unwrap();
    let d = Document::load(&files[0]).unwrap();
    let inner = d.objects.values().filter_map(st::as_dict).find(|d| d.has(b"Inner")).unwrap();
    assert!(inner.has(b"Resources"));
    let links = st::array(&d, d.get_dictionary(st::pages(&d)[0]).unwrap(), "Annots").unwrap();
    let kept: Vec<bool> = links.iter().map(|l| st::as_dict(st::resolve(&d, l)).unwrap().has(b"A")).collect();
    assert_eq!(kept, [false, true], "an archive may turn pages but not print");
}

#[test]
fn pictures_shrink_and_text_does_not_change() {
    let dir = Dir::new("shrink");
    photo(&dir.join("p.png"), 1800, 1200);
    let pdf = create::from_images(&[dir.join("p.png")], &layout(PageSize::A4), &|_, _| Ok(())).unwrap();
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
fn differences_are_found() {
    let one = page_saying("The brown fox jumps over the lazy dog.", "Second line stays.");
    let two = page_saying("The brown fox jumps over the sleepy dog.", "Second line stays.");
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
    let pdf = create::from_images(&files, &layout(PageSize::A4), &|_, _| Ok(())).unwrap();
    let doc = Document::load_mem(&pdf).unwrap();
    let small = optimize::run(&engine(), doc, &optimize::Settings::from(optimize::Preset::Strong), &quiet).unwrap();
    let small = Document::load_mem(&small).unwrap();
    let images: Vec<_> =
        small.objects.values().filter_map(|o| o.as_stream().ok()).filter(|s| s.dict.has(b"Width")).collect();
    assert_eq!(images.len(), 1);
    assert_eq!(st::int(&small, &images[0].dict, "BitsPerComponent"), Some(1));
    assert_eq!(st::int(&small, &images[0].dict, "Width"), Some(image::image_dimensions(&files[0]).unwrap().0 as i64));
}

#[test]
fn broken_words_small_bullets_and_tight_tables_stay_together() {
    use lopdf::{dictionary, Stream};
    let mut d = Document::with_version("1.5");
    let line = |size: f64, x: f64, y: f64, s: &str| format!("BT /F {size} Tf 1 0 0 1 {x} {y} Tm ({s}) Tj ET\n");
    let mut c = String::new();
    // Set solid, both columns' worth of width, with words broken at the end of lines.
    c += &line(10.0, 50.0, 700.0, "The first line of this paragraph runs on to the next one, where a compli-");
    c += &line(10.0, 50.0, 689.0, "cated word goes on, and the second line ends in the same way with a sepa-");
    c += &line(10.0, 50.0, 678.0, "rate part of it. Then it is over.");
    c += &(line(6.0, 55.0, 650.0, "\\225 ") + &line(10.0, 62.0, 650.0, "A point in a list whose mark is set in smaller type than all the text of it"));
    c += &line(10.0, 62.0, 639.0, "and which needs a second line.");
    for (i, row) in [["Name", "Amount"], ["Pears", "37"], ["Plums", "74"]].iter().enumerate() {
        let y = 600.0 - 18.0 * i as f64;
        c += &(line(10.0, 200.0, y, row[0]) + &line(10.0, 240.0, y, row[1]));
    }
    c += &line(16.0, 50.0, 530.0, "Fruit");
    let content = d.add_object(Stream::new(dictionary! {}, c.into_bytes()));
    let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    let pages = d.new_object_id();
    let page = d.add_object(dictionary! { "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 500.into(), 800.into()],
        "Contents" => content, "Resources" => dictionary! { "Font" => dictionary! { "F" => font } } });
    d.objects.insert(pages, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] }.into());
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    d.trailer.set("Root", root);
    let mut bytes = vec![];
    d.save_to(&mut bytes).unwrap();
    let dir = Dir::new("together");
    let files = export(&bytes, &dir.join("a.md"), Format::Md).unwrap();
    let text = std::fs::read_to_string(&files[0]).unwrap();
    for part in [
        "where a complicated word goes on, and the second line ends in the same way with a separate part of it. Then it is over.\n",
        "- A point in a list whose mark is set in smaller type than all the text of it and which needs a second line.\n",
        "| Name | Amount |\n",
        "| Plums | 74 |\n",
        "# Fruit\n",
    ] {
        assert!(text.contains(part), "{part:?} is missing from\n{text}");
    }
}
