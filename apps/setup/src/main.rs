//! Always installs the newest version, so this program itself never needs a new one.
#![windows_subsystem = "windows"]

#[cfg(windows)]
mod window;

fn main() {
    #[cfg(windows)]
    window::run();
}
