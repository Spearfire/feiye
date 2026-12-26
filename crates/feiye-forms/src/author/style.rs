//! Colours, borders, fonts and on-states of single widgets.

use super::{dict_copy, invalid, state_text};
use crate::model::{Kind, MarkStyle};
use crate::patch::Patch;
use crate::tree::{Node, Widget};
use feiye_content::Align;
use feiye_core::{Color, Result};
use feiye_doc::lopdf::Object;
use feiye_doc::{structure as st, text, Tx};

pub fn is_visual(p: &Patch) -> bool {
    p.font_size.is_some()
        || p.align.is_some()
        || p.text_color.is_some()
        || p.border_color.is_some()
        || p.fill_color.is_some()
        || p.border_width.is_some()
        || p.style.is_some()
}

pub fn apply(tx: &mut Tx, node: &Node, w: &Widget, p: &Patch) -> Result<()> {
    if p.font_size.is_some() || p.text_color.is_some() {
        let mut da = w.da.clone();
        if let Some(size) = p.font_size {
            if !(0.0..=1000.0).contains(&size) {
                return invalid("The font size must be between 0 (automatic) and 1000.");
            }
            da.size = size;
        }
        da.color = p.text_color.unwrap_or(da.color);
        tx.dict_mut(w.id)?.set("DA", da.write());
    }
    if let Some(a) = p.align {
        tx.dict_mut(w.id)?.set("Q", match a {
            Align::Left => 0,
            Align::Center => 1,
            Align::Right => 2,
        });
    }

    let mut mk = dict_copy(tx, w.id, "MK");
    let before = mk.clone();
    for (key, color) in [("BC", p.border_color), ("BG", p.fill_color)] {
        match color {
            Some(Some(c)) => mk.set(key, components(c)),
            Some(None) => {
                mk.remove(key.as_bytes());
            }
            None => {}
        }
    }
    if let (Some(s), true) = (p.style, node.kind.is_mark()) {
        let code = match s {
            MarkStyle::Check => "4",
            MarkStyle::Circle => "l",
            MarkStyle::Cross => "8",
            MarkStyle::Diamond => "u",
            MarkStyle::Square => "n",
            MarkStyle::Star => "H",
        };
        mk.set("CA", Object::string_literal(code));
    }
    if let (Some(label), Kind::Button) = (&p.label, node.kind) {
        mk.set("CA", text::string(label));
    }
    if mk != before {
        tx.dict_mut(w.id)?.set("MK", mk);
    }

    if let Some(width) = p.border_width {
        if !(0.0..=100.0).contains(&width) {
            return invalid("The border width must be between 0 and 100 points.");
        }
        let mut bs = dict_copy(tx, w.id, "BS");
        bs.set("W", st::real(width));
        let d = tx.dict_mut(w.id)?;
        d.set("BS", bs);
        d.remove(b"Border");
    }
    Ok(())
}

pub fn components(c: Color) -> Vec<Object> {
    c.rgb().map(st::real).to_vec()
}

/// Gives a checkbox or radio button another on-value, keeping its artwork.
pub fn rename_state(tx: &mut Tx, node: &Node, w: &Widget, to: &str) -> Result<()> {
    if to.trim().is_empty() || to == "Off" {
        return invalid("Enter a value for the ticked state. It cannot be empty or “Off”.");
    }
    if state_text(&w.on) == to {
        return Ok(());
    }
    let new = to.as_bytes().to_vec();
    let mut ap = dict_copy(tx, w.id, "AP");
    for key in ["N", "D", "R"] {
        let Some(Object::Dictionary(states)) = st::get(tx, &ap, key) else { continue };
        let mut states = states.clone();
        if let Some(art) = states.remove(&w.on) {
            states.set(new.clone(), art);
        }
        ap.set(key, states);
    }
    let shared = node.widgets.iter().any(|o| o.id != w.id && o.on == w.on);
    let d = tx.dict_mut(w.id)?;
    d.set("AP", ap);
    if w.checked {
        d.set("AS", Object::Name(new.clone()));
    }
    for &f in &node.dicts {
        let mut opt = tx.get_dictionary(f).ok().and_then(|d| st::array(tx, d, "Opt")).cloned();
        if let Some(slot) = opt.as_mut().and_then(|o| o.get_mut(w.index)) {
            *slot = text::string(to);
        }
        let d = tx.dict_mut(f)?;
        if let Some(opt) = opt {
            d.set("Opt", opt);
        }
        for key in ["V", "DV"] {
            let is_old = d.get(key.as_bytes()).and_then(Object::as_name).is_ok_and(|v| v == w.on);
            if is_old && !shared {
                d.set(key, Object::Name(new.clone()));
            }
        }
    }
    Ok(())
}
