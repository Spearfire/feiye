mod common;
use common::*;
use feiye_core::Error;
use feiye_forms::*;

#[test]
fn fills_every_kind_and_survives_a_round_trip() {
    let mut w = fixture("form.pdf");
    let before = fields(&w);
    assert_eq!(before.len(), 10);
    assert!(before.iter().enumerate().all(|(i, f)| f.tab_index == i && f.page == 0 && !f.rect.is_empty()));
    assert_eq!(value(&w, "plan"), "pro");
    assert_eq!(value(&w, "subscribe"), "<null>");

    put(&mut w, "name", "Ærlig Ñandú").unwrap();
    put(&mut w, "notes", "first line\nsecond line that is long enough to be wrapped somewhere in the box, surely").unwrap();
    let on = field(&w, "subscribe").on_value.unwrap();
    put(&mut w, "subscribe", &on).unwrap();
    let changed = put(&mut w, "plan", "team").unwrap();
    assert_eq!(changed.len(), 3, "all buttons of the group are reported");
    put(&mut w, "country", "Japan").unwrap();
    put(&mut w, "interests", "Sport").unwrap();

    assert_eq!(value(&w, "name"), "Ærlig Ñandú");
    assert_eq!(value(&w, "subscribe"), on);
    assert_eq!(value(&w, "plan"), "team");
    assert_eq!(value(&w, "country"), "Japan");
    assert_eq!(value(&w, "interests"), "Sport");
    assert!(shown(&w, "notes").matches('|').count() >= 2);
    keep(&w, "filled.pdf");

    assert!(matches!(put(&mut w, "country", "Atlantis"), Err(Error::Invalid(_))));
    assert!(matches!(put(&mut w, "nobody", "x"), Err(Error::NotFound(_))));
    w.edit("off", |tx| set(tx, "subscribe", &FieldValue::Null)).unwrap();
    assert_eq!(value(&w, "subscribe"), "<null>");

    w.edit("reset", |tx| reset(tx, None)).unwrap();
    assert_eq!(value(&w, "name"), "");
    // Undo all the way gives back the original bytes.
    while w.undo().unwrap().is_some() {}
    assert_eq!(value(&w, "plan"), "pro");
}

/// Inheritance, a multi-widget field, an orphan widget, odd state names, unison, scripts, order.
fn intricate(extra: &str) -> feiye_doc::WorkingDoc {
    pdf(&[
        "<</Type/Catalog/Pages 2 0 R/AcroForm 5 0 R>>",
        "<</Type/Pages/Kids[3 0 R]/Count 1>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Tabs/R/Annots 4 0 R>>",
        "[10 0 R 9 0 R 11 0 R 13 0 R 14 0 R 15 0 R 16 0 R 17 0 R 18 0 R 19 0 R]",
        &format!("<</Fields[6 0 R 12 0 R 16 0 R 17 0 R 18 0 R 19 0 R]/CO[18 0 R 19 0 R]/DA(/Helv 0 Tf 0 0 1 rg)/NeedAppearances true {extra}>>"),
        "<</T(person)/FT/Tx/Kids[7 0 R 8 0 R]/DA(/F1 9 Tf 1 0 0 rg)>>",
        "<</T(name)/Parent 6 0 R/Kids[9 0 R 10 0 R]/V(Ola)/MaxLen 12>>",
        // A cycle: must be ignored.
        "<</T(loop)/Parent 6 0 R/Kids[6 0 R]>>",
        "<</Type/Annot/Subtype/Widget/Parent 7 0 R/Rect[50 700 250 720]>>",
        "<</Type/Annot/Subtype/Widget/Parent 7 0 R/Rect[300 703 500 723]>>",
        // Not in /Fields at all.
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(orphan)/V(x)/Rect[50 600 250 620]>>",
        "<</FT/Btn/Ff 33554432/T(size)/Kids[13 0 R 14 0 R 15 0 R]/Opt[(small)(b\\370rn)(small)]/V/0>>",
        "<</Type/Annot/Subtype/Widget/Parent 12 0 R/Rect[50 500 70 520]/AS/0/AP<</N<</0 20 0 R/Off 20 0 R>>>>>>",
        "<</Type/Annot/Subtype/Widget/Parent 12 0 R/Rect[80 500 100 520]/AS/Off/AP<</N<</1 20 0 R>>>>>>",
        "<</Type/Annot/Subtype/Widget/Parent 12 0 R/Rect[110 500 130 520]/AS/0/AP<</N<</0 20 0 R>>>>>>",
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(price)/Rect[50 400 150 420]/AA<</F 21 0 R/K<</S/JavaScript/JS(AFNumber_Keystroke\\(2,0,0,0,\"$\",true\\);)>>/V<</S/JavaScript/JS(AFRange_Validate\\(true,0,true,1000\\);)>>>>>>",
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(qty)/Rect[160 400 250 420]/AA<</V<</S/JavaScript/JS(if \\(event.value > 3\\) app.alert\\(1\\);)>>>>>>",
        "<</Type/Annot/Subtype/Widget/FT/Tx/Ff 1/T(total)/Rect[260 400 350 420]/AA<</F 21 0 R/C<</S/JavaScript/JS(/** BVCALC price * qty EVCALC **/ event.value=1;)>>>>>>",
        "<</Type/Annot/Subtype/Widget/FT/Tx/Ff 1/T(sum)/Rect[360 400 450 420]/AA<</C<</S/JavaScript/JS(AFSimple_Calculate\\(\"SUM\", new Array \\(\"total\", \"qty\"\\)\\);)>>>>>>",
        "<</Type/XObject/Subtype/Form/BBox[0 0 20 20]/Length 0>>\nstream\n\nendstream",
        "<</S/JavaScript/JS(AFNumber_Format\\(2,0,0,0,\"$\",true\\);)>>",
    ])
}

#[test]
fn reads_inheritance_orphans_and_tab_order() {
    let w = intricate("");
    let f = fields(&w);
    let names: Vec<&str> = f.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["person.name", "person.name", "orphan", "size", "size", "size", "price", "qty", "total", "sum"]);
    assert_eq!(f[0].rect.x0, 50.0, "left box first although it is listed second");
    assert_eq!((f[0].font_size, f[0].text_color.to_string().as_str(), f[0].max_len), (9.0, "#ff0000", Some(12)));
    assert_eq!(f[2].text_color.to_string(), "#0000ff");
    assert_eq!(f[3].on_value.as_deref(), Some("0"));
    assert_eq!(f[4].options[1].label, "børn");
    assert!(f[7].has_custom_script && !f[6].has_custom_script);
    assert_eq!(f[6].range, Some([Some(0.0), Some(1000.0)]));
    assert_eq!(f[8].calculate, Some(Calculate::Expr { expr: "price * qty".into() }));
}

#[test]
fn calculates_formats_and_clears_need_appearances() {
    let mut w = intricate("");
    put(&mut w, "price", "$1,000.00").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(value(&w, "price"), "1000.00");
    let changed = put(&mut w, "qty", "2.5").unwrap();
    let names: Vec<&str> = changed.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["qty", "total", "sum"]);
    assert_eq!((value(&w, "total").as_str(), shown(&w, "total").as_str()), ("2500", "$2,500.00"));
    assert_eq!(value(&w, "sum"), "2502.5");
    assert_eq!(shown(&w, "person.name"), "Ola", "NeedAppearances asked for this one too");
    let bytes = w.bytes();
    let tail = &bytes[bytes.windows(5).position(|x| x == b"%%EOF").unwrap()..];
    assert!(!tail.windows(15).any(|x| x == b"NeedAppearances"));

    let e = put(&mut w, "price", "1001").unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert!(e.to_string().contains("between 0 and 1000"), "{e}");
    assert!(put(&mut w, "price", "lots").unwrap_err().to_string().contains("1,234.50"));
    assert!(put(&mut w, "total", "5").unwrap_err().to_string().contains("read-only"));
    assert!(put(&mut w, "person.name", "a name of more than twelve").unwrap_err().to_string().contains("at most 12"));
    // Both boxes of one field change together.
    assert_eq!(put(&mut w, "person.name", "Kari").unwrap().len(), 2);
}

#[test]
fn buttons_with_one_value_act_together() {
    let mut w = intricate("");
    let on = |w: &feiye_doc::WorkingDoc| {
        fields(w).iter().filter(|f| f.name == "size").map(|f| f.value == FieldValue::One(f.on_value.clone().unwrap())).collect::<Vec<_>>()
    };
    assert_eq!(on(&w), [true, false, true]);
    put(&mut w, "size", "børn").unwrap();
    assert_eq!(on(&w), [false, true, false]);
    put(&mut w, "size", "small").unwrap();
    assert_eq!(on(&w), [true, false, true]);
}

#[test]
fn xfa() {
    let mut w = intricate("/XFA[(template) 20 0 R]");
    assert_eq!(info(w.doc().unwrap()).unwrap().xfa, Xfa::Static);
    put(&mut w, "qty", "1").unwrap();
    assert_eq!(info(reload(&w).doc().unwrap()).unwrap().xfa, Xfa::None);

    let mut w = pdf(&[
        "<</Type/Catalog/Pages 2 0 R/NeedsRendering true/AcroForm<</Fields[]/XFA 4 0 R>>>>",
        "<</Type/Pages/Kids[3 0 R]/Count 1>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]>>",
        "<</Length 0>>\nstream\n\nendstream",
    ]);
    assert_eq!(info(w.doc().unwrap()).unwrap().xfa, Xfa::Dynamic);
    let e = make(&mut w, serde_json::json!([{"name": "a", "kind": "text", "page": 0, "rect": [0, 0, 50, 20]}])).unwrap_err();
    assert_eq!(e.code(), "unsupported");
}

#[test]
fn signatures_freeze_fields() {
    let doc = |p: &str| {
        pdf(&[
            &format!("<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[4 0 R 5 0 R 6 0 R]/SigFlags 3>>{p}>>"),
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Annots[4 0 R 5 0 R 6 0 R]>>",
            "<</Subtype/Widget/FT/Tx/T(a)/Rect[0 0 50 20]>>",
            "<</Subtype/Widget/FT/Tx/T(b)/Rect[0 30 50 50]>>",
            "<</Subtype/Widget/FT/Sig/T(s)/Rect[0 60 50 80]/V 7 0 R/Lock<</Action/Include/Fields[(a)]>>>>",
            "<</Type/Sig/Contents<00>/ByteRange[0 1 2 3]/Reference[<</TransformMethod/DocMDP/TransformParams<</P 1>>>>]>>",
        ])
    };
    let mut w = doc("");
    assert!(field(&w, "s").signed && field(&w, "a").read_only && !field(&w, "b").read_only);
    assert!(put(&mut w, "a", "1").unwrap_err().to_string().contains("locked"));
    assert!(put(&mut w, "s", "1").is_err());
    put(&mut w, "b", "1").unwrap();
    let id = field(&w, "b").id;
    assert_eq!(change(&mut w, &id, serde_json::json!({"label": "x"})).unwrap_err().code(), "not_permitted");
    assert_eq!(w.edit("flat", |tx| flatten(tx, None)).unwrap_err().code(), "not_permitted");
    assert_eq!(w.edit("del", |tx| delete(tx, std::slice::from_ref(&id))).unwrap_err().code(), "not_permitted");
    // Certified with "no changes allowed".
    let mut w = doc("/Perms<</DocMDP 7 0 R>>");
    assert_eq!(put(&mut w, "b", "1").unwrap_err().code(), "not_permitted");
    assert!(field(&w, "b").read_only);
}
