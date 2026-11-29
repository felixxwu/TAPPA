//! The chase camera against Godot's `chase_camera.gd` stepped over a scripted drive (`tools/parity/camera.gd` -> build/parity/camera.jsonl).

use config::Config;
use game::camera::{ChaseCamera, ChaseParams, LookInput, Target};
use gdcompat::{Basis, Transform3D, Vec3};
use serde_json::Value;

const BASIS_TOL: f32 = 1e-5;
const POS_TOL: f32 = 1e-4;

fn f(v: &Value) -> f32 {
    f32::from_bits(u32::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().unwrap().iter().map(f).collect()
}

fn transform(v: &Value) -> Transform3D {
    let a = floats(v);
    let col = |i: usize| Vec3::new(a[i], a[i + 1], a[i + 2]);
    Transform3D::new(Basis::from_columns(col(0), col(3), col(6)), col(9))
}

#[test]
fn chase_camera_matches_godot_every_tick() {
    let Some(path) = parity::reference("camera.jsonl") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let mut cam: Option<ChaseCamera> = None;
    let (mut variant, mut tick) = (String::new(), 0usize);
    for line in text.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        if let Some(name) = row.get("variant") {
            variant = name.as_str().unwrap().to_string();
            tick = 0;
            let mut cfg = Config::defaults();
            for (k, v) in row["overrides"].as_object().unwrap() {
                cfg.set_num(k, v.as_f64().unwrap()).unwrap();
            }
            cam = Some(ChaseCamera::new(ChaseParams::from_config(&cfg, f(&row["gravity"]) as f64)));
            continue;
        }
        let cam = cam.as_mut().unwrap();
        let target = Target {
            transform: transform(&row["car"]),
            velocity: {
                let v = floats(&row["vel"]);
                Vec3::new(v[0], v[1], v[2])
            },
            half_length: f(&row["half"]),
            nitrous_delivering: row["nitrous"].as_bool().unwrap(),
            wheelspin_excess: row["spin"].as_str().map(|_| f(&row["spin"]) as f64),
        };
        if !row["look"].is_null() {
            cam.look_by(f(&row["look"]) as f64);
        }
        cam.tick(&target, LookInput { stick: f(&row["stick"]) as f64, current: row["current"].as_bool().unwrap() }, 1.0 / 60.0);

        let want = transform(&row["cam"]);
        let ctx = format!("{variant} tick {tick}");
        for c in 0..3 {
            let (a, b) = (cam.transform.basis.column(c), want.basis.column(c));
            assert!((a - b).length() < BASIS_TOL, "{ctx}: basis column {c} {a:?} vs {b:?}");
        }
        let d = (cam.transform.origin - want.origin).length();
        assert!(d < POS_TOL, "{ctx}: position off by {d} ({:?} vs {:?})", cam.transform.origin, want.origin);
        assert!((cam.fov - f(&row["fov"])).abs() < 1e-4, "{ctx}: fov {} vs {}", cam.fov, f(&row["fov"]));
        assert!((cam.look_yaw() as f32 - f(&row["yaw"])).abs() < 1e-5, "{ctx}: look yaw");
        tick += 1;
    }
    assert!(tick > 0, "the export holds no ticks");
}
