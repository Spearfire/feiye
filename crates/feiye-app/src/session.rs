use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use serde_json::{json, Value};
use feiye_core::{Error, Result};
use feiye_doc::{SecurityChange, Tx, WorkingDoc};
use feiye_render::{Engine, RenderDoc};
use std::path::PathBuf;
use std::sync::Arc;

/// What a password-protected file may restrict (ISO 32000 table 22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Print,
    /// Change content.
    Modify,
    Copy,
    Annotate,
    FillForms,
    /// Insert, rotate, delete pages.
    Assemble,
    /// Change or remove the security itself.
    Owner,
}

#[derive(Debug, Clone, Default)]
pub struct Origin {
    /// Where Save writes. None for new or converted documents.
    pub path: Option<PathBuf>,
    pub name: String,
}

/// One open document: the editable bytes plus the revision being displayed.
///
/// Drawing uses `view()` and never waits for an edit in progress.
pub struct Session {
    pub id: u32,
    pub origin: RwLock<Origin>,
    engine: Arc<Engine>,
    work: Mutex<WorkingDoc>,
    view: RwLock<Arc<RenderDoc>>,
    /// The file as it was when last read or written.
    seen: Mutex<Option<Stamp>>,
}

type Stamp = (std::time::SystemTime, u64);
fn stamp(path: Option<&std::path::Path>) -> Option<Stamp> {
    let m = std::fs::metadata(path?).ok()?;
    Some((m.modified().ok()?, m.len()))
}

#[derive(Debug, Clone, Serialize)]
pub struct State {
    pub id: u32,
    pub name: String,
    pub path: Option<PathBuf>,
    pub revision: u64,
    pub page_count: usize,
    pub dirty: bool,
    pub undo: Option<String>,
    pub redo: Option<String>,
    /// Present when the file came with password security.
    pub security: Option<Value>,
}

impl Session {
    pub fn open(id: u32, engine: Arc<Engine>, origin: Origin, bytes: Vec<u8>, password: Option<&str>) -> Result<Session> {
        let bytes = Arc::new(bytes);
        let work = match WorkingDoc::open_shared(bytes.clone(), password) {
            Ok(w) => w,
            Err(e @ (Error::PasswordRequired | Error::BadPassword)) => return Err(e),
            // The editor cannot read it, but the renderer may still cope and rewrite it cleanly.
            Err(_) => WorkingDoc::open(engine.open(bytes, password)?.plain_copy()?, None)?,
        };
        let view = engine.open(work.bytes(), None)?;
        view.prepare();
        let seen = Mutex::new(stamp(origin.path.as_deref()));
        Ok(Session { id, seen, origin: RwLock::new(origin), engine, work: Mutex::new(work), view: RwLock::new(Arc::new(view)) })
    }

    /// The displayed revision, for rendering, text and search.
    pub fn view(&self) -> Arc<RenderDoc> {
        self.view.read().clone()
    }

    /// Reads document structure.
    pub fn read<T>(&self, f: impl FnOnce(&feiye_doc::lopdf::Document) -> Result<T>) -> Result<T> {
        let mut w = self.work.lock();
        self.ensure_readable(&mut w)?;
        f(w.doc()?)
    }

    /// One undoable edit; the display is refreshed before this returns.
    pub fn edit<T>(&self, need: Permission, label: &str, f: impl FnOnce(&mut Tx) -> Result<T>) -> Result<T> {
        self.with_work(need, |w| w.edit(label, f))
    }

    /// Direct access for whole-document operations (rewrite, undo, export).
    /// The display is refreshed if the revision changed.
    pub fn with_work<T>(&self, need: Permission, f: impl FnOnce(&mut WorkingDoc) -> Result<T>) -> Result<T> {
        {
            let mut w = self.work.lock();
            check(&w, need)?;
            if need == Permission::Annotate && feiye_doc::structure::certified_level(w.doc()?).is_some_and(|l| l < 3) {
                return Err(Error::NotPermitted("it was certified, and a comment would break the certification".into()));
            }
        }
        self.tracked(f)
    }

    /// Undo or redo one step.
    pub fn history(&self, redo: bool) -> Result<Option<String>> {
        self.tracked(|w| if redo { w.redo() } else { w.undo() })
    }

    fn tracked<T>(&self, f: impl FnOnce(&mut WorkingDoc) -> Result<T>) -> Result<T> {
        let mut w = self.work.lock();
        self.ensure_readable(&mut w)?;
        let before = w.revision();
        let out = f(&mut w)?;
        if w.revision() != before {
            let state = w.state();
            let text = state.text;
            match self.engine.open_next(w.display_bytes(), &self.view(), text, move |page| state.look(page)) {
                Ok(v) => *self.view.write() = Arc::new(v),
                Err(e) => {
                    let _ = w.undo();
                    return Err(e);
                }
            }
        }
        Ok(out)
    }

    /// Like [`Session::with_work`] without a permission check, for saving and inspection.
    pub fn work<T>(&self, f: impl FnOnce(&mut WorkingDoc) -> Result<T>) -> Result<T> {
        let mut w = self.work.lock();
        self.ensure_readable(&mut w)?;
        f(&mut w)
    }

    /// When the structure parser rejects a file PDFium can draw, continue on PDFium's repaired copy.
    fn ensure_readable(&self, w: &mut WorkingDoc) -> Result<()> {
        if w.doc().is_ok_and(|d| d.page_iter().next().is_some()) {
            return Ok(());
        }
        let security = w.security().cloned();
        let mut fixed = WorkingDoc::open(self.view().plain_copy()?, None)?;
        fixed.doc()?;
        fixed.set_security(security);
        let view = self.engine.open(fixed.bytes(), None)?;
        view.prepare();
        *self.view.write() = Arc::new(view);
        *w = fixed;
        Ok(())
    }

    /// Continues on a file just written from this document (a signed copy).
    /// Its history starts afresh: undoing would take the signature apart.
    pub fn adopt(&self, origin: Origin, bytes: Vec<u8>) -> Result<()> {
        let mut w = self.work.lock();
        let password = w.security().map(|s| s.password.clone());
        let mut new = WorkingDoc::open(bytes, password.as_deref())?;
        new.doc()?;
        let view = Arc::new(self.engine.open(new.bytes(), None)?);
        view.prepare();
        new.continue_from(&w);
        *w = new;
        *self.view.write() = view;
        self.now_at(origin);
        Ok(())
    }

    /// The document has just been written there.
    pub fn now_at(&self, origin: Origin) {
        *self.seen.lock() = stamp(origin.path.as_deref());
        *self.origin.write() = origin;
    }
    /// Whether something else has written to the file. One that is gone can simply be written again.
    pub fn changed_on_disk(&self) -> bool {
        let now = stamp(self.origin.read().path.as_deref());
        now.is_some() && now != *self.seen.lock()
    }

    pub fn require(&self, p: Permission) -> Result<()> {
        check(&self.work.lock(), p)
    }

    pub fn state(&self) -> State {
        let w = self.work.lock();
        let o = self.origin.read();
        State {
            id: self.id,
            name: o.name.clone(),
            path: o.path.clone(),
            revision: w.revision(),
            page_count: self.view.read().page_count(),
            dirty: w.is_dirty(),
            undo: w.undo_label().map(Into::into),
            redo: w.redo_label().map(Into::into),
            security: w.security().filter(|s| !matches!(s.change, Some(SecurityChange::Remove))).map(|s| {
                let can = |p| check(&w, p).is_ok();
                json!({
                    "owner": s.owner, "print": can(Permission::Print), "modify": can(Permission::Modify),
                    "copy": can(Permission::Copy), "annotate": can(Permission::Annotate),
                    "fill_forms": can(Permission::FillForms), "assemble": can(Permission::Assemble),
                })
            }),
        }
    }
}

fn check(w: &WorkingDoc, need: Permission) -> Result<()> {
    let Some(s) = w.security() else { return Ok(()) };
    if s.owner {
        return Ok(());
    }
    let bit = |n: u32| s.permissions & (1 << (n - 1)) != 0;
    let (ok, what) = match need {
        Permission::Print => (bit(3), "printing"),
        Permission::Modify => (bit(4), "changing the document"),
        Permission::Copy => (bit(5), "copying content"),
        Permission::Annotate => (bit(6), "commenting"),
        Permission::FillForms => (bit(9) || bit(6), "filling in forms"),
        Permission::Assemble => (bit(11) || bit(4), "rearranging pages"),
        Permission::Owner => (false, "changing security. Reopen it with the permissions password"),
    };
    if ok { Ok(()) } else { Err(Error::NotPermitted(what.into())) }
}
