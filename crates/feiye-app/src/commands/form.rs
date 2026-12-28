//! Form fields. See docs/COMMANDS.md.

use super::document::Doc;
use crate::{write_atomic, Permission, Registry};
use serde::Deserialize;
use feiye_forms::{DataFormat, FieldValue, Patch};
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

pub fn register(r: &mut Registry) {
    r.json("form.info", |app, a: Doc| app.session(a.doc)?.read(feiye_forms::info));
    r.json("form.list", |app, a: Doc| app.session(a.doc)?.read(feiye_forms::list));
    r.json("form.set", |app, a: Set| {
        app.session(a.doc)?.edit(Permission::FillForms, "Fill in Field", |tx| feiye_forms::set(tx, &a.name, &a.value))
    });
    r.json("form.reset", |app, a: Reset| {
        app.session(a.doc)?.edit(Permission::FillForms, "Reset Form", |tx| feiye_forms::reset(tx, a.names.as_deref()))
    });
    r.json("form.export", |app, a: Export| {
        let s = app.session(a.doc)?;
        let source = s.origin.read().name.clone();
        let data = s.read(|d| feiye_forms::export(d, a.format, &source))?;
        write_atomic(&a.path, &data)
    });
    r.json("form.import", |app, a: Import| {
        let data = std::fs::read(&a.path)?;
        app.session(a.doc)?.edit(Permission::FillForms, "Import Form Data", |tx| feiye_forms::import(tx, &data))
    });
    r.json("form.create", |app, a: Create| {
        app.session(a.doc)?.edit(Permission::Modify, "Add Form Field", |tx| feiye_forms::create(tx, &a.fields))
    });
    r.json("form.update", |app, a: Update| {
        app.session(a.doc)?.edit(Permission::Modify, "Edit Form Field", |tx| feiye_forms::update(tx, &a.id, &a.patch))
    });
    r.json("form.delete", |app, a: Delete| {
        app.session(a.doc)?.edit(Permission::Modify, "Delete Form Field", |tx| feiye_forms::delete(tx, &a.ids))
    });
    r.json("form.flatten", |app, a: Flatten| {
        app.session(a.doc)?.edit(Permission::Modify, "Flatten Form", |tx| feiye_forms::flatten(tx, a.pages.as_deref()))
    });
}
