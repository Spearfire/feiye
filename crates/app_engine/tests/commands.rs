use app_engine::{App, Paths, Reply};
use document_engine::lopdf::{dictionary, Dictionary, Document, Object, Stream};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Desk {
    app: Arc<App>,
    dir: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Desk {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = std::env::temp_dir().join(format!("desk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        let library = root.join("vendor/pdfium").join(sub).join(render_engine::library_name());
        let app = App::new(Paths { library, copies: Path::new(env!("CARGO_TARGET_TMPDIR")).join("engine"), folder: dir.clone(), fonts: root.join("apps/desktop/src-tauri/fonts") }, Box::new(|_, _| {})).unwrap();
        for f in ["report.pdf", "form.pdf"] {
            std::fs::copy(root.join("tests/fixtures").join(f), dir.join(f)).unwrap();
        }
        Desk { app, dir }
    }
    fn path(&self, f: &str) -> String {
        self.dir.join(f).display().to_string()
    }
    fn try_call(&self, name: &str, args: Value) -> core_engine::Result<Value> {
        self.app.dispatch(name, args).map(|r| match r {
            Reply::Json(v) => v,
            Reply::Binary(_) => Value::Null,
        })
    }
    fn call(&self, name: &str, args: Value) -> Value {
        self.try_call(name, args).unwrap_or_else(|e| panic!("{name}: {e}"))
    }
    fn open(&self, f: &str) -> u64 {
        self.call("doc.open", json!({ "path": self.path(f) }))["id"].as_u64().unwrap()
    }
    fn text(&self, doc: u64, page: usize) -> String {
        let v = self.app.session(doc as u32).unwrap().view();
        v.text(page).unwrap().chars.iter().collect()
    }
    fn picture(&self, doc: u64, page: usize) -> (u32, Vec<u8>) {
        let v = self.app.session(doc as u32).unwrap().view();
        let b = v.render(page, &render_engine::RenderOptions::default()).unwrap();
        (b.width, b.data)
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn colourful(path: &Path) {
    let mut d = Document::with_version("1.7");
    let pages = d.new_object_id();
    let tint = d.add_object(Stream::new(
        dictionary! { "FunctionType" => 4, "Domain" => vec![0.into(), 1.into()],
        "Range" => vec![0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into()] },
        b"{ dup 0.2 mul 1 exch sub exch dup 0.9 mul 1 exch sub exch 1 exch sub }".to_vec(),
    ));
    let fade = d.add_object(dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "N" => 1,
        "C0" => vec![1.into(), 0.into(), 0.into()], "C1" => vec![0.into(), 0.into(), 1.into()] });
    let photo: Vec<u8> = (0..32 * 32).flat_map(|i| [(i % 32 * 8) as u8, 40, (i / 32 * 8) as u8]).collect();
    let image = d.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 32, "Height" => 32,
        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 },
        photo,
    ));
    let mask = d.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 400.into(), 400.into()],
        "Group" => dictionary! { "S" => "Transparency", "CS" => "DeviceGray" } },
        b"0.5 g 0 0 400 400 re f".to_vec(),
    ));
    let font = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" };
    let res = dictionary! {
        "Font" => dictionary! { "F" => font },
        "XObject" => dictionary! { "I" => image },
        "ColorSpace" => dictionary! { "Spot" => vec!["Separation".into(), "Warm".into(), "DeviceRGB".into(), tint.into()] },
        "Shading" => dictionary! { "S" => dictionary! { "ShadingType" => 2, "ColorSpace" => "DeviceRGB",
            "Coords" => vec![20.into(), 0.into(), 380.into(), 0.into()], "Function" => fade } },
        "ExtGState" => dictionary! { "Half" => dictionary! { "SMask" => dictionary! { "S" => "Luminosity", "G" => mask } } },
    };
    let content = b"BT /F 24 Tf 20 360 Td (Black words) Tj ET 0 0 0 rg 20 250 100 80 re f \
        1 0 0 rg 140 250 100 80 re f /Spot cs 1 scn 260 250 100 80 re f \
        q 20 150 360 60 re W n /S sh Q q 100 0 0 100 20 30 cm /I Do Q \
        q 40 0 0 40 140 30 cm BI /W 1 /H 1 /CS /RGB /BPC 8 ID \x00\xff\x00 EI Q \
        q /Half gs 0 0 1 rg 200 30 100 100 re f Q";
    let content = d.add_object(Stream::new(Dictionary::new(), content.to_vec()));
    let page = d.add_object(dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => content, "Resources" => res,
        "MediaBox" => vec![0.into(), 0.into(), 400.into(), 400.into()] });
    d.set_object(pages, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::from(page)] });
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    d.trailer.set("Root", root);
    d.save(path).unwrap();
}

#[test]
fn gray_and_light_pdfs_keep_their_text() {
    let d = Desk::new("ink");
    colourful(&d.dir.join("colours.pdf"));
    let doc = d.open("colours.pdf");
    let before = d.picture(doc, 0);
    let at = |p: &(u32, Vec<u8>), x: u32, y: u32| {
        let i = ((400 - y) * p.0 + x) as usize * 4;
        [p.1[i], p.1[i + 1], p.1[i + 2]].map(i32::from)
    };
    for (n, extra) in [json!({ "color": "gray" }), json!({ "save_ink": "high" }), json!({ "color": "gray", "save_ink": "medium" })].iter().enumerate() {
        let name = format!("out{n}.pdf");
        let mut settings = json!({ "printer": "pdf", "as_image": false, "output": d.path(&name),
            "layout": { "type": "size", "mode": "actual", "paper_from_pdf": true } });
        settings.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let r = d.call("print.run", json!({ "doc": doc, "settings": settings }));
        assert_eq!(r["pictures"], false, "{extra}");
        let out = d.open(&name);
        assert!(d.text(out, 0).contains("Black words"));
        let p = d.picture(out, 0);
        if let Ok(keep) = std::env::var("KEEP_OUTPUT") {
            std::fs::copy(d.path(&name), Path::new(&keep).join(&name)).unwrap();
        }
        let gray = extra.get("color").is_some();
        for (x, y) in [(70, 290), (190, 290), (310, 290), (60, 180), (200, 180), (340, 180), (100, 60), (160, 50), (250, 80)] {
            let (old, new) = (at(&before, x, y), at(&p, x, y));
            if gray {
                assert!(new[0] == new[1] && new[1] == new[2], "{extra} {x},{y}: {new:?}");
            }
            if extra.get("save_ink").is_some() {
                assert!(new.iter().sum::<i32>() > old.iter().sum::<i32>() + 20, "{extra} {x},{y}: {old:?} -> {new:?}");
            }
        }
        let dark = (20..150).flat_map(|x| (360..380).map(move |y| (x, y))).map(|(x, y)| at(&p, x, y)[0]).min().unwrap();
        assert!(dark < 40, "{extra}: {dark}");
        assert_eq!(at(&p, 390, 390), [255; 3]);
    }
}

#[test]
fn batches_number_on_and_survive_bad_files() {
    let d = Desk::new("batch");
    std::fs::write(d.path("broken.pdf"), b"not a pdf").unwrap();
    std::fs::copy(d.path("form.pdf"), d.path("other.pdf")).unwrap();
    let open = d.open("form.pdf");
    let args = json!({ "doc": open, "annots": [{ "page": 0, "kind": "redact", "rect": [60, 400, 260, 440], "color": "#dc2626" }] });
    d.call("annot.add", args);
    let steps = json!([
        { "command": "decor.watermark", "args": { "text": "COPY" } },
        { "command": "decor.bates", "args": { "prefix": "AB", "digits": 4, "start": 7 } },
    ]);
    let files = json!(["report.pdf", "broken.pdf", "form.pdf", "other.pdf"].map(|f| json!({ "path": d.path(f) })));
    let r = d.call("batch.run", json!({ "files": files, "steps": steps, "dir": d.path("out"), "name": "{bates} {name}" }));
    assert_eq!(r[0]["bates"], json!(["AB0007", "AB0012"]));
    assert!(r[1]["error"].is_string() && r[1]["files"] == json!([]));
    assert_eq!(r[2]["bates"], json!(["AB0013", "AB0013"]), "the broken file used no numbers");
    assert_eq!(r[3]["bates"], json!(["AB0014", "AB0014"]));
    assert!(r[2]["note"].as_str().unwrap().contains("redaction") && r[3]["note"].is_null());
    let first = d.open("out/AB0007 report.pdf");
    assert!(d.text(first, 5).contains("AB0012") && d.text(first, 5).contains("COPY"));
    assert!(!d.text(open, 0).contains("AB00"));
    assert_eq!(d.call("doc.list", json!({})).as_array().unwrap().len(), 2, "hidden copies are closed");

    let again = d.call("batch.run", json!({ "files": files, "steps": steps, "dir": d.path("out"), "name": "{bates} {name}" }));
    assert!(again[0]["files"][0].as_str().unwrap().ends_with("(2).pdf"));
    let word = d.call("batch.run", json!({ "files": files, "dir": d.path("out"), "format": "docx" }));
    assert!(word[0]["files"][0].as_str().unwrap().ends_with("report.docx"));
    let png = d.call("batch.run", json!({ "files": files, "dir": d.path("out"), "format": "png", "options": { "dpi": 40 } }));
    assert_eq!(png[0]["files"].as_array().unwrap().len(), 6);
    let lock = json!([{ "command": "security.set", "args": { "open_password": "secret words", "algorithm": "aes256",
        "permissions": { "print": "high", "change": "any", "copy": true, "accessibility": true } } }]);
    let locked = d.call("batch.run", json!({ "files": [{ "path": d.path("other.pdf") }], "steps": lock, "dir": d.path("locked") }));
    assert!(locked[0]["error"].is_null(), "{locked}");
    assert_eq!(d.try_call("doc.open", json!({ "path": d.path("locked/other.pdf") })).unwrap_err().code(), "password_required");
    assert!(d.try_call("batch.run", json!({ "files": files, "steps": [{ "command": "doc.close" }], "dir": d.path("x") })).is_err());
}

#[test]
fn tags_describe_the_page_without_changing_it() {
    let d = Desk::new("tags");
    colourful(&d.dir.join("colours.pdf"));
    for (file, figures) in [("report.pdf", 6), ("form.pdf", 0), ("colours.pdf", 1)] {
        let doc = d.open(file);
        let (text, look) = (d.text(doc, 0), d.picture(doc, 0));
        assert_eq!(d.call("access.check", json!({ "doc": doc }))["tagged"], false);
        d.call("access.tag", json!({ "doc": doc, "language": "en" }));
        assert_eq!(d.text(doc, 0), text, "{file}");
        assert_eq!(d.picture(doc, 0), look, "{file}: the page looks the same");
        let r = d.call("access.check", json!({ "doc": doc }));
        assert_eq!((&r["tagged"], &r["language"]), (&json!(true), &json!("en")));
        let found = r["figures"].as_array().unwrap();
        assert!(found.len() >= figures, "{file}: {r}");
        if let Some(f) = found.first() {
            d.call("access.set", json!({ "doc": doc, "alt": { f["id"].as_str().unwrap(): "Sales by month" }, "language": "de" }));
            let r = d.call("access.check", json!({ "doc": doc }));
            assert_eq!((&r["figures"][0]["alt"], &r["language"]), (&json!("Sales by month"), &json!("de")));
        }
        assert!(d.try_call("access.tag", json!({ "doc": doc, "language": "en" })).is_err(), "not twice by accident");
        d.app.session(doc as u32).unwrap().read(|pdf| {
            for page in document_engine::structure::pages(pdf) {
                let content = String::from_utf8_lossy(&pdf.get_page_content(page)).into_owned();
                assert_eq!(content.matches("BDC").count() + content.matches("BMC").count(), content.matches("EMC").count());
                assert!(content.contains("/MCID"));
            }
            Ok(())
        }).unwrap();
        if let Ok(keep) = std::env::var("KEEP_OUTPUT") {
            d.call("doc.save", json!({ "doc": doc, "path": Path::new(&keep).join(format!("tagged-{file}")) }));
        }
        d.call("access.tag", json!({ "doc": doc, "language": "en", "replace": true }));
        assert_eq!(d.picture(doc, 0), look, "{file}: tagged again");
    }
}

#[test]
fn boxes_and_lines_on_a_page_are_found_whichever_way_it_is_turned() {
    let d = Desk::new("fill");
    for rotate in [0, 90, 180, 270] {
        let mut doc = Document::load(d.path("report.pdf")).unwrap();
        let page = *doc.get_pages().get(&1).unwrap();
        // A box of 14 x 11 points with a border of 1 point around it, and a line of 160 points.
        let ops = "q 1 0 0 1 0 0 cm 1 g 0 0 2000 2000 re f 0 G 1 w 99.5 299.5 15 12 re S 0.5 w 200 300 m 360 300 l S Q";
        let id = doc.add_object(Stream::new(dictionary! {}, ops.into()));
        let p = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
        p.set("Contents", id);
        p.set("Rotate", rotate);
        p.remove(b"Annots");
        doc.save(d.path("boxes.pdf")).unwrap();
        let open = d.call("doc.open", json!({ "path": d.path("boxes.pdf") }))["id"].clone();
        let near = |v: &Value, want: [f64; 4]| {
            assert!(v.as_array().is_some_and(|v| v.iter().zip(want).all(|(a, b)| (a.as_f64().unwrap() - b).abs() < 0.05)), "{rotate}: {v} is not {want:?}");
        };
        let got = d.call("fill.place", json!({ "doc": open, "page": 0, "at": [103, 309], "reach": 20 }));
        near(&got["inside"], [100.0, 300.0, 114.0, 311.0]);
        let along = if rotate % 180 == 0 { 1.0 } else { 0.0 };
        if along == 1.0 {
            let up = if rotate == 0 { 308 } else { 292 };
            let edge = if rotate == 0 { 300.25 } else { 299.75 };
            let got = d.call("fill.place", json!({ "doc": open, "page": 0, "at": [280, up], "reach": 20 }));
            assert_eq!(got["inside"], Value::Null);
            near(&got["line"], [200.0, edge, 360.0, edge]);
        }
        assert_eq!(d.call("fill.place", json!({ "doc": open, "page": 0, "at": [280, 500], "reach": 20 }))["line"], Value::Null);
        d.call("doc.close", json!({ "doc": open }));
    }
    let fonts = d.call("font.list", Value::Null);
    assert_eq!(fonts.as_array().unwrap().iter().filter(|f| f["bundled"] == true).count(), 22);
}
