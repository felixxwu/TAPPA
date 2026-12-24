//! The save file: the profile document's shape, loading with fallbacks, migration, sanitising and the atomic write.

use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

pub type Doc = Map<String, Value>;

pub const SCHEMA_VERSION: i64 = 9;
pub const KEY_CARS: &str = "cars";
pub const KEY_WORLD: &str = "world";
pub const PROFILE_KEY: &str = "profile.json";
pub const SAVE_DEBOUNCE_SEC: f64 = 1.0;
pub const SAVE_RETRY_SEC: f64 = 2.0;

pub trait Store {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn remove(&self, key: &str);
}

#[derive(Default)]
pub struct MemStore(RefCell<HashMap<String, String>>);

impl MemStore {
    pub fn keys(&self) -> Vec<String> {
        let mut k: Vec<String> = self.0.borrow().keys().cloned().collect();
        k.sort();
        k
    }
}

impl Store for MemStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.borrow().get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0.borrow_mut().insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn remove(&self, key: &str) {
        self.0.borrow_mut().remove(key);
    }
}

pub fn default_profile() -> Doc {
    let Value::Object(m) = json!({
        "schema_version": SCHEMA_VERSION, "created_utc": "", "updated_utc": "", "next_instance_id": 1,
        KEY_CARS: [], KEY_WORLD: {}, "settings": {}, "cloud_revision": 0, "cloud_uid": "", "cloud_upload_hash": null, "unsynced": false, "used_teleport_anywhere": false,
    }) else {
        unreachable!()
    };
    m
}

pub fn migrate(mut p: Doc) -> Option<Doc> {
    if p.get("schema_version").and_then(Value::as_f64).unwrap_or(0.0) as i64 != SCHEMA_VERSION {
        return None;
    }
    for (k, v) in default_profile() {
        p.entry(k).or_insert(v);
    }
    Some(p)
}

pub fn sanitise(mut p: Doc, known_models: Option<&HashSet<String>>) -> Doc {
    let cars = p.get(KEY_CARS).and_then(Value::as_array).cloned().unwrap_or_default();
    let kept: Vec<Value> = cars.into_iter().filter(|c| known_models.is_none_or(|k| k.contains(c.get("model_id").and_then(Value::as_str).unwrap_or("")))).collect();
    let car_id = |c: &Value| c.get("instance_id").and_then(Value::as_f64).map_or(-1, |v| v as i64);
    if let Some(world) = p.get_mut(KEY_WORLD).and_then(Value::as_object_mut).filter(|w| !w.is_empty()) {
        let active = world.get("car").and_then(Value::as_f64).map_or(-1, |v| v as i64);
        if !kept.iter().any(|c| car_id(c) == active) {
            match kept.first() {
                None => world.clear(),
                Some(first) => {
                    world.insert("car".into(), json!(car_id(first)));
                    world.insert("car_state".into(), json!({}));
                }
            }
        }
    }
    p.insert(KEY_CARS.into(), Value::Array(kept));
    p
}

fn parse_doc(raw: &str) -> Option<Doc> {
    match serde_json::from_str(raw) {
        Ok(Value::Object(m)) if !m.is_empty() => Some(m),
        _ => None,
    }
}

fn read_doc(store: &dyn Store, key: &str) -> Option<Doc> {
    parse_doc(&store.get(key)?)
}

pub fn load_or_new(store: &dyn Store, key: &str, known_models: Option<&HashSet<String>>) -> Doc {
    let mut loaded = read_doc(store, key);
    if loaded.is_none() {
        if let Some(raw) = store.get(key) {
            let _ = store.set(&format!("{key}.corrupt.bak"), &raw);
        }
        loaded = read_doc(store, &format!("{key}.tmp")).or_else(|| read_doc(store, &format!("{key}.bak")));
    }
    let Some(loaded) = loaded else { return default_profile() };
    let version = loaded.get("schema_version").and_then(Value::as_f64).unwrap_or(0.0) as i64;
    match migrate(loaded.clone()) {
        Some(m) => sanitise(m, known_models),
        None => {
            if version > SCHEMA_VERSION {
                write_copy(store, &format!("{key}.newer.bak"), &loaded);
            }
            default_profile()
        }
    }
}

pub fn write_profile(store: &dyn Store, key: &str, p: &Doc) -> Result<(), String> {
    let backup = store.get(key).filter(|raw| parse_doc(raw).is_some()).map_or(Ok(()), |old| store.set(&format!("{key}.bak"), &old));
    store.set(key, &Value::Object(p.clone()).to_string())?;
    if let Err(e) = backup {
        crate::log::warn(&format!("Save: could not keep a backup: {e}"));
    }
    Ok(())
}

pub fn write_copy(store: &dyn Store, key: &str, p: &Doc) {
    let _ = store.set(key, &Value::Object(p.clone()).to_string());
}

pub fn iso_utc(unix: f64) -> String {
    let secs = unix as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}
