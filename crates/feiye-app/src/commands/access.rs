//! Making documents usable with screen readers.

use super::document::Doc;
use crate::{App, Permission, Registry};
use feiye_convert::tagging;
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, Tx};
use feiye_edit::info;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Deserialize)]
struct Tag {
    doc: u32,
    /// Like "en" or "de-AT".
    language: String,
    /// Throw away tags the document already has.
    #[serde(default)]
    replace: bool,
    title: Option<String>,
    job: Option<String>,
}
#[derive(Deserialize)]
struct Set {
    doc: u32,
    language: Option<String>,
    title: Option<String>,
    /// Descriptions of pictures by id. Empty removes one.
    #[serde(default)]
    alt: BTreeMap<String, String>,
    /// Descriptions of form fields by id.
    #[serde(default)]
    labels: BTreeMap<String, String>,
}
#[derive(Serialize)]
struct Report {
    #[serde(flatten)]
    tags: tagging::Report,
    /// Pages without any text a screen reader could read.
    silent_pages: Vec<usize>,
    signed: bool,
}

pub fn register(r: &mut Registry) {
    r.json("access.check", |app, a: Doc| {
        let s = app.session(a.doc)?;
        let view = s.view();
        let silent = |p: &usize| view.text(*p).is_ok_and(|t| t.chars.iter().all(|c| c.is_whitespace()));
        let silent_pages = (0..view.page_count()).filter(silent).collect();
        s.read(|d| Ok(Report { tags: tagging::check(d), silent_pages, signed: st::is_signed(d) }))
    });
    r.json("access.tag", tag);
    r.json("access.set", |app, a: Set| {
        app.session(a.doc)?.edit(Permission::Modify, "Improve accessibility", |tx| {
            if let Some(l) = &a.language {
                tagging::set_language(tx, l)?;
            }
            set_title(tx, a.title)?;
            a.alt.iter().try_for_each(|(id, alt)| tagging::describe(tx, id, alt))?;
            for (id, label) in a.labels {
                let patch = feiye_forms::Patch { label: Some(label), ..Default::default() };
                feiye_forms::update(tx, &id, &patch)?;
            }
            Ok(())
        })
    });
}

fn set_title(tx: &mut Tx, title: Option<String>) -> Result<()> {
    if title.is_none() {
        return Ok(());
    }
    info::set(tx, &info::Change { title, ..Default::default() })
}

fn tag(app: &Arc<App>, a: Tag) -> Result<serde_json::Value> {
    let s = app.session(a.doc)?;
    s.require(Permission::Modify)?;
    let (doc, revision) = s.work(|w| Ok((w.doc()?.clone(), w.revision())))?;
    if st::is_signed(&doc) {
        return Err(Error::Invalid("This document is signed. Adding tags would break the signature.".into()));
    }
    if tagging::is_tagged(&doc) && !a.replace {
        return Err(Error::Invalid("This document already has accessibility tags.".into()));
    }
    let job = a.job.as_deref().map(|id| app.job(id));
    let model = tagging::plan(&app.engine, &s.view(), &doc, &|done, total| job.as_ref().map_or(Ok(()), |j| j.step(done, total)))?;
    s.with_work(Permission::Modify, |w| {
        if w.revision() != revision {
            return Err(Error::Invalid("The document changed meanwhile. Try again.".into()));
        }
        w.edit("Add accessibility tags", |tx| {
            set_title(tx, a.title)?;
            tagging::apply(tx, &model, &a.language)
        })
    })
    .map(|n| serde_json::json!({ "elements": n }))
}
