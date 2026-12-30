use app_engine::{adopt, App, Paths, Reply};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

static LOCKDOWN_IS_SHARED: Mutex<()> = Mutex::new(());

struct Home {
    dir: PathBuf,
    _alone: MutexGuard<'static, ()>,
}
impl Home {
    fn new(name: &str) -> Home {
        let alone = LOCKDOWN_IS_SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("new")).unwrap();
        Home { dir, _alone: alone }
    }
    fn at(&self, f: &str) -> PathBuf {
        self.dir.join(f)
    }
    fn write(&self, f: &str, text: impl AsRef<[u8]>) {
        std::fs::create_dir_all(self.at(f).parent().unwrap()).unwrap();
        std::fs::write(self.at(f), text).unwrap();
    }
    fn json(&self, f: &str) -> Value {
        serde_json::from_slice(&std::fs::read(self.at(f)).unwrap()).unwrap()
    }
    fn start(&self, folder: &str) -> Arc<App> {
        let sub = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium");
        let library = vendor.join(sub).join(apollo_engine::library_name());
        let copies = Path::new(env!("CARGO_TARGET_TMPDIR")).join("engine");
        App::new(Paths { library, copies, folder: self.at(folder), fonts: vendor.join("../../apps/desktop/src-tauri/fonts") }, Box::new(|_, _| {})).unwrap()
    }
    fn old(&self, folder: &str) {
        self.write(&format!("{folder}/settings.json"), json!({ "theme": "dark", "history": false, "history_side": "left", "comments": "all", "lockdown": true, "signatures": ["s"] }).to_string());
        self.write(&format!("{folder}/recent.json"), json!([{ "path": "a.pdf", "name": "a.pdf", "page": 3, "opened": 5 }]).to_string());
        self.write(&format!("{folder}/identities.json"), json!([{ "id": "k" }]).to_string());
        self.write(&format!("{folder}/printer-settings.json"), json!({ "Laser": "00ff" }).to_string());
        self.write(&format!("{folder}/recovery/1-2-3.pdf"), "unsaved");
        self.write(&format!("{folder}/recovery/1-2-3.json"), json!({ "id": "1-2-3", "name": "a.pdf", "path": null, "time": 1 }).to_string());
    }
    fn arrived(&self, folder: &str) {
        let s = self.json(&format!("{folder}/settings.json"));
        assert_eq!((&s["appearance"]["theme"], &s["history"]["history"], &s["commenting"]["comments"]), (&json!("dark"), &json!(false), &json!("all")));
        assert_eq!((&s["history"]["history_side"], s.get("other")), (&json!("left"), None));
        assert_eq!((&s["files"]["recent"][0]["page"], &s["signing"]["certificates"][0]["id"]), (&json!(3), &json!("k")));
        assert_eq!((&s["printing"]["printers"]["Laser"], &s["signing"]["signatures"][0]), (&json!("00ff"), &json!("s")));
        assert_eq!(std::fs::read(self.at(&format!("{folder}/data/recovery/1-2-3.pdf"))).unwrap(), b"unsaved");
        let app = self.start(folder);
        assert_eq!(call(&app, "settings.get", json!({}))["lockdown"], json!(true));
        assert_eq!(call(&app, "recent.list", json!({}))[0]["name"], json!("a.pdf"));
        assert_eq!(call(&app, "recovery.list", json!({}))[0]["id"], json!("1-2-3"));
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        core_engine::net::set_lockdown(false);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn call(app: &Arc<App>, command: &str, args: Value) -> Value {
    match app.dispatch(command, args).unwrap() {
        Reply::Json(v) => v,
        Reply::Binary(_) => Value::Null,
    }
}

#[test]
fn everything_lives_in_one_sorted_file() {
    let h = Home::new("one");
    let app = h.start("new");
    call(&app, "settings.set", json!({ "theme": "dark", "units": "in", "from_the_future": 1 }));
    call(&app, "recent.update", json!({ "path": "a.pdf" }));
    let text = std::fs::read_to_string(h.at("new/settings.json")).unwrap();
    let order: Vec<_> = ["\"appearance\"", "\"measuring\"", "\"files\"", "\"other\""].map(|s| text.find(s).unwrap()).into();
    assert!(order.is_sorted() && text.ends_with("}\n"));
    assert!(call(&app, "settings.get", json!({})).get("recent").is_none());
    let again = h.start("new");
    let s = call(&again, "settings.get", json!({}));
    assert_eq!((&s["theme"], &s["units"], &s["from_the_future"]), (&json!("dark"), &json!("in"), &json!(1)));
    assert_eq!(std::fs::read_dir(h.at("new")).unwrap().count(), 1, "nothing else is written");
}

#[test]
fn earlier_settings_and_unsaved_work_move_in() {
    let h = Home::new("move");
    h.old("old");
    adopt(&h.at("new"), &h.at("old")).unwrap();
    assert!(!h.at("old").exists());
    adopt(&h.at("new"), &h.at("old")).unwrap();
    h.arrived("new");
}

#[test]
fn earlier_settings_are_sorted_where_they_are_when_the_program_folder_is_read_only() {
    let h = Home::new("stay");
    h.old("old");
    adopt(&h.at("old"), &h.at("old")).unwrap();
    assert!(!h.at("old/recent.json").exists() && !h.at("old/recovery").exists());
    h.arrived("old");
}

#[test]
fn newer_settings_win_and_what_nobody_knows_stays() {
    let h = Home::new("newer");
    h.old("old");
    h.write("old/mine.txt", "x");
    h.write("new/settings.json", json!({ "appearance": { "theme": "light" } }).to_string());
    adopt(&h.at("new"), &h.at("old")).unwrap();
    assert_eq!(h.json("new/settings.json")["appearance"]["theme"], json!("light"));
    assert!(h.at("old/mine.txt").exists() && h.at("new/data/recovery/1-2-3.pdf").exists());
}

#[test]
fn a_typing_mistake_is_kept_and_does_not_end_lockdown() {
    let h = Home::new("typo");
    h.write("new/settings.json", "{ \"internet\": { \"lockdown\": true, } }");
    let app = h.start("new");
    assert_eq!(call(&app, "settings.get", json!({})), json!({ "lockdown": true }));
    assert!(h.at("new/settings.unreadable.json").exists());
    h.write("new/settings.json", b"\xef\xbb\xbf{ \"appearance\": { \"theme\": \"dark\" } }");
    assert_eq!(call(&h.start("new"), "settings.get", json!({})), json!({ "theme": "dark" }));
}
