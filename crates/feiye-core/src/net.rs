//! Lockdown: one switch that keeps the whole program off the internet.
//!
//! Whatever is about to go online asks [`check`] first, right where it would connect.

use crate::{Error, Result};
use std::sync::atomic::{AtomicBool, Ordering};

static LOCKED: AtomicBool = AtomicBool::new(false);

pub fn set_lockdown(on: bool) {
    LOCKED.store(on, Ordering::SeqCst);
}
/// Fails while lockdown is on.
pub fn check() -> Result<()> {
    if LOCKED.load(Ordering::SeqCst) { Err(Error::Lockdown) } else { Ok(()) }
}
