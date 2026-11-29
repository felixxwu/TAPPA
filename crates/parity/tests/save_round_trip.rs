//! The save round trip against Godot's `save_manager.gd` (`tools/parity/profile.gd` -> build/parity/profile.jsonl): each fixture loaded and saved back must match what Godot wrote.

use game::profile::Profile;
use game::save::{MemStore, Store};
use serde_json::Value;

fn normalise(v: &Value) -> Value {
    match v {
        Value::Number(n) => Value::from(n.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.iter().map(normalise).collect()),
        Value::Object(m) => Value::Object(m.iter().filter(|(k, _)| *k != "updated_utc").map(|(k, v)| (k.clone(), normalise(v))).collect()),
        other => other.clone(),
    }
}

#[test]
fn fixtures_load_and_save_like_godot() {
    let Some(path) = parity::reference("profile.jsonl") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.lines().count() >= 3);
    for line in text.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        let name = row["fixture"].as_str().unwrap();
        let store = MemStore::default();
        store.set("profile.json", row["input"].as_str().unwrap()).unwrap();
        let mut p = Profile::default();
        p.load_or_new(&store);
        p.save_now(&store);
        let ours: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
        let theirs: Value = serde_json::from_str(row["output"].as_str().unwrap()).unwrap();
        assert_eq!(normalise(&ours), normalise(&theirs), "{name}");
    }
}
