//! The player's saved state; the one place systems write it, and what `trace::read` snapshots. `doc` is the whole save file, unknown keys kept.

use crate::save::{self, default_profile, Doc, Store, KEY_CARS, SAVE_DEBOUNCE_SEC, SAVE_RETRY_SEC};
use serde_json::{json, Value};
use std::collections::HashSet;

pub const PROGRESS_SETTINGS: [&str; 8] = ["level_money", "level_cars", "level_car", "level_rally", "run_stats", "garage", "run_saved", crate::fitting::TUNING_KEY];

pub struct Profile {
    pub money: i64,
    pub cars: Vec<Value>,
    pub owned: Value,
    pub doc: Doc,
    pub key: String,
    pub known_models: Option<HashSet<String>>,
    pub save_disabled: bool,
    pub save_failing: bool,
    pub changes: u64,
    pub flushes: u64,
    pub replacements: u64,
    save_due: Option<f64>,
    known_keys: HashSet<String>,
    reported_keys: HashSet<String>,
}

impl Default for Profile {
    fn default() -> Self {
        let mut p = Profile {
            money: 0,
            cars: Vec::new(),
            owned: Value::Null,
            doc: default_profile(),
            key: save::PROFILE_KEY.to_string(),
            known_models: None,
            save_disabled: false,
            save_failing: false,
            changes: 0,
            flushes: 0,
            replacements: 0,
            save_due: None,
            known_keys: HashSet::new(),
            reported_keys: HashSet::new(),
        };
        p.note_known_keys();
        p
    }
}

impl Profile {
    pub fn load_or_new(&mut self, store: &dyn Store) {
        self.save_disabled = false;
        self.doc = save::load_or_new(store, &self.key, self.known_models.as_ref());
        self.note_known_keys();
    }

    pub fn save(&mut self, sync: bool, now: f64) {
        for k in self.undeclared_keys() {
            if self.reported_keys.insert(k.clone()) {
                crate::log::warn(&format!("Save: profile key '{k}' is written but not declared in default_profile()"));
            }
        }
        if sync {
            self.doc.insert("updated_utc".into(), json!(save::iso_utc(now)));
            self.doc.insert("unsynced".into(), json!(true));
            self.changes += 1;
        }
        if !self.save_disabled && self.save_due.is_none() {
            self.save_due = Some(now + SAVE_DEBOUNCE_SEC);
        }
    }

    pub fn tick_save(&mut self, store: &dyn Store, now: f64) {
        if self.save_failing && self.save_due.is_none() {
            self.save_due = Some(now + SAVE_RETRY_SEC);
        }
        if self.save_due.is_some_and(|due| now >= due) {
            self.save_now(store);
        }
    }

    pub fn save_now(&mut self, store: &dyn Store) {
        if self.save_disabled {
            return;
        }
        self.save_due = None;
        let written = save::write_profile(store, &self.key, &self.doc);
        let was_failing = std::mem::replace(&mut self.save_failing, written.is_err());
        if let (Err(e), false) = (written, was_failing) {
            crate::log::warn(&format!("Save: could not write the profile: {e}"));
        }
    }

    pub fn flush_and_sync(&mut self, store: &dyn Store) {
        self.save_now(store);
        self.flushes += 1;
    }

    pub fn reset_new_game(&mut self, store: &dyn Store) {
        let mut fresh = default_profile();
        for k in ["cloud_revision", "cloud_uid", "settings"] {
            if let Some(v) = self.doc.get(k) {
                fresh.insert(k.into(), v.clone());
            }
        }
        self.doc = fresh;
        self.note_known_keys();
        self.save_disabled = false;
        self.save_now(store);
        self.replacements += 1;
    }

    pub fn has_unsynced(&self) -> bool {
        self.doc.get("unsynced").and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn mark_synced(&mut self, store: &dyn Store) {
        self.doc.insert("unsynced".into(), json!(false));
        self.save_now(store);
    }

    pub fn adopt_profile(&mut self, incoming: &Doc) -> bool {
        let Some(migrated) = save::migrate(incoming.clone()) else { return false };
        let mut settings = self.doc.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
        let incoming = migrated.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
        for k in PROGRESS_SETTINGS {
            match incoming.get(k) {
                Some(v) => settings.insert(k.into(), v.clone()),
                None => settings.remove(k),
            };
        }
        self.doc = save::sanitise(migrated, self.known_models.as_ref());
        self.note_known_keys();
        self.doc.insert("settings".into(), Value::Object(settings));
        self.replacements += 1;
        true
    }

    pub fn write_conflict_backup(&self, store: &dyn Store, copy: Option<&Doc>) {
        save::write_copy(store, &format!("{}.conflict.bak", self.key), copy.unwrap_or(&self.doc));
    }

    pub fn grant_car(&mut self, model_id: &str, now: f64) -> Value {
        let highest_owned = self.doc.get(KEY_CARS).and_then(Value::as_array).into_iter().flatten().filter_map(|c| c.get("instance_id").and_then(int_of)).max();
        let id = self.doc.get("next_instance_id").and_then(int_of).unwrap_or(1).max(highest_owned.map_or(1, |h| h + 1));
        let car = json!({"instance_id": id, "model_id": model_id, "tuning": {}});
        self.doc.insert("next_instance_id".into(), json!(id + 1));
        self.cars_mut().push(car.clone());
        self.save(true, now);
        car
    }

    pub fn models(&self) -> impl Iterator<Item = &str> {
        self.cars.iter().filter_map(|c| c.as_str().or_else(|| c.get("model_id")?.as_str()))
    }

    pub fn owns(&self, model: &str) -> bool {
        self.models().any(|m| m == model)
    }

    pub fn progress_settings(&self) -> serde_json::Map<String, Value> {
        let settings = self.doc.get("settings").and_then(Value::as_object);
        PROGRESS_SETTINGS.iter().filter_map(|k| Some((k.to_string(), settings?.get(*k)?.clone()))).collect()
    }

    pub fn get_setting(&self, key: &str) -> Option<&Value> {
        self.doc.get("settings")?.get(key)
    }

    pub fn set_setting(&mut self, key: &str, value: Value, now: f64) {
        self.settings_mut().insert(key.into(), value);
        self.save(PROGRESS_SETTINGS.contains(&key), now);
    }

    pub fn fill_setting(&mut self, key: &str, value: Value, now: f64) {
        self.settings_mut().insert(key.into(), value);
        self.save(false, now);
    }

    pub fn erase_setting(&mut self, key: &str, now: f64) {
        self.settings_mut().remove(key);
        self.save(PROGRESS_SETTINGS.contains(&key), now);
    }

    pub fn undeclared_keys(&self) -> Vec<String> {
        self.doc.keys().filter(|k| !self.known_keys.contains(*k)).cloned().collect()
    }

    fn note_known_keys(&mut self) {
        self.known_keys = self.doc.keys().cloned().chain(default_profile().keys().cloned()).collect();
    }

    fn cars_mut(&mut self) -> &mut Vec<Value> {
        if !self.doc.get(KEY_CARS).is_some_and(Value::is_array) {
            self.doc.insert(KEY_CARS.into(), json!([]));
        }
        self.doc.get_mut(KEY_CARS).and_then(Value::as_array_mut).unwrap()
    }

    fn settings_mut(&mut self) -> &mut serde_json::Map<String, Value> {
        if !self.doc.get("settings").is_some_and(Value::is_object) {
            self.doc.insert("settings".into(), json!({}));
        }
        self.doc.get_mut("settings").and_then(Value::as_object_mut).unwrap()
    }
}

fn int_of(v: &Value) -> Option<i64> {
    v.as_f64().map(|f| f as i64)
}
