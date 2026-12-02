//! Parts, tuning and slots on the driven car, against a synthetic parts table so no authored entry or tuned value matters.

use game::cloud::codec::Config as CloudConfig;
use game::cloud::net::{Poller, Req, Transport};
use game::fitting;
use game::persist::Persist;
use game::save::MemStore;
use game::Game;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GodotWorld;
use physics::{car::Car, Shape};
use serde_json::{json, Value};
use std::rc::Rc;

struct Offline;

impl Transport for Offline {
    fn start(&self, _: Req) -> Poller {
        Box::new(|| Some(Err("offline".into())))
    }
}

fn game() -> Option<Game> {
    let template: Value = serde_json::from_slice(&std::fs::read(parity::reference("car_setup.json")?).unwrap()).unwrap();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GodotWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    let parts = json!({
        "boosts": [
            {"id": "t1", "label": "T1", "blurb": "b", "mass_kg": 0, "slot": "turbo", "icon": "", "level_direction": 1, "scaled_subfields": [], "effect_fields": {"install_turbo": {"turbo_boost_gain": "run_boost_turbo_boost_gain"}}},
            {"id": "t2", "label": "T2", "blurb": "b", "mass_kg": 0, "slot": "turbo", "icon": "", "level_direction": 1, "scaled_subfields": [], "effect_fields": {"install_turbo": {"turbo_boost_gain": "run_boost_big_turbo_boost_gain"}}},
            {"id": "lw", "label": "LW", "blurb": "b", "mass_kg": 0, "slot": "", "icon": "", "level_direction": -1, "scaled_subfields": [], "effect_fields": {"mass_mult": "run_boost_mass_mult"}},
            {"id": "abs", "label": "ABS", "blurb": "b", "mass_kg": 0, "slot": "", "icon": "", "level_direction": 1, "scaled_subfields": [], "effect_fields": {"install_abs": {}}}
        ],
        "tires": [],
        "kits": [{"mode": 0, "mass_kg": 0}, {"mode": 1, "mass_kg": 0}]
    });
    g.catalogue.parts = config::Value::from_json(&parts);
    let id = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let _ = g.config.set("level_car_id", config::Value::Str(id));
    Some(g)
}

fn own(g: &mut Game, bought: &[&str]) {
    let id = fitting::car_id(g);
    g.profile.cars.push(json!(id));
    g.profile.parts = json!({ id.clone(): bought });
    fitting::drive(g, &id);
}

fn on(g: &Game, id: &str) -> bool {
    g.profile.owned["parts"].as_array().unwrap().iter().any(|p| p["id"] == id && p["on"] == true)
}

fn index(g: &Game, id: &str) -> usize {
    g.profile.owned["parts"].as_array().unwrap().iter().position(|p| p["id"] == id).unwrap()
}

#[test]
fn a_toggled_part_survives_a_restart() {
    let (Some(mut a), Some(mut b)) = (game(), game()) else { return };
    let store = Rc::new(MemStore::default());
    let persist = || Persist::new(store.clone(), Rc::new(Offline), CloudConfig::new(false, "linux", false));
    let mut p = persist();
    p.start(&mut a, "");
    own(&mut a, &["lw", "t1"]);
    assert!(on(&a, "lw"));
    let i = index(&a, "lw");
    fitting::toggle(&mut a, i);
    p.frame(&mut a, 10.0);
    p.frame(&mut a, 12.0);

    let saved: Value = serde_json::from_str(&game::save::Store::get(&*store, "profile.json").unwrap()).unwrap();
    assert!(saved["settings"]["level_car"]["parts"].as_array().unwrap().iter().any(|p| p["id"] == "lw" && p["on"] == false));

    persist().start(&mut b, "");
    assert!(!on(&b, "lw") && on(&b, "t1"));
}

#[test]
fn a_second_turbo_turns_the_first_off() {
    let Some(mut g) = game() else { return };
    own(&mut g, &["t1", "t2"]);
    assert!(on(&g, "t2") && !on(&g, "t1"), "the last one bought in a slot is the one on");
    let i = index(&g, "t1");
    fitting::toggle(&mut g, i);
    assert!(on(&g, "t1") && !on(&g, "t2"));
}

#[test]
fn switching_parts_and_tuning_changes_the_driven_car() {
    let Some(mut g) = game() else { return };
    own(&mut g, &["lw", "t1"]);
    let mass_on = g.car.vehicle.mass;
    let i = index(&g, "lw");
    fitting::toggle(&mut g, i);
    let mass_off = g.car.vehicle.mass;
    assert!((mass_on - mass_off * g.authored.f64("run_boost_mass_mult") as f32).abs() < 1e-2 * mass_off.max(1.0));
    let t = index(&g, "t1");
    fitting::toggle(&mut g, t);
    let fielded = fitting::field(&g.catalogue, &g.authored, &g.config, &g.profile.owned).unwrap();
    assert!(!fielded.cfg.bool("turbo_enabled"));
    fitting::toggle(&mut g, t);
    let fielded = fitting::field(&g.catalogue, &g.authored, &g.config, &g.profile.owned).unwrap();
    assert!(fielded.cfg.bool("turbo_enabled"));

    let before = g.car.drivetrain.cfg.brake_bias;
    fitting::tune(&mut g, [0.0, 1.0, 0.0]);
    assert!(g.car.drivetrain.cfg.brake_bias > before);
    assert_eq!(g.profile.owned["tuning"]["brake_bias"], 1.0);
}

#[test]
fn a_part_the_car_already_has_is_blocked_with_a_reason() {
    let Some(mut g) = game() else { return };
    let spec = g.catalogue.cars[0].clone();
    let mode = spec.get("drive_mode").and_then(config::Value::as_i64).unwrap_or(0);
    let owned = json!({"model_id": fitting::car_id(&g), "parts": [{"id": "lw"}]});
    let kit = json!({"id": format!("drivetrain:{mode}")});
    assert!(fitting::block_reason(&g.catalogue, &owned, &kit).starts_with("Already "));
    assert_eq!(fitting::block_reason(&g.catalogue, &owned, &json!({"id": "lw"})), "Already unlocked");
    assert_eq!(fitting::block_reason(&g.catalogue, &owned, &json!({"id": "t1"})), "");

    let id = fitting::car_id(&g);
    let config::Value::Map(mut fields) = spec else { panic!() };
    fields.retain(|(k, _)| k != "abs");
    fields.push(("abs".into(), config::Value::Bool(true)));
    g.catalogue.cars[0] = config::Value::Map(fields);
    assert_eq!(fitting::block_reason(&g.catalogue, &json!({"model_id": id, "parts": []}), &json!({"id": "abs"})), "Already fitted");
    assert!(fitting::parts_for(&g.catalogue, &id).iter().all(|p| p["id"] != "abs"));
}

#[test]
fn swapping_the_car_keeps_it_in_place_and_replaces_the_body() {
    let Some(mut g) = game() else { return };
    let template: Value = serde_json::from_slice(&std::fs::read(parity::reference("car_setup.json").unwrap()).unwrap()).unwrap();
    let setup = config::CarSetup { id: fitting::car_id(&g), wheelbase: 2.5, engine_pos: 0.5, name: "x".into(), max_hp: None, drive_mode: 0, config: config::Config::defaults(), weather_grip: vec![], wheels: template["wheels"].clone(), body: template["body"].clone() };
    let (old_id, at) = (g.car.id, g.car.vehicle.transform.origin);
    g.swap_car(&setup);
    assert_ne!(g.car.id, old_id);
    assert!((g.car.vehicle.transform.origin - at).length() < 1e-3);
    assert!(g.car.vehicle.mass > 0.0);
}

#[test]
fn fitting_another_engine_gives_the_audio_its_voice() {
    let Some(mut g) = game() else { return };
    fitting::start(&mut g);
    assert!(fitting::apply(&mut g));
    let first = g.audio.engine.new_voice(&g.fitted).unwrap();
    let mix = first.engine_low_octave_mix + 0.25;
    for e in &mut g.catalogue.engines {
        let config::Value::Map(fields) = e else { panic!() };
        fields.retain(|(k, _)| k != "low_octave_mix");
        fields.push(("low_octave_mix".into(), config::Value::Float(mix)));
    }
    assert!(fitting::apply(&mut g));
    assert_eq!(g.audio.engine.new_voice(&g.fitted).map(|v| v.engine_low_octave_mix), Some(mix));
}

#[test]
fn no_part_can_be_bought_before_the_first_car() {
    use game::pages::store::{buy_in_game, Item, StoreRow};
    let Some(mut g) = game() else { return };
    g.profile.money = 1000;
    g.profile.cars.clear();
    let lw = StoreRow { item: Item::Part, id: "lw".into(), name: "LW".into(), sub: String::new(), price: 10, owned: false, driving: false, blocked: false };
    assert!(!buy_in_game(&mut g, &lw));
    assert_eq!(g.profile.money, 1000);
    g.profile.cars.push(json!(fitting::car_id(&g)));
    assert!(buy_in_game(&mut g, &lw));
}

#[test]
fn a_car_carrying_cargo_cannot_be_changed() {
    let Some(mut g) = game() else { return };
    own(&mut g, &[]);
    let first = fitting::car_id(&g);
    let other = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str)).find(|id| *id != first).unwrap().to_string();
    g.profile.cars.push(json!(other));
    g.trace_state.delivery = json!({"cargo_hp": 100.0});
    fitting::drive(&mut g, &other);
    assert_eq!(fitting::car_id(&g), first);
    assert!(fitting::garage_cars(&g).iter().all(|c| c.locked != c.current));
    g.trace_state.delivery = json!({});
    fitting::drive(&mut g, &other);
    assert_eq!(fitting::car_id(&g), other);
}

#[test]
fn garage_cards_show_each_car_with_its_bought_upgrades() {
    let Some(mut g) = game() else { return };
    own(&mut g, &[]);
    let first = fitting::car_id(&g);
    let stock = fitting::garage_cars(&g)[0].hp;
    g.profile.parts = json!({ first.clone(): ["t1"] });
    fitting::drive(&mut g, &first);
    let driven = fitting::garage_cars(&g)[0].hp;
    assert!(driven > stock);
    let other = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str)).find(|id| *id != first).unwrap().to_string();
    g.profile.cars.push(json!(other));
    fitting::drive(&mut g, &other);
    assert_eq!(fitting::garage_cars(&g)[0].hp, driven);
}
