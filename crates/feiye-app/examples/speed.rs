//! Times the app through its command table, exactly as the window drives it, and prints a checksum of
//! everything it returned: a faster build has to give the same bytes.
//!
//! `cargo run --release -p feiye-app --example speed -- file.pdf [file.pdf ...]`
//! Sample files come from `bench/corpus.py`. PASSES (3) and FEIYE_ENGINE can be set in the environment.
//! Every pass opens the file afresh. Times are in milliseconds: middle, and the slowest one in twenty.

use feiye_app::{App, Paths, Reply};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Run {
    app: Arc<App>,
    times: Vec<(&'static str, Vec<f64>)>,
    sums: BTreeMap<&'static str, u64>,
}

impl Run {
    /// Runs a command up to the bytes the window would receive.
    fn bytes(&self, command: &str, args: Value) -> Vec<u8> {
        match self.app.dispatch(command, args).unwrap_or_else(|e| panic!("{command}: {e}")) {
            Reply::Json(v) => serde_json::to_vec(&v).unwrap(),
            Reply::Binary(b) => b,
        }
    }
    fn json(&self, command: &str, args: Value) -> Value {
        serde_json::from_slice(&self.bytes(command, args)).unwrap()
    }
    fn note(&mut self, what: &'static str, ms: f64) {
        match self.times.iter_mut().find(|t| t.0 == what) {
            Some(t) => t.1.push(ms),
            None => self.times.push((what, vec![ms])),
        }
    }
    fn time<T>(&mut self, what: &'static str, f: impl FnOnce(&Run) -> T) -> T {
        let t = Instant::now();
        let v = f(self);
        self.note(what, t.elapsed().as_secs_f64() * 1e3);
        v
    }
    fn sum(&mut self, what: &'static str, bytes: &[u8]) {
        let h = self.sums.entry(what).or_insert(0xcbf2_9ce4_8422_2325);
        for c in bytes.chunks(8) {
            let mut w = [0; 8];
            w[..c.len()].copy_from_slice(c);
            *h = (*h ^ u64::from_le_bytes(w)).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(23);
        }
    }
}

const SCALE: f64 = 1.75;

fn page(doc: &Value, page: usize, scale: f64) -> Value {
    json!({ "doc": doc, "page": page, "scale": scale, "turns": 0, "annotations": true })
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let engine = std::env::var_os("FEIYE_ENGINE").map(PathBuf::from).unwrap_or_else(|| {
        root.join("vendor/pdfium").join(if cfg!(windows) { "win-x64/bin/pdfium.dll" } else { "linux-x64/lib/libpdfium.so" })
    });
    let tmp = std::env::temp_dir().join(format!("feiye-speed-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let passes = std::env::var("PASSES").ok().and_then(|p| p.parse().ok()).unwrap_or(3);
    let t = Instant::now();
    let app = App::new(Paths { engine, data: tmp.join("data") }, Box::new(|_, _| {})).unwrap();
    println!("engine start {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    for file in std::env::args().skip(1) {
        let mut r = Run { app: app.clone(), times: vec![], sums: BTreeMap::new() };
        for pass in 0..passes {
            one(&mut r, &file, &tmp, pass == 0);
        }
        println!("\n{file}");
        for (what, times) in &mut r.times {
            times.sort_by(f64::total_cmp);
            let at = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize];
            println!("  {what:<34}{:>10.3}{:>10.3}   n={}", at(0.5), at(0.95), times.len());
        }
        for (what, h) in &r.sums {
            println!("  sum {what:<30}{h:016x}");
        }
    }
    std::fs::remove_dir_all(tmp).unwrap();
}

fn one(r: &mut Run, file: &str, tmp: &std::path::Path, first: bool) {
    // What stands between choosing a file and seeing its first page.
    let doc = r.time("open", |r| {
        let d = r.json("doc.open", json!({ "path": file }))["id"].clone();
        r.json("page.sizes", json!({ "doc": d }));
        r.json("recent.list", json!({}));
        d
    });
    let d = json!({ "doc": doc });
    let count = r.json("page.sizes", d.clone()).as_array().unwrap().len();
    let b = r.time("first page", |r| r.bytes("page.render", page(&doc, 0, SCALE)));
    if first {
        r.sum("pages", &b);
    }
    let details = r.time("boxes, comments, fields, labels", |r| {
        ["page.geometry", "annot.list", "form.list", "page.labels"].map(|c| r.bytes(c, d.clone()))
    });
    if first {
        details.iter().for_each(|b| r.sum("details", b));
    }

    // Leafing through without stopping, then going back.
    let some = count.min(24);
    for p in 1..some {
        let b = r.time("next page, no pause", |r| r.bytes("page.render", page(&doc, p, SCALE)));
        if first {
            r.sum("pages", &b);
        }
    }
    for p in (0..some).rev() {
        let b = r.time("page seen before", |r| r.bytes("page.render", page(&doc, p, SCALE)));
        if first {
            r.sum("pages again", &b);
        }
    }
    // Reading: a glance at each page before turning it.
    for p in some..count.min(some + 12) {
        std::thread::sleep(Duration::from_millis(150));
        let b = r.time("next page, 150 ms glance", |r| r.bytes("page.render", page(&doc, p, SCALE)));
        if first {
            r.sum("pages", &b);
        }
    }
    for z in [2.0, 2.5, 3.0] {
        let b = r.time("zoom step", |r| r.bytes("page.render", page(&doc, 0, z)));
        if first {
            r.sum("zoom", &b);
        }
    }
    let b = r.time("thumbnails, 40", |r| (0..count.min(40)).map(|p| r.bytes("page.render", page(&doc, p, 0.2))).collect::<Vec<_>>());
    if first {
        b.iter().for_each(|b| r.sum("thumbnails", b));
    }

    for p in 0..some {
        let b = r.time("text of a page", |r| r.bytes("page.text", json!({ "doc": doc, "page": p })));
        if first {
            r.sum("text", &b);
        }
    }
    let search = |r: &Run, text: &str| {
        let mut out = vec![];
        for from in (0..count).step_by(25) {
            out.push(r.bytes("search.pages", json!({ "doc": doc, "query": { "text": text }, "from": from, "to": from + 25 })));
        }
        out.concat()
    };
    for (what, text) in [("search, first", "needle"), ("search, another word", "page 7"), ("search, same word", "needle")] {
        let b = r.time(what, |r| search(r, text));
        if first {
            r.sum("search", &b);
        }
    }

    // One comment, up to the changed page being redrawn; then taking it back.
    let shown = |r: &Run, command: &str, args: Value| {
        r.bytes(command, args);
        for c in ["doc.state", "page.geometry", "annot.list", "form.list", "page.labels"] {
            r.bytes(c, d.clone());
        }
        r.bytes("page.render", page(&doc, 0, SCALE))
    };
    for i in 0..5 {
        let y = 700.0 - 40.0 * i as f64;
        let mark = json!([{ "page": 0, "kind": "highlight", "color": "#ffd100", "author": "a", "quads": [[[60, y], [300, y], [60, y - 14.0], [300, y - 14.0]]] }]);
        let b = r.time("add a highlight", |r| shown(r, "annot.add", json!({ "doc": doc, "annots": mark })));
        if first {
            r.sum("edited", &b);
        }
    }
    let save = tmp.join("saved.pdf");
    r.time("save", |r| r.bytes("doc.save", json!({ "doc": doc, "path": save, "copy": true })));
    for _ in 0..5 {
        let b = r.time("undo", |r| shown(r, "doc.undo", d.clone()));
        if first {
            r.sum("undone", &b);
        }
    }

    // Exports: files are compared too.
    let dir = tmp.join("images");
    std::fs::create_dir_all(&dir).unwrap();
    let pages: Vec<usize> = (0..count.min(8)).collect();
    r.time("export 8 pages as PNG, 150 dpi", |r| {
        r.bytes("export.images", json!({ "doc": doc, "dir": dir, "name": "{page}", "format": "png", "pages": pages, "dpi": 150 }))
    });
    if first {
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
        files.sort();
        for f in files {
            let px = image::open(&f).unwrap().to_rgba8();
            r.sum("exported pictures", &px);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    let txt = tmp.join("out.txt");
    r.time("export text, all pages", |r| r.bytes("export.file", json!({ "doc": doc, "path": txt, "format": "txt" })));
    if first {
        let b = std::fs::read(&txt).unwrap();
        r.sum("exported text", &b);
    }
    r.bytes("doc.close", d);
}
