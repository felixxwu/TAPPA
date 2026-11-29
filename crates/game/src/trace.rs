//! Port of `benchmark/game_trace.gd`: snapshot the game's state, turn two snapshots into events, same keys and order.

use crate::events::{same, GameEvent};
use crate::profile::Profile;
use serde_json::{json, Map, Value};

/// Keys stamped from the real clock, so they differ every run.
pub const WALL_CLOCK_KEYS: [&str; 2] = ["created_utc", "updated_utc"];

/// The car half of a snapshot (present when a car is being driven).
#[derive(Default)]
pub struct CarTrace {
    pub hp: f64,
    pub engine_temp: f64,
    pub wrecked: bool,
    pub bov: bool,
    pub nitrous: bool,
    pub emptied: bool,
    pub misfires: i64,
    pub limiter_cuts: i64,
}

/// The half of `GameTrace.read` that is not the profile. `discovery_hash` is the MD5 hex of the discovery grid, computed by the caller.
#[derive(Default)]
pub struct TraceState {
    pub delivery: Value,
    pub done: Vec<Value>,
    pub weather: String,
    pub weather_setting: String,
    pub discovered: i64,
    pub discovery_hash: String,
    pub rally: String,
    pub beeps: Vec<Value>,
    pub car: Option<CarTrace>,
}

/// Cells of the discovery grid that are not zero.
pub fn discovered_count(grid: &[u8]) -> i64 {
    grid.iter().filter(|&&c| c != 0).count() as i64
}

pub fn read(profile: &Profile, s: &TraceState) -> Value {
    let mut now = json!({
        "money": profile.money, "delivery": s.delivery, "done": s.done, "cars": profile.cars, "parts": profile.parts,
        "weather": s.weather, "weather_setting": s.weather_setting, "discovered": s.discovered,
        "discovery_hash": s.discovery_hash, "rally": s.rally, "beeps": s.beeps,
    });
    if let Some(c) = &s.car {
        let m = now.as_object_mut().unwrap();
        m.insert("hp".into(), c.hp.into());
        m.insert("engine_temp".into(), c.engine_temp.into());
        m.insert("wrecked".into(), c.wrecked.into());
        m.insert("engine_sfx".into(), json!({"bov": c.bov, "nitrous": c.nitrous, "emptied": c.emptied, "misfires": c.misfires, "limiter_cuts": c.limiter_cuts}));
    }
    now
}

fn added(before: Option<&Value>, after: Option<&Value>) -> Vec<Value> {
    let before = before.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let after = after.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    after.iter().filter(|x| !before.iter().any(|b| same(Some(b), Some(x)))).cloned().collect()
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// The events between snapshot `prev` and `now`, in a fixed order so two runs list them identically.
pub fn diff(prev: &Value, now: &Value, tick: i64) -> Vec<GameEvent> {
    let mut out = Vec::new();
    let mut add = |kind: &str, data: Value| out.push(GameEvent::new(tick, kind, data));
    let (g, p) = (|k: &str| now.get(k), |k: &str| prev.get(k));
    let null = Value::Null;
    let or_null = |v: Option<&Value>| v.unwrap_or(&null).clone();
    if !same(g("money"), p("money")) {
        add("money", json!({"from": or_null(p("money")), "to": or_null(g("money"))}));
    }
    let empty = Value::Object(Map::new());
    let d0 = p("delivery").unwrap_or(&empty);
    let d1 = g("delivery").unwrap_or(&empty);
    let d1_empty = d1.as_object().map_or(true, Map::is_empty);
    let d0_empty = d0.as_object().map_or(true, Map::is_empty);
    let id = |d: &Value| d.get("key").or_else(|| d.get("to")).cloned();
    if !same(id(d1).as_ref(), id(d0).as_ref()) && !d1_empty {
        let pick = |k: &str, default: Value| d1.get(k).cloned().unwrap_or(default);
        add("delivery_started", json!({"to": pick("to", json!("")), "key": pick("key", json!("")), "pay": pick("pay", json!(0))}));
    }
    if d1.get("cargo_hp").is_some() && (d0.get("cargo_hp").is_none() || !same(d1.get("key"), d0.get("key"))) {
        add("picked_up", json!({"key": d1.get("key").cloned().unwrap_or(json!(""))}));
    }
    let delivered = added(p("done"), g("done"));
    for key in &delivered {
        add("delivered", json!({"key": key}));
    }
    if d1_empty && !d0_empty && delivered.is_empty() {
        add("delivery_dropped", json!({"key": d0.get("key").cloned().unwrap_or(json!(""))}));
    }
    for id in added(p("cars"), g("cars")) {
        add("bought_car", json!({"id": id}));
    }
    let no_parts = Map::new();
    let p0 = p("parts").and_then(Value::as_object).unwrap_or(&no_parts);
    let p1 = g("parts").and_then(Value::as_object).unwrap_or(&no_parts);
    let mut car_ids: Vec<&String> = p1.keys().collect();
    car_ids.sort();
    for car in car_ids {
        for id in added(p0.get(car), p1.get(car)) {
            add("bought_part", json!({"car": car, "id": id}));
        }
    }
    if !same(g("weather"), p("weather")) || !same(g("weather_setting"), p("weather_setting")) {
        add("weather", json!({"shown": or_null(g("weather")), "setting": or_null(g("weather_setting"))}));
    }
    if !same(g("discovery_hash"), p("discovery_hash")) {
        add("discovered", json!({"count": or_null(g("discovered")), "hash": or_null(g("discovery_hash"))}));
    }
    if !same(g("rally"), p("rally")) {
        add("rally", json!({"name": or_null(g("rally"))}));
    }
    if !same(g("hp"), p("hp")) {
        add("hp", json!({"hp": or_null(g("hp"))}));
    }
    if !same(g("engine_temp"), p("engine_temp")) {
        add("engine_temp", json!({"c": or_null(g("engine_temp"))}));
    }
    if flag(now, "wrecked") && !flag(prev, "wrecked") {
        add("wrecked", json!({}));
    }
    for beep in g("beeps").and_then(Value::as_array).into_iter().flatten() {
        add("beep", beep.clone());
    }
    let s0 = p("engine_sfx").unwrap_or(&empty);
    let s1 = g("engine_sfx").unwrap_or(&empty);
    if flag(s1, "bov") || flag(s1, "nitrous") || flag(s1, "emptied") || !same(s1.get("misfires"), s0.get("misfires")) || !same(s1.get("limiter_cuts"), s0.get("limiter_cuts")) {
        add("engine_sfx", s1.clone());
    }
    out
}

/// The tick's audio row: the music director's state and every bus's volume (`None` for a bus not created yet).
pub fn audio_row(tick: i64, music: Value, buses: &[(&str, Option<f64>)]) -> Value {
    let buses: Map<String, Value> = buses.iter().map(|(n, v)| (n.to_string(), v.map_or(Value::Null, Value::from))).collect();
    json!({"tick": tick, "music": music, "buses": buses})
}

/// The save at the end of a run, minus the keys stamped from the real clock.
pub fn final_save(profile: &Value) -> Value {
    let mut out = profile.clone();
    if let Some(m) = out.as_object_mut() {
        for k in WALL_CLOCK_KEYS {
            m.remove(k);
        }
    }
    out
}

/// What a scripted step calls into; the game implements it with the same functions the matching menu buttons call.
pub trait ActHost {
    fn start_delivery(&mut self, teleport: usize, delivery: usize);
    fn buy_part(&mut self, shop: usize, item: usize);
    fn buy_car(&mut self, shop: usize, item: usize);
    fn set_rally(&mut self, name: &str);
    fn set_money(&mut self, amount: i64);
    fn wreck(&mut self, hp: f64);
}

/// Runs one scripted step `{tick, do, args}`; an unknown action is an error.
pub fn act(host: &mut dyn ActHost, step: &Value) -> Result<(), String> {
    let args = step.get("args").unwrap_or(&Value::Null);
    let int = |k: &str| args.get(k).and_then(Value::as_f64).map(|v| v as i64).ok_or_else(|| format!("step needs args.{k}"));
    match step.get("do").and_then(Value::as_str).unwrap_or("") {
        "start_delivery" => host.start_delivery(int("teleport")? as usize, int("delivery")? as usize),
        "buy_part" => host.buy_part(int("shop")? as usize, int("item")? as usize),
        "buy_car" => host.buy_car(int("shop")? as usize, int("item")? as usize),
        "set_rally" => host.set_rally(args.get("name").and_then(Value::as_str).unwrap_or("")),
        "money" => host.set_money(int("amount")?),
        "wreck" => host.wreck(args.get("hp").and_then(Value::as_f64).ok_or("step needs args.hp")?),
        other => return Err(format!("GameTrace: unknown scripted action '{other}'")),
    }
    Ok(())
}
