//! This is the app engine: sessions, settings and every command the interface can call.

pub mod commands;
mod registry;
mod session;
mod settings;

pub use registry::{Registry, Reply};
pub use session::{Origin, Permission, Session};
pub use settings::{adopt, write_atomic, write_from, RecentFile, Settings, Store};

use parking_lot::{Mutex, RwLock};
use serde_json::Value;
use core_engine::{Error, Result};
use apollo_engine::Engine;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

pub struct Paths {
    pub library: PathBuf,
    pub copies: PathBuf,
    pub folder: PathBuf,
    /// The fonts that come with the app.
    pub fonts: PathBuf,
}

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
        let engine = Engine::load(&paths.library, &paths.copies)?;
        std::fs::create_dir_all(&paths.folder)?;
        content_engine::set_bundled_fonts(paths.fonts.clone());
        let mut registry = Registry::default();
        commands::register(&mut registry);
        Ok(Arc::new(App {
            engine,
            store: Store::load(&paths.folder, settings::fixed()),
            paths,
            registry,
            sessions: Default::default(),
            next_id: AtomicU32::new(1),
            emit,
            jobs: Default::default(),
        }))
    }

    pub fn dispatch(self: &Arc<Self>, command: &str, args: Value) -> Result<Reply> {
        self.registry.call(self, command, args)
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

pub struct Job {
    app: Arc<App>,
    id: String,
    flag: Arc<AtomicBool>,
}

impl Job {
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
