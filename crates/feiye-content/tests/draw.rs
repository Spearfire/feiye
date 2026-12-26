use feiye_content::*;
use feiye_core::{Color, Rect};
use feiye_doc::{structure as st, WorkingDoc};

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
fn draws_unicode_on_rotated_pages_and_reopens() {
    set_font_dirs(vec!["/usr/share/fonts".into()]);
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
    if let Ok(p) = std::env::var("FEIYE_KEEP") {
        std::fs::write(p, &*w.bytes()).unwrap();
    }
}
