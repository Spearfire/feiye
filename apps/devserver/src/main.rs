//! `feiye-devserver [ui-dist-dir] [port]`: the real engine behind a browser tab.
//! Development only: it binds to localhost and is never shipped.

use serde_json::{json, Value};
use feiye_app::{App, Paths, Reply};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::io::Write;
use tiny_http::{Method, Server};

fn main() {
    let mut args = std::env::args().skip(1);
    let dist = PathBuf::from(args.next().unwrap_or_else(|| "apps/desktop/dist".into()));
    let port = args.next().unwrap_or_else(|| "4317".into());
    let engine = std::env::var_os("FEIYE_ENGINE").map(PathBuf::from).unwrap_or_else(|| {
        let dir = if cfg!(windows) { "win-x64/bin/pdfium.dll" } else { "linux-x64/lib/libpdfium.so" };
        Path::new("vendor/pdfium").join(dir)
    });
    let data = std::env::var_os("FEIYE_DATA").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("feiye-dev"));
    let events: Arc<Mutex<Vec<Value>>> = Default::default();
    let sink = events.clone();
    let app = App::new(
        Paths { engine, data },
        Box::new(move |name, payload| sink.lock().unwrap().push(json!({ "event": name, "payload": payload }))),
    )
    .expect("engine");
    let server = Arc::new(Server::http(format!("127.0.0.1:{port}")).expect("port"));
    println!("http://127.0.0.1:{port}");
    let workers: Vec<_> = (0..8)
        .map(|_| {
            let (server, app, events, dist) = (server.clone(), app.clone(), events.clone(), dist.clone());
            std::thread::spawn(move || {
                while let Ok(rq) = server.recv() {
                    handle(rq, &app, &events, &dist);
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
}

/// Head and body leave in one piece. Sent one after the other, the body waits up to 40 ms for the
/// browser to confirm the head, which the real window's channel never does.
fn reply(rq: tiny_http::Request, status: u16, mime: &str, body: Vec<u8>) {
    let mut out = format!("HTTP/1.1 {status} -\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(&body);
    let mut w = rq.into_writer();
    let _ = w.write_all(&out).and_then(|_| w.flush());
}

fn handle(mut rq: tiny_http::Request, app: &Arc<App>, events: &Mutex<Vec<Value>>, dist: &Path) {
    let url = rq.url().split('?').next().unwrap_or("/").to_string();
    if url == "/events" {
        let list = std::mem::take(&mut *events.lock().unwrap());
        return reply(rq, 200, "application/json", serde_json::to_vec(&list).unwrap());
    }
    if let (Method::Post, Some(cmd)) = (rq.method(), url.strip_prefix("/cmd/")) {
        let mut body = String::new();
        let _ = rq.as_reader().read_to_string(&mut body);
        let args = serde_json::from_str(&body).unwrap_or(Value::Null);
        return match app.dispatch(cmd, args) {
            Ok(Reply::Json(v)) => reply(rq, 200, "application/json", serde_json::to_vec(&v).unwrap()),
            Ok(Reply::Binary(b)) => reply(rq, 200, "application/octet-stream", b),
            Err(e) => reply(rq, 422, "application/json", serde_json::to_vec(&e).unwrap()),
        };
    }
    let rel = url.trim_start_matches('/');
    let file = dist.join(if rel.is_empty() || rel.contains("..") { "index.html" } else { rel });
    let mime = match file.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    match std::fs::read(&file) {
        Ok(b) => reply(rq, 200, mime, b),
        Err(_) => reply(rq, 404, "text/plain", b"not found".to_vec()),
    }
}
