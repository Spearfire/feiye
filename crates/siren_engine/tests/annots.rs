mod common;
use common::*;
use serde_json::json;
use siren_engine::*;
use core_engine::Rect;
use atlas_engine::lopdf::{dictionary, Object};
use atlas_engine::structure as st;
use atlas_engine::WorkingDoc;

fn gallery(page: usize) -> Vec<serde_json::Value> {
    let q = |x: f64, y: f64, w: f64| json!([[[x, y + 14.0], [x + w, y + 14.0], [x, y], [x + w, y]]]);
    let m = json!({"scale": 0.0352778, "unit": "cm", "precision": 2});
    vec![
        json!({"page": page, "kind": "highlight", "quads": q(60., 640., 120.), "author": "Ann", "contents": "Check this"}),
        json!({"page": page, "kind": "underline", "quads": q(60., 610., 120.)}),
        json!({"page": page, "kind": "squiggly", "quads": q(60., 585., 120.), "color": "#dc2626"}),
        json!({"page": page, "kind": "strikeout", "quads": q(60., 560., 120.)}),
        json!({"page": page, "kind": "replace", "quads": q(60., 535., 120.), "contents": "new words"}),
        json!({"page": page, "kind": "redact", "quads": q(60., 505., 120.), "overlay_text": "GONE"}),
        json!({"page": page, "kind": "caret", "rect": [200, 640, 212, 654]}),
        json!({"page": page, "kind": "note", "rect": [230, 640, 250, 660], "contents": "Hello"}),
        json!({"page": page, "kind": "textbox", "rect": [60, 420, 190, 480], "color": "#1d4ed8", "fill": "#eff6ff",
               "contents": "Text box with naïve wrapping – Zażółć 日本", "font": {"family": "serif", "bold": true, "italic": false}, "font_size": 11}),
        json!({"page": page, "kind": "callout", "rect": [260, 420, 370, 460], "contents": "Look here", "points": [[215, 400], [240, 440], [260, 440]]}),
        json!({"page": page, "kind": "typewriter", "rect": [400, 440, 400, 440], "contents": "Typed\ntwo lines", "color": "#7c3aed"}),
        json!({"page": page, "kind": "ink", "strokes": [[[210, 520], [225, 560], [240, 520], [255, 560], [270, 520]], [[210, 505], [270, 505]]], "opacity": 0.6, "width": 4}),
        json!({"page": page, "kind": "line", "points": [[300, 560], [380, 520]], "dash": "dashed", "width": 2}),
        json!({"page": page, "kind": "arrow", "points": [[300, 540], [380, 500]], "width": 2, "color": "#16a34a"}),
        json!({"page": page, "kind": "square", "rect": [400, 500, 460, 560], "fill": "#fef08a", "width": 3, "dash": "dotted"}),
        json!({"page": page, "kind": "circle", "rect": [470, 500, 530, 560], "opacity": 0.5, "fill": "#93c5fd"}),
        json!({"page": page, "kind": "polygon", "points": [[60, 330], [90, 390], [130, 340]], "fill": "#bbf7d0"}),
        json!({"page": page, "kind": "polyline", "points": [[150, 330], [170, 390], [190, 340], [215, 385]], "line_ends": ["circle", "open_arrow"]}),
        json!({"page": page, "kind": "cloud", "points": [[240, 330], [240, 390], [330, 390], [330, 330]]}),
        json!({"page": page, "kind": "stamp", "stamp": "Approved", "rect": [350, 340, 500, 385]}),
        json!({"page": page, "kind": "stamp", "stamp": "SignHere", "rect": [60, 270, 180, 300]}),
        json!({"page": page, "kind": "stamp", "stamp": "DynamicReviewed", "author": "Ann Example", "rect": [200, 260, 380, 305]}),
        json!({"page": page, "kind": "stamp", "stamp": "Confidential", "rotation": -30, "rect": [400, 230, 520, 320]}),
        json!({"page": page, "kind": "distance", "points": [[60, 230], [200, 200]], "measure": m}),
        json!({"page": page, "kind": "perimeter", "points": [[220, 200], [260, 240], [360, 210]], "measure": m}),
        json!({"page": page, "kind": "area", "points": [[400, 160], [400, 215], [500, 215], [520, 160]], "measure": m, "fill": "#fee2e2"}),
        json!({"page": page, "kind": "angle", "points": [[330, 270], [330, 200], [390, 200]], "measure": m}),
    ]
}

#[test]
fn every_kind_survives_a_round_trip_and_draws() {
    for (file, pages) in [("report.pdf", vec![1]), ("rotated.pdf", vec![0, 1, 2, 3])] {
        let mut w = fixture(file);
        let before: Vec<_> = pages.iter().map(|p| render(&w.bytes(), *p, true)).collect();
        for &page in &pages {
            let want = gallery(page);
            let made = w.edit("Add", |tx| add(tx, want.iter().cloned().map(props).collect())).unwrap();
            assert_eq!(made.len(), want.len());
            for (a, j) in made.iter().zip(&want) {
                let a = serde_json::to_value(a).unwrap();
                for key in ["kind", "contents", "author", "points", "quads", "strokes", "width", "dash", "fill", "line_ends", "font", "stamp", "opacity"] {
                    let same = j.get(key).is_none_or(|v| {
                        let n = |v: &serde_json::Value| v.as_f64();
                        &a[key] == v || (n(&a[key]).is_some() && n(&a[key]) == n(v)) || flat(&a[key]) == flat(v) && !flat(v).is_empty()
                    });
                    assert!(same, "{} {key}: {} instead of {}", j["kind"], a[key], j[key]);
                }
            }
        }
        let again = reread(&w);
        assert_eq!(again.len(), 27 * pages.len());
        for (p, before) in pages.iter().zip(&before) {
            assert!(difference(before, &render(&w.bytes(), *p, true)) > 0.03);
        }
        keep(&format!("gallery-{file}"), &w.bytes());
        keep_picture(&format!("pdfium-{file}.png"), &render(&w.bytes(), 1, true));
        w.undo().unwrap();
        assert_eq!(list(w.doc().unwrap(), None).unwrap().len(), 27 * (pages.len() - 1), "adding is one undo step");
    }
}
fn flat(v: &serde_json::Value) -> Vec<f64> {
    match v {
        serde_json::Value::Array(a) => a.iter().flat_map(flat).collect(),
        v => v.as_f64().into_iter().collect(),
    }
}

#[test]
fn listing_matches_the_contract() {
    let mut w = fixture("report.pdf");
    let a = add_one(&mut w, json!({"page": 0, "kind": "distance", "points": [[0, 100], [72, 100]], "measure": {"scale": 0.0352778, "unit": "cm", "precision": 2}}));
    let j = serde_json::to_value(&a).unwrap();
    assert_eq!(j["measure"]["label"], "2.54 cm");
    assert_eq!(j["contents"], "2.54 cm");
    assert_eq!(j["line_ends"], json!(["closed_arrow", "closed_arrow"]));
    assert_eq!((&j["locked"], &j["hidden"], &j["printable"], &j["editable"]), (&json!(false), &json!(false), &json!(true), &json!(true)));
    assert!(j["created"].as_str().unwrap().ends_with('Z') && j["rect"].as_array().unwrap().len() == 4);
    let a = change(&mut w, &a.id, json!({"points": [[0, 100], [144, 100]]}));
    assert_eq!(a.contents, "5.08 cm");
    change(&mut w, &a.id, json!({"contents": "gap"}));
    let a = change(&mut w, &a.id, json!({"measure": {"scale": 1.0, "unit": "pt", "precision": 0}}));
    assert_eq!((a.contents.as_str(), a.measure.unwrap().label.unwrap().as_str()), ("gap", "144 pt"));
}

#[test]
fn measurements_keep_every_digit() {
    let mm = 25.4 / 72.0;
    let line = |page: usize, m: f64| json!({"page": page, "kind": "distance", "points": [[100.123456789, 200.0], [100.123456789 + 1000.0 / 100.0 * m / mm, 200.0]],
        "measure": {"scale": mm / 1000.0 * 100.0, "unit": "m", "precision": 9}});
    for file in ["report.pdf", "rotated.pdf"] {
        let mut w = fixture(file);
        let a = add_one(&mut w, line(0, 12.345678901));
        let label = |a: &Annot| a.measure.clone().unwrap().label.unwrap();
        assert_eq!(label(&a), "12.345678901 m");
        let a = w.edit("Move", |tx| shift(tx, &[a.id.clone()], 33.333333333, -7.77)).unwrap().pop().unwrap();
        let a = w.edit("Paste", |tx| duplicate(tx, &[a.id.clone()], 0, 0.1, 0.2)).unwrap().pop().unwrap();
        assert_eq!(label(&a), "12.345678901 m");
        assert_eq!(reread(&w).iter().map(label).collect::<Vec<_>>(), ["12.345678901 m"; 2], "in the file too");
    }
    let mut w = fixture("report.pdf");
    let large = w.edit("Unit", |tx| {
        let id = st::page(tx, 1)?;
        tx.dict_mut(id)?.set("UserUnit", 10);
        Ok(st::geometry(tx, id).unit)
    });
    assert_eq!(large.unwrap(), 10.0);
    let a = add_one(&mut w, line(1, 1.5));
    let m = a.measure.clone().unwrap();
    assert_eq!(m.label.unwrap(), "15.000000000 m");
    assert!((m.scale / (mm / 10.0) - 1.0).abs() < 1e-12, "the scale is per point everywhere");
    let b = w.edit("Paste", |tx| duplicate(tx, &[a.id.clone()], 0, 0.0, 0.0)).unwrap().pop().unwrap();
    assert_eq!(b.measure.unwrap().label.unwrap(), "1.500000000 m");
    let a = add_one(&mut w, line(0, 1.0));
    let id = a.id.split(' ').next().unwrap().parse().unwrap();
    w.edit("Stretch", |tx| {
        let mut m = st::dict(tx, tx.get_dictionary((id, 0)).unwrap(), "Measure").unwrap().clone();
        m.set("Y", vec![Object::Dictionary(dictionary! { "Type" => "NumberFormat", "U" => Object::string_literal("m"), "C" => 7 })]);
        tx.dict_mut((id, 0))?.set("Measure", m);
        Ok(())
    })
    .unwrap();
    assert!(reread(&w).iter().find(|x| x.id == a.id).unwrap().measure.is_none());
}

#[test]
fn an_angle_is_drawn_and_read_back() {
    let mut w = fixture("report.pdf");
    let m = json!({"scale": 1.0, "unit": "mm", "precision": 1});
    let a = add_one(&mut w, json!({"page": 0, "kind": "angle", "points": [[200, 100], [100, 100], [150, 186.60254037844386]], "measure": m}));
    assert_eq!((a.kind, a.contents.as_str()), (Kind::Angle, "60.0°"));
    let a = change(&mut w, &a.id, json!({"points": [[200, 100], [100, 100], [100, 5]]}));
    assert_eq!(a.contents, "90.0°");
    assert_eq!(reread(&w)[0].kind, Kind::Angle);
}

#[test]
fn moving_and_resizing() {
    let mut w = fixture("report.pdf");
    let near = |a: Rect, b: [f64; 4]| <[f64; 4]>::from(a).iter().zip(b).all(|(x, y)| (x - y).abs() < 0.6);
    for j in gallery(1) {
        let a = add_one(&mut w, j);
        let r = a.rect;
        let moved = w.edit("Move", |tx| shift(tx, &[a.id.clone()], 10.0, -5.0)).unwrap().pop().unwrap();
        assert!(near(moved.rect, [r.x0 + 10., r.y0 - 5., r.x1 + 10., r.y1 - 5.]), "{:?}", a.kind);
        if let (Some(p), Some(q)) = (&a.points, &moved.points) {
            assert!((p[0][0] + 10.0 - q[0][0]).abs() < 0.01);
        }
        let want = [r.x0, r.y0, r.x1 + 40.0, r.y1 + 20.0];
        let big = change(&mut w, &a.id, json!({"rect": want}));
        if !matches!(a.kind, Kind::Distance | Kind::Perimeter | Kind::Angle) && !a.kind.has_quads() {
            assert!(near(big.rect, want), "{:?}: {:?} instead of {want:?}", a.kind, big.rect);
        }
    }
}

#[test]
fn replies_status_and_cleanup() {
    let mut w = fixture("report.pdf");
    let links = annots_on(&mut w, 2);
    let a = add_one(&mut w, json!({"page": 2, "kind": "replace", "quads": [[[60, 640], [160, 640], [60, 626], [160, 626]]], "contents": "x"}));
    let other = add_one(&mut w, json!({"page": 2, "kind": "square", "rect": [10, 10, 50, 50]}));
    let r = w.edit("Reply", |tx| reply(tx, &a.id, "Agreed ✓", "Bo")).unwrap();
    let rr = w.edit("Reply", |tx| reply(tx, &r.id, "Thanks", "Ann")).unwrap();
    for (s, who) in [(Status::Accepted, "Bo"), (Status::Rejected, "Cy"), (Status::Completed, "Bo")] {
        w.edit("Status", |tx| set_status(tx, &a.id, s, who)).unwrap();
    }
    let l = reread(&w);
    assert_eq!(l.len(), 4);
    let get = |id: &str| l.iter().find(|x| x.id == id).unwrap();
    assert_eq!(get(&a.id).status.as_deref(), Some("Completed"));
    assert_eq!(get(&r.id).reply_to.as_deref(), Some(a.id.as_str()));
    assert_eq!(get(&rr.id).reply_to.as_deref(), Some(r.id.as_str()));
    assert!(!get(&r.id).hidden && get(&r.id).contents == "Agreed ✓");
    assert_eq!(annots_on(&mut w, 2), links + 8);
    w.edit("Status", |tx| set_status(tx, &a.id, Status::None, "Bo")).unwrap();
    assert_eq!(reread(&w).iter().find(|x| x.id == a.id).unwrap().status, None);

    w.edit("Delete", |tx| delete(tx, &[a.id.clone()])).unwrap();
    let l = reread(&w);
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].id, other.id);
    assert_eq!(annots_on(&mut w, 2), links + 1, "no strikeout, replies or marks left behind");
}

#[test]
fn locked_comments_resist() {
    let mut w = fixture("report.pdf");
    let a = add_one(&mut w, json!({"page": 0, "kind": "square", "rect": [10, 10, 50, 50], "locked": true}));
    assert!(w.edit("x", |tx| delete(tx, &[a.id.clone()])).is_err());
    assert!(w.edit("x", |tx| update(tx, &[a.id.clone()], &props(json!({"color": "#000000"})))).is_err());
    assert_eq!(change(&mut w, &a.id, json!({"contents": "still fine"})).contents, "still fine");
    assert!(!change(&mut w, &a.id, json!({"locked": false})).locked);
    w.edit("x", |tx| delete(tx, &[a.id.clone()])).unwrap();
}

fn foreign() -> WorkingDoc {
    let mut w = fixture("report.pdf");
    w.edit("Foreign", |tx| {
        let mut art = content_engine::Canvas::new();
        art.fill_color(core_engine::Color::parse("#ff00ff")?).rect(&Rect::new(0., 0., 10., 5.)).paint(content_engine::Paint::Fill);
        let art = art.into_form(tx, &Rect::new(0., 0., 10., 5.), &core_engine::Matrix::IDENTITY);
        let ints = |v: &[i64]| Object::Array(v.iter().map(|i| Object::Integer(*i)).collect());
        let list = tx.add(vec![
            Object::Dictionary(dictionary! { "Subtype" => "Highlight", "Rect" => ints(&[60, 600, 160, 614]), "Custom" => 7,
                "QuadPoints" => ints(&[60, 600, 160, 600, 160, 614, 60, 614]), "C" => vec![0.into(), 1.into(), 0.into(), 0.into()] }),
            Object::Dictionary(dictionary! { "Subtype" => "Stamp", "Name" => "SBApproved", "Rect" => ints(&[200, 600, 300, 650]),
                "AP" => dictionary! { "N" => art }, "Vendor" => Object::string_literal("keep me") }),
            Object::Dictionary(dictionary! { "Subtype" => "Link", "Rect" => ints(&[0, 0, 9, 9]) }),
            Object::Dictionary(dictionary! { "Subtype" => "FreeText", "Rect" => ints(&[60, 500, 200, 540]),
                "DA" => Object::string_literal("0 0 1 rg /Helv 14 Tf"), "RC" => Object::string_literal("<body><p>Rich &amp; <b>bold</b></p></body>") }),
            Object::Dictionary(dictionary! { "Subtype" => "Screen", "Rect" => ints(&[0, 0, 9, 9]) }),
            Object::Null,
        ]);
        for p in 0..2 {
            let id = st::page(tx, p)?;
            tx.dict_mut(id)?.set("Annots", list);
        }
        Ok(())
    })
    .unwrap();
    w
}

#[test]
fn foreign_comments_keep_what_we_do_not_understand() {
    let mut w = foreign();
    let l = list(w.doc().unwrap(), Some(0)).unwrap();
    assert_eq!(l.iter().map(|a| a.kind).collect::<Vec<_>>(), [Kind::Highlight, Kind::Stamp, Kind::Textbox, Kind::Other]);
    assert_eq!(l[0].quads.as_ref().unwrap()[0], [[60., 614.], [160., 614.], [60., 600.], [160., 600.]]);
    assert_eq!(l[0].color.unwrap().to_string(), "#ff00ff");
    assert_eq!(l[2].contents, "Rich & bold");
    assert!(!l[3].editable);

    let a = change(&mut w, &l[0].id, json!({"color": "#00ff00"}));
    let s = change(&mut w, &l[1].id, json!({"rotation": 90}));
    assert!((s.rect.width() - 50.0).abs() < 0.1 && (s.rect.height() - 100.0).abs() < 0.1, "{:?}", s.rect);
    assert_eq!(s.rotation, Some(90.0));
    let s = change(&mut w, &s.id, json!({"rotation": 0, "opacity": 0.5}));
    assert!((s.rect.width() - 100.0).abs() < 0.1 && s.rotation.is_none());
    let d = w.doc().unwrap();
    let get = |id: &str| {
        let n: u32 = id.split(' ').next().unwrap().parse().unwrap();
        d.get_dictionary((n, 0)).unwrap()
    };
    assert_eq!(st::int(d, get(&a.id), "Custom"), Some(7));
    assert_eq!(st::text(d, get(&s.id), "Vendor").as_deref(), Some("keep me"));
    assert!(get(&a.id).has(b"AP"));
    assert_eq!(list(d, Some(1)).unwrap()[0].id, "@1:0");
    keep("foreign.pdf", &w.bytes());
}

#[test]
fn erasing_splits_strokes() {
    let mut w = fixture("report.pdf");
    let a = add_one(&mut w, json!({"page": 0, "kind": "ink", "width": 2, "strokes": [[[100, 100], [200, 100]], [[100, 150], [200, 150]]]}));
    let hit = w.edit("Erase", |tx| erase(tx, 0, &[[150., 90.], [150., 110.]], 9.0)).unwrap();
    assert_eq!(hit, [a.id.clone()]);
    let s = reread(&w)[0].strokes.clone().unwrap();
    assert_eq!(s.len(), 3);
    assert!(s[0][0] == [100., 100.] && (s[0][1][0] - 140.0).abs() < 0.3, "{:?}", s[0]);
    assert!(w.edit("Erase", |tx| erase(tx, 0, &[[400., 400.]], 5.0)).unwrap().is_empty());
    let undo = w.undo_label().map(String::from);
    w.edit("Miss", |tx| erase(tx, 0, &[[400., 400.]], 5.0)).unwrap();
    assert_eq!(w.undo_label().map(String::from), undo, "missing leaves no undo step");
    w.edit("Erase", |tx| erase(tx, 0, &[[90., 100.], [210., 100.], [210., 150.], [90., 150.]], 9.0)).unwrap();
    assert!(reread(&w).is_empty());
}

#[test]
fn pictures_and_files() {
    use base64::Engine;
    let mut w = fixture("report.pdf");
    let mut png = vec![];
    let img = image::RgbaImage::from_fn(60, 30, |x, _| if x < 30 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 0]) });
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let mut jpg = vec![];
    image::RgbImage::from_pixel(40, 40, image::Rgb([0, 160, 0])).write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg).unwrap();
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let before = render(&w.bytes(), 1, true);
    add_one(&mut w, json!({"page": 1, "kind": "stamp", "image_data": format!("data:image/png;base64,{}", b64(&png)), "rect": [300, 20, 420, 80]}));
    add_one(&mut w, json!({"page": 1, "kind": "stamp", "image_data": b64(&jpg), "rect": [430, 20, 490, 80], "opacity": 0.5}));
    let after = render(&w.bytes(), 1, true);
    let px = |b: &apollo_engine::Bitmap, x: usize, up: usize| {
        let i = ((b.height as usize - up) * b.width as usize + x) * 4;
        [b.data[i], b.data[i + 1], b.data[i + 2]]
    };
    assert_eq!(px(&after, 330, 50).iter().max(), Some(&255));
    assert_ne!(px(&after, 330, 50), px(&before, 330, 50));
    assert_eq!(px(&after, 390, 50), px(&before, 390, 50), "transparent stays transparent");
    let green = px(&after, 460, 50);
    assert!(green[1] > 190 && green[0] > 110 && green[0] < 145, "half faded {green:?}");

    let dir = std::env::temp_dir().join(format!("siren_engine-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("data é.txt"), "payload").unwrap();
    let a = add_one(&mut w, json!({"page": 0, "kind": "file", "file_path": dir.join("data é.txt"), "rect": [50, 50, 50, 50]}));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(a.file_name.as_deref(), Some("data é.txt"));
    assert_eq!(attachment(w.doc().unwrap(), &a.id).unwrap(), ("data é.txt".into(), b"payload".to_vec()));
    keep("pictures.pdf", &w.bytes());
}

#[test]
fn flattening_looks_the_same_and_leaves_nothing_behind() {
    for (file, page) in [("report.pdf", 1), ("rotated.pdf", 1), ("rotated.pdf", 3)] {
        let mut w = fixture(file);
        let all: Vec<_> = gallery(page).into_iter().map(props).collect();
        w.edit("Add", |tx| add(tx, all)).unwrap();
        let hidden = add_one(&mut w, json!({"page": page, "kind": "square", "rect": [10, 10, 90, 90], "fill": "#000000", "hidden": true}));
        let first = list(w.doc().unwrap(), Some(page)).unwrap()[0].id.clone();
        w.edit("Reply", |tx| reply(tx, &first, "r", "a")).unwrap();
        let before = render(&w.bytes(), page, true);
        assert_eq!(w.edit("Flatten", |tx| flatten(tx, Some(&[page]), false)).unwrap(), 26);
        let left = reread(&w);
        assert_eq!(left.len(), 2, "{:?}", left.iter().map(|a| a.kind).collect::<Vec<_>>());
        assert!(left.iter().any(|a| a.id == hidden.id) && left.iter().any(|a| a.kind == Kind::Redact));
        let d = difference(&before, &render(&w.bytes(), page, true));
        assert!(d < 0.002, "{file} {page}: {d}");
        keep(&format!("flat-{page}-{file}"), &w.bytes());
    }
}

#[test]
fn flattening_a_form_removes_its_fields() {
    let mut w = fixture("form.pdf");
    let before = render(&w.bytes(), 0, true);
    let n = w.edit("Flatten", |tx| flatten(tx, None, true)).unwrap();
    assert!(n > 0);
    keep("flat-form.pdf", &w.bytes());
    assert!(difference(&before, &render(&w.bytes(), 0, true)) < 0.01);
    assert_eq!(w.edit("Flatten", |tx| flatten(tx, None, true)).unwrap(), 0);
}

#[test]
fn erasing_several_strokes_written_into_the_page() {
    let mut w = fixture("report.pdf");
    let page = 1;
    w.edit("Foreign", |tx| {
        let id = st::page(tx, page)?;
        let ink = |y: i64| {
            let line = vec![100.into(), y.into(), 200.into(), y.into()];
            dictionary! { "Type" => "Annot", "Subtype" => "Ink", "Rect" => vec![100.into(), (y - 2).into(), 200.into(), (y + 2).into()],
                "InkList" => vec![Object::Array(line)] }
        };
        let list: Vec<Object> = [100, 110, 120].map(|y| ink(y).into()).into();
        tx.dict_mut(id)?.set("Annots", list);
        Ok(())
    })
    .unwrap();
    let along = |y: f64| vec![[90.0, y], [210.0, y]];
    assert_eq!(w.edit("Erase", |tx| erase(tx, page, &along(105.0), 8.0)).unwrap().len(), 2);
    assert_eq!(w.edit("Erase", |tx| erase(tx, page, &[[150.0, 120.0]], 10.0)).unwrap().len(), 1);
    let left = reread(&w);
    assert_eq!(left.iter().filter(|a| a.page == page).count(), 1);
    assert_eq!(left.iter().find(|a| a.page == page).unwrap().strokes.as_ref().unwrap().len(), 2);
}

#[test]
fn a_copied_text_replacement_keeps_its_struck_out_words() {
    let mut w = fixture("report.pdf");
    let q = json!([[[60, 640], [160, 640], [60, 626], [160, 626]]]);
    let a = add_one(&mut w, json!({"page": 1, "kind": "replace", "quads": q, "contents": "x"}));
    let before = annots_on(&mut w, 1);
    let made = w.edit("Copy", |tx| duplicate(tx, &[a.id.clone()], 1, 0.0, -100.0)).unwrap().pop().unwrap();
    assert_eq!(annots_on(&mut w, 1), before + 2);
    let copy = reread(&w).into_iter().find(|x| x.id == made.id).unwrap();
    assert_eq!((copy.kind, copy.quads.unwrap()[0][0]), (Kind::Replace, [60.0, 540.0]));
}

#[test]
fn typed_text_keeps_its_lines() {
    content_engine::set_bundled_fonts(root().join("apps/desktop/src-tauri/fonts"));
    let lines = |a: &Annot| ((a.rect.y1 - a.rect.y0 - 2.0) / (a.font_size.unwrap() * 1.2)).round() as usize;
    for family in ["sans", "serif", "mono", "Inter", "Caveat"] {
        for size in [8, 11, 16, 24] {
            for words in ["jeffrey", "Wave Toffee AVATAR", "y"] {
                let mut w = fixture("report.pdf");
                let a = add_one(&mut w, json!({ "page": 0, "kind": "typewriter", "rect": [80, 700, 80, 700], "contents": words, "font": { "family": family }, "font_size": size }));
                assert_eq!(lines(&a), 1, "{family} {size}: {words}");
                assert_eq!((a.rect.x0, a.rect.y1), (80.0, 700.0));
                let longer = change(&mut w, &a.id, json!({ "contents": format!("{words} and more") }));
                assert_eq!((lines(&longer), longer.rect.x0), (1, 80.0), "{family} {size}: longer");
                let larger = change(&mut w, &a.id, json!({ "font_size": size + 4 }));
                assert_eq!(lines(&larger), 1, "{family} {size}: larger");
                let r = larger.rect;
                let back = change(&mut w, &a.id, json!({ "contents": words, "font_size": size, "rect": [r.x0 + 5.0, r.y0 + 9.0, r.x1 + 5.0, r.y1 + 9.0] }));
                let near = [(back.rect.x0, 85.0), (back.rect.y1, 709.0), (back.rect.width(), a.rect.width()), (back.rect.height(), a.rect.height())];
                assert!(near.iter().all(|(a, b)| (a - b).abs() < 0.02), "{family} {size}: moved and as small as before: {near:?}");
            }
        }
    }
    let mut w = fixture("report.pdf");
    let a = add_one(&mut w, json!({ "page": 0, "kind": "typewriter", "rect": [80, 600, 140, 640], "contents": "words in a narrow box that breaks", "font_size": 12 }));
    assert!((change(&mut w, &a.id, json!({ "contents": "words in a narrow box that breaks again" })).rect.x1 - 140.0).abs() < 0.01, "a box somebody drew keeps its width");
}
