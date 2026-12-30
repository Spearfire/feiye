use crate::{App, Permission, Registry};
use core_engine::{Error, Result};
use mercury_engine::headings::{self, Heading};
use serde::Deserialize;
use std::sync::Arc;
use vulcan_engine::{contents, outline};

#[derive(Deserialize)]
struct Detect {
    doc: u32,
    job: Option<String>,
}
#[derive(Deserialize)]
struct Contents {
    doc: u32,
    #[serde(default)]
    title: String,
    levels: usize,
    #[serde(default)]
    at: usize,
    job: Option<String>,
}

pub fn register(r: &mut Registry) {
    r.json("outline.from_headings", |app, a: Detect| {
        let s = app.session(a.doc)?;
        s.require(Permission::Assemble)?;
        let found = find(app, a.doc, &a.job)?;
        let count = found.len();
        s.edit(Permission::Assemble, "Make Bookmarks from Headings", |tx| outline::set(tx, &nested(&mut found.into_iter().peekable(), 1)))?;
        Ok(count)
    });
    r.json("outline.contents", |app, a: Contents| {
        let s = app.session(a.doc)?;
        s.require(Permission::Assemble)?;
        let mut list = s.read(|d| Ok(contents::entries(&outline::get(d))))?;
        if list.is_empty() {
            let entry = |h: Heading| contents::Entry { title: h.title, level: h.level, page: h.page, y: Some(h.y) };
            list = find(app, a.doc, &a.job)?.into_iter().map(entry).collect();
        }
        s.edit(Permission::Assemble, "Add a Contents Page", |tx| contents::insert(tx, &a.title, &list, a.levels, a.at))
    });
}

fn find(app: &Arc<App>, doc: u32, job: &Option<String>) -> Result<Vec<Heading>> {
    let s = app.session(doc)?;
    let (copy, view) = s.read(|d| Ok((d.clone(), s.view())))?;
    let found = headings::find(&app.engine, &view, &copy, &super::convert::track(app, job))?;
    if found.is_empty() {
        return Err(Error::NotFound("No headings were found. They are recognized by letters that are larger than the rest of the text.".into()));
    }
    Ok(found)
}

fn nested(list: &mut std::iter::Peekable<std::vec::IntoIter<Heading>>, level: usize) -> Vec<outline::Item> {
    let mut out: Vec<outline::Item> = vec![];
    while let Some(h) = list.next_if(|h| h.level >= level) {
        let children = nested(list, h.level + 1);
        out.push(outline::Item { title: h.title, page: Some(h.page), y: Some(h.y), open: level == 1, children, ..Default::default() });
    }
    out
}
