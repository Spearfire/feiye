//! Getting new versions. Nothing else in the shell goes online.

use feiye_core::{net, Error, Result};
use parking_lot::Mutex;
use serde::Serialize;
use std::future::{poll_fn, Future};
use std::pin::pin;
use std::task::Poll;
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The newest version found, and its installer once that has been fetched.
#[derive(Default)]
pub struct Found(Mutex<Option<(Update, Option<Vec<u8>>)>>);

#[derive(Serialize)]
pub struct Offer {
    version: String,
    notes: String,
}

/// Builds without a signing key have no update channel.
pub fn configured(config: &tauri::Config) -> bool {
    config.plugins.0.get("updater").and_then(|u| u["pubkey"].as_str()).is_some_and(|k| !k.is_empty())
}

/// Does `work` unless lockdown is on, and drops it with its connection when lockdown is turned on.
async fn online<T, E>(work: impl Future<Output = std::result::Result<T, E>>, failed: &str) -> Result<T> {
    let lockdown = async {
        loop {
            if let Err(e) = net::check() {
                return e;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let (mut lockdown, mut work) = (pin!(lockdown), pin!(work));
    poll_fn(|cx| match lockdown.as_mut().poll(cx) {
        Poll::Ready(e) => Poll::Ready(Err(e)),
        Poll::Pending => work.as_mut().poll(cx).map_err(|_| Error::Unsupported(failed.into())),
    })
    .await
}

#[tauri::command]
pub async fn update_check(app: AppHandle, found: State<'_, Found>) -> Result<Option<Offer>> {
    if !configured(app.config()) {
        return Err(Error::Unsupported("This build has no update channel.".into()));
    }
    let look = async { app.updater()?.check().await };
    let Some(update) = online(look, "Could not check for updates. Check your connection and try again.").await? else {
        return Ok(None);
    };
    let offer = Offer { version: update.version.clone(), notes: update.body.clone().unwrap_or_default() };
    let mut found = found.0.lock();
    if !matches!(&*found, Some((known, _)) if known.version == update.version) {
        *found = Some((update, None));
    }
    Ok(Some(offer))
}

/// Fetches the version found. Its signature is checked before it is kept.
#[tauri::command]
pub async fn update_download(found: State<'_, Found>, progress: Channel<Option<f64>>) -> Result<()> {
    let failed = "The update could not be downloaded.";
    let update = match &*found.0.lock() {
        Some((_, Some(_))) => return Ok(()),
        Some((update, None)) => update.clone(),
        None => return Err(Error::NotFound(failed.into())),
    };
    let mut done = 0;
    let count = |chunk: usize, total: Option<u64>| {
        done += chunk;
        let _ = progress.send(total.filter(|t| *t > 0).map(|t| done as f64 / t as f64));
    };
    let bytes = online(update.download(count, || {}), failed).await?;
    match &mut *found.0.lock() {
        Some((newest, kept)) if newest.version == update.version => *kept = Some(bytes),
        _ => return Err(Error::NotFound(failed.into())),
    }
    Ok(())
}

/// Starts the installer, which on Windows closes the app. It may go online itself, so not in lockdown.
#[tauri::command]
pub async fn update_install(found: State<'_, Found>) -> Result<()> {
    net::check()?;
    let failed = || Error::Unsupported("The update could not be installed.".into());
    match &*found.0.lock() {
        Some((update, Some(bytes))) => update.install(bytes).map_err(|_| failed()),
        _ => Err(failed()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn lockdown_prevents_and_cuts_off() {
        tauri::async_runtime::block_on(async {
            assert_eq!(online(async { Ok::<_, ()>(1) }, "").await.unwrap(), 1);
            // Turned on while something is under way that would never end by itself.
            let endless = tauri::async_runtime::spawn(online(std::future::pending::<std::result::Result<(), ()>>(), ""));
            tokio::time::sleep(Duration::from_millis(120)).await;
            net::set_lockdown(true);
            let cut = tokio::time::timeout(Duration::from_secs(5), endless).await.expect("cut off").unwrap();
            assert_eq!(cut.unwrap_err().code(), "lockdown");
            // While it is on, nothing even starts.
            let started = AtomicBool::new(false);
            let work = async {
                started.store(true, Ordering::Relaxed);
                Ok::<_, ()>(())
            };
            assert!(online(work, "").await.is_err() && !started.load(Ordering::Relaxed));
            net::set_lockdown(false);
        });
    }
}
