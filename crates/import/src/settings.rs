//! Per-asset import settings from `assets.json`: which importer a source file goes through and its options.

use serde_json::{Map, Value};

pub const MANIFEST: &str = "assets.json";

#[derive(Default, Debug)]
pub struct Settings(pub Map<String, Value>);

impl Settings {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }

    pub fn float(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_f64()
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        self.float(key).map(|f| f as i64)
    }

    pub fn bool(&self, key: &str) -> Option<bool> {
        self.get(key)?.as_bool()
    }
}

/// Every source file the manifest lists, in path order, with its settings.
pub fn manifest(root: &std::path::Path) -> Result<Vec<(String, Settings)>, String> {
    let text = std::fs::read(root.join(MANIFEST)).map_err(|e| format!("{MANIFEST}: {e}"))?;
    let all: Map<String, Value> = serde_json::from_slice(&text).map_err(|e| format!("{MANIFEST}: {e}"))?;
    let mut list: Vec<(String, Settings)> = all.into_iter().map(|(k, v)| (k, Settings(v.as_object().cloned().unwrap_or_default()))).collect();
    list.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(list)
}

/// The settings of one source file (`rel` from the project root), empty when the manifest doesn't list it.
pub fn of(root: &std::path::Path, rel: &str) -> Settings {
    manifest(root).ok().and_then(|m| m.into_iter().find(|(k, _)| k == rel)).map(|(_, s)| s).unwrap_or_default()
}
