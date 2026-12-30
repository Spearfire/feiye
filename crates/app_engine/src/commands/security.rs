use super::document::{file_name, Doc};
use crate::session::State;
use crate::settings::CERTIFICATES;
use crate::{write_atomic, App, Origin, Permission, Registry, Session};
use serde::Deserialize;
use serde_json::json;
use core_engine::{Color, Error, Rect, Result};
use atlas_engine::lopdf::Document;
use atlas_engine::{SaveStyle, WorkingDoc};
use lethe_engine::{sanitize, Effect};
use apollo_engine::{RenderDoc, SearchHit, SearchQuery};
use siren_engine::{Kind, Props};
use cerberus_engine::identity::{self, FileIdentity, Identity, NewIdentity, Signer, Source};
use cerberus_engine::people::{self, Locked};
use cerberus_engine::{protect, trust, Appearance, Options};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Deserialize)]
struct Protect {
    doc: u32,
    #[serde(flatten)]
    request: protect::Request,
}
#[derive(Deserialize)]
struct Lock {
    doc: u32,
    /// Certificates, as `sign.identities` and `sign.read_people` give them.
    #[serde(default)]
    owners: Vec<String>,
    #[serde(default)]
    others: Vec<String>,
    permissions: protect::Permissions,
}
#[derive(Deserialize)]
struct Files {
    paths: Vec<PathBuf>,
}
#[derive(Deserialize)]
struct Share {
    identity: String,
    path: PathBuf,
}
#[derive(Deserialize)]
struct CreateIdentity {
    #[serde(flatten)]
    new: NewIdentity,
    path: PathBuf,
    password: String,
}
#[derive(Deserialize)]
struct AddIdentity {
    path: PathBuf,
    #[serde(default)]
    password: String,
}
#[derive(Deserialize)]
struct Sign {
    doc: u32,
    identity: String,
    password: Option<String>,
    path: PathBuf,
    page: Option<usize>,
    rect: Option<Rect>,
    field: Option<String>,
    reason: Option<String>,
    location: Option<String>,
    certify: Option<u8>,
    timestamp_url: Option<String>,
    lock: Option<bool>,
    appearance: Option<Appearance>,
}
#[derive(Deserialize)]
struct Stamp {
    doc: u32,
    path: PathBuf,
    url: String,
}
#[derive(Deserialize)]
struct Field {
    doc: u32,
    field: String,
}
#[derive(Deserialize)]
struct Apply {
    doc: u32,
    color: Option<String>,
}
#[derive(Deserialize)]
struct Cover {
    doc: u32,
    page: usize,
    rect: Rect,
    effect: Effect,
    strength: Option<u8>,
}
#[derive(Deserialize)]
struct Wanted {
    #[serde(default)]
    patterns: Vec<String>,
    custom: Option<Vec<String>>,
    #[serde(default)]
    match_case: bool,
    #[serde(default)]
    whole_word: bool,
    #[serde(default)]
    regex: bool,
}
impl Wanted {
    fn find(self, view: &RenderDoc, pages: std::ops::Range<usize>, limit: usize) -> Result<Vec<SearchHit>> {
        let (match_case, whole_word, regex) = (self.match_case, self.whole_word, self.regex);
        let own: Vec<_> = self.custom.into_iter().flatten().map(|text| SearchQuery { text, match_case, whole_word, regex }).collect();
        lethe_engine::find(view, &self.patterns, &own, pages, limit)
    }
}
#[derive(Deserialize)]
struct Find {
    doc: u32,
    #[serde(flatten)]
    wanted: Wanted,
    from: Option<usize>,
    to: Option<usize>,
}
#[derive(Deserialize)]
struct Matches {
    doc: u32,
    #[serde(flatten)]
    wanted: Wanted,
    #[serde(default)]
    look: Props,
}
#[derive(Deserialize)]
struct Sanitize {
    doc: u32,
    items: Vec<String>,
}

const MAX_HITS: usize = 10_000;

pub fn register(r: &mut Registry) {
    r.json("security.get", |app, a: Doc| app.session(a.doc)?.work(|w| Ok(protect::report(w))));
    r.json("security.set", |app, a: Protect| {
        app.session(a.doc)?.with_work(Permission::Owner, |w| protect::set(w, a.request))
    });
    r.json("security.lock", |app, a: Lock| {
        let read = |l: &[String]| l.iter().map(|c| identity::from_text(c)).collect::<Result<Vec<_>>>();
        let (owners, others) = (read(&a.owners)?, read(&a.others)?);
        app.session(a.doc)?.with_work(Permission::Owner, |w| people::lock(w, &owners, &others, a.permissions))
    });
    r.json("security.remove", |app, a: Doc| app.session(a.doc)?.with_work(Permission::Owner, protect::remove));

    r.json("sign.identities", |app, _: serde_json::Value| Ok(identities(app)));
    r.json("sign.people", |_, _: serde_json::Value| {
        #[cfg(windows)]
        return Ok(cerberus_engine::windows::contacts().into_iter().map(Identity::refresh).collect::<Vec<_>>());
        #[cfg(not(windows))]
        Ok(Vec::<Identity>::new())
    });
    r.json("sign.read_people", |_, a: Files| {
        let mut out = vec![];
        for p in &a.paths {
            let found = std::fs::read(p).map_err(Error::from).and_then(|b| identity::read_certificates(&b));
            out.extend(found.map_err(|e| Error::Invalid(format!("{}: {e}", file_name(p))))?);
        }
        Ok(out)
    });
    r.json("sign.share", |app, a: Share| {
        let one = identities(app).into_iter().find(|i| i.id == a.identity).and_then(|i| i.certificate());
        let der = one.and_then(|c| identity::to_der(&c)).ok_or_else(|| Error::NotFound("Add this certificate again first.".into()))?;
        write_atomic(&a.path, &der)
    });
    r.json("sign.create_identity", |app, a: CreateIdentity| {
        write_atomic(&a.path, &identity::create(&a.new, &a.password)?)?;
        remember(app, &a.path, &a.password)
    });
    r.json("sign.add_identity", |app, a: AddIdentity| remember(app, &a.path, &a.password));
    r.json("sign.apply", sign);
    r.json("sign.timestamp", |app, a: Stamp| {
        let s = app.session(a.doc)?;
        s.require(Permission::Modify)?;
        store_signed(app, &s, a.path, |w| cerberus_engine::timestamp_document(w, &a.url))
    });
    r.json("sign.preserve", |app, a: Stamp| {
        let s = app.session(a.doc)?;
        s.require(Permission::Modify)?;
        store_signed(app, &s, a.path, |w| cerberus_engine::preserve(w, &a.url, trust::system().as_ref()))
    });
    r.json("sign.list", |app, a: Doc| {
        let (bytes, password) = app.session(a.doc)?.work(|w| match w.security().map(|s| s.password.clone()) {
            Some(password) => Ok((Arc::new(protect::seal(w, SaveStyle::Incremental)?), Some(password))),
            None => Ok((w.bytes(), None)),
        })?;
        cerberus_engine::list(&bytes, password.as_deref(), trust::system().as_ref())
    });
    r.json("sign.clear", |app, a: Field| {
        app.session(a.doc)?.edit(Permission::Modify, &format!("Clear Signature {}", a.field), |tx| cerberus_engine::clear(tx, &a.field))
    });

    r.json("redact.apply", |app, a: Apply| {
        let color = Color::parse(a.color.as_deref().unwrap_or("#000000"))?;
        app.session(a.doc)?.with_work(Permission::Modify, |w| lethe_engine::apply(w, &app.engine, color))
    });
    r.json("redact.effect", |app, a: Cover| {
        let strength = a.strength.unwrap_or(50);
        app.session(a.doc)?
            .with_work(Permission::Modify, |w| lethe_engine::effect(w, &app.engine, a.page, a.rect, a.effect, strength))
    });
    r.json("redact.patterns", |_, _: serde_json::Value| Ok(lethe_engine::patterns()));
    r.json("redact.find", |app, a: Find| {
        let view = app.session(a.doc)?.view();
        let pages = a.from.unwrap_or(0)..a.to.unwrap_or(usize::MAX).min(view.page_count());
        a.wanted.find(&view, pages, MAX_HITS)
    });
    r.json("redact.matches", redact_matches);
    r.json("sanitize.inspect", |app, a: Doc| app.session(a.doc)?.work(|w| sanitize::inspect(w, &app.engine)));
    r.json("sanitize.apply", clean);

}

fn redact_matches(app: &Arc<App>, a: Matches) -> Result<serde_json::Value> {
    let s = app.session(a.doc)?;
    s.require(Permission::Modify)?;
    let view = s.view();
    let hits = a.wanted.find(&view, 0..view.page_count(), usize::MAX)?;
    let wordless = (0..view.page_count()).filter(|p| super::folder::wordless(&view, *p)).count();
    let marks: Vec<Props> = hits
        .iter()
        .filter(|h| !h.rects.is_empty())
        .map(|h| Props { page: Some(h.page), kind: Some(Kind::Redact), quads: Some(h.rects.iter().map(Rect::quad).collect()), ..a.look.clone() })
        .collect();
    if marks.is_empty() {
        return Ok(json!({ "matches": 0, "wordless": wordless }));
    }
    let matches = marks.len();
    s.with_work(Permission::Modify, |w| {
        w.edit("Mark for Redaction", |tx| siren_engine::add(tx, marks))?;
        lethe_engine::apply(w, &app.engine, Color::BLACK)
    })?;
    Ok(json!({ "matches": matches, "wordless": wordless }))
}

fn known(app: &App) -> Vec<Identity> {
    app.store.get::<Vec<Identity>>(CERTIFICATES).into_iter().map(Identity::refresh).collect()
}

fn identities(app: &App) -> Vec<Identity> {
    let mut list = known(app);
    #[cfg(windows)]
    match cerberus_engine::windows::identities() {
        Ok(system) => list.extend(system),
        Err(e) => log::warn!("{e}"),
    }
    list.sort_by_key(|i| (i.expired, i.name.to_lowercase()));
    list
}

fn remember(app: &App, path: &Path, password: &str) -> Result<Identity> {
    let new = FileIdentity::load(path, password)?.identity(path);
    let mut list = known(app);
    list.retain(|i| i.id != new.id);
    list.push(new.clone());
    app.store.put(CERTIFICATES, &list)?;
    Ok(new)
}

fn signer(app: &App, id: &str, password: Option<&str>) -> Result<Box<dyn Signer>> {
    let found = identities(app)
        .into_iter()
        .find(|i| i.id == id)
        .ok_or_else(|| Error::NotFound("That digital ID is no longer available. Add it again.".into()))?;
    match (found.source, found.path) {
        (Source::File, Some(path)) => {
            let file = FileIdentity::load(&path, password.unwrap_or_default())?;
            if file.identity(&path).id != id {
                return Err(Error::Signature("The file now contains a different digital ID. Add it again.".into()));
            }
            Ok(Box::new(file))
        }
        #[cfg(windows)]
        (Source::Windows, _) => Ok(Box::new(cerberus_engine::windows::SystemIdentity::find(id)?)),
        _ => Err(Error::Unsupported("This digital ID cannot be used on this computer.".into())),
    }
}

/// What opens these bytes: the password as it was given, or the key that a certificate on this PC unlocks.
pub(super) fn unlock(app: &App, bytes: &[u8], password: Option<&str>) -> Result<Option<String>> {
    let Some(locked) = Locked::read(bytes)? else { return Ok(password.map(Into::into)) };
    let fits = |i: &Identity| i.certificate().is_some_and(|c| locked.opens_for(&c));
    let mine: Vec<Identity> = identities(app).into_iter().filter(fits).collect();
    let mut trouble = Error::Unsupported("This document is locked to certain people, and no certificate on this PC opens it.".into());
    for i in mine.iter().filter(|i| i.source == Source::Windows) {
        match signer(app, &i.id, None).and_then(|s| locked.unlock(s.as_ref())) {
            Ok(key) => return Ok(Some(key)),
            Err(e) => trouble = Error::Unsupported(e.to_string()),
        }
    }
    let Some(i) = mine.iter().find(|i| i.source == Source::File) else { return Err(trouble) };
    let password = password.ok_or_else(|| Error::CertificatePassword(i.name.clone()))?;
    locked.unlock(signer(app, &i.id, Some(password))?.as_ref()).map(Some)
}

fn sign(app: &Arc<App>, a: Sign) -> Result<State> {
    let s: Arc<Session> = app.session(a.doc)?;
    s.require(if a.field.is_some() { Permission::FillForms } else { Permission::Modify })?;
    let signer = signer(app, &a.identity, a.password.as_deref())?;
    let options = Options {
        page: a.page.unwrap_or(0),
        rect: a.rect,
        field: a.field,
        reason: a.reason,
        location: a.location,
        certify: a.certify,
        timestamp_url: a.timestamp_url.filter(|u| !u.trim().is_empty()),
        lock: a.lock.unwrap_or(false),
        appearance: a.appearance.unwrap_or_default(),
    };
    store_signed(app, &s, a.path, |w| cerberus_engine::sign(w, signer.as_ref(), &options))
}

fn store_signed(
    app: &App,
    s: &Session,
    path: PathBuf,
    make: impl FnOnce(&mut WorkingDoc) -> Result<Vec<u8>>,
) -> Result<State> {
    let origin = Origin { name: file_name(&path), path: Some(path.clone()) };
    s.adopt(origin, |w| {
        let bytes = make(w)?;
        write_atomic(&path, &bytes)?;
        Ok(bytes)
    })?;
    super::recovery::forget(app, s.id);
    Ok(s.state())
}

fn clean(app: &Arc<App>, a: Sanitize) -> Result<serde_json::Value> {
    let removed = app.session(a.doc)?.with_work(Permission::Modify, |w| {
        let drawn = if a.items.iter().any(|i| i == "form_data") { flattened(w) } else { None };
        sanitize::apply(w, &app.engine, &a.items, |doc| {
            Ok(drawn.map_or(0, |(new, count)| {
                *doc = new;
                count
            }))
        })
    })?;
    Ok(json!({ "removed": removed }))
}

fn flattened(w: &WorkingDoc) -> Option<(Document, usize)> {
    let mut scratch = WorkingDoc::open(w.bytes().to_vec(), None).ok()?;
    let count = scratch.edit("Flatten Form", |tx| sphinx_engine::flatten(tx, None)).ok()?;
    Some((scratch.doc().ok()?.clone(), count))
}

#[cfg(test)]
mod tests {
    use crate::{App, Paths, Reply};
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
            let dir = std::env::temp_dir().join(format!("cerberus_engine-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let sub = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
            let library = root.join("vendor/pdfium").join(sub).join(apollo_engine::library_name());
            let app = App::new(Paths { library, copies: std::env::current_exe().unwrap().with_file_name("engine"), folder: dir.clone(), fonts: root.join("apps/desktop/src-tauri/fonts") }, Box::new(|_, _| {})).unwrap();
            for f in ["form.pdf", "secret.pdf"] {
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
        fn read(&self, f: &str) -> Vec<u8> {
            std::fs::read(self.dir.join(f)).unwrap()
        }
    }
    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    fn holds(bytes: &[u8], what: &str) -> bool {
        bytes.windows(what.len()).any(|w| w == what.as_bytes())
    }

    #[test]
    fn protect_sign_and_reopen() {
        let d = Desk::new("sign");
        let all = json!({ "print": "high", "change": "fill", "copy": false, "accessibility": true });
        let doc = d.call("doc.open", json!({ "path": d.path("form.pdf") }))["id"].clone();
        d.call("security.set", json!({ "doc": doc, "open_password": "in", "owner_password": "own", "permissions": all }));
        let g = d.call("security.get", json!({ "doc": doc }));
        assert_eq!((&g["pending"], &g["algorithm"]), (&json!(true), &json!("aes256")));
        d.call("doc.save", json!({ "doc": doc, "path": d.path("locked.pdf") }));
        assert!(holds(&d.read("locked.pdf"), "/Encrypt") && !holds(&d.read("locked.pdf"), "Registration"));
        d.call("doc.close", json!({ "doc": doc }));

        assert_eq!(d.try_call("doc.open", json!({ "path": d.path("locked.pdf") })).unwrap_err().code(), "password_required");
        let guest = d.call("doc.open", json!({ "path": d.path("locked.pdf"), "password": "in" }))["id"].clone();
        for (name, args) in [
            ("security.remove", json!({ "doc": guest })),
            ("redact.effect", json!({ "doc": guest, "page": 0, "rect": [0, 0, 50, 50], "effect": "blackout" })),
            ("sanitize.apply", json!({ "doc": guest, "items": ["metadata"] })),
        ] {
            assert_eq!(d.try_call(name, args).unwrap_err().code(), "not_permitted", "{name}");
        }
        d.call("doc.close", json!({ "doc": guest }));

        let doc = d.call("doc.open", json!({ "path": d.path("locked.pdf"), "password": "own" }))["id"].clone();
        let id = d.call("sign.create_identity", json!({ "name": "Kari", "path": d.path("kari.p12"), "password": "secret1", "bits": 256 }));
        assert_eq!(id["source"], "file");
        assert!(!holds(&d.read("settings.json"), "secret1"));
        assert_eq!(d.call("sign.identities", json!({})).as_array().unwrap().iter().filter(|i| i["id"] == id["id"]).count(), 1);
        let mut args = json!({ "doc": doc, "identity": id["id"], "password": "wrong", "path": d.path("signed.pdf"),
            "page": 0, "rect": [300, 40, 500, 100], "reason": "Test", "certify": 2, "appearance": { "show_dn": true } });
        assert!(d.try_call("sign.apply", args.clone()).is_err() && !d.dir.join("signed.pdf").exists());
        args["password"] = json!("secret1");
        args["timestamp_url"] = json!("http://127.0.0.1:9/");
        assert!(d.try_call("sign.apply", args.clone()).is_err() && !d.dir.join("signed.pdf").exists());
        args.as_object_mut().unwrap().remove("timestamp_url");
        let before = d.call("doc.state", json!({ "doc": doc }))["revision"].as_u64().unwrap();
        let state = d.call("sign.apply", args);
        assert_eq!((&state["id"], &state["name"], &state["dirty"]), (&doc, &json!("signed.pdf"), &json!(false)));
        assert!(state["revision"].as_u64().unwrap() > before, "cached pages must not be reused");
        let s = d.call("sign.list", json!({ "doc": doc }));
        assert_eq!((&s[0]["status"], &s[0]["trust"], &s[0]["certified"]), (&json!("unknown"), &json!("self_signed"), &json!(2)));
        assert_eq!((&s[0]["covers_whole_file"], &s[0]["time_source"]), (&json!(true), &json!("claimed")));

        let note = json!({ "doc": doc, "annots": [{ "page": 0, "kind": "square", "rect": [10, 10, 60, 60] }] });
        assert_eq!(d.try_call("annot.add", note).unwrap_err().code(), "not_permitted");
        d.call("form.set", json!({ "doc": doc, "name": "name", "value": "Later" }));
        d.call("doc.save", json!({ "doc": doc }));
        let s = d.call("sign.list", json!({ "doc": doc }));
        assert_eq!((&s[0]["status"], s[0]["changes"].as_array().unwrap().len()), (&json!("unknown"), 1), "{s}");
        d.call("sign.clear", json!({ "doc": doc, "field": s[0]["field"] }));
        assert_eq!(d.call("sign.list", json!({ "doc": doc })), json!([]));
        d.call("security.remove", json!({ "doc": doc }));
        assert!(d.call("doc.state", json!({ "doc": doc }))["security"].is_null());
        d.call("doc.save", json!({ "doc": doc, "path": d.path("open.pdf") }));
        assert!(!holds(&d.read("open.pdf"), "/Encrypt"));
    }

    #[test]
    fn find_redact_and_sanitize_a_protected_file() {
        let d = Desk::new("redact");
        let doc = d.call("doc.open", json!({ "path": d.path("secret.pdf") }))["id"].clone();
        let all = json!({ "print": "high", "change": "any", "copy": true, "accessibility": true });
        d.call("security.set", json!({ "doc": doc, "open_password": "in", "owner_password": "own", "permissions": all, "algorithm": "aes128" }));
        d.call("doc.save", json!({ "doc": doc }));
        assert!(d.call("redact.patterns", json!({})).as_array().unwrap().len() >= 9);
        assert!(d.try_call("redact.apply", json!({ "doc": doc })).is_err(), "nothing marked");
        let exact = json!({ "doc": doc, "patterns": [], "custom": ["secretname"], "match_case": true });
        assert_eq!(d.call("redact.find", exact), json!([]));
        let hits = d.call("redact.find", json!({ "doc": doc, "patterns": [], "custom": ["secretname"] }));
        let r = &hits[0]["rects"][0];
        d.call("annot.add", json!({ "doc": doc, "annots": [{ "page": hits[0]["page"], "kind": "redact", "rect": r }] }));
        assert_eq!(d.call("redact.apply", json!({ "doc": doc })), json!({ "regions": 1, "pages": 1 }));
        assert_eq!(d.call("redact.find", json!({ "doc": doc, "patterns": [], "custom": ["SECRETNAME"] })), json!([]));
        let found = d.call("sanitize.inspect", json!({ "doc": doc }));
        assert!(found[0]["id"].is_string() && found[0]["count"].is_u64() && found[0]["detail"].is_string());
        assert!(d.call("sanitize.apply", json!({ "doc": doc, "items": ["metadata"] }))["removed"].as_u64().unwrap() > 0);
        d.call("doc.save", json!({ "doc": doc }));
        d.call("doc.close", json!({ "doc": doc }));
        assert_eq!(d.read("secret.pdf").windows(9).filter(|w| w == b"startxref").count(), 1);
        for password in ["in", "own"] {
            let doc = d.call("doc.open", json!({ "path": d.path("secret.pdf"), "password": password }))["id"].clone();
            let text = apollo_engine::PageText::string(&d.app.session(doc.as_u64().unwrap() as u32).unwrap().view().text(0).unwrap());
            assert!(!text.contains("SECRETNAME") && text.contains("Public line"), "{text}");
            d.call("doc.close", json!({ "doc": doc }));
        }
    }

    #[test]
    fn protection_never_disappears_quietly() {
        let d = Desk::new("keep");
        let limits = |print: &str| json!({ "print": print, "change": "any", "copy": true, "accessibility": true });
        let doc = d.call("doc.open", json!({ "path": d.path("form.pdf") }))["id"].clone();
        d.call("security.set", json!({ "doc": doc, "open_password": "in", "owner_password": "own", "permissions": limits("high") }));
        d.call("doc.save", json!({ "doc": doc, "path": d.path("a.pdf") }));
        let mut args = json!({ "doc": doc, "owner_password": "own", "permissions": limits("none") });
        assert!(d.try_call("security.set", args.clone()).is_err());
        args["open_password"] = json!("");
        d.call("security.set", args);
        d.call("doc.save", json!({ "doc": doc }));
        d.call("security.remove", json!({ "doc": doc }));
        assert_eq!(d.call("doc.state", json!({ "doc": doc }))["dirty"], json!(true));
        d.call("doc.save", json!({ "doc": doc }));
        assert!(!holds(&d.read("a.pdf"), "/Encrypt"));
    }

    #[test]
    fn exported_pages_leave_the_others_behind() {
        let d = Desk::new("subset");
        let doc = d.call("doc.new", json!({ "width": 300, "height": 300, "pages": 2 }))["id"].clone();
        for (page, name) in [(0, "FirstField"), (1, "SecondField")] {
            d.call("form.create", json!({ "doc": doc, "fields": [{ "kind": "text", "page": page, "rect": [20, 20, 200, 40], "name": name }] }));
            d.call("form.set", json!({ "doc": doc, "name": name, "value": format!("{name}Answer") }));
        }
        std::fs::write(d.dir.join("note.txt"), "x").unwrap();
        d.call("attach.add", json!({ "doc": doc, "path": d.path("note.txt") }));
        d.call("export.pdf", json!({ "doc": doc, "path": d.path("two.pdf"), "pages": [1], "version": "1.4" }));
        let bytes = d.read("two.pdf");
        assert_eq!((&bytes[..8], holds(&bytes, "/ObjStm")), (&b"%PDF-1.4"[..], false));
        let part = d.call("doc.open", json!({ "path": d.path("two.pdf") }))["id"].clone();
        let fields = d.call("form.list", json!({ "doc": part }));
        assert_eq!((fields.as_array().unwrap().len(), &fields[0]["value"]), (1, &json!("SecondFieldAnswer")));
        assert_eq!(d.call("attach.list", json!({ "doc": part })), json!([]));
        d.call("export.file", json!({ "doc": doc, "path": d.path("t.txt"), "format": "txt" }));
        assert!(holds(&d.read("t.txt"), "SecondFieldAnswer"));
    }

    #[test]
    fn recovered_work_does_not_hide_later_changes_to_the_file() {
        let d = Desk::new("stale");
        let doc = d.call("doc.open", json!({ "path": d.path("form.pdf") }))["id"].clone();
        d.call("annot.add", json!({ "doc": doc, "annots": [{ "page": 0, "kind": "square", "rect": [10, 10, 60, 60] }] }));
        d.call("recovery.write", json!({ "doc": doc }));
        for f in std::fs::read_dir(d.dir.join("data/recovery")).unwrap().map(|f| f.unwrap().path()) {
            let to = d.dir.join("data/recovery/0-1").with_extension(f.extension().unwrap());
            let mut bytes = std::fs::read(&f).unwrap();
            if to.extension().unwrap() == "json" {
                let mut note: Value = serde_json::from_slice(&bytes).unwrap();
                note["id"] = json!("0-1");
                bytes = note.to_string().into_bytes();
            }
            std::fs::write(to, bytes).unwrap();
        }
        d.call("doc.close", json!({ "doc": doc }));
        std::fs::write(d.path("form.pdf"), d.read("secret.pdf")).unwrap();
        let back = d.call("recovery.open", json!({ "id": "0-1" }))["id"].clone();
        assert!(matches!(d.try_call("doc.save", json!({ "doc": back })), Err(core_engine::Error::Changed(_))));
        d.call("doc.save", json!({ "doc": back, "force": true }));
    }

    #[test]
    fn copies_never_replace_an_open_document() {
        let d = Desk::new("replace");
        let doc = d.call("doc.open", json!({ "path": d.path("form.pdf") }))["id"].clone();
        let before = d.read("form.pdf");
        for (name, more) in [("export.pdf", json!({})), ("export.file", json!({ "format": "txt" })), ("page.extract", json!({ "pages": [0] }))] {
            let mut args = json!({ "doc": doc, "path": d.path("form.pdf") });
            args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            assert!(d.try_call(name, args).unwrap_err().to_string().contains("open"), "{name}");
        }
        assert_eq!(d.read("form.pdf"), before);
    }

    #[test]
    fn answers_nobody_has_drawn_yet_stay_when_the_form_goes() {
        let d = Desk::new("answers");
        let mut w = atlas_engine::WorkingDoc::open(d.read("form.pdf"), None).unwrap();
        w.edit("Undrawn", |tx| {
            use atlas_engine::{structure as st, text};
            let id = *tx.objects.iter().find(|(_, o)| o.as_dict().is_ok_and(|f| f.has(b"T") && f.has(b"Rect") && st::name(tx, f, "FT").as_deref() == Some("Tx"))).unwrap().0;
            let f = tx.dict_mut(id)?;
            f.set("V", text::string("Undrawn answer"));
            f.remove(b"AP");
            Ok(())
        })
        .unwrap();
        std::fs::write(d.path("form.pdf"), &*w.bytes()).unwrap();
        let doc = d.call("doc.open", json!({ "path": d.path("form.pdf") }))["id"].clone();
        d.call("sanitize.apply", json!({ "doc": doc, "items": ["form_data"] }));
        d.call("export.file", json!({ "doc": doc, "path": d.path("t.txt"), "format": "txt" }));
        assert!(holds(&d.read("t.txt"), "Undrawn answer"));
        assert!(d.call("form.list", json!({ "doc": doc })).as_array().unwrap().is_empty());
    }

    #[test]
    fn unsaved_work_survives_and_can_be_merged() {
        let d = Desk::new("recover");
        let doc = d.call("doc.new", json!({ "width": 300, "height": 300, "pages": 1 }))["id"].clone();
        let made = d.call("annot.add", json!({ "doc": doc, "annots": [{ "page": 0, "kind": "square", "rect": [10, 10, 60, 60] }] }));
        let copy = d.call("annot.duplicate", json!({ "doc": doc, "ids": [made[0]["id"]], "page": 0, "dx": 20, "dy": 0 }));
        assert_eq!(copy[0]["rect"][0], json!(30.0));
        d.call("recovery.write", json!({ "doc": doc }));
        let copies = || std::fs::read_dir(d.dir.join("data/recovery")).unwrap().count();
        assert_eq!(copies(), 2);
        let files = std::fs::read_dir(d.dir.join("data/recovery")).unwrap().map(|f| f.unwrap().path()).collect::<Vec<_>>();
        let left = |ext: &str| files.iter().find(|f| f.extension().is_some_and(|e| e == ext)).unwrap();
        let note: Value = serde_json::from_slice(&std::fs::read(left("json")).unwrap()).unwrap();
        std::fs::copy(left("pdf"), d.dir.join("data/recovery/0-1.pdf")).unwrap();
        std::fs::write(d.dir.join("data/recovery/0-1.json"), json!({ "id": "0-1", "name": note["name"], "path": null, "time": 1 }).to_string()).unwrap();
        assert_eq!(d.call("recovery.list", json!({}))[0]["id"], json!("0-1"));
        let back = d.call("recovery.open", json!({ "id": "0-1" }));
        assert_eq!((&back["dirty"], d.call("annot.list", json!({ "doc": back["id"] })).as_array().unwrap().len()), (&json!(true), 2));
        d.call("doc.close", json!({ "doc": back["id"] }));
        let both = d.call("doc.merge", json!({ "files": [{ "doc": doc }, { "path": d.path("form.pdf") }] }));
        assert!(both["page_count"].as_u64().unwrap() > 1);
        assert_eq!(d.call("annot.list", json!({ "doc": both["id"] })).as_array().unwrap().len(), 2);
        assert_eq!(d.call("doc.probe", json!({ "path": d.path("form.pdf") }))["page_count"].as_u64().unwrap() + 1, both["page_count"].as_u64().unwrap());
        d.call("doc.save", json!({ "doc": doc, "path": d.path("done.pdf") }));
        assert_eq!(copies(), 0);
    }
}
