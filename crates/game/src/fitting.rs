//! Parts and the engine on the car being driven: works out its config the way `Car.apply_owned` does and pushes it into the running physics car.

use crate::convergence::{self, Axis};
use crate::world_systems::loot;
use crate::Game;
use config::{CarSetup, Catalogue, Config, Value as C};
use engine_sim::drivetrain::{engine_config_from_json, DriveMode, DrivetrainConfig};
use engine_sim::engine::Engine;
use serde_json::{json, Value};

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

/// Every part the shops can sell car `car_id`: the catalogue less a drivetrain kit for its own layout.
pub fn parts_for(cat: &Catalogue, car_id: &str) -> Vec<Value> {
    let mut out: Vec<Value> = rows(cat, "boosts").iter().filter_map(|b| b.get("id").and_then(C::as_str)).map(|id| json!({"kind": "part", "id": id, "level": 0})).collect();
    out.extend(rows(cat, "kits").iter().filter_map(|k| k.get("mode").and_then(C::as_i64)).filter(|m| *m != stock_mode(cat, car_id)).map(|m| json!({"kind": "part", "id": format!("drivetrain:{m}")})));
    out.extend(rows(cat, "tires").iter().filter_map(|t| t.get("id").and_then(C::as_str)).map(|id| json!({"kind": "part", "id": format!("tire:{id}")})));
    out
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

/// Whether card `id` makes the car faster: a boost with an `axis` (power, burst, mass, grip, brake), not a utility card or kit.
pub fn is_pace_card(cat: &Catalogue, id: &str) -> bool {
    boost(cat, id).and_then(|b| b.get("axis")).and_then(C::as_str).and_then(Axis::parse).is_some()
}

/// A performance card's axis, the boost gain it sizes and the share of the gap it closes; `None` for a card with no axis.
fn axis_card(cat: &Catalogue, base: &Config, part: &Value) -> Option<(Axis, String, f64)> {
    let b = boost(cat, id_of(part))?;
    let axis = Axis::parse(b.get("axis").and_then(C::as_str)?)?;
    let gain = b.get("scaled_subfields").and_then(C::as_list).and_then(|l| l.first()).and_then(C::as_str).unwrap_or("").to_string();
    // Each copy taken closes the gap again; the skill-tree level (the level less the extra copies) makes each closing bigger.
    // A part with no `copies` (free roam) counts each level as a copy.
    let level = part.get("level").and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
    let copies = part.get("copies").and_then(Value::as_f64).unwrap_or(level + 1.0).max(1.0);
    let skill = (level - (copies - 1.0)).max(0.0);
    let share = (base.f64("run_card_close") * (1.0 + skill * base.f64("boost_level_magnitude_step"))).min(base.f64("run_close_max"));
    Some((axis, gain, convergence::repeated(share, copies as u32)))
}

/// The gap-closing half of fielding: the car's own development (`owned.develop`, stages cleared this run), then each
/// performance card in fitting order, all against the car's class ceiling (`convergence`). The steps are sized on the car
/// without its drivetrain kit's weight (`kit_kg`), so a conversion costs its full weight rather than buying back power and
/// brakes through a bigger gap.
#[allow(clippy::too_many_arguments)]
fn converge(cat: &Catalogue, authored: &Config, base: &Config, index: usize, owned: &Value, own: &[(String, f64)], cards: &[(Axis, String, f64)], kit_kg: f64, cfg: &mut Config) {
    let stages = owned.get("develop").and_then(Value::as_u64).unwrap_or(0) as u32;
    if cards.is_empty() && stages == 0 {
        return;
    }
    let ceil = convergence::ceiling(cat, authored, convergence::class_of(&cat.cars[index]), base.f64("run_ceiling_over_best"));
    // The boosts the cards size go back to what the engine came with, so the car's figure before them is its own.
    for (_, gain, _) in cards.iter().filter(|c| !c.1.is_empty()) {
        if let Some((_, v)) = own.iter().find(|(k, _)| k == gain) {
            put(cfg, gain, *v);
        }
    }
    put(cfg, "mass", cfg.f64("mass") - kit_kg);
    convergence::develop(cfg, &ceil, base.f64("run_develop_share"), stages);
    let min_mass = cfg.f64("mass") * base.f64("run_light_min_mass_frac");
    for (axis, gain, share) in cards {
        convergence::apply_card(cfg, *axis, gain, &ceil, *share, min_mass);
    }
    put(cfg, "mass", cfg.f64("mass") + kit_kg);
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
    let mut kit_kg = 0.0;
    let mut effects: Vec<(String, Eff)> = vec![];
    // Each boost as the car came with it, before any part writes a stock-sized one.
    let own: Vec<(String, f64)> = ["turbo_boost_gain", "supercharger_boost_gain", "nitrous_boost_gain"].iter().map(|k| (k.to_string(), cfg.f64(k))).collect();
    let mut cards: Vec<(Axis, String, f64)> = vec![];
    for p in owned["parts"].as_array().into_iter().flatten().filter(|p| loot::is_on(p) && !loot::is_engine(p)) {
        let id = id_of(p);
        if let Some(m) = kit_mode(id) {
            mode = Some(m);
            kit_kg = kit_mass(cat, m) - kit_mass(cat, stock_mode);
            added += kit_kg;
        } else if let Some(t) = tire(cat, id) {
            added += num(t.get("mass_kg"));
            effects.extend(tire_effect(cat, base, id));
        } else {
            added += boost(cat, id).map(|b| num(b.get("mass_kg"))).unwrap_or(0.0);
            effects.extend(magnitude(cat, base, p));
            cards.extend(axis_card(cat, base, p));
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
    converge(cat, authored, base, index, owned, &own, &cards, kit_kg, &mut cfg);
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

/// Fields the driven car: keeps the saved record if it is this car's, else starts it bare; then applies it.
pub fn start(game: &mut Game) {
    let id = car_id(game);
    if game.profile.owned["model_id"].as_str() != Some(id.as_str()) {
        game.profile.owned = json!({"model_id": id, "tuning": {}, "parts": []});
    }
    apply(game);
}

/// Makes `id` the driven car, stock.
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

/// A part taken for the driven car joins it switched on, as `_got_part`.
pub fn got_part(game: &mut Game, id: &str) {
    let Some(mut item) = parts_for(&game.catalogue, &car_id(game)).into_iter().find(|p| id_of(p) == id) else { return };
    item["on"] = json!(false);
    let Some(parts) = game.profile.owned["parts"].as_array_mut() else { return };
    parts.push(item);
    let last = parts.len() - 1;
    toggle(game, last);
}

/// `owned` with part `id` switched on at `level` as its `copies`th copy, in place of any it had; a tyre or drive kit switches off the others of its kind.
pub fn with_part(owned: &Value, id: &str, level: f64, copies: i64) -> Value {
    let kind = |p: &str| p.split_once(':').map(|(k, _)| k.to_string());
    let mut out = without_part(owned, id);
    if let Some(parts) = out["parts"].as_array_mut() {
        if let Some(k) = kind(id) {
            for p in parts.iter_mut().filter(|p| kind(id_of(p)).as_deref() == Some(k.as_str())) {
                p["on"] = json!(false);
            }
        }
        parts.push(json!({"kind": "part", "id": id, "level": level, "copies": copies, "on": true}));
    }
    out
}

/// `owned` without part `id`.
pub fn without_part(owned: &Value, id: &str) -> Value {
    let mut out = owned.clone();
    if let Some(parts) = out["parts"].as_array_mut() {
        parts.retain(|p| id_of(p) != id);
    } else {
        out["parts"] = json!([]);
    }
    out
}

const W_PER_HP: f64 = 745.7;
/// Speed the aero line quotes downforce at (100 km/h), and g to turn newtons into kilograms.
const AERO_QUOTE_MPS: f64 = 27.78;
const G: f64 = 9.81;
/// The least a mass change is mentioned beside another change (a part's own weight).
const MASS_NOTE_KG: f64 = 5.0;

/// One short line for what changes between the car fielded as `before` and as `after`: "+50 hp", "-100 kg", "+12% grip".
/// Empty when they field the same (or either car isn't in the catalogue).
pub fn change_line(cat: &Catalogue, authored: &Config, base: &Config, before: &Value, after: &Value) -> String {
    let (Some(a), Some(b)) = (field(cat, authored, base, before), field(cat, authored, base, after)) else { return String::new() };
    let (x, y) = (&a.cfg, &b.cfg);
    let pct = |from: f64, to: f64| if from > 0.0 { ((to / from - 1.0) * 100.0).round() as i64 } else { 0 };
    let on = |c: &Config, k: &str| matches!(c.get(k), Some(C::Bool(true)));
    let mut out: Vec<String> = Vec::new();
    let hp = ((convergence::power_w(y) - convergence::power_w(x)) / W_PER_HP).round() as i64;
    if hp != 0 {
        out.push(format!("{} hp", ui::number::signed(hp)));
    }
    if on(y, "supercharger_enabled") && !on(x, "supercharger_enabled") {
        out.push("no lag".into());
    }
    let burst = |c: &Config| if c.f64("nitrous_tank_seconds") > 0.0 { convergence::power_w(c) * c.f64("nitrous_boost_gain") / W_PER_HP } else { 0.0 };
    let nos = (burst(y) - burst(x)).round() as i64;
    if nos != 0 {
        out.push(format!("{} hp for {:.0} s", ui::number::signed(nos), y.f64("nitrous_tank_seconds")));
    }
    let df = |c: &Config| (c.f64("downforce_front") + c.f64("downforce_rear")) * AERO_QUOTE_MPS * AERO_QUOTE_MPS / G;
    let aero = (df(y) - df(x)).round() as i64;
    if aero != 0 {
        out.push(format!("{} kg downforce at 100 km/h", ui::number::signed(aero)));
    }
    for (k, what) in [("wheel_friction_slip_front", "grip"), ("tire_tarmac_grip_mult", "on tarmac"), ("tire_snow_grip_mult", "on snow")] {
        let p = pct(x.f64(k), y.f64(k));
        if p != 0 {
            out.push(format!("{p:+}% {what}"));
        }
    }
    let brakes = pct(x.f64("brake_torque"), y.f64("brake_torque"));
    if brakes != 0 {
        out.push(format!("{brakes:+}% braking"));
    }
    if on(y, "abs_enabled") && !on(x, "abs_enabled") {
        out.push("ABS".into());
    }
    let shift = x.f64("shift_time") - y.f64("shift_time");
    if shift.abs() >= 0.005 {
        out.push(format!("gear changes {:.2} s {}", shift.abs(), if shift > 0.0 { "faster" } else { "slower" }));
    }
    let (cx, cy) = (x.f64("cooling_failure_hp_fraction"), y.f64("cooling_failure_hp_fraction"));
    if (cx - cy).abs() >= 0.005 {
        out.push(format!("cooling fails at {:.0}% HP, not {:.0}%", cy * 100.0, cx * 100.0));
    }
    let tough = pct(a.max_hp, b.max_hp);
    if tough != 0 {
        out.push(format!("{tough:+}% toughness"));
    }
    if a.drive_mode != b.drive_mode {
        out.push(format!("{} drive", drive_text(b.drive_mode)));
    }
    let kg = (y.f64("mass") - x.f64("mass")).round();
    if kg.abs() >= MASS_NOTE_KG || (out.is_empty() && kg != 0.0) {
        out.push(format!("{} kg", ui::number::signed(kg as i64)));
    }
    let line = out.join(", ");
    let mut c = line.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
