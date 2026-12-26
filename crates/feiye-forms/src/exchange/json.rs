//! `{ "full.name": "value" }`. Nested objects are accepted as groups when reading.

use super::Entry;
use crate::model::FieldValue;
use serde_json::{Map, Value};
use feiye_core::{Error, Result};

pub fn write(entries: &[Entry]) -> Result<Vec<u8>> {
    let mut m = Map::new();
    for e in entries {
        m.insert(e.name.clone(), serde_json::to_value(&e.value).map_err(Error::invalid)?);
    }
    serde_json::to_vec_pretty(&m).map_err(Error::invalid)
}

pub fn read(text: &str) -> Result<Vec<(String, FieldValue)>> {
    let v: Value = serde_json::from_str(text).map_err(|e| Error::Invalid(format!("This is not a valid JSON file: {e}.")))?;
    let mut out = vec![];
    // serde_json limits nesting itself.
    collect("", v, &mut out)?;
    Ok(out)
}

fn collect(prefix: &str, v: Value, out: &mut Vec<(String, FieldValue)>) -> Result<()> {
    let Value::Object(m) = v else {
        let value = serde_json::from_value(v).map_err(|e| Error::Invalid(format!("“{prefix}”: {e}.")))?;
        out.push((prefix.to_string(), value));
        return Ok(());
    };
    for (k, v) in m {
        let name = if prefix.is_empty() { k } else { format!("{prefix}.{k}") };
        collect(&name, v, out)?;
    }
    Ok(())
}
