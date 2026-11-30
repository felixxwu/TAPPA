//! The player's saved state; the one place systems write it, and what `trace::read` snapshots. `doc` is the whole save file (`save_manager.gd`'s profile dict, unknown keys kept).

use crate::save::{self, default_profile, Doc, Store, KEY_CARS, SAVE_DEBOUNCE_SEC};
use serde_json::{json, Value};
use std::collections::HashSet;

pub struct Profile {
    pub money: i64,
    pub cars: Vec<Value>,
    pub parts: Value,
    pub owned: Value,
    pub doc: Doc,
    pub key: String,
    pub known_models: Option<HashSet<String>>,
    pub save_disabled: bool,
    /// Counters stand in for Godot's `profile_changed`, `flushed` and `replaced` signals: watchers remember the last value they saw.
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
            parts: Value::Null,
            owned: Value::Null,
            doc: default_profile(),
            key: save::PROFILE_KEY.to_string(),
            known_models: None,
            save_disabled: false,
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

    /// Marks the profile dirty. `sync` false is churn (where the car is): written to disk, but not worth a cloud upload.
    pub fn save(&mut self, sync: bool, now: f64) {
        for k in self.undeclared_keys() {
            if self.reported_keys.insert(k.clone()) {
                eprintln!("Save: profile key '{k}' is written but not declared in default_profile()");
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
        if self.save_due.is_some_and(|due| now >= due) {
            self.save_now(store);
        }
    }

    pub fn save_now(&mut self, store: &dyn Store) {
        if self.save_disabled {
            return;
        }
        self.save_due = None;
        if let Err(e) = save::write_profile(store, &self.key, &self.doc) {
            eprintln!("Save: could not write the profile: {e}");
        }
    }

    /// The single "we are about to go away" entry point (close, pause, page hidden).
    pub fn flush_and_sync(&mut self, store: &dyn Store) {
        self.save_now(store);
        self.flushes += 1;
    }

    /// Wipes the career but keeps the cloud bookkeeping (so the wipe uploads above the old copy) and the device's settings.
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

    /// Swaps in a profile from the cloud through the same migrate and sanitise path as a file; `false` (nothing changed) when it is from a newer build. Settings stay on this device.
    pub fn adopt_profile(&mut self, incoming: &Doc) -> bool {
        let Some(migrated) = save::migrate(incoming.clone()) else { return false };
        let settings = self.doc.get("settings").cloned();
        self.doc = save::sanitise(migrated, self.known_models.as_ref());
        self.note_known_keys();
        if let Some(s) = settings {
            self.doc.insert("settings".into(), s);
        }
        self.replacements += 1;
        true
    }

    /// A copy nothing rotates, so "use cloud" chosen by mistake is recoverable.
    pub fn write_conflict_backup(&self, store: &dyn Store, copy: Option<&Doc>) {
        save::write_copy(store, &format!("{}.conflict.bak", self.key), copy.unwrap_or(&self.doc));
    }

    pub fn grant_car(&mut self, model_id: &str, now: f64) -> Value {
        let id = self.doc.get("next_instance_id").and_then(int_of).unwrap_or(1);
        let car = json!({"instance_id": id, "model_id": model_id, "tuning": {}});
        self.doc.insert("next_instance_id".into(), json!(id + 1));
        self.cars_mut().push(car.clone());
        self.save(true, now);
        car
    }

    pub fn get_car(&self, instance_id: i64) -> Option<&Value> {
        self.doc.get(KEY_CARS)?.as_array()?.iter().find(|c| c.get("instance_id").and_then(int_of) == Some(instance_id))
    }

    pub fn set_car_parts(&mut self, instance_id: i64, parts: Value, now: f64) {
        self.set_car_field(instance_id, "parts", parts, now);
    }

    pub fn set_tuning(&mut self, instance_id: i64, tuning: Value, now: f64) {
        self.set_car_field(instance_id, "tuning", tuning, now);
    }

    pub fn get_setting(&self, key: &str) -> Option<&Value> {
        self.doc.get("settings")?.get(key)
    }

    /// Device preferences are never uploaded, so changing one owes the cloud nothing.
    pub fn set_setting(&mut self, key: &str, value: Value, now: f64) {
        self.settings_mut().insert(key.into(), value);
        self.save(false, now);
    }

    pub fn erase_setting(&mut self, key: &str, now: f64) {
        self.settings_mut().remove(key);
        self.save(false, now);
    }

    /// Top-level keys code wrote that `default_profile()` does not declare (and the file did not already carry).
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

    fn set_car_field(&mut self, instance_id: i64, field: &str, value: Value, now: f64) {
        let Some(car) = self.cars_mut().iter_mut().find(|c| c.get("instance_id").and_then(int_of) == Some(instance_id)) else { return };
        car[field] = value;
        self.save(true, now);
    }
}

fn int_of(v: &Value) -> Option<i64> {
    v.as_f64().map(|f| f as i64)
}
