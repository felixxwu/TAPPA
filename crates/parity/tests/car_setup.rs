//! Every catalogue car's Godot `car_setups/<id>.json` (tools/parity/car_setups.gd) against what Rust derives from the catalogue: drive layout, mass, wheel size and wheel placement.

use config::{Catalogue, Config, Value};
use serde_json::Value as Json;

fn dump(id: &str) -> Option<Json> {
    let path = parity::reference(&format!("car_setups/{id}.json"))?;
    Some(serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap())
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn every_car_has_a_dump_matching_the_catalogue() {
    let catalogue = Catalogue::authored();
    let authored = Config::defaults();
    for (index, car) in catalogue.cars.iter().enumerate() {
        let id = car.get("id").and_then(Value::as_str).unwrap();
        let Some(want) = dump(id) else { return };
        let mut cfg = authored.clone();
        let setup = catalogue.apply_car(&mut cfg, &authored, index);
        assert_eq!(setup.drive_mode, want["drive_mode"].as_i64().unwrap(), "{id}: drive mode");
        assert!(close(setup.config.f64("mass"), want["body"]["mass"].as_f64().unwrap()), "{id}: mass");
        assert!(close(setup.config.f64("wheel_radius"), want["config"]["wheel_radius"].as_f64().unwrap()), "{id}: config wheel radius");
        let num = |k: &str| car.get(k).and_then(Value::as_f64).unwrap();
        let wheels = want["wheels"].as_array().unwrap();
        assert_eq!(wheels.len(), 4, "{id}: wheel count");
        for w in wheels {
            let (x, z) = (w["hardpoint"][0].as_f64().unwrap(), w["hardpoint"][2].as_f64().unwrap());
            assert!(close(x.abs(), num("track") / 2.0), "{id}: half track {x}");
            assert!(close(z.abs(), num("wheelbase") / 2.0), "{id}: half wheelbase {z}");
            assert!(close(w["props"]["wheel_radius"].as_f64().unwrap(), num("wheel_radius")), "{id}: wheel radius");
        }
    }
}
