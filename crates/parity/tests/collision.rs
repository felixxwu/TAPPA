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

    let (mut tree_shapes, mut fence_shapes) = (0, 0);
    let mut other: std::collections::BTreeMap<String, usize> = Default::default();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        for body in row["bodies"].as_array().unwrap() {
            let name = body["name"].as_str().unwrap();
            let leaf = name.rsplit('/').next().unwrap();
            let shapes = body["shapes"].as_array().unwrap();
            if leaf == "Collision" {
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
    eprintln!("compared {tree_shapes} tree boxes and {fence_shapes} fence boxes; not yet built in Rust: {other:?}");
}
