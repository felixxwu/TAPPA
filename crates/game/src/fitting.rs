//! Parts and the engine on the car being driven: works out its config from its record (`model_id` and levelled `parts`) and pushes it into the running physics car.

use crate::profile::Profile;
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
    if part_type(id) == SWAP { cat.parts.get(SWAP) } else { Catalogue::by_id(rows(cat, "boosts"), id) }
}

fn text<'a>(row: Option<&'a C>, key: &str) -> Option<&'a str> {
    row.and_then(|r| r.get(key)).and_then(C::as_str)
}

fn kit_mass(cat: &Catalogue, mode: i64) -> f64 {
    rows(cat, "kits").iter().find(|k| k.get("mode").and_then(C::as_i64) == Some(mode)).and_then(|k| k.get("mass_kg")).and_then(C::as_f64).unwrap_or(0.0)
}

pub fn kit_mode(id: &str) -> Option<i64> {
    id.strip_prefix("drivetrain:")?.parse().ok().filter(|m| matches!(m, 0..=2))
}

fn car_spec<'a>(cat: &'a Catalogue, id: &str) -> Option<&'a C> {
    Catalogue::by_id(&cat.cars, id)
}

pub fn stock_mode(cat: &Catalogue, id: &str) -> i64 {
    car_spec(cat, id).and_then(|s| s.get("drive_mode")).and_then(C::as_i64).unwrap_or(0)
}

fn id_of(v: &Value) -> &str {
    v.get("id").and_then(Value::as_str).unwrap_or("")
}

pub fn is_system(cat: &Catalogue, id: &str) -> bool {
    text(boost(cat, id), "system").is_some()
}

fn boost_ids(cat: &Catalogue, system: bool) -> impl Iterator<Item = String> + '_ {
    rows(cat, "boosts").iter().filter_map(|b| b.get("id").and_then(C::as_str)).filter(move |id| is_system(cat, id) == system).map(String::from)
}

pub fn follows<'a>(cat: &'a Catalogue, id: &str) -> Option<&'a str> {
    text(boost(cat, id), "follows")
}

pub fn max_level(cat: &Catalogue, id: &str, usual: i64) -> i64 {
    if kit_mode(id).is_some() {
        return 2;
    }
    boost(cat, id).and_then(|b| b.get("max")).and_then(C::as_i64).unwrap_or(usual)
}

pub const SWAP: &str = "swap";

pub fn swap_part(donor: &str) -> String {
    format!("{SWAP}:{donor}")
}

fn donor_in(id: &str) -> Option<&str> {
    id.strip_prefix(SWAP)?.strip_prefix(':')
}

pub fn swap_donor(owned: &Value) -> Option<&str> {
    owned["parts"].as_array()?.iter().find_map(|p| donor_in(id_of(p)))
}

pub fn engine_of<'a>(cat: &'a Catalogue, car: &str) -> Option<&'a C> {
    Catalogue::by_id(&cat.engines, text(car_spec(cat, car), "engine")?)
}

pub fn engine_text(cat: &Catalogue, car: &str) -> String {
    let row = engine_of(cat, car);
    format!("{}, {} Nm", text(row, "name").unwrap_or_default(), ui::number::grouped(num(row.and_then(|r| r.get("peak_torque"))).round() as i64))
}

pub const AWD_KIT: &str = "drivetrain:1";

pub fn systems(cat: &Catalogue) -> Vec<String> {
    boost_ids(cat, true).filter(|id| part_of(cat, id).is_none()).collect()
}

pub fn part_of<'a>(cat: &'a Catalogue, id: &str) -> Option<&'a str> {
    text(boost(cat, id), "part_of")
}

pub fn ticket_systems(cat: &Catalogue, car_id: &str) -> Vec<String> {
    let split = |id: &str| rows(cat, "boosts").iter().any(|b| text(Some(b), "part_of") == Some(id));
    let awd = kit_mode(AWD_KIT) == Some(stock_mode(cat, car_id));
    boost_ids(cat, true).filter(|id| !split(id)).chain((!awd).then(|| AWD_KIT.to_string())).collect()
}

pub fn ticket_number(cat: &Catalogue, id: &str, key: &str) -> Option<i64> {
    let row = match kit_mode(id) {
        Some(mode) => rows(cat, "kits").iter().find(|k| k.get("mode").and_then(C::as_i64) == Some(mode)),
        None => boost(cat, id),
    };
    row?.get(key)?.as_i64()
}

pub fn shop_parts(cat: &Catalogue, car_id: &str) -> Vec<String> {
    let kits = rows(cat, "kits").iter().filter_map(|k| k.get("mode").and_then(C::as_i64)).filter(|m| *m != stock_mode(cat, car_id));
    boost_ids(cat, false).filter(|id| !off_sale(cat, id)).chain(kits.map(|m| format!("drivetrain:{m}"))).collect()
}

pub fn off_sale(cat: &Catalogue, id: &str) -> bool {
    boost(cat, id).and_then(|b| b.get("sold")).and_then(C::as_bool) == Some(false)
}

pub fn shop_items(cat: &Catalogue, car_id: &str) -> Vec<String> {
    systems(cat).into_iter().filter(|id| !off_sale(cat, id)).chain(shop_parts(cat, car_id)).chain(cat.parts.get(SWAP).map(|_| SWAP.to_string())).collect()
}

pub fn part_type(id: &str) -> &str {
    if kit_mode(id).is_some() {
        "drivetrain"
    } else if donor_in(id).is_some() {
        SWAP
    } else {
        id
    }
}

pub fn price_pi(cat: &Catalogue, id: &str) -> Option<f64> {
    boost(cat, id)?.get("price_pi")?.as_f64()
}

const CATEGORIES: [(&str, &str); 4] = [("Engine", "engine_swap"), ("Transmission", "gearbox"), ("Handling", "tire"), ("Body", "shield")];
const NO_CATEGORY: (&str, &str) = ("Other", "generic");

pub struct Group {
    pub name: String,
    pub icon: String,
    pub parts: Vec<String>,
}

fn category<'a>(cat: &'a Catalogue, id: &str) -> &'a str {
    let named = if kit_mode(id).is_some() { cat.parts.get("kit_category") } else { boost(cat, id).and_then(|b| b.get("category")) };
    named.and_then(C::as_str).filter(|n| CATEGORIES.iter().any(|c| c.0 == *n)).unwrap_or(NO_CATEGORY.0)
}

pub fn groups(cat: &Catalogue, ids: &[String]) -> Vec<Group> {
    CATEGORIES
        .iter()
        .chain([&NO_CATEGORY])
        .map(|(name, icon)| Group { name: name.to_string(), icon: icon.to_string(), parts: ids.iter().filter(|id| category(cat, id) == *name).cloned().collect() })
        .filter(|g| !g.parts.is_empty())
        .collect()
}

pub fn part_label(cat: &Catalogue, id: &str) -> (String, String) {
    if let Some(mode) = kit_mode(id) {
        return (format!("{} conversion", drive_text(mode)), "Changes driven wheels.".into());
    }
    let row = boost(cat, id);
    (text(row, "label").unwrap_or(id).to_string(), text(row, "blurb").unwrap_or_default().to_string())
}

pub fn shop_label(cat: &Catalogue, id: &str) -> (String, String) {
    let (label, blurb) = part_label(cat, id);
    if let Some(name) = donor_in(id).and_then(|car| text(engine_of(cat, car), "name")) {
        return (name.into(), blurb);
    }
    let row = boost(cat, id);
    (text(row, "shop_label").map_or(label, String::from), text(row, "shop_blurb").map_or(blurb, String::from))
}

pub fn mid_sentence(label: &str) -> String {
    label.split(' ').map(|word| if word == word.to_uppercase() { word.to_string() } else { word.to_lowercase() }).collect::<Vec<_>>().join(" ")
}

pub fn drawback(cat: &Catalogue, id: &str) -> String {
    text(boost(cat, id), "drawback").unwrap_or_default().to_string()
}

pub fn part_icon(cat: &Catalogue, id: &str) -> String {
    if let Some(mode) = kit_mode(id) {
        return format!("drive_{}", drive_text(mode).to_lowercase());
    }
    text(boost(cat, id), "icon").unwrap_or(id).to_string()
}

pub struct Fielded {
    pub cfg: Config,
    pub setup: CarSetup,
    pub max_hp: f64,
    pub drive_mode: i64,
    pub engine: String,
    pub invulnerable: bool,
}

fn num(v: Option<&C>) -> f64 {
    v.and_then(C::as_f64).unwrap_or(0.0)
}

fn put(cfg: &mut Config, f: &str, x: f64) {
    let _ = cfg.set_num(f, x);
}

fn scale(cfg: &mut Config, f: &str, k: f64) {
    put(cfg, f, cfg.f64(f) * k);
}

fn tighten(cfg: &mut Config, f: &str, lock: f64, share: f64) {
    let stock = cfg.f64(f);
    put(cfg, f, mix(stock, stock.max(lock), share));
}

fn pairs<'a>(row: &'a C, table: &str) -> Vec<(&'a str, &'a str)> {
    match row.get(table) {
        Some(C::Map(m)) => m.iter().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?))).collect(),
        _ => vec![],
    }
}

pub fn makes_downforce(cfg: &Config) -> bool {
    cfg.f64("downforce_front") + cfg.f64("downforce_rear") > 0.0
}

fn add_downforce(cfg: &mut Config, v: f64) {
    put(cfg, "downforce_front", cfg.f64("downforce_front") + v);
    put(cfg, "downforce_rear", cfg.f64("downforce_rear") + v);
}

fn mix(from: f64, to: f64, share: f64) -> f64 {
    from * (1.0 - share) + to * share
}

fn nitrous_heat(base: &Config, steps: f64) -> f64 {
    let heats: Vec<f64> = base.get("run_nitrous_heat_c_per_s").and_then(C::as_list).into_iter().flatten().filter_map(C::as_f64).collect();
    let last = heats.len().checked_sub(1).expect("run_nitrous_heat_c_per_s has a number per pick");
    let at = (steps - 1.0).clamp(0.0, last as f64);
    mix(heats[at as usize], heats[(at as usize + 1).min(last)], at.fract())
}

fn apply_part(cfg: &mut Config, base: &Config, row: &C, steps: f64) {
    let steps = steps.max(0.0);
    if let Some(system) = text(Some(row), "system") {
        let step = steps * text(Some(row), "step").map_or(0.0, |s| base.f64(s));
        match system {
            "weight" => scale(cfg, "mass", 1.0 - step),
            "drag" => scale(cfg, "drag_coefficient", drag_left(base, row, steps)),
            "downforce" => add_downforce(cfg, step),
            "gearbox" if steps > 0.0 => {
                let share = steps.min(1.0);
                let quick = text(Some(row), "step").map_or(0.0, |s| base.f64(s));
                let shift_s = cfg.f64("shift_time");
                put(cfg, "shift_time", mix(shift_s, shift_s.min(quick), share));
                close_ratios(cfg, base.f64("run_gearbox_first_share"), base.f64("run_gearbox_step_shrink"), share);
                put(cfg, "engine_gear_whine_gain", mix(cfg.f64("engine_gear_whine_gain"), base.f64("run_boost_gear_whine_gain"), share));
            }
            "nitrous" if steps > 0.0 => {
                put(cfg, "nitrous_boost_gain", base.f64("run_nitrous_gain") * steps.min(1.0));
                put(cfg, "nitrous_heat_c_per_s", nitrous_heat(base, steps));
            }
            "brake" if steps > 0.0 => {
                put(cfg, "brake_grip_mult", 1.0 + steps * base.f64("run_brake_grip_step"));
            }
            _ => {}
        }
        let k = 1.0 + step;
        let fields: &[&str] = match system {
            "power" => &["peak_torque"],
            "grip" => &["wheel_friction_slip_front", "wheel_friction_slip_rear"],
            "brake" => &["brake_torque"],
            _ => &[],
        };
        for f in fields {
            scale(cfg, f, k);
        }
        return;
    }
    let had = text(Some(row), "enable").is_some_and(|e| matches!(cfg.get(e), Some(C::Bool(true))));
    let k = 1.0 + steps * base.f64("run_part_level_step");
    for (field, key) in pairs(row, "levelled") {
        let v = base.f64(key) * k;
        match field {
            "mass_saved" => scale(cfg, "mass", 1.0 - v),
            "downforce" => add_downforce(cfg, v),
            "turbo_boost_gain" | "supercharger_boost_gain" if had => put(cfg, field, (1.0 + cfg.f64(field)) * (1.0 + v) - 1.0),
            "nitrous_boost_gain" => put(cfg, field, cfg.f64(field) + v),
            _ => put(cfg, field, v),
        }
    }
    if !had {
        for (field, key) in pairs(row, "set") {
            put(cfg, field, base.f64(key));
        }
        if let Some(e) = text(Some(row), "enable") {
            let _ = cfg.set(e, C::Bool(true));
        }
    }
    for (field, key) in pairs(row, "mult") {
        scale(cfg, field, base.f64(key));
    }
}

fn within_reach(key: &str, v: f64) -> f64 {
    let reach = tune_reach(key).unwrap_or(0.0);
    v.clamp(-reach, reach)
}

fn car_default_axis(spec: Option<&C>, key: &str) -> f64 {
    within_reach(key, spec.and_then(|s| s.get("tuning")).and_then(|t| t.get(key)).and_then(C::as_f64).unwrap_or(0.0))
}

fn tune_axis(spec: Option<&C>, owned: &Value, key: &str) -> f64 {
    owned["tuning"].get(key).and_then(Value::as_f64).map_or_else(|| car_default_axis(spec, key), |v| within_reach(key, v))
}

pub fn gearbox_upgraded(owned: &Value) -> bool {
    diff_share(owned) > 0.0
}

fn diff_share(owned: &Value) -> f64 {
    if steps_on(owned, "gearbox") > 0.0 { 1.0 } else { steps_on(owned, "diff").min(1.0) }
}

pub const TUNE_AXES: [(&str, f64); 4] = [("grip_balance", 0.2), ("brake_bias", 1.0), ("aero_balance", 1.0), ("torque_split", 0.3)];

pub fn tune_reach(key: &str) -> Option<f64> {
    TUNE_AXES.iter().find(|(k, _)| *k == key).map(|(_, reach)| *reach)
}

pub fn tuning_of(cat: &Catalogue, owned: &Value) -> [f32; 4] {
    let spec = owned["model_id"].as_str().and_then(|id| car_spec(cat, id));
    TUNE_AXES.map(|(k, _)| tune_axis(spec, owned, k) as f32)
}

pub fn tuning_default_of(cat: &Catalogue, owned: &Value) -> [f32; 4] {
    let spec = owned["model_id"].as_str().and_then(|id| car_spec(cat, id));
    TUNE_AXES.map(|(k, _)| car_default_axis(spec, k) as f32)
}

pub const TUNING_KEY: &str = "car_tuning";

fn all_kept_tuning(profile: &Profile) -> Value {
    profile.get_setting(TUNING_KEY).cloned().filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn slider_values(owned: &Value) -> Value {
    TUNE_AXES.iter().filter_map(|(k, _)| Some((k.to_string(), owned["tuning"].get(k)?.clone()))).collect::<serde_json::Map<_, _>>().into()
}

fn keep_tuning(game: &mut Game) {
    let owned = &game.profile.owned;
    let Some(id) = owned["model_id"].as_str() else { return };
    let mut all = all_kept_tuning(&game.profile);
    all[id] = slider_values(owned);
    game.profile.set_setting(TUNING_KEY, all, 0.0);
}

pub fn keep_tuning_of_old_records(profile: &mut Profile, records: &[Value]) {
    let before = all_kept_tuning(profile);
    let mut all = before.clone();
    for owned in records {
        let (Some(id), tuning) = (owned["model_id"].as_str(), slider_values(owned)) else { continue };
        if all[id].is_null() && tuning != json!({}) {
            all[id] = tuning;
        }
    }
    if all != before {
        profile.fill_setting(TUNING_KEY, all, 0.0);
    }
}

pub fn drive(game: &mut Game, mut owned: Value) {
    let kept = owned["model_id"].as_str().and_then(|id| game.profile.get_setting(TUNING_KEY)?.get(id));
    if let Some(tuning) = kept.filter(|t| t.is_object()) {
        owned["tuning"] = tuning.clone();
    }
    game.profile.owned = owned;
    apply(game);
}

pub fn set_tuning(game: &mut Game, key: &str, v: f64) {
    if tune_reach(key).is_none() || !game.profile.owned["model_id"].is_string() {
        return;
    }
    if !game.profile.owned["tuning"].is_object() {
        game.profile.owned["tuning"] = json!({});
    }
    game.profile.owned["tuning"][key] = json!(within_reach(key, v));
    keep_tuning(game);
    refit_while_driving(game);
}

fn refit_while_driving(game: &mut Game) {
    let (damage, engine) = (game.car.damage.clone(), game.car.drivetrain.engine.clone());
    apply(game);
    game.car.damage = damage;
    game.car.drivetrain.engine = engine;
    game.run_retuned();
}

pub fn field(cat: &Catalogue, authored: &Config, base: &Config, owned: &Value) -> Option<Fielded> {
    let model = owned["model_id"].as_str()?;
    let index = cat.cars.iter().position(|c| c.get("id").and_then(C::as_str) == Some(model))?;
    let spec = &cat.cars[index];
    let mut cfg = base.clone();
    let mut setup = cat.apply_car(&mut cfg, authored, index);
    let engine_id = |car: &str| text(engine_of(cat, car), "id").map(String::from);
    let stock = engine_id(model).unwrap_or_default();
    let engine = swap_donor(owned).and_then(engine_id).unwrap_or_else(|| stock.clone());
    if engine != stock {
        if let Some(new) = Catalogue::by_id(&cat.engines, &engine) {
            cat.apply_engine(&mut cfg, authored, new);
            let m = |id: &str| Catalogue::by_id(&cat.engines, id).map(|e| num(e.get("mass"))).unwrap_or(0.0);
            let (mass, wf, pos) = (num(spec.get("mass")), spec.get("weight_front").and_then(C::as_f64).unwrap_or(0.5), config::engine_pos(spec));
            put(&mut cfg, "mass", loot::recompute_mass(mass, m(&stock), m(&engine)));
            put(&mut cfg, "weight_front", loot::recompute_weight_front(mass, wf, m(&stock), m(&engine), pos));
            cat.refit_mass_layout(&mut setup, &cfg, index);
        }
    }
    let stock_mode = stock_mode(cat, model);
    let mut mode = None;
    let mut added = 0.0;
    put(&mut cfg, "max_hp_mult", authored.f64("max_hp_mult"));
    let mut flat = cfg.clone();
    for p in owned["parts"].as_array().into_iter().flatten() {
        let id = id_of(p);
        if let Some(m) = kit_mode(id) {
            mode = Some(m);
            added += kit_mass(cat, m) - kit_mass(cat, stock_mode);
        } else if let Some(row) = boost(cat, id) {
            added += num(row.get("mass_kg"));
            let steps = match text(Some(row), "follows") {
                Some(system) => steps_on(owned, system),
                None => steps_of(p),
            };
            apply_part(&mut cfg, base, row, steps);
            if text(Some(row), "follows") == Some("engine") {
                apply_part(&mut flat, base, row, 0.0);
            }
        }
    }
    let engine_steps = steps_on(owned, "engine");
    if engine_steps > 0.0 {
        let k = 1.0 + engine_steps * text(boost(cat, "engine"), "step").map_or(0.0, |s| base.f64(s));
        let grown = boost_mult(&cfg) / boost_mult(&flat);
        scale(&mut cfg, "peak_torque", (1.0 / grown).max(1.0 / k));
    }
    let size = (cfg.f64("peak_torque") / base.f64("run_boost_supercharger_torque_ref")).min(1.0);
    scale(&mut cfg, "supercharger_parasitic_coef", size);
    let mass = cfg.f64("mass") + added;
    put(&mut cfg, "mass", mass);
    let max_hp = spec.get("max_hp").and_then(C::as_f64).unwrap_or(1000.0) * cfg.f64("max_hp_mult");
    let (g, b, a) = (tune_axis(Some(spec), owned, "grip_balance"), tune_axis(Some(spec), owned, "brake_bias"), tune_axis(Some(spec), owned, "aero_balance"));
    let (gs, aspan) = (cfg.f64("tuning_grip_authority"), cfg.f64("tuning_aero_authority"));
    let (bs, detune) = (cfg.f64("tuning_brake_authority"), owned["tuning"].get("engine_detune").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 1.0));
    for (f, k) in [("wheel_friction_slip_front", 1.0 + g * gs), ("wheel_friction_slip_rear", 1.0 - g * gs), ("downforce_front", 1.0 - a * aspan), ("downforce_rear", 1.0 + a * aspan), ("peak_torque", detune)] {
        let x = cfg.f64(f) * k;
        put(&mut cfg, f, x);
    }
    let x = (cfg.f64("brake_bias_front") + b * bs).clamp(0.0, 1.0);
    put(&mut cfg, "brake_bias_front", x);
    let drive_mode = mode.unwrap_or(stock_mode);
    let _ = cfg.set("drive_mode", C::Int(drive_mode));
    if drive_mode == 1 && gearbox_upgraded(owned) {
        let split = (cfg.f64("diff_center_split_front") + tune_axis(Some(spec), owned, "torque_split")).clamp(0.0, 1.0);
        put(&mut cfg, "diff_center_split_front", split);
    }
    let lock = diff_share(owned);
    if lock > 0.0 {
        let (axle, centre) = match drive_mode {
            1 => ("diff_lock_awd", "diff_lock_awd_centre"),
            2 => ("diff_lock_fwd", ""),
            _ => ("diff_lock_rwd", ""),
        };
        tighten(&mut cfg, "diff_lock_axle", base.f64(axle), lock);
        if !centre.is_empty() {
            tighten(&mut cfg, "diff_lock_center", base.f64(centre), lock);
        }
    }
    gear_for_top_speed(&mut cfg, streamlined(cat, base, owned));
    let invulnerable = rows(cat, "boosts").iter().filter(|b| text(Some(b), "system") == Some("hp")).filter_map(|b| b.get("id").and_then(C::as_str)).any(|id| steps_on(owned, id) > 0.0);
    Some(Fielded { cfg, setup, max_hp, drive_mode, engine, invulnerable })
}

pub fn crank_nm(cfg: &Config, rpm: f64) -> f64 {
    use engine_sim::engine::{supercharger_boost_fraction, supercharger_parasitic, torque_fraction};
    let on = |k: &str| matches!(cfg.get(k), Some(C::Bool(true)));
    let mut torque = cfg.f64("peak_torque") * cfg.f64("global_torque_scale") * torque_fraction(rpm, cfg.f64("peak_torque_rpm"), cfg.f64("redline_rpm"));
    let mut friction = cfg.f64("engine_friction_base") + cfg.f64("engine_friction_slope") * rpm / 1000.0;
    if on("turbo_enabled") {
        torque *= 1.0 + cfg.f64("turbo_boost_gain");
        friction += cfg.f64("turbo_parasitic_friction");
    }
    if on("supercharger_enabled") {
        torque *= 1.0 + supercharger_boost_fraction(rpm, cfg.f64("supercharger_rpm_ref")) * cfg.f64("supercharger_boost_gain");
        friction += supercharger_parasitic(rpm, cfg.f64("supercharger_parasitic_coef"));
    }
    torque - friction
}

pub fn top_speed_mps(cfg: &Config) -> f64 {
    let rpm = cfg.f64("redline_rpm") * 0.999;
    let power = crank_nm(cfg, rpm).max(0.0) * rpm * RPM_TO_RAD_S;
    let (drag, roll) = (cfg.f64("drag_coefficient"), cfg.f64("rolling_resistance") * cfg.f64("mass") * G);
    let (mut lo, mut hi) = (1.0, 200.0);
    for _ in 0..40 {
        let v: f64 = (lo + hi) / 2.0;
        if drag * v * v * v + roll * v < power { lo = v } else { hi = v }
    }
    lo
}

pub fn limiter_mps(cfg: &Config) -> f64 {
    let Some(top_gear) = cfg.get("gear_ratios").and_then(C::as_list).and_then(|g| g.last()).and_then(C::as_f64) else { return f64::INFINITY };
    cfg.f64("redline_rpm") * RPM_TO_RAD_S / (top_gear * cfg.f64("final_drive")) * cfg.f64("wheel_radius")
}

fn gear_for_top_speed(cfg: &mut Config, drag_mult: f64) {
    let Some(top_gear) = cfg.get("gear_ratios").and_then(C::as_list).and_then(|g| g.last()).and_then(C::as_f64) else { return };
    let mut geared = cfg.clone();
    put(&mut geared, "drag_coefficient", cfg.f64("drag_coefficient") / drag_mult.max(0.05));
    let wheel_rad_s = top_speed_mps(&geared) * cfg.f64("gearing_headroom") / cfg.f64("wheel_radius");
    put(cfg, "final_drive", cfg.f64("redline_rpm") * RPM_TO_RAD_S / (top_gear * wheel_rad_s));
}

fn streamlined(cat: &Catalogue, base: &Config, owned: &Value) -> f64 {
    rows(cat, "boosts")
        .iter()
        .filter(|b| text(Some(b), "system") == Some("drag"))
        .map(|b| drag_left(base, b, b.get("id").and_then(C::as_str).map_or(0.0, |id| steps_on(owned, id))))
        .product()
}

fn drag_left(base: &Config, row: &C, steps: f64) -> f64 {
    (1.0 - text(Some(row), "step").map_or(0.0, |s| base.f64(s))).powf(steps)
}

fn close_ratios(cfg: &mut Config, first_share: f64, shrink: f64, share: f64) {
    let g: Vec<f64> = cfg.get("gear_ratios").and_then(C::as_list).into_iter().flatten().filter_map(C::as_f64).collect();
    let (Some(&first), Some(&top)) = (g.first(), g.last()) else { return };
    let first_share = first_share.min(top / first);
    let gaps: Vec<f64> = (0..g.len()).map(|i| shrink.powi(i as i32)).collect();
    let total: f64 = gaps.iter().sum();
    let own = |i: usize| {
        let at = i as f64 * (g.len() - 1) as f64 / g.len() as f64;
        let next = (at as usize + 1).min(g.len() - 1);
        g[at as usize].powf(1.0 - at.fract()) * g[next].powf(at.fract())
    };
    let closed = |i: usize| top * first_share.powf(-gaps[i..].iter().sum::<f64>() / total);
    let spaced = (0..=gaps.len()).map(|i| C::Float(own(i).powf(1.0 - share) * closed(i).powf(share))).collect();
    let _ = cfg.set("gear_ratios", C::List(spaced));
}

fn push(game: &mut Game, f: &Fielded) {
    let j = f.cfg.to_json();
    game.fitted = f.cfg.clone();
    if game.body_layout.as_ref().is_some_and(|(id, w)| *id == f.setup.id && *w != f.setup.config.f64("weight_front")) {
        game.swap_car(&f.setup);
        game.car.damage.carry_hp(f.max_hp);
        return;
    }
    let weather = f.setup.to_json()["weather_grip"].clone();
    let car = &mut game.car;
    let live = &car.drivetrain.cfg;
    let mut cfg = DrivetrainConfig::from_json(&j, &weather);
    (cfg.weather, cfg.global_grip_mult, cfg.deep_snow_depth_m) = (live.weather.clone(), live.global_grip_mult, live.deep_snow_depth_m);
    car.drivetrain.cfg = cfg;
    let old = std::mem::replace(&mut car.drivetrain.engine, Engine::new(engine_config_from_json(&j)));
    let e = &mut car.drivetrain.engine;
    (e.omega, e.gear) = (old.omega, old.gear.clamp(-1, e.config.gear_ratios.len() as i32));
    car.drivetrain.drive_mode = DriveMode::from_index(f.drive_mode);
    car.tuning = physics::car::Tuning::from_json(&j);
    car.dcfg = physics::car::damage_config_from_json(&j);
    car.set_mass(&mut game.world, f.cfg.f64("mass") as f32);
    let toe = car.damage.wheel_toe;
    car.damage.field(f.max_hp, f.max_hp, &toe);
    car.damage.invulnerable = f.invulnerable;
    car.damage.carry_hp(f.max_hp);
}

pub fn car_id(game: &Game) -> String {
    game.config.get("level_car_id").and_then(C::as_str).unwrap_or("").to_string()
}

pub fn model_key(id: &str, aero: bool, drive_kit: Option<i64>) -> String {
    let aero = if aero { "+aero" } else { "" };
    format!("{id}{aero}{}", drive_kit.map_or(String::new(), |mode| format!("+drive{mode}")))
}

pub fn car_in_model_key(model: &str) -> &str {
    model.split('+').next().unwrap_or(model)
}

pub fn drawn_car(game: &Game) -> String {
    let owned = &game.profile.owned;
    let kit = owned["parts"].as_array().into_iter().flatten().filter_map(|p| kit_mode(id_of(p))).last();
    model_key(&car_id(game), level_on(owned, "aero").is_some() || steps_on(owned, "downforce") > 0.0, kit)
}

pub fn apply(game: &mut Game) -> bool {
    let Some(f) = field(&game.catalogue, &game.authored, &game.config, &game.profile.owned) else { return false };
    push(game, &f);
    true
}

pub fn record(id: &str, parts: &[(String, i64)]) -> Value {
    let parts: Vec<Value> = parts.iter().map(|(p, level)| json!({"id": p, "level": level})).collect();
    json!({"model_id": id, "tuning": {}, "parts": parts})
}

pub fn start(game: &mut Game) {
    let id = car_id(game);
    if game.profile.owned["model_id"].as_str() != Some(id.as_str()) {
        game.profile.owned = record(&id, &[]);
    }
    apply(game);
}

pub fn switch_to(game: &mut Game, id: &str) {
    let _ = game.config.set("level_car_id", C::Str(id.into()));
    drive(game, record(id, &[]));
    game.respawn_mend();
}

pub fn with_part(owned: &Value, id: &str, level: i64) -> Value {
    with_level(owned, id, json!(level))
}

pub fn with_steps(owned: &Value, id: &str, steps: f64) -> Value {
    let whole = steps.round();
    let level = if (steps - whole).abs() < 1e-9 { json!(1 + whole as i64) } else { json!(1.0 + steps) };
    with_level(owned, id, level)
}

fn with_level(owned: &Value, id: &str, level: Value) -> Value {
    let mut out = owned.clone();
    let mut parts = out["parts"].as_array().cloned().unwrap_or_default();
    parts.retain(|p| part_type(id_of(p)) != part_type(id));
    parts.push(json!({"id": id, "level": level}));
    out["parts"] = Value::Array(parts);
    out
}

pub fn without_part(owned: &Value, id: &str) -> Value {
    let mut out = owned.clone();
    let mut parts = out["parts"].as_array().cloned().unwrap_or_default();
    parts.retain(|p| id_of(p) != id);
    out["parts"] = Value::Array(parts);
    out
}

pub fn level_on(owned: &Value, id: &str) -> Option<i64> {
    let p = owned["parts"].as_array()?.iter().find(|p| id_of(p) == id)?;
    Some(p["level"].as_f64().unwrap_or(1.0) as i64)
}

fn steps_of(part: &Value) -> f64 {
    (part["level"].as_f64().unwrap_or(1.0) - 1.0).max(0.0)
}

pub fn steps_on(owned: &Value, id: &str) -> f64 {
    owned["parts"].as_array().into_iter().flatten().find(|p| id_of(p) == id).map_or(0.0, steps_of)
}

const RPM_TO_RAD_S: f64 = std::f64::consts::TAU / 60.0;

pub fn power_w(cfg: &Config) -> f64 {
    let share = engine_sim::engine::peak_power_share(cfg.f64("peak_torque_rpm"), cfg.f64("redline_rpm"));
    cfg.f64("peak_torque") * cfg.f64("redline_rpm") * RPM_TO_RAD_S * share * boost_mult(cfg)
}

fn boost_mult(cfg: &Config) -> f64 {
    let on = |k: &str| matches!(cfg.get(k), Some(C::Bool(true)));
    let turbo = if on("turbo_enabled") { 1.0 + cfg.f64("turbo_boost_gain") } else { 1.0 };
    let sc = if on("supercharger_enabled") { 1.0 + cfg.f64("supercharger_boost_gain") } else { 1.0 };
    turbo * sc
}

pub const W_PER_HP: f64 = 745.7;
const AERO_QUOTE_MPS: f64 = 27.78;
const G: f64 = 9.81;
const MASS_NOTE_KG: f64 = 5.0;

pub fn change_line(cat: &Catalogue, authored: &Config, base: &Config, before: &Value, after: &Value) -> String {
    let (Some(a), Some(b)) = (field(cat, authored, base, before), field(cat, authored, base, after)) else { return String::new() };
    let (x, y) = (&a.cfg, &b.cfg);
    let pct = |from: f64, to: f64| if from > 0.0 { ((to / from - 1.0) * 100.0).round() as i64 } else { 0 };
    let on = |c: &Config, k: &str| matches!(c.get(k), Some(C::Bool(true)));
    let mut out: Vec<String> = Vec::new();
    let hp = ((power_w(y) - power_w(x)) / W_PER_HP).round() as i64;
    if hp != 0 {
        out.push(format!("{} hp", ui::number::signed(hp)));
    }
    if on(y, "supercharger_enabled") && !on(x, "supercharger_enabled") {
        out.push("no lag".into());
    }
    let fitted = |c: &Config| c.f64("nitrous_boost_gain") > 0.0;
    let burst = |c: &Config| power_w(c) * c.f64("nitrous_boost_gain") / W_PER_HP;
    let nos = (burst(y) - burst(x)).round() as i64;
    if nos != 0 {
        out.push(format!("{} hp{}", ui::number::signed(nos), if fitted(x) && fitted(y) { " on nitrous" } else { "" }));
    }
    match (fitted(x), fitted(y), y.f64("nitrous_heat_c_per_s") - x.f64("nitrous_heat_c_per_s")) {
        (false, true, _) => out.push("heats the engine".into()),
        (true, true, d) if d < 0.0 => out.push("less nitrous heat".into()),
        (true, true, d) if d > 0.0 => out.push("more nitrous heat".into()),
        _ => {}
    }
    let df = |c: &Config| (c.f64("downforce_front") + c.f64("downforce_rear")) * AERO_QUOTE_MPS * AERO_QUOTE_MPS / G;
    let aero = (df(y) - df(x)).round() as i64;
    if aero != 0 {
        out.push(format!("{} kg downforce at 100 km/h", ui::number::signed(aero)));
    }
    let grip = pct(x.f64("wheel_friction_slip_front"), y.f64("wheel_friction_slip_front"));
    if grip != 0 {
        out.push(format!("{grip:+}% grip"));
    }
    let brakes = pct(x.f64("brake_torque"), y.f64("brake_torque"));
    if brakes != 0 {
        out.push(format!("{brakes:+}% braking"));
    }
    let tough = pct(a.max_hp, b.max_hp);
    if tough != 0 {
        out.push(format!("{tough:+}% durability"));
    }
    if b.invulnerable && !a.invulnerable {
        out.push("no damage".into());
    }
    let (was, now) = (x.f64("shift_time"), y.f64("shift_time"));
    if now < was {
        out.push(if now <= base.f64("run_gearbox_shift_s") { "near-instant shifts" } else { "quicker shifts" }.into());
    } else if now > was {
        out.push("slower shifts".into());
    }
    if y.f64("diff_lock_axle") > x.f64("diff_lock_axle") {
        out.push(if x.f64("diff_lock_axle") > 0.0 { "tighter limited-slip diff" } else { "limited-slip diff" }.into());
    }
    let drag = pct(x.f64("drag_coefficient"), y.f64("drag_coefficient"));
    if drag != 0 {
        out.push(format!("{drag:+}% drag"));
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
