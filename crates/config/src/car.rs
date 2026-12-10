//! `CarLibrary` / `EngineLibrary.apply` and the config half of `Car.apply_car`: catalogue car -> `CarSetup`.

use crate::{Catalogue, Config, Value};
use serde_json::Value as Json;

/// Everything the physics car is built from. `wheels` and `body` are geometry the catalogue only implies
/// (hull, hardpoints, wheel properties); until that is ported they come from a Godot `car_setup.json`.
#[derive(Clone, Debug)]
pub struct CarSetup {
    pub id: String,
    pub wheelbase: f64,
    pub engine_pos: f64,
    pub name: String,
    pub max_hp: Option<f64>,
    pub drive_mode: i64,
    pub config: Config,
    pub weather_grip: Vec<(String, f64)>,
    pub wheels: Json,
    pub body: Json,
}

impl CarSetup {
    pub fn with_geometry(mut self, wheels: Json, body: Json) -> CarSetup {
        self.wheels = wheels;
        self.body = body;
        self
    }

    /// The `car_setup.json` shape `physics::Car::spawn` reads.
    pub fn to_json(&self) -> Json {
        serde_json::json!({
            "config": self.config.to_json(),
            "drive_mode": self.drive_mode,
            "weather_grip": self.weather_grip.iter().map(|(k, v)| (k.clone(), Json::from(*v))).collect::<serde_json::Map<_, _>>(),
            "wheels": self.wheels,
            "body": self.body,
        })
    }
}

fn db_to_linear(db: f64) -> f64 {
    libm::exp(db * 0.115_129_254_649_702_28)
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or_else(|| panic!("catalogue entry has no number {key}"))
}

/// The per-axle suspension-geometry keys (`<key>_front` / `<key>_rear`); the same list `engine_sim::geometry::AXLE_KEYS` reads.
const GEOMETRY_KEYS: [&str; 12] = [
    "caster_deg",
    "kingpin_deg",
    "scrub_radius_m",
    "mech_trail_m",
    "static_camber_deg",
    "static_toe_deg",
    "bump_steer_deg_per_m",
    "bump_steer_deg_per_m2",
    "camber_gain_deg_per_m",
    "camber_gain_deg_per_m2",
    "caster_gain_deg_per_m",
    "caster_gain_deg_per_m2",
];

impl Catalogue {
    /// `EngineLibrary.apply`: writes the engine's whole profile onto `cfg`. `authored` is the pristine config
    /// (what `Config.authored_value` reads).
    pub fn apply_engine(&self, cfg: &mut Config, authored: &Config, engine: &Value) {
        let layout = engine.get("layout").and_then(Value::as_str).expect("engine has a layout");
        let firing = self.firing.get(layout).unwrap_or_else(|| panic!("no firing table {layout}")).clone();
        let cylinders = firing.as_list().unwrap().len() as i64;
        cfg.set("engine_firing_angles", firing).unwrap();
        cfg.set("engine_cylinders", Value::Int(cylinders)).unwrap();
        for (field, key) in [
            ("redline_rpm", "redline_rpm"),
            ("peak_torque", "peak_torque"),
            ("peak_torque_rpm", "peak_torque_rpm"),
            ("engine_inertia", "engine_inertia"),
            ("engine_low_octave_mix", "low_octave_mix"),
            ("engine_volume_db", "volume_db"),
            ("engine_soft_clip_post_gain", "soft_clip_post_gain"),
        ] {
            cfg.set_num(field, num(engine, key)).unwrap();
        }
        cfg.set_num("engine_noise_level", db_to_linear(num(engine, "noise_db"))).unwrap();
        if let Some(g) = engine.get("gear_ratios") {
            cfg.set("gear_ratios", Value::List(g.as_list().unwrap().iter().map(|r| Value::Float(r.as_f64().unwrap())).collect())).unwrap();
        }
        let keep = ["engine_friction_base", "final_drive", "shift_time", "turbo_inertia", "turbo_omega_ref", "supercharger_rpm_ref"];
        let zero = [
            "turbo_boost_gain", "turbo_parasitic_friction", "turbo_antilag_drive", "supercharger_boost_gain", "supercharger_parasitic_coef",
            "engine_turbo_whistle_gain", "engine_turbo_bov_gain", "engine_turbo_antilag_bang_gain", "engine_supercharger_whine_gain",
        ];
        for field in keep {
            let x = engine.get(field).map(|v| v.as_f64().unwrap()).unwrap_or_else(|| cfg.f64(field));
            cfg.set_num(field, x).unwrap();
        }
        for field in ["turbo_drive_gain", "turbo_drag_coef"] {
            let x = engine.get(field).map(|v| v.as_f64().unwrap()).unwrap_or_else(|| authored.f64(field));
            cfg.set_num(field, x).unwrap();
        }
        for field in zero {
            cfg.set_num(field, engine.get(field).map(|v| v.as_f64().unwrap()).unwrap_or(0.0)).unwrap();
        }
        for field in ["turbo_enabled", "turbo_antilag", "supercharger_enabled"] {
            cfg.set(field, Value::Bool(engine.get(field).and_then(Value::as_bool).unwrap_or(false))).unwrap();
        }
        for field in ["nitrous_boost_gain", "nitrous_tank_seconds", "engine_gear_whine_gain"] {
            cfg.set_num(field, 0.0).unwrap();
        }
    }

    /// The config half of `Car.apply_car(index)`: overlays car `index` onto `cfg` and returns the setup.
    pub fn apply_car(&self, cfg: &mut Config, authored: &Config, index: usize) -> CarSetup {
        let spec = &self.cars[index];
        let engine_id = spec.get("engine").and_then(Value::as_str).expect("car has an engine");
        let engine = Catalogue::by_id(&self.engines, engine_id).unwrap_or_else(|| panic!("no engine {engine_id}"));
        cfg.set_num("mass", num(spec, "mass")).unwrap();
        let cd = spec.get("cd").and_then(Value::as_f64).unwrap_or_else(|| cfg.f64("default_cd"));
        cfg.set_num("drag_coefficient", cfg.f64("half_air_density") * cd * num(spec, "frontal_area")).unwrap();
        cfg.set_num("wheel_radius", num(spec, "wheel_radius")).unwrap();
        self.apply_engine(cfg, authored, engine);
        let compound = num(spec, "tire_compound");
        cfg.set_num("wheel_friction_slip_front", compound).unwrap();
        cfg.set_num("wheel_friction_slip_rear", compound).unwrap();
        for axis in &self.tire_axes {
            cfg.set_num(axis, 1.0).unwrap();
        }
        cfg.set_num("wheel_width_front", num(spec, "wheel_width_front")).unwrap();
        cfg.set_num("wheel_width_rear", num(spec, "wheel_width_rear")).unwrap();
        let or_zero = |k: &str| spec.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        cfg.set_num("downforce_front", or_zero("downforce_front")).unwrap();
        cfg.set_num("downforce_rear", or_zero("downforce_rear")).unwrap();
        for field in ["brake_bias", "brake_torque", "suspension_travel", "suspension_stiffness"] {
            let x = spec.get(field).and_then(Value::as_f64).unwrap_or_else(|| cfg.f64(field));
            cfg.set_num(field, x).unwrap();
        }
        // Suspension geometry: authored per car, 0 (neutral) when absent so a swap never carries the last car's numbers.
        for key in GEOMETRY_KEYS {
            for axle in ["front", "rear"] {
                cfg.set_num(&format!("{key}_{axle}"), or_zero(&format!("{key}_{axle}"))).unwrap();
            }
        }
        cfg.set_num("suspension_travel_front", or_zero("suspension_travel_front")).unwrap();
        cfg.set_num("suspension_travel_rear", or_zero("suspension_travel_rear")).unwrap();
        cfg.set_num("damping_ratio", or_zero("damping_ratio")).unwrap();
        cfg.set_num("weight_front", spec.get("weight_front").and_then(Value::as_f64).unwrap_or(0.5)).unwrap();
        let drive_mode = spec.get("drive_mode").and_then(Value::as_i64).expect("car has a drive_mode");
        cfg.set("drive_mode", Value::Int(drive_mode)).unwrap();

        let weather_grip = self
            .weather
            .iter()
            .map(|w| {
                let field = w.get("grip_mult").and_then(Value::as_str).unwrap_or("");
                (w.get("id").and_then(Value::as_str).unwrap().to_string(), if field.is_empty() { 1.0 } else { cfg.f64(field) })
            })
            .collect();
        CarSetup {
            id: spec.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            wheelbase: spec.get("wheelbase").and_then(Value::as_f64).unwrap_or(2.5),
            engine_pos: spec.get("engine_pos").or_else(|| spec.get("weight_front")).and_then(Value::as_f64).unwrap_or(0.5),
            name: spec.get("name").and_then(Value::as_str).unwrap().to_string(),
            max_hp: spec.get("max_hp").and_then(Value::as_f64),
            drive_mode,
            config: cfg.clone(),
            weather_grip,
            wheels: Json::Null,
            body: Json::Null,
        }
    }
}
