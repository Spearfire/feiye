//! Comments and markup. See docs/COMMANDS.md.

use crate::{write_atomic, App, Permission, Registry, Session};
use serde::Deserialize;
use feiye_annot::{self as annot, Annot, ExchangeFormat, Kind, Props, Sort, Status, SummaryFormat, SummaryOptions};
use feiye_core::{Point, Rect, Result};
use feiye_render::RenderDoc;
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
    /// Several comments changed as one step.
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

pub fn register(r: &mut Registry) {
    r.json("annot.list", |app, a: List| app.session(a.doc)?.read(|d| annot::list(d, a.page)));
    r.json("annot.add", |app, a: Add| {
        let label = if a.annots.len() == 1 { "Add comment" } else { "Add comments" };
        app.session(a.doc)?.edit(Permission::Annotate, label, |tx| annot::add(tx, a.annots))
    });
    r.json("annot.update", |app, a: Update| {
        app.session(a.doc)?.edit(Permission::Annotate, "Change comment", |tx| {
            let each = |id: &String| annot::update(tx, id, a.patch.clone());
            a.ids.iter().chain(&a.id).map(each).collect::<Result<Vec<_>>>()
        })
    });
    r.json("annot.move", |app, a: Move| {
        app.session(a.doc)?.edit(Permission::Annotate, "Move comment", |tx| annot::shift(tx, &a.ids, a.dx, a.dy))
    });
    r.json("annot.duplicate", |app, a: Duplicate| {
        app.session(a.doc)?.edit(Permission::Annotate, "Paste comment", |tx| annot::duplicate(tx, &a.ids, a.page, a.dx, a.dy))
    });
    r.json("annot.delete", |app, a: Ids| {
        app.session(a.doc)?.edit(Permission::Annotate, "Delete comment", |tx| annot::delete(tx, &a.ids))
    });
    r.json("annot.reply", |app, a: Reply| {
        app.session(a.doc)?.edit(Permission::Annotate, "Reply", |tx| annot::reply(tx, &a.id, &a.contents, &a.author))
    });
    r.json("annot.status", |app, a: SetStatus| {
        app.session(a.doc)?.edit(Permission::Annotate, "Set status", |tx| annot::set_status(tx, &a.id, a.state, &a.author))
    });
    r.json("annot.erase", |app, a: Erase| {
        app.session(a.doc)?.edit(Permission::Annotate, "Erase", |tx| annot::erase(tx, a.page, &a.points, a.radius))
    });
    r.json("annot.flatten", |app, a: Flatten| {
        let pages = a.pages.as_deref();
        app.session(a.doc)?.edit(Permission::Modify, "Flatten comments", |tx| {
            // The form crate first: it can also draw fields that came without an appearance.
            let fields = if a.forms { feiye_forms::flatten(tx, pages)? } else { 0 };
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
        app.session(a.doc)?.edit(Permission::Annotate, "Import comments", |tx| annot::import(tx, &bytes))
    });
    r.json("annot.summary", summary);
    r.json("annot.stamps", |_, _: serde_json::Value| Ok(annot::stamps().iter().map(|s| {
        serde_json::json!({ "id": s.id, "label": s.label, "category": s.category, "color": s.color, "svg": annot::stamp_svg(s) })
    }).collect::<Vec<_>>()));
    r.json("annot.save_attachment", |app, a: SaveAttachment| {
        let (_, bytes) = app.session(a.doc)?.read(|d| annot::attachment(d, &a.id))?;
        write_atomic(&a.path, &bytes)
    });
}

fn summary(app: &Arc<App>, a: Summary) -> Result<()> {
    let s: Arc<Session> = app.session(a.doc)?;
    let name = s.origin.read().name.clone();
    let view = s.view();
    // Quoting the document's text is copying it.
    let may_copy = s.require(Permission::Copy).is_ok();
    let marked = |c: &Annot| if may_copy { marked_text(&view, c) } else { None };
    let options = SummaryOptions { name: &name, sort: a.sort, marked: &marked };
    let bytes = s.read(|d| annot::summary(d, a.format, &options))?;
    write_atomic(&a.path, &bytes)
}

/// The words under a text markup comment.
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
