//! `config/game.toml` against `GameConfig.snapshot_values()`, and `apply_car` against Godot's config after `Car.apply_car`,
//! both from `build/parity/config.json` (tools/parity/config.gd).

use config::{Catalogue, Config, Tunables, Value};
use serde_json::Value as Json;

fn dump() -> Option<Json> {
    let path = parity::reference("config.json")?;
    Some(serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap())
}

/// Equal as JSON, with numbers that are the same f32 counting as equal (the files now write f32 values as short decimals, Godot dumps them as the long f64).
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(x), Json::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) => x == y || x as f32 == y as f32,
            _ => x == y,
        },
        (Json::Array(x), Json::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)),
        (Json::Object(x), Json::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn differences(got: &Config, want: &Json) -> Vec<String> {
    let want = want.as_object().unwrap();
    let mut out = Vec::new();
    for (k, v) in want {
        match got.get(k) {
            None => out.push(format!("{k} missing from rust")),
            Some(g) if !same(&g.to_json(), v) => out.push(format!("{k}: rust {g:?}, godot {v}")),
            _ => {}
        }
    }
    out.extend(got.names().iter().filter(|k| !want.contains_key(*k)).map(|k| format!("{k} is not a GameConfig field")));
    out
}

#[test]
fn the_toml_equals_godots_defaults() {
    let Some(dump) = dump() else { return };
    let diffs = differences(&Config::defaults(), &dump["defaults"]);
    assert!(diffs.is_empty(), "{} differences:\n{}", diffs.len(), diffs.join("\n"));
}

#[test]
fn apply_car_equals_godots_for_every_car() {
    let Some(dump) = dump() else { return };
    let catalogue = Catalogue::authored();
    let authored = Config::defaults();
    let cars = dump["cars"].as_object().unwrap();
    assert_eq!(cars.len(), catalogue.cars.len(), "Godot and the catalogue list different cars");
    for (index, car) in catalogue.cars.iter().enumerate() {
        let id = car.get("id").and_then(Value::as_str).unwrap();
        let mut cfg = authored.clone();
        let setup = catalogue.apply_car(&mut cfg, &authored, index);
        let diffs = differences(&setup.config, &cars[id]);
        assert!(diffs.is_empty(), "car {id}: {} differences:\n{}", diffs.len(), diffs.join("\n"));
    }
}

#[test]
fn the_catalogue_equals_godots_tables() {
    let Some(path) = parity::reference("catalogue.json") else { return };
    let godot: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let catalogue = Catalogue::authored();
    for (name, rows) in [("cars", &catalogue.cars), ("engines", &catalogue.engines), ("weather", &catalogue.weather), ("regions", &catalogue.regions)] {
        let got = Json::Array(rows.iter().map(Value::to_json).collect());
        assert!(same(&got, &godot[name]), "{name} differ from the live tables");
    }
}

#[test]
fn a_field_is_written_by_name() {
    let mut cfg = Config::defaults();
    let before = cfg.f64("mass");
    cfg.set_num("mass", before + 100.0).unwrap();
    assert_eq!(cfg.f64("mass"), before + 100.0);
    assert!(matches!(cfg.get("mass"), Some(Value::Float(_))));
    assert!(matches!(cfg.get("engine_cylinders"), Some(Value::Int(_))));
}

#[test]
#[cfg(not(debug_assertions))]
fn an_unknown_field_is_an_error() {
    assert!(Config::defaults().set("no_such_field", Value::Bool(true)).is_err());
}

#[test]
#[should_panic(expected = "unknown config field")]
#[cfg(debug_assertions)]
fn an_unknown_field_trips_a_debug_assertion() {
    let _ = Config::defaults().set("no_such_field", Value::Bool(true));
}

#[test]
fn a_synthetic_car_overlays_by_the_rules_not_the_values() {
    let authored = Config::defaults();
    let mut catalogue = Catalogue::authored();
    let engine = Value::Map(vec![
        ("id".into(), Value::Str("synthetic".into())),
        ("layout".into(), Value::Str("i4".into())),
        ("redline_rpm".into(), Value::Float(6543.0)),
        ("peak_torque".into(), Value::Float(321.0)),
        ("peak_torque_rpm".into(), Value::Float(3000.0)),
        ("engine_inertia".into(), Value::Float(0.2)),
        ("low_octave_mix".into(), Value::Float(0.1)),
        ("volume_db".into(), Value::Float(-3.0)),
        ("noise_db".into(), Value::Float(-60.0)),
        ("soft_clip_post_gain".into(), Value::Float(0.1)),
    ]);
    let car = Value::Map(vec![
        ("id".into(), Value::Str("synthetic".into())),
        ("name".into(), Value::Str("Synthetic".into())),
        ("engine".into(), Value::Str("synthetic".into())),
        ("mass".into(), Value::Float(1234.0)),
        ("frontal_area".into(), Value::Float(2.0)),
        ("wheel_radius".into(), Value::Float(0.31)),
        ("tire_compound".into(), Value::Float(0.77)),
        ("wheel_width_front".into(), Value::Float(0.2)),
        ("wheel_width_rear".into(), Value::Float(0.25)),
        ("drive_mode".into(), Value::Int(2)),
    ]);
    catalogue.engines = vec![engine];
    catalogue.cars = vec![car];
    let mut cfg = authored.clone();
    let setup = catalogue.apply_car(&mut cfg, &authored, 0);
    assert_eq!(setup.config.f64("mass"), 1234.0);
    assert_eq!(setup.config.f64("redline_rpm"), 6543.0);
    assert_eq!(setup.config.f64("wheel_friction_slip_front"), 0.77);
    assert_eq!(setup.config.f64("drag_coefficient"), authored.f64("half_air_density") * authored.f64("default_cd") * 2.0);
    assert_eq!(setup.config.get("engine_cylinders"), Some(&Value::Int(4)));
    assert_eq!(setup.drive_mode, 2);
    assert!(setup.config.bool("abs_enabled"), "a car with no `abs` key keeps ABS on");
}

#[derive(Tunables, Default)]
struct Synthetic {
    pub gain: f64,
    pub count: i64,
    on: bool,
    label: String,
}

#[test]
fn derive_gets_and_sets_fields_by_name() {
    let mut s = Synthetic::default();
    assert_eq!(Synthetic::TUNABLES, ["gain", "count", "on", "label"]);
    s.set("gain", Value::Float(1.5)).unwrap();
    s.set("count", Value::Int(3)).unwrap();
    s.set("on", Value::Bool(true)).unwrap();
    s.set("label", Value::Str("x".into())).unwrap();
    assert_eq!((s.gain, s.count, s.on, s.label.as_str()), (1.5, 3, true, "x"));
    assert_eq!(s.get("count"), Some(Value::Int(3)));
    assert!(s.set("gain", Value::Bool(true)).is_err(), "a wrong kind of value is refused");
    assert!(s.set("nope", Value::Int(0)).is_err());
    assert_eq!(s.get("nope"), None);
}
