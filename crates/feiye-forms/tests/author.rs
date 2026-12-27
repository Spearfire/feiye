mod common;
use common::*;
use serde_json::json;
use feiye_content::set_font_dirs;
use feiye_forms::*;

/// Every kind and look on one page, shared by the picture test and the structure tests.
fn gallery(page: usize) -> feiye_doc::WorkingDoc {
    set_font_dirs(vec!["/usr/share/fonts".into(), "C:/Windows/Fonts".into()]);
    let mut w = blank();
    let b = "#1d4ed8";
    let mut f = vec![
        json!({"name":"t.plain","kind":"text","rect":[50,740,250,760],"border_color":b,"fill_color":"#eff6ff","value":"Auto size gjpqy"}),
        json!({"name":"t.center","kind":"text","rect":[260,740,420,760],"border_color":b,"align":"center","font_size":10,"value":"centre"}),
        json!({"name":"t.right","kind":"text","rect":[430,740,590,760],"border_color":b,"align":"right","font_size":10,"text_color":"#dc2626","value":"right"}),
        json!({"name":"t.multi","kind":"text","multiline":true,"rect":[50,650,250,730],"border_color":b,"font_size":11,"value":"A paragraph that wraps over several lines because the box is narrow.\n\nNew paragraph."}),
        json!({"name":"t.shrink","kind":"text","multiline":true,"rect":[260,650,420,730],"border_color":b,"value":"This one shrinks to fit. ".repeat(14)}),
        json!({"name":"t.uni","kind":"text","rect":[430,700,590,730],"border_color":b,"font_size":12,"value":"Zażółć Ω Привет €"}),
        json!({"name":"t.comb","kind":"text","comb":true,"max_len":8,"rect":[50,610,250,635],"border_color":b,"value":"AB12gW"}),
        json!({"name":"t.pass","kind":"text","password":true,"rect":[260,610,420,635],"border_color":b,"value":"secret"}),
        json!({"name":"t.neg","kind":"text","rect":[430,610,590,635],"border_color":b,"value":"-1234.5",
               "format":{"type":"number","decimals":2,"separator":2,"negative":3,"currency":"€ ","prepend":true}}),
        json!({"name":"combo","kind":"combo","rect":[50,570,250,590],"border_color":b,"options":[{"value":"no","label":"Norway"},{"value":"jp","label":"Japan"}],"value":"jp"}),
        json!({"name":"list","kind":"list","multi_select":true,"rect":[260,520,420,590],"border_color":b,"font_size":11,
               "options":(1..=9).map(|i| json!({"value":format!("{i}"),"label":format!("Item {i}")})).collect::<Vec<_>>(),"value":["5","7"]}),
        json!({"name":"push","kind":"button","label":"Press me","rect":[430,560,590,590],"border_color":b}),
        json!({"name":"sig","kind":"signature","rect":[50,520,250,560],"border_color":b,"border_width":2}),
    ];
    for (i, s) in ["check", "circle", "cross", "diamond", "square", "star"].iter().enumerate() {
        let x = 50 + 40 * i;
        f.push(json!({"name":format!("c{i}"),"kind":"checkbox","style":s,"rect":[x,480,x + 24,504],"value":"Yes"}));
        f.push(json!({"name":"r","kind":"radio","style":s,"on_value":format!("v{i}"),"rect":[x,440,x + 24,464]}));
        f.push(json!({"name":format!("solo{i}"),"kind":"radio","style":s,"on_value":"on","rect":[x,400,x + 24,424],"value":"on"}));
    }
    for v in &mut f {
        v["page"] = page.into();
    }
    make(&mut w, json!(f)).unwrap();
    w
}

fn engine() -> std::sync::Arc<feiye_render::Engine> {
    static E: std::sync::OnceLock<std::sync::Arc<feiye_render::Engine>> = std::sync::OnceLock::new();
    E.get_or_init(|| {
        let dir = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        let vendor = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium");
        feiye_render::Engine::load(&vendor.join(dir).join(feiye_render::library_name())).unwrap()
    })
    .clone()
}
fn render(w: &feiye_doc::WorkingDoc, page: usize, scale: f64) -> feiye_render::Bitmap {
    let doc = engine().open(w.bytes(), None).unwrap();
    doc.render(page, &feiye_render::RenderOptions { scale, ..Default::default() }).unwrap()
}
fn save_png(b: &feiye_render::Bitmap, name: &str) {
    if let Ok(dir) = std::env::var("FEIYE_KEEP") {
        image::save_buffer(format!("{dir}/{name}"), &b.data, b.width, b.height, image::ColorType::Rgba8).unwrap();
    }
}

#[test]
fn creates_every_kind() {
    let w = gallery(0);
    keep(&w, "gallery.pdf");
    save_png(&render(&w, 0, 2.0), "gallery.png");
    let f = fields(&w);
    assert_eq!(f.len(), 31);
    assert_eq!(value(&w, "t.uni"), "Zażółć Ω Привет €");
    assert_eq!(value(&w, "list"), "[\"5\", \"7\"]");
    assert_eq!((value(&w, "t.pass").as_str(), shown(&w, "t.pass").as_str()), ("", "******"));
    assert!(!w.bytes().windows(6).any(|x| x == b"secret"), "passwords are never written");
    assert_eq!(shown(&w, "t.neg"), "(\u{80} 1.234,50)");
    assert_eq!(shown(&w, "combo"), "Japan");
    assert_eq!(shown(&w, "t.comb"), "A|B|1|2|g|W");
    assert_eq!(field(&w, "c2").style, Some(MarkStyle::Cross));
    assert_eq!(f.iter().filter(|f| f.name == "r").count(), 6);

    // On the rotated page the same fields read upright.
    let w = gallery(1);
    keep(&w, "gallery90.pdf");
    save_png(&render(&w, 1, 2.0), "gallery90.png");
}

#[test]
fn pixels_follow_the_value() {
    let mut w = blank();
    make(&mut w, json!([{"name":"c","kind":"checkbox","page":0,"rect":[100,100,140,140],"style":"square"}])).unwrap();
    let dark = |w: &feiye_doc::WorkingDoc| {
        let b = render(w, 0, 1.0);
        let i = ((792 - 120) * b.width as usize + 120) * 4;
        b.data[i] < 80
    };
    assert!(!dark(&w));
    put(&mut w, "c", "Yes").unwrap();
    assert!(dark(&w));
    w.edit("flatten", |tx| flatten(tx, None)).unwrap();
    assert!(dark(&w), "flattening keeps the look");
    assert!(fields(&w).is_empty());
    assert_eq!(info(reload(&w).doc().unwrap()).unwrap().fields, 0);
}

#[test]
fn flattens_single_pages_without_visible_change() {
    let mut w = gallery(0);
    make(&mut w, json!([{"name":"other","kind":"text","page":1,"rect":[50,50,150,70],"value":"stays"}])).unwrap();
    let before = render(&w, 0, 1.0);
    let n = w.edit("flatten", |tx| flatten(tx, Some(&[0]))).unwrap();
    assert_eq!(n, 31);
    keep(&w, "flat.pdf");
    let after = render(&w, 0, 1.0);
    let differing = before.data.iter().zip(&after.data).filter(|(a, b)| a.abs_diff(**b) > 40).count();
    assert!(differing < 200, "{differing} samples differ");
    let left = fields(&w);
    assert_eq!((left.len(), left[0].name.as_str()), (1, "other"));
}

#[test]
fn updates_rename_and_delete() {
    let mut w = blank();
    make(&mut w, json!([
        {"name":"a","kind":"text","page":0,"rect":[0,0,100,20],"value":"2","format":{"type":"number","decimals":1}},
        {"name":"b c","kind":"text","page":0,"rect":[0,30,100,50],"value":"3"},
        {"name":"last","kind":"text","page":0,"rect":[0,60,100,80],"calculate":{"op":"sum","fields":["mid","a"]}},
        {"name":"mid","kind":"text","page":0,"rect":[0,90,100,110],"calculate":{"expr":"a * b\\ c"}},
        {"name":"r","kind":"radio","page":0,"rect":[200,0,220,20]},
        {"name":"r","kind":"radio","page":0,"rect":[230,0,250,20],"value":"Choice2"},
    ])).unwrap();
    // `last` was listed first but depends on `mid`.
    assert_eq!((value(&w, "mid"), value(&w, "last"), value(&w, "r")), ("6".into(), "8".into(), "Choice2".into()));

    let id = field(&w, "a").id;
    let f = change(&mut w, &id, json!({"name":"group.a","tab_index":3,"rect":[0,0,200,30],"required":true,"format":null})).unwrap();
    assert_eq!((f.name.as_str(), f.tab_index, f.required, f.format.is_none(), f.rect.x1), ("group.a", 3, true, true, 200.0));
    assert_eq!(field(&w, "mid").calculate, Some(Calculate::Expr { expr: "group.a * b\\ c".into() }));
    put(&mut w, "group.a", "10").unwrap();
    assert_eq!(value(&w, "last"), "40");

    // A second box for an existing field shares its value.
    make(&mut w, json!([{"name":"group.a","kind":"text","page":1,"rect":[0,0,100,20]}])).unwrap();
    assert_eq!(put(&mut w, "group.a", "5").unwrap().iter().filter(|f| f.name == "group.a").count(), 2);
    assert_eq!(value(&w, "last"), "20");
    let second = fields(&w).into_iter().find(|f| f.name == "group.a" && f.page == 1).unwrap().id;
    change(&mut w, &second, json!({"name":"free"})).unwrap();
    put(&mut w, "free", "7").unwrap();
    assert_eq!((value(&w, "group.a"), value(&w, "free")), ("5".into(), "7".into()));

    for bad in [
        json!([{"name":"group","kind":"text","page":0,"rect":[0,0,50,20]}]),
        json!([{"name":"free.x","kind":"text","page":0,"rect":[0,0,50,20]}]),
        json!([{"name":"free","kind":"checkbox","page":0,"rect":[0,0,50,20]}]),
        json!([{"name":"a..b","kind":"text","page":0,"rect":[0,0,50,20]}]),
        json!([{"name":"x","kind":"text","page":0,"rect":[0,0,50,20],"comb":true}]),
        json!([{"name":"x","kind":"text","page":0,"rect":[0,0,50,20],"calculate":{"expr":"nope + 1"}}]),
        json!([{"name":"x","kind":"text","page":0,"rect":[0,0,50,20],"calculate":{"expr":"x + 1"}}]),
        json!([{"name":"x","kind":"text","page":9,"rect":[0,0,50,20]}]),
    ] {
        let revision = w.revision();
        assert!(make(&mut w, bad.clone()).is_err(), "{bad}");
        assert_eq!(w.revision(), revision, "a refused edit changes nothing");
    }

    let radio = fields(&w).into_iter().filter(|f| f.name == "r").collect::<Vec<_>>();
    change(&mut w, &radio[1].id, json!({"on_value":"två"})).unwrap();
    assert_eq!(value(&w, "r"), "två");
    w.edit("delete", |tx| delete(tx, &[radio[1].id.clone(), id.clone()])).unwrap();
    assert_eq!(value(&w, "r"), "<null>");
    assert!(!fields(&w).iter().any(|f| f.name == "group.a"));
    keep(&w, "edited.pdf");
    let all: Vec<String> = fields(&w).into_iter().map(|f| f.id).collect();
    w.edit("delete", |tx| delete(tx, &all)).unwrap();
    assert_eq!(info(reload(&w).doc().unwrap()).unwrap().fields, 0);
}

#[test]
fn field_json_matches_the_contract() {
    let w = gallery(0);
    let j = serde_json::to_value(field(&w, "t.neg")).unwrap();
    for key in ["id", "name", "label", "kind", "page", "rect", "value", "options", "read_only", "required", "multiline",
        "password", "comb", "editable", "multi_select", "font_size", "align", "text_color", "border_color", "fill_color",
        "border_width", "format", "has_custom_script", "signed", "tab_index"] {
        assert!(j.get(key).is_some(), "{key}");
    }
    assert_eq!(j["format"], json!({"type":"number","decimals":2,"separator":2,"negative":3,"currency":"€ ","prepend":true}));
    assert_eq!((&j["kind"], &j["align"], &j["border_color"]), (&json!("text"), &json!("left"), &json!("#1d4ed8")));
    // The same object is accepted back as a patch.
    serde_json::from_value::<Patch>(j).unwrap();
}
