mod common;
use common::*;
use feiye_core::{Color, Rect};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, Stream};
use feiye_doc::{structure as st, text as pdf_text, SaveStyle, WorkingDoc};
use feiye_redact::{apply, effect, Effect};

fn redact(w: &mut WorkingDoc, areas: &[Rect]) {
    mark(w, 0, areas, Dictionary::new());
    apply(w, engine(), Color::BLACK).unwrap();
}

#[test]
fn secrets_leave_the_file() {
    let mut w = open("secret.pdf");
    assert!(contains(&raw(&mut w), "FORMSECRET"));
    let name = where_is(&w, 0, "SECRETNAME");
    let form = where_is(&w, 0, "FORMSECRET");
    let image = Rect::new(222.0, 475.0, 380.0, 635.0);
    let look = dictionary! {
        "OverlayText" => pdf_text::string("REMOVED"), "DA" => Object::string_literal("1 1 0 rg /Helv 8 Tf"), "Q" => 1 };
    mark(&mut w, 0, &[name, form, image], look);
    let done = apply(&mut w, engine(), Color::BLACK).unwrap();
    assert_eq!((done.regions, done.pages), (3, 1));
    dump("redacted.pdf", &w);
    let t = text(&w, 0);
    assert!(!t.contains("SECRETNAME") && !t.contains("FORMSECRET") && t.contains("REMOVED"), "{t}");
    assert!(!contains(&raw(&mut w), "SECRETNAME"));
    // Page 2 shows the same form, unmarked: it stays there.
    assert!(text(&w, 1).contains("FORMSECRET"));
    let one_eof = w.export(SaveStyle::Incremental).unwrap();
    assert_eq!(one_eof.windows(9).filter(|x| x == b"startxref").count(), 1, "old revisions are gone");

    let form = where_is(&w, 1, "FORMSECRET");
    mark(&mut w, 1, &[form], Dictionary::new());
    apply(&mut w, engine(), Color::BLACK).unwrap();
    dump("redacted-both.pdf", &w);
    assert!(!contains(&raw(&mut w), "FORMSECRET"));

    // One step back restores the document for the user, but it can no longer be appended to.
    w.undo().unwrap();
    assert!(w.must_purge());
}

#[test]
fn part_of_a_string_goes_without_leaving_its_width() {
    let lines = |secret: &str| {
        let mut w = page(&format!("BT /F 12 Tf 20 200 Td [(Dear {secret}) -50 ( hello) ] TJ (, again) Tj 0 -20 Td (Next line) Tj ET"), |_| Dictionary::new());
        let at = where_is(&w, 0, secret);
        redact(&mut w, &[at]);
        let t = text(&w, 0);
        assert!(!t.contains(secret) && t.contains("Dear") && t.contains("hello, again") && t.contains("Next line"), "{t}");
        assert!(!contains(&raw(&mut w), secret));
        (where_is(&w, 0, "hello").x0 * 100.0).round()
    };
    // Different widths, less than a tenth of the font size apart.
    assert_eq!(lines("Alice"), lines("Aliec"));
    assert_eq!(lines("abcdeo"), lines("abcden"));
    assert_eq!(lines("vault"), lines("vaulf"), "0.28 or 0.28 em");
}

/// Kerning pushes a comma under the letter before it. The box around one of them ends inside the other.
#[test]
fn a_kerned_neighbour_stays() {
    for kern in [0, 50, 80, 120] {
        let line = || page(&format!("BT /F 12 Tf 20 200 Td [(Tobin Fairweather) {kern} (, will ring)] TJ ET"), |_| Dictionary::new());
        let mut w = line();
        let name = where_is(&w, 0, "Tobin Fairweather");
        redact(&mut w, &[name]);
        dump(&format!("kerned-{kern}.pdf"), &w);
        let t = text(&w, 0);
        assert!(t.contains(", will ring"), "kerned by {kern}: {t}");
        // Nothing of the name, not even its last letter.
        assert!(!contains(&raw(&mut w), "Fairw") && !t.replace(", will ring", "").contains(char::is_alphabetic), "kerned by {kern}: {t}");

        let mut w = line();
        let rest = where_is(&w, 0, ", will ring");
        redact(&mut w, &[rest]);
        let t = text(&w, 0);
        assert!(t.contains("Tobin Fairweather") && !t.contains(','), "kerned by {kern}: {t}");
    }
}

/// A box drawn by hand takes every letter it covers a real part of, wherever that part lies.
#[test]
fn part_of_a_letter_is_enough() {
    let shown = |content: &str, area: Rect| {
        let mut w = page(content, |_| Dictionary::new());
        redact(&mut w, &[area]);
        text(&w, 0)
    };
    // Letters 8 points wide: E from 20 to 28, B from 26.2 to 34.2.
    let pair = "BT /F 12 Tf 20 200 Td [(E) 150 (B)] TJ ET";
    let from = |x0: f64, x1: f64| shown(pair, Rect::new(x0, 195.0, x1, 215.0));
    assert!(!from(18.0, 30.0).contains('B'), "the box goes on past where the two overlap");
    assert!(!from(24.0, 40.0).contains('E'));
    assert!(!from(26.3, 27.9).contains(['E', 'B']), "only where they overlap");
    // Bold made by printing a letter twice.
    let twice = "BT /F 12 Tf 20 200 Td [(E) 640 (E)] TJ ET";
    assert!(!shown(twice, Rect::new(18.0, 195.0, 22.5, 215.0)).contains('E'));
}

#[test]
fn every_way_to_show_text() {
    let mut w = page(
        "BT /F 10 Tf 12 TL 20 250 Td (SECRET one) Tj T* (SECRET two) Tj (SECRET three) ' 1 0 (SECRET four) \" ET\n\
         BT /F 10 Tf 0.7 0.7 -0.7 0.7 150 50 Tm <534543524554> Tj ( tilted) Tj ET\n\
         q 2 0 0 2 0 0 cm BT /F 5 Tf 3 Tr 10 50 Td [(SEC) 10 (RET)] TJ ( hidden) Tj ET Q",
        |_| Dictionary::new(),
    );
    let v = view(&w);
    let q = feiye_render::SearchQuery { text: "SECRET".into(), ..Default::default() };
    let areas: Vec<Rect> = v.search(&q, 0..1, 100).unwrap().into_iter().flat_map(|h| h.rects).collect();
    assert_eq!(areas.len(), 6);
    redact(&mut w, &areas);
    dump("text-kinds.pdf", &w);
    let (t, r) = (text(&w, 0), raw(&mut w));
    for s in ["one", "two", "three", "four", "lted", "hidden"] {
        assert!(t.contains(s), "{s} in {t}");
    }
    assert!(!t.contains("SEC") && !t.contains("RET") && !contains(&r, "SEC") && !contains(&r, "RET"));
}

#[test]
fn shapes_are_cut_not_covered() {
    let mut w = page(
        "1 0 0 rg 50 50 200 20 re f 0 0 1 RG 4 w 20 150 m 280 150 l S 0 1 0 rg 100 200 m 140 260 180 260 200 200 c b\n\
         0.9 g 110 110 10 10 re f",
        |_| Dictionary::new(),
    );
    redact(&mut w, &[Rect::new(100.0, 40.0, 160.0, 280.0)]);
    dump("shapes.pdf", &w);
    // Look below the box: remove it and render again.
    w.edit("peel", |tx| {
        let p = st::page(tx, 0)?;
        let d = tx.dict_mut(p)?;
        let c = d.get(b"Contents").unwrap().as_array().unwrap()[1].clone();
        d.set("Contents", c);
        Ok(())
    })
    .unwrap();
    const WHITE: [u8; 3] = [255; 3];
    assert_eq!([pixel(&w, 130.0, 60.0), pixel(&w, 130.0, 150.0), pixel(&w, 140.0, 220.0)], [WHITE; 3]);
    assert_eq!([pixel(&w, 80.0, 60.0), pixel(&w, 200.0, 60.0)], [[255, 0, 0]; 2]);
    assert_eq!([pixel(&w, 60.0, 150.0), pixel(&w, 220.0, 150.0)], [[0, 0, 255]; 2]);
    assert_eq!(pixel(&w, 175.0, 215.0), [0, 255, 0]);
    assert!(!contains(&raw(&mut w), "110 110 10 10"));
}

/// A mesh holds its colours and corners in the file, below the marks as well as beside them.
#[test]
fn colour_meshes_and_endless_patterns() {
    let mesh = |d: &mut Document| {
        let dict = dictionary! {
            "ShadingType" => 4, "ColorSpace" => "DeviceRGB", "BitsPerCoordinate" => 8, "BitsPerComponent" => 8, "BitsPerFlag" => 8,
            "Decode" => vec![0.into(), 300.into(), 0.into(), 300.into(), 0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into()] };
        d.add_object(Stream::new(dict, b"\0MESHS\0ECRET\0ABCDE".to_vec()))
    };
    let mut w = page("q /S sh Q", |d| dictionary! { "Shading" => dictionary! { "S" => mesh(d) } });
    assert!(contains(&raw(&mut w), "MESHS"));
    redact(&mut w, &[Rect::new(0.0, 0.0, 300.0, 300.0)]);
    assert!(!contains(&raw(&mut w), "MESHS"));

    // A pattern that is painted with itself comes to an end.
    let mut w = page("/Pattern cs /P scn 0 0 300 300 re f", |d| {
        let id = d.new_object_id();
        let dict = dictionary! {
            "PatternType" => 1, "PaintType" => 1, "TilingType" => 1, "XStep" => 100, "YStep" => 100,
            "BBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Resources" => dictionary! { "Pattern" => dictionary! { "P" => id } } };
        d.objects.insert(id, Stream::new(dict, b"/Pattern cs /P scn 0 0 100 100 re f".to_vec()).into());
        dictionary! { "Pattern" => dictionary! { "P" => id } }
    });
    redact(&mut w, &[Rect::new(40.0, 40.0, 90.0, 90.0)]);
    assert_eq!(pixel(&w, 60.0, 60.0), [0; 3]);
}

/// The same 64 x 64 picture in several encodings: dark left half, secret pattern on the right.
#[test]
fn pixels_are_overwritten_in_every_encoding() {
    let rgb: Vec<u8> = (0..64 * 64).flat_map(|i| if i % 64 < 32 { [0, 0, 200] } else { [(i * 37 % 251) as u8, 200, 10] }).collect();
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95).encode(&rgb, 64, 64, image::ExtendedColorType::Rgb8).unwrap();
    let base = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 64, "Height" => 64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 };
    for kind in ["flate", "jpeg", "smask", "inline", "unknown"] {
        let (rgb, jpeg, base) = (rgb.clone(), jpeg.clone(), base.clone());
        let hex: String = rgb.iter().map(|b| format!("{b:02x}")).collect();
        let content = if kind == "inline" {
            format!("q 200 0 0 200 50 50 cm BI /W 64 /H 64 /CS /RGB /BPC 8 /F /AHx ID {hex}>\nEI Q")
        } else {
            "q 200 0 0 200 50 50 cm /I Do Q".into()
        };
        let mut w = page(&content, |d| {
            let mut s = Stream::new(base, rgb.clone());
            match kind {
                "jpeg" => {
                    s.dict.set("Filter", "DCTDecode");
                    s.set_content(jpeg);
                }
                "smask" => {
                    let mut m = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 32, "Height" => 32, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, vec![255; 1024]);
                    m.compress().unwrap();
                    let m = d.add_object(m);
                    s.dict.set("SMask", m);
                }
                "unknown" => s.dict.set("Filter", "MysteryDecode"),
                _ => s.compress().unwrap(),
            }
            let id = d.add_object(s);
            dictionary! { "XObject" => dictionary! { "I" => id } }
        });
        redact(&mut w, &[Rect::new(150.0, 40.0, 260.0, 260.0)]);
        dump(&format!("image-{kind}.pdf"), &w);
        let doc = w.doc().unwrap();
        let images: Vec<&Stream> = doc.objects.values().filter_map(|o| o.as_stream().ok()).filter(|s| st::name(doc, &s.dict, "Subtype").as_deref() == Some("Image")).collect();
        match kind {
            "unknown" => assert!(images.is_empty(), "cannot be erased, so it is removed"),
            "jpeg" => {
                let i = image::load_from_memory(&images[0].content).unwrap().to_rgb8();
                assert!((34..64).all(|x| (0..64).all(|y| i.get_pixel(x, y).0.iter().all(|v| *v < 12))));
            }
            _ => {
                assert_eq!(images.len(), if kind == "smask" { 2 } else { 1 });
                for s in images {
                    let (data, side) = (s.get_plain_content().unwrap(), st::int(doc, &s.dict, "Width").unwrap() as usize);
                    let n = data.len() / side / side;
                    assert!((side / 2..side).all(|x| (0..side).all(|y| data[(y * side + x) * n..][..n].iter().all(|v| *v == 0))), "{kind}");
                }
            }
        }
        if kind != "unknown" {
            let [r, g, b] = pixel(&w, 100.0, 150.0);
            assert!(r < 20 && g < 20 && b > 180, "{kind}: the rest of the picture stays");
        }
    }
}

/// Formats only PDFium can decode are drawn, erased and stored plainly.
#[test]
fn fax_and_jpeg2000_pictures() {
    for (kind, left) in [("ccitt", [0, 0, 0]), ("jpx", [0, 0, 200])] {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/{kind}.pdf"));
        let mut w = WorkingDoc::open(std::fs::read(file).unwrap(), None).unwrap();
        assert_eq!(pixel(&w, 100.0, 150.0), left, "{kind} before");
        redact(&mut w, &[Rect::new(150.0, 40.0, 260.0, 260.0)]);
        dump(&format!("image-{kind}.pdf"), &w);
        assert_eq!(pixel(&w, 100.0, 150.0), left, "{kind} after");
        let doc = w.doc().unwrap();
        let s = doc.objects.values().filter_map(|o| o.as_stream().ok()).find(|s| s.dict.has(b"Width")).unwrap();
        let data = s.get_plain_content().unwrap();
        let row = data.len() / 64;
        assert!((0..64).all(|y| data[y * row + row / 2..(y + 1) * row].iter().all(|v| *v == 0)), "{kind}");
    }
}

#[test]
fn nested_content_and_replacement_text() {
    let mut w = page(
        "/Span <</ActualText (HIDDENCOPY) /MCID 0>> BDC BT /F 12 Tf 20 250 Td (SECRETA) Tj ET EMC\n\
         /Outer Do /Pattern cs /P scn 0 0 300 100 re f /G gs 0 g 0 0 1 1 re f",
        |d| {
            let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
            let fonts = dictionary! { "Font" => dictionary! { "F" => font } };
            let form = |d: &mut feiye_doc::lopdf::Document, res: Dictionary, c: &str| {
                d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 300.into(), 300.into()], "Resources" => res }, c.as_bytes().to_vec()))
            };
            let inner = form(d, fonts.clone(), "BT /F 12 Tf 20 200 Td (SECRETB) Tj ET");
            let outer = form(d, dictionary! { "XObject" => dictionary! { "Inner" => inner } }, "q /Inner Do Q");
            let mask = form(d, fonts.clone(), "BT /F 12 Tf 20 150 Td (SECRETC) Tj ET");
            let state = d.add_object(dictionary! { "Type" => "ExtGState", "SMask" => dictionary! { "Type" => "Mask", "S" => "Alpha", "G" => mask } });
            let cell = dictionary! {
                "Type" => "Pattern", "PatternType" => 1, "PaintType" => 1, "TilingType" => 1, "XStep" => 300, "YStep" => 100,
                "BBox" => vec![0.into(), 0.into(), 300.into(), 100.into()], "Resources" => fonts };
            let pattern = d.add_object(Stream::new(cell, b"BT /F 12 Tf 20 50 Td (SECRETD) Tj 100 0 Td (stays) Tj ET".to_vec()));
            dictionary! {
                "XObject" => dictionary! { "Outer" => outer }, "ExtGState" => dictionary! { "G" => state },
                "Pattern" => dictionary! { "P" => pattern } }
        },
    );
    let element = w
        .edit("tags", |tx| {
            let p = st::page(tx, 0)?;
            let root = tx.reserve();
            let e = tx.add(dictionary! { "S" => "Span", "P" => root, "Pg" => p, "K" => 0, "ActualText" => pdf_text::string("HIDDENCOPY"), "Alt" => pdf_text::string("HIDDENCOPY") });
            tx.set(root, dictionary! { "Type" => "StructTreeRoot", "K" => e });
            tx.catalog_mut()?.set("StructTreeRoot", root);
            Ok(e)
        })
        .unwrap();
    let areas = [250.0, 200.0, 150.0, 50.0].map(|y| Rect::new(15.0, y - 4.0, 90.0, y + 11.0));
    redact(&mut w, &areas);
    dump("nested.pdf", &w);
    let r = raw(&mut w);
    for s in ["SECRETA", "SECRETB", "SECRETC", "SECRETD", "HIDDENCOPY"] {
        assert!(!contains(&r, s), "{s}");
    }
    assert!(contains(&r, "stays"));
    assert!(w.doc().unwrap().get_dictionary(element).is_ok() || contains(&r, "StructTreeRoot"));
}

#[test]
fn comments_and_fields_below_go_too() {
    let mut w = open("form.pdf");
    let (widget, name) = w
        .read_first_field();
    w.edit("fill", |tx| {
        let id = *tx.objects.iter().find(|(_, o)| o.as_dict().is_ok_and(|d| st::text(tx, d, "T").as_deref() == Some(name.as_str()))).unwrap().0;
        tx.dict_mut(id)?.set("V", pdf_text::string("FIELDSECRET"));
        let p = st::page(tx, 0)?;
        let mut list = st::array(tx, tx.get_dictionary(p).unwrap(), "Annots").cloned().unwrap();
        let note = tx.add(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => pdf_text::string("NOTESECRET"), "Rect" => st::rect_object(&widget) });
        let reply = tx.add(dictionary! { "Type" => "Annot", "Subtype" => "Text", "IRT" => note, "Contents" => pdf_text::string("REPLYSECRET"), "Rect" => vec![0.into(), 0.into(), 1.into(), 1.into()] });
        list.extend([note.into(), reply.into()]);
        tx.dict_mut(p)?.set("Annots", list);
        Ok(())
    })
    .unwrap();
    redact(&mut w, &[widget]);
    dump("redacted-form.pdf", &w);
    let r = raw(&mut w);
    for s in ["FIELDSECRET", "NOTESECRET", "REPLYSECRET", "/Redact"] {
        assert!(!contains(&r, s), "{s}");
    }
}

trait First {
    fn read_first_field(&mut self) -> (Rect, String);
}
impl First for WorkingDoc {
    fn read_first_field(&mut self) -> (Rect, String) {
        let doc = self.doc().unwrap();
        doc.objects
            .values()
            .filter_map(|o| o.as_dict().ok())
            .find(|d| st::name(doc, d, "FT").as_deref() == Some("Tx") && d.has(b"Rect"))
            .map(|d| (st::rect(doc, d, "Rect").unwrap(), st::text(doc, d, "T").unwrap()))
            .unwrap()
    }
}

#[test]
fn effects_replace_the_content() {
    for (i, e) in [Effect::Blur, Effect::Pixelate, Effect::Blackout, Effect::Whiteout].into_iter().enumerate() {
        let mut w = open("secret.pdf");
        let at = where_is(&w, 0, "SECRETNAME").inflate(6.0).union(&Rect::new(222.0, 475.0, 380.0, 520.0));
        effect(&mut w, engine(), 0, at, e, 30).unwrap();
        dump(&format!("effect-{i}.pdf"), &w);
        assert!(!contains(&raw(&mut w), "SECRETNAME") && !text(&w, 0).contains("SECRETNAME"));
        let outside = effect(&mut w, engine(), 0, Rect::new(-50.0, -50.0, -10.0, -10.0), e, 30);
        assert!(outside.is_err());
    }
    // Upright on turned pages.
    for p in 0..4 {
        let mut w = open("rotated.pdf");
        effect(&mut w, engine(), p, Rect::new(0.0, 0.0, 400.0, 400.0), Effect::Pixelate, 1).unwrap();
        dump(&format!("effect-rotated-{p}.pdf"), &w);
    }
}

#[test]
fn covering_one_spot_leaves_the_marks_on_the_page() {
    for e in [Effect::Blackout, Effect::Whiteout, Effect::Blur] {
        let mut w = open("secret.pdf");
        let name = where_is(&w, 0, "SECRETNAME");
        mark(&mut w, 0, &[name], Dictionary::new());
        // Somewhere else, then over a part of the mark: the rest still waits.
        effect(&mut w, engine(), 0, Rect::new(300.0, 100.0, 340.0, 120.0), e, 30).unwrap();
        effect(&mut w, engine(), 0, Rect::new(name.x0, name.y0, name.x0 + 8.0, name.y1), e, 30).unwrap();
        apply(&mut w, engine(), Color::BLACK).unwrap();
        assert!(!contains(&raw(&mut w), "SECRETNAME"));
    }
}

#[test]
fn nothing_marked_is_an_error_and_changes_nothing() {
    let mut w = open("report.pdf");
    let before = w.bytes();
    assert!(apply(&mut w, engine(), Color::BLACK).is_err());
    assert_eq!(before, w.bytes());
}

/// Edges fall between the pixels of the screen at most zooms, so one is not enough.
const ZOOMS: [f64; 5] = [0.67, 0.893, 1.0, 1.333, 2.1];

/// Darkest value on the page.
fn darkest(w: &WorkingDoc) -> u8 {
    let v = view(w);
    let at = |scale| v.render(0, &feiye_render::RenderOptions { scale, ..Default::default() }).unwrap();
    ZOOMS.iter().flat_map(|z| at(*z).data.chunks_exact(4).flat_map(|p| p[..3].to_vec()).min()).min().unwrap()
}

/// The first picture reaches to the end of the letters it replaces, so the next one is smaller.
#[test]
fn effects_on_one_spot_leave_no_dark_frame() {
    for e in [Effect::Blur, Effect::Pixelate] {
        // The edge falls on another part of a pixel each time.
        for shift in 0..8 {
            let mut w = page("0.6 g BT /F 40 Tf 60 140 Td (Hidden) Tj ET", |_| Dictionary::new());
            let area = Rect::new(75.3, 145.2, 170.7 - f64::from(shift) * 0.43, 160.4 - f64::from(shift) * 0.29);
            for i in 0..4 {
                effect(&mut w, engine(), 0, area, e, 50).unwrap();
                dump(&format!("again-{e:?}-{shift}-{i}.pdf"), &w);
                assert!(darkest(&w) > 120, "{e:?} number {}, shift {shift}: {}", i + 1, darkest(&w));
            }
        }
    }
}

/// On an even ground there is nothing to hide, so nothing may be seen either: no box, no line around it.
#[test]
fn an_even_ground_stays_even() {
    let areas = (0..6).map(|i| f64::from(i) * 0.93).map(|d| Rect::new(103.3 + d, 97.1 + d, 181.8 + d, 170.6 + d));
    let mut faults = vec![];
    for (area, (ground, value)) in areas.flat_map(|a| [("paper", 255), ("fill", 120), ("picture", 120), ("scan", 200)].map(|g| (a, g))) {
        for e in [Effect::Blur, Effect::Pixelate] {
            let content = match ground {
                "paper" => "",
                "fill" => "0.4706 g 50 50 200 200 re f",
                _ => "q 200 0 0 200 50 50 cm /I Do Q",
            };
            let mut w = page(content, |d| {
                let base = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 200, "Height" => 200, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 };
                // Paper that was scanned is grainy.
                let grain = |i: usize| if ground == "scan" { 194 + (i / 3 * 7919 % 13) as u8 } else { 120 };
                let id = d.add_object(Stream::new(base, (0..200 * 200 * 3).map(grain).collect()));
                dictionary! { "XObject" => dictionary! { "I" => id } }
            });
            // Again on the same spot, as people do when once looks too weak.
            for round in 1..3 {
                effect(&mut w, engine(), 0, area, e, 50).unwrap();
                for scale in ZOOMS {
                    let b = view(&w).render(0, &feiye_render::RenderOptions { scale, ..Default::default() }).unwrap();
                    let (mut rim, mut middle) = (0, 0);
                    for (i, p) in b.data.chunks_exact(4).enumerate() {
                        let (x, y) = ((i % b.width as usize) as f64 / scale, 300.0 - (i / b.width as usize) as f64 / scale);
                        let inside = |by: f64| x > area.x0 - by && x < area.x1 + by && y > area.y0 - by && y < area.y1 + by;
                        let off = p[..3].iter().map(|c| (i32::from(*c) - value).abs()).max().unwrap();
                        if inside(-4.0) { middle = off.max(middle) } else if inside(6.0) { rim = off.max(rim) }
                    }
                    let most = if ground == "scan" { 8 } else { 3 };
                    if rim > most || middle > most {
                        faults.push(format!("{ground} {e:?} round {round} zoom {scale}: rim {rim}, middle {middle}"));
                    }
                }
            }
        }
    }
    faults.sort();
    faults.dedup();
    assert!(faults.is_empty(), "{} faults\n{}", faults.len(), faults.join("\n"));
}
/// Smoothing between cells must not swing past them: that is a bright line around what is dark.
#[test]
fn no_halo_around_dark_things() {
    let mut w = page("0.4706 g 20 20 260 260 re f 0 g 130 130 40 40 re f", |_| Dictionary::new());
    effect(&mut w, engine(), 0, Rect::new(60.0, 60.0, 240.0, 240.0), Effect::Blur, 20).unwrap();
    dump("halo.pdf", &w);
    let b = view(&w).render(0, &feiye_render::RenderOptions { scale: 2.0, ..Default::default() }).unwrap();
    let inside = |i: usize| (50..550).contains(&(i % b.width as usize)) && (50..550).contains(&(i / b.width as usize));
    let brightest = b.data.chunks_exact(4).enumerate().filter(|(i, _)| inside(*i)).map(|(_, p)| p[0]).max().unwrap();
    assert!(brightest <= 123, "{brightest} on a ground of 120");
}

/// Pixels are erased whole, JPEG even in blocks. What that takes beyond the area must not show.
#[test]
fn nothing_dark_around_an_area_on_a_picture() {
    let areas = (0..8).map(|i| f64::from(i) * 0.93).map(|d| Rect::new(103.3 + d, 97.1 + d, 181.8 + d, 170.6 + d));
    for (area, (kind, side)) in areas.flat_map(|a| [("jpeg", 200), ("flate", 200), ("flate", 25)].map(|k| (a, k))) {
        for e in [Effect::Blur, Effect::Pixelate, Effect::Whiteout, Effect::Blackout] {
            let grey = vec![200u8; side * side * 3];
            let mut w = page("q 200 0 0 200 50 50 cm /I Do Q", |d| {
                let base = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => side as i64, "Height" => side as i64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 };
                let mut s = Stream::new(base, grey.clone());
                if kind == "jpeg" {
                    let mut out = vec![];
                    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode(&grey, side as u32, side as u32, image::ExtendedColorType::Rgb8).unwrap();
                    s.dict.set("Filter", "DCTDecode");
                    s.set_content(out);
                }
                let id = d.add_object(s);
                dictionary! { "XObject" => dictionary! { "I" => id } }
            });
            effect(&mut w, engine(), 0, area, e, 50).unwrap();
            dump(&format!("edge-{kind}-{side}-{e:?}.pdf"), &w);
            for scale in ZOOMS {
                let b = view(&w).render(0, &feiye_render::RenderOptions { scale, ..Default::default() }).unwrap();
                for (i, p) in b.data.chunks_exact(4).enumerate() {
                    let (x, y) = ((i % b.width as usize) as f64 / scale, 300.0 - (i / b.width as usize) as f64 / scale);
                    // Only black itself may be dark, up to the pixel its edge falls in.
                    let edge = 1.0 / scale + 0.5;
                    let black = e == Effect::Blackout && x > area.x0 - edge && x < area.x1 + edge && y > area.y0 - edge && y < area.y1 + edge;
                    assert!(black || p[0] > 150, "{kind} {side} {e:?} {area:?} at zoom {scale}: {} at {x:.1}, {y:.1}", p[0]);
                }
            }
        }
    }
}
