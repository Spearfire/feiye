//! Draws real jobs and checks the pixels. Set FEIYE_KEEP to a folder to look at the results.

use feiye_content::{append_to_page, Canvas, Font, Layer, Paint};
use feiye_core::{Color, Matrix, Rect};
use feiye_doc::lopdf::{dictionary, Object, Stream};
use feiye_doc::{structure as st, SaveStyle, WorkingDoc};
use feiye_platform::{Media, OcrPage, OcrWord, PrintSource};
use feiye_print::*;
use feiye_render::{Engine, RenderOptions, SearchQuery};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn engine() -> Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| {
        let dir = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        Engine::load(&root().join("vendor/pdfium").join(dir).join(feiye_render::library_name())).unwrap()
    })
    .clone()
}
fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(root().join("tests/fixtures").join(name)).unwrap()
}

fn document(bytes: Vec<u8>, content: Content) -> Document {
    let mut w = WorkingDoc::open(bytes, None).unwrap();
    let need = needs_filter(w.doc().unwrap(), content);
    let bytes = w.bytes();
    let d = Document { engine: engine(), view: Arc::new(engine().open(bytes.clone(), None).unwrap()), bytes };
    if need { d.filtered(content).unwrap() } else { d }
}

fn job(bytes: Vec<u8>, json: &str, margin: f64) -> Job {
    let s: PrintSettings = serde_json::from_str(json).unwrap();
    let doc = document(bytes, s.content);
    let sizes = doc.view.page_sizes();
    let caps = pdf_capabilities();
    let margins = |_: &Media| Ok([margin; 4]);
    let cx = Context { pages: &sizes, papers: &caps.papers, default_paper: "A4", margins: &margins, title: "Test – Ω.pdf", date: "2026-01-02" };
    Job::new(doc, s, &cx).unwrap()
}

fn keep(name: &str, p: &Preview) {
    if let Ok(dir) = std::env::var("FEIYE_KEEP") {
        image::save_buffer(PathBuf::from(dir).join(name), &p.data, p.width, p.height, image::ExtendedColorType::Rgba8).unwrap();
    }
}
fn keep_pdf(name: &str, bytes: &[u8]) {
    if let Ok(dir) = std::env::var("FEIYE_KEEP") {
        std::fs::write(PathBuf::from(dir).join(name), bytes).unwrap();
    }
}

/// Ink on the paper: 0 = blank, 1 = solid black.
fn ink(rgba: &[u8]) -> f64 {
    let sum: u64 = rgba.chunks_exact(4).map(|p| 765 - p[..3].iter().map(|&c| c as u64).sum::<u64>()).sum();
    sum as f64 / (rgba.len() / 4 * 765) as f64
}
/// Mean absolute channel difference.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / a.len() as f64
}

/// Text, a photo, a black bar with white text, a comment, a stamp, a screen-only and a printable field.
fn sample() -> Vec<u8> {
    let mut w = WorkingDoc::open(fixture("report.pdf"), None).unwrap();
    w.rewrite("Only page 1", false, |d| {
        let others: Vec<u32> = (2..=6).collect();
        d.delete_pages(&others);
        Ok(())
    })
    .unwrap();
    w.edit("Sample", |tx| {
        let page = st::page(tx, 0)?;
        let mut c = Canvas::new();
        c.fill_color(Color::WHITE).rect(&Rect::new(0.0, 0.0, 595.0, 420.0)).paint(Paint::Fill);
        c.fill_color(Color::BLACK).rect(&Rect::new(60.0, 330.0, 280.0, 390.0)).paint(Paint::Fill);
        c.fill_color(Color::WHITE).text(Font::SANS_BOLD, 28.0, [75.0, 350.0], "Reversed");
        c.fill_color(Color::BLACK).text(Font::SANS_BOLD, 28.0, [300.0, 350.0], "Heading HEB");
        c.text(Font::SANS, 10.0, [300.0, 335.0], "Small text has to stay readable at every setting.");
        // A "photo": smooth colours with dark parts.
        let mut px = Vec::with_capacity(200 * 150 * 3);
        for y in 0..150 {
            for x in 0..200 {
                px.extend([(x * 255 / 199) as u8, (y * 200 / 149) as u8, 60 + (x * y / 200) as u8]);
            }
        }
        let img = tx.add(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 200, "Height" => 150, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 },
            px,
        ));
        c.image(img, &Rect::new(60.0, 150.0, 260.0, 300.0));
        append_to_page(tx, page, c, Layer::Over)?;

        let mut annots = vec![];
        for (kind, x, color, flags) in [("Square", 300.0, "#ff0000", 4), ("Stamp", 370.0, "#00aa00", 4), ("Widget", 440.0, "#0000ff", 4), ("Widget", 510.0, "#ff00ff", 0)] {
            let bbox = Rect::new(0.0, 0.0, 10.0, 10.0);
            let mut look = Canvas::new();
            look.fill_color(Color::parse(color)?).rect(&bbox).paint(Paint::Fill);
            // A matrix that turns and moves the box: only the specified algorithm puts it right.
            let ap = look.into_form(tx, &bbox, &Matrix::rotate(90.0).then(&Matrix::translate(7.0, 3.0)));
            let mut d = dictionary! {
                "Type" => "Annot", "Subtype" => kind, "F" => flags, "Rect" => st::rect_object(&Rect::new(x, 200.0, x + 50.0, 250.0)),
                "AP" => dictionary! { "N" => ap },
            };
            if kind == "Widget" {
                d.set("FT", "Btn");
                d.set("T", Object::string_literal(color));
                d.set("Ff", 65536);
            }
            annots.push(Object::Reference(tx.add(d)));
        }
        let fields = annots[2..].to_vec();
        tx.dict_mut(page)?.set("Annots", annots);
        tx.catalog_mut()?.set("AcroForm", dictionary! { "Fields" => fields });
        Ok(())
    })
    .unwrap();
    w.bytes().to_vec()
}

/// Colour of the sample's coloured squares on an unscaled preview.
fn squares(p: &Preview) -> [bool; 4] {
    let at = |x: f64, y: f64| {
        let k = p.width as f64 / 595.28;
        let i = ((((841.89 - y) * k) as usize) * p.width as usize + (x * k) as usize) * 4;
        p.data[i..i + 3] != [255, 255, 255]
    };
    [at(325.0, 225.0), at(395.0, 225.0), at(465.0, 225.0), at(535.0, 225.0)]
}

#[test]
fn comments_and_forms_choice() {
    let bytes = sample();
    let shown = |mode: &str| {
        let j = job(bytes.clone(), &format!(r#"{{"content":"{mode}","layout":{{"type":"size","mode":"actual"}}}}"#), 0.0);
        let p = j.preview(0, 595).unwrap();
        keep(&format!("content-{mode}.png"), &p);
        let pdf = job(bytes.clone(), &format!(r#"{{"as_image":false,"content":"{mode}","layout":{{"type":"size","mode":"actual"}}}}"#), 0.0);
        let mut w = pdf.to_pdf(&|_, _| Ok(())).unwrap();
        let out = w.export(SaveStyle::Compact).unwrap();
        keep_pdf(&format!("content-{mode}.pdf"), &out);
        let again = job(out, r#"{"layout":{"type":"size","mode":"actual"}}"#, 0.0).preview(0, 595).unwrap();
        assert_eq!(squares(&p), squares(&again), "{mode}: the PDF shows the same marks");
        (squares(&p), ink(&p.data) > 0.05)
    };
    // [comment, stamp, field, screen-only field], page content
    assert_eq!(shown("markups"), ([true, true, true, false], true));
    assert_eq!(shown("stamps"), ([false, true, true, false], true));
    assert_eq!(shown("document"), ([false, false, true, false], true));
    assert_eq!(shown("forms_only"), ([false, false, true, false], false));
}

#[test]
fn bands_and_preview_come_from_the_same_picture() {
    for extra in ["", r#","save_ink":"high""#, r#","color":"gray""#, r#","color":"gray","save_ink":"low""#] {
        let j = job(sample(), &format!(r#"{{"layout":{{"type":"multiple","cols":2,"rows":2,"border":true}},"pages":[0,0,0]{extra}}}"#), 14.0);
        let run = Running { job: &j, progress: &|_, _| Ok(()) };
        let (w, h) = run.pixels(0, 100.0);
        let whole = run.band(0, 100.0, 0, h).unwrap();
        assert_eq!(whole.len(), (w * h * 3) as usize);
        let mut joined = vec![];
        for y in (0..h).step_by(97) {
            joined.extend(run.band(0, 100.0, y, 97).unwrap());
        }
        // Text at the seams may differ by a rounding step of the renderer, never visibly.
        assert!(difference(&whole, &joined) < 0.05, "{extra}: {}", difference(&whole, &joined));
    }
}

#[test]
fn save_ink_lightens_areas_but_not_text() {
    let shot = |extra: &str| {
        let p = job(sample(), &format!(r#"{{"layout":{{"type":"size","mode":"actual"}},"content":"document"{extra}}}"#), 0.0).preview(0, 893).unwrap();
        keep(&format!("ink{}.png", extra.replace(|c: char| !c.is_alphanumeric(), "")), &p);
        p
    };
    let off = shot("");
    let base = ink(&off.data);
    let mut last = 1.0;
    let mut report = vec![];
    for level in ["low", "medium", "high"] {
        let share = ink(&shot(&format!(r#","save_ink":"{level}""#)).data) / base;
        let all = ink(&shot(&format!(r#","save_ink":"{level}","keep_text_dark":false"#)).data) / base;
        report.push(format!("{level}: {:.0}% saved, {:.0}% with light text", (1.0 - share) * 100.0, (1.0 - all) * 100.0));
        assert!(share < last - 0.05 && all <= share, "{report:?}");
        last = share;
    }
    assert!(last < 0.7, "the strongest level must be worth it: {last}");

    // Darkest pixel of small text, and the middle of the black bar.
    let high = shot(r#","save_ink":"high""#);
    let region = |p: &Preview, r: [f64; 4]| {
        let k = p.width as f64 / 595.28;
        let (x0, x1) = ((r[0] * k) as usize, (r[2] * k) as usize);
        let (y0, y1) = (((841.89 - r[3]) * k) as usize, ((841.89 - r[1]) * k) as usize);
        let v = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (y * p.width as usize + x) * 4));
        v.map(|i| p.data[i]).min().unwrap()
    };
    let text = [300.0, 333.0, 520.0, 345.0];
    assert!(region(&high, text) <= region(&off, text) + 12, "text stays dark");
    assert!(region(&high, [300.0, 350.0, 470.0, 372.0]) < 10, "headings stay dark");
    assert!(region(&high, [62.0, 332.0, 72.0, 388.0]) > 140, "black areas get lighter");
}

#[test]
fn black_and_white_is_shades_of_gray() {
    let bytes = sample();
    let sheet = |color: &str| {
        let j = job(bytes.clone(), &format!(r#"{{"color":"{color}"}}"#), 0.0);
        Running { job: &j, progress: &|_, _| Ok(()) }.band(0, 150.0, 0, 5000).unwrap()
    };
    let (color, gray) = (sheet("color"), sheet("gray"));
    // Every pixel is as bright as it was. Dots would be right only on average.
    for (c, g) in color.chunks_exact(3).zip(gray.chunks_exact(3)) {
        let luma = c[0] as f64 * 0.299 + c[1] as f64 * 0.587 + c[2] as f64 * 0.114;
        assert!(g[0] == g[1] && g[1] == g[2] && (g[0] as f64 - luma).abs() <= 1.0, "{c:?} became {g:?}");
    }
}

#[test]
fn imposed_pdf_matches_the_preview() {
    let cases = [
        ("nup", "report.pdf", r#""layout":{"type":"multiple","cols":2,"rows":2,"border":true,"gap":8,"order":"vertical"}"#),
        ("booklet", "report.pdf", r#""layout":{"type":"booklet"}"#),
        ("booklet-tall", "report.pdf", r#""layout":{"type":"booklet","binding":"right_tall"}"#),
        ("poster", "report.pdf", r#""pages":[0],"layout":{"type":"poster","scale":180,"overlap":30,"cut_marks":true,"labels":true}"#),
        ("rotated", "rotated.pdf", r#""layout":{"type":"multiple","cols":2,"rows":2,"border":true}"#),
        ("turned", "rotated.pdf", r#""orientation":"portrait""#),
        ("form", "form.pdf", r#""layout":{"type":"size","mode":"custom","scale":60}"#),
    ];
    for (name, file, layout) in cases {
        for as_image in [false, true] {
            let json = format!(r#"{{"as_image":{as_image},"dpi":150,"job_name":"Übersicht",{layout}}}"#);
            let j = job(fixture(file), &json, 18.0);
            let mut w = j.to_pdf(&|_, _| Ok(())).unwrap();
            let bytes = w.export(SaveStyle::Compact).unwrap();
            keep_pdf(&format!("{name}-{}.pdf", if as_image { "image" } else { "vector" }), &bytes);
            let d = engine().open(Arc::new(bytes), None).unwrap();
            assert_eq!(d.page_count(), j.plan.sides.len());
            for side in 0..d.page_count().min(4) {
                let p = j.preview(side, 700).unwrap();
                if !as_image {
                    keep(&format!("{name}-{side}.png"), &p);
                }
                let (w, _) = d.page_size(side).unwrap();
                let shot = d.render(side, &RenderOptions { scale: 700.0 / w, ..Default::default() }).unwrap();
                assert_eq!((shot.width, shot.height), (p.width, p.height));
                let diff = difference(&shot.data, &p.data);
                assert!(ink(&p.data) > 0.002, "{name} {side} is not empty");
                // Images are resampled twice, which softens dense small text.
                assert!(diff < if as_image { 6.0 } else { 3.0 }, "{name} side {side} as_image={as_image}: {diff}");
            }
            if !as_image {
                let q = SearchQuery { text: if file == "report.pdf" { "Section" } else { "e" }.into(), ..Default::default() };
                assert!(!d.search(&q, 0..d.page_count(), 10).unwrap().is_empty(), "{name}: text stays text");
            }
        }
    }
}

#[test]
fn cancelling_stops_the_export() {
    let j = job(fixture("report.pdf"), r#"{"as_image":true,"dpi":72}"#, 0.0);
    let r = j.to_pdf(&|done, _| if done < 2 { Ok(()) } else { Err(feiye_core::Error::Cancelled) });
    assert_eq!(r.err().unwrap().code(), "cancelled");
}

#[test]
fn recognised_words_land_on_the_right_spot_of_rotated_pages() {
    let mut w = WorkingDoc::open(fixture("rotated.pdf"), None).unwrap();
    let before = engine().open(w.bytes(), None).unwrap();
    // The same displayed place on pages with four different rotations.
    w.edit("OCR", |tx| {
        for page in st::pages(tx) {
            let g = st::geometry(tx, page);
            let size = ((g.width * 2.0) as u32, (g.height * 2.0) as u32);
            let words = [("Quick", 40.0), ("Żółw", 170.0)].map(|(t, x)| OcrWord { text: t.into(), rect: [x, 300.0, 120.0, 30.0], line: 0 });
            assert!(add_words(tx, page, &OcrPage { words: words.into(), angle: 0.0 }, size)?);
        }
        Ok(())
    })
    .unwrap();
    keep_pdf("ocr.pdf", &w.bytes());
    let after = engine().open(w.bytes(), None).unwrap();
    let doc = w.doc().unwrap();
    for (i, page) in st::pages(doc).into_iter().enumerate() {
        let o = RenderOptions::default();
        assert_eq!(difference(&before.render(i, &o).unwrap().data, &after.render(i, &o).unwrap().data), 0.0, "invisible");
        let hits = after.search(&SearchQuery { text: "quick".into(), ..Default::default() }, i..i + 1, 9).unwrap();
        assert_eq!(hits.len(), 1);
        let g = st::geometry(doc, page);
        let whole = hits[0].rects.iter().skip(1).fold(hits[0].rects[0], |a, r| a.union(r));
        let r = g.to_display().apply_rect(&whole);
        // Pixels 40..160 at two per point, 300..330 from the top.
        let want = [20.0, g.height - 165.0, 80.0, g.height - 150.0];
        let got: [f64; 4] = r.into();
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 4.0), "page {i}: {got:?} instead of {want:?}");
    }
}
