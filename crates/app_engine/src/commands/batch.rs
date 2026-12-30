use super::convert::HIDDEN;
use super::document::file_name;
use super::finish_for_disk;
use crate::{write_atomic, App, Job, Origin, Permission, Registry, Reply, Session};
use core_engine::{Error, Result};
use atlas_engine::{structure as st, SaveStyle};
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
    #[serde(default)]
    name: String,
    #[serde(default = "pdf")]
    format: String,
    #[serde(default)]
    options: Value,
    job: Option<String>,
}
#[derive(Deserialize)]
pub(super) struct Input {
    pub path: Option<PathBuf>,
    pub doc: Option<u32>,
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
    bates: Option<[String; 2]>,
    /// How many matches were redacted.
    redacted: Option<u64>,
    note: Option<String>,
    error: Option<String>,
}
fn pdf() -> String {
    "pdf".into()
}

const STEPS: [&str; 11] = [
    "page.straighten", "redact.matches", "decor.header_footer", "decor.watermark", "decor.background", "decor.bates", "ocr.run", "annot.flatten",
    "sanitize.apply", "optimize.run", "security.set",
];
const IMAGES: [&str; 5] = ["png", "jpg", "tiff", "webp", "bmp"];

pub fn register(r: &mut Registry) {
    r.json("batch.run", run);
}

pub(super) struct Hidden<'a>(&'a App, pub Arc<Session>);
impl<'a> Hidden<'a> {
    pub fn open(app: &'a Arc<App>, f: &Input) -> Result<Hidden<'a>> {
        Ok(Hidden(app, open(app, f)?))
    }
}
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
    let password = super::security::unlock(app, &bytes, f.password.as_deref())?;
    app.add_session(|id| Session::open(id, app.engine.clone(), origin, bytes, password.as_deref()))
}

fn one(app: &Arc<App>, a: &Batch, file: &Input, next: &mut u64, o: &mut Outcome, tick: &dyn Fn() -> Result<()>) -> Result<()> {
    let hidden = Hidden::open(app, file)?;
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
        if let ("redact.matches", Reply::Json(done)) = (step.command.as_str(), app.dispatch(&step.command, args)?) {
            o.redacted = done["matches"].as_u64();
            o.note = match done["wordless"].as_u64() {
                Some(1) => Some("One page has no text that can be searched. Check it yourself.".into()),
                Some(n) if n > 1 => Some(format!("{n} pages have no text that can be searched. Check them yourself.")),
                _ if o.redacted > Some(0) => None,
                _ => o.note.take(),
            };
        }
    }
    tick()?;
    o.files = write(app, a, s, o.bates.as_ref().map(|b| b[0].as_str()))?;
    *next = after;
    Ok(())
}

fn write(app: &Arc<App>, a: &Batch, s: &Session, bates: Option<&str>) -> Result<Vec<PathBuf>> {
    let name = s.origin.read().name.clone();
    let stem = Path::new(&name).file_stem().map_or(name.clone(), |n| n.to_string_lossy().into_owned());
    let pattern = if a.name.trim().is_empty() { "{name}" } else { &a.name };
    let stem = mercury_engine::file_name(&pattern.replace("{bates}", bates.unwrap_or_default()), &stem)?;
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

fn paths(r: Reply) -> Result<Vec<PathBuf>> {
    match r {
        Reply::Json(v) => serde_json::from_value(v).map_err(|e| Error::Invalid(e.to_string())),
        Reply::Binary(_) => Ok(vec![]),
    }
}

fn free(dir: &Path, stem: &str, ext: &str) -> Result<PathBuf> {
    (1..100_000)
        .map(|n| dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") }))
        .find(|p| !p.exists())
        .ok_or_else(|| Error::Invalid(format!("There are already too many files called {stem} in that folder.")))
}

fn redactions(d: &atlas_engine::lopdf::Document) -> usize {
    st::pages(d)
        .into_iter()
        .filter_map(|p| d.get_dictionary(p).ok())
        .flat_map(|p| st::array(d, p, "Annots").into_iter().flatten())
        .filter(|a| st::as_dict(st::resolve(d, a)).is_some_and(|a| st::name(d, a, "Subtype").as_deref() == Some("Redact")))
        .count()
}
