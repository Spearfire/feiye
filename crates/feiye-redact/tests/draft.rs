//! Blurring and redacting only append what changed. What was there must still never get out.
mod common;
use common::*;
use feiye_core::Rect;
use feiye_doc::SaveStyle;
use feiye_redact::{effect, Effect};

#[test]
fn destroyed_text_stays_inside() {
    let mut w = open("report.pdf");
    let before = w.display_bytes().len();
    let old = text(&w, 0);
    let area = where_is(&w, 0, "Section 1");
    effect(&mut w, &engine(), 0, area, Effect::Blur, 50).unwrap();
    // Quick: only the changed page was written.
    assert!(w.display_bytes().len() < before + 200_000);
    assert!(!text(&w, 0).contains("Section 1"));
    for bytes in [w.bytes().as_ref().clone(), w.export(SaveStyle::Incremental).unwrap()] {
        assert_eq!(bytes.windows(9).filter(|w| w == b"startxref").count(), 1, "earlier revisions must not be saved");
        assert!(!text(&feiye_doc::WorkingDoc::open(bytes, None).unwrap(), 0).contains("Section 1"));
    }
    // One step back and forth.
    w.undo().unwrap();
    assert_eq!(text(&w, 0), old);
    w.redo().unwrap();
    assert!(!text(&w, 0).contains("Section 1"));
    // Later edits build on it.
    w.edit("Add", |tx| tx.catalog_mut().map(|c| c.set("Lang", "en"))).unwrap();
    assert!(!text(&w, 0).contains("Section 1"));
}

/// Half a letter under the edge goes completely, and the picture covers the place it leaves.
#[test]
fn the_picture_reaches_as_far_as_the_removed_letters() {
    let mut w = open("report.pdf");
    let text = engine().open(w.bytes(), None).unwrap().text(0).unwrap();
    let i = (0..text.chars.len()).find(|&i| !text.chars[i].is_whitespace()).unwrap();
    let [x0, y0, x1, y1] = text.boxes[i].map(f64::from);
    let half = Rect::new((x0 + x1) / 2.0, y0, x1 + 60.0, y1);
    effect(&mut w, engine(), 0, half, Effect::Pixelate, 1).unwrap();
    let view = engine().open(w.bytes(), None).unwrap();
    let (width, height) = view.page_sizes()[0];
    let b = view.render(0, &Default::default()).unwrap();
    let (sx, sy) = (f64::from(b.width) / width, f64::from(b.height) / height);
    let (x, y) = ((x0 + (x1 - x0) * 0.25) * sx, (height - (y0 + y1) / 2.0) * sy);
    let at = (y as usize * b.width as usize + x as usize) * 4;
    assert!(b.data[at] < 250, "the left half of the letter shows bare paper: {:?}", &b.data[at..at + 4]);
}
