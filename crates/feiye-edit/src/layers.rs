//! Optional content groups.

use crate::util::{id_string, parse_id};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, Tx};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize)]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    /// Heading or parent layer it is listed under.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

fn properties(doc: &Document) -> Option<&Dictionary> {
    st::dict(doc, doc.catalog().ok()?, "OCProperties")
}
fn ids(doc: &Document, d: &Dictionary, key: &str) -> Vec<ObjectId> {
    st::array(doc, d, key).into_iter().flatten().filter_map(|o| o.as_reference().ok()).collect()
}
fn name(doc: &Document, id: ObjectId) -> Option<String> {
    st::text(doc, doc.get_dictionary(id).ok()?, "Name")
}

/// State from the layer's own `/Usage`, which the renderer lets win over the configuration.
fn usage_state(doc: &Document, layer: &Dictionary) -> Option<bool> {
    let view = st::dict(doc, st::dict(doc, layer, "Usage")?, "View")?;
    st::name(doc, view, "ViewState").map(|s| s != "OFF")
}

fn is_on(doc: &Document, config: &Dictionary, id: ObjectId) -> bool {
    if let Some(on) = doc.get_dictionary(id).ok().and_then(|d| usage_state(doc, d)) {
        return on;
    }
    let base = st::name(doc, config, "BaseState").as_deref() != Some("OFF");
    let listed = |key| ids(doc, config, key).contains(&id);
    if base { !listed("OFF") } else { listed("ON") }
}

pub fn list(doc: &Document) -> Vec<Layer> {
    let Some(props) = properties(doc) else { return vec![] };
    let empty = Dictionary::new();
    let config = st::dict(doc, props, "D").unwrap_or(&empty);
    let mut order: Vec<ObjectId> = vec![];
    let mut group: HashMap<ObjectId, String> = HashMap::new();
    if let Some(o) = st::array(doc, config, "Order") {
        walk_order(doc, o, None, &mut order, &mut group, 0);
    }
    let all = ids(doc, props, "OCGs");
    let known: HashSet<ObjectId> = all.iter().copied().collect();
    order.retain(|id| known.contains(id));
    let listed: HashSet<ObjectId> = order.iter().copied().collect();
    order.extend(all.into_iter().filter(|id| !listed.contains(id)));
    let locked: HashSet<ObjectId> = ids(doc, config, "Locked").into_iter().collect();
    let mut seen = HashSet::new();
    order
        .into_iter()
        .filter(|id| seen.insert(*id))
        .map(|id| Layer {
            id: id_string(id),
            name: name(doc, id).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Untitled layer".into()),
            visible: is_on(doc, config, id),
            locked: locked.contains(&id),
            group: group.get(&id).cloned(),
        })
        .collect()
}

/// `/Order` nests by arrays: a leading string is a heading, an array after a layer holds its children.
fn walk_order(
    doc: &Document,
    items: &[Object],
    parent: Option<String>,
    out: &mut Vec<ObjectId>,
    group: &mut HashMap<ObjectId, String>,
    depth: u32,
) {
    let mut heading = parent;
    let mut last: Option<String> = None;
    for (i, o) in items.iter().enumerate() {
        match st::resolve(doc, o) {
            Object::Dictionary(_) => {
                let Ok(id) = o.as_reference() else { continue };
                out.push(id);
                last = name(doc, id);
                if let Some(h) = &heading {
                    group.entry(id).or_insert_with(|| h.clone());
                }
            }
            label @ Object::String(..) if i == 0 => heading = feiye_doc::text::of(label),
            Object::Array(a) if depth < 32 => {
                walk_order(doc, a, last.clone().or_else(|| heading.clone()), out, group, depth + 1)
            }
            _ => {}
        }
    }
}

pub fn set(tx: &mut Tx, id: &str, visible: bool) -> Result<()> {
    let id = parse_id(id).filter(|id| tx.has_object(*id)).ok_or_else(|| Error::NotFound("That layer no longer exists.".into()))?;
    let props = properties(tx).cloned().unwrap_or_default();
    if !ids(tx, &props, "OCGs").contains(&id) {
        return Err(Error::NotFound("That layer no longer exists.".into()));
    }
    let mut config = st::dict(tx, &props, "D").cloned().unwrap_or_default();
    if ids(tx, &config, "Locked").contains(&id) {
        return Err(Error::Invalid("The author of this document locked that layer.".into()));
    }
    let mut change = vec![(id, visible)];
    if visible {
        // Radio groups allow one visible layer at a time.
        for set in st::array(tx, &config, "RBGroups").into_iter().flatten() {
            let members: Vec<ObjectId> = st::resolve(tx, set)
                .as_array()
                .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect())
                .unwrap_or_default();
            if members.contains(&id) {
                change.extend(members.into_iter().filter(|m| *m != id).map(|m| (m, false)));
            }
        }
    }
    let mut on = ids(tx, &config, "ON");
    let mut off = ids(tx, &config, "OFF");
    for &(l, v) in &change {
        on.retain(|x| *x != l);
        off.retain(|x| *x != l);
        if v { on.push(l) } else { off.push(l) }
        let layer = tx.get_dictionary(l).map_err(Error::pdf)?;
        if usage_state(tx, layer).is_some() {
            let mut usage = st::dict(tx, layer, "Usage").cloned().unwrap_or_default();
            let mut view = st::dict(tx, &usage, "View").cloned().unwrap_or_default();
            view.set("ViewState", st::name_object(if v { "ON" } else { "OFF" }));
            usage.set("View", view);
            tx.dict_mut(l)?.set("Usage", usage);
        }
    }
    config.set("ON", crate::util::refs(&on));
    config.set("OFF", crate::util::refs(&off));
    write_config(tx, config)
}

fn write_config(tx: &mut Tx, config: Dictionary) -> Result<()> {
    let props = properties(tx).cloned().unwrap_or_default();
    if let Ok(Object::Reference(id)) = props.get(b"D") {
        tx.set(*id, config);
        return Ok(());
    }
    let catalog = tx.catalog_id()?;
    let props = tx.child(catalog, "OCProperties", Dictionary::new())?;
    tx.dict_mut(props)?.set("D", config);
    Ok(())
}

/// Lists layers that arrived with pages from another document, with their current state.
pub(crate) fn register(tx: &mut Tx, from: &Document, layers: &[(ObjectId, ObjectId)]) -> Result<()> {
    if layers.is_empty() {
        return Ok(());
    }
    let empty = Dictionary::new();
    let theirs = properties(from).and_then(|p| st::dict(from, p, "D")).unwrap_or(&empty);
    let locked = ids(from, theirs, "Locked");
    let catalog = tx.catalog_id()?;
    let props_id = tx.child(
        catalog,
        "OCProperties",
        dictionary! { "OCGs" => Vec::<Object>::new(), "D" => dictionary! { "Name" => Object::string_literal("Layers") } },
    )?;
    let props = tx.get_dictionary(props_id).map_err(Error::pdf)?.clone();
    let mut config = st::dict(tx, &props, "D").cloned().unwrap_or_default();
    let mut all = ids(tx, &props, "OCGs");
    let mut order = st::array(tx, &config, "Order").cloned().unwrap_or_else(|| crate::util::refs(&all));
    let (mut on, mut off, mut lock) = (ids(tx, &config, "ON"), ids(tx, &config, "OFF"), ids(tx, &config, "Locked"));
    for &(old, new) in layers {
        if all.contains(&new) {
            continue;
        }
        all.push(new);
        order.push(new.into());
        if is_on(from, theirs, old) { on.push(new) } else { off.push(new) }
        if locked.contains(&old) {
            lock.push(new);
        }
    }
    config.set("Order", order);
    for (key, list) in [("ON", on), ("OFF", off), ("Locked", lock)] {
        if !list.is_empty() {
            config.set(key, crate::util::refs(&list));
        }
    }
    tx.dict_mut(props_id)?.set("OCGs", crate::util::refs(&all));
    write_config(tx, config)
}
