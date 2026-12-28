//! Passwords, signatures, redaction and metadata. See docs/COMMANDS.md.

use super::document::{file_name, Doc};
use crate::session::State;
use crate::{write_atomic, App, Origin, Permission, Registry, Session};
use serde::Deserialize;
use serde_json::json;
use feiye_core::{Color, Error, Rect, Result};
use feiye_doc::lopdf::Document;
use feiye_doc::{SaveStyle, WorkingDoc};
use feiye_redact::{sanitize, Effect};
use feiye_render::SearchQuery;
use feiye_security::identity::{self, FileIdentity, Identity, NewIdentity, Signer, Source};
use feiye_security::{protect, trust, Appearance, Options};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Deserialize)]
struct Protect {
    doc: u32,
    #[serde(flatten)]
    request: protect::Request,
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
struct Find {
    doc: u32,
    #[serde(default)]
    patterns: Vec<String>,
    /// Words to find, with the same options as an ordinary search.
    custom: Option<Vec<String>>,
    #[serde(default)]
    match_case: bool,
    #[serde(default)]
    whole_word: bool,
    #[serde(default)]
    regex: bool,
    from: Option<usize>,
    to: Option<usize>,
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
    r.json("security.remove", |app, a: Doc| app.session(a.doc)?.with_work(Permission::Owner, protect::remove));

    r.json("sign.identities", |app, _: serde_json::Value| Ok(identities(app)));
    r.json("sign.create_identity", |app, a: CreateIdentity| {
        write_atomic(&a.path, &identity::create(&a.new, &a.password)?)?;
        remember(app, &a.path, &a.password)
    });
    r.json("sign.add_identity", |app, a: AddIdentity| remember(app, &a.path, &a.password));
    r.json("sign.apply", sign);
    r.json("sign.timestamp", |app, a: Stamp| {
        let s = app.session(a.doc)?;
        s.require(Permission::Modify)?;
        store_signed(app, &s, a.path, |w| feiye_security::timestamp_document(w, &a.url))
    });
    r.json("sign.list", |app, a: Doc| {
        // Signatures cover the file as stored, so check exactly that form.
        let (bytes, password) = app.session(a.doc)?.work(|w| match w.security().map(|s| s.password.clone()) {
            Some(password) => Ok((Arc::new(protect::seal(w, SaveStyle::Incremental)?), Some(password))),
            None => Ok((w.bytes(), None)),
        })?;
        feiye_security::list(&bytes, password.as_deref(), trust::system().as_ref())
    });
    r.json("sign.clear", |app, a: Field| {
        app.session(a.doc)?.edit(Permission::Modify, "Clear Signature", |tx| feiye_security::clear(tx, &a.field))
    });

    r.json("redact.apply", |app, a: Apply| {
        let color = Color::parse(a.color.as_deref().unwrap_or("#000000"))?;
        app.session(a.doc)?.with_work(Permission::Modify, |w| feiye_redact::apply(w, &app.engine, color))
    });
    r.json("redact.effect", |app, a: Cover| {
        let strength = a.strength.unwrap_or(50);
        app.session(a.doc)?
            .with_work(Permission::Modify, |w| feiye_redact::effect(w, &app.engine, a.page, a.rect, a.effect, strength))
    });
    r.json("redact.patterns", |_, _: serde_json::Value| Ok(feiye_redact::patterns()));
    r.json("redact.find", |app, a: Find| {
        let view = app.session(a.doc)?.view();
        let pages = a.from.unwrap_or(0)..a.to.unwrap_or(usize::MAX).min(view.page_count());
        let (match_case, whole_word, regex) = (a.match_case, a.whole_word, a.regex);
        let own: Vec<_> = a.custom.into_iter().flatten().map(|text| SearchQuery { text, match_case, whole_word, regex }).collect();
        feiye_redact::find(&view, &a.patterns, &own, pages, MAX_HITS)
    });
    r.json("sanitize.inspect", |app, a: Doc| app.session(a.doc)?.work(|w| sanitize::inspect(w, &app.engine)));
    r.json("sanitize.apply", clean);

}

/// Remembered identity files. Holds names and paths, never passwords or keys.
const STORE: &str = "identities";

fn known(app: &App) -> Vec<Identity> {
    app.store.get::<Vec<Identity>>(STORE).into_iter().map(Identity::refresh).collect()
}

fn identities(app: &App) -> Vec<Identity> {
    let mut list = known(app);
    #[cfg(windows)]
    match feiye_security::windows::identities() {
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
    app.store.put(STORE, &list)?;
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
        (Source::Windows, _) => Ok(Box::new(feiye_security::windows::SystemIdentity::find(id)?)),
        _ => Err(Error::Unsupported("This digital ID cannot be used on this computer.".into())),
    }
}

fn sign(app: &Arc<App>, a: Sign) -> Result<State> {
    let s: Arc<Session> = app.session(a.doc)?;
    // Restricted files may still allow signing in a field that is already there.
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
    store_signed(app, &s, a.path, |w| feiye_security::sign(w, signer.as_ref(), &options))
}

/// Writes the signed file and carries on with it.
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
        // Answers no program has drawn yet have to be on the page before the form goes.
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

/// The document with its form drawn into the pages. `None` when the form cannot be read that way;
/// its stored appearances are used then.
fn flattened(w: &WorkingDoc) -> Option<(Document, usize)> {
    let mut scratch = WorkingDoc::open(w.bytes().to_vec(), None).ok()?;
    let count = scratch.edit("Flatten Form", |tx| feiye_forms::flatten(tx, None)).ok()?;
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
            let dir = std::env::temp_dir().join(format!("feiye-security-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let sub = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
            let engine = root.join("vendor/pdfium").join(sub).join(feiye_render::library_name());
            let app = App::new(Paths { engine, data: dir.clone() }, Box::new(|_, _| {})).unwrap();
            for f in ["form.pdf", "secret.pdf"] {
                std::fs::copy(root.join("tests/fixtures").join(f), dir.join(f)).unwrap();
            }
            Desk { app, dir }
        }
        fn path(&self, f: &str) -> String {
            self.dir.join(f).display().to_string()
        }
        fn try_call(&self, name: &str, args: Value) -> feiye_core::Result<Value> {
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
        assert!(!holds(&d.read("identities.json"), "secret1"));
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

        // Certified for filling in only: a comment would break it.
        let note = json!({ "doc": doc, "annots": [{ "page": 0, "kind": "square", "rect": [10, 10, 60, 60] }] });
        assert_eq!(d.try_call("annot.add", note).unwrap_err().code(), "not_permitted");
        // Filling a field is allowed afterwards, and survives an ordinary save.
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
            let text = feiye_render::PageText::string(&d.app.session(doc.as_u64().unwrap() as u32).unwrap().view().text(0).unwrap());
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
        // New limits without a word about the password for opening.
        let mut args = json!({ "doc": doc, "owner_password": "own", "permissions": limits("none") });
        assert!(d.try_call("security.set", args.clone()).is_err());
        args["open_password"] = json!("");
        d.call("security.set", args);
        d.call("doc.save", json!({ "doc": doc }));
        // Taking protection off after it was saved in the same session.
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
        for f in std::fs::read_dir(d.dir.join("recovery")).unwrap().map(|f| f.unwrap().path()) {
            let to = d.dir.join("recovery/0-1").with_extension(f.extension().unwrap());
            let mut bytes = std::fs::read(&f).unwrap();
            if to.extension().unwrap() == "json" {
                let mut note: Value = serde_json::from_slice(&bytes).unwrap();
                note["id"] = json!("0-1");
                bytes = note.to_string().into_bytes();
            }
            std::fs::write(to, bytes).unwrap();
        }
        d.call("doc.close", json!({ "doc": doc }));
        // Another program writes the file before the copy is opened again.
        std::fs::write(d.path("form.pdf"), d.read("secret.pdf")).unwrap();
        let back = d.call("recovery.open", json!({ "id": "0-1" }))["id"].clone();
        assert!(matches!(d.try_call("doc.save", json!({ "doc": back })), Err(feiye_core::Error::Changed(_))));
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
        let mut w = feiye_doc::WorkingDoc::open(d.read("form.pdf"), None).unwrap();
        w.edit("Undrawn", |tx| {
            use feiye_doc::{structure as st, text};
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
        let copies = || std::fs::read_dir(d.dir.join("recovery")).unwrap().count();
        assert_eq!(copies(), 2);
        // As if left behind by a program that crashed.
        let files = std::fs::read_dir(d.dir.join("recovery")).unwrap().map(|f| f.unwrap().path()).collect::<Vec<_>>();
        let left = |ext: &str| files.iter().find(|f| f.extension().is_some_and(|e| e == ext)).unwrap();
        let note: Value = serde_json::from_slice(&std::fs::read(left("json")).unwrap()).unwrap();
        std::fs::copy(left("pdf"), d.dir.join("recovery/0-1.pdf")).unwrap();
        std::fs::write(d.dir.join("recovery/0-1.json"), json!({ "id": "0-1", "name": note["name"], "path": null, "time": 1 }).to_string()).unwrap();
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
