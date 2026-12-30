mod common;
use atlas_engine::structure as st;
use common::*;
use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use mercury_engine::export::{export_file, Format, Options, Source};
use mercury_engine::inks::{self, Plates, Press};

/// The least that makes a file a profile for a press.
fn profile(class: &[u8; 4]) -> Vec<u8> {
    let name = b"Test Press\0";
    let mut p = vec![0; 128];
    p[12..16].copy_from_slice(class);
    p[16..20].copy_from_slice(b"CMYK");
    p[36..40].copy_from_slice(b"acsp");
    p.extend(1u32.to_be_bytes());
    p.extend(b"desc");
    p.extend(144u32.to_be_bytes());
    p.extend((12 + name.len() as u32).to_be_bytes());
    p.extend(b"desc\0\0\0\0");
    p.extend((name.len() as u32).to_be_bytes());
    p.extend(name);
    p
}

fn numbers(v: &[i64]) -> Vec<Object> {
    v.iter().map(|n| (*n).into()).collect()
}

/// A page of 100 by 100 points with this drawing. /Spot is orange, /Over switches overprinting on.
fn page(content: &str, pictures: Dictionary) -> Document {
    let mut d = Document::with_version("1.6");
    let tint = dictionary! { "FunctionType" => 2, "N" => 1, "Domain" => numbers(&[0, 1]), "C0" => numbers(&[0, 0, 0, 0]),
        "C1" => vec![0.into(), 0.5.into(), 1.into(), 0.into()] };
    let orange: Object = vec!["Separation".into(), "Orange".into(), "DeviceCMYK".into(), tint.into()].into();
    let mut x = Dictionary::new();
    for (name, o) in pictures {
        x.set(name, d.add_object(o));
    }
    let tree = d.new_object_id();
    let content = d.add_object(Stream::new(Default::default(), content.as_bytes().to_vec()));
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "Contents" => content, "MediaBox" => numbers(&[0, 0, 100, 100]),
        "Resources" => dictionary! {
            "ColorSpace" => dictionary! { "Spot" => orange },
            "ExtGState" => dictionary! { "Over" => dictionary! { "OP" => true, "op" => true, "OPM" => 1 } },
            "XObject" => x } });
    d.set_object(tree, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::from(page)] });
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    d.trailer.set("Root", root);
    d
}

fn picture(space: Object, pixels: &[u8]) -> Object {
    Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1, "BitsPerComponent" => 8, "ColorSpace" => space },
        pixels.to_vec(),
    )
    .into()
}

/// How much of every ink there is at a point, in percent.
fn at(p: &Plates, x: usize, y: usize) -> Vec<(&str, i32)> {
    let size = (p.width * p.height) as usize;
    let spot = (p.height as usize - 1 - y) * p.width as usize + x;
    let amount = |i: usize| (p.data[i * size + spot] as f64 / 2.55).round() as i32;
    p.inks.iter().enumerate().map(|(i, ink)| (ink.name.as_str(), amount(i))).filter(|(_, a)| *a > 0).collect()
}

fn plates(d: &Document) -> Plates {
    inks::plates(&engine(), d, &Press::default(), 100.0).unwrap()
}

#[test]
fn every_ink_is_where_it_was_put() {
    let p = plates(&page(
        "0.2 0.4 0.6 0.8 k 0 0 20 20 re f  0.5 g 20 0 20 20 re f  1 0 0 rg 40 0 20 20 re f
         /Spot cs 0.7 scn 60 0 20 20 re f  0 0 0 1 K 4 w 80 10 m 100 10 l S",
        Dictionary::new(),
    ));
    assert!(p.complete && (p.width, p.height) == (100, 100));
    assert_eq!(at(&p, 10, 10), [("Cyan", 20), ("Magenta", 40), ("Yellow", 60), ("Black", 80)]);
    assert_eq!(at(&p, 30, 10), [("Black", 50)]);
    assert_eq!(at(&p, 50, 10), [("Magenta", 100), ("Yellow", 100)]);
    assert_eq!(at(&p, 70, 10), [("Orange", 70)], "a spot color is an ink of its own");
    assert_eq!(at(&p, 90, 10), [("Black", 100)]);
    assert_eq!(at(&p, 50, 50), []);
}

#[test]
fn overprinting_keeps_the_ink_below() {
    let below = "1 0 0 0 k 0 0 100 100 re f ";
    let p = plates(&page(&format!("{below} 0 0 1 0 k 0 0 20 20 re f /Spot cs 1 scn 20 0 20 20 re f"), Dictionary::new()));
    assert_eq!(at(&p, 10, 10), [("Yellow", 100)]);
    assert_eq!(at(&p, 30, 10), [("Orange", 100)]);
    let p = plates(&page(
        &format!("{below} q /Over gs 0 0 1 0 k 0 0 20 20 re f /Spot cs 1 scn 20 0 20 20 re f Q 0 0 1 0 k 40 0 20 20 re f"),
        Dictionary::new(),
    ));
    assert_eq!(at(&p, 10, 10), [("Cyan", 100), ("Yellow", 100)]);
    assert_eq!(at(&p, 30, 10), [("Cyan", 100), ("Orange", 100)]);
    assert_eq!(at(&p, 50, 10), [("Yellow", 100)], "only while it is switched on");
}

#[test]
fn pictures_are_taken_apart_too() {
    let table = Object::String(vec![255, 255, 255, 0, 255, 0], lopdf::StringFormat::Hexadecimal);
    let pictures = dictionary! {
        "Ink" => picture("DeviceCMYK".into(), &[51, 102, 153, 204]),
        "Screen" => picture("DeviceRGB".into(), &[0, 0, 255]),
        "Gray" => picture("DeviceGray".into(), &[51]),
        "Table" => picture(vec!["Indexed".into(), "DeviceRGB".into(), 1.into(), table].into(), &[1])
    };
    let place = |name: &str, x: i32| format!("q 20 0 0 20 {x} 0 cm /{name} Do Q ");
    let p = plates(&page(&[place("Ink", 0), place("Screen", 20), place("Gray", 40), place("Table", 60)].concat(), pictures));
    assert!(p.complete);
    assert_eq!(at(&p, 10, 10), [("Cyan", 20), ("Magenta", 40), ("Yellow", 60), ("Black", 80)]);
    assert_eq!(at(&p, 30, 10), [("Cyan", 100), ("Magenta", 100)]);
    assert_eq!(at(&p, 50, 10), [("Black", 80)]);
    assert_eq!(at(&p, 70, 10), [("Cyan", 100), ("Yellow", 100)]);
}

fn for_press(d: &mut Document, o: Options, to: &std::path::Path) -> core_engine::Result<Document> {
    let mut bytes = vec![];
    d.save_to(&mut bytes).unwrap();
    let (e, v) = (engine(), view(&bytes));
    let source = Source { engine: &e, view: &v, doc: d, name: "flyer" };
    export_file(&source, to, Format::Pdfx4, &[0], &o, &quiet)?;
    Ok(Document::load(to).unwrap())
}

#[test]
fn a_print_shop_gets_everything_it_asks_for() {
    let dir = Dir::new("press");
    let (press, screen) = (dir.join("press.icc"), dir.join("screen.icc"));
    std::fs::write(&press, profile(b"prtr")).unwrap();
    std::fs::write(&screen, profile(b"mntr")).unwrap();
    let mut d = page("1 0 0 rg 0 0 20 20 re f 0 0 0 1 k 20 0 20 20 re f", Dictionary::new());
    let first = st::pages(&d)[0];
    let link = |kind: &str| Object::from(dictionary! { "Type" => "Annot", "Subtype" => kind, "Rect" => numbers(&[0, 0, 9, 9]) });
    d.get_dictionary_mut(first).unwrap().set("Annots", vec![link("Link")]);
    d.get_dictionary_mut(first).unwrap().set("BleedBox", numbers(&[-9, 0, 100, 100]));

    let e = for_press(&mut d, Options::default(), &dir.join("a.pdf")).unwrap_err();
    assert!(e.to_string().contains("color profile"), "{e}");
    let e = for_press(&mut d, Options { profile: Some(screen), ..Default::default() }, &dir.join("a.pdf")).unwrap_err();
    assert!(e.to_string().contains("not a profile for printing"), "{e}");

    let o = Options { profile: Some(press), ..Default::default() };
    let out = for_press(&mut d, o.clone(), &dir.join("a.pdf")).unwrap();
    assert_eq!(out.version, "1.6");
    let intent = st::as_dict(st::resolve(&out, &st::array(&out, out.catalog().unwrap(), "OutputIntents").unwrap()[0])).unwrap();
    assert_eq!(st::name(&out, intent, "S").as_deref(), Some("GTS_PDFX"));
    assert_eq!(st::text(&out, intent, "Info").as_deref(), Some("Test Press"));
    assert_eq!(inks::intended(&out), Some(profile(b"prtr")));
    let p = out.get_dictionary(st::pages(&out)[0]).unwrap();
    assert!(!p.has(b"Annots"));
    assert_eq!(st::rect(&out, p, "TrimBox"), Some(core_engine::Rect::new(0.0, 0.0, 100.0, 100.0)));
    assert_eq!(st::rect(&out, p, "BleedBox"), st::rect(&out, p, "MediaBox"), "nothing reaches beyond the sheet");
    let resources = st::dict(&out, p, "Resources").unwrap();
    assert!(st::dict(&out, resources, "ColorSpace").unwrap().has(b"DefaultRGB"), "screen colors are explained");
    let info = st::dict(&out, &out.trailer, "Info").unwrap();
    assert_eq!(st::name(&out, info, "Trapped").as_deref(), Some("False"));
    let about = st::get(&out, out.catalog().unwrap(), "Metadata").unwrap().as_stream().unwrap();
    let about = String::from_utf8(about.get_plain_content().unwrap()).unwrap();
    assert!(about.contains("PDF/X-4") && !about.contains("pdfaid:part"));

    d.get_dictionary_mut(first).unwrap().set("Annots", vec![link("Square")]);
    let e = for_press(&mut d, o, &dir.join("b.pdf")).unwrap_err();
    assert!(e.to_string().contains("PDF/X") && e.to_string().contains("Flatten them first"), "{e}");
}
