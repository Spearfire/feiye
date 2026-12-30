use app_engine::{App, Paths, Reply};
use atlas_engine::lopdf::{dictionary, Dictionary, Document, Object, Stream};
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
        let library = root.join("vendor/pdfium").join(sub).join(apollo_engine::library_name());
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
        let b = v.render(page, &apollo_engine::RenderOptions::default()).unwrap();
        (b.width, b.data)
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_whole_folder_is_searched_with_everything_below_it() {
    let d = Desk::new("folder");
    std::fs::create_dir_all(d.dir.join("pile/deep")).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    for (from, to) in [("report", "a.pdf"), ("report", "deep/b.PDF"), ("rotated", "c.pdf")] {
        std::fs::copy(fixtures.join(format!("{from}.pdf")), d.dir.join("pile").join(to)).unwrap();
    }
    std::fs::write(d.dir.join("pile/broken.pdf"), b"%PDF-1.4 and then nothing").unwrap();
    std::fs::write(d.dir.join("pile/notes.txt"), b"Feiye").unwrap();
    let pile = d.path("pile");
    let look = |deep: bool, text: &str| d.call("search.folder", json!({ "dir": pile, "deep": deep, "query": { "text": text } }));

    let alone = d.open("report.pdf");
    let expected = d.call("search.pages", json!({ "doc": alone, "query": { "text": "Feiye" }, "from": 0, "to": 99 })).as_array().unwrap().len();
    assert!(expected > 0);
    let all = look(true, "Feiye");
    let files = all["files"].as_array().unwrap();
    assert_eq!(files.iter().map(|f| f["name"].as_str().unwrap()).collect::<Vec<_>>(), ["a.pdf", "b.PDF"], "the folder itself comes before what is in it");
    assert_eq!(files[1]["folder"], "deep");
    assert!(files.iter().all(|f| f["hits"].as_array().unwrap().len() == expected));
    assert_eq!((all["searched"].as_u64(), all["total"].as_u64(), all["stopped"].as_bool()), (Some(4), Some(4), Some(false)));
    assert_eq!(all["unread"][0]["name"], "broken.pdf", "a damaged file is named, not passed over");
    assert_eq!(look(false, "Feiye")["files"].as_array().unwrap().len(), 1);
    assert_eq!(look(true, "nowhere to be found")["files"].as_array().unwrap().len(), 0);
    assert!(d.try_call("search.folder", json!({ "dir": pile, "query": { "text": "(", "regex": true } })).is_err());
    assert!(d.try_call("search.folder", json!({ "dir": d.path("missing"), "query": { "text": "a" } })).is_err());
}

#[test]
fn a_batch_redacts_what_it_finds_and_writes_the_code_on_the_box() {
    let d = Desk::new("codes");
    let step = json!({ "command": "redact.matches", "args": { "patterns": ["email"], "custom": ["Feiye"], "look": { "overlay_text": "(b)(6)", "align": "center" } } });
    let out = d.call("batch.run", json!({ "files": [{ "path": d.path("report.pdf") }, { "path": d.path("form.pdf") }], "steps": [step], "dir": d.path("out") }));
    assert!(out[0]["error"].is_null(), "{out}");
    assert!(out[0]["redacted"].as_u64().unwrap() > 1);
    assert_eq!(out[1]["redacted"], 0, "nothing to find is not a failure: {out}");
    let doc = d.call("doc.open", json!({ "path": out[0]["files"][0] }))["id"].as_u64().unwrap();
    let text = d.text(doc, 0);
    assert!(!text.contains("Feiye") && !text.contains('@'), "{text}");
    assert!(text.replace(char::is_whitespace, "").contains("(b)(6)"), "{text}");
    let first = d.open("report.pdf");
    assert!(d.text(first, 0).contains("Feiye"), "the original stays as it is");
}

#[test]
fn answers_from_many_forms_become_one_table() {
    let d = Desk::new("answers");
    let form = d.open("form.pdf");
    let fields = d.call("form.list", json!({ "doc": form }));
    let texts: Vec<&str> = fields.as_array().unwrap().iter().filter(|f| f["kind"] == "text" && f["read_only"] == false && f["calculate"].is_null() && f["format"].is_null()).map(|f| f["name"].as_str().unwrap()).collect();
    let n = d.call("form.fill", json!({ "doc": form, "label": "Fill In My Details", "values": [[texts[0], "=1+1"], ["nowhere", "x"]] }));
    assert_eq!(n, 1);
    assert_eq!(d.call("doc.history", json!({ "doc": form }))["steps"], json!(["Fill In My Details"]), "one step for all of it");
    std::fs::write(d.dir.join("broken.pdf"), b"%PDF-1.4 and then nothing").unwrap();
    std::fs::copy(d.dir.join("form.pdf"), d.dir.join("second.pdf")).unwrap();
    let files = json!((["form.pdf", "second.pdf", "report.pdf", "broken.pdf"].map(|f| json!({ "path": d.path(f) }))));
    let out = d.call("form.collect", json!({ "files": files, "path": d.path("all.csv"), "format": "csv" }));
    assert_eq!((out["forms"].as_u64(), out["left"][0]["name"].as_str(), out["left"][1]["name"].as_str()), (Some(2), Some("report.pdf"), Some("broken.pdf")), "{out}");
    let csv = std::fs::read_to_string(d.dir.join("all.csv")).unwrap();
    let head = csv.trim_start_matches('\u{FEFF}').lines().next().unwrap();
    assert!(head.starts_with("File,") && head.contains(texts[0]), "{head}");
    assert!(csv.contains("\r\nform.pdf,") && csv.contains("\r\nsecond.pdf,"), "what is open counts as it is on screen: {csv}");
    assert!(csv.contains("'=1+1"), "an answer is never a formula: {csv}");
    d.call("form.collect", json!({ "files": files, "path": d.path("all.xlsx"), "format": "xlsx" }));
    assert!(std::fs::read(d.dir.join("all.xlsx")).unwrap().starts_with(b"PK"));
    assert!(d.try_call("form.collect", json!({ "files": [{ "path": d.path("report.pdf") }], "path": d.path("none.csv"), "format": "csv" })).is_err());
    assert!(!d.dir.join("none.csv").exists());
}

/// Pages of plain lines: text, size, x, y and whether it is bold.
fn typed(path: &Path, pages: &[&[(&str, f64, f64, f64, bool)]]) {
    let mut doc = Document::with_version("1.7");
    let tree = doc.new_object_id();
    let font = |name: &str| dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name, "Encoding" => "WinAnsiEncoding" };
    let (plain, bold) = (doc.add_object(font("Helvetica")), doc.add_object(font("Helvetica-Bold")));
    let kids: Vec<Object> = pages
        .iter()
        .map(|lines| {
            let show = |l: &(&str, f64, f64, f64, bool)| format!("BT /{} {} Tf 1 0 0 1 {} {} Tm ({}) Tj ET\n", if l.4 { "B" } else { "R" }, l.1, l.2, l.3, l.0);
            let content = doc.add_object(Stream::new(Dictionary::new(), lines.iter().map(show).collect::<String>().into_bytes()));
            let fonts = dictionary! { "R" => plain, "B" => bold };
            doc.add_object(dictionary! { "Type" => "Page", "Parent" => tree, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()], "Contents" => content, "Resources" => dictionary! { "Font" => fonts } }).into()
        })
        .collect();
    let count = kids.len() as i64;
    doc.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    doc.save(path).unwrap();
}

#[test]
fn text_is_replaced_and_the_rest_of_the_line_moves_along() {
    let d = Desk::new("replace");
    let line = |text, x, y, bold| (text, 12.0, x, y, bold);
    // Helvetica at 12 pt: "The cat " is 43.35 wide.
    let first = [line("The cat ", 72.0, 700.0, false), line("sat", 115.35, 700.0, true), line("Column", 300.0, 700.0, false), line("Cat and concat", 72.0, 660.0, false), line("a wide line that sets the edge of the page", 72.0, 620.0, false)];
    typed(&d.dir.join("cats.pdf"), &[&first, &[line("no match", 72.0, 700.0, false), line("cat", 72.0, 600.0, false)]]);
    let doc = d.open("cats.pdf");
    let find = |text: &str| d.call("search.pages", json!({ "doc": doc, "query": { "text": text }, "from": 0, "to": 9 })).as_array().unwrap().clone();
    let at = |text: &str| find(text)[0]["rects"][0].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
    let before = (at("sat"), at("Column"));
    let whole = json!({ "text": "cat", "whole_word": true });

    let start = find("cat")[1]["start"].clone();
    let one = d.call("content.replace", json!({ "doc": doc, "query": whole, "with": "Dog", "only": [0, start] }));
    assert_eq!(one, json!({ "replaced": 1, "missed": 0, "long": [] }));
    assert!(d.text(doc, 0).contains("The cat") && d.text(doc, 0).contains("Dog and concat"), "{}", d.text(doc, 0));
    d.call("doc.undo", json!({ "doc": doc }));

    let all = d.call("content.replace", json!({ "doc": doc, "query": whole, "with": "elephant" }));
    assert_eq!(all, json!({ "replaced": 3, "missed": 0, "long": [] }));
    assert!(d.text(doc, 0).contains("The elephant sat") && d.text(doc, 0).contains("elephant and concat"), "{}", d.text(doc, 0));
    let moved = at("sat")[0] - before.0[0];
    assert!((moved - 30.024).abs() < 0.05, "the bold word after it moves by what the line has grown: {moved}");
    assert_eq!(at("Column"), before.1, "another column stays");
    assert_eq!(d.call("doc.history", json!({ "doc": doc }))["steps"], json!(["Replace Text: cat → elephant"]));
    d.call("doc.undo", json!({ "doc": doc }));
    assert_eq!(at("sat"), before.0);

    let long = d.call("content.replace", json!({ "doc": doc, "query": { "text": "Column" }, "with": "a very much longer heading than there was before" }));
    assert_eq!(long["long"], json!([0]));
    let swapped = d.call("content.replace", json!({ "doc": doc, "query": { "text": "(sets) (the)", "regex": true }, "with": "$2 $1" }));
    assert!(swapped["replaced"] == 1 && d.text(doc, 0).contains("that the sets edge"));
    assert!(d.try_call("content.replace", json!({ "doc": doc, "query": { "text": "unicorn" }, "with": "x" })).is_err());
    let gone = d.call("content.replace", json!({ "doc": doc, "query": { "text": "concat" }, "with": "" }));
    assert!(gone["replaced"] == 1 && !d.text(doc, 0).contains("concat"));
}

#[test]
fn headings_become_bookmarks_and_a_contents_page() {
    let d = Desk::new("headings");
    let body = |y| ("Plain words that make up most of the text on this page, line after line.", 11.0, 72.0, y, false);
    let top = |text| (text, 20.0, 72.0, 720.0, true);
    let sub = |text, y| (text, 14.0, 72.0, y, true);
    typed(&d.dir.join("book.pdf"), &[
        &[top("One"), body(690.0), body(676.0), sub("First part", 640.0), body(620.0), body(606.0)],
        &[body(700.0), sub("Second part", 640.0), body(620.0)],
        &[top("Two"), body(690.0), body(676.0)],
    ]);
    let doc = d.open("book.pdf");
    assert_eq!(d.call("outline.from_headings", json!({ "doc": doc })), 4);
    let items = d.call("outline.get", json!({ "doc": doc }));
    let titles = |i: &Value| i.as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!((titles(&items), titles(&items[0]["children"])), (vec!["One".into(), "Two".into()], vec!["First part".into(), "Second part".into()]));
    let y = items[0]["children"][1]["y"].as_f64().unwrap();
    assert!(items[0]["children"][1]["page"] == 1 && (640.0..665.0).contains(&y), "{y}");

    assert_eq!(d.call("outline.contents", json!({ "doc": doc, "title": "Contents", "levels": 2 })), 1);
    let text = d.text(doc, 0);
    assert!(text.contains("Contents") && text.contains("Second part"), "{text}");
    let links = d.call("link.list", json!({ "doc": doc, "page": 0 }));
    let pages: Vec<u64> = links.as_array().unwrap().iter().map(|l| l["target"]["page"].as_u64().unwrap()).collect();
    assert_eq!(pages, [1, 1, 2, 3], "the pages have moved back by one");
    assert_eq!(d.call("outline.get", json!({ "doc": doc }))[1]["page"], 3);
    d.call("doc.undo", json!({ "doc": doc }));
    assert_eq!(d.call("outline.contents", json!({ "doc": doc, "levels": 1, "at": 3 })), 1);
    let links = d.call("link.list", json!({ "doc": doc, "page": 3 }));
    assert_eq!(links.as_array().unwrap().iter().map(|l| l["target"]["page"].clone()).collect::<Vec<_>>(), [0, 2]);

    let many: Vec<(String, f64)> = (0..60).map(|n| (format!("Chapter number {n}"), 780.0 - n as f64 * 11.0)).collect();
    let lines: Vec<_> = many.iter().map(|(t, y)| (t.as_str(), 8.0, 72.0, *y, false)).collect();
    typed(&d.dir.join("plain.pdf"), &[&lines]);
    let plain = d.open("plain.pdf");
    assert!(d.try_call("outline.contents", json!({ "doc": plain, "levels": 2 })).is_err(), "no headings and no bookmarks");
    let items: Vec<Value> = many.iter().map(|(t, _)| json!({ "title": t, "page": 0, "children": [] })).collect();
    d.call("outline.set", json!({ "doc": plain, "items": items }));
    assert_eq!(d.call("outline.contents", json!({ "doc": plain, "title": "Contents", "levels": 2 })), 2);
    assert!(d.text(plain, 1).contains("Chapter number 59"));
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
            for page in atlas_engine::structure::pages(pdf) {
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
