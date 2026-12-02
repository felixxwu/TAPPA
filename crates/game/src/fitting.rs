//! Parts, tuning and the engine swap on the car being driven: works out its config the way `Car.apply_owned` does and pushes it into the running physics car.

use crate::pages::store::bought_parts;
use crate::world_systems::loot;
use crate::Game;
use config::{CarSetup, Catalogue, Config, Value as C};
use engine_sim::drivetrain::{engine_config_from_json, DriveMode, DrivetrainConfig};
use engine_sim::engine::Engine;
use serde_json::{json, Value};

const TORQUE_POWER_FALLOFF: f64 = 0.78;
const KW_KG_TO_HP: f64 = 1.341_02;

pub fn drive_text(mode: i64) -> &'static str {
    match mode {
        0 => "RWD",
        1 => "AWD",
        2 => "FWD",
        _ => "?",
    }
}

fn rows<'a>(cat: &'a Catalogue, key: &str) -> &'a [C] {
    cat.parts.get(key).and_then(C::as_list).unwrap_or(&[])
}

fn boost<'a>(cat: &'a Catalogue, id: &str) -> Option<&'a C> {
    Catalogue::by_id(rows(cat, "boosts"), id)
}

fn tire<'a>(cat: &'a Catalogue, id: &str) -> Option<&'a C> {
    Catalogue::by_id(rows(cat, "tires"), id.strip_prefix("tire:")?)
}

fn kit_mass(cat: &Catalogue, mode: i64) -> f64 {
    rows(cat, "kits").iter().find(|k| k.get("mode").and_then(C::as_i64) == Some(mode)).and_then(|k| k.get("mass_kg")).and_then(C::as_f64).unwrap_or(0.0)
}

fn kit_mode(id: &str) -> Option<i64> {
    id.strip_prefix("drivetrain:")?.parse().ok()
}

fn car_spec<'a>(cat: &'a Catalogue, id: &str) -> Option<&'a C> {
    Catalogue::by_id(&cat.cars, id)
}

fn has_abs(cat: &Catalogue, id: &str) -> bool {
    car_spec(cat, id).and_then(|s| s.get("abs")).and_then(C::as_bool).unwrap_or(true)
}

pub fn stock_mode(cat: &Catalogue, id: &str) -> i64 {
    car_spec(cat, id).and_then(|s| s.get("drive_mode")).and_then(C::as_i64).unwrap_or(0)
}

pub fn boost_slot(cat: &Catalogue, id: &str) -> String {
    boost(cat, id).and_then(|b| b.get("slot")).and_then(C::as_str).unwrap_or("").to_string()
}

fn id_of(v: &Value) -> &str {
    v.get("id").and_then(Value::as_str).unwrap_or("")
}

pub fn part_label(cat: &Catalogue, id: &str) -> (String, String) {
    if let Some(mode) = kit_mode(id) {
        return (format!("{} kit", drive_text(mode)), "Changes driven wheels.".into());
    }
    let text = |r: Option<&C>, key: &str| r.and_then(|r| r.get(key)).and_then(C::as_str).map(String::from);
    let row = tire(cat, id).or_else(|| boost(cat, id));
    (text(row, "label").unwrap_or_else(|| id.to_string()), text(row, "blurb").unwrap_or_default())
}

pub fn part_icon(cat: &Catalogue, id: &str) -> String {
    if kit_mode(id).is_some() {
        return "drivetrain".into();
    }
    if id.starts_with("tire:") {
        return "tire".into();
    }
    boost(cat, id).and_then(|b| b.get("icon")).and_then(C::as_str).filter(|i| !i.is_empty()).unwrap_or(id).to_string()
}

/// Every part the shops can sell car `car_id`: the catalogue less a drivetrain kit for its own layout and ABS for a car born with it.
pub fn parts_for(cat: &Catalogue, car_id: &str) -> Vec<Value> {
    let mut out: Vec<Value> = rows(cat, "boosts").iter().filter_map(|b| b.get("id").and_then(C::as_str)).filter(|id| !(*id == "abs" && has_abs(cat, car_id))).map(|id| json!({"kind": "part", "id": id, "level": 0})).collect();
    out.extend(rows(cat, "kits").iter().filter_map(|k| k.get("mode").and_then(C::as_i64)).filter(|m| *m != stock_mode(cat, car_id)).map(|m| json!({"kind": "part", "id": format!("drivetrain:{m}")})));
    out.extend(rows(cat, "tires").iter().filter_map(|t| t.get("id").and_then(C::as_str)).map(|id| json!({"kind": "part", "id": format!("tire:{id}")})));
    out
}

/// Why `part` can't be unlocked for `owned` ("Already RWD"), or "" when it can.
pub fn block_reason(cat: &Catalogue, owned: &Value, part: &Value) -> String {
    let car = owned["model_id"].as_str().unwrap_or("");
    let id = id_of(part);
    if let Some(mode) = kit_mode(id).filter(|m| *m == stock_mode(cat, car)) {
        return format!("Already {}", drive_text(mode));
    }
    if id == "abs" && has_abs(cat, car) {
        return "Already fitted".into();
    }
    if owned["parts"].as_array().into_iter().flatten().any(|p| id_of(p) == id) {
        return "Already unlocked".into();
    }
    String::new()
}

/// Car `id` as it is fielded when swapped to: every part bought for it, the last one bought in a slot left on.
pub fn swapped_in(cat: &Catalogue, bought: &[String], id: &str) -> Value {
    let slot = |p: &str| boost_slot(cat, p);
    let mut parts: Vec<Value> = parts_for(cat, id).into_iter().map(|mut p| {
        p["on"] = json!(false);
        p
    }).collect();
    for b in bought {
        if let Some(i) = parts.iter().position(|p| id_of(p) == b).filter(|&i| !loot::is_on(&parts[i])) {
            parts = loot::toggled(&parts, i, &slot);
        }
    }
    parts.retain(|p| bought.iter().any(|b| b == id_of(p)));
    json!({"model_id": id, "tuning": {}, "parts": parts})
}

pub struct Fielded {
    pub cfg: Config,
    pub setup: CarSetup,
    pub max_hp: f64,
    pub drive_mode: i64,
    pub engine: String,
}

enum Eff {
    Num(f64),
    Fields(Vec<(String, f64)>),
}

fn num(v: Option<&C>) -> f64 {
    v.and_then(C::as_f64).unwrap_or(0.0)
}

fn magnitude(cat: &Catalogue, base: &Config, part: &Value) -> Vec<(String, Eff)> {
    let Some(b) = boost(cat, id_of(part)) else { return vec![] };
    let level = part.get("level").and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
    let dir = b.get("level_direction").and_then(C::as_f64).unwrap_or(1.0);
    let scale = (1.0 + dir * level * base.f64("boost_level_magnitude_step")).max(0.1);
    let scaled: Vec<&str> = b.get("scaled_subfields").and_then(C::as_list).into_iter().flatten().filter_map(C::as_str).collect();
    let C::Map(fields) = b.get("effect_fields").cloned().unwrap_or(C::Map(vec![])) else { return vec![] };
    fields
        .into_iter()
        .map(|(key, spec)| match spec {
            C::Map(sub) => (key, Eff::Fields(sub.iter().map(|(t, f)| (t.clone(), base.f64(f.as_str().unwrap_or("")) * if scaled.contains(&t.as_str()) { scale } else { 1.0 })).collect())),
            f => (key, Eff::Num(base.f64(f.as_str().unwrap_or("")) * scale)),
        })
        .collect()
}

fn tire_effect(cat: &Catalogue, base: &Config, id: &str) -> Vec<(String, Eff)> {
    let Some(C::Map(fields)) = tire(cat, id).and_then(|t| t.get("effect_fields")).cloned() else { return vec![] };
    fields.into_iter().map(|(k, f)| (k, Eff::Num(base.f64(f.as_str().unwrap_or(""))))).collect()
}

fn put(cfg: &mut Config, f: &str, x: f64) {
    let _ = cfg.set_num(f, x);
}

fn apply_effect(cfg: &mut Config, key: &str, val: &Eff) {
    let write = |cfg: &mut Config, enable: Option<&str>| {
        if let Some(e) = enable {
            let _ = cfg.set(e, C::Bool(true));
        }
        if let Eff::Fields(fs) = val {
            for (f, x) in fs {
                put(cfg, f, *x);
            }
        }
    };
    let Eff::Num(x) = *val else {
        match key {
            "install_turbo" => write(cfg, Some("turbo_enabled")),
            "install_supercharger" => write(cfg, Some("supercharger_enabled")),
            "install_abs" => write(cfg, Some("abs_enabled")),
            _ => write(cfg, None),
        }
        return;
    };
    let mult = |cfg: &mut Config, f: &str| put(cfg, f, cfg.f64(f) * x);
    let add = |cfg: &mut Config, f: &str| put(cfg, f, cfg.f64(f) + x);
    match key {
        "mass_mult" => mult(cfg, "mass"),
        "mass_add" => add(cfg, "mass"),
        "tire_grip_mult" => {
            mult(cfg, "wheel_friction_slip_front");
            mult(cfg, "wheel_friction_slip_rear");
        }
        "tire_snow_grip_mult" => mult(cfg, "tire_snow_grip_mult"),
        "tire_tarmac_grip_mult" => mult(cfg, "tire_tarmac_grip_mult"),
        "shift_time_set" => put(cfg, "shift_time", x),
        "downforce_front" => add(cfg, "downforce_front"),
        "downforce_rear" => add(cfg, "downforce_rear"),
        "brake_torque_set" => put(cfg, "brake_torque", x),
        "cooling_failure_mult" => mult(cfg, "cooling_failure_hp_fraction"),
        "max_hp_mult" => mult(cfg, "max_hp_mult"),
        _ => {}
    }
}

fn tune_axis(owned: &Value, key: &str) -> f64 {
    owned["tuning"].get(key).and_then(Value::as_f64).unwrap_or(0.0).clamp(-1.0, 1.0)
}

/// `Car.apply_owned`'s config half: the car's baseline, its engine swap, its switched-on parts, then its tuning. `base` is the config untouched by any earlier fielding.
pub fn field(cat: &Catalogue, authored: &Config, base: &Config, owned: &Value) -> Option<Fielded> {
    let model = owned["model_id"].as_str()?;
    let index = cat.cars.iter().position(|c| c.get("id").and_then(C::as_str) == Some(model))?;
    let spec = &cat.cars[index];
    let mut cfg = base.clone();
    let setup = cat.apply_car(&mut cfg, authored, index);
    let engine_of = |id: &str| car_spec(cat, id).and_then(|s| s.get("engine")).and_then(C::as_str).map(String::from);
    let stock = engine_of(model).unwrap_or_default();
    let engine = owned.get("engine_from").and_then(Value::as_str).and_then(engine_of).unwrap_or_else(|| stock.clone());
    if engine != stock {
        if let Some(new) = Catalogue::by_id(&cat.engines, &engine) {
            cat.apply_engine(&mut cfg, authored, new);
            let m = |id: &str| Catalogue::by_id(&cat.engines, id).map(|e| num(e.get("mass"))).unwrap_or(0.0);
            let (mass, wf, pos) = (num(spec.get("mass")), spec.get("weight_front").and_then(C::as_f64).unwrap_or(0.5), spec.get("engine_pos").and_then(C::as_f64).unwrap_or_else(|| spec.get("weight_front").and_then(C::as_f64).unwrap_or(0.5)));
            put(&mut cfg, "mass", loot::recompute_mass(mass, m(&stock), m(&engine)));
            put(&mut cfg, "weight_front", loot::recompute_weight_front(mass, wf, m(&stock), m(&engine), pos));
        }
    }
    let stock_mode = stock_mode(cat, model);
    let mut mode = None;
    let mut added = 0.0;
    let mut effects: Vec<(String, Eff)> = vec![];
    for p in owned["parts"].as_array().into_iter().flatten().filter(|p| loot::is_on(p) && !loot::is_engine(p)) {
        let id = id_of(p);
        if let Some(m) = kit_mode(id) {
            mode = Some(m);
            added += kit_mass(cat, m) - kit_mass(cat, stock_mode);
        } else if let Some(t) = tire(cat, id) {
            added += num(t.get("mass_kg"));
            effects.extend(tire_effect(cat, base, id));
        } else {
            added += boost(cat, id).map(|b| num(b.get("mass_kg"))).unwrap_or(0.0);
            effects.extend(magnitude(cat, base, p));
        }
    }
    for f in ["cooling_failure_hp_fraction", "max_hp_mult"] {
        put(&mut cfg, f, authored.f64(f));
    }
    if added != 0.0 {
        apply_effect(&mut cfg, "mass_add", &Eff::Num(added));
    }
    for (k, v) in &effects {
        apply_effect(&mut cfg, k, v);
    }
    let max_hp = spec.get("max_hp").and_then(C::as_f64).unwrap_or(1000.0) * cfg.f64("max_hp_mult");
    let (g, b, a) = (tune_axis(owned, "grip_balance"), tune_axis(owned, "brake_bias"), tune_axis(owned, "aero_balance"));
    let (gs, aspan) = (cfg.f64("tuning_grip_authority"), cfg.f64("tuning_aero_authority"));
    let (bs, detune) = (cfg.f64("tuning_brake_authority"), owned["tuning"].get("engine_detune").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 1.0));
    for (f, k) in [("wheel_friction_slip_front", 1.0 + g * gs), ("wheel_friction_slip_rear", 1.0 - g * gs), ("downforce_front", 1.0 - a * aspan), ("downforce_rear", 1.0 + a * aspan), ("peak_torque", detune)] {
        let x = cfg.f64(f) * k;
        put(&mut cfg, f, x);
    }
    let x = cfg.f64("brake_bias") + b * bs;
    put(&mut cfg, "brake_bias", x);
    let drive_mode = mode.unwrap_or(stock_mode);
    let _ = cfg.set("drive_mode", C::Int(drive_mode));
    Some(Fielded { cfg, setup, max_hp, drive_mode, engine })
}

fn push(game: &mut Game, f: &Fielded) {
    let j = f.cfg.to_json();
    game.fitted = f.cfg.clone();
    let weather = f.setup.to_json()["weather_grip"].clone();
    let car = &mut game.car;
    let live = &car.drivetrain.cfg;
    let mut cfg = DrivetrainConfig::from_json(&j, &weather);
    (cfg.weather, cfg.global_grip_mult, cfg.deep_snow_depth_m) = (live.weather.clone(), live.global_grip_mult, live.deep_snow_depth_m);
    car.drivetrain.cfg = cfg;
    let old = std::mem::replace(&mut car.drivetrain.engine, Engine::new(engine_config_from_json(&j)));
    let e = &mut car.drivetrain.engine;
    (e.omega, e.gear) = (old.omega, old.gear.min(e.config.gear_ratios.len() as i32).max(1));
    car.drivetrain.drive_mode = DriveMode::from_index(f.drive_mode);
    car.tuning = physics::car::Tuning::from_json(&j);
    car.dcfg = physics::car::damage_config_from_json(&j);
    car.vehicle.mass = f.cfg.f64("mass") as f32;
    let toe = car.damage.wheel_toe;
    car.damage.field(f.max_hp, f.max_hp, &toe);
}

pub fn car_id(game: &Game) -> String {
    game.config.get("level_car_id").and_then(C::as_str).unwrap_or("").to_string()
}

/// Works the owned car's config out afresh and puts it on the driven car; false when the car isn't in the catalogue.
pub fn apply(game: &mut Game) -> bool {
    let Some(f) = field(&game.catalogue, &game.authored, &game.config, &game.profile.owned) else { return false };
    push(game, &f);
    true
}

/// Fields the driven car: keeps the saved record if it is this car's, else starts from every part bought for it; then applies it.
pub fn start(game: &mut Game) {
    let id = car_id(game);
    let bought = bought_parts(&game.profile, &id);
    let mut owned = if game.profile.owned["model_id"].as_str() == Some(id.as_str()) { game.profile.owned.clone() } else { swapped_in(&game.catalogue, &bought, &id) };
    if let Some(p) = owned["parts"].as_array_mut() {
        p.retain(|p| bought.iter().any(|b| b == id_of(p)));
    }
    game.profile.owned = owned;
    apply(game);
}

/// Makes `id` the driven car, with every part bought for it on; not while cargo is aboard the present one.
pub fn drive(game: &mut Game, id: &str) {
    if game.cargo_aboard() {
        return;
    }
    switch_to(game, id);
}

/// `drive` whatever is aboard.
pub fn switch_to(game: &mut Game, id: &str) {
    let _ = game.config.set("level_car_id", C::Str(id.into()));
    game.profile.owned = Value::Null;
    start(game);
    game.car.damage.engine_temp = 0.0;
}

pub fn toggle(game: &mut Game, index: usize) {
    let slot = |p: &str| boost_slot(&game.catalogue, p);
    let Some(parts) = game.profile.owned["parts"].as_array().filter(|p| index < p.len()) else { return };
    game.profile.owned["parts"] = Value::Array(loot::toggled(parts, index, &slot));
    apply(game);
}

pub fn stock_tires(game: &mut Game) {
    let Some(parts) = game.profile.owned["parts"].as_array() else { return };
    game.profile.owned["parts"] = Value::Array(loot::on_stock_tires(parts));
    apply(game);
}

pub fn tune(game: &mut Game, axes: [f32; 3]) {
    for (k, v) in ["grip_balance", "brake_bias", "aero_balance"].iter().zip(axes) {
        game.profile.owned["tuning"][*k] = json!(v);
    }
    apply(game);
}

/// Runs the engine of owned car `from` in the driven car (its own engine when `from` is the driven car).
pub fn fit_engine(game: &mut Game, from: &str) {
    let own = game.profile.owned["model_id"].as_str() == Some(from);
    let owned = &mut game.profile.owned;
    if own {
        owned.as_object_mut().map(|o| o.remove("engine_from"));
    } else {
        owned["engine_from"] = json!(from);
    }
    apply(game);
}

/// A car's weight, power, driven wheels and health with its parts on, as `LootRules.fitted_stats`.
pub fn stats(game: &Game, owned: &Value) -> Option<(f64, f64, i64, f64)> {
    let f = field(&game.catalogue, &game.authored, &game.config, owned)?;
    let e = Catalogue::by_id(&game.catalogue.engines, &f.engine)?;
    let hp = num(e.get("peak_torque")) * num(e.get("redline_rpm")) * std::f64::consts::TAU / 60.0 / 1000.0 * TORQUE_POWER_FALLOFF * KW_KG_TO_HP;
    let boost = (if f.cfg.bool("turbo_enabled") { 1.0 + f.cfg.f64("turbo_boost_gain") } else { 1.0 }) * (if f.cfg.bool("supercharger_enabled") && f.cfg.f64("supercharger_boost_gain") > 0.0 { 1.0 + f.cfg.f64("supercharger_boost_gain") } else { 1.0 });
    Some((f.cfg.f64("mass"), hp * boost, f.drive_mode, f.max_hp))
}

/// The Parts page's header: the car, then its weight, power, driven wheels and health.
pub fn header(game: &Game) -> String {
    let owned = &game.profile.owned;
    let id = owned["model_id"].as_str().unwrap_or("");
    let name = car_spec(&game.catalogue, id).and_then(|s| s.get("name")).and_then(C::as_str).unwrap_or(id);
    match stats(game, owned) {
        Some((mass, hp, mode, max_hp)) => format!("{name} · {} kg · {} hp · {} · {} health", mass.round() as i64, hp.round() as i64, drive_text(mode), max_hp.round() as i64),
        None => name.to_string(),
    }
}

/// A part just bought for the driven car joins it switched on, as `_got_part`.
pub fn got_part(game: &mut Game, id: &str) {
    let Some(mut item) = parts_for(&game.catalogue, &car_id(game)).into_iter().find(|p| id_of(p) == id) else { return };
    item["on"] = json!(false);
    let Some(parts) = game.profile.owned["parts"].as_array_mut() else { return };
    parts.push(item);
    let last = parts.len() - 1;
    toggle(game, last);
}

pub fn part_rows(game: &Game) -> Vec<crate::pages::rest_stop::PartRow> {
    use crate::pages::rest_stop::{PartKind, PartRow};
    game.profile.owned["parts"].as_array().into_iter().flatten().map(|p| {
        let kind = if loot::is_tire(p) { PartKind::Tire } else if loot::is_drivetrain(p) { PartKind::Drivetrain } else { PartKind::Upgrade };
        let (title, desc) = part_label(&game.catalogue, id_of(p));
        PartRow { kind, title, desc, on: loot::is_on(p) }
    }).collect()
}

pub fn engine_rows(game: &Game) -> Vec<crate::pages::rest_stop::EngineRow> {
    let cat = &game.catalogue;
    let fitted = game.profile.owned["engine_from"].as_str().or(game.profile.owned["model_id"].as_str()).unwrap_or("");
    let text = |id: &str, key: &str| car_spec(cat, id).and_then(|s| s.get(key)).and_then(C::as_str).map(String::from);
    game.profile.cars.iter().filter_map(|c| c.as_str()).filter_map(|id| {
        let engine = Catalogue::by_id(&cat.engines, &text(id, "engine")?)?.get("name")?.as_str()?.to_string();
        Some(crate::pages::rest_stop::EngineRow { id: id.into(), car_name: text(id, "name").unwrap_or_else(|| id.into()), engine_name: engine, fitted: id == fitted })
    }).collect()
}

/// The Garage page's cars: every owned car in the catalogue with the parts it would be driven with, the driven one marked.
pub fn garage_cars(game: &Game) -> Vec<crate::pages::garage::CarRow> {
    let driven = car_id(game);
    game.profile.cars.iter().filter_map(|c| c.as_str()).filter_map(|id| {
        let name = car_spec(&game.catalogue, id)?.get("name").and_then(C::as_str).unwrap_or(id).to_string();
        let (mass, hp, mode, _) = stats(game, &if id == driven { game.profile.owned.clone() } else { swapped_in(&game.catalogue, &bought_parts(&game.profile, id), id) }).unwrap_or((0.0, 0.0, -1, 0.0));
        Some(crate::pages::garage::CarRow { key: format!("car:{id}"), id: id.into(), name, hp: hp as f32, mass: mass as f32, drive: drive_text(mode).into(), current: id == driven, locked: id != driven && game.cargo_aboard() })
    }).collect()
}

pub fn garage(game: &Game) -> crate::pages::rest_stop::RestStopModel {
    crate::pages::rest_stop::RestStopModel { header: header(game), parts: part_rows(game), engines: engine_rows(game) }
}
