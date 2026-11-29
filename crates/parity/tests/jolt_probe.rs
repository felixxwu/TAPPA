//! The Jolt shim against Godot's Jolt: a free body under scripted forces (R1) and wheel rays on real Hafren collision tiles (R2).

use physics::world::{DynamicRules, GodotWorld};
use physics::{BodySpec, Shape};
use serde_json::Value;

fn f(v: &Value) -> f32 {
    f32::from_bits(v.as_u64().unwrap() as u32)
}

fn v3(v: &Value) -> [f32; 3] {
    [f(&v[0]), f(&v[1]), f(&v[2])]
}

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol * (1.0 + b.abs())
}

fn load() -> Option<Value> {
    let path = parity::reference("jolt_probe.json")?;
    Some(serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap())
}

fn state(row: &Value) -> ([f32; 3], [f32; 4], [f32; 3], [f32; 3]) {
    let r = &row["rot"];
    (v3(&row["pos"]), [f(&r[0]), f(&r[1]), f(&r[2]), f(&r[3])], v3(&row["lin"]), v3(&row["ang"]))
}

fn apply(w: &mut GodotWorld, id: u32, a: &Value) {
    let v = v3(&a["v"]);
    match a["kind"].as_str().unwrap() {
        "force" => w.world.add_force_at(id, v, v3(&a["at"])),
        "central_force" => w.world.add_force(id, v),
        "torque" => w.world.add_torque(id, v),
        "impulse" => w.world.add_impulse_at(id, v, v3(&a["at"])),
        "central_impulse" => w.world.add_impulse(id, v),
        "torque_impulse" => w.world.add_torque_impulse(id, v),
        k => panic!("unknown action {k}"),
    }
}

fn body_world(r1: &Value, gravity: f32) -> (GodotWorld, u32) {
    let mut w = GodotWorld::new();
    w.gravity = [0.0, -gravity, 0.0];
    let shape = Shape::boxed(v3(&r1["half"])).with_center_of_mass(v3(&r1["com"]));
    let rules = DynamicRules { linear_damp: f(&r1["linear_damp"]), angular_damp: f(&r1["angular_damp"]), gravity_scale: 1.0 };
    let (pos, rot, ..) = state(&r1["rows"][0]);
    let id = w.add_dynamic(&shape, pos, rot, BodySpec { mass: f(&r1["mass"]), ..BodySpec::default() }, rules);
    (w, id)
}

fn restore(w: &mut GodotWorld, id: u32, row: &Value) {
    let (p, r, l, a) = state(row);
    w.world.set_body_state(id, p, r, l, a);
}

fn check_state(w: &GodotWorld, id: u32, row: &Value, tol: f32, what: &str) {
    let got = w.world.body_state(id);
    let (p, r, l, a) = state(row);
    let want: Vec<f32> = [p.to_vec(), r.to_vec(), l.to_vec(), a.to_vec()].concat();
    let sign = if (0..4).map(|i| got[3 + i] * want[3 + i]).sum::<f32>() < 0.0 { -1.0 } else { 1.0 };
    for i in 0..13 {
        let g = if (3..7).contains(&i) { got[i] * sign } else { got[i] };
        assert!(close(g, want[i], tol), "{what}: component {i} rust {g} vs godot {}", want[i]);
    }
}

#[test]
fn free_body_matches_godot_per_tick_and_free_running() {
    let Some(d) = load() else { return };
    let r1 = &d["r1"];
    let dt = f(&d["dt"]);
    let gravity = d["gravity"].as_f64().unwrap() as f32;
    let rows = r1["rows"].as_array().unwrap();
    let actions = r1["actions"].as_array().unwrap();
    let (mut w, id) = body_world(r1, gravity);
    for t in 0..actions.len() {
        restore(&mut w, id, &rows[t]);
        for a in actions[t].as_array().unwrap() {
            apply(&mut w, id, a);
        }
        w.step(dt);
        check_state(&w, id, &rows[t + 1], 1e-5, &format!("tick {t}"));
    }
    let (mut w, id) = body_world(r1, gravity);
    restore(&mut w, id, &rows[0]);
    for t in 0..actions.len() {
        for a in actions[t].as_array().unwrap() {
            apply(&mut w, id, a);
        }
        w.step(dt);
    }
    check_state(&w, id, &rows[actions.len()], 1e-3, "free run");
}

#[test]
fn inverse_inertia_matches_godot() {
    let Some(d) = load() else { return };
    let r1 = &d["r1"];
    let (mut w, id) = body_world(r1, 9.8);
    restore(&mut w, id, &r1["rows"][0]);
    let m = w.world.mass_state(id);
    let want = &r1["mass_state"];
    assert!(close(m.inv_mass, f(&want["inv_mass"]), 1e-6));
    let local = v3(&want["inv_inertia"]);
    for i in 0..3 {
        assert!(close(m.inv_inertia_local[i], local[i], 1e-6), "local {i}: {} vs {}", m.inv_inertia_local[i], local[i]);
    }
    for r in 0..3 {
        for c in 0..3 {
            let g = m.inv_inertia_world[r][c];
            let e = f(&want["inv_inertia_tensor"][r * 3 + c]);
            assert!((g - e).abs() <= 1e-6 * (1.0 + local.iter().fold(0.0f32, |a, b| a.max(*b))), "tensor [{r}][{c}]: {g} vs {e}");
        }
    }
}

#[test]
fn wheel_rays_hit_hafren_tiles_like_godot() {
    let Some(d) = load() else { return };
    let r2 = &d["r2"];
    let mut w = GodotWorld::new();
    for t in r2["tiles"].as_array().unwrap() {
        let n = t["n"].as_u64().unwrap() as u32;
        let samples: Vec<f32> = t["samples"].as_array().unwrap().iter().map(f).collect();
        let s = f(&t["stride"]);
        let shape = Shape::height_map_godot(&samples, n, n).scaled([s, 1.0, s]);
        w.add_static(&shape, v3(&t["pos"]), 1, 1);
    }
    let rays = r2["rays"].as_array().unwrap();
    let mut hits = 0;
    for (i, r) in rays.iter().enumerate() {
        let got = w.world.cast_ray(v3(&r["from"]), v3(&r["to"]), 1, None);
        assert_eq!(got.is_some(), r["hit"].as_bool().unwrap(), "ray {i}: hit/miss differs");
        if let Some(h) = got {
            hits += 1;
            let (p, n) = (v3(&r["point"]), v3(&r["normal"]));
            for k in 0..3 {
                assert!((h.point[k] - p[k]).abs() <= 1e-5 * (1.0 + p[k].abs()), "ray {i} point {k}: {} vs {}", h.point[k], p[k]);
                assert!((h.normal[k] - n[k]).abs() <= 1e-5, "ray {i} normal {k}: {} vs {}", h.normal[k], n[k]);
            }
        }
    }
    assert!(hits > rays.len() / 4, "probe rays barely hit anything ({hits}/{})", rays.len());
}
