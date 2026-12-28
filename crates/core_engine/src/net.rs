use crate::{Error, Result};
use std::sync::atomic::{AtomicBool, Ordering};

static LOCKED: AtomicBool = AtomicBool::new(false);

pub fn set_lockdown(on: bool) {
    LOCKED.store(on, Ordering::SeqCst);
}
pub fn check() -> Result<()> {
    if LOCKED.load(Ordering::SeqCst) { Err(Error::Lockdown) } else { Ok(()) }
}
