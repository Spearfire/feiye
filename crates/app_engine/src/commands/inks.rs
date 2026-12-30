use super::convert;
use crate::{App, Registry};
use atlas_engine::structure as st;
use core_engine::{Error, Result};
use mercury_engine::inks::{self, Press};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// The usual one for magazines, which every Windows has.
const USUAL: &str = "RSWOP.icm";
const SIDE: std::ops::RangeInclusive<u32> = 16..=4000;

#[derive(Deserialize)]
struct Profiles {
    doc: u32,
}
#[derive(Serialize)]
struct Profile {
    name: String,
    path: PathBuf,
}
#[derive(Serialize)]
struct Known {
    /// The name of the profile that the document itself brings along.
    own: Option<String>,
    installed: Vec<Profile>,
}
#[derive(Deserialize)]
struct Chosen {
    path: PathBuf,
}
#[derive(Deserialize)]
struct Render {
    doc: u32,
    page: usize,
    width: u32,
    profile: Option<PathBuf>,
}

pub fn register(r: &mut Registry) {
    r.json("inks.profiles", |app, a: Profiles| {
        let own = app.session(a.doc)?.read(|d| Ok(inks::intended(d)))?;
        Ok(Known { own: own.and_then(|p| Some(inks::press_profile(&p).ok()?.name)), installed: installed() })
    });
    r.json("inks.profile", |_, a: Chosen| {
        let name = inks::press_profile(&std::fs::read(&a.path)?)?.name;
        Ok(Profile { name, path: a.path })
    });
    r.binary("inks.render", render);
}

/// Every installed profile for a press, the usual one first.
fn installed() -> Vec<Profile> {
    let read = |path: PathBuf| Some(Profile { name: inks::press_profile(&std::fs::read(&path).ok()?).ok()?.name, path });
    let mut list: Vec<Profile> = platform_engine::color::profiles().into_iter().filter_map(read).collect();
    list.sort_by_key(|p| p.path.file_name().is_none_or(|n| !n.eq_ignore_ascii_case(USUAL)));
    list
}

/// The length of a description, the description, then each ink's plate.
fn render(app: &Arc<App>, a: Render) -> Result<Vec<u8>> {
    let doc = app.session(a.doc)?.read(|d| Ok(d.clone()))?;
    if a.page >= st::pages(&doc).len() {
        return Err(Error::NotFound(format!("There is no page {}", a.page + 1)));
    }
    let profile = match &a.profile {
        Some(path) => {
            let bytes = std::fs::read(path)?;
            inks::press_profile(&bytes)?;
            Some(bytes)
        }
        None => inks::intended(&doc),
    };
    let press = profile.map_or_else(Press::default, |p| Press::new(&p, platform_engine::color::to_ink));
    let page = convert::subset(&doc, &[a.page])?;
    let width = a.width.clamp(*SIDE.start(), *SIDE.end());
    let plates = inks::plates(&app.engine, &page, &press, width as f64)?;
    let about = serde_json::to_vec(&plates).map_err(|e| Error::Invalid(e.to_string()))?;
    let mut out = (about.len() as u32).to_le_bytes().to_vec();
    out.extend(about);
    out.extend(plates.data);
    Ok(out)
}
