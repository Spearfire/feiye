use feiye_content::*;
use feiye_core::{Color, Rect};
use feiye_doc::{structure as st, SaveStyle, WorkingDoc};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn widths_and_wrapping() {
    let f = Font::SANS;
    assert!((f.width(10.0, "Hello") - 22.78).abs() < 0.01);
    let lines = f.wrap(10.0, "alpha beta gamma\n\nlonglonglonglonglong", 50.0);
    assert!(lines.len() > 4 && lines.iter().all(|l| f.width(10.0, l) <= 50.0), "{lines:?}");
    assert_eq!(f.wrap(10.0, "a\nb", 100.0), ["a", "b"]);
}

#[test]
fn lines_are_as_full_as_they_can_be() {
    set_font_dirs(vec!["/usr/share/fonts".into(), "C:/Windows/Fonts".into()]);
    let f = Font::SANS;
    for text in ["iiiiWWWWiiiiiiWWiiWiiiiiiiiiiiiiiiWW".repeat(5), "扉页の日本語".repeat(20)] {
        let lines = f.wrap(10.0, &text, 47.0);
        assert_eq!(lines.concat(), text);
        for pair in lines.windows(2) {
            let next = pair[1].chars().next().unwrap();
            assert!(f.width(10.0, &pair[0]) <= 47.0 && f.width(10.0, &format!("{}{next}", pair[0])) > 47.0, "{pair:?}");
        }
    }
    assert_eq!(f.wrap(10.0, "WWW", 1.0), ["W", "W", "W"]);
}

#[test]
fn font_names_find_their_family() {
    let font = |family, bold, italic| Font { family, bold, italic };
    for (name, want) in [
        ("Helv", font(Family::Sans, false, false)),
        ("HeBo", font(Family::Sans, true, false)),
        ("HeBO", font(Family::Sans, true, true)),
        ("TiIt", font(Family::Serif, false, true)),
        ("TiBI", font(Family::Serif, true, true)),
        ("CoBo", font(Family::Mono, true, false)),
        ("CoOb", font(Family::Mono, false, true)),
        ("Times-Roman", font(Family::Serif, false, false)),
        ("ABCDEF+LMRoman10-Bold", font(Family::Serif, true, false)),
        ("HelveticaNeueLTStd-Roman", font(Family::Sans, false, false)),
        ("Avenir-Roman", font(Family::Sans, false, false)),
    ] {
        assert_eq!(Font::from_name(name), want, "{name}");
    }
}

#[test]
fn draws_unicode_on_rotated_pages_and_reopens() {
    set_font_dirs(vec!["/usr/share/fonts".into(), "C:/Windows/Fonts".into()]);
    let mut w = WorkingDoc::open(fixture("rotated.pdf"), None).unwrap();
    w.edit("Draw", |tx| {
        for i in 0..4 {
            let page = st::page(tx, i)?;
            let g = st::geometry(tx, page);
            let mut c = Canvas::new();
            c.save().transform(&g.from_display()).opacity(0.5, Blend::Multiply).fill_color(Color::parse("#ff0000")?);
            c.rounded_rect(&Rect::new(20.0, 20.0, 120.0, 60.0), 8.0).paint(Paint::Fill);
            c.text(Font::SANS_BOLD, 14.0, [24.0, 34.0], "Zażółć Ω €").restore();
            append_to_page(tx, page, c, Layer::Over)?;
        }
        Ok(())
    })
    .unwrap();
    let mut again = WorkingDoc::open(w.bytes().to_vec(), None).unwrap();
    let d = again.doc().unwrap();
    assert!(d.xref_recovery.is_none());
    assert_eq!(st::pages(d).len(), 4);
    if let Ok(dir) = std::env::var("FEIYE_KEEP") {
        std::fs::write(std::path::Path::new(&dir).join("rotated.pdf"), &*w.bytes()).unwrap();
    }
}

#[test]
fn joined_and_backward_scripts() {
    feiye_content::set_font_dirs(vec!["/usr/share/fonts".into(), "C:/Windows/Fonts".into()]);
    // Letters inside a word join, so the word is narrower than its letters drawn one by one.
    let word = "\u{645}\u{631}\u{62D}\u{628}\u{627}";
    let apart: f64 = word.chars().map(|c| Font::SANS.width(100.0, &c.to_string())).sum();
    let joined = Font::SANS.width(100.0, word);
    assert!(joined > 50.0 && joined < 0.95 * apart, "{joined} of {apart}");
    let mut w = WorkingDoc::open(fixture("report.pdf"), None).unwrap();
    w.edit("Text", |tx| {
        let page = st::page(tx, 0)?;
        let mut c = Canvas::new();
        c.fill_color(Color::WHITE).rect(&Rect::new(0.0, 0.0, 600.0, 850.0)).paint(Paint::Fill).fill_color(Color::BLACK);
        let lines = [
            "\u{645}\u{631}\u{62D}\u{628}\u{627} \u{628}\u{627}\u{644}\u{639}\u{627}\u{644}\u{645} (2026) Feiye",
            "\u{5E9}\u{5DC}\u{5D5}\u{5DD} \u{5E2}\u{5D5}\u{5DC}\u{5DD}, 123",
            "\u{928}\u{92E}\u{938}\u{94D}\u{924}\u{947} \u{926}\u{941}\u{928}\u{93F}\u{92F}\u{93E}",
            "\u{E2A}\u{E27}\u{E31}\u{E2A}\u{E14}\u{E35}\u{E0A}\u{E32}\u{E27}\u{E42}\u{E25}\u{E01}",
            "Plain, \u{4F60}\u{597D}, \u{41F}\u{440}\u{438}\u{432}\u{435}\u{442}",
        ];
        for (i, l) in lines.iter().enumerate() {
            c.text(Font::SANS, 28.0, [40.0, 780.0 - 50.0 * i as f64], l);
        }
        append_to_page(tx, page, c, Layer::Over).map(|_| ())
    })
    .unwrap();
    let out = w.export(SaveStyle::Compact).unwrap();
    if let Ok(dir) = std::env::var("FEIYE_KEEP") {
        std::fs::write(std::path::Path::new(&dir).join("scripts.pdf"), &out).unwrap();
    }
    assert!(WorkingDoc::open(out, None).unwrap().doc().unwrap().page_iter().next().is_some());
}
