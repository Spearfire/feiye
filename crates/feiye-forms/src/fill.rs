//! Changing values: check, store, recalculate, redraw.

use crate::appearance;
use crate::calc::{self, covers};
use crate::format;
use crate::model::{Field, FieldValue, Kind, Xfa};
use crate::tree::{flag, state_text, Form, Node};
use feiye_core::{Error, Result};
use feiye_doc::lopdf::{Object, ObjectId};
use feiye_doc::{structure as st, text, Tx};
use std::collections::BTreeSet;

/// Sets one field by its full name. Returns every widget whose field changed, calculated ones included.
pub fn set(tx: &mut Tx, name: &str, value: &FieldValue) -> Result<Vec<Field>> {
    let mut f = Filler::new(tx)?;
    let i = f.form.require(name)?;
    f.writable(i)?;
    let node = &f.form.nodes[i];
    // Clicking the selected radio button does nothing when the form says so.
    if !(node.kind == Kind::Radio && node.has(flag::NO_TOGGLE_TO_OFF) && is_off(value)) {
        let v = validate(node, value, true)?;
        f.assign(i, &v)?;
    }
    f.touched.insert(i);
    f.finish()
}

/// Back to the default values. Without names: every field that may be changed.
pub fn reset(tx: &mut Tx, names: Option<&[String]>) -> Result<()> {
    let mut f = Filler::new(tx)?;
    if let Some(missing) = names.into_iter().flatten().find(|w| !f.form.nodes.iter().any(|n| covers(w, &n.name))) {
        f.form.require(missing)?;
    }
    for i in 0..f.form.nodes.len() {
        let n = &f.form.nodes[i];
        let exact = names.is_some_and(|l| l.contains(&n.name));
        let wanted = names.is_none_or(|l| l.iter().any(|w| covers(w, &n.name)));
        if !wanted || matches!(n.kind, Kind::Button | Kind::Signature) {
            continue;
        }
        if exact {
            f.writable(i)?;
        } else if n.read_only() {
            continue;
        }
        let v = f.form.nodes[i].stored(&f.form.nodes[i].default);
        f.assign(i, &v)?;
    }
    f.finish()?;
    Ok(())
}

fn is_off(v: &FieldValue) -> bool {
    v.is_empty() || v.parts() == ["Off"]
}

/// Checks a value against the field's rules and returns what to store.
/// `typed`: entered by a person, rather than read from a data file.
pub fn validate(node: &Node, value: &FieldValue, typed: bool) -> Result<FieldValue> {
    let fail = |m: String| Err(Error::Invalid(m));
    let one = || value.parts().first().copied().unwrap_or("").to_string();
    match node.kind {
        Kind::Button => fail(format!("“{}” is a button and holds no value.", node.name)),
        Kind::Signature => fail(format!("“{}” is a signature field. Sign it instead of typing into it.", node.name)),
        Kind::Checkbox | Kind::Radio => {
            let v = one();
            let by_state = || node.widgets.iter().find(|w| state_text(&w.on) == v);
            let by_export = || node.widgets.iter().find(|w| node.options.get(w.index).is_some_and(|o| o.value == v));
            let hit = if typed { by_state().or_else(by_export) } else { by_export().or_else(by_state) };
            if let Some(w) = hit {
                return Ok(FieldValue::One(state_text(&w.on)));
            }
            let states: BTreeSet<String> = node.widgets.iter().map(|w| state_text(&w.on)).collect();
            match (v.to_lowercase().as_str(), states.first()) {
                ("" | "off" | "no" | "false" | "0", _) => Ok(FieldValue::Null),
                ("yes" | "on" | "true" | "1" | "x", Some(only)) if node.kind == Kind::Checkbox && states.len() == 1 => {
                    Ok(FieldValue::One(only.clone()))
                }
                _ => fail(format!("“{v}” is not a choice of “{}”. Use one of: {}.", node.name, list(states.iter()))),
            }
        }
        Kind::List | Kind::Combo => {
            let mut out = vec![];
            for p in value.parts() {
                let hit = node.options.iter().find(|o| o.value == p).or_else(|| node.options.iter().find(|o| o.label == p));
                match hit {
                    Some(o) if out.contains(&o.value) => {}
                    Some(o) => out.push(o.value.clone()),
                    None if node.kind == Kind::Combo && (p.is_empty() || node.has(flag::EDIT)) => {
                        out.push(typed_text(node, p, typed)?)
                    }
                    None => {
                        return fail(format!(
                            "“{p}” is not a choice of “{}”. Choose one of: {}.",
                            node.name,
                            list(node.options.iter().map(|o| &o.label))
                        ))
                    }
                }
            }
            if node.kind == Kind::List && node.has(flag::MULTI_SELECT) {
                return Ok(FieldValue::Many(out));
            }
            if out.len() > 1 {
                return fail(format!("Only one choice can be selected in “{}”.", node.name));
            }
            Ok(match (out.pop(), node.kind) {
                (Some(v), _) => FieldValue::One(v),
                (None, Kind::Combo) => FieldValue::One(String::new()),
                (None, _) => FieldValue::Null,
            })
        }
        Kind::Text => typed_text(node, &one(), typed).map(FieldValue::One),
    }
}

fn typed_text(node: &Node, s: &str, typed: bool) -> Result<String> {
    let mut s = s.replace("\r\n", "\n").replace('\r', "\n");
    if !(node.kind == Kind::Text && node.has(flag::MULTILINE)) {
        s = s.trim_end_matches('\n').replace('\n', " ");
    }
    // Committing the stored value again must never reinterpret it.
    if node.current() == FieldValue::One(s.clone()) && !node.is_password() {
        return Ok(s);
    }
    if let Some(f) = &node.scripts.format {
        s = f.accept(&s, typed)?;
    }
    if let Some(r) = node.scripts.range {
        format::check_range(r, &s)?;
    }
    if let Some(max) = node.max_len.filter(|_| node.kind == Kind::Text) {
        let n = s.chars().count();
        if n > max as usize {
            return Err(Error::Invalid(format!("“{}” holds at most {max} characters; this has {n}.", node.name)));
        }
    }
    Ok(s)
}

fn list<S: AsRef<str>>(items: impl Iterator<Item = S>) -> String {
    let all: Vec<String> = items.map(|s| s.as_ref().to_string()).collect();
    let shown = all.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
    if all.len() > 8 { format!("{shown}, …") } else { shown }
}

/// One editing session over the form's values.
pub struct Filler<'a, 'd> {
    tx: &'a mut Tx<'d>,
    pub form: Form,
    /// Fields to report back.
    pub touched: BTreeSet<usize>,
    redraw: BTreeSet<usize>,
    /// Typed passwords live only until they are drawn as asterisks.
    passwords: Vec<(usize, String)>,
}

impl<'a, 'd> Filler<'a, 'd> {
    pub fn new(tx: &'a mut Tx<'d>) -> Result<Self> {
        let form = Form::read(tx);
        fillable(&form)?;
        Ok(Filler { tx, form, touched: Default::default(), redraw: Default::default(), passwords: vec![] })
    }

    pub fn writable(&self, i: usize) -> Result<()> {
        let n = &self.form.nodes[i];
        if n.signed {
            return Err(Error::Invalid(format!("“{}” has been signed and can no longer be changed.", n.name)));
        }
        if n.locked {
            return Err(Error::Invalid(format!("“{}” was locked when this document was signed.", n.name)));
        }
        if n.read_only() {
            return Err(Error::Invalid(format!("“{}” is read-only.", n.name)));
        }
        Ok(())
    }

    /// Stores an already validated value.
    pub fn assign(&mut self, i: usize, value: &FieldValue) -> Result<()> {
        let node = &mut self.form.nodes[i];
        if node.is_password() {
            let typed = value.parts().first().unwrap_or(&"").to_string();
            self.passwords.retain(|p| p.0 != i);
            self.passwords.push((i, typed));
            self.redraw.insert(i);
            self.touched.insert(i);
            // A password another program left in the clear goes away with it.
            return write_value(self.tx, node, Object::string_literal(""), None);
        }
        if node.current() == *value {
            return Ok(());
        }
        self.touched.insert(i);
        if node.kind.is_mark() {
            return self.assign_mark(i, value);
        }
        self.redraw.insert(i);
        let parts = value.parts();
        let object = match value {
            FieldValue::Many(v) if v.len() != 1 => Object::Array(v.iter().map(|s| text::string(s)).collect()),
            _ => text::string(parts.first().unwrap_or(&"")),
        };
        let selected = node.kind.is_choice().then(|| {
            let at = node.options.iter().enumerate().filter(|(_, o)| parts.contains(&o.value.as_str()));
            at.map(|(i, _)| Object::Integer(i as i64)).collect::<Vec<_>>()
        });
        node.value = object.clone();
        write_value(self.tx, node, object, selected.filter(|_| node.kind == Kind::List))
    }

    fn assign_mark(&mut self, i: usize, value: &FieldValue) -> Result<()> {
        let node = &mut self.form.nodes[i];
        let wanted = value.parts().first().copied();
        let together = node.kind == Kind::Checkbox || node.has(flag::UNISON);
        let mut state = b"Off".to_vec();
        let mut found = false;
        for w in &mut node.widgets {
            w.checked = wanted == Some(state_text(&w.on).as_str()) && (together || !found);
            if w.checked {
                found = true;
                state = w.on.clone();
            }
            let now = Object::Name(if w.checked { w.on.clone() } else { b"Off".to_vec() });
            let d = self.tx.get_dictionary(w.id).map_err(Error::pdf)?;
            if d.get(b"AS").ok() != Some(&now) {
                self.tx.dict_mut(w.id)?.set("AS", now);
            }
            if !has_state(self.tx, w.id, &w.on) {
                self.redraw.insert(i);
            }
        }
        node.value = Object::Name(state);
        let v = node.value.clone();
        write_value(self.tx, node, v, None)
    }

    pub fn recalculate(&mut self) -> Result<()> {
        for i in self.form.order.clone() {
            let node = &self.form.nodes[i];
            let Some(c) = &node.scripts.calculate else { continue };
            if !node.kind.is_typed() || node.signed || node.locked {
                continue;
            }
            let v = calc::evaluate(c, &self.form.nodes);
            // "10" and "10.0" are the same result; do not rewrite what someone stored.
            let old = node.current();
            let old = old.parts().first().copied().unwrap_or("").to_string();
            let same = old == v || format::number_of(&old).is_some_and(|a| Some(a) == format::number_of(&v));
            if !same {
                self.assign(i, &FieldValue::One(v))?;
            }
        }
        Ok(())
    }

    /// Recalculates, redraws and leaves the form self-contained.
    pub fn finish(mut self) -> Result<Vec<Field>> {
        self.recalculate()?;
        for &i in &self.redraw {
            let password = self.passwords.iter().find(|p| p.0 == i).map(|p| p.1.as_str());
            for w in &self.form.nodes[i].widgets {
                appearance::draw(self.tx, &self.form.nodes[i], w, password)?;
            }
        }
        if !self.touched.is_empty() {
            settle(self.tx, &self.form, &self.redraw)?;
        }
        let names: BTreeSet<&str> = self.touched.iter().map(|&i| self.form.nodes[i].name.as_str()).collect();
        let now = Form::read(self.tx);
        Ok(now.fields(self.tx).into_iter().filter(|f| names.contains(f.name.as_str())).collect())
    }
}

/// Refuses documents whose form cannot be changed at all.
pub fn fillable(form: &Form) -> Result<()> {
    if form.frozen {
        return Err(Error::NotPermitted("it was certified, and any change would break the certification".into()));
    }
    if form.xfa == Xfa::Dynamic {
        return Err(Error::Unsupported(
            "This is a dynamic XFA form. Only Adobe Acrobat and Reader can fill in this kind of form.".into(),
        ));
    }
    Ok(())
}

/// Clears what would let another program override our result: `/NeedAppearances` (after drawing
/// everything it asks for) and the XFA copy of the form, which would keep showing old values.
pub fn settle(tx: &mut Tx, form: &Form, drawn: &BTreeSet<usize>) -> Result<()> {
    if form.need_appearances {
        for (i, node) in form.nodes.iter().enumerate().filter(|(i, _)| !drawn.contains(i)) {
            for w in &node.widgets {
                let keep = match node.kind {
                    Kind::Checkbox | Kind::Radio => has_state(tx, w.id, &w.on),
                    Kind::Button | Kind::Signature => tx.get_dictionary(w.id).is_ok_and(|d| st::dict(tx, d, "AP").is_some()),
                    _ => form.nodes[i].signed,
                };
                if !keep {
                    appearance::draw(tx, node, w, None)?;
                }
            }
        }
    }
    if form.need_appearances || form.xfa != Xfa::None {
        let catalog = tx.catalog_id()?;
        let acroform = tx.child(catalog, "AcroForm", feiye_doc::lopdf::Dictionary::new())?;
        let d = tx.dict_mut(acroform)?;
        d.remove(b"NeedAppearances");
        d.remove(b"XFA");
        if tx.get_dictionary(catalog).is_ok_and(|c| c.has(b"NeedsRendering")) {
            tx.catalog_mut()?.remove(b"NeedsRendering");
        }
    }
    Ok(())
}

pub fn has_state(tx: &Tx, widget: ObjectId, state: &[u8]) -> bool {
    let n = || st::get(tx, st::dict(tx, tx.get_dictionary(widget).ok()?, "AP")?, "N")?.as_dict().ok();
    n().is_some_and(|d| d.get(state).is_ok_and(|o| matches!(st::resolve(tx, o), Object::Stream(_))))
}

fn write_value(tx: &mut Tx, node: &Node, value: Object, selected: Option<Vec<Object>>) -> Result<()> {
    for &id in &node.dicts {
        let d = tx.dict_mut(id)?;
        d.set("V", value.clone());
        match &selected {
            Some(s) if !s.is_empty() => d.set("I", s.clone()),
            _ => {
                d.remove(b"I");
            }
        }
        // The rich text copy would win over the plain value in Acrobat.
        if node.kind == Kind::Text && (d.has(b"RV") || node.has(flag::RICH_TEXT)) {
            d.remove(b"RV");
            d.set("Ff", node.flags & !flag::RICH_TEXT);
        }
    }
    for w in node.widgets.iter().filter(|w| !node.dicts.contains(&w.id)) {
        if tx.get_dictionary(w.id).is_ok_and(|d| d.has(b"V")) {
            tx.dict_mut(w.id)?.remove(b"V");
        }
    }
    Ok(())
}
