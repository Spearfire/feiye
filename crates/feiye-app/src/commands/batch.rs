//! The same steps on many files. Each file is opened out of sight, changed with the ordinary
//! commands and written as a new file; originals and open documents stay as they are.

use super::convert::HIDDEN;
use super::document::file_name;
use super::finish_for_disk;
use crate::{write_atomic, App, Job, Origin, Permission, Registry, Session};
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, SaveStyle};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Deserialize)]
struct Batch {
    files: Vec<Input>,
    #[serde(default)]
    steps: Vec<Step>,
    dir: PathBuf,
    /// `{name}` is the original name, `{bates}` the first Bates number in the file.
    #[serde(default)]
    name: String,
    /// "pdf", or any format of `export.file` and `export.images`.
    #[serde(default = "pdf")]
    format: String,
    /// Options for that format.
    #[serde(default)]
    options: Value,
    job: Option<String>,
}
#[derive(Deserialize)]
struct Input {
    path: Option<PathBuf>,
    /// An open document, as it is on screen.
    doc: Option<u32>,
    password: Option<String>,
}
#[derive(Deserialize)]
struct Step {
    command: String,
    #[serde(default)]
    args: Value,
}
#[derive(Serialize, Default)]
struct Outcome {
    name: String,
    files: Vec<PathBuf>,
    /// First and last Bates number.
    bates: Option<[String; 2]>,
    /// Something to know about a file that worked.
    note: Option<String>,
    /// Why this file was left out. The others go on.
    error: Option<String>,
}
fn pdf() -> String {
    "pdf".into()
}

const STEPS: [&str; 9] = [
    "decor.header_footer", "decor.watermark", "decor.background", "decor.bates", "ocr.run", "annot.flatten", "sanitize.apply",
    "optimize.run", "security.set",
];
const IMAGES: [&str; 5] = ["png", "jpg", "tiff", "webp", "bmp"];

pub fn register(r: &mut Registry) {
    r.json("batch.run", run);
}

/// Closes the hidden document however its turn ends.
struct Hidden<'a>(&'a App, Arc<Session>);
impl Drop for Hidden<'_> {
    fn drop(&mut self) {
        self.0.close_session(self.1.id);
    }
}

fn run(app: &Arc<App>, a: Batch) -> Result<Vec<Outcome>> {
    if a.files.is_empty() {
        return Err(Error::Invalid("Choose at least one file.".into()));
    }
    if let Some(s) = a.steps.iter().find(|s| !STEPS.contains(&s.command.as_str())) {
        return Err(Error::Unsupported(format!("{} cannot be part of a batch.", s.command)));
    }
    std::fs::create_dir_all(&a.dir)?;
    let job = a.job.as_deref().map(|id| app.job(id));
    let mut next = a.steps.iter().find(|s| s.command == "decor.bates").map_or(1, |s| s.args["start"].as_u64().unwrap_or(1));
    let mut out = vec![];
    for (i, file) in a.files.iter().enumerate() {
        step(&job, i, a.files.len())?;
        let mut o = Outcome { name: file.path.as_deref().map_or_else(String::new, file_name), ..Default::default() };
        match one(app, &a, file, &mut next, &mut o, &|| step(&job, i, a.files.len())) {
            Ok(()) => {}
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            // One bad file must not cost the user the rest of the pile.
            Err(e) => o.error = Some(e.to_string()),
        }
        out.push(o);
    }
    step(&job, a.files.len(), a.files.len())?;
    Ok(out)
}

fn step(job: &Option<Job>, done: usize, total: usize) -> Result<()> {
    job.as_ref().map_or(Ok(()), |j| j.step(done, total))
}

fn open(app: &Arc<App>, f: &Input) -> Result<Arc<Session>> {
    // A file that is open counts as it is on screen, like everywhere else.
    let shown = match f.doc {
        Some(id) => Some(app.session(id)?),
        None => app.sessions().into_iter().find(|s| f.path.is_some() && s.origin.read().path == f.path),
    };
    if let Some(s) = shown {
        let name = s.origin.read().name.clone();
        let (bytes, security) = s.work(|w| Ok((w.bytes(), w.security().cloned())))?;
        let copy = app.add_session(|id| {
            Session::open(id, app.engine.clone(), Origin { name, path: None }, bytes.to_vec(), None)
        })?;
        copy.work(|w| {
            w.set_security(security);
            Ok(())
        })?;
        return Ok(copy);
    }
    let path = f.path.as_ref().ok_or_else(|| Error::Invalid("Choose a file.".into()))?;
    let bytes = std::fs::read(path)?;
    let origin = Origin { name: file_name(path), path: None };
    app.add_session(|id| Session::open(id, app.engine.clone(), origin, bytes, f.password.as_deref()))
}

fn one(app: &Arc<App>, a: &Batch, file: &Input, next: &mut u64, o: &mut Outcome, tick: &dyn Fn() -> Result<()>) -> Result<()> {
    let hidden = Hidden(app, open(app, file)?);
    let s = &hidden.1;
    o.name = s.origin.read().name.clone();
    let view = s.view();
    if !(0..view.page_count()).any(|p| view.text(p).is_ok()) {
        return Err(Error::Pdf("The file is damaged. None of its pages can be read.".into()));
    }
    let (signed, marks) = s.read(|d| Ok((st::is_signed(d), redactions(d))))?;
    if signed && !a.steps.is_empty() && a.format == "pdf" {
        return Err(Error::Invalid("This document is signed, and changing it would break the signature.".into()));
    }
    if marks > 0 {
        o.note = Some("It has areas marked for redaction that are not applied. What is under them can still be read.".into());
    }
    let mut after = *next;
    for step in &a.steps {
        tick()?;
        let mut args = if step.args.is_object() { step.args.clone() } else { json!({}) };
        args["doc"] = json!(s.id);
        match step.command.as_str() {
            "decor.bates" => {
                args["start"] = json!(*next);
                after = *next + s.view().page_count() as u64;
                let number = |n: u64| {
                    let text = |k: &str| args[k].as_str().unwrap_or_default().to_string();
                    let digits = args["digits"].as_u64().unwrap_or(6) as usize;
                    format!("{}{n:0digits$}{}", text("prefix"), text("suffix"))
                };
                o.bates = Some([number(*next), number(after - 1)]);
            }
            "sanitize.apply" if args["items"].is_null() => args["items"] = json!(HIDDEN),
            _ => {}
        }
        app.dispatch(&step.command, args)?;
    }
    tick()?;
    o.files = write(app, a, s, o.bates.as_ref().map(|b| b[0].as_str()))?;
    // Only a file that was really written uses up its numbers.
    *next = after;
    Ok(())
}

fn write(app: &Arc<App>, a: &Batch, s: &Session, bates: Option<&str>) -> Result<Vec<PathBuf>> {
    let name = s.origin.read().name.clone();
    let stem = Path::new(&name).file_stem().map_or(name.clone(), |n| n.to_string_lossy().into_owned());
    let pattern = if a.name.trim().is_empty() { "{name}" } else { &a.name };
    let stem = feiye_convert::file_name(&pattern.replace("{bates}", bates.unwrap_or_default()), &stem)?;
    let mut args = if a.options.is_object() { a.options.clone() } else { json!({}) };
    args["doc"] = json!(s.id);
    if IMAGES.contains(&a.format.as_str()) {
        args["dir"] = json!(a.dir);
        args["name"] = json!(if s.view().page_count() > 1 { format!("{stem} {{page}}") } else { stem });
        args["format"] = json!(a.format);
        return paths(app.dispatch("export.images", args)?);
    }
    let ext = if a.format.starts_with("pdf") { "pdf" } else { &a.format };
    let path = free(&a.dir, &stem, ext)?;
    if a.format == "pdf" {
        s.require(Permission::Print)?;
        let bytes = s.work(|w| {
            let style = if st::is_signed(w.doc()?) { SaveStyle::Incremental } else { SaveStyle::Compact };
            finish_for_disk(w, style)
        })?;
        write_atomic(&path, &bytes)?;
        return Ok(vec![path]);
    }
    let request = json!({ "doc": s.id, "path": path, "format": a.format, "options": a.options });
    paths(app.dispatch("export.file", request)?)
}

fn paths(r: crate::Reply) -> Result<Vec<PathBuf>> {
    match r {
        crate::Reply::Json(v) => serde_json::from_value(v).map_err(|e| Error::Invalid(e.to_string())),
        crate::Reply::Binary(_) => Ok(vec![]),
    }
}

/// A name nothing has yet: a batch never writes over a file.
fn free(dir: &Path, stem: &str, ext: &str) -> Result<PathBuf> {
    (1..100_000)
        .map(|n| dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") }))
        .find(|p| !p.exists())
        .ok_or_else(|| Error::Invalid(format!("There are already too many files called {stem} in that folder.")))
}

fn redactions(d: &feiye_doc::lopdf::Document) -> usize {
    st::pages(d)
        .into_iter()
        .filter_map(|p| d.get_dictionary(p).ok())
        .flat_map(|p| st::array(d, p, "Annots").into_iter().flatten())
        .filter(|a| st::as_dict(st::resolve(d, a)).is_some_and(|a| st::name(d, a, "Subtype").as_deref() == Some("Redact")))
        .count()
}
