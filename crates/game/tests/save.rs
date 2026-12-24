//! Save loading rules: fallbacks, refusing newer files, keeping unknown keys, and the rolling backup.

use game::profile::Profile;
use game::save::{load_or_new, MemStore, Store, SCHEMA_VERSION};
use serde_json::json;

const KEY: &str = "profile.json";

#[test]
fn a_corrupt_primary_falls_back_to_the_backup_and_keeps_a_copy() {
    let store = MemStore::default();
    store.set(KEY, "{not json").unwrap();
    store.set("profile.json.bak", &json!({"schema_version": SCHEMA_VERSION, "next_instance_id": 9}).to_string()).unwrap();
    let doc = load_or_new(&store, KEY, None);
    assert_eq!(doc["next_instance_id"], 9);
    assert_eq!(store.get("profile.json.corrupt.bak").as_deref(), Some("{not json"));
}

#[test]
fn a_save_after_a_corrupt_primary_keeps_the_good_backup() {
    let store = MemStore::default();
    store.set(KEY, "{not json").unwrap();
    store.set("profile.json.bak", &json!({"schema_version": SCHEMA_VERSION, "next_instance_id": 9}).to_string()).unwrap();
    let mut p = Profile::default();
    p.load_or_new(&store);
    p.save_now(&store);
    let bak: serde_json::Value = serde_json::from_str(&store.get("profile.json.bak").unwrap()).unwrap();
    assert_eq!(bak["next_instance_id"], 9);
}

#[test]
fn a_newer_file_starts_fresh_but_is_kept_aside() {
    let store = MemStore::default();
    let newer = json!({"schema_version": SCHEMA_VERSION + 1, "next_instance_id": 9}).to_string();
    store.set(KEY, &newer).unwrap();
    let doc = load_or_new(&store, KEY, None);
    assert_eq!(doc["next_instance_id"], 1);
    assert!(store.get("profile.json.newer.bak").is_some());
}

#[test]
fn missing_keys_are_backfilled_and_unknown_keys_survive() {
    let store = MemStore::default();
    store.set(KEY, &json!({"schema_version": SCHEMA_VERSION, "future_thing": [1, 2]}).to_string()).unwrap();
    let doc = load_or_new(&store, KEY, None);
    assert_eq!(doc["future_thing"], json!([1, 2]));
    assert!(doc.contains_key("cars") && doc.contains_key("settings"));
}

#[test]
fn unknown_cars_are_dropped_when_a_roster_is_given() {
    let store = MemStore::default();
    let cars = json!([{"instance_id": 1, "model_id": "kept"}, {"instance_id": 2, "model_id": "gone"}]);
    store.set(KEY, &json!({"schema_version": SCHEMA_VERSION, "cars": cars}).to_string()).unwrap();
    let known = ["kept".to_string()].into_iter().collect();
    let doc = load_or_new(&store, KEY, Some(&known));
    assert_eq!(doc["cars"].as_array().unwrap().len(), 1);
}

#[test]
fn saving_twice_leaves_the_previous_file_as_the_backup() {
    let store = MemStore::default();
    let mut p = Profile::default();
    p.load_or_new(&store);
    p.grant_car("x", 1.0);
    p.save_now(&store);
    p.grant_car("x", 2.0);
    p.save_now(&store);
    let bak: serde_json::Value = serde_json::from_str(&store.get("profile.json.bak").unwrap()).unwrap();
    assert_eq!(bak["cars"].as_array().unwrap().len(), 1);
}

struct NoRoomForBackup(MemStore);

impl Store for NoRoomForBackup {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        if key.ends_with(".bak") { Err("full".into()) } else { self.0.set(key, value) }
    }
    fn remove(&self, key: &str) {
        self.0.remove(key)
    }
}

#[test]
fn a_backup_that_does_not_fit_does_not_stop_the_save_itself() {
    let store = NoRoomForBackup(MemStore::default());
    let mut p = Profile::default();
    p.load_or_new(&store);
    p.save_now(&store);
    p.grant_car("x", 1.0);
    p.save_now(&store);
    assert_eq!(load_or_new(&store, KEY, None)["cars"].as_array().unwrap().len(), 1);
}

#[test]
fn a_granted_car_never_reuses_an_instance_id_already_owned() {
    let store = MemStore::default();
    let mut p = Profile::default();
    p.load_or_new(&store);
    p.doc.insert("next_instance_id".into(), json!(1));
    p.doc.insert("cars".into(), json!([{"instance_id": 5, "model_id": "x", "tuning": {}}]));
    let car = p.grant_car("y", 1.0);
    assert_eq!(car["instance_id"], 6);
    let ids: Vec<_> = p.doc["cars"].as_array().unwrap().iter().map(|c| c["instance_id"].clone()).collect();
    assert_eq!(ids, vec![json!(5), json!(6)]);
}

#[test]
fn a_new_game_keeps_settings_and_cloud_bookkeeping() {
    let store = MemStore::default();
    let mut p = Profile::default();
    p.load_or_new(&store);
    p.set_setting("volume", json!(0.3), 1.0);
    p.doc.insert("cloud_revision".into(), json!(4));
    p.grant_car("x", 1.0);
    p.reset_new_game(&store);
    assert_eq!(p.get_setting("volume"), Some(&json!(0.3)));
    assert_eq!(p.doc["cloud_revision"], 4);
    assert!(p.doc["cars"].as_array().unwrap().is_empty());
}

#[test]
fn a_save_from_an_older_version_starts_a_fresh_profile() {
    let store = MemStore::default();
    store.set(KEY, &json!({"schema_version": SCHEMA_VERSION - 1, "next_instance_id": 9}).to_string()).unwrap();
    assert_eq!(load_or_new(&store, KEY, None)["next_instance_id"], 1);
}
