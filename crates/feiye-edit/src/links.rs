use crate::dest::{write_target, Resolver, Target};
use crate::util::{annots, id_string, parse_id};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use feiye_core::{Error, Rect, Result};
use feiye_doc::{structure as st, Tx};

#[derive(Debug, Clone, Serialize)]
pub struct Link {
    pub id: String,
    pub rect: Rect,
    pub target: Target,
}

fn is_link(doc: &Document, d: &Dictionary) -> bool {
    st::name(doc, d, "Subtype").as_deref() == Some("Link")
}

/// Annotations written inline in `/Annots` have no object number; `@page.index` names them.
fn link_id(o: &Object, page: usize, index: usize) -> String {
    o.as_reference().map_or_else(|_| format!("@{page}.{index}"), id_string)
}

pub fn list(doc: &Document, page: usize) -> Result<Vec<Link>> {
    let id = st::page(doc, page)?;
    let found: Vec<(usize, Object)> = annots(doc, id)
        .into_iter()
        .enumerate()
        .filter(|(_, o)| st::as_dict(st::resolve(doc, o)).is_some_and(|d| is_link(doc, d)))
        .collect();
    if found.is_empty() {
        return Ok(vec![]);
    }
    let resolver = Resolver::new(doc);
    Ok(found
        .iter()
        .filter_map(|(i, o)| {
            let d = st::as_dict(st::resolve(doc, o))?;
            let target = resolver
                .target(d)
                .unwrap_or_else(|| Target::Blocked { blocked: "This link leads nowhere: its destination is missing.".into() });
            Some(Link { id: link_id(o, page, *i), rect: st::rect(doc, d, "Rect")?, target })
        })
        .collect())
}

pub fn add(tx: &mut Tx, page: usize, rect: Rect, target: &Target) -> Result<Link> {
    if rect.is_empty() {
        return Err(Error::Invalid("Draw a larger area for the link.".into()));
    }
    let id = st::page(tx, page)?;
    let mut d = dictionary! {
        "Type" => "Annot", "Subtype" => "Link", "Rect" => st::rect_object(&rect), "P" => id, "F" => 4, "H" => "I",
        "Border" => vec![0.into(), 0.into(), 0.into()],
    };
    write_target(tx, &mut d, target)?;
    let link = tx.add(d);
    let mut list = annots(tx, id);
    list.push(link.into());
    tx.dict_mut(id)?.set("Annots", list);
    Ok(Link { id: id_string(link), rect, target: target.clone() })
}

/// Finds a link by id, giving inline ones an object of their own.
fn find(tx: &mut Tx, id: &str) -> Result<ObjectId> {
    let missing = || Error::NotFound("That link no longer exists.".into());
    if let Some((page, index)) = id.strip_prefix('@').and_then(|s| s.split_once('.')) {
        let page = st::page(tx, page.parse().map_err(|_| missing())?)?;
        let index: usize = index.parse().map_err(|_| missing())?;
        let mut list = annots(tx, page);
        let Some(Object::Dictionary(d)) = list.get(index).cloned() else { return Err(missing()) };
        let new = tx.add(d);
        list[index] = new.into();
        tx.dict_mut(page)?.set("Annots", list);
        return Ok(new);
    }
    let id = parse_id(id).ok_or_else(missing)?;
    match tx.get_dictionary(id) {
        Ok(d) if is_link(tx, d) => Ok(id),
        _ => Err(missing()),
    }
}

pub fn update(tx: &mut Tx, id: &str, rect: Option<Rect>, target: Option<&Target>) -> Result<()> {
    if rect.is_some_and(|r| r.is_empty()) {
        return Err(Error::Invalid("Draw a larger area for the link.".into()));
    }
    let id = find(tx, id)?;
    let mut d = tx.get_dictionary(id).map_err(Error::pdf)?.clone();
    if let Some(r) = rect {
        d.set("Rect", st::rect_object(&r));
        // Quads describe the old position; without them the whole rectangle is active.
        d.remove(b"QuadPoints");
        d.remove(b"AP");
    }
    if let Some(t) = target {
        write_target(tx, &mut d, t)?;
        for k in ["PA", "AA"] {
            d.remove(k.as_bytes());
        }
    }
    tx.set(id, d);
    Ok(())
}

pub fn delete(tx: &mut Tx, ids: &[String]) -> Result<()> {
    let mut gone = std::collections::HashSet::new();
    for id in ids {
        gone.insert(find(tx, id)?);
    }
    for page in st::pages(tx) {
        let mut list = annots(tx, page);
        let before = list.len();
        list.retain(|o| !o.as_reference().is_ok_and(|r| gone.contains(&r)));
        if list.len() != before {
            tx.dict_mut(page)?.set("Annots", list);
        }
    }
    crate::util::remove_objects(tx, &gone)
}
