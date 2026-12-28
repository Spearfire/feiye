use parking_lot::Mutex;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{Map, Value};
use feiye_core::Result;
use std::path::{Path, PathBuf};

/// Free-form preferences owned by the front end; unknown keys survive version changes.
pub type Settings = Map<String, Value>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentFile {
    pub path: PathBuf,
    pub name: String,
    pub page: usize,
    /// Unix seconds.
    pub opened: u64,
    #[serde(default)]
    pub pinned: bool,
}

/// Small JSON files in the data folder. Nothing here ever leaves the computer.
pub struct Store {
    dir: PathBuf,
    settings: Mutex<Settings>,
    recent: Mutex<Vec<RecentFile>>,
}

const MAX_RECENT: usize = 50;

impl Store {
    pub(crate) fn load(dir: &Path) -> Store {
        let settings = read(&dir.join("settings.json"));
        obey(&settings);
        Store {
            settings: Mutex::new(settings),
            recent: Mutex::new(read(&dir.join("recent.json"))),
            dir: dir.to_path_buf(),
        }
    }
    pub fn settings(&self) -> Settings {
        self.settings.lock().clone()
    }
    /// Merges top-level keys; a null removes the key.
    pub fn update_settings(&self, patch: Settings) -> Result<Settings> {
        let mut s = self.settings.lock();
        for (k, v) in patch {
            if v.is_null() { s.remove(&k) } else { s.insert(k, v) };
        }
        obey(&s);
        self.write("settings.json", &*s)?;
        Ok(s.clone())
    }
    pub fn recent(&self) -> Vec<RecentFile> {
        self.recent.lock().clone()
    }
    pub fn update_recent(&self, f: impl FnOnce(&mut Vec<RecentFile>)) -> Result<()> {
        let mut r = self.recent.lock();
        f(&mut r);
        r.sort_by_key(|x| (!x.pinned, std::cmp::Reverse(x.opened)));
        r.truncate(MAX_RECENT);
        self.write("recent.json", &*r)
    }
    /// Any other named JSON document (saved signatures, custom stamps, print presets).
    pub fn get<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        read(&self.dir.join(format!("{name}.json")))
    }
    pub fn put<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        self.write(&format!("{name}.json"), value)
    }
    fn write<T: Serialize + ?Sized>(&self, name: &str, v: &T) -> Result<()> {
        write_atomic(&self.dir.join(name), &serde_json::to_vec_pretty(v).map_err(std::io::Error::from)?)
    }
}

/// The one setting the engine acts on itself.
fn obey(s: &Settings) {
    feiye_core::net::set_lockdown(s.get("lockdown") == Some(&Value::Bool(true)));
}

fn read<T: DeserializeOwned + Default>(p: &Path) -> T {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Writes next to the target and renames, so a crash never leaves half a file.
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
