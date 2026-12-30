#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod launch;
mod updates;

use parking_lot::Mutex;
use serde_json::Value;
use app_engine::{App, Paths, Reply};
use core_engine::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::ipc::Response;
use tauri::{Emitter, Manager, State, WebviewWindow, WebviewWindowBuilder};

type Engine<'a> = State<'a, Arc<App>>;
struct Launch(Mutex<Option<Vec<PathBuf>>>);
#[derive(Default)]
struct Answered(AtomicBool);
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
#[tauri::command]
fn ready(window: WebviewWindow, files: State<'_, Launch>) -> Vec<PathBuf> {
    let _ = window.show();
    let _ = window.set_focus();
    files.0.lock().take().unwrap_or_default()
}
#[tauri::command]
fn closing(answered: State<'_, Answered>) {
    answered.0.store(true, Ordering::Relaxed);
}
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

fn home(app: &tauri::App) -> tauri::Result<PathBuf> {
    match own_folder(&app.path().home_dir()?) {
        Some(d) => Ok(d),
        None => app.path().app_config_dir(),
    }
}
/// The program's folder, unless it is shared and another Windows account keeps its settings there.
#[cfg(windows)]
fn own_folder(profile: &Path) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let folder = exe.parent()?;
    let settings = folder.join("settings.json");
    let mine = folder.starts_with(profile) || platform_engine::is_mine(if settings.exists() { &settings } else { &exe });
    (mine && writable(folder)).then(|| folder.to_path_buf())
}
#[cfg(not(windows))]
fn own_folder(_: &Path) -> Option<PathBuf> {
    None
}
#[cfg(windows)]
fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!("probe-{}", std::process::id()));
    std::fs::write(&probe, b"").and_then(|()| std::fs::remove_file(&probe)).is_ok()
}
fn move_in(app: &tauri::App, folder: &Path) -> tauri::Result<()> {
    if let Err(e) = app_engine::adopt(folder, &app.path().app_config_dir()?) {
        eprintln!("The settings of an earlier version stay where they were: {e}");
    }
    let cache = app.path().app_local_data_dir()?;
    if !folder.starts_with(&cache) {
        std::thread::spawn(move || std::fs::remove_dir_all(cache));
    }
    Ok(())
}

fn main() {
    platform_engine::guard::harden();
    let context = tauri::generate_context!();
    let updatable = updates::configured(context.config());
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
    if updatable {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
        .invoke_handler(tauri::generate_handler![dispatch, dispatch_bytes, ready, closing, updates::update_check, updates::update_download, updates::update_install])
        .manage(Answered::default())
        .manage(updates::Found::default())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                close_anyway(window);
            }
        })
        .setup(|app| {
            let cwd = std::env::current_dir().unwrap_or_default();
            app.manage(Launch(Mutex::new(Some(launch::files(std::env::args_os().skip(1), &cwd)))));
            let handle = app.handle().clone();
            let folder = home(app)?;
            // A development build must leave the settings of the installed one alone.
            if !cfg!(debug_assertions) {
                move_in(app, &folder)?;
            }
            let data = folder.join("data");
            let dependencies = app.path().resource_dir()?.join("dependencies");
            let library = dependencies.join(apollo_engine::library_name());
            let paths = Paths { library, copies: data.join("engine"), folder, fonts: dependencies.join("fonts") };
            let core = App::new(paths, Box::new(move |name, payload| drop(handle.emit(name, payload))))
                .map_err(|e| format!("Feiye could not start: {e}"))?;
            app.manage(core);
            let config = &app.config().app.windows[0];
            let window = WebviewWindowBuilder::from_config(app, config)?.data_directory(data.join("window")).build()?;
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                let _ = window.show();
            });
            Ok(())
        })
        .run(context)
        .expect("Feiye could not start");
}
