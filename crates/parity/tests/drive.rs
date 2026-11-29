//! The drivetrain port against the drive Godot recorded (benchmark/parity_out.gd): restore each tick's "before", step, compare "after" and the forces.

use engine_sim::drivetrain::{
    engine_config_from_json, Chassis, Controls, DriveMode, Drivetrain, DrivetrainConfig, WheelIn, WheelSpec,
};
use engine_sim::surface::Surface;
use gdcompat::{Basis, Transform3D, Vec3};
use serde_json::Value;

// Godot calls the platform's sinf/cosf for the steering rotation and we call libm's, so a wheel with near-zero slip can differ by one ulp of the angle.
const REL_F64: f64 = 1e-6;
const REL_F32: f64 = 1e-3;

fn vec3(v: &Value) -> Vec3 {
    Vec3::new(v[0].as_f64().unwrap() as f32, v[1].as_f64().unwrap() as f32, v[2].as_f64().unwrap() as f32)
}

struct Recorded(Vec<(f32, f32, [f32; 2])>);

impl Surface for Recorded {
    fn surface_at(&self, x: f64, z: f64) -> [f32; 2] {
        self.0
            .iter()
            .find(|(px, pz, _)| *px as f64 == x && *pz as f64 == z)
            .map(|(_, _, s)| *s)
            .unwrap_or_else(|| panic!("no recorded surface for ({x}, {z})"))
    }
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1.0)
}

fn diff(path: &str, got: &Value, want: &Value, out: &mut Vec<String>) {
    match (got, want) {
        (Value::Object(g), Value::Object(w)) => {
            for (k, wv) in w {
                match g.get(k) {
                    Some(gv) => diff(&format!("{path}.{k}"), gv, wv, out),
                    None => out.push(format!("{path}.{k} missing from rust")),
                }
            }
        }
        (Value::Number(g), Value::Number(w)) => {
            if !close(g.as_f64().unwrap(), w.as_f64().unwrap(), REL_F64) {
                out.push(format!("{path}: rust {g} vs godot {w}"));
            }
        }
        _ => {
            if got != want {
                out.push(format!("{path}: rust {got} vs godot {want}"));
            }
        }
    }
}

fn read(name: &str) -> Option<String> {
    parity::reference(name).map(|p| std::fs::read_to_string(p).unwrap())
}

#[test]
fn drivetrain_matches_godot() {
    let (Some(setup_text), Some(drive_text)) = (read("car_setup.json"), read("drive.jsonl")) else { return };
    let setup: Value = serde_json::from_str(&setup_text).unwrap();
    let cfg = DrivetrainConfig::from_json(&setup["config"], &setup["weather_grip"]);
    let engine_cfg = engine_config_from_json(&setup["config"]);
    let specs: Vec<WheelSpec> = setup["wheels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            let p = &w["props"];
            let f = |k: &str| p[k].as_f64().unwrap();
            WheelSpec {
                name: w["name"].as_str().unwrap().to_string(),
                use_as_traction: p["use_as_traction"].as_bool().unwrap(),
                use_as_steering: p["use_as_steering"].as_bool().unwrap(),
                hardpoint: vec3(&w["hardpoint"]),
                wheel_radius: f("wheel_radius"),
                rest_length: f("wheel_rest_length"),
                suspension_stiffness: f("suspension_stiffness"),
                damping_compression: f("damping_compression"),
                damping_relaxation: f("damping_relaxation"),
            }
        })
        .collect();
    let mode = DriveMode::from_index(setup["drive_mode"].as_i64().unwrap());
    let mut dt = Drivetrain::new(cfg, engine_cfg, mode, specs);

    let mut ticks = 0;
    for (n, line) in drive_text.lines().enumerate() {
        let row: Value = serde_json::from_str(line).unwrap();
        let c = &row["chassis"];
        let basis = Basis::from_columns(vec3(&c["basis"][0]), vec3(&c["basis"][1]), vec3(&c["basis"][2]));
        let chassis = Chassis {
            transform: Transform3D::new(basis, vec3(&c["origin"])),
            linear_velocity: vec3(&c["lv"]),
            angular_velocity: vec3(&c["av"]),
            mass: c["mass"].as_f64().unwrap(),
        };
        let live = &row["live"];
        dt.cfg.weather = live["weather"].as_str().unwrap().to_string();
        dt.cfg.deep_snow_depth_m = live["deep_snow_depth_m"].as_f64().unwrap();
        dt.cfg.global_grip_mult = live["global_grip_mult"].as_f64().unwrap();

        let mut wheels = Vec::new();
        let mut recorded = Vec::new();
        for (i, w) in row["wheels"].as_array().unwrap().iter().enumerate() {
            let cp = vec3(&w["cp"]);
            wheels.push(WheelIn {
                in_contact: w["in_contact"].as_bool().unwrap(),
                contact_point: cp,
                contact_normal: vec3(&w["n"]),
                steering: w["steering"].as_f64().unwrap() as f32,
            });
            let s = &row["surface"][i];
            if !s.is_null() {
                recorded.push((cp.x, cp.z, [s[0].as_f64().unwrap() as f32, s[1].as_f64().unwrap() as f32]));
            }
        }
        let surface = Recorded(recorded);
        let terrain: Option<&dyn Surface> = (!surface.0.is_empty()).then_some(&surface);

        let a = row["args"].as_array().unwrap();
        let ctl = Controls {
            throttle: a[1].as_f64().unwrap(),
            brake: a[2].as_f64().unwrap(),
            handbrake: a[3].as_bool().unwrap(),
            declutch: a[4].as_bool().unwrap(),
        };
        dt.restore(&row["before"]);
        let out = dt.step(&chassis, &wheels, terrain, a[0].as_f64().unwrap(), &ctl);

        let mut problems = Vec::new();
        diff("after", &dt.snapshot(), &row["after"], &mut problems);
        let want = row["forces"].as_array().unwrap();
        if want.len() != out.forces.len() {
            problems.push(format!("{} forces vs godot {}", out.forces.len(), want.len()));
        } else {
            for (k, ((f, o), w)) in out.forces.iter().zip(want).enumerate() {
                for (label, got, want) in [("force", f, &w[0]), ("offset", o, &w[1])] {
                    for (axis, g) in [got.x, got.y, got.z].into_iter().enumerate() {
                        let wv = want[axis].as_f64().unwrap();
                        if !close(g as f64, wv, REL_F32) {
                            problems.push(format!("forces[{k}].{label}[{axis}]: rust {g} vs godot {wv}"));
                        }
                    }
                }
            }
        }
        assert!(problems.is_empty(), "tick {} (row {n}) diverged:\n{}", row["tick"], problems.join("\n"));
        ticks += 1;
    }
    assert!(ticks > 0, "drive.jsonl is empty");
}
