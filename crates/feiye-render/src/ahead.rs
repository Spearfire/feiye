//! Work done before anybody asks for it, on engines that would otherwise be idle.

use crate::engine::{sweep, Engine, Inner, RenderOptions};
use parking_lot::{Condvar, Mutex};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Reading ahead waits until nothing was asked for this long.
const QUIET: Duration = Duration::from_millis(80);
/// After this long the engines let go of what they can get back quickly.
const REST: Duration = Duration::from_secs(4);
/// Older guesses are dropped.
const MAX_GUESSES: usize = 48;

enum Task {
    Sweep(usize),
    Draw(Weak<Inner>, usize, RenderOptions),
    Read(Weak<Inner>),
    Rest(Vec<Arc<Inner>>),
}

#[derive(Default)]
struct Lists {
    sweep: Vec<usize>,
    draw: VecDeque<(Weak<Inner>, usize, RenderOptions)>,
    read: VecDeque<Weak<Inner>>,
    reading: usize,
    last_use: Option<Instant>,
    /// Used since the last rest.
    awake: bool,
    docs: Vec<Weak<Inner>>,
}

#[derive(Default)]
pub(crate) struct Queue {
    lists: Mutex<Lists>,
    more: Condvar,
}

impl Queue {
    pub fn note_use(&self) {
        let mut l = self.lists.lock();
        l.last_use = Some(Instant::now());
        // Somebody has to watch the clock again.
        if !std::mem::replace(&mut l.awake, true) {
            self.more.notify_one();
        }
    }
    pub fn opened(&self, doc: &Arc<Inner>) {
        let mut l = self.lists.lock();
        l.docs.retain(|d| d.strong_count() > 0);
        l.docs.push(Arc::downgrade(doc));
    }
    pub fn sweep(&self, core: usize) {
        self.lists.lock().sweep.push(core);
        self.more.notify_one();
    }
    /// The latest guess is the best one and goes first.
    pub fn draw(&self, doc: &Arc<Inner>, pages: Vec<(usize, RenderOptions)>) {
        if pages.is_empty() {
            return;
        }
        let mut l = self.lists.lock();
        for (page, o) in pages.into_iter().rev() {
            l.draw.push_front((Arc::downgrade(doc), page, o));
        }
        l.draw.truncate(MAX_GUESSES);
        drop(l);
        self.more.notify_all();
    }
    pub fn read(&self, doc: &Arc<Inner>) {
        if doc.index.next.load(Ordering::Relaxed) < doc.index.pages.len() {
            self.lists.lock().read.push_back(Arc::downgrade(doc));
            self.more.notify_all();
        }
    }

    fn next(&self, engines: usize) -> Task {
        let mut l = self.lists.lock();
        loop {
            if let Some(core) = l.sweep.pop() {
                return Task::Sweep(core);
            }
            if let Some((d, page, o)) = l.draw.pop_front() {
                return Task::Draw(d, page, o);
            }
            if l.read.is_empty() && l.reading == 0 && l.awake {
                match l.last_use.map(|t| t.elapsed()) {
                    Some(since) if since < REST => {
                        self.more.wait_for(&mut l, REST - since);
                        continue;
                    }
                    _ => {
                        l.awake = false;
                        return Task::Rest(l.docs.iter().filter_map(Weak::upgrade).collect());
                    }
                }
            }
            // At most half of the engines, so the rest of the computer stays quick too.
            if l.read.is_empty() || l.reading >= (engines / 2).max(1) {
                self.more.wait(&mut l);
                continue;
            }
            match l.last_use.map(|t| t.elapsed()) {
                Some(since) if since < QUIET => {
                    self.more.wait_for(&mut l, QUIET - since);
                }
                _ => {
                    let d = l.read[0].clone();
                    l.reading += 1;
                    return Task::Read(d);
                }
            }
        }
    }
    fn read_done(&self, doc: &Weak<Inner>, finished: bool) {
        let mut l = self.lists.lock();
        l.reading -= 1;
        if finished {
            l.read.retain(|d| !d.ptr_eq(doc));
        }
        drop(l);
        self.more.notify_one();
    }
}

/// The life of a helper thread.
pub(crate) fn work(e: &Arc<Engine>) {
    loop {
        // A damaged file must not cost us the helper.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| step(e)));
    }
}

fn step(e: &Arc<Engine>) {
    match e.queue.next(e.pool.len()) {
        Task::Sweep(core) => sweep(&e.pool.take_exactly(core)),
        Task::Rest(docs) => {
            for i in 0..e.pool.len() {
                let lease = e.pool.take_exactly(i);
                docs.iter().for_each(|d| d.rest(&lease));
            }
            drop(docs);
            // Windows takes freed memory back by itself.
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            {
                extern "C" {
                    fn malloc_trim(pad: usize) -> std::ffi::c_int;
                }
                // SAFETY: may be called at any time.
                unsafe { malloc_trim(0) };
            }
        }
        Task::Draw(doc, page, o) => {
            if let Some(d) = doc.upgrade() {
                d.draw_ahead(page, &o);
            }
        }
        Task::Read(doc) => {
            struct Done<'a>(&'a Engine, &'a Weak<Inner>, bool);
            impl Drop for Done<'_> {
                fn drop(&mut self) {
                    self.0.queue.read_done(self.1, self.2);
                }
            }
            let mut done = Done(e, &doc, true);
            let Some(d) = doc.upgrade().filter(|d| !d.closed.load(Ordering::Relaxed)) else { return };
            let page = d.index.next.fetch_add(1, Ordering::Relaxed);
            done.2 = page + 1 >= d.index.pages.len();
            if d.index.pages.get(page).is_some_and(|p| p.get().is_none()) {
                let lease = e.pool.take_quietly(d.rank(page));
                d.slot(Some(&lease), page);
            }
        }
    }
}
