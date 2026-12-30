use super::document::file_name;
use super::{reason, sturdy};
use crate::{App, Job, Registry};
use apollo_engine::{RenderDoc, SearchHit, SearchQuery};
use core_engine::{Error, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Deserialize)]
struct Search {
    dir: PathBuf,
    query: SearchQuery,
    #[serde(default = "yes")]
    deep: bool,
    job: Option<String>,
}
fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct List {
    dir: PathBuf,
    #[serde(default = "yes")]
    deep: bool,
}

#[derive(Serialize)]
struct Hits {
    path: PathBuf,
    name: String,
    /// The folder below the one that is searched, empty for the folder itself.
    folder: String,
    hits: Vec<SearchHit>,
    more: bool,
}
#[derive(Serialize)]
struct Unread {
    path: PathBuf,
    name: String,
    reason: String,
}
#[derive(Serialize, Default)]
struct Found {
    files: Vec<Hits>,
    unread: Vec<Unread>,
    searched: usize,
    total: usize,
    stopped: bool,
}

const MOST_FILES: usize = 100_000;
const MOST_IN_A_FILE: usize = 500;
const MOST_HITS: usize = 20_000;
const WORKERS: usize = 4;

pub fn register(r: &mut Registry) {
    r.json("search.folder", search);
    r.json("folder.list", |_, a: List| pdfs(&a.dir, a.deep, None));
}

fn search(app: &Arc<App>, a: Search) -> Result<Found> {
    a.query.check()?;
    let job = a.job.as_deref().map(|id| app.job(id));
    let files = pdfs(&a.dir, a.deep, job.as_ref())?;
    let found = Mutex::new(Found { total: files.len(), ..Default::default() });
    let (next, hits, stop) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicBool::new(false));
    let work = || {
        while !stop.load(Ordering::Relaxed) {
            let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) else { return };
            let result = one(app, path, &a.query);
            let mut f = found.lock();
            f.searched += 1;
            match result {
                Ok(list) if list.is_empty() => {}
                Ok(mut list) => {
                    let more = list.len() > MOST_IN_A_FILE;
                    list.truncate(MOST_IN_A_FILE);
                    if hits.fetch_add(list.len(), Ordering::Relaxed) + list.len() >= MOST_HITS {
                        stop.store(true, Ordering::Relaxed);
                        f.stopped = f.searched < f.total;
                    }
                    let folder = path.parent().and_then(|p| p.strip_prefix(&a.dir).ok()).map_or_else(String::new, |p| p.display().to_string());
                    f.files.push(Hits { path: path.clone(), name: file_name(path), folder, hits: list, more });
                }
                Err(e) => f.unread.push(Unread { path: path.clone(), name: file_name(path), reason: reason(&e) }),
            }
            if job.as_ref().is_some_and(|j| j.step(f.searched, f.total).is_err()) {
                stop.store(true, Ordering::Relaxed);
                f.stopped = f.searched < f.total;
            }
        }
    };
    std::thread::scope(|s| (0..WORKERS).for_each(|_| drop(s.spawn(work))));
    let mut f = found.into_inner();
    f.files.sort_by(|a, b| (&a.folder, &a.name).cmp(&(&b.folder, &b.name)));
    f.unread.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(f)
}

fn pdfs(dir: &Path, deep: bool, job: Option<&Job>) -> Result<Vec<PathBuf>> {
    let mut out = vec![];
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let list = match std::fs::read_dir(&folder) {
            Ok(l) => l,
            Err(_) if folder == dir => return Err(Error::NotFound(format!("{} cannot be read.", dir.display()))),
            Err(_) => continue,
        };
        for entry in list.flatten() {
            // Links are not followed, so a folder that contains itself cannot keep this going forever.
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() && deep {
                folders.push(path);
            } else if kind.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                out.push(path);
            }
        }
        if out.len() > MOST_FILES {
            return Err(Error::Invalid(format!("There are more than {MOST_FILES} PDFs in this folder. Choose a smaller one.")));
        }
        if let Some(j) = job {
            j.step(0, 0)?;
        }
    }
    out.sort();
    Ok(out)
}

fn one(app: &Arc<App>, path: &Path, query: &SearchQuery) -> Result<Vec<SearchHit>> {
    let open = app.sessions().into_iter().find(|s| s.origin.read().path.as_deref() == Some(path));
    let read = |view: &RenderDoc| {
        let hits = view.search(query, 0..view.page_count(), MOST_IN_A_FILE + 1)?;
        if hits.is_empty() && (0..view.page_count()).all(|p| wordless(view, p)) {
            return Err(Error::Unsupported("It has no text. Scanned pages need text recognition first.".into()));
        }
        Ok(hits)
    };
    sturdy(|| match open {
        Some(s) => read(&s.view()),
        None => read(&app.engine.open(Arc::new(std::fs::read(path)?), None)?),
    })
}

pub fn wordless(view: &RenderDoc, page: usize) -> bool {
    view.text(page).map_or(true, |t| t.chars.iter().all(|c| c.is_whitespace() || *c == '\0'))
}
