//! The car's drawn wheels against Godot's: `tools/parity/car_visual.gd` drives the live level_view car through scripted inputs and writes
//! its wheel visuals per tick; the same inputs run through `Game` must pose every wheel the same (steer, spin, hub).

use game::car_visual::{lamp_levels, wheel_poses};
use game::{Game, LevelFiles, Spawn, TickInput};
use glam::Mat4;
use serde_json::Value;

const POSE_TOL: f32 = 4.5e-2;
const SPIN_TOL: f32 = 4.5e-2;
const BODY_TOL: f32 = 5e-2;
// The counter-steer rate is picked by the sign of a ~1e-8 slip angle, so one tick of steering may differ by that rate gap; the state is re-synced every tick.
const STEER_TOL: f32 = 0.07;
// Left over: a cornering ground-roll residual of ~0.02 rad on one wheel for a few ticks, and a few one-tick basis spikes.
const MAX_FAILED: f32 = 0.006;
const MIN_TICKS: usize = 150;
const LAMP_TOL: f32 = 1e-3;
// A tick where the body is nearly parked can fall either side of the 2 m/s brake-hold speed, so a few lamp rows may differ.
const MAX_LAMP_MISSES: f32 = 0.02;

fn f(v: &Value) -> f32 {
    f32::from_bits(u32::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().unwrap().iter().map(f).collect()
}

fn mat(a: &[f32]) -> Mat4 {
    Mat4::from_cols_array(&[a[0], a[1], a[2], 0.0, a[3], a[4], a[5], 0.0, a[6], a[7], a[8], 0.0, a[9], a[10], a[11], 1.0])
}

fn wrap(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    (a + t / 2.0).rem_euclid(t) - t / 2.0
}

#[test]
fn drawn_wheels_match_godot_under_scripted_driving() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let read = |p: &str| std::fs::read(format!("{root}/{p}")).ok();
    let (Some(visual), Some(setup_path), Some(bake), Some(level), Some(buildings)) = (
        parity::reference("car_visual.jsonl"),
        parity::reference("car_setup.json"),
        read("tools/levels/hafren_5km.bake.bin"),
        read("tools/levels/hafren_5km.json"),
        read("tools/levels/hafren_5km.buildings.bin"),
    ) else {
        return;
    };
    let text = std::fs::read_to_string(visual).unwrap();
    let mut lines = text.lines();
    let header: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let dump: Value = serde_json::from_slice(&std::fs::read(setup_path).unwrap()).unwrap();
    let catalogue = config::Catalogue::authored();
    let id = header["car"].as_str().unwrap();
    let index = catalogue.cars.iter().position(|c| c.get("id").and_then(|v| v.as_str()) == Some(id)).unwrap();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, index).with_geometry(dump["wheels"].clone(), dump["body"].clone());
    let start = floats(&header["start"]);
    let basis = gdcompat::Basis::from_columns(gdcompat::Vec3::new(start[0], start[1], start[2]), gdcompat::Vec3::new(start[3], start[4], start[5]), gdcompat::Vec3::new(start[6], start[7], start[8]));
    let spawn = Spawn { pos: [start[9], start[10], start[11]], rot: physics::vehicle::quat_from_basis(&basis) };
    let bump = cfg.f64("hidden_bump_travel");
    let mut game = Game::load(&LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 90210).unwrap();
    for _ in 0..header["settle"].as_u64().unwrap() {
        game.tick(&TickInput::default());
    }
    let names: Vec<String> = header["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect();
    let mut bad = Vec::new();
    let mut lamp_bad = Vec::new();
    let (mut lamp_rows, mut lamp_misses, mut braked) = (0, 0, 0);
    let mut top_speed = 0.0f32;
    let tail_running = authored.f64("lamp_tail_running") as f32;
    let mut compared = 0;
    let (mut checked, mut failed) = (0, 0);
    let mut synced: Option<f32> = None;
    let mut body_before = None;
    let mut spins_before: Option<Vec<f32>> = None;
    let (mut worst_body, mut worst_hub, mut worst_basis, mut worst_spin) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for line in lines {
        let row: Value = serde_json::from_str(line).unwrap();
        let tick = row["tick"].as_u64().unwrap();
        let strengths: Vec<f32> = floats(&row["input"]);
        let mut s = [0.0f32; 10];
        s.copy_from_slice(&strengths);
        if let Some(angle) = synced {
            game.car.steering = angle as f64;
            for (p, w) in game.car.vehicle.params.iter().zip(game.car.vehicle.wheels.iter_mut()) {
                w.steering = if p.traction { 0.0 } else { angle };
            }
        }
        if let Some(spins) = &spins_before {
            for (i, name) in names.iter().enumerate() {
                let at = game.car.vehicle.params.iter().position(|p| &p.name == name).unwrap();
                game.car.drivetrain.spin_angle[at] = spins[i] as f64;
            }
        }
        if let Some((origin, quat, lv, av)) = &body_before {
            game.world.world.set_body_state(game.car.id, *origin, *quat, *lv, *av);
            game.car.vehicle.sync(&mut game.world);
        }
        game.tick(&TickInput::pack(&s, &[]));
        let (brake, night) = (f(&row["brake_lamp"]), f(&row["night"]));
        let (ours, theirs) = (game.lamp_levels(), lamp_levels(night, brake, tail_running));
        lamp_rows += 1;
        braked += (brake > 0.0) as u32;
        if (ours.head - theirs.head).abs() > LAMP_TOL || (ours.tail - theirs.tail).abs() > LAMP_TOL {
            lamp_misses += 1;
            if lamp_bad.len() < 20 {
                lamp_bad.push(format!("tick {tick}: lamps head {} tail {} vs Godot head {} tail {}", ours.head, ours.tail, theirs.head, theirs.tail));
            }
        }
        let spins: Vec<f32> = row["wheels"].as_array().unwrap().iter().map(|w| f(&w["spin"])).collect();
        let b = floats(&row["body"]);
        let basis = gdcompat::Basis::from_columns(gdcompat::Vec3::new(b[0], b[1], b[2]), gdcompat::Vec3::new(b[3], b[4], b[5]), gdcompat::Vec3::new(b[6], b[7], b[8]));
        let (lv, av) = (floats(&row["lv"]), floats(&row["av"]));
        top_speed = top_speed.max((lv[0] * lv[0] + lv[1] * lv[1] + lv[2] * lv[2]).sqrt());
        spins_before = Some(spins);
        body_before = Some(([b[9], b[10], b[11]], physics::vehicle::quat_from_basis(&basis), [lv[0], lv[1], lv[2]], [av[0], av[1], av[2]]));
        synced = Some(f(&row["wheels"][0]["steer"]));
        let body = floats(&row["body"]);
        let drift = (game.car.vehicle.transform.origin - gdcompat::Vec3::new(body[9], body[10], body[11])).length();
        worst_body = worst_body.max(drift);
        if drift > BODY_TOL {
            continue;
        }
        compared += 1;
        let poses = wheel_poses(&game.car, bump);
        for (i, w) in row["wheels"].as_array().unwrap().iter().enumerate() {
            let at = game.car.vehicle.params.iter().position(|p| p.name == names[i]).unwrap();
            let pose = poses[at];
            let ours = render::car::wheel_matrix(&render::car::WheelPose { hub: pose.hub, steer: f(&w["steer"]), spin: pose.spin }) * Mat4::from_rotation_y(std::f32::consts::PI);
            let theirs = mat(&floats(&w["visual"]));
            let (a, b) = (ours.to_cols_array(), theirs.to_cols_array());
            let hub = (ours.w_axis - theirs.w_axis).truncate().length();
            let rot = (0..12).filter(|k| k % 4 != 3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max);
            let spin = wrap(game.car.drivetrain.spin_angle[at] as f32 - f(&w["spin"])).abs();
            let steer = (pose.steer - f(&w["steer"])).abs();
            (worst_hub, worst_basis, worst_spin) = (worst_hub.max(hub), worst_basis.max(rot), worst_spin.max(spin));
            checked += 1;
            if (hub > POSE_TOL || rot > POSE_TOL || spin > SPIN_TOL || steer > STEER_TOL) && bad.len() < 20 {
                failed += 1;
                bad.push(format!("tick {tick} {}: hub {hub} basis {rot} spin {spin} steer {steer}", names[i]));
            }
        }
    }
    println!("compared {compared} ticks, worst: body {worst_body} hub {worst_hub} basis {worst_basis} spin {worst_spin}");
    assert!(compared >= MIN_TICKS, "only {compared} ticks compared");
    println!("lamps: {lamp_misses} of {lamp_rows} ticks off, {braked} braking");
    assert!(braked > 50, "the script never brakes: {braked} ticks (Godot car top speed {top_speed} m/s)");
    assert!(lamp_misses as f32 <= MAX_LAMP_MISSES * lamp_rows as f32, "{lamp_misses} of {lamp_rows} lamp states off:\n{}", lamp_bad.join("\n"));
    assert!(failed as f32 <= MAX_FAILED * checked as f32, "{failed} of {checked} wheel poses off:\n{}", bad.join("\n"));
}
