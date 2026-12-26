//! Exporting, optimising, creating and comparing.
//!
//! Long jobs work on a copy of the document, so the session stays usable meanwhile.

use super::document::Doc;
use crate::session::State;
use crate::{App, Job, Origin, Permission, Registry, Session};
use serde::{Deserialize, Serialize};
use feiye_content::{Family, Font};
use feiye_convert::export::{self, Format};
use feiye_convert::{compare, create, optimize, ImageColor, ImageExport, ImageFormat};
use feiye_core::{Error, Result};
use feiye_doc::lopdf::Document;
use feiye_doc::{structure as st, WorkingDoc};
use feiye_render::RenderDoc;
use feiye_security::protect;
use std::path::PathBuf;
use std::sync::Arc;

type Pages = Option<Vec<usize>>;

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct Images {
    doc: u32,
    dir: PathBuf,
    #[serde(default)]
    name: String,
    format: ImageFormat,
    pages: Pages,
    dpi: Option<f64>,
    #[serde(default)]
    color: ImageColor,
    quality: Option<u8>,
    #[serde(default)]
    multipage: bool,
    #[serde(default)]
    transparent: bool,
    #[serde(default = "yes")]
    annotations: bool,
    job: Option<String>,
}
#[derive(Deserialize)]
struct File {
    doc: u32,
    path: PathBuf,
    format: Format,
    pages: Pages,
    options: Option<export::Options>,
    job: Option<String>,
}
/// A new PDF made from this one. The open document stays as it is.
#[derive(Deserialize)]
struct Pdf {
    doc: u32,
    path: PathBuf,
    pages: Pages,
    /// "1.4" to "2.0"; the document's own version without it.
    version: Option<String>,
    #[serde(default)]
    flatten: bool,
    #[serde(default)]
    sanitize: bool,
    #[serde(default)]
    reduce: bool,
    protect: Option<protect::Request>,
    job: Option<String>,
}
#[derive(Deserialize)]
struct Extract {
    doc: u32,
    dir: PathBuf,
    pages: Pages,
    min_size: Option<u32>,
    job: Option<String>,
}
#[derive(Deserialize)]
struct Optimize {
    doc: u32,
    preset: Option<optimize::Preset>,
    image_dpi: Option<f64>,
    image_quality: Option<u8>,
    #[serde(default)]
    gray: bool,
    #[serde(default = "yes")]
    remove_thumbnails: bool,
    #[serde(default = "yes")]
    remove_unused: bool,
    #[serde(default)]
    flatten_forms: bool,
    job: Option<String>,
}
#[derive(Serialize)]
struct Sizes {
    before: usize,
    after: usize,
}
#[derive(Deserialize)]
struct FromImages {
    paths: Vec<PathBuf>,
    #[serde(default)]
    page: create::PageSize,
    #[serde(default)]
    orientation: create::Orientation,
    #[serde(default)]
    margin: f64,
    #[serde(default)]
    fit: create::Fit,
}
#[derive(Deserialize)]
struct FromText {
    path: PathBuf,
    font: Option<Font>,
    size: Option<f64>,
}
#[derive(Deserialize)]
struct Compare {
    a: u32,
    b: u32,
    #[serde(default)]
    mode: compare::Mode,
    job: Option<String>,
}

pub fn register(r: &mut Registry) {
    r.json("export.images", images);
    r.json("export.file", file);
    r.json("export.pdf", pdf);
    r.json("export.extract_images", extract);
    r.json("optimize.audit", |app, a: Doc| {
        app.session(a.doc)?.work(|w| {
            let size = w.bytes().len() as u64;
            Ok(optimize::audit(w.doc()?, size))
        })
    });
    r.json("optimize.run", run_optimizer);
    r.json("create.from_images", |app, a: FromImages| {
        let o = create::ImagePages { page: a.page, orientation: a.orientation, margin: a.margin, fit: a.fit };
        let bytes = create::from_images(&a.paths, &o)?;
        open_new(app, a.paths.first(), bytes)
    });
    r.json("create.from_text", |app, a: FromText| {
        // Plain text is usually aligned with spaces, which needs a fixed-width font.
        let font = a.font.unwrap_or(Font { family: Family::Mono, ..Font::SANS });
        let bytes = create::from_text(&a.path, font, a.size.unwrap_or(10.0))?;
        open_new(app, Some(&a.path), bytes)
    });
    r.json("compare.run", run_compare);
}

/// Progress for jobs with an id; silent otherwise.
fn track(app: &Arc<App>, id: &Option<String>) -> impl Fn(usize, usize) -> Result<()> {
    let job: Option<Job> = id.as_deref().map(|id| app.job(id));
    move |done, total| job.as_ref().map_or(Ok(()), |j| j.step(done, total))
}

/// The same revision as structure and as drawable document.
fn snapshot(s: &Session) -> Result<(Document, Arc<RenderDoc>)> {
    s.read(|d| Ok((d.clone(), s.view())))
}

fn chosen(pages: Pages, count: usize) -> Result<Vec<usize>> {
    let list = pages.unwrap_or_else(|| (0..count).collect());
    match list.iter().find(|p| **p >= count) {
        Some(p) => Err(Error::NotFound(format!("There is no page {}", p + 1))),
        None if list.is_empty() => Err(Error::Invalid("Choose at least one page.".into())),
        None => Ok(list),
    }
}

/// The document's file name without its extension.
fn base_name(s: &Session) -> String {
    let name = s.origin.read().name.clone();
    match name.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("pdf") && !stem.is_empty() => stem.into(),
        _ if name.is_empty() => "document".into(),
        _ => name,
    }
}

fn images(app: &Arc<App>, a: Images) -> Result<Vec<PathBuf>> {
    let s = app.session(a.doc)?;
    s.require(Permission::Copy)?;
    let view = s.view();
    let pages = chosen(a.pages, view.page_count())?;
    let o = ImageExport {
        format: a.format,
        pattern: a.name,
        name: base_name(&s),
        dpi: a.dpi.unwrap_or(150.0),
        color: a.color,
        quality: a.quality.unwrap_or(85),
        multipage: a.multipage,
        transparent: a.transparent,
        annotations: a.annotations,
    };
    feiye_convert::export_images(&view, &a.dir, &pages, &o, &track(app, &a.job))
}

/// A copy with only some of the pages, and nothing left of the others.
fn subset(doc: &Document, pages: &[usize]) -> Result<Document> {
    let mut part = feiye_edit::newdoc::extract(&feiye_edit::Source::new(doc), pages)?.doc()?.clone();
    part.version = doc.version.clone();
    Ok(part)
}

fn file(app: &Arc<App>, a: File) -> Result<Vec<PathBuf>> {
    let s = app.session(a.doc)?;
    // A PDF copy leaves without its protection, which is the owner's decision.
    s.require(if a.format.is_pdf_copy() { Permission::Owner } else { Permission::Copy })?;
    let (mut doc, mut view) = snapshot(&s)?;
    let mut pages = chosen(a.pages, view.page_count())?;
    if a.format.is_pdf_copy() {
        if pages.len() < view.page_count() {
            doc = subset(&doc, &pages)?;
            pages = (0..pages.len()).collect();
        }
    } else if a.format != Format::PdfImage && doc.catalog().is_ok_and(|c| c.has(b"AcroForm")) {
        // Answers live in the fields, not on the page the text is read from.
        let mut scratch = WorkingDoc::open(s.work(|w| Ok(w.bytes()))?.to_vec(), None)?;
        scratch.edit("Flatten form", |tx| feiye_forms::flatten(tx, None).map(|_| ()))?;
        doc = scratch.doc()?.clone();
        view = Arc::new(app.engine.open(scratch.bytes(), None)?);
    }
    let name = base_name(&s);
    let source = export::Source { engine: &app.engine, view: &view, doc: &doc, name: &name };
    let options = a.options.unwrap_or_default();
    export::export_file(&source, &a.path, a.format, &pages, &options, &track(app, &a.job))
}

/// What nobody sees while reading. Comments, links and the text layer of scans stay.
pub(super) const HIDDEN: [&str; 7] = ["metadata", "attachments", "scripts", "hidden_layers", "thumbnails", "private_data", "old_revisions"];
const VERSIONS: [&str; 5] = ["1.4", "1.5", "1.6", "1.7", "2.0"];

fn pdf(app: &Arc<App>, a: Pdf) -> Result<Vec<PathBuf>> {
    let s = app.session(a.doc)?;
    // The copy leaves without the original's protection, which is the owner's decision.
    s.require(Permission::Owner)?;
    let progress = track(app, &a.job);
    progress(0, 1)?;
    let (mut doc, bytes) = s.work(|w| Ok((w.doc()?.clone(), w.bytes())))?;
    let pages = chosen(a.pages, st::pages(&doc).len())?;
    let version = a.version.as_deref().filter(|v| *v != doc.version);
    if version.is_some_and(|v| !VERSIONS.contains(&v)) {
        return Err(Error::Invalid("Choose a PDF version from 1.4 to 2.0.".into()));
    }
    let all = pages.len() == st::pages(&doc).len();
    let mut scratch = WorkingDoc::open(bytes.to_vec(), None)?;
    // Untouched bytes keep signatures valid. Without signatures, earlier versions stay behind.
    let mut out = if st::is_signed(&doc) { bytes.to_vec() } else { scratch.export(feiye_doc::SaveStyle::Compact)? };
    if a.flatten {
        scratch.edit("Flatten", |tx| {
            feiye_forms::flatten(tx, None)?;
            feiye_annot::flatten(tx, None, true).map(|_| ())
        })?;
    }
    if a.sanitize {
        let items: Vec<String> = HIDDEN.map(String::from).to_vec();
        feiye_redact::sanitize::apply(&mut scratch, &app.engine, &items)?;
    }
    if a.flatten || a.sanitize {
        doc = scratch.doc()?.clone();
        out = scratch.export(feiye_doc::SaveStyle::Compact)?;
    }
    if !all {
        // Also drops the bookmarks, fields and attachments of the pages left out.
        doc = subset(&doc, &pages)?;
    }
    if a.reduce {
        out = optimize::run(&app.engine, doc.clone(), &optimize::Settings::from(optimize::Preset::default()), &progress)?;
        doc = WorkingDoc::open(out.clone(), None)?.doc()?.clone();
    }
    if !all && !a.reduce || version.is_some() {
        let v = version.map_or_else(|| doc.version.clone(), String::from);
        out = feiye_convert::write_version(&mut doc, &v)?;
    }
    if let Some(p) = a.protect {
        let mut w = WorkingDoc::open(out, None)?;
        protect::set(&mut w, p)?;
        out = protect::seal(&mut w, feiye_doc::SaveStyle::Compact)?;
    }
    crate::write_atomic(&a.path, &out)?;
    progress(1, 1)?;
    Ok(vec![a.path])
}

fn extract(app: &Arc<App>, a: Extract) -> Result<Vec<PathBuf>> {
    let s = app.session(a.doc)?;
    s.require(Permission::Copy)?;
    let (doc, view) = snapshot(&s)?;
    let pages = chosen(a.pages, view.page_count())?;
    let min = a.min_size.unwrap_or(16);
    feiye_convert::extract_images(&app.engine, &doc, &a.dir, &base_name(&s), &pages, min, &track(app, &a.job))
}

fn run_optimizer(app: &Arc<App>, a: Optimize) -> Result<Sizes> {
    let s = app.session(a.doc)?;
    s.require(Permission::Modify)?;
    let (mut doc, revision, bytes) = s.work(|w| {
        let doc = w.doc()?.clone();
        Ok((doc, w.revision(), w.bytes()))
    })?;
    if st::is_signed(&doc) {
        return Err(Error::Invalid("This document is signed. Making it smaller would break the signature.".into()));
    }
    if a.flatten_forms {
        // On a scratch copy, so that everything stays one undo step.
        let mut scratch = WorkingDoc::open(bytes.to_vec(), None)?;
        scratch.edit("Flatten form", |tx| feiye_forms::flatten(tx, None).map(|_| ()))?;
        doc = scratch.doc()?.clone();
    }
    let mut settings = optimize::Settings::from(a.preset.unwrap_or_default());
    settings.image_dpi = a.image_dpi.unwrap_or(settings.image_dpi).clamp(10.0, 2400.0);
    settings.image_quality = a.image_quality.unwrap_or(settings.image_quality).clamp(1, 100);
    settings.gray = a.gray;
    settings.remove_thumbnails = a.remove_thumbnails;
    settings.remove_unused = a.remove_unused;
    let result = optimize::run(&app.engine, doc, &settings, &track(app, &a.job))?;
    let before = bytes.len();
    // Gray and flattened pages were asked for as such, whatever they weigh.
    if result.len() >= before && !a.gray && !a.flatten_forms {
        return Ok(Sizes { before, after: before });
    }
    let after = result.len();
    s.with_work(Permission::Modify, |w| {
        if w.revision() != revision {
            return Err(Error::Invalid("The document was changed in the meantime. Please try again.".into()));
        }
        w.replace_bytes("Reduce file size", result, false);
        Ok(())
    })?;
    Ok(Sizes { before, after })
}

fn open_new(app: &Arc<App>, from: Option<&PathBuf>, bytes: Vec<u8>) -> Result<State> {
    let stem = from.and_then(|p| p.file_stem()).map_or("Untitled".into(), |s| s.to_string_lossy().into_owned());
    let origin = Origin { path: None, name: format!("{stem}.pdf") };
    let s = app.add_session(|id| {
        let s = Session::open(id, app.engine.clone(), origin, bytes, None)?;
        s.work(|w| {
            w.mark_unsaved();
            Ok(())
        })?;
        Ok(s)
    })?;
    Ok(s.state())
}

fn run_compare(app: &Arc<App>, a: Compare) -> Result<compare::Comparison> {
    let side = |id| -> Result<_> {
        let s = app.session(id)?;
        s.read(|d| Ok((s.view(), st::pages(d).into_iter().map(|p| st::geometry(d, p)).collect::<Vec<_>>())))
    };
    let ((view_a, geo_a), (view_b, geo_b)) = (side(a.a)?, side(a.b)?);
    if geo_a.len() != view_a.page_count() || geo_b.len() != view_b.page_count() {
        return Err(Error::Pdf("One of the documents has a damaged page list.".into()));
    }
    compare::compare(
        &compare::Side { view: &view_a, geometry: &geo_a },
        &compare::Side { view: &view_b, geometry: &geo_b },
        a.mode,
        &track(app, &a.job),
    )
}
