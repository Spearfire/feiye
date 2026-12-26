//! Printing, operating system services and text recognition. See docs/COMMANDS.md.

use crate::{write_atomic, App, Permission, Registry, Session};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use feiye_core::{Color, Error, Result};
use feiye_doc::{structure as st, text, SaveStyle, WorkingDoc};
use feiye_platform::{self as platform, Capabilities, Margins, Media, OcrImage, PrintBackend, Printer, Ticket};
use feiye_convert::recolor::{self, Recolor, Use};
use feiye_print::{ColorMode, Context, Document, Effects, Job, LayoutKind, PrintSettings, Running, SaveInk, PDF_PRINTER};
use feiye_render::RenderOptions;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// File in the data folder: printer name to the driver's private settings, in hex.
const DRIVER_SETTINGS: &str = "printer-settings";
/// What "low resolution printing only" in a protected file allows.
const LOW_RESOLUTION: u32 = 150;
const OCR_DPI: f64 = 300.0;
/// Fewer characters than this on a page are stamps or page numbers over a scan.
const MIN_TEXT: usize = 8;

#[derive(Deserialize)]
struct PrinterArg {
    printer: String,
}
#[derive(Deserialize)]
struct PropertiesArg {
    printer: String,
    /// Native handle of the window that owns the dialog.
    window: Option<isize>,
}
#[derive(Deserialize)]
struct LayoutArg {
    doc: u32,
    settings: PrintSettings,
}
#[derive(Deserialize)]
struct PreviewArg {
    doc: u32,
    settings: PrintSettings,
    side: usize,
    width: u32,
}
#[derive(Deserialize)]
struct RunArg {
    doc: u32,
    settings: PrintSettings,
    job: Option<String>,
}
#[derive(Deserialize)]
struct PathArg {
    path: PathBuf,
}
#[derive(Deserialize)]
struct UrlArg {
    url: String,
}
#[derive(Deserialize)]
struct OcrArg {
    doc: u32,
    pages: Option<Vec<usize>>,
    language: Option<String>,
    #[serde(default = "yes")]
    skip_text_pages: bool,
    job: Option<String>,
}
fn yes() -> bool {
    true
}

#[derive(Serialize)]
struct LayoutReply {
    sheets: usize,
    sides: usize,
    /// Of the first side, as displayed.
    paper: Size,
    margins: Margins,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<f64>,
    /// Pages on every side, in reading order of the layout. Blank sides are empty.
    sheet_pages: Vec<Vec<usize>>,
}
#[derive(Serialize)]
struct Size {
    width: f64,
    height: f64,
}

/// Printer drivers answer slowly and the dialog asks often, so the last answers are kept.
struct Desk {
    backend: Box<dyn PrintBackend>,
    capabilities: Mutex<HashMap<String, Arc<Capabilities>>>,
    margins: Mutex<HashMap<String, Margins>>,
    /// Keyed by document, revision and comment choice.
    document: Mutex<Option<(String, Document)>>,
    /// Keyed by the document key and all settings.
    job: Mutex<Option<(String, Arc<Job>)>>,
}

pub fn register(r: &mut Registry) {
    let shell = platform::shell();
    feiye_content::set_font_dirs(shell.font_dirs());
    let shell = Arc::new(shell);
    let desk = Arc::new(Desk {
        backend: platform::printing(),
        capabilities: Default::default(),
        margins: Default::default(),
        document: Default::default(),
        job: Default::default(),
    });

    let d = desk.clone();
    r.json("print.printers", move |_, _: Value| d.printers());
    let d = desk.clone();
    r.json("print.capabilities", move |app, a: PrinterArg| Ok(d.capabilities(app, &a.printer)?.as_ref().clone()));
    let d = desk.clone();
    r.json("print.layout", move |app, a: LayoutArg| Ok(describe(&*d.job(app, a.doc, a.settings)?)));
    let d = desk.clone();
    r.binary("print.preview", move |app, a: PreviewArg| {
        let p = d.job(app, a.doc, a.settings)?.preview(a.side, a.width)?;
        let mut out = Vec::with_capacity(p.data.len() + 8);
        out.extend_from_slice(&p.width.to_le_bytes());
        out.extend_from_slice(&p.height.to_le_bytes());
        out.extend_from_slice(&p.data);
        Ok(out)
    });
    let d = desk.clone();
    r.json("print.run", move |app, a: RunArg| d.run(app, a));
    r.json("print.properties", move |app, a: PropertiesArg| desk.properties(app, a));

    let s = shell.clone();
    r.json("platform.info", move |_, _: Value| Ok(s.info()));
    let s = shell.clone();
    r.json("platform.reveal", move |_, a: PathArg| s.reveal(&a.path));
    let s = shell.clone();
    r.json("platform.open_url", move |_, a: UrlArg| s.open_url(&a.url));
    r.json("platform.set_default_app", move |_, _: Value| shell.choose_default_app());

    r.json("ocr.languages", |_, _: Value| platform::ocr().languages());
    r.json("ocr.run", recognise);
}

fn describe(job: &Job) -> LayoutReply {
    let (first, (width, height)) = (&job.plan.sides[0], job.plan.sides[0].size());
    let one_per_sheet = !matches!(job.settings.layout, LayoutKind::Multiple { .. } | LayoutKind::Booklet { .. });
    LayoutReply {
        sheets: job.plan.sheets,
        sides: job.plan.sides.len(),
        paper: Size { width, height },
        margins: first.margins,
        scale: job.scale().filter(|_| one_per_sheet),
        sheet_pages: job.plan.sides.iter().map(|s| s.items.iter().map(|i| i.page).collect()).collect(),
    }
}

fn driver_settings(app: &App, printer: &str) -> Option<Vec<u8>> {
    let all: BTreeMap<String, String> = app.store.get(DRIVER_SETTINGS);
    let hex = all.get(printer)?;
    (0..hex.len() / 2).map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()).collect()
}

fn today() -> String {
    // `D:YYYYMMDD…`
    let n = text::now();
    format!("{}-{}-{}", &n[2..6], &n[6..8], &n[8..10])
}

/// A protected file may allow printing, but only in a quality that is no use for copying.
fn low_resolution_only(s: &Session) -> Result<bool> {
    s.work(|w| {
        Ok(w.security().is_some_and(|s| {
            let revision = s.encrypt.get(b"R").and_then(|r| r.as_i64()).unwrap_or(0);
            !s.owner && revision >= 3 && s.permissions & (1 << 11) == 0
        }))
    })
}

impl Desk {
    fn printers(&self) -> Result<Vec<Printer>> {
        self.capabilities.lock().clear();
        self.margins.lock().clear();
        // "Save as PDF" must stay usable when the spooler is stopped.
        let mut list = self.backend.printers().unwrap_or_else(|e| {
            log::warn!("printers: {e}");
            vec![]
        });
        // Windows' own PDF printer turns pages into pictures on a fixed paper size. Ours keeps text,
        // links and the page size, so it takes that printer's place.
        let theirs = |p: &Printer| p.name.eq_ignore_ascii_case("Microsoft Print to PDF");
        list.retain(|p| !theirs(p));
        list.push(Printer {
            id: PDF_PRINTER.into(),
            name: "Save as PDF".into(),
            default: !list.iter().any(|p| p.default),
            status: "Ready".into(),
            location: String::new(),
        });
        Ok(list)
    }

    fn capabilities(&self, app: &App, printer: &str) -> Result<Arc<Capabilities>> {
        if let Some(c) = self.capabilities.lock().get(printer) {
            return Ok(c.clone());
        }
        let c = Arc::new(if printer == PDF_PRINTER {
            feiye_print::pdf_capabilities()
        } else {
            self.backend.capabilities(printer, driver_settings(app, printer).as_deref())?
        });
        self.capabilities.lock().insert(printer.into(), c.clone());
        Ok(c)
    }

    fn margins(&self, app: &App, printer: &str, media: &Media) -> Result<Margins> {
        if printer == PDF_PRINTER {
            return Ok([0.0; 4]);
        }
        let key = format!("{printer}\n{media:?}");
        if let Some(m) = self.margins.lock().get(&key) {
            return Ok(*m);
        }
        let m = self.backend.margins(printer, media, driver_settings(app, printer).as_deref())?;
        self.margins.lock().insert(key, m);
        Ok(m)
    }

    fn document(&self, app: &App, s: &Session, settings: &PrintSettings) -> Result<(String, Document)> {
        let (key, doc, filter) = s.work(|w| {
            let key = format!("{} {} {:?}", s.id, w.revision(), settings.content);
            // Same lock as edits: the view belongs to these bytes.
            let doc = Document { engine: app.engine.clone(), view: s.view(), bytes: w.bytes() };
            Ok((key, doc, feiye_print::needs_filter(w.doc()?, settings.content)))
        })?;
        if !filter {
            return Ok((key, doc));
        }
        let mut cached = self.document.lock();
        if let Some((k, d)) = &*cached {
            if *k == key {
                return Ok((key, d.clone()));
            }
        }
        let doc = doc.filtered(settings.content)?;
        *cached = Some((key.clone(), doc.clone()));
        Ok((key, doc))
    }

    fn job(&self, app: &App, doc: u32, mut settings: PrintSettings) -> Result<Arc<Job>> {
        let s = app.session(doc)?;
        s.require(Permission::Print)?;
        if low_resolution_only(&s)? {
            settings.dpi = settings.dpi.min(LOW_RESOLUTION);
            settings.as_image = true;
        }
        if settings.printer.is_empty() {
            settings.printer = self.printers()?.into_iter().find(|p| p.default).map_or(PDF_PRINTER.into(), |p| p.id);
        }
        let title = s.origin.read().name.clone();
        settings.job_name.get_or_insert_with(|| title.clone());
        let (key, document) = self.document(app, &s, &settings)?;
        let key = format!("{key} {}", serde_json::to_string(&settings).map_err(Error::invalid)?);
        if let Some((k, j)) = &*self.job.lock() {
            if *k == key {
                return Ok(j.clone());
            }
        }
        let job = Arc::new(self.build(app, &title, document, settings)?);
        *self.job.lock() = Some((key, job.clone()));
        Ok(job)
    }

    fn build(&self, app: &App, title: &str, document: Document, settings: PrintSettings) -> Result<Job> {
        let caps = self.capabilities(app, &settings.printer)?;
        let printer = settings.printer.clone();
        let cx = Context {
            pages: &document.view.page_sizes(),
            papers: &caps.papers,
            default_paper: &caps.default_paper,
            margins: &|m| self.margins(app, &printer, m),
            title,
            date: &today(),
        };
        Job::new(document, settings, &cx)
    }

    /// The same job with its colour effects already in the document, so text can stay text.
    /// `None` when that is not possible and the pages have to become pictures.
    fn in_vectors(&self, app: &App, s: &Session, job: &Job) -> Result<Option<Job>> {
        let effects = Effects::new(&job.settings);
        if job.settings.as_image || effects.is_none() || effects.color([0; 3], true).is_none() {
            return Ok(None);
        }
        let source = self.document(app, s, &job.settings)?.1;
        let mut doc = WorkingDoc::open(source.bytes.to_vec(), None)?.doc()?.clone();
        let r = Recolor {
            color: &|c, used| {
                let [r, g, b] = effects.color([c.r, c.g, c.b], used == Use::Detail).unwrap_or([c.r, c.g, c.b]);
                Color { r, g, b }
            },
            pixels: &|rgb, width, dpi| effects.apply(rgb, width, 0, dpi),
        };
        if !recolor::document(&app.engine, &mut doc, &r)? {
            return Ok(None);
        }
        let version = doc.version.clone();
        let bytes = Arc::new(feiye_convert::write_version(&mut doc, &version)?);
        let view = Arc::new(app.engine.open(bytes.clone(), None)?);
        let document = Document { engine: app.engine.clone(), view, bytes };
        let settings = PrintSettings { color: ColorMode::Color, save_ink: SaveInk::Off, ..job.settings.clone() };
        self.build(app, &s.origin.read().name.clone(), document, settings).map(Some)
    }

    fn run(&self, app: &Arc<App>, a: RunArg) -> Result<Value> {
        let job = self.job(app, a.doc, a.settings)?;
        let watched = a.job.as_deref().map(|id| app.job(id));
        let step = |done: usize, total: usize| watched.as_ref().map_or(Ok(()), |w| w.step(done, total));
        let sides = job.plan.sides.len();
        let mut pictures = true;
        if job.settings.printer == PDF_PRINTER {
            let s = app.session(a.doc)?;
            step(0, sides)?;
            let vectors = self.in_vectors(app, &s, &job)?;
            let job = vectors.as_ref().unwrap_or(&job);
            pictures = job.settings.as_image || !Effects::new(&job.settings).is_none();
            save_as_pdf(&s, job, &step)?;
        } else {
            let s = &job.settings;
            let cancel = watched.as_ref().map_or_else(|| Arc::new(AtomicBool::new(false)), |w| w.cancel_flag());
            let ticket = Ticket {
                printer: s.printer.clone(),
                job_name: s.job_name.clone().unwrap_or_default(),
                copies: s.copies,
                collate: s.collate,
                duplex: job.duplex(),
                color: s.color == ColorMode::Color,
                dpi: s.dpi.clamp(72, 2400),
                bin: s.bin.clone(),
                tray_by_size: matches!(s.layout, LayoutKind::Size { paper_from_pdf: true, .. }),
                driver: driver_settings(app, &s.printer),
                output: s.output.clone(),
            };
            self.backend.print(&ticket, &Running { job: &job, progress: &step }, &cancel)?;
        }
        // Finished: let go of the document's memory.
        *self.job.lock() = None;
        *self.document.lock() = None;
        Ok(json!({ "sides": sides, "pictures": pictures }))
    }

    fn properties(&self, app: &Arc<App>, a: PropertiesArg) -> Result<bool> {
        if a.printer == PDF_PRINTER {
            return Ok(false);
        }
        let old = driver_settings(app, &a.printer);
        let Some(new) = self.backend.properties(&a.printer, a.window, old.as_deref())? else { return Ok(false) };
        let mut all: BTreeMap<String, String> = app.store.get(DRIVER_SETTINGS);
        all.insert(a.printer.clone(), new.iter().map(|b| format!("{b:02x}")).collect());
        app.store.put(DRIVER_SETTINGS, &all)?;
        // Paper, tray and borderless settings may all have changed.
        self.capabilities.lock().remove(&a.printer);
        self.margins.lock().clear();
        *self.job.lock() = None;
        Ok(true)
    }
}

fn save_as_pdf(s: &Session, job: &Job, step: &dyn Fn(usize, usize) -> Result<()>) -> Result<()> {
    let target = job.settings.output.clone().ok_or_else(|| Error::Invalid("Choose where to save the PDF.".into()))?;
    if s.origin.read().path.as_ref() == Some(&target) {
        return Err(Error::Invalid("Choose another name. This would replace the document you are printing.".into()));
    }
    // A PDF is a copy, not a printout: permission to print alone does not cover it.
    s.require(Permission::Copy)?;
    s.require(Permission::Modify)?;
    let mut out = job.to_pdf(step)?;
    out.set_security(s.work(|w| Ok(w.security().cloned()))?);
    let bytes = super::finish_for_disk(&mut out, SaveStyle::Compact)?;
    write_atomic(&target, &bytes)
}

/// Adds a searchable text layer to scanned pages, as one undoable step.
fn recognise(app: &Arc<App>, a: OcrArg) -> Result<Value> {
    let s = app.session(a.doc)?;
    s.require(Permission::Modify)?;
    let engine = platform::ocr();
    let (revision, view) = s.work(|w| Ok((w.revision(), s.view())))?;
    let watched = a.job.as_deref().map(|id| app.job(id));
    let pages = a.pages.unwrap_or_else(|| (0..view.page_count()).collect());
    let mut found = vec![];
    for (i, &page) in pages.iter().enumerate() {
        if let Some(w) = &watched {
            w.step(i, pages.len())?;
        }
        if a.skip_text_pages && view.text(page)?.chars.iter().filter(|c| c.is_alphanumeric()).count() >= MIN_TEXT {
            continue;
        }
        let (w, h) = view.page_size(page)?;
        let fit = engine.max_side() as f64 / w.max(h);
        let pixels = (feiye_render::MAX_PIXELS as f64 / 2.0 / (w * h)).sqrt();
        let scale = (OCR_DPI / 72.0).min(fit * 0.999).min(pixels);
        // Comments are not part of the scan.
        let b = view.render(page, &RenderOptions { scale, annotations: false, grayscale: true, ..Default::default() })?;
        let gray: Vec<u8> = b.data.chunks_exact(4).map(|p| p[0]).collect();
        let image = OcrImage { width: b.width, height: b.height, gray: &gray, dpi: (scale * 72.0).round() as u32 };
        let result = engine.recognize(&image, a.language.as_deref())?;
        if !result.words.is_empty() {
            found.push((page, result, (b.width, b.height)));
        }
    }
    if let Some(w) = &watched {
        w.step(pages.len(), pages.len())?;
    }
    if found.is_empty() {
        return Ok(json!({ "pages": 0 }));
    }
    let added = s.with_work(Permission::Modify, |w| {
        if w.revision() != revision {
            return Err(Error::Invalid("The document was changed while its text was being recognised. Please try again.".into()));
        }
        w.edit("Recognise text", |tx| {
            let mut added = 0;
            for (page, words, size) in &found {
                let id = st::page(tx, *page)?;
                added += feiye_print::add_words(tx, id, words, *size)? as usize;
            }
            Ok(added)
        })
    })?;
    Ok(json!({ "pages": added }))
}
