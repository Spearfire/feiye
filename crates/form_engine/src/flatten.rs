use crate::appearance::{self, form_bounds};
use crate::author::{annots, remove_widgets, unsigned};
use crate::fill::{fillable, settle};
use crate::tree::{Form, Widget};
use content_engine::{append_to_page, Canvas, Layer};
use core_engine::{Error, Matrix, Rect, Result};
use document_engine::lopdf::{Object, ObjectId};
use document_engine::{structure as st, Tx};
use std::collections::{BTreeMap, BTreeSet};

pub fn flatten(tx: &mut Tx, pages: Option<&[usize]>) -> Result<usize> {
    let form = Form::read(tx);
    fillable(&form)?;
    unsigned(&form)?;
    if form.nodes.is_empty() {
        return Ok(0);
    }
    settle(tx, &form, &BTreeSet::new())?;

    let ids = st::pages(tx);
    if let Some(&bad) = pages.into_iter().flatten().find(|p| **p >= ids.len()) {
        return Err(Error::NotFound(format!("There is no page {}", bad + 1)));
    }
    let mut by_page: BTreeMap<usize, Vec<Widget>> = BTreeMap::new();
    for node in &form.nodes {
        for w in &node.widgets {
            let Some(p) = w.page.filter(|p| pages.is_none_or(|l| l.contains(p))) else { continue };
            if !w.hidden && !w.rect.is_empty() && !tx.get_dictionary(w.id).is_ok_and(|d| d.has(b"AP")) {
                appearance::draw(tx, node, w, None)?;
            }
            by_page.entry(p).or_default().push(w.clone());
        }
    }
    let mut gone = BTreeSet::new();
    let mut count = 0;
    for (p, mut widgets) in by_page {
        widgets.sort_by_key(|w| w.order);
        let mut c = Canvas::new();
        for w in &widgets {
            gone.insert(w.id);
            if w.hidden || w.rect.is_empty() {
                continue;
            }
            count += 1;
            let Some(ap) = current_appearance(tx, w.id) else { continue };
            let Some(from) = form_bounds(tx, ap) else { continue };
            complete(tx, ap)?;
            c.save().transform(&onto(&from, &w.rect)).xobject(ap).restore();
        }
        if !c.is_empty() {
            append_to_page(tx, ids[p], c, Layer::Over)?;
        }
    }
    if pages.is_none() {
        gone.extend(form.nodes.iter().flat_map(|n| n.widgets.iter().map(|w| w.id).chain(n.dicts.iter().copied())));
        for page in ids {
            let old = annots(tx, page);
            let kept: Vec<Object> =
                old.iter().filter(|o| !o.as_reference().is_ok_and(|id| gone.contains(&id))).cloned().collect();
            if kept.len() != old.len() {
                tx.dict_mut(page)?.set("Annots", kept);
            }
        }
        for id in gone {
            tx.remove(id);
        }
        tx.catalog_mut()?.remove(b"AcroForm");
    } else {
        remove_widgets(tx, &form, &gone)?;
    }
    Ok(count)
}

fn current_appearance(tx: &Tx, widget: ObjectId) -> Option<ObjectId> {
    let d = tx.get_dictionary(widget).ok()?;
    let n = st::dict(tx, d, "AP")?.get(b"N").ok()?;
    let pick = |o: &Object| o.as_reference().ok().filter(|id| matches!(tx.get_object(*id), Ok(Object::Stream(_))));
    if let Some(id) = pick(n) {
        return Some(id);
    }
    let states = st::resolve(tx, n).as_dict().ok()?;
    pick(states.get(st::get(tx, d, "AS")?.as_name().ok()?).ok()?)
}

fn complete(tx: &mut Tx, ap: ObjectId) -> Result<()> {
    let (has_type, has_resources) = {
        let Ok(Object::Stream(s)) = tx.get_object(ap) else { return Ok(()) };
        let d = &s.dict;
        (d.has(b"Subtype"), d.has(b"Resources"))
    };
    if !has_type {
        tx.dict_mut(ap)?.set("Subtype", st::name_object("Form"));
    }
    if !has_resources {
        let shared = tx
            .catalog()
            .ok()
            .and_then(|c| st::dict(tx, st::dict(tx, c, "AcroForm")?, "DR"))
            .cloned();
        if let Some(dr) = shared {
            tx.dict_mut(ap)?.set("Resources", dr);
        }
    }
    Ok(())
}

fn onto(from: &Rect, to: &Rect) -> Matrix {
    let (sx, sy) = (to.width() / from.width(), to.height() / from.height());
    Matrix([sx, 0.0, 0.0, sy, to.x0 - from.x0 * sx, to.y0 - from.y0 * sy])
}
