mod common;
use common::*;
use feiye_core::Color;
use feiye_doc::{structure as st, WorkingDoc};
use feiye_edit::{content, decor, decor::Kind, pages};

fn header(tl: &str, bc: &str) -> decor::HeaderFooter {
    decor::HeaderFooter { texts: decor::Texts { tl: tl.into(), bc: bc.into(), ..Default::default() }, ..Default::default() }
}
fn names() -> decor::Names {
    decor::Names { title: "My title".into(), file: "a.pdf".into() }
}
fn words(t: &str) -> decor::Watermark {
    decor::Watermark { text: Some(t.into()), ..Default::default() }
}
fn contents(w: &mut WorkingDoc) -> Vec<Vec<u8>> {
    read(w, |d| st::pages(d).iter().map(|p| d.get_page_content(*p).trim_ascii().to_vec()).collect())
}

#[test]
fn adding_and_removing_everything_restores_the_page() {
    let mut w = fixture("rotated.pdf");
    let all = [0, 1, 2, 3];
    let (before, streams) = ((0..4).map(|i| render(&w, i)).collect::<Vec<_>>(), contents(&mut w));
    edit(&mut w, |tx| decor::watermark(tx, &all, &words("DRAFT"), None));
    edit(&mut w, |tx| decor::background(tx, &all, Some(Color::parse("#fff2cc")?), None, None));
    edit(&mut w, |tx| decor::header_footer(tx, &all, &header("{title} {file}", "Page {page} of {pages}"), &names()));
    edit(&mut w, |tx| decor::bates(tx, &all, &decor::Bates { prefix: "AB-".into(), start: Some(7), ..Default::default() }));
    assert_eq!(read(&mut w, decor::list), [Kind::HeaderFooter, Kind::Watermark, Kind::Background, Kind::Bates]);
    for i in 0..4 {
        let t = text(&w, i);
        assert!(t.contains("DRAFT") && t.contains("My title a.pdf"), "{t}");
        assert!(t.contains(&format!("Page {} of 4", i + 1)) && t.contains(&format!("AB-{:06}", 7 + i)), "{t}");
        let b = render(&w, i);
        assert_eq!(color_at(&b, 5, 5), [0xff, 0xf2, 0xcc]);
        // Upright and in the corner the reader sees: header top left, on every rotation.
        let run = view(&w).text_runs(i).unwrap().into_iter().find(|r| r.text.contains("My title")).unwrap();
        let at = read(&mut w, |d| st::geometry(d, st::pages(d)[i])).to_display().apply(run.origin);
        assert!((at[0] - 72.0).abs() < 0.5 && at[1] > b.height as f64 - 50.0, "{at:?}");
        // Decorations are not page objects to click on.
        assert!(read(&mut w, |d| content::list(d, i).unwrap()).iter().all(|o| !o.text.as_deref().unwrap_or("").contains("DRAFT")));
    }
    keep(&w, "decor");
    for k in [Kind::Background, Kind::HeaderFooter, Kind::Watermark, Kind::Bates] {
        edit(&mut w, |tx| decor::remove(tx, k));
    }
    assert!(read(&mut w, decor::list).is_empty());
    assert_eq!(contents(&mut w), streams);
    for (i, b) in before.iter().enumerate() {
        assert_eq!(difference(b, &render(&w, i)), 0.0);
    }
}

#[test]
fn applying_again_replaces_and_leaves_other_pages() {
    let mut w = fixture("report.pdf");
    edit(&mut w, |tx| decor::header_footer(tx, &[0, 1, 2], &header("old", ""), &names()));
    let mut h = header("new {page}/{pages} {what}", "");
    h.start = Some(5);
    edit(&mut w, |tx| decor::header_footer(tx, &[1, 2], &h, &names()));
    assert!(text(&w, 0).contains("old"));
    assert!(text(&w, 1).contains("new 5/6 {what}") && !text(&w, 1).contains("old"));
    assert!(text(&w, 2).contains("new 6/6"));
}

#[test]
fn a_fitted_watermark_stays_on_the_page() {
    let mut w = fixture("report.pdf");
    let long = "STRICTLY CONFIDENTIAL – DO NOT COPY\nsecond line";
    edit(&mut w, |tx| decor::watermark(tx, &[0], &words(long), None));
    let mut tiled = words("copy");
    (tiled.tile, tiled.behind) = (true, true);
    edit(&mut w, |tx| decor::watermark(tx, &[1], &tiled, None));
    let image = decor::Watermark { position: decor::Position::Br, scale: Some(0.25), opacity: Some(1.0), ..Default::default() };
    edit(&mut w, |tx| decor::watermark(tx, &[2], &image, Some(&png(200, 100, 128))));
    let runs = view(&w).text_runs(0).unwrap();
    let marks: Vec<_> = runs.iter().filter(|r| (r.angle - 45.0).abs() < 1.0).collect();
    assert!(!marks.is_empty());
    assert!(marks.iter().all(|r| r.rect.x0 > 0.0 && r.rect.y0 > 0.0 && r.rect.x1 < 596.0 && r.rect.y1 < 842.0));
    assert!(w.edit("x", |tx| decor::watermark(tx, &[0], &words(" "), None)).is_err());
    keep(&w, "watermark");
}

#[test]
fn bates_numbers_need_room_and_survive_page_copies() {
    let mut w = fixture("report.pdf");
    let few = decor::Bates { digits: Some(1), start: Some(8), ..Default::default() };
    assert!(w.edit("x", |tx| decor::bates(tx, &[0, 1, 2], &few)).is_err());
    edit(&mut w, |tx| decor::bates(tx, &[0, 1], &few));
    edit(&mut w, |tx| pages::duplicate(tx, &[0]));
    edit(&mut w, |tx| decor::remove(tx, Kind::Bates));
    assert!(read(&mut w, decor::list).is_empty());
}
