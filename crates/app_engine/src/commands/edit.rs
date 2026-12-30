use super::document::Doc;
use super::{finish_for_disk, named};
use crate::session::State;
use crate::{write_atomic, write_from, App, Origin, Permission, Registry, Session};
use serde::{Deserialize, Serialize};
use content_engine::{Align, Font};
use core_engine::{Color, Error, Rect, Result};
use apollo_engine::SearchQuery;
use atlas_engine::lopdf::Document;
use atlas_engine::{ReuseSecurity, SaveStyle, Tx, WorkingDoc};
use vulcan_engine::{attach, content, decor, info, labels, layers, links, new_doc, outline, pages, selection, Source, Target};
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

fn on_pages<T>(
    app: &App,
    doc: u32,
    need: Permission,
    label: impl FnOnce(&str) -> String,
    pages: &Pages,
    f: impl FnOnce(&mut Tx, &[usize]) -> Result<T>,
) -> Result<T> {
    let s = app.session(doc)?;
    s.require(need)?;
    let count = s.read(|d| Ok(atlas_engine::structure::pages(d).len()))?;
    let pages = selection(pages.as_deref(), count)?;
    s.edit(need, &label(&named::pages(&pages, count)), |tx| f(tx, &pages))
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

fn open_source(app: &App, path: &Path, password: Option<&str>) -> Result<Session> {
    let bytes = read_file(path)?;
    let bytes = if vulcan_engine::is_image(&bytes) { new_doc::from_image(&bytes)?.bytes().to_vec() } else { bytes };
    open_bytes(app, path, bytes, password)
}

fn open_bytes(app: &App, path: &Path, bytes: Vec<u8>, password: Option<&str>) -> Result<Session> {
    if let Some(s) = app.sessions().into_iter().find(|s| s.origin.read().path.as_deref() == Some(path)) {
        return copy_of(app, &s);
    }
    let password = super::security::unlock(app, &bytes, password)?;
    let s = Session::open(0, app.engine.clone(), Origin::default(), bytes, password.as_deref())?;
    s.require(Permission::Copy)?;
    Ok(s)
}

fn copy_of(app: &App, s: &Session) -> Result<Session> {
    s.require(Permission::Copy)?;
    let bytes = s.work(|w| Ok(w.bytes().to_vec()))?;
    Session::open(0, app.engine.clone(), Origin::default(), bytes, None)
}

fn open_new(app: &App, name: &str, doc: WorkingDoc) -> Result<State> {
    let origin = Origin { path: None, name: name.into() };
    let s = app.add_session(|id| Session::open(id, app.engine.clone(), origin, doc.bytes().to_vec(), None))?;
    s.work(|w| {
        w.mark_unsaved();
        Ok(())
    })?;
    Ok(s.state())
}

fn free_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(format!("{name}.pdf"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(format!("{name} ({n}).pdf"))).find(|p| !p.exists()).unwrap_or(first)
}

fn write_part(security: &Option<ReuseSecurity>, mut doc: WorkingDoc, path: &Path) -> Result<()> {
    doc.set_security(security.clone());
    write_atomic(path, &finish_for_disk(&mut doc, SaveStyle::Compact)?)
}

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
        on_pages(app, a.doc, Assemble, |p| format!("Rotate {p} {}", match a.degrees.rem_euclid(360) { 90 => "Right", 270 => "Left", _ => "Upside Down" }), &a.pages, |tx, p| pages::rotate(tx, p, a.degrees))
    });
    r.json("page.delete", |app, a: PageList| {
        on_pages(app, a.doc, Assemble, |p| format!("Delete {p}"), &Some(a.pages), pages::delete)
    });
    r.json("page.move", |app, a: Move| {
        on_pages(app, a.doc, Assemble, |p| if a.to == 0 { format!("Move {p} to the Start") } else { format!("Move {p} after Page {}", a.to) }, &Some(a.pages), |tx, p| pages::relocate(tx, p, a.to))
    });
    r.json("page.duplicate", |app, a: PageList| {
        on_pages(app, a.doc, Assemble, |p| format!("Duplicate {p}"), &Some(a.pages), pages::duplicate)
    });
    r.json("page.insert_blank", |app, a: Blank| {
        let count = a.count.unwrap_or(1);
        app.session(a.doc)?
            .edit(Assemble, &format!("Insert {} at Page {}", named::counted(count, "Blank Page"), a.at + 1), |tx| pages::insert_blank(tx, a.at, a.width, a.height, count))
    });
    r.json("page.insert_file", insert_file);
    r.json("page.replace", |app, a: Replace| {
        app.session(a.doc)?.require(Modify)?;
        let other = open_source(app, &a.path, a.password.as_deref())?;
        other.read(|d| {
            let source = Source::new(d);
            on_pages(app, a.doc, Modify, |p| format!("Replace {p} from {}", named::file(&a.path)), &Some(a.pages), |tx, p| pages::replace(tx, p, &source, a.from))
        })
    });
    r.json("page.crop", |app, a: CropArg| {
        let crop = match (a.rect, a.margins) {
            (Some(r), _) => pages::Crop::To(r),
            (None, Some(m)) => pages::Crop::Margins(m),
            (None, None) => pages::Crop::Reset,
        };
        let verb = if matches!(crop, pages::Crop::Reset) { "Reset Crop of" } else { "Crop" };
        on_pages(app, a.doc, Modify, |p| format!("{verb} {p}"), &a.pages, |tx, p| pages::crop(tx, p, &crop))
    });
    r.json("page.resize", |app, a: Resize| {
        on_pages(app, a.doc, Modify, |p| format!("Resize {p}: {:.0} × {:.0} pt", a.width, a.height), &a.pages, |tx, p| {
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
    if vulcan_engine::is_image(&bytes) {
        s.edit(Permission::Assemble, &format!("Insert {} at Page {}", named::file(&a.path), a.at + 1), |tx| pages::insert_image(tx, a.at, &bytes))?;
        return Ok(1);
    }
    let other = open_bytes(app, &a.path, bytes, a.password.as_deref())?;
    other.read(|d| {
        let source = Source::new(d);
        let which = selection(a.pages.as_deref(), source.pages.len())?;
        let label = format!("Insert {} from {} at Page {}", named::counted(which.len(), "Page"), named::file(&a.path), a.at + 1);
        s.edit(Permission::Assemble, &label, |tx| pages::insert(tx, a.at, &source, &which))
    })
}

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
        let (dir, name) = (a.path.parent().unwrap_or(Path::new("")), stem(&named::file(&a.path)));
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
        s.edit(Permission::Assemble, &format!("Extract {}", named::pages(&which, 0)), |tx| pages::delete(tx, &which))?;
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
        progress(n, a.files.len() * 2)?;
        if let Some(id) = f.doc {
            let s = app.session(id)?;
            names.push(stem(&s.origin.read().name));
            files.push(copy_of(app, &s)?);
            continue;
        }
        names.push(stem(&named::file(&f.path)));
        let named = |e: Error| match e {
            Error::PasswordRequired | Error::BadPassword | Error::CertificatePassword(_) | Error::NotFound(_) => e,
            e => Error::Invalid(format!("{}: {e}", named::file(&f.path))),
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
        on_pages(app, a.doc, Modify, |p| format!("Add Header and Footer to {p}"), &a.pages, |tx, p| {
            let names = decor::Names { title: info::title(tx).unwrap_or_else(|| stem(&file)), file };
            decor::header_footer(tx, p, &a.options, &names)
        })
    });
    r.json("decor.watermark", |app, a: WatermarkArg| {
        let image = read_optional(&a.image_path)?;
        on_pages(app, a.doc, Modify, |p| format!("Add Watermark to {p}"), &a.pages, |tx, p| {
            decor::watermark(tx, p, &a.options, image.as_deref())
        })
    });
    r.json("decor.background", |app, a: Background| {
        let image = read_optional(&a.image_path)?;
        on_pages(app, a.doc, Modify, |p| format!("Add Background to {p}"), &a.pages, |tx, p| {
            decor::background(tx, p, a.color, image.as_deref(), a.opacity)
        })
    });
    r.json("decor.bates", |app, a: Decorate<decor::Bates>| {
        on_pages(app, a.doc, Modify, |p| format!("Add Bates Numbers to {p}"), &a.pages, |tx, p| decor::bates(tx, p, &a.options).map(|_| ()))
    });
    r.json("decor.list", |app, a: Doc| app.session(a.doc)?.read(|d| Ok(decor::list(d))));
    r.json("decor.remove", |app, a: RemoveDecor| {
        let what = match a.kind {
            decor::Kind::HeaderFooter => "Header and Footer",
            decor::Kind::Watermark => "Watermark",
            decor::Kind::Background => "Background",
            decor::Kind::Bates => "Bates Numbers",
        };
        app.session(a.doc)?.edit(Modify, &format!("Remove {what}"), |tx| decor::remove(tx, a.kind).map(|_| ()))
    });
}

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
        app.session(a.doc)?.edit(Modify, &format!("Attach {}", named::file(&a.path)), |tx| {
            attach::add(tx, &named::file(&a.path), a.description.as_deref(), data, modified).map(|_| ())
        })
    });
    r.json("attach.save", |app, a: AttachSave| {
        let s = app.session(a.doc)?;
        s.require(Copy)?;
        let source = s.origin.read().path.clone();
        write_from(source.as_deref(), &a.path, &s.read(|d| attach::data(d, &a.id))?)
    });
    r.json("attach.delete", |app, a: ById| {
        let s = app.session(a.doc)?;
        let name = s.read(|d| Ok(attach::list(d).into_iter().find(|f| f.id == a.id)))?.map_or("Attachment".into(), |f| f.name);
        s.edit(Modify, &format!("Delete {name}"), |tx| attach::delete(tx, &a.id))
    });

    r.json("layer.list", |app, a: Doc| app.session(a.doc)?.read(|d| Ok(layers::list(d))));
    r.json("layer.set", |app, a: LayerSet| {
        let s = app.session(a.doc)?;
        let name = s.read(|d| Ok(layers::list(d).into_iter().find(|l| l.id == a.id)))?.map_or(String::new(), |l| l.name);
        s.edit(FillForms, &format!("{} Layer {name}", if a.visible { "Show" } else { "Hide" }), |tx| layers::set(tx, &a.id, a.visible))
    });

    r.json("link.list", |app, a: PageArg| app.session(a.doc)?.read(|d| links::list(d, a.page)));
    r.json("link.add", |app, a: LinkAdd| {
        let to = match &a.target {
            Target::Page { page, .. } => named::pages(&[*page], 0),
            Target::Url { url } => url.clone(),
            _ => String::new(),
        };
        app.session(a.doc)?.edit(Modify, &named::with(named::on("Add Link", &[a.page]), &to), |tx| links::add(tx, a.page, a.rect, &a.target))
    });
    r.json("link.update", |app, a: LinkUpdate| {
        app.session(a.doc)?.edit(Modify, "Edit Link", |tx| links::update(tx, &a.id, a.rect, a.target.as_ref()))
    });
    r.json("link.delete", |app, a: ByIds| {
        app.session(a.doc)?.edit(Modify, &format!("Delete {}", named::counted(a.ids.len(), "Link")), |tx| links::delete(tx, &a.ids))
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
struct ReplaceText {
    doc: u32,
    query: SearchQuery,
    with: String,
    /// The page and the first character of the only match to replace.
    only: Option<(usize, usize)>,
    job: Option<String>,
}
#[derive(Serialize, Default)]
struct ReplacedText {
    replaced: usize,
    missed: usize,
    /// The pages on which a line has become too long.
    long: Vec<usize>,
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

const MOST_MATCHES: usize = 100_000;

fn replace_text(app: &Arc<App>, a: ReplaceText) -> Result<ReplacedText> {
    let s = app.session(a.doc)?;
    s.require(Permission::Modify)?;
    let view = s.view();
    let pages = a.only.map_or(0..view.page_count(), |(p, _)| p..p + 1);
    let hits = view.search(&a.query, pages, MOST_MATCHES)?;
    let middle = |r: &Rect| [(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0];
    let wanted = match a.only {
        Some((_, start)) => Some(hits.iter().find(|h| h.start == start).ok_or_else(|| Error::NotFound("The page has changed. Search again.".into()))?),
        None => None,
    };
    let progress = super::convert::track(app, &a.job);
    let label = named::with("Replace Text".into(), &format!("{} → {}", a.query.text, a.with));
    s.edit(Permission::Modify, &label, |tx| {
        let mut out = ReplacedText::default();
        let on: Vec<_> = hits.chunk_by(|a, b| a.page == b.page).collect();
        for (n, hits) in on.iter().enumerate() {
            progress(n, on.len())?;
            let page = hits[0].page;
            let done = content::replace(tx, page, &|o| {
                let Some(text) = &o.text else { return Ok(None) };
                let inside = |h: &apollo_engine::SearchHit| h.rects.first().is_some_and(|r| o.rect.contains(middle(r)));
                let only = match wanted {
                    Some(w) if !inside(w) => return Ok(None),
                    Some(w) => hits.iter().filter(|h| inside(h)).position(|h| h.start == w.start),
                    None => None,
                };
                let (new, count) = a.query.replace(text, &a.with, only)?;
                Ok((count > 0).then_some((new, count)))
            })?;
            out.replaced += done.count;
            if done.long {
                out.long.push(page);
            }
        }
        if out.replaced == 0 {
            return Err(Error::Unsupported("This text cannot be replaced. It runs over two lines, or it is part of a picture or a reusable graphic.".into()));
        }
        out.missed = if wanted.is_some() { 0 } else { hits.len().saturating_sub(out.replaced) };
        Ok(out)
    })
}

fn register_content(r: &mut Registry) {
    use Permission::Modify;
    r.json("content.replace", replace_text);
    r.json("content.objects", |app, a: PageArg| app.session(a.doc)?.read(|d| content::list(d, a.page)));
    r.json("content.add_text", |app, a: AddText| {
        app.session(a.doc)?.edit(Modify, &named::with(named::on("Add Text", &[a.page]), &a.text), |tx| {
            let (size, color) = (a.size.unwrap_or(12.0), a.color.unwrap_or_default());
            content::add_text(tx, a.page, a.rect, &a.text, a.font, size, color, a.align)
        })
    });
    r.json("content.add_image", |app, a: AddImage| {
        let image = read_file(&a.path)?;
        app.session(a.doc)?.edit(Modify, &named::on(&format!("Add {}", named::file(&a.path)), &[a.page]), |tx| content::add_image(tx, a.page, a.rect, &image))
    });
    r.json("content.edit_text", |app, a: EditText| {
        app.session(a.doc)?.edit(Modify, &named::with(named::on("Edit Text", &[a.page]), &a.text), |tx| {
            content::edit_text(tx, a.page, &a.id, &a.text, a.font, a.size, a.color)
        })
    });
    r.json("content.move", |app, a: MoveObject| {
        app.session(a.doc)?.edit(Modify, &named::on("Move Object", &[a.page]), |tx| content::relocate(tx, a.page, &a.id, a.rect))
    });
    r.json("content.delete", |app, a: DeleteObjects| {
        app.session(a.doc)?.edit(Modify, &named::on(&format!("Delete {}", named::counted(a.ids.len(), "Object")), &[a.page]), |tx| content::delete(tx, a.page, &a.ids))
    });
    r.json("content.replace_image", |app, a: ReplaceImage| {
        let image = read_file(&a.path)?;
        app.session(a.doc)?.edit(Modify, &named::on("Replace Image", &[a.page]), |tx| content::replace_image(tx, a.page, &a.id, &image))
    });
}

#[cfg(test)]
mod tests {
    use crate::{App, Paths, Reply};
    use serde_json::{json, Value};
    use core_engine::Result;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    struct Bench {
        app: Arc<App>,
        dir: PathBuf,
    }
    impl Bench {
        fn new(name: &str) -> Bench {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let dir = std::env::temp_dir().join(format!("vulcan_engine-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            for f in ["report.pdf", "form.pdf", "secret.pdf"] {
                std::fs::copy(root.join("tests/fixtures").join(f), dir.join(f)).unwrap();
            }
            let sub = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
            let library = root.join("vendor/pdfium").join(sub).join(apollo_engine::library_name());
            let app = App::new(Paths { library, copies: std::env::current_exe().unwrap().with_file_name("engine"), folder: dir.clone(), fonts: root.join("apps/desktop/src-tauri/fonts") }, Box::new(|_, _| {})).unwrap();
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
        fn steps(&self, d: &Value) -> Value {
            self.run("doc.history", json!({ "doc": d }))["steps"].clone()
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
    fn steps_say_what_was_done_and_where() {
        let b = Bench::new("steps");
        let d = b.open("report.pdf");
        std::fs::write(b.dir.join("notes.txt"), "x").unwrap();
        let square = b.run("annot.add", json!({ "doc": d, "annots": [{ "page": 2, "kind": "square", "rect": [100, 100, 200, 200] }] }))[0]["id"].clone();
        for patch in [json!({ "color": "#00ff00" }), json!({ "rect": [100, 100, 220, 220] }), json!({ "contents": "x" }), json!({ "color": "#ff0000", "width": 3 }), json!({ "locked": true }), json!({ "locked": false })] {
            b.run("annot.update", json!({ "doc": d, "ids": [square], "patch": patch }));
        }
        b.run("annot.move", json!({ "doc": d, "ids": [square], "dx": 5, "dy": 5 }));
        b.run("annot.reply", json!({ "doc": d, "id": square, "contents": "yes" }));
        b.run("annot.status", json!({ "doc": d, "id": square, "state": "Accepted" }));
        b.run("page.rotate", json!({ "doc": d, "pages": [0, 1, 3], "degrees": -90 }));
        b.run("page.crop", json!({ "doc": d, "margins": [10, 10, 10, 10] }));
        b.run("page.insert_file", json!({ "doc": d, "at": 1, "path": b.path("form.pdf"), "pages": null }));
        b.run("page.delete", json!({ "doc": d, "pages": [1] }));
        b.run("attach.add", json!({ "doc": d, "path": b.path("notes.txt") }));
        let id = b.run("attach.list", json!({ "doc": d }))[0]["id"].clone();
        b.run("attach.delete", json!({ "doc": d, "id": id }));
        b.run("redact.effect", json!({ "doc": d, "page": 3, "rect": [10, 10, 60, 60], "effect": "blackout" }));
        let line = json!({ "page": 0, "kind": "distance", "points": [[100, 100], [172, 100]], "measure": { "scale": 25.4 / 72.0, "unit": "mm", "precision": 1 } });
        b.run("annot.add", json!({ "doc": d, "annots": [line] }));
        b.run("page.move", json!({ "doc": d, "pages": [0], "to": 3 }));
        assert_eq!(b.steps(&d), json!([
            "Add Rectangle on Page 3", "Change Color of Rectangle on Page 3: #00ff00", "Resize Rectangle on Page 3", "Edit Text of Rectangle on Page 3: x",
            "Change Rectangle on Page 3", "Lock Rectangle on Page 3", "Unlock Rectangle on Page 3", "Move Rectangle on Page 3",
            "Reply to Rectangle on Page 3: yes", "Accept Rectangle on Page 3", "Rotate Pages 1-2, 4 Left", "Crop All Pages",
            "Insert Page from form.pdf at Page 2", "Delete Page 2", "Attach notes.txt", "Delete notes.txt", "Black Out Area on Page 4",
            "Add Distance on Page 1: 25.4 mm", "Move Page 1 after Page 3",
        ]));

        let marked = b.open("report.pdf");
        let stroke = json!([[[100, 100], [104, 96], [112, 110]]]);
        for (kind, subject) in [("ink", "Check Mark"), ("ink", "Cross Mark"), ("circle", "Dot"), ("ink", "Fill and Sign"), ("ink", "")] {
            b.run("annot.add", json!({ "doc": marked, "annots": [{ "page": 0, "kind": kind, "strokes": stroke, "rect": [100, 96, 112, 110], "subject": subject }] }));
        }
        let date = b.run("annot.add", json!({ "doc": marked, "annots": [{ "page": 0, "kind": "typewriter", "rect": [80, 700, 80, 700], "contents": "2001-12-03", "subject": "Date" }] }))[0]["id"].clone();
        b.run("annot.move", json!({ "doc": marked, "ids": [date], "dx": 5, "dy": 5 }));
        let steps = b.steps(&marked);
        assert_eq!(steps.as_array().unwrap()[19..], *json!([
            "Add Check Mark on Page 1", "Add Cross Mark on Page 1", "Add Dot on Page 1", "Add Mark on Page 1", "Add Pencil on Page 1",
            "Add Date on Page 1: 2001-12-03", "Move Date on Page 1",
        ]).as_array().unwrap());

        let form = b.open("form.pdf");
        let fields = b.run("form.list", json!({ "doc": form }));
        let of = |kind: &str| fields.as_array().unwrap().iter().find(|f| f["kind"] == kind).unwrap().clone();
        let (text, tick) = (of("text"), of("checkbox"));
        b.run("form.set", json!({ "doc": form, "name": text["name"], "value": "Jane  Doe" }));
        b.run("form.set", json!({ "doc": form, "name": text["name"], "value": "" }));
        b.run("form.update", json!({ "doc": form, "id": text["id"], "patch": { "password": true } }));
        b.run("form.set", json!({ "doc": form, "name": text["name"], "value": "secret" }));
        b.run("form.set", json!({ "doc": form, "name": tick["name"], "value": tick["on_value"] }));
        let steps = b.steps(&form).to_string();
        assert!(steps.contains(": Jane Doe") && steps.contains("\"Clear ") && steps.contains("\"Check "), "{steps}");
        assert!(!steps.contains("secret"), "what is typed into a password field is never shown: {steps}");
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
