use parking_lot::Mutex;
use serde::{de::DeserializeOwned, Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use core_engine::Result;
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
const MAX_RECENT: usize = 50;

const SECTIONS: &[(&str, &[&str])] = &[
    ("appearance", &["theme", "theme_button", "colors", "palette", "status_bar", "selection_bar", "hidden_tools"]),
    ("viewing", &["mode", "fit", "paper", "left", "right", "drag_pages", "highlight_fields", "hide_annots", "single_keys", "shortcuts"]),
    ("commenting", &["author", "comments", "sticky", "stamps_at_cursor", "styles"]),
    ("filling", &["snap_fill", "fill_across", "fill_down", "date_format", "center_signature"]),
    ("measuring", &["units", "measure", "snap"]),
    ("history", &["history", "history_side", "history_folded"]),
    ("internet", &["lockdown", "update_check", "timestamp_server"]),
    ("files", &["restore", "reopen", "asked_default", RECENT]),
    ("printing", &["print", PRINTERS]),
    ("passwords", &["password"]),
    ("signing", &["signatures", CERTIFICATES]),
];
const OTHER: &str = "other";

pub struct Store {
    file: PathBuf,
    all: Mutex<Settings>,
}

impl Store {
    pub(crate) fn load(folder: &Path) -> Store {
        let all = open(folder);
        obey(&all);
        Store { file: folder.join(FILE), all: Mutex::new(all) }
    }
    pub fn settings(&self) -> Settings {
        let mut s = self.all.lock().clone();
        s.retain(|k, _| ![RECENT, PRINTERS, CERTIFICATES].contains(&k.as_str()));
        s
    }
    pub fn update_settings(&self, patch: Settings) -> Result<Settings> {
        let mut s = self.all.lock();
        for (k, v) in patch {
            if v.is_null() { s.remove(&k) } else { s.insert(k, v) };
        }
        obey(&s);
        write(&self.file, &s)?;
        drop(s);
        Ok(self.settings())
    }
    pub fn recent(&self) -> Vec<RecentFile> {
        self.get(RECENT)
    }
    pub fn update_recent(&self, f: impl FnOnce(&mut Vec<RecentFile>)) -> Result<()> {
        let mut s = self.all.lock();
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

fn obey(s: &Settings) {
    core_engine::net::set_lockdown(s.get("lockdown") == Some(&Value::Bool(true)));
}

fn open(folder: &Path) -> Settings {
    let file = folder.join(FILE);
    let Ok(bytes) = std::fs::read(&file) else { return Settings::new() };
    if let Some(all) = parse(&bytes) {
        return all;
    }
    let _ = std::fs::rename(&file, folder.join(UNREADABLE));
    // A typing mistake in the file must never switch lockdown off.
    let locked = String::from_utf8_lossy(&bytes).split_whitespace().collect::<String>().contains("\"lockdown\":true");
    if locked { Settings::from_iter([("lockdown".into(), true.into())]) } else { Settings::new() }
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
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".feiye-tmp");
    let tmp = PathBuf::from(tmp);
    let result = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(result?)
}
