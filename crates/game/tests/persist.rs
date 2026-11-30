//! Progress survives a restart through the profile file, in the shape Godot keeps it, and a Godot-written save is picked up.

use game::cloud::net::{Poller, Req, Transport};
use game::cloud::codec::Config;
use game::persist::Persist;
use game::save::{MemStore, Store};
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
    Some(Game::new(gw, car))
}

fn persist(store: &Rc<MemStore>) -> Persist {
    Persist::new(store.clone(), Rc::new(Offline), Config::new(false, "linux", false))
}

#[test]
fn money_cars_parts_and_deliveries_come_back_after_a_restart() {
    let (Some(mut a), Some(mut b)) = (game(), game()) else { return };
    let store = Rc::new(MemStore::default());
    let mut p = persist(&store);
    p.start(&mut a, "");
    a.profile.money = 321;
    a.profile.cars.push(json!("car_x"));
    a.profile.parts = json!({"car_x": ["part_y"]});
    a.trace_state.done.push(json!("d1"));
    p.frame(&mut a, 10.0);
    p.frame(&mut a, 12.0);

    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    assert_eq!(saved["settings"]["level_money"], 321);

    persist(&store).start(&mut b, "");
    assert_eq!(b.profile.money, 321);
    assert_eq!(b.profile.cars, vec![json!("car_x")]);
    assert_eq!(b.profile.parts, json!({"car_x": ["part_y"]}));
    assert_eq!(b.trace_state.done, vec![json!("d1")]);
}

#[test]
fn a_save_without_progress_keeps_the_games_own_starting_state() {
    let Some(mut g) = game() else { return };
    g.profile.money = 77;
    let store = Rc::new(MemStore::default());
    store.set("profile.json", &json!({"schema_version": 8, "settings": {"fps": 30}, "future_key": 1}).to_string()).unwrap();
    let mut p = persist(&store);
    p.start(&mut g, "");
    p.frame(&mut g, 5.0);
    assert_eq!(g.profile.money, 77);
    p.flush(&mut g, 6.0);
    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    assert_eq!(saved["future_key"], 1);
    assert_eq!(saved["settings"]["fps"], 30);
}

fn stand(g: &Game) -> (f32, f32, f32) {
    let t = &g.car.vehicle.transform;
    let z = t.basis.column(2);
    (t.origin.x, t.origin.z, z.x.atan2(z.z))
}

#[test]
fn the_selected_car_and_parked_pose_come_back_after_a_restart() {
    let (Some(mut a), Some(mut b)) = (game(), game()) else { return };
    let store = Rc::new(MemStore::default());
    let mut p = persist(&store);
    p.start(&mut a, "");
    a.config.set("level_car_id", config::Value::Str("car_x".into())).unwrap();
    a.place_car_at(60.0, -40.0, 1.2);
    p.frame(&mut a, 10.0);
    p.flush(&mut a, 12.0);

    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    assert_eq!(saved["settings"]["level_car"]["model_id"], "car_x");
    assert_eq!(saved["settings"]["level_pose"]["level"], "res://tools/levels/hafren_5km.json");

    let mut q = persist(&store);
    assert_eq!(q.saved_car().as_deref(), Some("car_x"));
    q.start(&mut b, "");
    q.place_saved(&mut b);
    let (x, z, yaw) = stand(&b);
    assert!((x - 60.0).abs() < 0.5 && (z + 40.0).abs() < 0.5 && (yaw - 1.2).abs() < 0.05, "{x} {z} {yaw}");
}

#[test]
fn a_missing_or_invalid_pose_leaves_the_car_at_the_normal_spawn() {
    let Some(base) = game() else { return };
    let spawn = stand(&base);
    let poses = [
        None,
        Some(json!("junk")),
        Some(json!({"level": "res://other.json", "x": 5.0, "z": 5.0, "yaw": 0.0})),
        Some(json!({"level": "res://tools/levels/hafren_5km.json", "x": "left", "z": 5.0})),
    ];
    for pose in poses {
        let mut g = game().unwrap();
        let store = Rc::new(MemStore::default());
        let mut settings = json!({});
        if let Some(v) = pose {
            settings["level_pose"] = v;
        }
        store.set("profile.json", &json!({"schema_version": 8, "settings": settings}).to_string()).unwrap();
        let q = persist(&store);
        assert_eq!(q.saved_car(), None);
        let mut q = q;
        q.start(&mut g, "");
        q.place_saved(&mut g);
        assert_eq!(stand(&g), spawn);
    }
}
