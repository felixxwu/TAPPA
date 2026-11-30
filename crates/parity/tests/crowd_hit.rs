//! The roadside crowds against Godot's: `tools/parity/crowd_hit.gd` drives the live level_view car at a spectator group and then far away,
//! and writes every live group index plus the target group's members and ragdolls per tick. The same car poses fed through `Game` must keep
//! the same groups alive, place and steer the same members, knock the same ones on the same ticks and fling them to about the same places.

use game::{Game, LevelFiles, Spawn, TickInput};
use physics::vehicle::quat_from_basis;
use serde_json::Value;

const POS_TOL: f32 = 2e-3;
const YAW_TOL: f32 = 2e-3;
const FLIGHT_TOL: f32 = 0.02;
const FLIGHT_TICKS: u64 = 30;
const TUMBLE_TOL: f32 = 1.0;

fn f(v: &Value) -> f32 {
    f32::from_bits(u32::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().unwrap().iter().map(f).collect()
}

fn basis(a: &[f32]) -> gdcompat::Basis {
    gdcompat::Basis::from_columns(gdcompat::Vec3::new(a[0], a[1], a[2]), gdcompat::Vec3::new(a[3], a[4], a[5]), gdcompat::Vec3::new(a[6], a[7], a[8]))
}

#[test]
fn crowd_matches_godot_through_a_hit_and_a_departure() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let read = |p: &str| std::fs::read(format!("{root}/{p}")).ok();
    let (Some(rows), Some(setup_path), Some(bake), Some(level), Some(buildings)) = (
        parity::reference("crowd_hit.jsonl"),
        parity::reference("car_setup.json"),
        read("tools/levels/hafren_5km.bake.bin"),
        read("tools/levels/hafren_5km.json"),
        read("tools/levels/hafren_5km.buildings.bin"),
    ) else {
        return;
    };
    let text = std::fs::read_to_string(rows).unwrap();
    let mut lines = text.lines();
    let header: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let dump: Value = serde_json::from_slice(&std::fs::read(setup_path).unwrap()).unwrap();
    let catalogue = config::Catalogue::authored();
    let id = header["car"].as_str().unwrap();
    let index = catalogue.cars.iter().position(|c| c.get("id").and_then(|v| v.as_str()) == Some(id)).unwrap();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, index).with_geometry(dump["wheels"].clone(), dump["body"].clone());
    let start = floats(&header["start"]["t"]);
    let spawn = Spawn { pos: [start[9], start[10], start[11]], rot: quat_from_basis(&basis(&start)) };
    let mut game = Game::load(&LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg.clone(), &car, spawn, 90210).unwrap();
    let models = read("build/neutral/models/spectators/spectators.glb.tapn");
    let Some(models) = models else { return };
    game.spectators.as_mut().unwrap().set_models(game::spectators::Models::from_neutral(&models).unwrap(), &cfg);
    let target = header["group"].as_u64().unwrap() as usize;
    assert_eq!(game.spectators.as_ref().unwrap().defs.len() as u64, header["groups"].as_u64().unwrap());

    let feed = |game: &mut Game, c: &Value| {
        let t = floats(&c["t"]);
        let (v, w) = (floats(&c["v"]), floats(&c["w"]));
        game.world.world.set_body_state(game.car.id, [t[9], t[10], t[11]], quat_from_basis(&basis(&t)), [v[0], v[1], v[2]], [w[0], w[1], w[2]]);
        game.car.vehicle.sync(&mut game.world);
    };
    feed(&mut game, &header["start"]);
    {
        let pose = game::spectators::CarPose::of(&game.car);
        let streamer = game.streamer.as_ref().unwrap();
        game.spectators.as_mut().unwrap().restart(&pose, &cfg, &streamer.terrain.bake, &mut game.world);
    }

    let (mut worst_pos, mut worst_yaw, mut worst_body) = (0.0f32, 0.0f32, 0.0f32);
    let (mut group_ticks, mut knock_ticks, mut bodies_seen) = (0, 0, 0);
    let mut top_speed = 0.0f32;
    let mut bad = Vec::new();
    let mut born: Vec<u64> = Vec::new();
    let mut worst_flight = 0.0f32;
    let mut prev = header["start"].clone();
    for line in lines {
        let row: Value = serde_json::from_str(line).unwrap();
        let tick = row["tick"].as_u64().unwrap();
        if tick == header["hit_ticks"].as_u64().unwrap() {
            let zero = serde_json::json!(["00000000", "00000000", "00000000"]);
            prev = serde_json::json!({"t": header["away"], "v": zero, "w": zero});
        }
        feed(&mut game, &prev);
        game.tick(&TickInput::default());
        let v = floats(&row["car"]["v"]);
        top_speed = top_speed.max((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
        prev = row["car"].clone();
        let sp = game.spectators.as_ref().unwrap();
        let live: Vec<usize> = row["live"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
        let ours: Vec<usize> = sp.live.iter().map(|(i, _)| *i).collect();
        if live != ours {
            if bad.len() < 12 {
                bad.push(format!("tick {tick}: live groups {ours:?}, godot {live:?}"));
            }
            continue;
        }
        let Some(want) = row.get("pos") else {
            if sp.group(target).is_some() && bad.len() < 12 {
                bad.push(format!("tick {tick}: target group is alive here but not in godot"));
            }
            continue;
        };
        let Some(g) = sp.group(target) else {
            if bad.len() < 12 {
                bad.push(format!("tick {tick}: target group missing here"));
            }
            continue;
        };
        group_ticks += 1;
        let want = floats(want);
        let up: Vec<bool> = row["up"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() != 0).collect();
        let yaw = floats(&row["yaw"]);
        if want.len() != g.group.pos.len() * 2 || up != g.group.upright {
            if bad.len() < 12 {
                bad.push(format!("tick {tick}: members {} upright {:?} vs godot {} {:?}", g.group.pos.len(), g.group.upright.iter().filter(|u| **u).count(), want.len() / 2, up.iter().filter(|u| **u).count()));
            }
            continue;
        }
        for k in 0..g.group.pos.len() {
            let d = (g.group.pos[k].x - want[k * 2]).abs().max((g.group.pos[k].y - want[k * 2 + 1]).abs());
            worst_pos = worst_pos.max(d);
            if g.group.upright[k] {
                let dy = (g.group.yaw[k] - yaw[k]).abs();
                worst_yaw = worst_yaw.max(dy);
                if (d > POS_TOL || dy > YAW_TOL) && bad.len() < 12 {
                    bad.push(format!("tick {tick} member {k}: pos off {d}, yaw off {dy}"));
                }
            }
        }
        let theirs = row["bodies"].as_array().unwrap();
        if theirs.len() != g.bodies.len() {
            if bad.len() < 12 {
                bad.push(format!("tick {tick}: {} ragdolls, godot {}", g.bodies.len(), theirs.len()));
            }
            continue;
        }
        if !theirs.is_empty() {
            knock_ticks += 1;
        }
        let poses = sp.fallen(&game.world);
        for (k, b) in theirs.iter().enumerate() {
            if born.len() <= k {
                born.push(tick);
            }
            let t = floats(b);
            let p = poses[k].1.pos;
            let d = ((p[0] - t[9]).powi(2) + (p[1] - t[10]).powi(2) + (p[2] - t[11]).powi(2)).sqrt();
            worst_body = worst_body.max(d);
            bodies_seen += 1;
            let flying = tick - born[k] < FLIGHT_TICKS;
            if flying {
                worst_flight = worst_flight.max(d);
            }
            if d > if flying { FLIGHT_TOL } else { TUMBLE_TOL } && bad.len() < 12 {
                bad.push(format!("tick {tick} ragdoll {k} (age {}): {d} m from godot", tick - born[k]));
            }
        }
    }
    println!("crowd_hit: {group_ticks} ticks with the group, {knock_ticks} with ragdolls ({bodies_seen} poses); worst pos {worst_pos} yaw {worst_yaw} ragdoll in flight {worst_flight}, after {worst_body}");
    assert!(group_ticks > 100, "the target group was alive for only {group_ticks} ticks");
    assert!(knock_ticks > 0, "the car knocked nobody down; the export never hit the group (Godot car top speed {top_speed} m/s)");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
