use crate::App;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use feiye_core::{Error, Result};
use std::collections::BTreeMap;
use std::sync::Arc;

pub enum Reply {
    Json(Value),
    /// Raw bytes (bitmaps, thumbnails), sent without JSON encoding.
    Binary(Vec<u8>),
}

type Handler = Box<dyn Fn(&Arc<App>, Value) -> Result<Reply> + Send + Sync>;

/// The command table. Each feature module adds its own rows.
#[derive(Default)]
pub struct Registry {
    handlers: BTreeMap<&'static str, Handler>,
}

impl Registry {
    /// `name` is `area.verb`. Arguments and result are plain serde types.
    pub fn json<A, R, F>(&mut self, name: &'static str, f: F)
    where
        A: DeserializeOwned,
        R: Serialize,
        F: Fn(&Arc<App>, A) -> Result<R> + Send + Sync + 'static,
    {
        self.insert(name, move |app, v| {
            let out = f(app, parse(name, v)?)?;
            Ok(Reply::Json(serde_json::to_value(out).map_err(Error::invalid)?))
        });
    }
    pub fn binary<A, F>(&mut self, name: &'static str, f: F)
    where
        A: DeserializeOwned,
        F: Fn(&Arc<App>, A) -> Result<Vec<u8>> + Send + Sync + 'static,
    {
        self.insert(name, move |app, v| Ok(Reply::Binary(f(app, parse(name, v)?)?)));
    }
    fn insert(&mut self, name: &'static str, h: impl Fn(&Arc<App>, Value) -> Result<Reply> + Send + Sync + 'static) {
        assert!(self.handlers.insert(name, Box::new(h)).is_none(), "duplicate command {name}");
    }
    pub(crate) fn call(&self, app: &Arc<App>, name: &str, args: Value) -> Result<Reply> {
        let h = self.handlers.get(name).ok_or_else(|| Error::Unsupported(format!("Unknown command {name}")))?;
        // A malformed file must never take the whole app down.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| h(app, args))).unwrap_or_else(|p| {
            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()));
            log::error!("{name} panicked: {msg:?}");
            Err(Error::Pdf("Something in this file could not be processed.".into()))
        })
    }
    pub(crate) fn names(&self) -> Vec<&'static str> {
        self.handlers.keys().copied().collect()
    }
}

fn parse<A: DeserializeOwned>(name: &str, v: Value) -> Result<A> {
    let v = if v.is_null() { Value::Object(Default::default()) } else { v };
    serde_json::from_value(v).map_err(|e| Error::Invalid(format!("{name}: {e}")))
}
