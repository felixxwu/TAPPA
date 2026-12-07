//! Parts and slots on the driven car, against a synthetic parts table so no authored entry or tuned value matters.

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
            {"id": "t", "label": "T", "enable": "turbo_enabled", "levelled": {"turbo_boost_gain": "run_boost_turbo_boost_gain"}},
            {"id": "lw", "label": "LW", "levelled": {"mass_saved": "run_boost_mass_saved"}}
        ],
        "kits": [{"mode": 0, "mass_kg": 0}, {"mode": 1, "mass_kg": 0}]
    });
    g.catalogue.parts = config::Value::from_json(&parts);
    let id = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let _ = g.config.set("level_car_id", config::Value::Str(id));
    Some(g)
}

fn drive(g: &mut Game, parts: &[&str]) {
    let id = fitting::car_id(g);
    g.profile.cars.push(json!(id));
    fitting::switch_to(g, &id);
    for part in parts {
        g.profile.owned = fitting::with_part(&g.profile.owned, part, 1);
    }
    fitting::apply(g);
}

#[test]
fn bought_parts_survive_a_restart() {
    let (Some(mut a), Some(mut b)) = (game(), game()) else { return };
    let store = Rc::new(MemStore::default());
    let persist = || Persist::new(store.clone(), Rc::new(Offline), CloudConfig::new(false, "linux", false));
    let mut p = persist();
    p.start(&mut a, "");
    let id = fitting::car_id(&a);
    a.profile.cars = vec![json!(id)];
    a.profile.money = i64::MAX / 4;
    assert!(a.buy_part(&id, "t"));
    p.frame(&mut a, 10.0);
    p.frame(&mut a, 12.0);
    persist().start(&mut b, "");
    assert_eq!(b.fitted_parts(&id), vec!["t".to_string()]);
}

#[test]
fn parts_change_the_driven_car() {
    let (Some(mut bare), Some(mut g)) = (game(), game()) else { return };
    drive(&mut bare, &[]);
    drive(&mut g, &["lw", "t"]);
    assert!(g.car.vehicle.mass < bare.car.vehicle.mass);
    assert!(g.fitted.bool("turbo_enabled"));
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
fn a_supercharger_adds_pull_to_every_car() {
    let (cat, cfg) = (config::Catalogue::authored(), config::Config::defaults());
    for car in &cat.cars {
        let id = car.get("id").and_then(config::Value::as_str).unwrap();
        let pull = |parts: &[(String, i64)]| {
            let c = fitting::field(&cat, &cfg, &cfg, &fitting::record(id, parts)).unwrap().cfg;
            fitting::crank_nm(&c, c.f64("redline_rpm") * 0.999)
        };
        assert!(pull(&[("supercharger".to_string(), 1)]) > pull(&[]), "{id}");
    }
}
