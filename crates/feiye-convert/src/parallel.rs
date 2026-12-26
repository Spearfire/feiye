//! Runs independent pieces of work on several cores and hands the results over in order.

use feiye_core::{Error, Result};
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Condvar, Mutex, PoisonError};

struct State<T> {
    next: usize,
    /// Results taken by the sink so far; bounds how far workers may run ahead.
    taken: usize,
    ready: BTreeMap<usize, Result<T>>,
    stop: bool,
}

pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 16)
}

/// `make(i)` runs on up to `workers` threads; `sink(i, value)` runs on the calling thread in
/// index order. At most about `2 * workers` results exist at any time, so memory stays bounded.
pub fn ordered<T: Send>(
    count: usize,
    workers: usize,
    make: impl Fn(usize) -> Result<T> + Sync,
    mut sink: impl FnMut(usize, T) -> Result<()>,
) -> Result<()> {
    let workers = workers.clamp(1, count.max(1));
    if workers == 1 {
        return (0..count).try_for_each(|i| sink(i, make(i)?));
    }
    let state = Mutex::new(State { next: 0, taken: 0, ready: BTreeMap::new(), stop: false });
    let changed = Condvar::new();
    let lock = || state.lock().unwrap_or_else(PoisonError::into_inner);
    let work = || loop {
        let i = {
            let mut s = lock();
            while !s.stop && s.next < count && s.next >= s.taken + 2 * workers {
                s = changed.wait(s).unwrap_or_else(PoisonError::into_inner);
            }
            if s.stop || s.next >= count {
                return;
            }
            s.next += 1;
            s.next - 1
        };
        // A panic must reach the sink, which would otherwise wait for this result forever.
        let made = catch_unwind(AssertUnwindSafe(|| make(i)))
            .unwrap_or_else(|_| Err(Error::Pdf("Something in this file could not be processed.".into())));
        lock().ready.insert(i, made);
        changed.notify_all();
    };
    let mut run = || {
        for i in 0..count {
            let value = {
                let mut s = lock();
                loop {
                    if let Some(v) = s.ready.remove(&i) {
                        s.taken = i + 1;
                        break v;
                    }
                    s = changed.wait(s).unwrap_or_else(PoisonError::into_inner);
                }
            };
            changed.notify_all();
            sink(i, value?)?;
        }
        Ok(())
    };
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(work);
        }
        let result = catch_unwind(AssertUnwindSafe(&mut run));
        lock().stop = true;
        changed.notify_all();
        result.unwrap_or_else(|p| std::panic::resume_unwind(p))
    })
}
