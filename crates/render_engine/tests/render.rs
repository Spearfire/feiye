use render_engine::{Engine, RenderOptions, SearchQuery, Tile};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn engine() -> Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| {
        let dir = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        Engine::load(&root().join("vendor/pdfium").join(dir).join(render_engine::library_name()), &std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("engine")).unwrap()
    })
    .clone()
}
fn open(name: &str) -> render_engine::RenderDoc {
    let b = std::fs::read(root().join("tests/fixtures").join(name)).unwrap();
    engine().open(Arc::new(b), None).unwrap()
}

#[test]
fn tiles_match_the_full_page() {
    let d = open("report.pdf");
    assert_eq!(d.page_count(), 6);
    let o = RenderOptions { scale: 1.5, ..Default::default() };
    let full = d.render(0, &o).unwrap();
    assert_eq!((full.width, full.height), (893, 1263));
    let t = Tile { x: 100, y: 200, width: 300, height: 150 };
    let part = d.render(0, &RenderOptions { tile: Some(t), ..o }).unwrap();
    let mut worst = 0;
    for row in 0..150usize {
        let at = ((200 + row) * 893 + 100) * 4;
        for (a, b) in part.data[row * 1200..][..1200].iter().zip(&full.data[at..][..1200]) {
            worst = worst.max(a.abs_diff(*b));
        }
    }
    assert!(worst <= 2, "tiles must join seamlessly, worst channel difference {worst}");
}

#[test]
fn form_fields_are_drawn_with_annotations() {
    let d = open("form.pdf");
    let shot = |annotations| d.render(0, &RenderOptions { annotations, ..Default::default() }).unwrap().data;
    assert!(shot(true) != shot(false), "fields should add ink");
}

#[test]
fn search_finds_words_across_lines_with_boxes() {
    let d = open("report.pdf");
    let q = SearchQuery { text: "opens documents instantly".into(), ..Default::default() };
    let hits = d.search(&q, 0..6, 1000).unwrap();
    assert_eq!(hits.len(), 54);
    assert!(hits.iter().any(|h| h.rects.len() == 2), "some matches wrap onto a second line");
    let words: Vec<char> = d.text(0).unwrap().chars.clone();
    let words = words.iter().collect::<String>();
    let words: Vec<&str> = words.split_whitespace().collect();
    for h in hits.iter().filter(|h| h.page == 0) {
        assert!(h.before.split_whitespace().chain(h.after.split_whitespace().skip(1)).all(|w| words.contains(&w)), "whole words around it: {h:?}");
    }
    let q = SearchQuery { text: r"\d{3}-\d{3}-\d{4}".into(), regex: true, ..Default::default() };
    assert!(d.search(&q, 0..1, 1000).unwrap().len() >= 8);
    assert!(d.search(&SearchQuery { text: "(".into(), regex: true, ..Default::default() }, 0..1, 9).is_err());
}

#[test]
fn runs_carry_style_and_links_are_found() {
    let d = open("report.pdf");
    let runs = d.text_runs(0).unwrap();
    assert_eq!(runs[0].text, "Section 1");
    assert!(runs[0].bold && (runs[0].size - 24.0).abs() < 0.1);
    assert!(d.web_links(0).unwrap().iter().any(|l| l.url == "https://example.com/docs"));
}

#[test]
fn rejects_garbage_and_makes_plain_copies() {
    assert_eq!(engine().open(Arc::new(b"hello".to_vec()), None).err().unwrap().code(), "pdf");
    let copy = open("report.pdf").plain_copy().unwrap();
    assert_eq!(engine().open(Arc::new(copy), None).unwrap().page_count(), 6);
}

#[test]
fn whole_words_may_begin_or_end_with_a_sign() {
    let mut doc = document_engine::WorkingDoc::open(std::fs::read(root().join("tests/fixtures/report.pdf")).unwrap(), None).unwrap();
    doc.edit("Text", |tx| {
        let page = document_engine::structure::page(tx, 0)?;
        let mut c = content_engine::Canvas::new();
        c.text(content_engine::Font::SANS, 12.0, [40.0, 20.0], "C++ and .NET but not C++x or cats");
        content_engine::append_to_page(tx, page, c, content_engine::Layer::Over).map(|_| ())
    })
    .unwrap();
    let d = engine().open(doc.bytes().clone(), None).unwrap();
    for (word, count) in [("C++", 1), (".NET", 1), ("cat", 0), ("cats", 1)] {
        let q = SearchQuery { text: word.into(), whole_word: true, ..Default::default() };
        assert_eq!(d.search(&q, 0..1, 100).unwrap().len(), count, "{word}");
    }
}