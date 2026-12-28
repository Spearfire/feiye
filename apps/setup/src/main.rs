#![windows_subsystem = "windows"]

#[cfg(windows)]
mod window;

fn main() {
    #[cfg(windows)]
    window::run();
}
