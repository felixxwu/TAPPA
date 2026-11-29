//! The static collision bodies Rust builds from the level data against the ones Godot's live level had at each sampled position.

use assets::bake::LevelBake;
use level::Bake;
use physics::static_world::{Fences, TreeParams, Trees};
use serde_json::Value;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn num(v: &Value) -> f32 {
    v.as_f64().unwrap() as f32
}

fn near(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol * (1.0 + b.abs())
}

fn quat_matrix(q: [f32; 4]) -> [f32; 9] {
    let [x, y, z, w] = q;
    [
        1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w),
        2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w),
        2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y),
    ]
}

/// The buildings, shops, log piles and edge wall the live level builds, from the same files.
#[test]
fn static_bodies_match_godot() {
    let Some(path) = parity::reference("collision.jsonl") else { return };
    let setup_p = parity::reference("car_setup.json");
    let bake_file = root().join("tools/levels/hafren_5km.bake.bin");
    let json_file = root().join("tools/levels/hafren_5km.json");
    for f in [&bake_file, &json_file] {
        if !f.is_file() {
            assert!(!parity::required(), "{} is missing", f.display());
            return;
        }
    }
    let Some(setup_p) = setup_p else { return };
    let setup: Value = serde_json::from_slice(&std::fs::read(setup_p).unwrap()).unwrap();
    let bake = Bake::new(LevelBake::load(&std::fs::read(bake_file).unwrap()).unwrap());
    let level: Value = serde_json::from_slice(&std::fs::read(json_file).unwrap()).unwrap();
    let b = &bake.raw;
    let params = TreeParams::from_config(&setup["config"]);
    let trees = Trees::new(b.tree_xf.clone(), b.tree_tile_first.clone(), b.tree_tile_n, b.size, params);
    let fences = Fences::new(level["fences"].as_array().map(|v| v.as_slice()).unwrap_or(&[]), &|x, z| bake.height(x, z), &|x, z| {
        let n = bake.road_nearest(x, z);
        (n[0], n[2])
    });

    let buildings_file = root().join("tools/levels/hafren_5km.buildings.bin");
    let scenery = if buildings_file.is_file() { game::world::scenery(&bake, &level, &std::fs::read(&buildings_file).unwrap()).unwrap() } else { Vec::new() };
    let mut scenery_shapes: std::collections::BTreeMap<String, usize> = Default::default();
    let (mut tree_shapes, mut fence_shapes) = (0, 0);
    let mut other: std::collections::BTreeMap<String, usize> = Default::default();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        for body in row["bodies"].as_array().unwrap() {
            let name = body["name"].as_str().unwrap();
            let leaf = name.rsplit('/').next().unwrap();
            let shapes = body["shapes"].as_array().unwrap();
            if let Some(kind) = body["kind"].as_str().filter(|k| !k.is_empty()) {
                for s in shapes {
                    let xf = &s["xf"];
                    let at = [num(&xf[9]), num(&xf[10]), num(&xf[11])];
                    let mine = scenery
                        .iter()
                        .filter(|b| b.kind.name() == kind)
                        .flat_map(|b| b.boxes.iter())
                        .find(|p| (p.center[0] - at[0]).abs() < 0.05 && (p.center[2] - at[2]).abs() < 0.05)
                        .unwrap_or_else(|| panic!("{kind} at {at:?} is not in the Rust level"));
                    assert!((mine.center[1] - at[1]).abs() < 0.5, "{kind} at {at:?}: godot y {} vs rust {}", at[1], mine.center[1]);
                    for a in 0..3 {
                        assert!(near(num(&s["data"][a]), mine.half[a], 1e-4), "{kind} at {at:?} half {a}: godot {} vs rust {}", num(&s["data"][a]), mine.half[a]);
                    }
                    let m = quat_matrix(mine.rot);
                    let order = [0, 3, 6, 1, 4, 7, 2, 5, 8];
                    for (k, &o) in order.iter().enumerate() {
                        assert!((num(&xf[k]) - m[o]).abs() < 1e-4, "{kind} at {at:?} basis {k}: godot {} vs rust {}", num(&xf[k]), m[o]);
                    }
                    *scenery_shapes.entry(kind.to_string()).or_default() += 1;
                }
            } else if leaf == "Collision" {
                let first = body["first"].as_u64().unwrap() as u32;
                for s in shapes {
                    let id = first + s["k"].as_u64().unwrap() as u32;
                    let c = trees.center(id);
                    let xf = &s["xf"];
                    for a in 0..3 {
                        assert!(near(num(&xf[9 + a]), c[a], 1e-5), "tree {id} centre {a}: godot {} vs rust {}", num(&xf[9 + a]), c[a]);
                    }
                    let half = [params.radius, params.height / 2.0, params.radius];
                    for a in 0..3 {
                        assert!(near(num(&s["data"][a]), half[a], 1e-5), "tree {id} half {a}");
                    }
                    tree_shapes += 1;
                }
            } else if let Some(key) = leaf.strip_prefix("Body").and_then(|k| k.split_once('_')).and_then(|(x, z)| Some((x.parse::<i32>().ok()?, z.parse::<i32>().ok()?))) {
                let chunk = fences.chunk(key);
                for s in shapes {
                    let k = s["k"].as_u64().unwrap() as usize;
                    let part = &chunk[k];
                    let xf = &s["xf"];
                    for a in 0..3 {
                        assert!(near(num(&xf[9 + a]), part.center[a], 1e-4), "fence {key:?}/{k} centre {a}: godot {} vs rust {}", num(&xf[9 + a]), part.center[a]);
                        assert!(near(num(&s["data"][a]), part.half[a], 1e-4), "fence {key:?}/{k} half {a}");
                    }
                    let yaw = 2.0 * part.rot[1].atan2(part.rot[3]);
                    assert!(near(num(&xf[0]), yaw.cos(), 1e-4) && near(num(&xf[6]), -yaw.sin(), 1e-4), "fence {key:?}/{k} yaw");
                    fence_shapes += 1;
                }
            } else if !leaf.starts_with('@') {
                *other.entry(leaf.to_string()).or_default() += shapes.len();
            }
        }
    }
    assert!(tree_shapes > 0 && fence_shapes > 0, "the export holds no trees ({tree_shapes}) or fences ({fence_shapes})");
    if buildings_file.is_file() {
        for kind in ["building", "shop", "log_pile"] {
            assert!(scenery_shapes.get(kind).copied().unwrap_or(0) > 0, "the export holds no {kind} to compare: {scenery_shapes:?}");
        }
    }
    eprintln!("compared {scenery_shapes:?} scenery boxes and {tree_shapes} tree boxes and {fence_shapes} fence boxes; not yet built in Rust: {other:?}");
}
