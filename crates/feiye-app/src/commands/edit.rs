//! Pages, decorations, bookmarks, attachments, layers, links, properties and page content.
//! See the `edit` section of docs/COMMANDS.md.

use super::document::Doc;
use super::finish_for_disk;
use crate::session::State;
use crate::{write_atomic, App, Origin, Permission, Registry, Session};
use serde::Deserialize;
use feiye_content::{Align, Font};
use feiye_core::{Color, Error, Rect, Result};
use feiye_doc::lopdf::Document;
use feiye_doc::{ReuseSecurity, SaveStyle, Tx, WorkingDoc};
use feiye_edit::{attach, content, decor, info, labels, layers, links, new_doc, outline, pages, selection, Source, Target};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Pages = Option<Vec<usize>>;

pub fn register(r: &mut Registry) {
    register_pages(r);
    register_files(r);
    register_decor(r);
    register_structure(r);
    register_content(r);
}

// ---- helpers ---------------------------------------------------------------

/// One undoable edit of the selected pages.
fn on_pages<T>(
    app: &App,
    doc: u32,
    need: Permission,
    label: &str,
    pages: &Pages,
    f: impl FnOnce(&mut Tx, &[usize]) -> Result<T>,
) -> Result<T> {
    app.session(doc)?.edit(need, label, |tx| {
        let count = feiye_doc::structure::pages(tx).len();
        let pages = selection(pages.as_deref(), count)?;
        f(tx, &pages)
    })
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Error::NotFound(format!("{} no longer exists.", path.display())),
        _ => Error::Io(e),
    })
}
fn read_optional(path: &Option<PathBuf>) -> Result<Option<Vec<u8>>> {
    path.as_deref().filter(|p| !p.as_os_str().is_empty()).map(read_file).transpose()
}

fn stem(name: &str) -> String {
    Path::new(name).file_stem().map_or_else(|| name.to_string(), |s| s.to_string_lossy().into_owned())
}
fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned())
}

/// A file to take pages from, opened like a tab (with the same repairs) but never listed.
/// Images count as one-page documents.
fn open_source(app: &App, path: &Path, password: Option<&str>) -> Result<Session> {
    let bytes = read_file(path)?;
    let bytes = if feiye_edit::is_image(&bytes) { new_doc::from_image(&bytes)?.bytes().to_vec() } else { bytes };
    open_bytes(app, path, bytes, password)
}

/// `bytes` are what is stored at `path`.
fn open_bytes(app: &App, path: &Path, bytes: Vec<u8>, password: Option<&str>) -> Result<Session> {
    // A document that is open counts as it is on screen, unsaved changes included.
    if let Some(s) = app.sessions().into_iter().find(|s| s.origin.read().path.as_deref() == Some(path)) {
        return copy_of(app, &s);
    }
    let s = Session::open(0, app.engine.clone(), Origin::default(), bytes, password)?;
    s.require(Permission::Copy)?;
    Ok(s)
}

fn copy_of(app: &App, s: &Session) -> Result<Session> {
    s.require(Permission::Copy)?;
    let bytes = s.work(|w| Ok(w.bytes().to_vec()))?;
    Session::open(0, app.engine.clone(), Origin::default(), bytes, None)
}

/// Opens a freshly built document in a new tab that has never been saved.
fn open_new(app: &App, name: &str, doc: WorkingDoc) -> Result<State> {
    let origin = Origin { path: None, name: name.into() };
    let s = app.add_session(|id| Session::open(id, app.engine.clone(), origin, doc.bytes().to_vec(), None))?;
    s.work(|w| {
        w.mark_unsaved();
        Ok(())
    })?;
    Ok(s.state())
}

/// `path`, or `path (2)` and so on: splitting never overwrites anything.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(format!("{name}.pdf"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(format!("{name} ({n}).pdf"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Writes a document made from a session, which passes its protection on.
fn write_part(security: &Option<ReuseSecurity>, mut doc: WorkingDoc, path: &Path) -> Result<()> {
    doc.set_security(security.clone());
    write_atomic(path, &finish_for_disk(&mut doc, SaveStyle::Compact)?)
}

// ---- pages -----------------------------------------------------------------

#[derive(Deserialize)]
struct Rotate {
    doc: u32,
    pages: Pages,
    degrees: i64,
}
#[derive(Deserialize)]
struct PageList {
    doc: u32,
    pages: Vec<usize>,
}
#[derive(Deserialize)]
struct Move {
    doc: u32,
    pages: Vec<usize>,
    to: usize,
}
#[derive(Deserialize)]
struct Blank {
    doc: u32,
    at: usize,
    width: f64,
    height: f64,
    count: Option<usize>,
}
#[derive(Deserialize)]
struct InsertFile {
    doc: u32,
    at: usize,
    path: PathBuf,
    password: Option<String>,
    pages: Pages,
}
#[derive(Deserialize)]
struct Replace {
    doc: u32,
    pages: Vec<usize>,
    path: PathBuf,
    password: Option<String>,
    #[serde(default)]
    from: usize,
}
#[derive(Deserialize)]
struct CropArg {
    doc: u32,
    pages: Pages,
    rect: Option<Rect>,
    margins: Option<[f64; 4]>,
}
#[derive(Deserialize)]
struct Resize {
    doc: u32,
    pages: Pages,
    width: f64,
    height: f64,
    #[serde(default = "yes")]
    scale_content: bool,
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
struct SetLabels {
    doc: u32,
    ranges: Vec<labels::Range>,
}

fn register_pages(r: &mut Registry) {
    use Permission::{Assemble, Modify};
    r.json("page.rotate", |app, a: Rotate| {
        on_pages(app, a.doc, Assemble, "Rotate Pages", &a.pages, |tx, p| pages::rotate(tx, p, a.degrees))
    });
    r.json("page.delete", |app, a: PageList| {
        on_pages(app, a.doc, Assemble, "Delete Pages", &Some(a.pages), pages::delete)
    });
    r.json("page.move", |app, a: Move| {
        on_pages(app, a.doc, Assemble, "Move Pages", &Some(a.pages), |tx, p| pages::relocate(tx, p, a.to))
    });
    r.json("page.duplicate", |app, a: PageList| {
        on_pages(app, a.doc, Assemble, "Duplicate Pages", &Some(a.pages), pages::duplicate)
    });
    r.json("page.insert_blank", |app, a: Blank| {
        let count = a.count.unwrap_or(1);
        app.session(a.doc)?
            .edit(Assemble, "Insert Blank Page", |tx| pages::insert_blank(tx, a.at, a.width, a.height, count))
    });
    r.json("page.insert_file", insert_file);
    r.json("page.replace", |app, a: Replace| {
        app.session(a.doc)?.require(Modify)?;
        let other = open_source(app, &a.path, a.password.as_deref())?;
        other.read(|d| {
            let source = Source::new(d);
            on_pages(app, a.doc, Modify, "Replace Pages", &Some(a.pages), |tx, p| pages::replace(tx, p, &source, a.from))
        })
    });
    r.json("page.crop", |app, a: CropArg| {
        let crop = match (a.rect, a.margins) {
            (Some(r), _) => pages::Crop::To(r),
            (None, Some(m)) => pages::Crop::Margins(m),
            (None, None) => pages::Crop::Reset,
        };
        on_pages(app, a.doc, Modify, "Crop Pages", &a.pages, |tx, p| pages::crop(tx, p, &crop))
    });
    r.json("page.resize", |app, a: Resize| {
        on_pages(app, a.doc, Modify, "Resize Pages", &a.pages, |tx, p| {
            pages::resize(tx, p, a.width, a.height, a.scale_content)
        })
    });
    r.json("page.labels", |app, a: Doc| app.session(a.doc)?.read(|d| Ok(labels::list(d))));
    r.json("page.label_ranges", |app, a: Doc| app.session(a.doc)?.read(|d| Ok(labels::ranges(d))));
    r.json("page.set_labels", |app, a: SetLabels| {
        app.session(a.doc)?.edit(Assemble, "Change Page Numbering", |tx| labels::set(tx, &a.ranges))
    });
}

fn insert_file(app: &Arc<App>, a: InsertFile) -> Result<usize> {
    let s = app.session(a.doc)?;
    s.require(Permission::Assemble)?;
    let bytes = read_file(&a.path)?;
    if feiye_edit::is_image(&bytes) {
        s.edit(Permission::Assemble, "Insert Image", |tx| pages::insert_image(tx, a.at, &bytes))?;
        return Ok(1);
    }
    let other = open_bytes(app, &a.path, bytes, a.password.as_deref())?;
    other.read(|d| {
        let source = Source::new(d);
        let which = selection(a.pages.as_deref(), source.pages.len())?;
        s.edit(Permission::Assemble, "Insert Pages", |tx| pages::insert(tx, a.at, &source, &which))
    })
}

// ---- new files -------------------------------------------------------------

#[derive(Deserialize)]
struct Extract {
    doc: u32,
    pages: Vec<usize>,
    path: PathBuf,
    #[serde(default)]
    separate: bool,
    #[serde(default)]
    delete_after: bool,
}
#[derive(Deserialize)]
struct Split {
    doc: u32,
    dir: PathBuf,
    prefix: Option<String>,
    mode: new_doc::SplitMode,
}
#[derive(Deserialize)]
struct Probe {
    path: PathBuf,
    password: Option<String>,
}
#[derive(Deserialize)]
struct MergeFile {
    #[serde(default)]
    path: PathBuf,
    /// An open document instead of a file.
    doc: Option<u32>,
    password: Option<String>,
    pages: Pages,
}
#[derive(Deserialize)]
struct Merge {
    files: Vec<MergeFile>,
    #[serde(default = "yes")]
    bookmarks: bool,
    job: Option<String>,
}
#[derive(Deserialize)]
struct New {
    width: f64,
    height: f64,
    pages: Option<usize>,
}

fn register_files(r: &mut Registry) {
    r.json("page.extract", extract);
    r.json("page.split", split);
    r.json("doc.merge", merge);
    r.json("doc.probe", |app, a: Probe| {
        Ok(serde_json::json!({ "page_count": open_source(app, &a.path, a.password.as_deref())?.state().page_count }))
    });
    r.json("doc.new", |app, a: New| {
        open_new(app, "Untitled.pdf", new_doc::blank(a.width, a.height, a.pages.unwrap_or(1))?)
    });
}

fn extract(app: &Arc<App>, a: Extract) -> Result<Vec<PathBuf>> {
    let s = app.session(a.doc)?;
    s.require(Permission::Copy)?;
    if a.delete_after {
        s.require(Permission::Assemble)?;
    }
    super::not_open(app, &a.path)?;
    let (which, docs) = s.read(|d| {
        let source = Source::new(d);
        let which = selection(Some(&a.pages), source.pages.len())?;
        if a.delete_after && which.len() == source.pages.len() {
            return Err(Error::Invalid("A document needs at least one page.".into()));
        }
        let docs = if a.separate {
            which.iter().map(|p| new_doc::extract(&source, &[*p])).collect::<Result<Vec<_>>>()?
        } else {
            vec![new_doc::extract(&source, &which)?]
        };
        Ok((which, docs))
    })?;
    let security = s.work(|w| Ok(w.security().cloned()))?;
    let mut out = vec![];
    if a.separate {
        let (dir, name) = (a.path.parent().unwrap_or(Path::new("")), stem(&file_name(&a.path)));
        for (doc, page) in docs.into_iter().zip(&which) {
            let path = free_path(dir, &format!("{name}_{}", page + 1));
            write_part(&security, doc, &path)?;
            out.push(path);
        }
    } else {
        for doc in docs {
            write_part(&security, doc, &a.path)?;
        }
        out.push(a.path.clone());
    }
    if a.delete_after {
        s.edit(Permission::Assemble, "Extract Pages", |tx| pages::delete(tx, &which))?;
    }
    Ok(out)
}

fn split(app: &Arc<App>, a: Split) -> Result<Vec<PathBuf>> {
    let s = app.session(a.doc)?;
    s.require(Permission::Copy)?;
    if !a.dir.is_dir() {
        return Err(Error::NotFound(format!("The folder {} does not exist.", a.dir.display())));
    }
    let prefix = a.prefix.filter(|p| !p.trim().is_empty()).unwrap_or_else(|| stem(&s.origin.read().name));
    let prefix = attach::safe_name(&prefix);
    let security = s.work(|w| Ok(w.security().cloned()))?;
    let mut out = vec![];
    s.read(|d| {
        new_doc::split(&Source::new(d), &a.mode, |p| {
            let number = format!("{:03}", out.len() + 1);
            let name = match p.title {
                Some(t) => attach::safe_name(&format!("{prefix}_{number} {}", t.replace(['/', '\\'], "-"))),
                None => format!("{prefix}_{number}"),
            };
            let path = free_path(&a.dir, &name);
            write_part(&security, p.doc, &path)?;
            out.push(path);
            Ok(())
        })
    })?;
    Ok(out)
}

fn merge(app: &Arc<App>, a: Merge) -> Result<State> {
    let mut files = vec![];
    let mut names = vec![];
    let progress = super::convert::track(app, &a.job);
    for (n, f) in a.files.iter().enumerate() {
        // Reading them is one half, putting them together the other.
        progress(n, a.files.len() * 2)?;
        if let Some(id) = f.doc {
            let s = app.session(id)?;
            names.push(stem(&s.origin.read().name));
            files.push(copy_of(app, &s)?);
            continue;
        }
        names.push(stem(&file_name(&f.path)));
        let named = |e: Error| match e {
            Error::PasswordRequired | Error::BadPassword | Error::NotFound(_) => e,
            e => Error::Invalid(format!("{}: {e}", file_name(&f.path))),
        };
        files.push(open_source(app, &f.path, f.password.as_deref()).map_err(named)?);
    }
    let docs: Vec<Document> = files.iter().map(|s| s.read(|d| Ok(d.clone()))).collect::<Result<_>>()?;
    let mut parts = vec![];
    for ((d, f), name) in docs.iter().zip(&a.files).zip(names) {
        let source = Source::new(d);
        let pages = selection(f.pages.as_deref(), source.pages.len())?;
        parts.push(new_doc::Part { source, name, pages });
    }
    open_new(app, "Merged.pdf", new_doc::merge(&parts, a.bookmarks)?)
}

// ---- decorations -----------------------------------------------------------

#[derive(Deserialize)]
struct Decorate<T> {
    doc: u32,
    pages: Pages,
    #[serde(flatten)]
    options: T,
}
#[derive(Deserialize)]
struct WatermarkArg {
    doc: u32,
    pages: Pages,
    image_path: Option<PathBuf>,
    #[serde(flatten)]
    options: decor::Watermark,
}
#[derive(Deserialize)]
struct Background {
    doc: u32,
    pages: Pages,
    color: Option<Color>,
    image_path: Option<PathBuf>,
    opacity: Option<f64>,
}
#[derive(Deserialize)]
struct RemoveDecor {
    doc: u32,
    kind: decor::Kind,
}

fn register_decor(r: &mut Registry) {
    use Permission::Modify;
    r.json("decor.header_footer", |app, a: Decorate<decor::HeaderFooter>| {
        let file = app.session(a.doc)?.origin.read().name.clone();
        on_pages(app, a.doc, Modify, "Add Header and Footer", &a.pages, |tx, p| {
            let names = decor::Names { title: info::title(tx).unwrap_or_else(|| stem(&file)), file };
            decor::header_footer(tx, p, &a.options, &names)
        })
    });
    r.json("decor.watermark", |app, a: WatermarkArg| {
        let image = read_optional(&a.image_path)?;
        on_pages(app, a.doc, Modify, "Add Watermark", &a.pages, |tx, p| {
            decor::watermark(tx, p, &a.options, image.as_deref())
        })
    });
    r.json("decor.background", |app, a: Background| {
        let image = read_optional(&a.image_path)?;
        on_pages(app, a.doc, Modify, "Add Background", &a.pages, |tx, p| {
            decor::background(tx, p, a.color, image.as_deref(), a.opacity)
        })
    });
    r.json("decor.bates", |app, a: Decorate<decor::Bates>| {
        on_pages(app, a.doc, Modify, "Add Bates Numbers", &a.pages, |tx, p| decor::bates(tx, p, &a.options).map(|_| ()))
    });
    r.json("decor.list", |app, a: Doc| app.session(a.doc)?.read(|d| Ok(decor::list(d))));
    r.json("decor.remove", |app, a: RemoveDecor| {
        app.session(a.doc)?.edit(Modify, "Remove Page Decoration", |tx| decor::remove(tx, a.kind).map(|_| ()))
    });
}

// ---- bookmarks, attachments, layers, links, properties ---------------------

#[derive(Deserialize)]
struct SetOutline {
    doc: u32,
    items: Vec<outline::Item>,
}
#[derive(Deserialize)]
struct AttachAdd {
    doc: u32,
    path: PathBuf,
    description: Option<String>,
}
#[derive(Deserialize)]
struct AttachSave {
    doc: u32,
    id: String,
    path: PathBuf,
}
#[derive(Deserialize)]
struct ById {
    doc: u32,
    id: String,
}
#[derive(Deserialize)]
struct ByIds {
    doc: u32,
    ids: Vec<String>,
}
#[derive(Deserialize)]
struct LayerSet {
    doc: u32,
    id: String,
    visible: bool,
}
#[derive(Deserialize)]
struct PageArg {
    doc: u32,
    page: usize,
}
#[derive(Deserialize)]
struct LinkAdd {
    doc: u32,
    page: usize,
    rect: Rect,
    target: Target,
}
#[derive(Deserialize)]
struct LinkUpdate {
    doc: u32,
    id: String,
    rect: Option<Rect>,
    target: Option<Target>,
}
#[derive(Deserialize)]
struct SetInfo {
    doc: u32,
    #[serde(flatten)]
    change: info::Change,
}

fn register_structure(r: &mut Registry) {
    use Permission::{Assemble, Copy, FillForms, Modify};
    r.json("outline.get", |app, a: Doc| app.session(a.doc)?.read(|d| Ok(outline::get(d))));
    r.json("outline.set", |app, a: SetOutline| {
        app.session(a.doc)?.edit(Assemble, "Edit Bookmarks", |tx| outline::set(tx, &a.items))
    });

    r.json("attach.list", |app, a: Doc| app.session(a.doc)?.read(|d| Ok(attach::list(d))));
    r.json("attach.add", |app, a: AttachAdd| {
        let data = read_file(&a.path)?;
        let modified = std::fs::metadata(&a.path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        app.session(a.doc)?.edit(Modify, "Attach File", |tx| {
            attach::add(tx, &file_name(&a.path), a.description.as_deref(), data, modified).map(|_| ())
        })
    });
    r.json("attach.save", |app, a: AttachSave| {
        let s = app.session(a.doc)?;
        s.require(Copy)?;
        write_atomic(&a.path, &s.read(|d| attach::data(d, &a.id))?)
    });
    r.json("attach.delete", |app, a: ById| {
        app.session(a.doc)?.edit(Modify, "Delete Attachment", |tx| attach::delete(tx, &a.id))
    });

    r.json("layer.list", |app, a: Doc| app.session(a.doc)?.read(|d| Ok(layers::list(d))));
    r.json("layer.set", |app, a: LayerSet| {
        // Showing and hiding layers is viewing, so ask for the least any protected file grants.
        let label = if a.visible { "Show Layer" } else { "Hide Layer" };
        app.session(a.doc)?.edit(FillForms, label, |tx| layers::set(tx, &a.id, a.visible))
    });

    r.json("link.list", |app, a: PageArg| app.session(a.doc)?.read(|d| links::list(d, a.page)));
    r.json("link.add", |app, a: LinkAdd| {
        app.session(a.doc)?.edit(Modify, "Add Link", |tx| links::add(tx, a.page, a.rect, &a.target))
    });
    r.json("link.update", |app, a: LinkUpdate| {
        app.session(a.doc)?.edit(Modify, "Edit Link", |tx| links::update(tx, &a.id, a.rect, a.target.as_ref()))
    });
    r.json("link.delete", |app, a: ByIds| {
        app.session(a.doc)?.edit(Modify, "Delete Links", |tx| links::delete(tx, &a.ids))
    });

    r.json("info.get", |app, a: Doc| {
        app.session(a.doc)?.work(|w| {
            let bytes = w.bytes();
            Ok(info::get(w.doc()?, &bytes))
        })
    });
    r.json("info.set", |app, a: SetInfo| {
        app.session(a.doc)?.edit(Modify, "Change Document Properties", |tx| info::set(tx, &a.change))
    });
}

// ---- page content ----------------------------------------------------------

#[derive(Deserialize)]
struct AddText {
    doc: u32,
    page: usize,
    rect: Rect,
    text: String,
    #[serde(default)]
    font: Font,
    size: Option<f64>,
    color: Option<Color>,
    #[serde(default)]
    align: Align,
}
#[derive(Deserialize)]
struct AddImage {
    doc: u32,
    page: usize,
    rect: Rect,
    path: PathBuf,
}
#[derive(Deserialize)]
struct EditText {
    doc: u32,
    page: usize,
    id: String,
    text: String,
    font: Option<Font>,
    size: Option<f64>,
    color: Option<Color>,
}
#[derive(Deserialize)]
struct MoveObject {
    doc: u32,
    page: usize,
    id: String,
    rect: Rect,
}
#[derive(Deserialize)]
struct DeleteObjects {
    doc: u32,
    page: usize,
    ids: Vec<String>,
}
#[derive(Deserialize)]
struct ReplaceImage {
    doc: u32,
    page: usize,
    id: String,
    path: PathBuf,
}

fn register_content(r: &mut Registry) {
    use Permission::Modify;
    r.json("content.objects", |app, a: PageArg| app.session(a.doc)?.read(|d| content::list(d, a.page)));
    r.json("content.add_text", |app, a: AddText| {
        app.session(a.doc)?.edit(Modify, "Add Text", |tx| {
            let (size, color) = (a.size.unwrap_or(12.0), a.color.unwrap_or_default());
            content::add_text(tx, a.page, a.rect, &a.text, a.font, size, color, a.align)
        })
    });
    r.json("content.add_image", |app, a: AddImage| {
        let image = read_file(&a.path)?;
        app.session(a.doc)?.edit(Modify, "Add Image", |tx| content::add_image(tx, a.page, a.rect, &image))
    });
    r.json("content.edit_text", |app, a: EditText| {
        app.session(a.doc)?.edit(Modify, "Edit Text", |tx| {
            content::edit_text(tx, a.page, &a.id, &a.text, a.font, a.size, a.color)
        })
    });
    r.json("content.move", |app, a: MoveObject| {
        app.session(a.doc)?.edit(Modify, "Move Object", |tx| content::relocate(tx, a.page, &a.id, a.rect))
    });
    r.json("content.delete", |app, a: DeleteObjects| {
        app.session(a.doc)?.edit(Modify, "Delete Object", |tx| content::delete(tx, a.page, &a.ids))
    });
    r.json("content.replace_image", |app, a: ReplaceImage| {
        let image = read_file(&a.path)?;
        app.session(a.doc)?.edit(Modify, "Replace Image", |tx| content::replace_image(tx, a.page, &a.id, &image))
    });
}

#[cfg(test)]
mod tests {
    //! Runs every command with the JSON the UI sends.
    use crate::{App, Paths, Reply};
    use serde_json::{json, Value};
    use feiye_core::Result;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    struct Bench {
        app: Arc<App>,
        dir: PathBuf,
    }
    impl Bench {
        fn new(name: &str) -> Bench {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let dir = std::env::temp_dir().join(format!("feiye-edit-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            for f in ["report.pdf", "form.pdf", "secret.pdf"] {
                std::fs::copy(root.join("tests/fixtures").join(f), dir.join(f)).unwrap();
            }
            let sub = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
            let engine = root.join("vendor/pdfium").join(sub).join(feiye_render::library_name());
            let app = App::new(Paths { engine, data: dir.join("data") }, Box::new(|_, _| {})).unwrap();
            Bench { app, dir }
        }
        fn path(&self, f: &str) -> String {
            self.dir.join(f).to_string_lossy().into_owned()
        }
        fn try_run(&self, name: &str, args: Value) -> Result<Value> {
            match self.app.dispatch(name, args)? {
                Reply::Json(v) => Ok(v),
                Reply::Binary(_) => panic!("{name} returned bytes"),
            }
        }
        fn run(&self, name: &str, args: Value) -> Value {
            self.try_run(name, args).unwrap_or_else(|e| panic!("{name}: {e}"))
        }
        fn open(&self, f: &str) -> Value {
            self.run("doc.open", json!({ "path": self.path(f) }))["id"].clone()
        }
        fn count(&self, d: &Value) -> u64 {
            self.run("doc.state", json!({ "doc": d }))["page_count"].as_u64().unwrap()
        }
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn page_and_file_commands() {
        let b = Bench::new("pages");
        let d = b.open("report.pdf");
        b.run("page.rotate", json!({ "doc": d, "degrees": -90 }));
        b.run("page.delete", json!({ "doc": d, "pages": [5] }));
        b.run("page.move", json!({ "doc": d, "pages": [0], "to": 5 }));
        b.run("page.duplicate", json!({ "doc": d, "pages": [0] }));
        b.run("page.insert_blank", json!({ "doc": d, "at": 0, "width": 200, "height": 300 }));
        let n = b.run("page.insert_file", json!({ "doc": d, "at": 1, "path": b.path("form.pdf"), "pages": null }));
        assert_eq!((n, b.count(&d)), (json!(1), 8));
        b.run("page.replace", json!({ "doc": d, "pages": [0], "path": b.path("report.pdf"), "from": 2 }));
        b.run("page.crop", json!({ "doc": d, "pages": [0], "margins": [10, 10, 10, 10] }));
        b.run("page.crop", json!({ "doc": d, "pages": [0], "rect": [0, 0, 100, 100] }));
        b.run("page.crop", json!({ "doc": d, "rect": null }));
        b.run("page.resize", json!({ "doc": d, "pages": [0], "width": 300, "height": 400 }));
        b.run("page.set_labels", json!({ "doc": d, "ranges": [{ "from": 0, "style": "ROMAN" }, { "from": 2, "style": "none", "prefix": "x" }] }));
        assert_eq!(b.run("page.labels", json!({ "doc": d }))[1], "II");

        let separate = json!({ "doc": d, "pages": [0, 1], "path": b.path("out.pdf"), "separate": true, "delete_after": true });
        let files = b.run("page.extract", separate);
        assert!(files.as_array().unwrap().iter().all(|f| Path::new(f.as_str().unwrap()).exists()));
        assert_eq!((files.as_array().unwrap().len(), b.count(&d)), (2, 6));
        for mode in [json!({ "every": 4 }), json!({ "max_mb": 1 }), json!({ "bookmarks": true }), json!({ "ranges": [[0, 1]] })] {
            let files = b.run("page.split", json!({ "doc": d, "dir": b.path(""), "prefix": "part", "mode": mode }));
            assert!(!files.as_array().unwrap().is_empty());
        }

        let files = json!([{ "path": b.path("report.pdf"), "pages": [0, 1] }, { "path": b.path("form.pdf") }]);
        let s = b.run("doc.merge", json!({ "files": files }));
        assert_eq!((&s["page_count"], &s["dirty"], &s["path"]), (&json!(3), &json!(true), &Value::Null));
        let s = b.run("doc.new", json!({ "width": 595, "height": 842, "pages": 2 }));
        assert_eq!((&s["page_count"], &s["dirty"]), (&json!(2), &json!(true)));
    }

    #[test]
    fn structure_and_decoration_commands() {
        let b = Bench::new("structure");
        let d = b.open("report.pdf");
        b.run("decor.header_footer", json!({ "doc": d, "texts": { "tl": "{file}", "br": "{page}/{pages}" }, "size": 9, "color": "#333333" }));
        b.run("decor.watermark", json!({ "doc": d, "text": "DRAFT", "font": { "family": "serif", "bold": true, "italic": false }, "position": "tc", "size": 0 }));
        b.run("decor.background", json!({ "doc": d, "pages": [0], "color": "#eeeeff" }));
        b.run("decor.bates", json!({ "doc": d, "prefix": "A", "position": "bl" }));
        assert_eq!(b.run("decor.list", json!({ "doc": d })), json!(["header_footer", "watermark", "background", "bates"]));
        b.run("decor.remove", json!({ "doc": d, "kind": "bates" }));

        let mut items = b.run("outline.get", json!({ "doc": d }));
        items.as_array_mut().unwrap().push(json!({ "title": "New", "page": 1, "children": [] }));
        b.run("outline.set", json!({ "doc": d, "items": items }));
        let again = b.run("outline.get", json!({ "doc": d }));
        assert_eq!(again.as_array().unwrap().last().unwrap()["title"], "New");

        b.run("attach.add", json!({ "doc": d, "path": b.path("form.pdf"), "description": "x" }));
        let a = b.run("attach.list", json!({ "doc": d }))[0].clone();
        b.run("attach.save", json!({ "doc": d, "id": a["id"], "path": b.path("copy.pdf") }));
        assert_eq!(std::fs::read(b.path("copy.pdf")).unwrap(), std::fs::read(b.path("form.pdf")).unwrap());
        b.run("attach.delete", json!({ "doc": d, "id": a["id"] }));

        assert_eq!(b.run("layer.list", json!({ "doc": d })), json!([]));
        assert!(b.try_run("layer.set", json!({ "doc": d, "id": "1 0", "visible": true })).is_err());
        b.run("link.add", json!({ "doc": d, "page": 0, "rect": [10, 10, 50, 50], "target": { "page": 2, "y": 100 } }));
        let l = b.run("link.list", json!({ "doc": d, "page": 0 })).as_array().unwrap().last().unwrap().clone();
        assert_eq!(l["target"], json!({ "page": 2, "y": 100.0 }));
        b.run("link.update", json!({ "doc": d, "id": l["id"], "target": { "url": "https://example.com" } }));
        b.run("link.delete", json!({ "doc": d, "ids": [l["id"]] }));

        b.run("info.set", json!({ "doc": d, "title": "T", "open_page": 1, "layout": "SinglePage" }));
        let i = b.run("info.get", json!({ "doc": d }));
        assert_eq!((&i["title"], &i["page_sizes"][0]["count"], &i["fonts"][0]["subset"]), (&json!("T"), &json!(6), &json!(false)));
    }

    #[test]
    fn content_commands() {
        let b = Bench::new("content");
        let d = b.open("secret.pdf");
        std::fs::write(b.path("dot.bmp"), {
            let mut v = b"BM\x3a\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x01\0\0\0\x01\0\0\0\x01\0\x18\0".to_vec();
            v.resize(54, 0);
            v.extend([0, 0, 255, 0]);
            v
        })
        .unwrap();
        let pick = |kind: &str| {
            let all = b.run("content.objects", json!({ "doc": d, "page": 0 }));
            all.as_array().unwrap().iter().find(|o| o["kind"] == kind && o["editable"] == true).unwrap()["id"].clone()
        };
        b.run("content.edit_text", json!({ "doc": d, "page": 0, "id": pick("text"), "text": "Hi", "font": null, "size": 20, "color": "#ff0000" }));
        b.run("content.move", json!({ "doc": d, "page": 0, "id": pick("text"), "rect": [100, 100, 200, 130] }));
        b.run("content.replace_image", json!({ "doc": d, "page": 0, "id": pick("image"), "path": b.path("dot.bmp") }));
        b.run("content.add_text", json!({ "doc": d, "page": 0, "rect": [50, 50, 250, 90], "text": "New", "align": "center" }));
        b.run("content.add_image", json!({ "doc": d, "page": 0, "rect": [300, 50, 350, 90], "path": b.path("dot.bmp") }));
        let id = pick("image");
        b.run("content.delete", json!({ "doc": d, "page": 0, "ids": [id] }));
        let gone = b.try_run("content.delete", json!({ "doc": d, "page": 0, "ids": [id] })).unwrap_err();
        assert_eq!(gone.code(), "not_found");
    }
}
