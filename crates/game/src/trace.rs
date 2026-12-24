//! Scripted steps that change the game at a set tick, and the audio and save rows for comparing two runs.

use serde_json::{json, Map, Value};

pub const WALL_CLOCK_KEYS: [&str; 2] = ["created_utc", "updated_utc"];

pub fn audio_row(tick: i64, music: Value, buses: &[(&str, Option<f64>)]) -> Value {
    let buses: Map<String, Value> = buses.iter().map(|(n, v)| (n.to_string(), v.map_or(Value::Null, Value::from))).collect();
    json!({"tick": tick, "music": music, "buses": buses})
}

pub fn final_save(profile: &Value) -> Value {
    let mut out = profile.clone();
    if let Some(m) = out.as_object_mut() {
        for k in WALL_CLOCK_KEYS {
            m.remove(k);
        }
    }
    out
}

pub trait ActHost {
    fn set_rally(&mut self, name: &str);
    fn set_money(&mut self, amount: i64);
    fn wreck(&mut self, hp: f64);
}

pub fn act(host: &mut dyn ActHost, step: &Value) -> Result<(), String> {
    let args = step.get("args").unwrap_or(&Value::Null);
    let int = |k: &str| args.get(k).and_then(Value::as_f64).map(|v| v as i64).ok_or_else(|| format!("step needs args.{k}"));
    match step.get("do").and_then(Value::as_str).unwrap_or("") {
        "set_rally" => host.set_rally(args.get("name").and_then(Value::as_str).unwrap_or("")),
        "money" => host.set_money(int("amount")?),
        "wreck" => host.wreck(args.get("hp").and_then(Value::as_f64).ok_or("step needs args.hp")?),
        other => return Err(format!("GameTrace: unknown scripted action '{other}'")),
    }
    Ok(())
}
