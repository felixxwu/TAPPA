//! Config fields and car overlays on synthetic data.

use config::{Catalogue, Config, Tunables, Value};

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
        ("weight_front".into(), Value::Float(0.6)),
        ("body".into(), Value::List(vec![Value::Float(1.8), Value::Float(0.6), Value::Float(4.2)])),
        ("track".into(), Value::Float(1.5)),
        ("wheelbase".into(), Value::Float(2.6)),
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
    assert!(setup.config.bool("abs_enabled"), "every car has ABS");

    let wheels = setup.wheels.as_array().unwrap();
    let at = |i: usize, k: usize| wheels[i]["hardpoint"][k].as_f64().unwrap();
    assert_eq!((at(0, 0), at(1, 0)), (-0.75, 0.75), "wheels sit at half the track either side");
    assert_eq!((at(0, 2), at(2, 2)), (-1.3, 1.3), "front wheels lead by half the wheelbase (-z is forward)");
    let stiffness = |i: usize| wheels[i]["props"]["suspension_stiffness"].as_f64().unwrap();
    assert!(stiffness(0) > stiffness(2), "the heavier front axle gets the stiffer springs");
    assert!(wheels[0]["props"]["use_as_steering"].as_bool().unwrap() && !wheels[2]["props"]["use_as_steering"].as_bool().unwrap());
    let com_z = setup.body["center_of_mass"][2].as_f64().unwrap();
    assert!(com_z < 0.0, "a nose-heavy car carries its weight ahead of the middle");
    let hull = setup.body["shapes"][0]["points"].as_array().unwrap();
    let max = |k: usize| hull.iter().map(|p| p[k].as_f64().unwrap().abs()).fold(0.0, f64::max);
    assert_eq!((max(0), max(2)), (0.9, 2.1), "the hull spans the body's width and length");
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

#[test]
fn a_line_with_no_key_is_an_error_not_an_empty_key() {
    assert!(Config::parse("a = { b = 5 }").is_ok());
    assert!(Config::parse("= 5").is_err());
    assert!(Config::parse("a = { = 5 }").is_err());
}
