use super::document::Doc;
use super::batch::{Hidden, Input};
use super::{named, reason, sturdy};
use crate::{write_atomic, App, Permission, Registry};
use core_engine::{Error, Result};
use serde::{Deserialize, Serialize};
use sphinx_engine::{DataFormat, Field, FieldValue, Kind, Patch};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Deserialize)]
struct Set {
    doc: u32,
    name: String,
    #[serde(default)]
    value: FieldValue,
}
#[derive(Deserialize)]
struct Reset {
    doc: u32,
    names: Option<Vec<String>>,
}
#[derive(Deserialize)]
struct Export {
    doc: u32,
    path: PathBuf,
    format: DataFormat,
}
#[derive(Deserialize)]
struct Import {
    doc: u32,
    path: PathBuf,
}
#[derive(Deserialize)]
struct Fill {
    doc: u32,
    label: String,
    values: Vec<(String, FieldValue)>,
}
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Sheet {
    Xlsx,
    Csv,
}
#[derive(Deserialize)]
struct Collect {
    files: Vec<Input>,
    path: PathBuf,
    format: Sheet,
    job: Option<String>,
}
#[derive(Serialize)]
struct Left {
    name: String,
    reason: String,
}
#[derive(Serialize)]
struct Collected {
    forms: usize,
    fields: usize,
    left: Vec<Left>,
}
#[derive(Deserialize)]
struct Create {
    doc: u32,
    fields: Vec<Patch>,
}
#[derive(Deserialize)]
struct Update {
    doc: u32,
    id: String,
    patch: Patch,
}
#[derive(Deserialize)]
struct Delete {
    doc: u32,
    ids: Vec<String>,
}
#[derive(Deserialize)]
struct Flatten {
    doc: u32,
    pages: Option<Vec<usize>>,
}

fn filled(a: &Set, field: Option<&Field>) -> String {
    let name = field.map(|f| f.label.trim()).filter(|l| !l.is_empty()).or(a.name.rsplit('.').next()).unwrap_or("Field");
    let value = match &a.value {
        FieldValue::Null => String::new(),
        FieldValue::One(v) => v.clone(),
        FieldValue::Many(v) => v.join(", "),
    };
    if value.is_empty() || value == "Off" {
        return format!("Clear {name}");
    }
    match field {
        Some(f) if f.kind == Kind::Checkbox => format!("Check {name}"),
        Some(f) if !f.password => named::with(format!("Fill in {name}"), &value),
        _ => format!("Fill in {name}"),
    }
}

fn collect(app: &Arc<App>, a: Collect) -> Result<Collected> {
    let progress = super::convert::track(app, &a.job);
    let mut rows = vec![vec!["File".to_string()]];
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut left = vec![];
    for (i, file) in a.files.iter().enumerate() {
        progress(i, a.files.len())?;
        let name = match file.doc {
            Some(id) => app.session(id)?.origin.read().name.clone(),
            None => named::file(file.path.as_deref().unwrap_or("".as_ref())),
        };
        match sturdy(|| answers(app, file)) {
            Ok(list) => {
                let mut row = vec![name];
                for (name, value) in list {
                    let column = *at.entry(name).or_insert_with_key(|n| {
                        rows[0].push(n.clone());
                        rows[0].len() - 1
                    });
                    row.resize(row.len().max(column + 1), String::new());
                    row[column] = value;
                }
                rows.push(row);
            }
            Err(e) => left.push(Left { name, reason: reason(&e) }),
        }
    }
    let (forms, fields) = (rows.len() - 1, rows[0].len() - 1);
    if forms == 0 {
        return Err(Error::NotFound(left.pop().filter(|_| a.files.len() == 1).map_or_else(|| "None of these files has a form that can be read.".into(), |l| l.reason)));
    }
    rows.iter_mut().for_each(|r| r.resize(fields + 1, String::new()));
    write_atomic(&a.path, &if a.format == Sheet::Xlsx { mercury_engine::export::spreadsheet(&rows)? } else { sphinx_engine::table(&rows) })?;
    progress(a.files.len(), a.files.len())?;
    Ok(Collected { forms, fields, left })
}

fn answers(app: &Arc<App>, file: &Input) -> Result<Vec<(String, String)>> {
    let list = Hidden::open(app, file)?.1.read(|d| Ok(sphinx_engine::answers(d)))?;
    if list.is_empty() {
        return Err(Error::NotFound("It has no form fields.".into()));
    }
    Ok(list)
}

pub fn register(r: &mut Registry) {
    r.json("form.collect", collect);
    r.json("form.fill", |app, a: Fill| app.session(a.doc)?.edit(Permission::FillForms, &a.label, |tx| sphinx_engine::fill(tx, &a.values)));
    r.json("form.info", |app, a: Doc| app.session(a.doc)?.read(sphinx_engine::info));
    r.json("form.list", |app, a: Doc| app.session(a.doc)?.read(sphinx_engine::list));
    r.json("form.set", |app, a: Set| {
        let s = app.session(a.doc)?;
        let field = s.read(sphinx_engine::list)?.into_iter().find(|f| f.name == a.name);
        s.edit(Permission::FillForms, &filled(&a, field.as_ref()), |tx| sphinx_engine::set(tx, &a.name, &a.value))
    });
    r.json("form.reset", |app, a: Reset| {
        let label = a.names.as_ref().map_or("Reset Form".into(), |n| format!("Reset {}", named::counted(n.len(), "Field")));
        app.session(a.doc)?.edit(Permission::FillForms, &label, |tx| sphinx_engine::reset(tx, a.names.as_deref()))
    });
    r.json("form.export", |app, a: Export| {
        let s = app.session(a.doc)?;
        let source = s.origin.read().name.clone();
        let data = s.read(|d| sphinx_engine::export(d, a.format, &source))?;
        write_atomic(&a.path, &data)
    });
    r.json("form.import", |app, a: Import| {
        let data = std::fs::read(&a.path)?;
        app.session(a.doc)?.edit(Permission::FillForms, &format!("Import Form Data from {}", named::file(&a.path)), |tx| sphinx_engine::import(tx, &data))
    });
    r.json("form.create", |app, a: Create| {
        let pages: Vec<usize> = a.fields.iter().filter_map(|f| f.page).collect();
        let label = named::on(&format!("Add {}", named::counted(a.fields.len(), "Form Field")), &pages);
        app.session(a.doc)?.edit(Permission::Modify, &label, |tx| sphinx_engine::create(tx, &a.fields))
    });
    r.json("form.update", |app, a: Update| {
        app.session(a.doc)?.edit(Permission::Modify, "Edit Form Field", |tx| sphinx_engine::update(tx, &a.id, &a.patch))
    });
    r.json("form.delete", |app, a: Delete| {
        app.session(a.doc)?.edit(Permission::Modify, &format!("Delete {}", named::counted(a.ids.len(), "Form Field")), |tx| sphinx_engine::delete(tx, &a.ids))
    });
    r.json("form.flatten", |app, a: Flatten| {
        app.session(a.doc)?.edit(Permission::Modify, &named::on("Flatten Form", a.pages.as_deref().unwrap_or_default()), |tx| sphinx_engine::flatten(tx, a.pages.as_deref()))
    });
}
