use super::document::Doc;
use super::named;
use crate::{write_atomic, Permission, Registry};
use serde::Deserialize;
use form_engine::{DataFormat, Field, FieldValue, Kind, Patch};
use std::path::PathBuf;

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

pub fn register(r: &mut Registry) {
    r.json("form.info", |app, a: Doc| app.session(a.doc)?.read(form_engine::info));
    r.json("form.list", |app, a: Doc| app.session(a.doc)?.read(form_engine::list));
    r.json("form.set", |app, a: Set| {
        let s = app.session(a.doc)?;
        let field = s.read(form_engine::list)?.into_iter().find(|f| f.name == a.name);
        s.edit(Permission::FillForms, &filled(&a, field.as_ref()), |tx| form_engine::set(tx, &a.name, &a.value))
    });
    r.json("form.reset", |app, a: Reset| {
        let label = a.names.as_ref().map_or("Reset Form".into(), |n| format!("Reset {}", named::counted(n.len(), "Field")));
        app.session(a.doc)?.edit(Permission::FillForms, &label, |tx| form_engine::reset(tx, a.names.as_deref()))
    });
    r.json("form.export", |app, a: Export| {
        let s = app.session(a.doc)?;
        let source = s.origin.read().name.clone();
        let data = s.read(|d| form_engine::export(d, a.format, &source))?;
        write_atomic(&a.path, &data)
    });
    r.json("form.import", |app, a: Import| {
        let data = std::fs::read(&a.path)?;
        app.session(a.doc)?.edit(Permission::FillForms, &format!("Import Form Data from {}", named::file(&a.path)), |tx| form_engine::import(tx, &data))
    });
    r.json("form.create", |app, a: Create| {
        let pages: Vec<usize> = a.fields.iter().filter_map(|f| f.page).collect();
        let label = named::on(&format!("Add {}", named::counted(a.fields.len(), "Form Field")), &pages);
        app.session(a.doc)?.edit(Permission::Modify, &label, |tx| form_engine::create(tx, &a.fields))
    });
    r.json("form.update", |app, a: Update| {
        app.session(a.doc)?.edit(Permission::Modify, "Edit Form Field", |tx| form_engine::update(tx, &a.id, &a.patch))
    });
    r.json("form.delete", |app, a: Delete| {
        app.session(a.doc)?.edit(Permission::Modify, &format!("Delete {}", named::counted(a.ids.len(), "Form Field")), |tx| form_engine::delete(tx, &a.ids))
    });
    r.json("form.flatten", |app, a: Flatten| {
        app.session(a.doc)?.edit(Permission::Modify, &named::on("Flatten Form", a.pages.as_deref().unwrap_or_default()), |tx| form_engine::flatten(tx, a.pages.as_deref()))
    });
}
