mod common;
use common::*;
use lopdf::{dictionary, Stream};
use content_engine::{Align, Font};
use core_engine::{Color, Rect};
use atlas_engine::{structure as st, WorkingDoc};
use vulcan_engine::content::{self, Kind, PageObject};

fn objects(w: &mut WorkingDoc, page: usize) -> Vec<PageObject> {
    read(w, |d| content::list(d, page).unwrap())
}
fn with_text(w: &mut WorkingDoc, page: usize, s: &str) -> PageObject {
    let all = objects(w, page);
    all.iter().find(|o| o.text.as_deref().is_some_and(|t| t.contains(s))).unwrap_or_else(|| panic!("{s}: {all:?}")).clone()
}
fn page(content: &str) -> WorkingDoc {
    let mut w = vulcan_engine::new_doc::blank(612.0, 792.0, 1).unwrap();
    edit(&mut w, |tx| {
        let id = st::page(tx, 0)?;
        let c = tx.add(Stream::new(Default::default(), content.as_bytes().to_vec()));
        let im = tx.add(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 1,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 },
            vec![255, 0, 0, 0, 0, 255],
        ));
        let font = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" };
        let d = tx.dict_mut(id)?;
        d.set("Contents", c);
        d.set("Resources", dictionary! { "Font" => dictionary! { "F1" => font }, "XObject" => dictionary! { "Im" => im } });
        Ok(())
    });
    w
}

#[test]
fn lists_lines_with_position_style_and_colour() {
    let mut w = fixture("report.pdf");
    let t = with_text(&mut w, 0, "Section 1");
    assert_eq!((t.size, t.font, t.color), (Some(24.0), Some(Font::SANS_BOLD), Some(Color::parse("#0f172a").unwrap())));
    assert!((t.rect.x0 - 56.0).abs() < 0.5 && t.rect.y0 > 740.0 && t.editable);
    let paths = objects(&mut w, 0).into_iter().filter(|o| o.kind == Kind::Path).count();
    assert_eq!(paths, 6);
    let mut s = fixture("secret.pdf");
    let nested = with_text(&mut s, 0, "FORMSECRET");
    assert!(!nested.editable && nested.reason.is_some());
    assert!(s.edit("x", |tx| content::delete(tx, 0, &[nested.id.clone()])).is_err());
}

#[test]
fn pieces_of_a_line_are_one_object_and_columns_are_not() {
    let mut w = page("BT /F1 12 Tf 72 700 Td (Hel) Tj (lo) Tj [(wo) 20 (rld) -300 (again)] TJ ET\n\
        BT /F1 12 Tf 1 0 0 1 300 700 Tm (Column) Tj ET BT /F1 12 Tf 3 Tr 72 600 Td (hidden) Tj ET");
    let t: Vec<_> = objects(&mut w, 0).into_iter().filter_map(|o| o.text).collect();
    assert_eq!(t, ["Helloworld again", "Column"]);
}

#[test]
fn editing_text_leaves_the_rest_of_the_page_alone() {
    let mut w = page("BT /F1 14 Tf 1 0 0 rg 72 700 Td 20 TL (First line) Tj 0 0 1 rg (blue tail) Tj (Second) ' (Third) ' ET\n\
        0 0 0 rg 100 100 50 50 re f");
    let before = render(&w, 0);
    let tail = with_text(&mut w, 0, "blue tail").rect;
    let id = with_text(&mut w, 0, "First line").id;
    edit(&mut w, |tx| content::edit_text(tx, 0, &id, "Changed", None, None, None));
    let t = with_text(&mut w, 0, "Changed");
    assert_eq!((t.color, t.size), (Some(Color::parse("#ff0000").unwrap()), Some(14.0)));
    assert!(!text(&w, 0).contains("First"));
    let now = with_text(&mut w, 0, "blue tail").rect;
    assert!((now.x0 - tail.x0).abs() < 0.01 && (now.y0 - tail.y0).abs() < 0.01, "{now:?} {tail:?}");
    edit(&mut w, |tx| content::edit_text(tx, 0, &t.id, "First line", None, None, None));
    assert!(difference(&before, &render(&w, 0)) < 0.0001);
    assert!(w.edit("x", |tx| content::edit_text(tx, 0, &id, "no", None, None, None)).is_err());

    let id = with_text(&mut w, 0, "Second").id;
    edit(&mut w, |tx| {
        content::edit_text(tx, 0, &id, "Größer Ω\nzwei", Some(Font::SANS_BOLD), Some(20.0), Some(Color::parse("#00aa00")?))
    });
    let t = with_text(&mut w, 0, "Größer");
    assert_eq!((t.size, t.color, t.font), (Some(20.0), Some(Color::parse("#00aa00").unwrap()), Some(Font::SANS_BOLD)));
    let third = with_text(&mut w, 0, "Third");
    assert!((third.rect.x0 - 72.0).abs() < 0.01 && third.size == Some(14.0));
    assert_eq!(third.color, Some(Color::parse("#0000ff").unwrap()));
    keep(&w, "text-edit");
}

#[test]
fn a_subset_font_is_only_used_for_characters_it_has() {
    content_engine::set_font_dirs(vec!["/usr/share/fonts".into(), "C:/Windows/Fonts".into()]);
    let mut w = vulcan_engine::new_doc::blank(400.0, 200.0, 1).unwrap();
    edit(&mut w, |tx| {
        content::add_text(tx, 0, Rect::new(20.0, 50.0, 380.0, 150.0), "ЖАБА", Font::SANS, 30.0, Color::BLACK, Align::Left)
    });
    if !text(&w, 0).contains("ЖАБА") {
        return;
    }
    let fonts = |w: &mut WorkingDoc| read(w, |d| vulcan_engine::info::get(d, &[]).fonts.len());
    let n = fonts(&mut w);
    let id = with_text(&mut w, 0, "ЖАБА").id;
    edit(&mut w, |tx| content::edit_text(tx, 0, &id, "БАЖА", None, None, None));
    assert!(text(&w, 0).contains("БАЖА"));
    assert_eq!(fonts(&mut w), n, "the original font covers these letters");
    let id = with_text(&mut w, 0, "БАЖА").id;
    edit(&mut w, |tx| content::edit_text(tx, 0, &id, "ЩИТ", None, None, None));
    assert!(text(&w, 0).contains("ЩИТ"), "{}", text(&w, 0));
    keep(&w, "subset");
}

#[test]
fn moving_and_deleting_inside_nested_transforms() {
    let mut w = page("q 2 0 0 2 10 10 cm q 0 1 -1 0 100 20 cm 40 0 0 20 0 0 cm /Im Do Q Q\n\
        q .5 0 0 .5 0 0 cm BT /F1 40 Tf 100 1200 Td (Half) Tj ( size) Tj ET 0 1 0 rg 800 200 100 100 re f Q");
    let find = |w: &mut WorkingDoc, k| objects(w, 0).into_iter().find(|o| o.kind == k).unwrap();
    assert_eq!(find(&mut w, Kind::Image).rect, Rect::new(170.0, 50.0, 210.0, 130.0));
    assert_eq!(with_text(&mut w, 0, "Half size").size, Some(20.0));
    let close = |a: Rect, b: Rect| {
        assert!([a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1].iter().all(|d| d.abs() < 0.02), "{a:?} {b:?}")
    };
    for (kind, to) in [
        (Kind::Image, Rect::new(300.0, 300.0, 340.0, 400.0)),
        (Kind::Path, Rect::new(20.0, 20.0, 120.0, 60.0)),
        (Kind::Text, Rect::new(200.0, 500.0, 400.0, 540.0)),
    ] {
        let id = find(&mut w, kind).id;
        edit(&mut w, |tx| content::relocate(tx, 0, &id, to));
        close(find(&mut w, kind).rect, to);
    }
    let b = render(&w, 0);
    assert_eq!(color_at(&b, 70, 792 - 40), [0, 255, 0]);
    assert_eq!(color_at(&b, 320, 792 - 310), [255, 0, 0]);
    keep(&w, "moved");
    let ids: Vec<String> = objects(&mut w, 0).into_iter().map(|o| o.id).collect();
    edit(&mut w, |tx| content::delete(tx, 0, &ids));
    assert!(objects(&mut w, 0).is_empty());
    assert!(render(&w, 0).data.iter().all(|v| *v == 255));
}

#[test]
fn replacing_an_image_keeps_its_place_without_distortion() {
    let mut w = fixture("secret.pdf");
    let old = objects(&mut w, 0).into_iter().find(|o| o.kind == Kind::Image).unwrap();
    edit(&mut w, |tx| content::replace_image(tx, 0, &old.id, &png(100, 100, 255)));
    let new = objects(&mut w, 0).into_iter().find(|o| o.kind == Kind::Image).unwrap();
    assert!((new.rect.width() - new.rect.height()).abs() < 0.01 && (new.rect.height() - old.rect.height()).abs() < 0.01);
    assert!(((new.rect.x0 + new.rect.x1) - (old.rect.x0 + old.rect.x1)).abs() < 0.01);
    keep(&w, "image");
}

#[test]
fn added_content_is_upright_on_rotated_pages_and_editable() {
    let mut w = fixture("rotated.pdf");
    for i in 0..4 {
        let r = read(&mut w, |d| {
            let g = st::geometry(d, st::pages(d)[i]);
            g.from_display().apply_rect(&Rect::new(300.0, 300.0, 500.0, 400.0))
        });
        edit(&mut w, |tx| content::add_text(tx, i, r, "Added words", Font::SANS, 20.0, Color::BLACK, Align::Left));
        edit(&mut w, |tx| content::add_image(tx, i, r, &png(20, 10, 0)));
        let v = view(&w).text_runs(i).unwrap();
        let run = v.iter().find(|r| r.text.contains("Added")).unwrap();
        let rotate = read(&mut w, |d| st::geometry(d, st::pages(d)[i]).rotate) as f64;
        assert!((run.angle - rotate).rem_euclid(360.0).min((rotate - run.angle).rem_euclid(360.0)) < 0.5, "{i} {}", run.angle);
        let o = with_text(&mut w, i, "Added words");
        assert!(o.editable);
        let b = render(&w, i);
        assert_eq!(color_at(&b, 320, b.height - 350), [220, 30, 30]);
    }
    keep(&w, "added");
}

#[test]
fn replaced_text_is_not_kept_as_actual_text() {
    let mut w = page("BT /F1 12 Tf 72 700 Td /Span <</MCID 3 /ActualText (Secret)>> BDC (Secret) Tj EMC ET");
    let id = with_text(&mut w, 0, "Secret").id;
    edit(&mut w, |tx| content::edit_text(tx, 0, &id, "Public", None, None, None));
    read(&mut w, |d| {
        let c = String::from_utf8_lossy(&d.get_page_content(st::pages(d)[0])).into_owned();
        assert!(c.contains("/MCID 3") && !c.contains("ActualText"), "{c}");
    });
}

#[test]
fn shared_streams_are_not_changed_on_other_pages() {
    let mut w = page("BT /F1 12 Tf 72 700 Td (Shared) Tj ET");
    edit(&mut w, |tx| vulcan_engine::pages::duplicate(tx, &[0]));
    let id = with_text(&mut w, 1, "Shared").id;
    edit(&mut w, |tx| content::edit_text(tx, 1, &id, "Mine", None, None, None));
    assert!(text(&w, 0).contains("Shared") && text(&w, 1).contains("Mine"));
}

#[test]
fn text_added_with_a_click_keeps_its_lines() {
    for (page, file) in [(0, "report.pdf"), (1, "rotated.pdf")] {
        for size in [11.0, 16.0, 24.0] {
            let mut w = fixture(file);
            edit(&mut w, |tx| content::add_text(tx, page, Rect::new(90.0, 200.0, 90.0, 200.0), "jeffrey\nWave Toffee", Font::SANS, size, Color::BLACK, Align::Left));
            let found: Vec<String> = read(&mut w, |d| content::list(d, page).unwrap()).into_iter().filter_map(|o| o.text).collect();
            assert!(found.iter().any(|t| t == "jeffrey") && found.iter().any(|t| t == "Wave Toffee"), "{file} {size}: {found:?}");
        }
    }
}
