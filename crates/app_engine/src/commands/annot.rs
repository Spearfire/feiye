use super::named;
use crate::{write_atomic, write_from, App, Permission, Registry, Session};
use serde::Deserialize;
use siren_engine::{self as annot, Annot, ExchangeFormat, Kind, Props, Sort, Status, SummaryFormat, SummaryOptions};
use core_engine::{Color, Point, Rect, Result};
use atlas_engine::Tx;
use apollo_engine::RenderDoc;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Deserialize)]
struct List {
    doc: u32,
    page: Option<usize>,
}
#[derive(Deserialize)]
struct Add {
    doc: u32,
    annots: Vec<Props>,
}
#[derive(Deserialize)]
struct Update {
    doc: u32,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    ids: Vec<String>,
    patch: Props,
}
#[derive(Deserialize)]
struct Move {
    doc: u32,
    ids: Vec<String>,
    dx: f64,
    dy: f64,
}
#[derive(Deserialize)]
struct Duplicate {
    doc: u32,
    ids: Vec<String>,
    page: usize,
    dx: f64,
    dy: f64,
}
#[derive(Deserialize)]
struct Ids {
    doc: u32,
    ids: Vec<String>,
}
#[derive(Deserialize)]
struct Reply {
    doc: u32,
    id: String,
    contents: String,
    #[serde(default)]
    author: String,
}
#[derive(Deserialize)]
struct SetStatus {
    doc: u32,
    id: String,
    state: Status,
    #[serde(default)]
    author: String,
}
#[derive(Deserialize)]
struct Erase {
    doc: u32,
    page: usize,
    points: Vec<Point>,
    radius: f64,
}
#[derive(Deserialize)]
struct Flatten {
    doc: u32,
    pages: Option<Vec<usize>>,
    #[serde(default)]
    forms: bool,
}
#[derive(Deserialize)]
struct Export {
    doc: u32,
    path: PathBuf,
    format: ExchangeFormat,
}
#[derive(Deserialize)]
struct Import {
    doc: u32,
    path: PathBuf,
}
#[derive(Deserialize)]
struct Summary {
    doc: u32,
    path: PathBuf,
    format: SummaryFormat,
    #[serde(default)]
    sort: Sort,
}
#[derive(Deserialize)]
struct SaveAttachment {
    doc: u32,
    id: String,
    path: PathBuf,
}

fn edit<T>(app: &App, doc: u32, verb: &str, ids: &[String], detail: &str, f: impl FnOnce(&mut Tx) -> Result<T>) -> Result<T> {
    let s = app.session(doc)?;
    let (what, pages) = s.read(|d| Ok(annot::what(d, ids)))?;
    s.edit(Permission::Annotate, &named::with(named::on(&format!("{verb} {what}"), &pages), detail), f)
}

fn change(p: &Props) -> (&'static str, String) {
    let color = |c: &Option<Color>| c.as_ref().map_or("None".into(), Color::to_string);
    let points = |n: f64| format!("{} pt", (n * 100.0).round() / 100.0);
    let one_of = [
        p.contents.as_ref().or(p.overlay_text.as_ref()).map(|t| ("Edit Text of", t.clone())),
        p.color.as_ref().map(|c| ("Change Color of", color(c))),
        p.fill.as_ref().map(|c| ("Change Fill of", color(c))),
        p.text_color.as_ref().map(|c| ("Change Text Color of", c.to_string())),
        p.opacity.map(|o| ("Change Opacity of", format!("{:.0}%", o * 100.0))),
        p.width.map(|w| ("Change Line Width of", points(w))),
        p.dash.as_ref().map(|d| ("Change Line Style of", format!("{d:?}"))),
        p.line_ends.as_ref().map(|_| ("Change Line Ends of", String::new())),
        p.font.as_ref().map(|_| ("Change Font of", String::new())),
        p.font_size.map(|s| ("Change Text Size of", points(s))),
        p.align.as_ref().map(|a| ("Align Text of", format!("{a:?}"))),
        p.rotation.map(|_| ("Rotate", String::new())),
        p.locked.map(|on| (if on { "Lock" } else { "Unlock" }, String::new())),
        p.measure.as_ref().map(|_| ("Change Scale of", String::new())),
    ];
    let shape = p.rect.is_some() || p.quads.is_some() || p.points.is_some() || p.strokes.is_some();
    let mut done = one_of.into_iter().flatten();
    match (done.next(), done.next()) {
        (Some(one), None) => one,
        (None, _) if shape => ("Resize", String::new()),
        _ => ("Change", String::new()),
    }
}

fn add(app: &App, a: Add) -> Result<Vec<Annot>> {
    app.session(a.doc)?.with_work(Permission::Annotate, |w| {
        let made = w.edit("Add Comments", |tx| annot::add(tx, a.annots))?;
        let what = annot::name(&made.iter().map(|m| (Some(m.kind), m.subject.clone())).collect::<Vec<_>>());
        let label = named::on(&format!("Add {what}"), &made.iter().map(|m| m.page).collect::<Vec<_>>());
        let detail = match &made[..] {
            [one] => one.measure.as_ref().and_then(|m| m.label.as_deref()).or(one.file_name.as_deref()).or(one.subject.strip_prefix(annot::COUNT)).unwrap_or(&one.contents),
            _ => "",
        };
        if !made.is_empty() {
            w.name_last_step(named::with(label, detail));
        }
        Ok(made)
    })
}

pub fn register(r: &mut Registry) {
    r.json("annot.list", |app, a: List| app.session(a.doc)?.read(|d| annot::list(d, a.page)));
    r.json("annot.add", |app, a: Add| add(app, a));
    r.json("annot.update", |app, a: Update| {
        let ids: Vec<String> = a.ids.into_iter().chain(a.id).collect();
        let (verb, detail) = change(&a.patch);
        edit(app, a.doc, verb, &ids, &detail, |tx| annot::update(tx, &ids, &a.patch))
    });
    r.json("annot.move", |app, a: Move| {
        edit(app, a.doc, "Move", &a.ids, "", |tx| annot::shift(tx, &a.ids, a.dx, a.dy))
    });
    r.json("annot.duplicate", |app, a: Duplicate| {
        let s = app.session(a.doc)?;
        let (what, _) = s.read(|d| Ok(annot::what(d, &a.ids)))?;
        s.edit(Permission::Annotate, &named::on(&format!("Paste {what}"), &[a.page]), |tx| annot::duplicate(tx, &a.ids, a.page, a.dx, a.dy))
    });
    r.json("annot.delete", |app, a: Ids| {
        edit(app, a.doc, "Delete", &a.ids, "", |tx| annot::delete(tx, &a.ids))
    });
    r.json("annot.reply", |app, a: Reply| {
        edit(app, a.doc, "Reply to", std::slice::from_ref(&a.id), &a.contents, |tx| annot::reply(tx, &a.id, &a.contents, &a.author))
    });
    r.json("annot.status", |app, a: SetStatus| {
        let verb = match a.state {
            Status::None => "Clear Status of",
            Status::Accepted => "Accept",
            Status::Cancelled => "Cancel",
            Status::Completed => "Complete",
            Status::Rejected => "Reject",
        };
        edit(app, a.doc, verb, std::slice::from_ref(&a.id), "", |tx| annot::set_status(tx, &a.id, a.state, &a.author))
    });
    r.json("annot.erase", |app, a: Erase| {
        app.session(a.doc)?.edit(Permission::Annotate, &named::on("Erase", &[a.page]), |tx| annot::erase(tx, a.page, &a.points, a.radius))
    });
    r.json("annot.flatten", |app, a: Flatten| {
        let pages = a.pages.as_deref();
        let label = named::on(if a.forms { "Flatten Comments and Fields" } else { "Flatten Comments" }, pages.unwrap_or_default());
        app.session(a.doc)?.edit(Permission::Modify, &label, |tx| {
            let fields = if a.forms { sphinx_engine::flatten(tx, pages)? } else { 0 };
            Ok(fields + annot::flatten(tx, pages, a.forms)?)
        })
    });
    r.json("annot.export", |app, a: Export| {
        let s = app.session(a.doc)?;
        let name = s.origin.read().name.clone();
        let (bytes, count) = s.read(|d| annot::export(d, a.format, &name))?;
        write_atomic(&a.path, &bytes)?;
        Ok(count)
    });
    r.json("annot.import", |app, a: Import| {
        let bytes = std::fs::read(&a.path)?;
        app.session(a.doc)?.edit(Permission::Annotate, &format!("Import Comments from {}", named::file(&a.path)), |tx| annot::import(tx, &bytes))
    });
    r.json("annot.summary", summary);
    r.json("annot.stamps", |_, _: serde_json::Value| Ok(annot::stamps().iter().map(|s| {
        serde_json::json!({ "id": s.id, "label": s.label, "category": s.category, "color": s.color, "svg": annot::stamp_svg(s) })
    }).collect::<Vec<_>>()));
    r.json("annot.save_attachment", |app, a: SaveAttachment| {
        let s = app.session(a.doc)?;
        let (_, bytes) = s.read(|d| annot::attachment(d, &a.id))?;
        let source = s.origin.read().path.clone();
        write_from(source.as_deref(), &a.path, &bytes)
    });
}

fn summary(app: &Arc<App>, a: Summary) -> Result<()> {
    let s: Arc<Session> = app.session(a.doc)?;
    let name = s.origin.read().name.clone();
    let view = s.view();
    let may_copy = s.require(Permission::Copy).is_ok();
    let marked = |c: &Annot| if may_copy { marked_text(&view, c) } else { None };
    let options = SummaryOptions { name: &name, sort: a.sort, marked: &marked };
    let bytes = s.read(|d| annot::summary(d, a.format, &options))?;
    write_atomic(&a.path, &bytes)
}

fn marked_text(view: &Arc<RenderDoc>, c: &Annot) -> Option<String> {
    if !matches!(c.kind, Kind::Highlight | Kind::Underline | Kind::Squiggly | Kind::Strikeout | Kind::Replace | Kind::Redact) {
        return None;
    }
    let text = view.text(c.page).ok()?;
    let mut out = String::new();
    for q in c.quads.as_ref()? {
        let area = Rect::bounding(q.iter().copied())?;
        let hit = |b: &[f32; 4]| {
            let r = Rect::from(b.map(f64::from));
            !r.is_empty() && area.contains([(r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0])
        };
        let first = text.boxes.iter().position(hit)?;
        let last = text.boxes.iter().rposition(hit)?;
        out.push_str(&text.range_string(first, last + 1));
        out.push(' ');
    }
    Some(out)
}
