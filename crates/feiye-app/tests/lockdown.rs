//! Lockdown holds for the whole program, so it has a test program to itself.

use feiye_app::{App, Paths, Reply};
use serde_json::{json, Value};
use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;

fn code(app: &Arc<App>, command: &str, args: Value) -> &'static str {
    app.dispatch(command, args).map(drop).unwrap_err().code()
}
fn call(app: &Arc<App>, command: &str, args: Value) -> Value {
    match app.dispatch(command, args) {
        Ok(Reply::Json(v)) => v,
        Ok(_) => Value::Null,
        Err(e) => panic!("{command}: {e}"),
    }
}

#[test]
fn nothing_goes_online_in_lockdown() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("feiye-lockdown-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let sub = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
    let engine = root.join("vendor/pdfium").join(sub).join(feiye_render::library_name());
    let start = || App::new(Paths { engine: engine.clone(), data: dir.join("data") }, Box::new(|_, _| {})).unwrap();
    let path = |f: &str| dir.join(f).display().to_string();

    call(&start(), "settings.set", json!({ "lockdown": true }));
    feiye_core::net::set_lockdown(false);
    // It is back as soon as the app is, before anything else happens.
    let app = start();

    // Stands in for the internet and counts who calls.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    let doc = call(&app, "doc.open", json!({ "path": root.join("tests/fixtures/report.pdf") }))["id"].clone();
    let id = call(&app, "sign.create_identity", json!({ "name": "Kari", "path": path("kari.p12"), "password": "secret-1", "bits": 256 }))["id"].clone();
    let stamp = json!({ "doc": doc, "path": path("stamped.pdf"), "url": url });
    let mut sign = json!({ "doc": doc, "identity": id, "password": "secret-1", "path": path("signed.pdf"), "timestamp_url": url });

    assert_eq!(code(&app, "sign.timestamp", stamp.clone()), "lockdown");
    assert_eq!(code(&app, "sign.apply", sign.clone()), "lockdown");
    assert_eq!(code(&app, "platform.open_url", json!({ "url": "https://example.com/" })), "lockdown");
    assert!(server.accept().is_err(), "nobody called");
    assert!(!dir.join("stamped.pdf").exists() && !dir.join("signed.pdf").exists());
    // Signing itself needs nobody.
    sign.as_object_mut().unwrap().remove("timestamp_url");
    call(&app, "sign.apply", sign);

    call(&app, "settings.set", json!({ "lockdown": false }));
    // Hangs up on the first caller, who is then told that the server cannot be used.
    server.set_nonblocking(false).unwrap();
    let called = std::thread::spawn(move || server.accept().map(drop).is_ok());
    assert_eq!(code(&app, "sign.timestamp", stamp), "signature");
    assert!(called.join().unwrap(), "allowed again");
    let _ = std::fs::remove_dir_all(dir);
}
