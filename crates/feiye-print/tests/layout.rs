//! Expectations below were worked out by hand from the paper sizes.

use feiye_core::Rect;
use feiye_platform::{Duplex, Media, Paper};
use feiye_print::*;

const A4: (f64, f64) = (600.0, 840.0);
const WIDE: (f64, f64) = (840.0, 600.0);

fn papers() -> Vec<Paper> {
    let p = |id: &str, w: f64, h: f64| Paper { id: id.into(), name: id.into(), width: w, height: h, margins: [0.0; 4] };
    vec![p("9", 600.0, 840.0), p("8", 840.0, 1200.0)]
}

fn run(json: &str, pages: &[(f64, f64)], margin: f64) -> Result<Plan, feiye_core::Error> {
    let settings: PrintSettings = serde_json::from_str(json).unwrap();
    let margins = |_: &Media| Ok([margin; 4]);
    plan(
        &settings,
        &Context { pages, papers: &papers(), default_paper: "9", margins: &margins, title: "Plan.pdf", date: "2026-01-02" },
    )
}
fn pages_of(p: &Plan) -> Vec<Vec<usize>> {
    p.sides.iter().map(|s| s.items.iter().map(|i| i.page).collect()).collect()
}
fn near(a: Rect, b: [f64; 4]) {
    let a: [f64; 4] = a.into();
    assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6), "{a:?} != {b:?}");
}

#[test]
fn sizes() {
    let one = |mode: &str, page, margin| {
        let p = run(&format!(r#"{{"layout":{{"type":"size",{mode}}}}}"#), &[page], margin).unwrap();
        let i = p.sides[0].items[0].clone();
        (p.sides[0].media.landscape, i.turns, i.scale, i.rect)
    };
    // Printable 560 x 800: the width limits, 560 / 600.
    let (l, t, s, r) = one(r#""mode":"fit""#, A4, 20.0);
    assert_eq!((l, t), (false, 0));
    assert!((s - 560.0 / 600.0).abs() < 1e-9);
    near(r, [20.0, 28.0, 580.0, 812.0]);
    near(one(r#""mode":"actual""#, A4, 20.0).3, [0.0, 0.0, 600.0, 840.0]);
    // Small pages stay small when shrinking and grow when fitting.
    near(one(r#""mode":"shrink""#, (100.0, 200.0), 20.0).3, [250.0, 320.0, 350.0, 520.0]);
    near(one(r#""mode":"fit""#, (100.0, 200.0), 20.0).3, [100.0, 20.0, 500.0, 820.0]);
    near(one(r#""mode":"custom","scale":50"#, A4, 20.0).3, [150.0, 210.0, 450.0, 630.0]);
    // A landscape page turns the paper, not the page.
    let (l, t, s, _) = one(r#""mode":"fit""#, WIDE, 0.0);
    assert_eq!((l, t, s), (true, 0, 1.0));
}

#[test]
fn a_file_the_size_of_its_pages_has_no_bars() {
    // A leftover orientation must not force a landscape page onto a portrait sheet.
    for o in ["auto", "portrait", "landscape"] {
        let p = run(&format!(r#"{{"printer":"pdf","orientation":"{o}","layout":{{"type":"size","paper_from_pdf":true}}}}"#), &[(960.0, 540.0), (500.0, 700.0)], 0.0).unwrap();
        assert_eq!((p.sides[0].size(), p.sides[1].size()), ((960.0, 540.0), (500.0, 700.0)), "{o}");
        near(p.sides[0].items[0].rect, [0.0, 0.0, 960.0, 540.0]);
        assert_eq!(p.sides[0].items[0].turns, 0);
    }
}

#[test]
fn rows_and_columns_swap_to_keep_pages_upright() {
    let two = |page, either| {
        let p = run(&format!(r#"{{"layout":{{"type":"multiple","cols":2,"rows":1,"either_way":{either}}}}}"#), &[page; 2], 0.0).unwrap();
        (p.sides[0].media.landscape, p.sides[0].items[0].turns)
    };
    assert_eq!(two((960.0, 540.0), true), (false, 0));
    assert_eq!(two((960.0, 540.0), false), (true, 1));
    assert_eq!(two(A4, true), (true, 0));
}

#[test]
fn forced_orientation_turns_the_page_only_when_allowed() {
    let p = run(r#"{"orientation":"portrait"}"#, &[WIDE], 0.0).unwrap();
    assert_eq!((p.sides[0].media.landscape, p.sides[0].items[0].turns, p.sides[0].items[0].scale), (false, 1, 1.0));
    let p = run(r#"{"orientation":"portrait","auto_rotate":false}"#, &[WIDE], 0.0).unwrap();
    let i = &p.sides[0].items[0];
    assert_eq!(i.turns, 0);
    assert!((i.scale - 600.0 / 840.0).abs() < 1e-9);
    // Not centred: top left.
    let p = run(r#"{"orientation":"portrait","auto_rotate":false,"center":false}"#, &[(100.0, 100.0)], 10.0).unwrap();
    near(p.sides[0].items[0].rect, [10.0, 730.0, 110.0, 830.0]);
}

#[test]
fn turned_pages_map_their_corners() {
    let p = run(r#"{"orientation":"portrait"}"#, &[WIDE], 0.0).unwrap();
    let m = p.sides[0].items[0].matrix();
    // Clockwise: the top-left corner of the page ends up top right on the paper.
    assert_eq!(m.apply([0.0, 600.0]), [600.0, 840.0]);
    assert_eq!(m.apply([0.0, 0.0]), [0.0, 840.0]);
}

#[test]
fn paper_follows_page_size() {
    let sizes = [(600.0, 840.0), (1200.0, 840.0), (300.0, 300.0)];
    let p = run(r#"{"layout":{"type":"size","mode":"fit","paper_from_pdf":true}}"#, &sizes, 0.0).unwrap();
    let m: Vec<_> = p.sides.iter().map(|s| (s.media.paper.as_deref(), s.media.landscape, s.size())).collect();
    assert_eq!(m[0], (Some("9"), false, (600.0, 840.0)));
    assert_eq!(m[1], (Some("8"), true, (1200.0, 840.0)));
    assert_eq!(m[2], (None, false, (300.0, 300.0)));
    // Two-sided: a different paper cannot be the back of the previous one.
    let p = run(r#"{"duplex":"long","layout":{"type":"size","mode":"fit","paper_from_pdf":true}}"#, &sizes, 0.0).unwrap();
    assert_eq!((pages_of(&p), p.sheets), (vec![vec![0], vec![], vec![1], vec![], vec![2]], 3));
}

#[test]
fn no_white_bars() {
    // Filling covers the sheet to its very edge, whatever the printer's margins are.
    let p = run(r#"{"layout":{"type":"size","mode":"fill"}}"#, &[(500.0, 500.0)], 10.0).unwrap();
    near(p.sides[0].items[0].rect, [-120.0, 0.0, 720.0, 840.0]);
    // A file gets exactly the page's size, even next to a standard one.
    let p = run(r#"{"printer":"pdf","layout":{"type":"size","paper_from_pdf":true}}"#, &[(601.0, 839.0), (960.0, 540.0)], 0.0).unwrap();
    for (side, size) in p.sides.iter().zip([(601.0, 839.0), (960.0, 540.0)]) {
        assert_eq!(side.size(), size);
        near(side.items[0].rect, [0.0, 0.0, size.0, size.1]);
    }
}

#[test]
fn page_choice() {
    let six = [A4; 6];
    let order = |j: &str| pages_of(&run(j, &six, 0.0).unwrap()).concat();
    assert_eq!(order(r#"{"subset":"odd"}"#), [0, 2, 4]);
    assert_eq!(order(r#"{"subset":"even","reverse":true}"#), [5, 3, 1]);
    // Odd refers to the page number, not to the place in the list.
    assert_eq!(order(r#"{"pages":[1,2,5],"subset":"odd"}"#), [2]);
    assert!(run(r#"{"pages":[6]}"#, &six, 0.0).is_err());
    assert!(run(r#"{"pages":[1],"subset":"odd"}"#, &six, 0.0).is_err());
    let p = run(r#"{"duplex":"long","pages":[0,1,2]}"#, &six, 0.0).unwrap();
    assert_eq!((p.sides.len(), p.sheets), (3, 2));
}

#[test]
fn several_pages_per_sheet() {
    // Two portrait pages: landscape paper 840 x 600, cells 420 x 600, scale 0.7, 6 pt above and below.
    let p = run(r#"{"layout":{"type":"multiple"}}"#, &[A4; 3], 0.0).unwrap();
    assert_eq!((pages_of(&p), p.sides[0].media.landscape), (vec![vec![0, 1], vec![2]], true));
    near(p.sides[0].items[0].rect, [0.0, 6.0, 420.0, 594.0]);
    near(p.sides[0].items[1].rect, [420.0, 6.0, 840.0, 594.0]);

    // 2 x 2 on portrait paper with a 20 pt gap: cells 290 x 410, height 0.4833 vs 0.4881.
    let j = r#"{"layout":{"type":"multiple","cols":2,"rows":2,"order":"vertical_reversed","gap":20,"border":true}}"#;
    let p = run(j, &[A4; 4], 0.0).unwrap();
    let s = &p.sides[0];
    assert!(!s.media.landscape);
    let centre = |i: usize| ((s.items[i].rect.x0 + s.items[i].rect.x1) / 2.0, (s.items[i].rect.y0 + s.items[i].rect.y1) / 2.0);
    // Right column first, top to bottom.
    let want = [(455.0, 635.0), (455.0, 205.0), (145.0, 635.0), (145.0, 205.0)];
    for (i, w) in want.into_iter().enumerate() {
        assert!((centre(i).0 - w.0).abs() < 1e-6 && (centre(i).1 - w.1).abs() < 1e-6);
    }
    assert!((s.items[0].scale - 290.0 / 600.0).abs() < 1e-9);
    assert_eq!(s.marks.len(), 4);

    // A landscape page among portrait ones is turned inside its cell.
    let p = run(r#"{"layout":{"type":"multiple"}}"#, &[A4, WIDE, A4], 0.0).unwrap();
    assert_eq!(p.sides[0].items[1].turns, 1);
}

#[test]
fn posters() {
    // 1200 x 1680 on 600 x 840 without margins and overlap: exactly 2 x 2.
    let p = run(r#"{"layout":{"type":"poster","scale":200,"overlap":0}}"#, &[A4], 0.0).unwrap();
    let r: Vec<Rect> = p.sides.iter().map(|s| s.items[0].rect).collect();
    assert_eq!(r.len(), 4);
    near(r[0], [0.0, -840.0, 1200.0, 840.0]);
    near(r[1], [-600.0, -840.0, 600.0, 840.0]);
    near(r[3], [-600.0, 0.0, 600.0, 1680.0]);

    // Margins of 20 leave 560 x 800. With 40 pt overlap: columns (1200-40)/520 -> 3, rows (1680-40)/760 -> 3.
    let j = r#"{"duplex":"long","layout":{"type":"poster","scale":200,"overlap":40,"cut_marks":true},"orientation":"portrait"}"#;
    let p = run(j, &[A4], 20.0).unwrap();
    assert_eq!((p.sides.len(), p.sheets, p.duplex), (9, 9, Duplex::Off));
    // Neighbours show the same 40 pt strip.
    let (a, b) = (&p.sides[0].items[0], &p.sides[1].items[0]);
    assert!(((a.rect.x0 - b.rect.x0) - 520.0).abs() < 1e-9);
    // Three columns hold 1600; 400 spare, half on each side.
    assert!((a.rect.x0 - (20.0 + 200.0)).abs() < 1e-9);
    // Cut lines sit 20 pt inside shared edges only.
    let lines: Vec<_> = p.sides[0].marks.iter().filter_map(|m| if let Mark::Line { from, to, .. } = m { Some((*from, *to)) } else { None }).collect();
    assert!(lines.contains(&([560.0, 20.0], [560.0, 48.0])) && lines.contains(&([20.0, 20.0], [20.0, 48.0])), "{lines:?}");

    // Landscape tiles need fewer sheets for a wide banner.
    let p = run(r#"{"layout":{"type":"poster","overlap":0}}"#, &[(1680.0, 600.0)], 0.0).unwrap();
    assert_eq!((p.sides.len(), p.sides[0].media.landscape), (2, true));

    // Only the large page is tiled; the other one is printed normally.
    let j = r#"{"layout":{"type":"poster","scale":100,"overlap":0,"only_large":true,"labels":true}}"#;
    let p = run(j, &[A4, (840.0, 1200.0)], 20.0).unwrap();
    assert_eq!(pages_of(&p), [vec![0], vec![1], vec![1], vec![1], vec![1]]);
    let Mark::Label { text, .. } = &p.sides[2].marks[0] else { panic!() };
    assert_eq!(text, "Plan.pdf   Page 2 (1,2)   2026-01-02");
    assert!(run(r#"{"layout":{"type":"poster","scale":10000,"overlap":0}}"#, &[A4; 100], 0.0).is_err());
}

#[test]
fn booklets() {
    let eight = [(420.0, 600.0); 8];
    let order = |j: &str, n: usize| {
        let p = run(j, &eight[..n], 0.0).unwrap();
        // Read each side from left to right.
        let mut v = pages_of(&p);
        for (s, side) in v.iter_mut().zip(&p.sides) {
            let mut i: Vec<_> = side.items.iter().map(|i| (i.rect.x0 as i64, i.page + 1)).collect();
            i.sort();
            *s = i.into_iter().map(|i| i.1).collect();
        }
        (v, p.sheets, p.duplex, p.sides[0].media.landscape)
    };
    assert_eq!(
        order(r#"{"layout":{"type":"booklet"}}"#, 8),
        (vec![vec![8, 1], vec![2, 7], vec![6, 3], vec![4, 5]], 2, Duplex::Short, true)
    );
    assert_eq!(order(r#"{"layout":{"type":"booklet","binding":"right"},"reverse":true}"#, 8).0, [[1, 8], [7, 2], [3, 6], [5, 4]]);
    // Six pages: 7 and 8 are blank.
    assert_eq!(order(r#"{"layout":{"type":"booklet"}}"#, 6).0, [vec![1], vec![2], vec![6, 3], vec![4, 5]]);
    let tall = order(r#"{"layout":{"type":"booklet","binding":"left_tall"}}"#, 8);
    assert_eq!((tall.2, tall.3), (Duplex::Long, false));
    assert_eq!(order(r#"{"layout":{"type":"booklet","binding":"right_tall"}}"#, 8).0[0], [1, 8]);
    assert_eq!(order(r#"{"layout":{"type":"booklet","subset":"front"},"duplex":"long"}"#, 8), (vec![vec![8, 1], vec![6, 3]], 2, Duplex::Off, true));
    assert_eq!(order(r#"{"layout":{"type":"booklet","subset":"back","from":2,"to":2}}"#, 8).0, [[4, 5]]);
    assert!(run(r#"{"layout":{"type":"booklet","from":3}}"#, &eight, 0.0).is_err());

    // Every page appears exactly once for any length.
    for n in 1..60 {
        let p = run(r#"{"layout":{"type":"booklet"}}"#, &vec![A4; n], 0.0).unwrap();
        let mut all = pages_of(&p).concat();
        all.sort();
        assert_eq!(all, (0..n).collect::<Vec<_>>());
    }
}

#[test]
fn settings_use_contract_defaults_and_ignore_the_unknown() {
    let s: PrintSettings = serde_json::from_str(r#"{"printer":"pdf","future":1,"layout":{"type":"poster"}}"#).unwrap();
    assert_eq!((s.copies, s.collate, s.as_image, s.dpi, s.keep_text_dark, s.auto_rotate, s.center), (1, true, true, 300, true, true, true));
    assert_eq!(s.layout, LayoutKind::Poster { scale: 100.0, overlap: 0.36, cut_marks: false, labels: false, only_large: false });
    let s: PrintSettings = serde_json::from_str(r#"{"layout":{"type":"multiple"},"custom_paper":[300,400],"content":"forms_only"}"#).unwrap();
    assert_eq!(s.layout, LayoutKind::Multiple { cols: 2, rows: 1, either_way: false, order: Order::Horizontal, border: false, gap: 0.0 });
    assert_eq!((s.custom_paper, s.content), (Some([300.0, 400.0]), Content::FormsOnly));
    for bad in [r#"{"custom_paper":[1,1]}"#, r#"{"layout":{"type":"multiple","cols":0}}"#, r#"{"layout":{"type":"size","mode":"custom","scale":0}}"#] {
        assert!(run(bad, &[A4], 0.0).is_err(), "{bad}");
    }
}
