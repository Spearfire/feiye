use app_engine::{App, Paths, Reply};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Desk {
    app: Arc<App>,
    dir: PathBuf,
}
fn start(dir: &Path) -> Arc<App> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sub = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
    let library = root.join("vendor/pdfium").join(sub).join(apollo_engine::library_name());
    let copies = Path::new(env!("CARGO_TARGET_TMPDIR")).join("engine");
    App::new(Paths { library, copies, folder: dir.into(), fonts: root.join("apps/desktop/src-tauri/fonts") }, Box::new(|_, _| {})).unwrap()
}
impl Desk {
    fn new(name: &str) -> Desk {
        let dir = std::env::temp_dir().join(format!("privacy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/report.pdf"), dir.join("report.pdf")).unwrap();
        Desk { app: start(&dir), dir }
    }
    fn call(&self, command: &str, args: Value) -> Value {
        match self.app.dispatch(command, args) {
            Ok(Reply::Json(v)) => v,
            Ok(_) => Value::Null,
            Err(e) => panic!("{command}: {e}"),
        }
    }
    fn open(&self) -> Value {
        self.call("doc.open", json!({ "path": self.dir.join("report.pdf") }))["id"].clone()
    }
    fn copies(&self) -> usize {
        std::fs::read_dir(self.dir.join("data/recovery")).map_or(0, |d| d.count())
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn private_mode_leaves_nothing_behind() {
    let mut d = Desk::new("mode");
    let doc = d.open();
    d.call("page.rotate", json!({ "doc": doc, "pages": [0], "degrees": 90 }));
    assert_eq!(d.call("recovery.write", json!({ "doc": doc })), json!(true));
    assert!(d.copies() > 0 && d.call("recent.list", json!({})).as_array().unwrap().len() == 1);

    d.call("settings.set", json!({ "private": true }));
    let settings = |d: &Desk| std::fs::read_to_string(d.dir.join("settings.json")).unwrap();
    assert_eq!((d.copies(), d.call("recent.list", json!({}))), (0, json!([])));
    assert_eq!(d.call("recovery.write", json!({ "doc": doc })), json!(false));
    d.call("doc.save", json!({ "doc": doc, "path": d.dir.join("other.pdf") }));
    d.call("recent.update", json!({ "path": d.dir.join("other.pdf"), "page": 2 }));
    d.call("doc.close", json!({ "doc": doc }));
    d.open();
    assert!(d.copies() == 0 && !settings(&d).contains(".pdf"), "{}", settings(&d));

    d.app = start(&d.dir);
    d.open();
    assert_eq!(d.call("recent.list", json!({})), json!([]));
    // A typing mistake in the file does not switch it off.
    std::fs::write(d.dir.join("settings.json"), "{ \"privacy\": { \"private\": true, } }").unwrap();
    d.app = start(&d.dir);
    assert_eq!(d.call("settings.get", json!({}))["private"], json!(true));
    d.call("settings.set", json!({ "private": false }));
    d.open();
    assert_eq!(d.call("recent.list", json!({})).as_array().unwrap().len(), 1);
}

#[test]
#[cfg(windows)]
fn files_from_the_internet_stay_marked() {
    use platform_engine::guard::{mark, zone, INTERNET};
    let d = Desk::new("mark");
    for f in ["notes.txt", "tool.exe"] {
        std::fs::write(d.dir.join(f), "x").unwrap();
    }
    let doc = d.open();
    for f in ["notes.txt", "tool.exe"] {
        d.call("attach.add", json!({ "doc": doc, "path": d.dir.join(f) }));
    }
    let list = d.call("attach.list", json!({ "doc": doc }));
    let save = |name: &str| {
        let id = list.as_array().unwrap().iter().find(|a| a["name"] == name).unwrap()["id"].clone();
        let to = d.dir.join(format!("out-{name}"));
        let _ = std::fs::remove_file(&to);
        d.call("attach.save", json!({ "doc": doc, "id": id, "path": to }));
        zone(&to)
    };
    assert_eq!((save("notes.txt"), save("tool.exe")), (None, Some(INTERNET)), "a file made here");
    d.call("doc.save", json!({ "doc": doc }));
    assert_eq!(zone(&d.dir.join("report.pdf")), None);

    mark(&d.dir.join("report.pdf"), INTERNET);
    d.call("doc.save", json!({ "doc": doc, "force": true }));
    assert_eq!(zone(&d.dir.join("report.pdf")), Some(INTERNET), "saving keeps it");
    assert_eq!(save("notes.txt"), Some(INTERNET), "a downloaded file");
    d.call("doc.save", json!({ "doc": doc, "path": d.dir.join("again.pdf") }));
    assert_eq!(zone(&d.dir.join("again.pdf")), Some(INTERNET));
}

#[test]
fn a_link_that_lies_is_found() {
    let d = Desk::new("link");
    let doc = d.open();
    let rect = json!([60, 30, 300, 50]);
    d.call("content.add_text", json!({ "doc": doc, "page": 0, "rect": rect, "text": "www.mybank.com", "size": 12 }));
    let add = |url: &str| d.call("link.add", json!({ "doc": doc, "page": 0, "rect": rect, "target": { "url": url } }));
    let found = || -> Vec<Value> { d.call("hidden.find", json!({ "doc": doc }))["suspects"].as_array().unwrap().iter().filter(|s| s["why"] == "link").cloned().collect() };
    add("https://mybank.com/");
    assert!(found().is_empty());
    add("https://evil.example/");
    let list = found();
    assert_eq!((list.len(), &list[0]["shows"], &list[0]["text"]), (1, &json!("www.mybank.com"), &json!("https://evil.example/")));
    let check = |url: &str| d.call("link.check", json!({ "doc": doc, "page": 0, "rect": rect, "url": url }));
    assert_eq!(check("https://evil.example/"), json!("The page says mybank.com, but this link goes to evil.example."));
    assert_eq!(check("https://mybank.com/"), Value::Null);
}
