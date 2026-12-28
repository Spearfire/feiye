//! Opening, saving, undo, settings and recent files.

use crate::session::State;
use crate::{write_atomic, App, Origin, RecentFile, Registry, Session, Settings};
use serde::Deserialize;
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, SaveStyle, WorkingDoc};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Deserialize)]
pub struct Doc {
    pub doc: u32,
}
#[derive(Deserialize)]
struct ImagePath {
    path: PathBuf,
}
#[derive(Deserialize)]
struct Open {
    path: PathBuf,
    password: Option<String>,
}
#[derive(Deserialize)]
struct Save {
    doc: u32,
    /// Save As target; omitted for Save.
    path: Option<PathBuf>,
    /// Write a copy and keep editing the original.
    #[serde(default)]
    copy: bool,
    /// Rewrite the file (smaller, drops old revisions) instead of appending changes.
    #[serde(default)]
    compact: bool,
    /// Save even over what another program has written meanwhile.
    #[serde(default)]
    force: bool,
}
#[derive(Deserialize)]
struct Go {
    doc: u32,
    /// How many steps of the history should be in the document.
    to: usize,
}
#[derive(Deserialize)]
struct RecentPatch {
    path: PathBuf,
    page: Option<usize>,
    pinned: Option<bool>,
    #[serde(default)]
    remove: bool,
}
#[derive(Deserialize)]
struct JobId {
    id: String,
}

pub fn register(r: &mut Registry) {
    r.json("doc.open", open);
    r.json("doc.state", |app, a: Doc| Ok(app.session(a.doc)?.state()));
    r.json("doc.list", |app, _: serde_json::Value| Ok(app.sessions().iter().map(|s| s.state()).collect::<Vec<_>>()));
    r.json("doc.close", |app, a: Doc| {
        app.close_session(a.doc);
        super::recovery::forget(app, a.doc);
        Ok(())
    });
    r.json("doc.save", save);
    r.json("doc.revert", revert);
    r.json("doc.undo", |app, a: Doc| step(app, a, false));
    r.json("doc.redo", |app, a: Doc| step(app, a, true));
    r.json("doc.history", |app, a: Doc| {
        app.session(a.doc)?.work(|w| {
            let (steps, at) = w.history();
            Ok(serde_json::json!({ "steps": steps, "at": at }))
        })
    });
    r.json("doc.go", |app, a: Go| {
        let s = app.session(a.doc)?;
        s.go_to(a.to)?;
        Ok(s.state())
    });
    r.json("doc.facts", facts);
    r.json("image.size", |_, a: ImagePath| {
        let (width, height) = image::ImageReader::open(&a.path)?
            .with_guessed_format()?
            .into_dimensions()
            .map_err(|_| Error::Invalid("This picture could not be read.".into()))?;
        Ok(serde_json::json!({ "width": width, "height": height }))
    });
    r.json("settings.get", |app, _: serde_json::Value| Ok(app.store.settings()));
    r.json("settings.set", |app, s: Settings| app.store.update_settings(s));
    r.json("recent.list", |app, _: serde_json::Value| Ok(app.store.recent()));
    r.json("recent.update", |app, p: RecentPatch| {
        app.store.update_recent(|list| {
            if p.remove {
                list.retain(|f| f.path != p.path);
            } else if let Some(f) = list.iter_mut().find(|f| f.path == p.path) {
                f.page = p.page.unwrap_or(f.page);
                f.pinned = p.pinned.unwrap_or(f.pinned);
            }
        })?;
        Ok(app.store.recent())
    });
    r.json("recent.clear", |app, _: serde_json::Value| app.store.update_recent(|l| l.retain(|f| f.pinned)));
    r.json("job.cancel", |app, j: JobId| {
        app.cancel_job(&j.id);
        Ok(())
    });
}

/// What there is to work on. A command with nothing to do is greyed out.
fn facts(app: &Arc<App>, a: Doc) -> Result<serde_json::Value> {
    let bytes = app.session(a.doc)?.work(|w| Ok(w.bytes()))?;
    // On a copy, so that work on the document need not wait.
    let mut copy = WorkingDoc::open(bytes.to_vec(), None)?;
    let doc = copy.doc()?;
    let signed = st::is_signed(doc);
    let pictures = doc.objects.values().any(|o| o.as_stream().is_ok_and(|s| st::name(doc, &s.dict, "Subtype").as_deref() == Some("Image")));
    let hidden = feiye_redact::sanitize::any(&mut copy, &app.engine)?;
    Ok(serde_json::json!({ "signed": signed, "pictures": pictures, "hidden": hidden }))
}

pub(super) fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn open(app: &Arc<App>, a: Open) -> Result<State> {
    // Two requests for one file must not both find it closed.
    static ONE_AT_A_TIME: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock();
    // Opening the same file twice focuses the open tab.
    if let Some(s) = app.sessions().into_iter().find(|s| s.origin.read().path.as_deref() == Some(&a.path)) {
        return Ok(s.state());
    }
    let bytes = std::fs::read(&a.path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Error::NotFound(format!("{} no longer exists.", a.path.display())),
        _ => Error::Io(e),
    })?;
    let origin = Origin { name: file_name(&a.path), path: Some(a.path.clone()) };
    let s = app.add_session(|id| Session::open(id, app.engine.clone(), origin, bytes, a.password.as_deref()))?;
    remember(app, &a.path);
    let state = s.state();
    // Sizes are asked for next, then boxes, comments and fields. Have them ready.
    let view = s.view();
    std::thread::spawn(move || view.page_sizes());
    std::thread::spawn(move || drop(s.read(|_| Ok(()))));
    Ok(state)
}

/// Puts a file on top of the recent ones. The document itself is fine without that.
fn remember(app: &App, path: &Path) {
    let opened = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let kept = app.store.update_recent(|list| {
        match list.iter_mut().find(|f| f.path == path) {
            Some(f) => f.opened = opened,
            None => list.push(RecentFile { path: path.into(), name: file_name(path), page: 0, opened, pinned: false }),
        }
    });
    if let Err(e) = kept {
        log::warn!("recent files: {e}");
    }
}

fn save(app: &Arc<App>, a: Save) -> Result<State> {
    let s = app.session(a.doc)?;
    let target = a
        .path
        .clone()
        .or_else(|| s.origin.read().path.clone())
        .ok_or_else(|| Error::Invalid("Choose where to save this document.".into()))?;
    if !a.force && s.origin.read().path.as_ref() == Some(&target) && s.changed_on_disk() {
        return Err(Error::Changed(format!("{} was changed by another program after you opened it.", file_name(&target))));
    }
    s.work(|w| {
        let signed = st::is_signed(w.doc()?);
        // Rewriting would break existing signatures, so signed files always append.
        let style = if a.compact && !signed { SaveStyle::Compact } else { SaveStyle::Incremental };
        let bytes = super::finish_for_disk(w, style)?;
        write_atomic(&target, &bytes)?;
        if !a.copy {
            w.mark_saved();
        }
        Ok(())
    })?;
    if !a.copy {
        super::recovery::forget(app, a.doc);
        s.now_at(Origin { name: file_name(&target), path: Some(target.clone()) });
    }
    remember(app, &target);
    Ok(s.state())
}

fn revert(app: &Arc<App>, a: Doc) -> Result<State> {
    let s = app.session(a.doc)?;
    s.go_to(0)?;

    Ok(s.state())
}

fn step(app: &Arc<App>, a: Doc, redo: bool) -> Result<State> {
    let s = app.session(a.doc)?;
    s.step(redo)?;
    Ok(s.state())
}
