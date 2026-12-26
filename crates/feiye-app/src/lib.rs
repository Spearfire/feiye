//! The application without a window.
//!
//! A front end calls [`App::dispatch`] with a command name and JSON arguments. The Tauri
//! shell and the headless development server are both thin adapters over this one entry
//! point, so porting to another OS or UI toolkit means writing another adapter.

pub mod commands;
mod registry;
mod session;
mod settings;

pub use registry::{Registry, Reply};
pub use session::{Origin, Permission, Session};
pub use settings::{write_atomic, RecentFile, Settings, Store};

use parking_lot::{Mutex, RwLock};
use serde_json::Value;
use feiye_core::{Error, Result};
use feiye_render::Engine;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// Where the app finds its engine and keeps its files.
pub struct Paths {
    /// Full path of the PDFium library.
    pub engine: PathBuf,
    /// Settings, recent files, signatures, custom stamps.
    pub data: PathBuf,
}

/// Sends an event to the front end: `(name, payload)`.
pub type Emitter = Box<dyn Fn(&str, Value) + Send + Sync>;

pub struct App {
    pub engine: Arc<Engine>,
    pub store: Store,
    pub paths: Paths,
    registry: Registry,
    sessions: RwLock<BTreeMap<u32, Arc<Session>>>,
    next_id: AtomicU32,
    emit: Emitter,
    jobs: Mutex<BTreeMap<String, Arc<AtomicBool>>>,
}

impl App {
    pub fn new(paths: Paths, emit: Emitter) -> Result<Arc<App>> {
        let engine = Engine::load(&paths.engine)?;
        std::fs::create_dir_all(&paths.data)?;
        let mut registry = Registry::default();
        commands::register(&mut registry);
        Ok(Arc::new(App {
            engine,
            store: Store::load(&paths.data),
            paths,
            registry,
            sessions: Default::default(),
            next_id: AtomicU32::new(1),
            emit,
            jobs: Default::default(),
        }))
    }

    /// Runs one command. Blocking: call from a worker thread. Safe to call concurrently.
    pub fn dispatch(self: &Arc<Self>, command: &str, args: Value) -> Result<Reply> {
        self.registry.call(self, command, args)
    }
    pub fn command_names(&self) -> Vec<&'static str> {
        self.registry.names()
    }

    pub fn session(&self, id: u32) -> Result<Arc<Session>> {
        let s = self.sessions.read().get(&id).cloned();
        s.ok_or_else(|| Error::NotFound("That document is no longer open.".into()))
    }
    pub fn sessions(&self) -> Vec<Arc<Session>> {
        self.sessions.read().values().cloned().collect()
    }
    pub fn add_session(&self, make: impl FnOnce(u32) -> Result<Session>) -> Result<Arc<Session>> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let s = Arc::new(make(id)?);
        self.sessions.write().insert(id, s.clone());
        Ok(s)
    }
    pub fn close_session(&self, id: u32) {
        self.sessions.write().remove(&id);
    }

    pub fn emit(&self, event: &str, payload: Value) {
        (self.emit)(event, payload)
    }

    /// Registers a cancellable job. Poll the returned handle; the UI cancels by job id.
    pub fn job(self: &Arc<Self>, id: &str) -> Job {
        let flag = Arc::new(AtomicBool::new(false));
        self.jobs.lock().insert(id.to_string(), flag.clone());
        Job { app: self.clone(), id: id.to_string(), flag }
    }
    pub fn cancel_job(&self, id: &str) {
        if let Some(f) = self.jobs.lock().get(id) {
            f.store(true, Ordering::Relaxed);
        }
    }
}

/// A long operation the user can watch and cancel. Emits `job` events.
pub struct Job {
    app: Arc<App>,
    id: String,
    flag: Arc<AtomicBool>,
}

impl Job {
    /// Reports progress; fails with [`Error::Cancelled`] once the user cancels.
    pub fn step(&self, done: usize, total: usize) -> Result<()> {
        self.app.emit("job", serde_json::json!({ "id": self.id, "done": done, "total": total }));
        if self.flag.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.flag.clone()
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.app.jobs.lock().remove(&self.id);
    }
}
