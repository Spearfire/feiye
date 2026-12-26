//! Several copies of PDFium side by side.
//!
//! One copy of the library can only do one thing at a time. Loaded from another file it is a
//! separate engine with its own state, so pages are drawn and read on as many processors as
//! there are copies. Every copy is the same build and gives the same pixels.

use crate::engine::Seat;
use crate::ffi::Api;
use parking_lot::{Condvar, Mutex};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// More copies cost memory and hardly help a single reader.
pub(crate) const MAX: usize = 6;

pub(crate) struct Core {
    pub api: Api,
    /// Closed documents. They can only be freed by the engine that opened them, when it has time.
    pub trash: Mutex<Vec<Seat>>,
}

#[derive(Default)]
struct State {
    /// Loaded and idle.
    free: [bool; MAX],
    /// Requests somebody is waiting for.
    urgent: usize,
}

pub(crate) struct Pool {
    cores: [OnceLock<Core>; MAX],
    state: Mutex<State>,
    changed: Condvar,
}

/// The right to use one engine. Given back on drop.
pub(crate) struct Lease<'a> {
    pool: &'a Pool,
    pub index: usize,
    pub core: &'a Core,
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.pool.state.lock().free[self.index] = true;
        self.pool.changed.notify_all();
    }
}

impl Pool {
    pub fn new(first: Api) -> Pool {
        let p = Pool { cores: Default::default(), state: Default::default(), changed: Condvar::new() };
        p.add(0, first);
        p
    }

    pub fn add(&self, index: usize, api: Api) {
        // SAFETY: first call into a freshly loaded library.
        unsafe { (api.FPDF_InitLibrary)() };
        if self.cores[index].set(Core { api, trash: Default::default() }).is_ok() {
            self.state.lock().free[index] = true;
            self.changed.notify_all();
        }
    }

    pub fn len(&self) -> usize {
        self.cores.iter().filter(|c| c.get().is_some()).count()
    }

    fn lease(&self, s: &mut State, index: usize) -> Lease<'_> {
        s.free[index] = false;
        Lease { pool: self, index, core: self.cores[index].get().unwrap() }
    }

    /// Waits for an engine. `rank` says how well an engine suits the work; higher is better.
    pub fn take(&self, rank: impl Fn(usize) -> u8) -> Lease<'_> {
        let mut s = self.state.lock();
        s.urgent += 1;
        loop {
            if let Some(i) = best(&s.free, &rank) {
                s.urgent -= 1;
                return self.lease(&mut s, i);
            }
            self.changed.wait(&mut s);
        }
    }

    /// For work nobody waits for: stays behind urgent requests and always leaves one engine idle.
    pub fn take_quietly(&self, rank: impl Fn(usize) -> u8) -> Lease<'_> {
        let mut s = self.state.lock();
        loop {
            if s.urgent == 0 && s.free.iter().filter(|f| **f).count() > 1 {
                if let Some(i) = best(&s.free, &rank) {
                    return self.lease(&mut s, i);
                }
            }
            self.changed.wait(&mut s);
        }
    }

    pub fn take_exactly(&self, index: usize) -> Lease<'_> {
        let mut s = self.state.lock();
        while !s.free[index] {
            self.changed.wait(&mut s);
        }
        self.lease(&mut s, index)
    }

    pub fn core(&self, index: usize) -> Option<&Core> {
        self.cores[index].get()
    }
}

fn best(free: &[bool; MAX], rank: &impl Fn(usize) -> u8) -> Option<usize> {
    // The first engine wins a tie, so a lone reader keeps using the one that is already warm.
    (0..MAX).filter(|i| free[*i]).max_by_key(|i| (rank(*i), MAX - i))
}

/// Where this user's copies of the library live. Never a folder other users can write to.
fn copies_dir() -> Option<PathBuf> {
    let var = |k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        Some(var("LOCALAPPDATA")?.join("app.feiye.viewer").join("engine"))
    } else if cfg!(target_os = "macos") {
        Some(var("HOME")?.join("Library/Caches/app.feiye.viewer/engine"))
    } else {
        Some(var("XDG_CACHE_HOME").or_else(|| Some(var("HOME")?.join(".cache")))?.join("app.feiye.viewer/engine"))
    }
}

/// Calls `found` with up to `count` files that are byte for byte the same as `library`,
/// making them where needed. Whatever goes wrong only means fewer engines.
pub(crate) fn copies(library: &Path, count: usize, mut found: impl FnMut(usize, &Path)) {
    let (Some(dir), Ok(bytes)) = (copies_dir(), std::fs::read(library)) else { return };
    if count == 0 || std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    let stamp = format!("{:016x}", h.finish());
    // Copies of an earlier version. One still in use refuses to go, and goes next time.
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if !old.file_name().to_string_lossy().contains(&stamp) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let ext = library.extension().and_then(|e| e.to_str()).unwrap_or("bin");
    for n in 1..=count {
        let path = dir.join(format!("pdfium-{stamp}-{n}.{ext}"));
        if std::fs::read(&path).is_ok_and(|b| b == bytes) || write_whole(&path, &bytes) {
            found(n, &path);
        }
    }
}

/// Another window may be making the same file: it must appear complete or not at all.
fn write_whole(path: &Path, bytes: &[u8]) -> bool {
    let part = path.with_extension(format!("{}.part", std::process::id()));
    let ok = std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, path)).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&part);
    }
    ok
}
