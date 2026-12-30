use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use serde_json::{json, Value};
use core_engine::{Error, Result};
use atlas_engine::{SecurityChange, Tx, WorkingDoc};
use apollo_engine::{Engine, RenderDoc};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Print,
    Modify,
    Copy,
    Annotate,
    FillForms,
    Assemble,
    Owner,
}

#[derive(Debug, Clone, Default)]
pub struct Origin {
    pub path: Option<PathBuf>,
    pub name: String,
}

pub struct Session {
    pub id: u32,
    pub origin: RwLock<Origin>,
    engine: Arc<Engine>,
    work: Mutex<WorkingDoc>,
    view: RwLock<Arc<RenderDoc>>,
    seen: Mutex<Option<Stamp>>,
}

pub type Stamp = (std::time::SystemTime, u64);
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
    pub security: Option<Value>,
}

impl Session {
    pub fn open(id: u32, engine: Arc<Engine>, origin: Origin, bytes: Vec<u8>, password: Option<&str>) -> Result<Session> {
        let bytes = Arc::new(bytes);
        let work = match WorkingDoc::open_shared(bytes.clone(), password) {
            Ok(w) => w,
            Err(e @ (Error::PasswordRequired | Error::BadPassword | Error::Unsupported(_))) => return Err(e),
            Err(_) => WorkingDoc::open(engine.open(bytes, password)?.plain_copy()?, None)?,
        };
        let view = engine.open(work.bytes(), None)?;
        view.prepare();
        let seen = Mutex::new(stamp(origin.path.as_deref()));
        Ok(Session { id, seen, origin: RwLock::new(origin), engine, work: Mutex::new(work), view: RwLock::new(Arc::new(view)) })
    }

    pub fn view(&self) -> Arc<RenderDoc> {
        self.view.read().clone()
    }

    pub fn read<T>(&self, f: impl FnOnce(&atlas_engine::lopdf::Document) -> Result<T>) -> Result<T> {
        let mut w = self.work.lock();
        self.ensure_readable(&mut w)?;
        f(w.doc()?)
    }

    pub fn edit<T>(&self, need: Permission, label: &str, f: impl FnOnce(&mut Tx) -> Result<T>) -> Result<T> {
        self.with_work(need, |w| w.edit(label, f))
    }

    pub fn with_work<T>(&self, need: Permission, f: impl FnOnce(&mut WorkingDoc) -> Result<T>) -> Result<T> {
        let allowed = |w: &mut WorkingDoc| {
            check(w, need)?;
            let (level, what) = match need {
                Permission::Annotate => (3, "a comment"),
                Permission::FillForms => (2, "filling it in"),
                _ => return Ok(()),
            };
            match atlas_engine::structure::certified_level(w.doc()?) {
                Some(l) if l < level => Err(Error::NotPermitted(format!("it was certified, and {what} would break the certification"))),
                _ => Ok(()),
            }
        };
        self.tracked(
            |w| {
                allowed(w)?;
                f(w)
            },
            |w| w.undo().map(drop),
        )
    }

    pub fn step(&self, redo: bool) -> Result<Option<String>> {
        let step = |redo| move |w: &mut WorkingDoc| if redo { w.redo() } else { w.undo() };
        self.tracked(step(redo), |w| step(!redo)(w).map(drop))
    }

    pub fn go_to(&self, steps: usize) -> Result<()> {
        let from = std::cell::Cell::new(0);
        self.tracked(
            |w| {
                from.set(w.history().1);
                w.go_to(steps)
            },
            |w| w.go_to(from.get()),
        )
    }

    fn tracked<T>(
        &self,
        f: impl FnOnce(&mut WorkingDoc) -> Result<T>,
        back: impl FnOnce(&mut WorkingDoc) -> Result<()>,
    ) -> Result<T> {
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
                    let _ = back(&mut w);
                    return Err(e);
                }
            }
        }
        Ok(out)
    }

    pub fn work<T>(&self, f: impl FnOnce(&mut WorkingDoc) -> Result<T>) -> Result<T> {
        let mut w = self.work.lock();
        self.ensure_readable(&mut w)?;
        f(&mut w)
    }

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

    pub fn adopt(&self, origin: Origin, make: impl FnOnce(&mut WorkingDoc) -> Result<Vec<u8>>) -> Result<()> {
        let mut w = self.work.lock();
        self.ensure_readable(&mut w)?;
        let bytes = make(&mut w)?;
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

    pub fn now_at(&self, origin: Origin) {
        *self.seen.lock() = stamp(origin.path.as_deref());
        *self.origin.write() = origin;
    }
    pub fn seen(&self) -> Option<Stamp> {
        *self.seen.lock()
    }
    pub fn set_seen(&self, stamp: Option<Stamp>) {
        *self.seen.lock() = stamp;
    }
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
