use super::{convert, named};
use crate::session::State;
use crate::{App, Permission, Registry};
use apollo_engine::{RenderDoc, RenderOptions};
use atlas_engine::WorkingDoc;
use core_engine::{Error, Result};
use mercury_engine::{create, optimize};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use vulcan_engine::{pages, selection, Source};

const LOOK_DPI: f64 = 110.0;
const LOOK_SIDE: f64 = 1800.0;
/// Fine enough to leave every scan as sharp as it came.
const KEEP_DPI: f64 = 1200.0;
const QUALITY: u8 = 85;

#[derive(Deserialize)]
struct Scan {
    /// The document the pages go into. Without one they become a new document.
    doc: Option<u32>,
    #[serde(default)]
    at: usize,
    #[serde(default)]
    straighten: bool,
    job: Option<String>,
}
#[derive(Serialize)]
struct Scanned {
    pages: usize,
    doc: Option<State>,
}
#[derive(Deserialize)]
struct Straighten {
    doc: u32,
    pages: Option<Vec<usize>>,
    job: Option<String>,
}

pub fn register(r: &mut Registry) {
    r.json("scan.run", |app, a: Scan| {
        let folder = std::env::temp_dir().join(format!("feiye-scan-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let out = platform_engine::scan(&folder).and_then(|files| keep(app, a, &files));
        let _ = std::fs::remove_dir_all(&folder);
        out
    });
    r.json("page.straighten", |app, a: Straighten| {
        let s = app.session(a.doc)?;
        s.require(Permission::Modify)?;
        let (revision, view) = s.work(|w| Ok((w.revision(), s.view())))?;
        let which = selection(a.pages.as_deref(), view.page_count())?;
        let turns = leaning(&view, &which, &convert::track(app, &a.job))?;
        if turns.is_empty() {
            return Ok(0);
        }
        s.with_work(Permission::Modify, |w| {
            if w.revision() != revision {
                return Err(Error::Invalid("The document was changed in the meantime. Please try again.".into()));
            }
            let list: Vec<_> = turns.iter().map(|t| t.0).collect();
            w.edit(&format!("Straighten {}", named::pages(&list, view.page_count())), |tx| pages::straighten(tx, &turns))
        })?;
        Ok(turns.len())
    });
}

fn keep(app: &Arc<App>, a: Scan, files: &[PathBuf]) -> Result<Scanned> {
    if files.is_empty() {
        return Ok(Scanned { pages: 0, doc: None });
    }
    let bytes = assemble(app, files, a.straighten, &convert::track(app, &a.job))?;
    let Some(doc) = a.doc else {
        let s = convert::open_new(app, Some(&PathBuf::from("Scan")), bytes)?;
        return Ok(Scanned { pages: s.page_count, doc: Some(s) });
    };
    let mut other = WorkingDoc::open(bytes, None)?;
    let source = Source::new(other.doc()?);
    let which: Vec<usize> = (0..source.pages.len()).collect();
    let label = format!("Insert {} at Page {}", named::counted(which.len(), "Scanned Page"), a.at + 1);
    let pages = app.session(doc)?.edit(Permission::Assemble, &label, |tx| pages::insert(tx, a.at, &source, &which))?;
    Ok(Scanned { pages, doc: None })
}

fn assemble(app: &Arc<App>, files: &[PathBuf], straighten: bool, progress: &dyn Fn(usize, usize) -> Result<()>) -> Result<Vec<u8>> {
    let raw = create::from_images(files, &create::ImagePages::default(), &|_, _| Ok(()))?;
    let mut doc = WorkingDoc::open(raw, None)?;
    if straighten {
        let view = app.engine.open(doc.bytes(), None)?;
        let turns = leaning(&view, &(0..view.page_count()).collect::<Vec<_>>(), progress)?;
        doc.edit("Straighten", |tx| pages::straighten(tx, &turns))?;
    }
    let settings = optimize::Settings { image_dpi: KEEP_DPI, image_quality: QUALITY, gray: false, remove_thumbnails: false, remove_unused: false };
    optimize::run(&app.engine, doc.doc()?.clone(), &settings, &|_, _| progress(files.len(), files.len()))
}

/// The pages that lean, and by how many degrees clockwise.
fn leaning(view: &RenderDoc, which: &[usize], progress: &dyn Fn(usize, usize) -> Result<()>) -> Result<Vec<(usize, f64)>> {
    let mut out = vec![];
    for (i, &page) in which.iter().enumerate() {
        progress(i, which.len())?;
        let (w, h) = view.page_size(page)?;
        let scale = (LOOK_DPI / 72.0).min(LOOK_SIDE / w.max(h));
        let b = view.render(page, &RenderOptions { scale, annotations: false, grayscale: true, ..Default::default() })?;
        let gray: Vec<u8> = b.data.chunks_exact(4).map(|p| p[0]).collect();
        let angle = apollo_engine::skew(&gray, b.width as usize, b.height as usize);
        if angle != 0.0 {
            out.push((page, angle));
        }
    }
    progress(which.len(), which.len())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paths;
    use atlas_engine::structure as st;
    use std::path::Path;

    /// A gray page of "text" that leans clockwise, as a scanner would save it.
    fn crooked(path: &Path, angle: f64) {
        let (w, h) = (1240u32, 1754u32);
        let (sin, cos) = angle.to_radians().sin_cos();
        let picture = image::GrayImage::from_fn(w, h, |x, y| {
            let (dx, dy) = (x as f64 - w as f64 / 2.0, y as f64 - h as f64 / 2.0);
            let (u, v) = (dx * cos + dy * sin, dy * cos - dx * sin);
            let ink = u.abs() < 500.0 && v.abs() < 700.0 && v.rem_euclid(36.0) < 13.0 && (u + v.div_euclid(36.0) * 9.0).rem_euclid(17.0) < 11.0;
            image::Luma([if ink { 25 } else { 238 + ((x * 7 + y * 13) % 9) as u8 }])
        });
        picture.save(path).unwrap();
    }

    #[test]
    fn scanned_pages_are_straightened_and_kept_small() {
        let dir = std::env::temp_dir().join(format!("scan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = [dir.join("Scan.bmp"), dir.join("Scan 2.bmp")];
        crooked(&files[0], 3.2);
        crooked(&files[1], 0.0);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let sub = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        let library = root.join("vendor/pdfium").join(sub).join(apollo_engine::library_name());
        let paths = Paths { library, copies: std::env::current_exe().unwrap().with_file_name("engine"), folder: dir.clone(), fonts: root.join("apps/desktop/src-tauri/fonts") };
        let app = App::new(paths, Box::new(|_, _| {})).unwrap();
        let quiet = |_: usize, _: usize| Ok(());
        let lean = |bytes: &[u8]| {
            let view = app.engine.open(Arc::new(bytes.to_vec()), None).unwrap();
            leaning(&view, &[0, 1], &quiet).unwrap()
        };
        let raw = assemble(&app, &files, false, &quiet).unwrap();
        let found = lean(&raw);
        assert!(found.len() == 1 && (found[0].1 - 3.2).abs() < 0.1, "{found:?}");

        let straight = assemble(&app, &files, true, &quiet).unwrap();
        assert_eq!(lean(&straight), []);
        assert!(straight.len() < 1_600_000, "{} bytes", straight.len());
        let mut doc = WorkingDoc::open(straight, None).unwrap();
        assert_eq!(st::pages(doc.doc().unwrap()).len(), 2);

        let made = keep(&app, Scan { doc: None, at: 0, straighten: true, job: None }, &files).unwrap();
        let id = made.doc.unwrap().id;
        let more = keep(&app, Scan { doc: Some(id), at: 1, straighten: false, job: None }, &files).unwrap();
        assert_eq!((made.pages, more.pages, app.session(id).unwrap().state().page_count), (2, 2, 4));
        assert_eq!(keep(&app, Scan { doc: None, at: 0, straighten: true, job: None }, &[]).unwrap().pages, 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
