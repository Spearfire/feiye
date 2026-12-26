mod common;
use common::*;
use serde_json::json;
use feiye_forms::*;

fn source() -> feiye_doc::WorkingDoc {
    let mut w = blank();
    make(&mut w, json!([
        {"name":"p.name","kind":"text","page":0,"rect":[0,0,100,20],"value":"Åse \"Ω\" <a&b>; (x\\"},
        {"name":"p.note","kind":"text","multiline":true,"page":0,"rect":[0,30,100,80],"value":"=1+1\nline, two\ttab"},
        {"name":"ok","kind":"checkbox","page":0,"rect":[0,90,20,110],"on_value":"J a","value":"J a"},
        {"name":"no","kind":"checkbox","page":0,"rect":[30,90,50,110]},
        {"name":"r","kind":"radio","page":0,"rect":[0,120,20,140],"on_value":"one"},
        {"name":"r","kind":"radio","page":0,"rect":[30,120,50,140],"on_value":"two","value":"two"},
        {"name":"l","kind":"list","multi_select":true,"page":0,"rect":[0,150,100,200],"options":[{"value":"a","label":"A"},{"value":"b","label":"B"},{"value":"c","label":"C"}],"value":["a","c"]},
        {"name":"n","kind":"text","page":0,"rect":[0,210,100,230],"value":"1.234","format":{"type":"number","decimals":1,"separator":2}},
        {"name":"pw","kind":"text","password":true,"page":0,"rect":[0,240,100,260],"value":"hush"},
    ])).unwrap();
    w
}

fn values(w: &feiye_doc::WorkingDoc) -> Vec<(String, FieldValue)> {
    fields(w).into_iter().map(|f| (f.name, f.value)).collect()
}

#[test]
fn every_format_round_trips() {
    let mut src = source();
    // Style 2: typed "1.234" is twelve hundred.
    assert_eq!(value(&src, "n"), "1234");
    let want = values(&src);
    for (format, ext) in [
        (DataFormat::Fdf, "fdf"), (DataFormat::Xfdf, "xfdf"), (DataFormat::Csv, "csv"), (DataFormat::Json, "json"), (DataFormat::Txt, "txt"),
    ] {
        let data = export(src.doc().unwrap(), format, "Ünï form.pdf").unwrap();
        if let Ok(dir) = std::env::var("FEIYE_KEEP") {
            std::fs::write(format!("{dir}/data.{ext}"), &data).unwrap();
        }
        assert!(!data.windows(4).any(|x| x == b"hush"));
        let mut dst = source();
        dst.edit("clear", |tx| {
            for n in ["p.name", "p.note", "ok", "l", "n"] {
                set(tx, n, &FieldValue::Null)?;
            }
            set(tx, "no", &"Yes".into())?;
            set(tx, "r", &"one".into())
        })
        .unwrap();
        assert_ne!(values(&dst), want);
        let n = dst.edit("import", |tx| import(tx, &data)).unwrap();
        assert_eq!(n, 7, "{ext}");
        assert_eq!(values(&dst), want, "{ext}");
    }
}

#[test]
fn accepts_files_from_elsewhere() {
    let mut w = source();
    let mut load = |data: &str| w.edit("import", |tx| import(tx, data.as_bytes()));
    assert_eq!(load("name;value\nok;Off\np.name;\"semi;colon\"").unwrap(), 2);
    assert_eq!(load("{\"p\":{\"name\":5},\"ok\":true,\"unknown\":1}").unwrap(), 2);
    // Flat names, no namespace, and an entry this form cannot take.
    let xml = "<xfdf><fields><field name='p.note'><value>x</value></field><field name='r'><value>nine</value></field></fields></xfdf>";
    assert_eq!(load(xml).unwrap(), 1);
    let fdf = "%FDF-1.2\n7 0 obj<</FDF<</Fields[8 0 R<</T(n)/V(\\1012)>>]>>>>endobj 8 0 obj<</T(p)/Kids[<</T(name)/V<FEFF00C5>>>]>>endobj";
    assert_eq!(load(fdf).unwrap(), 1, "“A2” is not a number");
    for bad in ["", "hello", "<html/>", "<xfdf", "{", "%FDF-1.2 junk", "a,b\n1,2"] {
        assert!(load(bad).is_err(), "{bad}");
    }
    assert_eq!((value(&w, "p.name"), value(&w, "ok"), value(&w, "p.note")), ("Å".into(), "J a".into(), "x".into()));
}
