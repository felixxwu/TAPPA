//! The car port against the recorded Hafren drive: restore each golden row, run one Rust tick, compare the next row.

use assets::bake::LevelBake;
use level::Bake;
use physics::bushes::{BushField, BushParams, Bushes};
use physics::car::{Car, CarInput};
use physics::restore::restore_car;
use physics::world::GodotWorld;
use physics::static_world::{Fences, TreeParams, Trees};
use physics::Shape;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use terrain::cover::{bush_spots, decode_cover, COVER_TILE};
use terrain::{Level, Settings, Terrain, Tuning};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn tol(path: &str, want: f64) -> f64 {
    let ulps = want.abs() * 2.4e-7;
    base_tol(path).max(if path.contains("origin") || path.contains("contact_point") || path.contains("position") { ulps } else { 0.0 })
}

fn base_tol(path: &str) -> f64 {
    let last = path.rsplit('.').next().unwrap();
    let last = last.split('[').next().unwrap();
    if path == ".drivetrain.engine.omega" {
        1e-2
    } else if path.contains("drivetrain") && path.contains("omega") {
        1e-3
    } else {
        match last {
            "origin" => 1e-4,
            "basis" => 1e-5,
            "linear_velocity" | "angular_velocity" | "contact_point" => 1e-4,
            "position" => 5e-4,
            "contact_normal" => 1e-5,
            _ => 1e-6,
        }
    }
}

fn compare(path: &str, got: &Value, want: &Value, out: &mut Vec<(String, f64, String, f64)>) {
    match (got, want) {
        (Value::Object(g), Value::Object(w)) => {
            for (k, wv) in w {
                match g.get(k) {
                    Some(gv) => compare(&format!("{path}.{k}"), gv, wv, out),
                    None => out.push((format!("{path}.{k}"), f64::INFINITY, "missing from rust".into(), 0.0)),
                }
            }
        }
        (Value::Array(g), Value::Array(w)) => {
            if g.len() != w.len() {
                out.push((path.to_string(), f64::INFINITY, format!("len {} vs {}", g.len(), w.len()), 0.0));
            }
            for (i, (gv, wv)) in g.iter().zip(w).enumerate() {
                compare(&format!("{path}[{i}]"), gv, wv, out);
            }
        }
        (Value::Number(g), Value::Number(w)) => {
            if g.is_f64() || w.is_f64() {
                let (a, b) = (g.as_f64().unwrap(), w.as_f64().unwrap());
                let d = (a - b).abs();
                let scale = if path.contains("drivetrain") || path.contains("damage") || path.ends_with("steering") || path.contains("_hold") || path.ends_with("mass") { b.abs().max(1.0) } else { 1.0 };
                out.push((path.to_string(), d / scale, format!("rust {a} vs godot {b}"), b));
            } else if g != w {
                out.push((path.to_string(), f64::INFINITY, format!("rust {g} vs godot {w}"), 0.0));
            }
        }
        _ => {
            if got != want {
                out.push((path.to_string(), f64::INFINITY, format!("rust {got} vs godot {want}"), 0.0));
            }
        }
    }
}

fn family(path: &str) -> String {
    let mut s = String::new();
    let mut skip = false;
    for c in path.chars() {
        match c {
            '[' => skip = true,
            ']' => skip = false,
            _ if !skip => s.push(c),
            _ => {}
        }
    }
    s
}

struct Tiles {
    levels: HashMap<[i64; 2], i64>,
    installed: HashMap<[i64; 2], (i64, u32)>,
}

impl Tiles {
    fn ensure(&mut self, gw: &mut GodotWorld, terrain: &Terrain, t: [i64; 2]) {
        let want = *self.levels.get(&t).unwrap_or(&0);
        if self.installed.get(&t).is_some_and(|(l, _)| *l == want) {
            return;
        }
        if let Some((_, id)) = self.installed.remove(&t) {
            gw.remove(id);
        }
        let level = if want == 1 { Level::Mid } else { Level::Near };
        let c = terrain.collision_tile(t, level);
        let shape = Shape::height_map_godot(&c.samples, c.n as u32, c.n as u32).scaled([c.stride as f32, 1.0, c.stride as f32]);
        let id = gw.add_static(&shape, c.position, 1, 1);
        self.installed.insert(t, (want, id));
    }
}

fn tile_of(x: f64) -> i64 {
    (x / 24.0).floor() as i64
}

#[test]
fn car_step_matches_godot() {
    let golden_file = root().join("goldens/car_step.jsonl.gz");
    let bake_file = root().join("tools/levels/hafren_5km.bake.bin");
    let json_file = root().join("tools/levels/hafren_5km.json");
    let (Some(setup_p), Some(drive_p)) = (parity::reference("car_setup.json"), parity::reference("drive.jsonl")) else { return };
    for f in [&golden_file, &bake_file, &json_file] {
        if !f.is_file() {
            assert!(!parity::required(), "{} is missing", f.display());
            return;
        }
    }
    let setup: Value = serde_json::from_slice(&std::fs::read(setup_p).unwrap()).unwrap();
    let text = String::from_utf8(std::process::Command::new("gzip").arg("-dc").arg(&golden_file).output().unwrap().stdout).unwrap();
    let rows: Vec<Value> = text.lines().skip(1).map(|l| serde_json::from_str(l).unwrap()).collect();
    let drive: Vec<Value> = std::fs::read_to_string(drive_p).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let bake = Bake::new(LevelBake::load(&std::fs::read(bake_file).unwrap()).unwrap());
    let level: Value = serde_json::from_slice(&std::fs::read(json_file).unwrap()).unwrap();
    let terrain = Terrain::new(bake, &level, Settings::default(), Tuning::default());

    let mut gw = GodotWorld::new();
    let first = &rows[0]["snap"];
    let o = &first["origin"];
    let pos = [o[0].as_f64().unwrap() as f32, o[1].as_f64().unwrap() as f32, o[2].as_f64().unwrap() as f32];
    let mut car = Car::spawn(&mut gw, &setup, pos, [0.0, 0.0, 0.0, 1.0], 90210);
    let b = &terrain.bake.raw;
    let mut trees = Trees::new(b.tree_xf.clone(), b.tree_tile_first.clone(), b.tree_tile_n, b.size, TreeParams::from_config(&setup["config"]));
    let mut fences = Fences::new(level["fences"].as_array().map(|v| v.as_slice()).unwrap_or(&[]), &|x, z| terrain.bake.height(x, z), &|x, z| {
        let n = terrain.bake.road_nearest(x, z);
        (n[0], n[2])
    });
    let mut tiles = Tiles { levels: HashMap::new(), installed: HashMap::new() };
    let cover = decode_cover(&level);
    let mut bushes = Bushes::new(BushParams::from_config(&setup["config"]));

    let limit: usize = std::env::var("CAR_STEP_TICKS").ok().and_then(|v| v.parse().ok()).unwrap_or(rows.len() - 1);
    let mut max: BTreeMap<String, f64> = BTreeMap::new();
    let mut first_fail: Option<(usize, String, String)> = None;
    let mut fails = 0;
    for i in 0..limit.min(rows.len() - 1) {
        if let Some(d) = drive.get(i) {
            for (w, lvl) in d["wheels"].as_array().unwrap().iter().zip(d["tile_levels"].as_array().unwrap()) {
                let l = lvl.as_i64().unwrap();
                if l >= 0 && w["in_contact"].as_bool().unwrap() {
                    let cp = &w["cp"];
                    tiles.levels.insert([tile_of(cp[0].as_f64().unwrap()), tile_of(cp[2].as_f64().unwrap())], l);
                }
            }
        }
        let snap = &rows[i]["snap"];
        let org = &snap["origin"];
        let (cx, cz) = (tile_of(org[0].as_f64().unwrap()), tile_of(org[2].as_f64().unwrap()));
        for dx in -1..=1 {
            for dz in -1..=1 {
                tiles.ensure(&mut gw, &terrain, [cx + dx, cz + dz]);
            }
        }
        trees.update(&mut gw, org[0].as_f64().unwrap() as f32, org[2].as_f64().unwrap() as f32);
        fences.update(&mut gw, org[0].as_f64().unwrap() as f32, org[2].as_f64().unwrap() as f32);
        for dx in -1..=1 {
            for dz in -1..=1 {
                let t = [(org[0].as_f64().unwrap() / COVER_TILE).floor() as i64 + dx, (org[2].as_f64().unwrap() / COVER_TILE).floor() as i64 + dz];
                bushes.tiles.entry(t).or_insert_with(|| {
                    bush_spots(&cover, b.size as i64, &level["coverKinds"], t).into_iter().map(|(pts, r)| BushField::new(pts, r, &bushes.params)).collect()
                });
            }
        }
        restore_car(&mut car, &mut gw, snap);
        let mut a = [0.0f32; 11];
        for (k, v) in rows[i]["input"].as_array().unwrap().iter().enumerate() {
            a[k] = v.as_f64().unwrap() as f32;
        }
        car.tick(&mut gw, &CarInput(a), Some(&terrain.bake), Some(&mut trees), Some(&mut bushes));
        let got = car.snapshot(&gw);
        let mut diffs = Vec::new();
        compare("", &got, &rows[i + 1]["snap"], &mut diffs);
        // A tick whose step touched a solid body (Godot's next row lists its contacts) gets 10x tolerances.
        let scale = if rows[i + 1]["snap"]["last_contacts"].as_array().is_some_and(|c| !c.is_empty()) { 10.0 } else { 1.0 };
        for (path, d, msg, want) in diffs {
            let fam = family(&path);
            let m = max.entry(fam.clone()).or_insert(0.0);
            *m = m.max(d);
            if path.starts_with(".last_contacts") {
                continue;
            }
            let name = path.rsplit('.').next().unwrap();
            let bad = d > tol(&path, want) * scale || name == "_wind_id" && d.is_infinite();
            if bad {
                fails += 1;
                if first_fail.is_none() {
                    first_fail = Some((i, path, msg));
                }
            }
        }
    }
    eprintln!("max |delta| per field over {limit} ticks:");
    for (k, v) in &max {
        eprintln!("  {k:60} {v:e}");
    }
    if let Some((i, path, msg)) = first_fail {
        panic!("first failing tick {i} field {path}: {msg} ({fails} field failures in total)");
    }
}
