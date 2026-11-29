//! Ground-cover tuft placements and tuft meshes of build/neutral/level_geometry.tapn rebuilt from the Hafren level JSON.

use assets::bake::LevelBake;
use assets::geometry::Geometry;
use level::Bake;
use std::path::PathBuf;
use terrain::cover::decode_cover;
use terrain::placement::{build_far_bush, build_tuft, placements};

const TILE_M: f32 = 32.0;
const HEIGHT_SLACK_M: f32 = 2.0;
const MESH_TOL: f32 = 1e-4;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn inputs() -> Option<(Geometry, Bake, serde_json::Value)> {
    let geometry_file = root().join("build/neutral/level_geometry.tapn");
    let bake_file = root().join("tools/levels/hafren_5km.bake.bin");
    let json_file = root().join("tools/levels/hafren_5km.json");
    for f in [&geometry_file, &bake_file, &json_file] {
        if !f.is_file() {
            assert!(!parity::required(), "{} is missing", f.display());
            return None;
        }
    }
    let geometry = Geometry::load(&std::fs::read(geometry_file).unwrap()).unwrap();
    let bake = Bake::new(LevelBake::load(&std::fs::read(bake_file).unwrap()).unwrap());
    let level = serde_json::from_slice(&std::fs::read(json_file).unwrap()).unwrap();
    Some((geometry, bake, level))
}

#[test]
fn tuft_placements_match_the_game() {
    let Some((geometry, bake, level)) = inputs() else { return };
    let cov = decode_cover(&level);
    let grid = bake.raw.size as i64;
    let height = |x: f64, z: f64| bake.height(x, z);
    let mut bad = Vec::new();
    for (i, layer) in geometry.cover.iter().enumerate() {
        let pos = [layer.tile[0] as f32 * TILE_M, layer.tile[1] as f32 * TILE_M];
        let placed = placements(&cov, grid, &level["coverKinds"], [0.0, 0.0], 1.0, &height, 1.0, Some((pos, [pos[0] + TILE_M, pos[1] + TILE_M])));
        let lists = if layer.far { &placed.far } else { &placed.near };
        let Some((_, got)) = lists.iter().find(|(k, _)| *k == layer.layer) else {
            bad.push(format!("cover {i} tile {:?} layer {} far {}: Rust placed none", layer.tile, layer.layer, layer.far));
            continue;
        };
        let want = &layer.data;
        if got.len() != want.len() {
            bad.push(format!("cover {i} tile {:?} layer {}: {} floats vs {}", layer.tile, layer.layer, got.len() / 12, want.len() / 12));
            continue;
        }
        for (k, (g, w)) in got.iter().zip(want).enumerate() {
            let is_height = k % 12 == 7;
            let ok = if is_height { (g - w).abs() <= HEIGHT_SLACK_M } else { g.to_bits() == w.to_bits() };
            if !ok {
                bad.push(format!("cover {i} tile {:?} layer {} far {} float {k}: rust {g} vs godot {w}", layer.tile, layer.layer, layer.far));
                break;
            }
        }
    }
    assert!(bad.is_empty(), "{} of {} cover layers differ:\n{}", bad.len(), geometry.cover.len(), bad.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
}

fn close(got: &[f32], want: &[f32]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g - w).abs() <= MESH_TOL * (1.0 + w.abs()))
}

#[test]
fn tuft_meshes_match_the_game() {
    let Some((geometry, _, level)) = inputs() else { return };
    let mut bad = Vec::new();
    for (i, t) in geometry.tufts.iter().enumerate() {
        let (id, at) = t.layer.split_once(':').unwrap();
        let recipe = &level["coverKinds"][id][at.parse::<usize>().unwrap()][0];
        let mesh = if t.far { build_far_bush(recipe) } else { build_tuft(1, recipe) };
        let flat2 = |v: &[[f32; 2]]| v.iter().flatten().copied().collect::<Vec<f32>>();
        let flat3 = |v: &[[f32; 3]]| v.iter().flatten().copied().collect::<Vec<f32>>();
        let flat4 = |v: &[[f32; 4]]| v.iter().flatten().copied().collect::<Vec<f32>>();
        for (name, got) in [("vertex", flat3(&mesh.pos)), ("color", flat4(&mesh.col)), ("normal", flat3(&mesh.nrm)), ("uv", flat2(&mesh.uv))] {
            if !t.arrays.iter().any(|a| a == name) {
                if !got.is_empty() {
                    bad.push(format!("tuft {i} ({} far {}): {name} present in Rust only", t.layer, t.far));
                }
                continue;
            }
            if !close(&got, &geometry.tuft_floats(i, name)) {
                bad.push(format!("tuft {i} ({} far {}): {name} differs", t.layer, t.far));
            }
        }
        if mesh.idx != geometry.tuft_indices(i) {
            bad.push(format!("tuft {i} ({} far {}): indices differ", t.layer, t.far));
        }
    }
    assert!(bad.is_empty(), "{} of {} tuft meshes differ:\n{}", bad.len(), geometry.tufts.len(), bad.join("\n"));
}
