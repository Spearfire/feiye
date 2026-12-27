//! Desktop shell. It opens a window, hands commands to `feiye-app`, and passes on files the
//! system asks us to open. Nothing here knows what a PDF is.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod launch;

use parking_lot::Mutex;
use serde_json::Value;
use feiye_app::{App, Paths, Reply};
use feiye_core::Error;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

type Engine<'a> = State<'a, Arc<App>>;
/// Files to open, kept until the interface asks for them. `None` once it listens itself.
struct Launch(Mutex<Option<Vec<PathBuf>>>);
/// The interface has answered the last wish to close the window.
#[derive(Default)]
struct Answered(AtomicBool);
/// Long enough for a busy page, short enough for somebody who wants to leave.
const PATIENCE: Duration = Duration::from_secs(5);

async fn run(app: Arc<App>, command: String, args: Value) -> Result<Reply, Error> {
    // Document work blocks, so it never runs on the thread that drives the window.
    tauri::async_runtime::spawn_blocking(move || app.dispatch(&command, args))
        .await
        .unwrap_or_else(|_| Err(Error::Invalid("Something went wrong inside the app. Your file was not changed.".into())))
}
#[tauri::command]
async fn dispatch(app: Engine<'_>, command: String, args: Value) -> Result<Value, Error> {
    match run(app.inner().clone(), command, args).await? {
        Reply::Json(v) => Ok(v),
        Reply::Binary(_) => Err(Error::Invalid("This command returns binary data.".into())),
    }
}
#[tauri::command]
async fn dispatch_bytes(app: Engine<'_>, command: String, args: Value) -> Result<Response, Error> {
    match run(app.inner().clone(), command, args).await? {
        Reply::Binary(b) => Ok(Response::new(b)),
        Reply::Json(_) => Err(Error::Invalid("This command does not return binary data.".into())),
    }
}
/// The interface has painted: show the window and hand over files to open.
#[tauri::command]
fn ready(window: WebviewWindow, files: State<'_, Launch>) -> Vec<PathBuf> {
    let _ = window.show();
    let _ = window.set_focus();
    files.0.lock().take().unwrap_or_default()
}
/// The interface is about to ask what should happen to unsaved changes.
#[tauri::command]
fn closing(answered: State<'_, Answered>) {
    answered.0.store(true, Ordering::Relaxed);
}
/// The close button works even when the interface no longer does. Unsaved work is offered again
/// at the next start.
fn close_anyway(window: &tauri::Window) {
    let window = window.clone();
    window.state::<Answered>().0.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        std::thread::sleep(PATIENCE);
        if !window.state::<Answered>().0.load(Ordering::Relaxed) {
            let _ = window.destroy();
        }
    });
}
/// Builds without a signing key have no update channel.
#[tauri::command]
fn updates_configured(app: AppHandle) -> bool {
    has_update_key(app.config())
}
fn has_update_key(config: &tauri::Config) -> bool {
    config.plugins.0.get("updater").and_then(|u| u["pubkey"].as_str()).is_some_and(|k| !k.is_empty())
}

fn engine_path(app: &tauri::App) -> PathBuf {
    let name = if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    };
    let beside_exe = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(name)));
    let bundled = app.path().resource_dir().ok().map(|d| d.join(name));
    bundled.into_iter().chain(beside_exe).find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(name))
}

fn main() {
    let context = tauri::generate_context!();
    let updates = has_update_key(context.config());
    let mut builder = tauri::Builder::default()
        // Must be registered first: a second launch hands over its files and exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            let files = launch::files(args.into_iter().skip(1).map(Into::into), cwd.as_ref());
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
            if files.is_empty() {
                return;
            }
            if let Some(waiting) = app.try_state::<Launch>() {
                if let Some(list) = &mut *waiting.0.lock() {
                    return list.extend(files);
                }
            }
            let _ = app.emit("open-files", files);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init());
    if updates {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
        .invoke_handler(tauri::generate_handler![dispatch, dispatch_bytes, ready, closing, updates_configured])
        .manage(Answered::default())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                close_anyway(window);
            }
        })
        .setup(|app| {
            let cwd = std::env::current_dir().unwrap_or_default();
            app.manage(Launch(Mutex::new(Some(launch::files(std::env::args_os().skip(1), &cwd)))));
            let handle = app.handle().clone();
            let paths = Paths { engine: engine_path(app), data: app.path().app_config_dir()? };
            let core = App::new(paths, Box::new(move |name, payload| drop(handle.emit(name, payload))))
                .map_err(|e| format!("Feiye could not start: {e}"))?;
            app.manage(core);
            // The window stays hidden until it has something to show, but never for long.
            if let Some(w) = app.get_webview_window("main") {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(3));
                    let _ = w.show();
                });
            }
            Ok(())
        })
        .run(context)
        .expect("Feiye could not start");
}
