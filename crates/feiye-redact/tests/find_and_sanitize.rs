mod common;
use common::*;
use feiye_doc::lopdf::{dictionary, Dictionary, Object, Stream};
use feiye_doc::{structure as st, text as pdf_text, WorkingDoc};
use feiye_redact::{find, patterns, sanitize};
use feiye_render::SearchQuery;

#[test]
fn finds_personal_data() {
    let w = page(
        "BT /F 9 Tf 14 TL 10 280 Td (Mail ola.nordmann@example.co.uk or 555-010-4477.) Tj T* (SSN 123-45-6789 card 4111 1111 1111 1111 not 4111 1111 1111 1112) Tj T* \
         (Due 24.12.2025, 3 March 2024; host 192.168.1.20, not 999.1.1.1) Tj T* (IBAN DE89 3704 0044 0532 0130 00 ref AB-7731) Tj ET",
        |_| Dictionary::new(),
    );
    let v = view(&w);
    let hits = |p: &str| -> Vec<String> {
        find(&v, &[p.to_string()], &[], 0..1, 100).unwrap().into_iter().map(|h| h.text).collect()
    };
    assert_eq!(hits("email"), ["ola.nordmann@example.co.uk"]);
    assert_eq!(hits("phone"), ["555-010-4477"]);
    assert_eq!(hits("ssn"), ["123-45-6789"]);
    assert_eq!(hits("card"), ["4111 1111 1111 1111"]);
    assert_eq!(hits("date"), ["24.12.2025", "3 March 2024"]);
    assert_eq!(hits("ip"), ["192.168.1.20"]);
    assert_eq!(hits("iban"), ["DE89 3704 0044 0532 0130 00"]);
    let own = |text: &str, match_case: bool, whole_word: bool, regex: bool| -> Vec<String> {
        let q = SearchQuery { text: text.into(), match_case, whole_word, regex };
        find(&v, &[], &[q], 0..1, 100).unwrap().into_iter().map(|h| h.text).collect()
    };
    assert_eq!(own(r"[A-Z]{2}-\d{4}", true, false, true), ["AB-7731"]);
    assert_eq!(own("CARD", false, false, false), ["card"]);
    assert!(own("CARD", true, false, false).is_empty());
    assert_eq!(own("ref", false, true, false), ["ref"]);
    assert!(own("re", false, true, false).is_empty() && !own("re", false, false, false).is_empty());
    assert!(own("a.d", false, false, false).is_empty(), "a word is not an expression");
    assert_eq!(patterns().len(), 9);
    assert!(find(&v, &["nope".into()], &[], 0..1, 1).is_err());
}

/// A document with one of everything.
fn loaded() -> WorkingDoc {
    let mut w = page(
        "BT /F 12 Tf 20 250 Td (Visible) Tj 3 Tr 0 -20 Td (OCRSECRET) Tj 0 Tr 0 -20 Td (After) Tj ET\n\
         /OC /Off BDC BT /F 12 Tf 20 150 Td (LAYERSECRET) Tj ET EMC /OC /On BDC BT /F 12 Tf 20 130 Td (Shown) Tj ET EMC",
        |d| {
            let off = d.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("off") });
            let on = d.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("on") });
            dictionary! { "Properties" => dictionary! { "Off" => off, "On" => on } }
        },
    );
    w.edit("load", |tx| {
        let p = st::page(tx, 0)?;
        let props = st::dict(tx, st::dict(tx, tx.get_dictionary(p).unwrap(), "Resources").unwrap(), "Properties").unwrap().clone();
        let (off, on) = (props.get(b"Off").unwrap().clone(), props.get(b"On").unwrap().clone());
        let s = |t: &str| pdf_text::string(t);
        let file = tx.add(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"FILESECRET".to_vec()));
        let spec = tx.add(dictionary! { "Type" => "Filespec", "F" => s("a.txt"), "EF" => dictionary! { "F" => file } });
        let js = tx.add(dictionary! { "S" => "JavaScript", "JS" => s("SCRIPTSECRET") });
        let look = tx.add(Stream::new(dictionary! { "BBox" => vec![0.into(), 0.into(), 50.into(), 20.into()] }, b"1 0 0 rg 0 0 50 20 re f".to_vec()));
        let rect = |y: i64| vec![Object::Integer(200), y.into(), 250.into(), (y + 20).into()];
        let field = tx.add(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => s("f"), "V" => s("VALUESECRET"), "Rect" => rect(200), "AP" => dictionary! { "N" => look } });
        let note = tx.add(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => s("NOTESECRET"), "Rect" => rect(100) });
        let link = tx.add(dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => rect(50), "A" => dictionary! { "S" => "URI", "URI" => s("LINKSECRET") } });
        let thumb = tx.add(Stream::new(Dictionary::new(), b"THUMBSECRET".to_vec()));
        let d = tx.dict_mut(p)?;
        d.set("Annots", vec![field.into(), note.into(), link.into()]);
        d.set("Thumb", thumb);
        d.set("PieceInfo", dictionary! { "App" => dictionary! { "Private" => s("PRIVATESECRET") } });
        let outlines = tx.reserve();
        let entry = tx.add(dictionary! { "Title" => s("MARKSECRET"), "Parent" => outlines });
        tx.set(outlines, dictionary! { "First" => entry, "Last" => entry, "Count" => 1 });
        let xmp = tx.add(Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, b"XMPSECRET".to_vec()));
        let c = tx.catalog_mut()?;
        c.set("Metadata", xmp);
        c.set("Outlines", outlines);
        c.set("OpenAction", js);
        c.set("AcroForm", dictionary! { "Fields" => vec![field.into()] });
        c.set("Names", dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![s("a"), spec.into()] } });
        c.set("OCProperties", dictionary! { "OCGs" => vec![off.clone(), on], "D" => dictionary! { "OFF" => vec![off] } });
        let info = tx.add(dictionary! { "Author" => s("INFOSECRET") });
        tx.trailer_mut().set("Info", info);
        Ok(())
    })
    .unwrap();
    w
}

#[test]
fn reports_and_removes_hidden_information() {
    const SECRETS: [&str; 11] = [
        "OCRSECRET", "LAYERSECRET", "FILESECRET", "SCRIPTSECRET", "VALUESECRET", "NOTESECRET", "LINKSECRET", "THUMBSECRET",
        "PRIVATESECRET", "MARKSECRET", "INFOSECRET",
    ];
    let mut w = loaded();
    let before = w.bytes();
    let found = sanitize::inspect(&mut w, engine()).unwrap();
    assert_eq!(before, w.bytes(), "looking changes nothing");
    let empty: Vec<_> = found.iter().filter(|f| f.count == 0).map(|f| f.id).collect();
    assert_eq!(empty, ["signatures"]);
    assert!(sanitize::any(&mut w, engine()).unwrap());
    assert!(SECRETS.iter().all(|s| contains(&raw(&mut loaded()), s)));

    let all: Vec<String> = found.iter().map(|f| f.id.to_string()).collect();
    assert!(sanitize::apply(&mut w, engine(), &all, |_| Ok(0)).unwrap() >= 11);
    dump("sanitized.pdf", &w);
    let r = raw(&mut w);
    for s in SECRETS.iter().chain(&["XMPSECRET"]) {
        assert!(!contains(&r, s), "{s}");
    }
    let t = text(&w, 0);
    assert!(["Visible", "After", "Shown"].iter().all(|s| t.contains(s)), "{t}");
    assert_eq!(pixel(&w, 225.0, 210.0), [255, 0, 0], "the field still looks filled in");
    let left: Vec<_> = sanitize::inspect(&mut w, engine()).unwrap().into_iter().filter(|f| f.count > 0).map(|f| (f.id, f.count)).collect();
    assert!(left.is_empty(), "{left:?}");
    assert!(!sanitize::any(&mut w, engine()).unwrap());
}

#[test]
fn removes_only_what_was_chosen() {
    let mut w = loaded();
    sanitize::apply(&mut w, engine(), &["comments".into()], |_| Ok(0)).unwrap();
    let r = raw(&mut w);
    assert!(!contains(&r, "NOTESECRET") && contains(&r, "LINKSECRET") && contains(&r, "VALUESECRET") && contains(&r, "LAYERSECRET"));
    assert!(sanitize::apply(&mut w, engine(), &[], |_| Ok(0)).is_err());
    assert!(sanitize::apply(&mut w, engine(), &["nope".into()], |_| Ok(0)).is_err());
}
