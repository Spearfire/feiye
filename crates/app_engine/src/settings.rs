use parking_lot::Mutex;
use serde::{de::DeserializeOwned, Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use core_engine::Result;
use platform_engine::guard;
use std::path::{Path, PathBuf};

pub type Settings = Map<String, Value>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentFile {
    pub path: PathBuf,
    pub name: String,
    pub page: usize,
    pub opened: u64,
    #[serde(default)]
    pub pinned: bool,
}

const FILE: &str = "settings.json";
const UNREADABLE: &str = "settings.unreadable.json";
const RECENT: &str = "recent";
pub(crate) const PRINTERS: &str = "printers";
pub(crate) const CERTIFICATES: &str = "certificates";
/// Nothing about the files that were open is kept.
const PRIVATE: &str = "private";
const LOCKDOWN: &str = "lockdown";
const MAX_RECENT: usize = 50;

const SECTIONS: &[(&str, &[&str])] = &[
    ("appearance", &["theme", "theme_button", "colors", "palette", "status_bar", "selection_bar", "sides", "hidden_tools"]),
    ("viewing", &["mode", "fit", "paper", "left", "right", "drag_pages", "highlight_fields", "hide_annots", "single_keys", "shortcuts", "voice", "voice_speed"]),
    ("commenting", &["author", "comments", "sticky", "stamps_at_cursor", "styles"]),
    ("filling", &["snap_fill", "fill_across", "fill_down", "fill_height", "date_format", "center_signature", "details"]),
    ("measuring", &["units", "measure", "snap", "counts"]),
    ("history", &["history", "history_side", "history_folded"]),
    ("privacy", &[PRIVATE, "hide_screen"]),
    ("internet", &[LOCKDOWN, "update_check", "timestamp_server"]),
    ("files", &["restore", "reopen", "asked_default", RECENT]),
    ("printing", &["print", PRINTERS]),
    ("redacting", &["redact_code"]),
    ("batch", &["recipes"]),
    ("passwords", &["password"]),
    ("signing", &["signatures", CERTIFICATES]),
];
const OTHER: &str = "other";
/// The names of the settings that somebody else has fixed. The interface reads it, nothing stores it.
const MANAGED: &str = "managed";
const SWITCHES: [&str; 6] = [LOCKDOWN, PRIVATE, "hide_screen", "update_check", "restore", "asked_default"];
const TEXTS: [&str; 2] = ["timestamp_server", "author"];

/// What the organization that looks after this PC has decided.
pub(crate) fn fixed() -> Settings {
    use platform_engine::policy::{switch, text};
    let switches = SWITCHES.iter().filter_map(|k| Some((k.to_string(), switch(k)?.into())));
    let texts = TEXTS.iter().filter_map(|k| Some((k.to_string(), text(k)?.into())));
    switches.chain(texts).collect()
}

pub struct Store {
    file: PathBuf,
    all: Mutex<Settings>,
    fixed: Settings,
}

impl Store {
    pub(crate) fn load(folder: &Path, fixed: Settings) -> Store {
        let store = Store { file: folder.join(FILE), all: Mutex::new(open(folder)), fixed };
        let mut all = store.all.lock();
        if store.obey(&mut all) {
            let _ = write(&store.file, &all);
        }
        drop(all);
        store
    }
    fn on(&self, s: &Settings, name: &str) -> bool {
        self.fixed.get(name).or_else(|| s.get(name)) == Some(&Value::Bool(true))
    }
    /// Whether something had to be forgotten.
    fn obey(&self, s: &mut Settings) -> bool {
        core_engine::net::set_lockdown(self.on(s, LOCKDOWN));
        self.on(s, PRIVATE) && s.remove(RECENT).is_some()
    }
    pub fn private(&self) -> bool {
        self.on(&self.all.lock(), PRIVATE)
    }
    pub fn settings(&self) -> Settings {
        let mut s = self.all.lock().clone();
        s.retain(|k, _| ![RECENT, PRINTERS, CERTIFICATES].contains(&k.as_str()));
        s.extend(self.fixed.clone());
        if !self.fixed.is_empty() {
            s.insert(MANAGED.into(), self.fixed.keys().cloned().collect());
        }
        s
    }
    pub fn update_settings(&self, patch: Settings) -> Result<Settings> {
        let mut s = self.all.lock();
        for (k, v) in patch.into_iter().filter(|(k, _)| k != MANAGED && !self.fixed.contains_key(k)) {
            if v.is_null() { s.remove(&k) } else { s.insert(k, v) };
        }
        self.obey(&mut s);
        write(&self.file, &s)?;
        drop(s);
        Ok(self.settings())
    }
    pub fn recent(&self) -> Vec<RecentFile> {
        self.get(RECENT)
    }
    pub fn update_recent(&self, f: impl FnOnce(&mut Vec<RecentFile>)) -> Result<()> {
        let mut s = self.all.lock();
        if self.on(&s, PRIVATE) {
            return Ok(());
        }
        let mut r: Vec<RecentFile> = pick(&s, RECENT);
        f(&mut r);
        r.sort_by_key(|x| (!x.pinned, std::cmp::Reverse(x.opened)));
        r.truncate(MAX_RECENT);
        s.insert(RECENT.into(), serde_json::to_value(r).map_err(std::io::Error::from)?);
        write(&self.file, &s)
    }
    pub(crate) fn get<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        pick(&self.all.lock(), name)
    }
    pub(crate) fn put<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        let mut s = self.all.lock();
        s.insert(name.into(), serde_json::to_value(value).map_err(std::io::Error::from)?);
        write(&self.file, &s)
    }
}

fn pick<T: DeserializeOwned + Default>(s: &Settings, name: &str) -> T {
    s.get(name).and_then(|v| T::deserialize(v).ok()).unwrap_or_default()
}

fn open(folder: &Path) -> Settings {
    let file = folder.join(FILE);
    let Ok(bytes) = std::fs::read(&file) else { return Settings::new() };
    if let Some(all) = parse(&bytes) {
        return all;
    }
    let _ = std::fs::rename(&file, folder.join(UNREADABLE));
    // A typing mistake in the file must never switch these off.
    let text: String = String::from_utf8_lossy(&bytes).split_whitespace().collect();
    let kept = [LOCKDOWN, PRIVATE, "hide_screen"].into_iter().filter(|k| text.contains(&format!("\"{k}\":true")));
    kept.map(|k| (k.to_string(), true.into())).collect()
}

fn parse(bytes: &[u8]) -> Option<Settings> {
    let file: Settings = serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()?;
    let mut all = Settings::new();
    for (k, v) in file {
        match v {
            Value::Object(section) if k == OTHER || SECTIONS.iter().any(|(name, _)| *name == k) => all.extend(section),
            v => drop(all.insert(k, v)),
        }
    }
    Some(all)
}

struct Ordered<T>(Vec<(&'static str, T)>);
impl<T: Serialize> Serialize for Ordered<T> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().map(|(k, v)| (k, v)))
    }
}

fn write(file: &Path, all: &Settings) -> Result<()> {
    let mut rest = all.clone();
    let mut sections = Vec::new();
    for (name, keys) in SECTIONS {
        let found: Vec<_> = keys.iter().filter_map(|k| Some((*k, rest.remove(*k)?))).collect();
        if !found.is_empty() {
            sections.push((*name, Section::Known(Ordered(found))));
        }
    }
    if !rest.is_empty() {
        sections.push((OTHER, Section::Other(rest)));
    }
    let mut text = serde_json::to_vec_pretty(&Ordered(sections)).map_err(std::io::Error::from)?;
    text.push(b'\n');
    write_atomic(file, &text)
}

#[derive(Serialize)]
#[serde(untagged)]
enum Section {
    Known(Ordered<Value>),
    Other(Settings),
}

/// Brings over what versions up to 0.6.1 kept in the user's AppData. Nothing old is removed before it is safe in its new place.
pub fn adopt(folder: &Path, old: &Path) -> Result<()> {
    const PARTS: [(&str, &str); 3] = [("recent.json", RECENT), ("identities.json", CERTIFICATES), ("printer-settings.json", PRINTERS)];
    let moved = old != folder;
    let left: Vec<_> = PARTS.iter().filter(|(f, _)| old.join(f).is_file()).collect();
    if (moved && !folder.join(FILE).exists() && old.join(FILE).exists()) || !left.is_empty() {
        let mut all = if folder.join(FILE).exists() { open(folder) } else { open(old) };
        for (f, key) in &left {
            if let (false, Ok(v)) = (all.contains_key(*key), serde_json::from_slice(&std::fs::read(old.join(f))?)) {
                all.insert((*key).into(), v);
            }
        }
        write(&folder.join(FILE), &all)?;
    }
    if let Ok(files) = std::fs::read_dir(old.join("recovery")) {
        let to = recovery(folder);
        std::fs::create_dir_all(&to)?;
        for f in files.flatten() {
            let place = to.join(f.file_name());
            if !place.exists() {
                write_atomic(&place, &std::fs::read(f.path())?)?;
            }
            std::fs::remove_file(f.path())?;
        }
        std::fs::remove_dir(old.join("recovery"))?;
    }
    for (f, _) in left {
        std::fs::remove_file(old.join(f))?;
    }
    if moved && old.is_dir() {
        let _ = std::fs::remove_file(old.join(FILE));
        let _ = std::fs::remove_dir(old);
    }
    Ok(())
}

pub(crate) fn recovery(folder: &Path) -> PathBuf {
    folder.join("data").join("recovery")
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    write_marked(path, bytes, None)
}
/// Writes what came out of `source`. If Windows is careful with that file, it stays careful with this one, and always with programs.
pub fn write_from(source: Option<&Path>, path: &Path, bytes: &[u8]) -> Result<()> {
    let zone = source.and_then(guard::zone).or(guard::runs(path).then_some(guard::INTERNET));
    write_marked(path, bytes, zone)
}
fn write_marked(path: &Path, bytes: &[u8], zone: Option<u8>) -> Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".feiye-tmp");
    let tmp = PathBuf::from(tmp);
    let result = std::fs::write(&tmp, bytes).and_then(|_| {
        zone.into_iter().for_each(|z| guard::mark(&tmp, z));
        std::fs::rename(&tmp, path)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(result?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_organization_fixed_stays_as_it_is() {
        let dir = std::env::temp_dir().join(format!("feiye-fixed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let set = |list: &[(&str, Value)]| list.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<Settings>();
        Store::load(&dir, Settings::new()).update_settings(set(&[("author", "Ada".into())])).unwrap();

        let s = Store::load(&dir, set(&[("update_check", false.into()), ("author", "The Office".into())]));
        let now = s.update_settings(set(&[("update_check", true.into()), ("units", "in".into()), (MANAGED, Value::Null)])).unwrap();
        assert_eq!((&now["update_check"], &now["author"], &now["units"]), (&false.into(), &"The Office".into(), &"in".into()));
        assert_eq!(now[MANAGED], serde_json::json!(["author", "update_check"]));

        let free = Store::load(&dir, Settings::new()).settings();
        assert_eq!((&free["author"], &free["units"], free.contains_key("update_check")), (&"Ada".into(), &"in".into(), false));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
