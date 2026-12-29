use content_engine::*;
use core_engine::Rect;
use document_engine::{structure as st, SaveStyle, WorkingDoc};
use std::path::PathBuf;

const ALL: [&str; 22] = [
    "Arimo", "Caladea", "Carlito", "Caveat", "Comic Neue", "Cousine", "Dancing Script", "EB Garamond", "Gelasio", "Inter", "Lato",
    "Libre Baskerville", "Lora", "Montserrat", "Open Sans", "Oswald", "Playfair Display", "Poppins", "Roboto", "Roboto Mono",
    "Source Code Pro", "Source Sans 3",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn ready() {
    set_bundled_fonts(root().join("apps/desktop/src-tauri/fonts"));
    set_font_dirs(vec!["/usr/share/fonts".into(), "C:/Windows/Fonts".into()]);
}
fn named(name: &str, bold: bool, italic: bool) -> Font {
    Font { family: Family::find(name).unwrap_or_else(|| panic!("{name} is missing")), bold, italic }
}

#[test]
fn every_bundled_family_is_listed_once_with_its_styles() {
    ready();
    let list: Vec<_> = typefaces().into_iter().filter(|t| t.bundled).collect();
    assert_eq!(list.iter().map(|t| t.name).collect::<Vec<_>>(), ALL);
    for t in &list {
        assert!(t.bold, "{} has no bold", t.name);
        assert_eq!(t.italic, !["Oswald", "Caveat", "Dancing Script"].contains(&t.name), "{}", t.name);
        assert!(root().join("apps/desktop/src-tauri/fonts/licenses").join(t.name.replace(' ', "") + ".txt").exists(), "{} has no license", t.name);
    }
    let all = typefaces();
    assert!(all.iter().enumerate().all(|(i, a)| all[..i].iter().all(|b| a.name != b.name)));
}

#[test]
fn every_style_is_embedded_and_read_back() {
    ready();
    let words = "Hamburgefonstiv 0123, jeffrey";
    for name in ALL {
        let mut w = WorkingDoc::open(std::fs::read(root().join("tests/fixtures/report.pdf")).unwrap(), None).unwrap();
        let before = w.bytes().len();
        w.edit("Text", |tx| {
            let page = st::page(tx, 0)?;
            let mut c = Canvas::new();
            for (i, (b, s)) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
                c.text(named(name, b, s), 20.0, [40.0, 700.0 - 40.0 * i as f64], words);
            }
            append_to_page(tx, page, c, Layer::Over).map(|_| ())
        })
        .unwrap();
        let out = w.export(SaveStyle::Compact).unwrap();
        assert!(out.len() < before + 120_000, "{name} takes {} bytes", out.len() - before);
        let mut again = WorkingDoc::open(out, None).unwrap();
        let d = again.doc().unwrap();
        let mut bases: Vec<String> = d.objects.values().filter_map(|o| st::name(d, o.as_dict().ok()?, "BaseFont")).filter(|n| n.contains('+')).collect();
        bases.sort();
        bases.dedup();
        for b in &bases {
            assert_eq!(Font::named(b).family, named(name, false, false).family, "{b}");
        }
        assert!(bases.iter().any(|b| b.ends_with("-Bold")) && bases.iter().any(|b| b.ends_with("-Regular")), "{bases:?}");
        assert!(named(name, true, false).width(10.0, words) != named(name, false, false).width(10.0, words) || name == "Cousine" || name.ends_with("Mono") || name.ends_with("Pro"), "{name} is not bolder");
    }
}

#[test]
fn names_stay_with_what_was_chosen() {
    ready();
    let inter = named("Inter", true, true);
    assert_eq!(Font::named("ABCDEF+Inter-BoldItalic"), inter);
    assert_eq!(serde_json::to_value(inter).unwrap(), serde_json::json!({ "family": "Inter", "bold": true, "italic": true }));
    assert_eq!(serde_json::from_value::<Font>(serde_json::json!({ "family": "inter", "bold": true, "italic": true })).unwrap(), inter);
    for (name, want) in [("ArialMT", Family::Sans), ("ABCDEF+TimesNewRomanPS-BoldMT", Family::Serif), ("CourierNew,Bold", Family::Mono), ("Helvetica-Bold", Family::Sans)] {
        assert_eq!(Font::named(name).family, want, "{name}");
    }
    let unknown: Font = serde_json::from_value(serde_json::json!({ "family": "No Such Times" })).unwrap();
    assert_eq!(unknown.family, Family::Serif);
}

#[test]
fn characters_a_font_lacks_come_from_another() {
    ready();
    let f = named("Lato", false, false);
    assert!(f.width(10.0, "a\u{6587}b") > f.width(10.0, "ab") + 5.0);
    assert!(named("Inter", false, false).block_width(16.0, "jeffrey", 500.0) > named("Inter", false, false).width(16.0, "jeffrey"));
}

#[test]
fn numbering_embeds_its_font_once() {
    ready();
    let f = named("Inter", false, false);
    let mut w = WorkingDoc::open(std::fs::read(root().join("tests/fixtures/report.pdf")).unwrap(), None).unwrap();
    let before = w.bytes().len();
    w.edit("Numbers", |tx| {
        let labels: Vec<String> = (0..300).map(|n| format!("AB-{n:06}")).collect();
        let shared = Shared::new(tx, f, &labels);
        for l in &labels {
            let mut c = Canvas::sharing(&shared);
            c.text(f, 9.0, [0.0, 0.0], l);
            c.into_form(tx, &Rect::new(0.0, 0.0, 100.0, 10.0), &core_engine::Matrix::IDENTITY);
        }
        Ok(())
    })
    .unwrap();
    assert!(w.bytes().len() < before + 250_000, "{}", w.bytes().len() - before);
}

#[test]
fn long_text_wraps_quickly() {
    ready();
    let text = "The quick brown fox jumps over the lazy dog. ".repeat(120);
    let f = named("Inter", false, false);
    f.width(10.0, "warm");
    let start = std::time::Instant::now();
    assert!(f.wrap(10.0, &text, 400.0).len() > 50);
    let took = start.elapsed();
    assert!(took.as_millis() < 4000, "{took:?}");
    println!("wrap {took:?}");
    let start = std::time::Instant::now();
    println!("{} fonts in {:?}", typefaces().len(), start.elapsed());
}
