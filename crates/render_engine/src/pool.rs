use crate::engine::Seat;
use crate::ffi::Api;
use parking_lot::{Condvar, Mutex};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::OnceLock;

pub(crate) const MAX: usize = 6;

pub(crate) struct Core {
    pub api: Api,
    pub trash: Mutex<Vec<Seat>>,
}

#[derive(Default)]
struct State {
    free: [bool; MAX],
    urgent: usize,
}

pub(crate) struct Pool {
    cores: [OnceLock<Core>; MAX],
    state: Mutex<State>,
    changed: Condvar,
}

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
    (0..MAX).filter(|i| free[*i]).max_by_key(|i| (rank(*i), MAX - i))
}

/// `dir` must never be a folder other users can write to.
pub(crate) fn copies(library: &Path, dir: &Path, count: usize, mut found: impl FnMut(usize, &Path)) {
    let Ok(bytes) = std::fs::read(library) else { return };
    if count == 0 || std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    let stamp = format!("{:016x}", h.finish());
    for old in std::fs::read_dir(dir).into_iter().flatten().flatten() {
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

fn write_whole(path: &Path, bytes: &[u8]) -> bool {
    let part = path.with_extension(format!("{}.part", std::process::id()));
    let ok = std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, path)).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&part);
    }
    ok
}
