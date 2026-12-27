//! Copies of unsaved work, kept in the app's own folder until the document is saved or closed.
//! A protected document's copy is locked with the same password.

use super::document::{file_name, Doc};
use super::finish_for_disk;
use crate::session::{Stamp, State};
use crate::{write_atomic, App, Origin, Registry, Session};
use serde::{Deserialize, Serialize};
use feiye_core::{Error, Result};
use feiye_doc::SaveStyle;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize)]
struct Entry {
    id: String,
    name: String,
    path: Option<PathBuf>,
    /// Seconds since 1970.
    time: u64,
    /// The file as it was when last read or written.
    #[serde(default)]
    seen: Option<Stamp>,
}
#[derive(Deserialize)]
struct Open {
    id: String,
    password: Option<String>,
}
#[derive(Deserialize)]
struct Drop {
    ids: Vec<String>,
}

pub fn register(r: &mut Registry) {
    r.json("recovery.write", write);
    r.json("recovery.list", |app, _: serde_json::Value| Ok(list(app)));
    r.json("recovery.open", open);
    r.json("recovery.drop", |app, a: Drop| {
        for e in list(app).iter().filter(|e| a.ids.contains(&e.id)) {
            remove(app, &e.id);
        }
        Ok(())
    });
}

fn folder(app: &App) -> PathBuf {
    app.paths.data.join("recovery")
}
/// Starts the names of this run's copies. Process numbers alone are used again.
fn this_run() -> &'static str {
    static RUN: OnceLock<String> = OnceLock::new();
    RUN.get_or_init(|| {
        let start = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        format!("{}-{start}-", std::process::id())
    })
}
fn key(doc: u32) -> String {
    format!("{}{doc}", this_run())
}
fn remove(app: &App, id: &str) {
    for ext in ["pdf", "json"] {
        let _ = std::fs::remove_file(folder(app).join(format!("{id}.{ext}")));
    }
}
/// The document is safe on disk or no longer wanted.
pub fn forget(app: &App, doc: u32) {
    remove(app, &key(doc));
}

fn write(app: &Arc<App>, a: Doc) -> Result<bool> {
    let s = app.session(a.doc)?;
    let bytes = s.work(|w| if w.is_dirty() { finish_for_disk(w, SaveStyle::Incremental).map(Some) } else { Ok(None) })?;
    let Some(bytes) = bytes else {
        forget(app, a.doc);
        return Ok(false);
    };
    std::fs::create_dir_all(folder(app))?;
    write_atomic(&folder(app).join(format!("{}.pdf", key(a.doc))), &bytes)?;
    note(app, &s)?;
    // Closed meanwhile: the user has already decided about this document.
    if app.session(a.doc).is_err() {
        forget(app, a.doc);
    }
    Ok(true)
}
fn note(app: &App, s: &Session) -> Result<()> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let o = s.origin.read().clone();
    let e = Entry { id: key(s.id), name: o.name, path: o.path, time, seen: s.seen() };
    let json = serde_json::to_vec(&e).map_err(|e| Error::Invalid(e.to_string()))?;
    write_atomic(&folder(app).join(format!("{}.json", e.id)), &json)
}

/// Copies left behind by an earlier run.
fn list(app: &App) -> Vec<Entry> {
    let mut out: Vec<Entry> = std::fs::read_dir(folder(app))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
        .filter_map(|f| {
            let e: Entry = serde_json::from_slice(&std::fs::read(f.path()).ok()?).ok()?;
            // The name in the file must match the file, so an entry can never point elsewhere.
            (f.path().file_stem()?.to_str()? == e.id && !e.id.starts_with(this_run())).then_some(e)
        })
        .filter(|e| folder(app).join(format!("{}.pdf", e.id)).is_file())
        .collect();
    out.sort_by_key(|e| std::cmp::Reverse(e.time));
    out
}

fn open(app: &Arc<App>, a: Open) -> Result<State> {
    let e = list(app).into_iter().find(|e| e.id == a.id).ok_or_else(|| Error::NotFound("There is nothing left to recover.".into()))?;
    let bytes = std::fs::read(folder(app).join(format!("{}.pdf", e.id)))?;
    let name = e.path.as_deref().map_or(e.name, file_name);
    let origin = Origin { path: e.path, name };
    let seen = e.seen;
    let s = app.add_session(|id| Session::open(id, app.engine.clone(), origin, bytes, a.password.as_deref()))?;
    // The file may have been changed since; saving must not silently undo that.
    if seen.is_some() {
        s.set_seen(seen);
    }
    s.work(|w| {
        w.mark_unsaved();
        Ok(())
    })?;
    write(app, Doc { doc: s.id })?;
    remove(app, &a.id);
    Ok(s.state())
}
