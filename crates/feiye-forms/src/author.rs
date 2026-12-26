//! Creating, changing and deleting fields.

mod place;
mod style;

use crate::appearance;
use crate::calc::{self, covers, Expr};
use crate::fill::{fillable, settle, validate, Filler};
use crate::model::{Calculate, Choice, Field, FieldValue, Format, Kind};
use crate::patch::Patch;
use crate::script;
use crate::tree::{flag, parse_id, state_text, write_id, Form, Node};
use place::{acroform, set_refs};
pub use place::{annots, remove_widgets};
use feiye_core::{Error, Result};
use feiye_doc::lopdf::{Dictionary, Object, ObjectId};
use feiye_doc::{structure as st, text, Tx};
use std::collections::BTreeSet;

fn invalid<T>(m: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(m.into()))
}

/// Changing the form itself always breaks existing signatures, so Acrobat refuses it too.
pub fn unsigned(form: &Form) -> Result<()> {
    if form.is_signed() {
        return Err(Error::NotPermitted("it is signed, and changing its form fields would break the signature".into()));
    }
    Ok(())
}

/// Adds fields. Several entries with one name become one field with several boxes;
/// that is how radio buttons form a group.
pub fn create(tx: &mut Tx, fields: &[Patch]) -> Result<Vec<Field>> {
    let form = Form::read(tx);
    fillable(&form)?;
    unsigned(&form)?;
    settle(tx, &form, &BTreeSet::new())?;
    let mut ids = vec![];
    for p in fields {
        ids.push(place::place(tx, p)?);
    }
    for (&id, p) in ids.iter().zip(fields) {
        configure(tx, id, p)?;
    }
    for (&id, p) in ids.iter().zip(fields) {
        // With radio groups, null only says "this one is not the selected one".
        if let Some(v) = p.value.as_ref().filter(|v| **v != FieldValue::Null) {
            set_value(tx, id, v)?;
        }
    }
    finish(tx, &ids, fields.iter().any(|p| p.calculate.is_some()))
}

/// Changes one widget and the field it belongs to.
pub fn update(tx: &mut Tx, id: &str, patch: &Patch) -> Result<Field> {
    let id = parse_id(id)?;
    let form = Form::read(tx);
    fillable(&form)?;
    let (n, _) = locate(&form, id)?;
    if form.nodes[n].signed {
        return invalid(format!("“{}” has been signed and can no longer be changed.", form.nodes[n].name));
    }
    unsigned(&form)?;
    if patch.kind.is_some_and(|k| k != form.nodes[n].kind) {
        return invalid("The type of an existing field cannot be changed. Delete it and create a new one.");
    }
    settle(tx, &form, &BTreeSet::new())?;
    if let Some(name) = &patch.name {
        place::rename(tx, id, name)?;
    }
    place::arrange(tx, id, patch)?;
    configure(tx, id, patch)?;
    if let Some(v) = &patch.value {
        set_value(tx, id, v)?;
    }
    let done = finish(tx, &[id], patch.calculate.is_some() || patch.name.is_some())?;
    done.into_iter().next().ok_or_else(|| Error::NotFound("This field is hidden or not on any page.".into()))
}

pub fn delete(tx: &mut Tx, ids: &[String]) -> Result<()> {
    let form = Form::read(tx);
    fillable(&form)?;
    let ids: BTreeSet<ObjectId> = ids.iter().map(|s| parse_id(s)).collect::<Result<_>>()?;
    for id in &ids {
        locate(&form, *id)?;
    }
    if ids.is_empty() {
        return Ok(());
    }
    unsigned(&form)?;
    settle(tx, &form, &BTreeSet::new())?;
    remove_widgets(tx, &form, &ids)
}

fn locate(form: &Form, id: ObjectId) -> Result<(usize, usize)> {
    form.widget(id).ok_or_else(|| Error::NotFound("That form field no longer exists.".into()))
}

/// Recalculates and reads the result back.
fn finish(tx: &mut Tx, ids: &[ObjectId], calculations: bool) -> Result<Vec<Field>> {
    if calculations {
        sort_calculations(tx)?;
    }
    Filler::new(tx)?.finish()?;
    let all = Form::read(tx).fields(tx);
    Ok(ids.iter().filter_map(|id| all.iter().find(|f| f.id == write_id(*id)).cloned()).collect())
}

/// In the designer a value is also what Reset goes back to.
fn set_value(tx: &mut Tx, id: ObjectId, value: &FieldValue) -> Result<()> {
    let mut f = Filler::new(tx)?;
    let (n, _) = locate(&f.form, id)?;
    let node = &f.form.nodes[n];
    if matches!(node.kind, Kind::Button | Kind::Signature) && value.is_empty() {
        return Ok(());
    }
    let v = validate(node, value, true)?;
    let (password, dicts) = (node.is_password(), node.dicts.clone());
    f.assign(n, &v)?;
    f.finish()?;
    for d in dicts {
        let d = tx.dict_mut(d)?;
        match d.get(b"V").ok().cloned() {
            Some(stored) if !password && !v.is_empty() => d.set("DV", stored),
            _ => {
                d.remove(b"DV");
            }
        }
    }
    Ok(())
}

/// Applies everything except name, place and value, then redraws.
fn configure(tx: &mut Tx, id: ObjectId, p: &Patch) -> Result<()> {
    let form = Form::read(tx);
    let (n, w) = locate(&form, id)?;
    let node = &form.nodes[n];
    let field = *node.dicts.first().ok_or_else(|| Error::Pdf("this field has no dictionary".into()))?;

    set_flags(tx, node, p)?;
    if let Some(label) = &p.label {
        tx.dict_mut(field)?.set("TU", text::string(label));
    }
    if let Some(options) = &p.options {
        if node.kind.is_choice() {
            set_options(tx, node, options, p.editable)?;
        }
    }
    style::apply(tx, node, &node.widgets[w], p)?;
    if let (Some(on), true) = (&p.on_value, node.kind.is_mark()) {
        style::rename_state(tx, node, &node.widgets[w], on)?;
    }
    set_scripts(tx, node, p)?;

    let redraws_all = p.multiline.is_some()
        || p.password.is_some()
        || p.comb.is_some()
        || p.max_len.is_some()
        || p.options.is_some()
        || p.format.is_some();
    let redraws_one = style::is_visual(p)
        || p.rect.is_some_and(|r| r != node.widgets[w].rect)
        || p.label.is_some() && node.kind == Kind::Button;
    let form = Form::read(tx);
    let (n, _) = locate(&form, id)?;
    let node = &form.nodes[n];
    for w in &node.widgets {
        let missing = !tx.get_dictionary(w.id).is_ok_and(|d| d.has(b"AP"));
        if missing || redraws_all && !node.kind.is_mark() || redraws_one && w.id == id {
            appearance::draw(tx, node, w, None)?;
        }
    }
    Ok(())
}

fn set_flags(tx: &mut Tx, node: &Node, p: &Patch) -> Result<()> {
    let text_only = |v: Option<bool>| v.filter(|_| node.kind == Kind::Text);
    let mut flags = node.flags;
    for (bit, value) in [
        (flag::READ_ONLY, p.read_only),
        (flag::REQUIRED, p.required),
        (flag::MULTILINE, text_only(p.multiline)),
        (flag::PASSWORD, text_only(p.password)),
        (flag::COMB, text_only(p.comb)),
        (flag::EDIT, p.editable.filter(|_| node.kind == Kind::Combo)),
        (flag::MULTI_SELECT, p.multi_select.filter(|_| node.kind == Kind::List)),
    ] {
        match value {
            Some(true) => flags |= bit,
            Some(false) => flags &= !bit,
            None => {}
        }
    }
    let max_len = p.max_len.unwrap_or(node.max_len);
    if node.kind == Kind::Text && flags & flag::COMB != 0 && [p.comb, p.multiline, p.password].contains(&Some(true)) {
        if max_len.is_none() {
            return invalid("A comb of characters needs a maximum length.");
        }
        if flags & (flag::MULTILINE | flag::PASSWORD) != 0 {
            return invalid("A comb of characters cannot be multi-line or a password.");
        }
    }
    let hide_value = flags & flag::PASSWORD != 0 && !node.is_password() && node.kind == Kind::Text;
    for &d in &node.dicts {
        let changed_len = p.max_len.filter(|_| node.kind == Kind::Text);
        if flags == node.flags && changed_len.is_none() && !hide_value {
            continue;
        }
        let d = tx.dict_mut(d)?;
        d.set("Ff", flags);
        match changed_len {
            Some(Some(n)) if n > 0 => d.set("MaxLen", n as i64),
            Some(_) => {
                d.remove(b"MaxLen");
            }
            None => {}
        }
        if hide_value {
            for k in ["V", "DV", "RV"] {
                d.remove(k.as_bytes());
            }
        }
    }
    if hide_value {
        for w in &node.widgets {
            tx.dict_mut(w.id)?.remove(b"AP");
        }
    }
    Ok(())
}

fn set_options(tx: &mut Tx, node: &Node, options: &[Choice], editable: Option<bool>) -> Result<()> {
    let options: Vec<&Choice> = options.iter().filter(|o| !o.value.is_empty() || !o.label.is_empty()).collect();
    let mut seen = BTreeSet::new();
    if let Some(twice) = options.iter().find(|o| !seen.insert(&o.value)) {
        return invalid(format!("The choice “{}” is listed twice.", twice.value));
    }
    let entry = |o: &&Choice| match &o.label {
        l if l.is_empty() || *l == o.value => text::string(&o.value),
        l => Object::Array(vec![text::string(&o.value), text::string(l)]),
    };
    let array: Vec<Object> = options.iter().map(entry).collect();
    // Selections that no longer exist are dropped.
    let free = node.kind == Kind::Combo && editable.unwrap_or(node.has(flag::EDIT));
    let stale = !free && node.current().parts().iter().any(|v| !v.is_empty() && !options.iter().any(|o| o.value == *v));
    for &d in &node.dicts {
        let d = tx.dict_mut(d)?;
        d.set("Opt", array.clone());
        d.remove(b"TI");
        if stale {
            for k in ["V", "DV", "I"] {
                d.remove(k.as_bytes());
            }
        }
    }
    Ok(())
}

fn check_format(f: &Format) -> Result<()> {
    let ok = match f {
        Format::Number { decimals, separator, negative, .. } => *decimals <= 15 && *separator <= 4 && *negative <= 4,
        Format::Percent { decimals, separator } => *decimals <= 15 && *separator <= 4,
        Format::Date { pattern } => pattern.contains(['d', 'm', 'y']),
        Format::Time { pattern } => pattern.contains(['h', 'H']),
        Format::Special { .. } => true,
        Format::Mask { mask } => !mask.is_empty(),
    };
    if ok { Ok(()) } else { invalid("This format is not complete.") }
}

/// Writes `keys` of `/AA`, clearing them wherever the field had them.
fn set_actions(tx: &mut Tx, node: &Node, keys: &[(&str, Option<Object>)]) -> Result<()> {
    let holders: BTreeSet<ObjectId> = node.dicts.iter().copied().chain(node.widgets.iter().map(|w| w.id)).collect();
    for id in holders {
        let first = node.dicts.first() == Some(&id);
        let old = tx.get_dictionary(id).ok().and_then(|d| st::dict(tx, d, "AA")).cloned();
        if old.is_none() && !(first && keys.iter().any(|k| k.1.is_some())) {
            continue;
        }
        let mut aa = old.unwrap_or_default();
        for (k, v) in keys {
            match v {
                Some(v) if first => aa.set(*k, v.clone()),
                _ => {
                    aa.remove(k.as_bytes());
                }
            }
        }
        let d = tx.dict_mut(id)?;
        if aa.is_empty() {
            d.remove(b"AA");
        } else {
            d.set("AA", aa);
        }
    }
    Ok(())
}

fn set_scripts(tx: &mut Tx, node: &Node, p: &Patch) -> Result<()> {
    let wants_script = matches!(p.format, Some(Some(_)))
        || matches!(p.range, Some(Some([lo, hi])) if lo.is_some() || hi.is_some())
        || matches!(p.calculate, Some(Some(_)));
    if wants_script && !node.kind.is_typed() {
        return invalid("Only text fields and drop-down lists can have a format, limits or a calculation.");
    }
    if let Some(format) = &p.format {
        let (k, f) = match format {
            Some(f) => {
                check_format(f)?;
                let (k, f) = script::format_actions(f);
                (Some(k), Some(f))
            }
            None => (None, None),
        };
        set_actions(tx, node, &[("K", k), ("F", f)])?;
    }
    if let Some(range) = p.range {
        let range = range.filter(|r| r.iter().any(Option::is_some));
        if let Some([Some(lo), Some(hi)]) = range {
            if lo > hi {
                return invalid("The lower limit is above the upper limit.");
            }
        }
        set_actions(tx, node, &[("V", range.map(script::range_action))])?;
    }
    if let Some(c) = &p.calculate {
        let action = c.as_ref().map(script::calculate_action).transpose()?;
        set_actions(tx, node, &[("C", action)])?;
        // Without an entry here the calculation would never run.
        let form = acroform(tx)?;
        let mut order = refs(tx, form, "CO");
        order.retain(|id| !node.dicts.contains(id));
        if c.is_some() {
            order.extend(node.dicts.first());
        }
        set_refs(tx, form, "CO", &order)?;
    }
    Ok(())
}

fn refs(tx: &Tx, id: ObjectId, key: &str) -> Vec<ObjectId> {
    let d = tx.get_dictionary(id).ok();
    d.and_then(|d| st::array(tx, d, key)).into_iter().flatten().filter_map(|o| o.as_reference().ok()).collect()
}

/// Checks every calculation's inputs and puts fields after the ones they depend on.
fn sort_calculations(tx: &mut Tx) -> Result<()> {
    let form = Form::read(tx);
    for &i in &form.order {
        let n = &form.nodes[i];
        for input in n.scripts.calculate.iter().flat_map(calc::inputs) {
            if covers(&input, &n.name) {
                return invalid(format!("“{}” cannot be part of its own calculation.", n.name));
            }
            if !form.nodes.iter().any(|o| covers(&input, &o.name)) {
                return invalid(format!("The calculation of “{}” uses “{input}”, but there is no such field.", n.name));
            }
        }
    }
    let mut sorted: Vec<usize> = vec![];
    let mut waiting = form.order.clone();
    while !waiting.is_empty() {
        let blocked = |i: usize| {
            let inputs: Vec<String> = form.nodes[i].scripts.calculate.iter().flat_map(calc::inputs).collect();
            waiting.iter().any(|&o| o != i && inputs.iter().any(|f| covers(f, &form.nodes[o].name)))
        };
        // Circular calculations keep the order they had.
        let next = waiting.iter().position(|&i| !blocked(i)).unwrap_or(0);
        sorted.push(waiting.remove(next));
    }
    if sorted != form.order {
        let ids: Vec<ObjectId> = sorted.iter().filter_map(|&i| form.nodes[i].dicts.first().copied()).collect();
        let form = acroform(tx)?;
        set_refs(tx, form, "CO", &ids)?;
    }
    Ok(())
}

/// Keeps calculations working after a field got a new name.
fn follow_rename(tx: &mut Tx, old: &str, new: &str) -> Result<()> {
    let form = Form::read(tx);
    let swap = |name: &str| (name == old).then(|| new.to_string());
    for node in &form.nodes {
        let changed = match &node.scripts.calculate {
            Some(Calculate::Simple { op, fields }) if fields.iter().any(|f| f == old) => {
                Calculate::Simple { op: *op, fields: fields.iter().map(|f| swap(f).unwrap_or_else(|| f.clone())).collect() }
            }
            Some(Calculate::Expr { expr }) => {
                let mut e = Expr::parse(expr)?;
                if !e.fields().contains(&old) {
                    continue;
                }
                e.rename(&swap);
                Calculate::Expr { expr: e.to_string() }
            }
            _ => continue,
        };
        set_actions(tx, node, &[("C", Some(script::calculate_action(&changed)?))])?;
    }
    Ok(())
}

/// A name for a new radio button that its group does not use yet.
fn free_state(node: Option<&Node>) -> String {
    let used: BTreeSet<String> = node.into_iter().flat_map(|n| n.widgets.iter().map(|w| state_text(&w.on))).collect();
    (1..).map(|i| format!("Choice{i}")).find(|s| !used.contains(s)).unwrap_or_default()
}

/// Direct copy of a dictionary entry, or an empty one.
fn dict_copy(tx: &Tx, id: ObjectId, key: &str) -> Dictionary {
    tx.get_dictionary(id).ok().and_then(|d| st::dict(tx, d, key)).cloned().unwrap_or_default()
}
