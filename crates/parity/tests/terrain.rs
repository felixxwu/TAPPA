//! Every ground chunk variant of build/neutral/level_geometry.tapn rebuilt from the Hafren bake and level JSON, array by array, bit for bit.

use assets::bake::LevelBake;
use assets::geometry::Geometry;
use level::Bake;
use std::path::PathBuf;
use terrain::{indices_for, Level, Settings, Terrain, Tuning};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn first_difference(got: &[f32], want: &[f32]) -> Option<usize> {
    if got.len() != want.len() {
        return Some(got.len().min(want.len()));
    }
    got.iter().zip(want).position(|(a, b)| a.to_bits() != b.to_bits())
}

fn flat<const N: usize>(rows: &[[f32; N]]) -> Vec<f32> {
    rows.iter().flatten().copied().collect()
}

#[test]
fn chunk_arrays_match_the_game_bit_for_bit() {
    let geometry_file = root().join("build/neutral/level_geometry.tapn");
    let bake_file = root().join("tools/levels/hafren_5km.bake.bin");
    let json_file = root().join("tools/levels/hafren_5km.json");
    for f in [&geometry_file, &bake_file, &json_file] {
        if !f.is_file() {
            assert!(!parity::required(), "{} is missing", f.display());
            return;
        }
    }
    let geometry = Geometry::load(&std::fs::read(geometry_file).unwrap()).unwrap();
    let bake = Bake::new(LevelBake::load(&std::fs::read(bake_file).unwrap()).unwrap());
    let level: serde_json::Value = serde_json::from_slice(&std::fs::read(json_file).unwrap()).unwrap();
    let terrain = Terrain::new(bake, &level, Settings::default(), Tuning::default());

    let mut bad = Vec::new();
    for (i, c) in geometry.chunks.iter().enumerate() {
        let kind = Level::from_index(c.level).expect("chunk level");
        let job = terrain.job(kind, c.coord);
        assert_eq!(job.n as i64, c.n, "chunk {i}: vertices per side");
        let built = terrain.build(&job, c.mask);
        let a = &built.arrays;
        for (name, got, want) in [
            ("vertex", flat(&a.verts), &c.vertex),
            ("color", flat(&a.colors), &c.color),
            ("uv", flat(&a.uvs), &c.uv),
            ("uv2", flat(&a.uv2s), &c.uv2),
        ] {
            if let Some(at) = first_difference(&got, want) {
                bad.push(format!(
                    "chunk {i} (level {} coord {:?} mask {}) {name} differs at float {at}: rust {:?} vs godot {:?}",
                    c.level,
                    c.coord,
                    c.mask,
                    got.get(at),
                    want.get(at)
                ));
            }
        }
    }
    for (n, want) in &geometry.indices {
        assert_eq!(&indices_for(*n as usize), want, "index list for n = {n}");
    }
    assert!(bad.is_empty(), "{} of {} chunk arrays differ; first: {:#?}", bad.len(), geometry.chunks.len(), &bad[..bad.len().min(8)]);
    println!("terrain: {} chunk variants identical", geometry.chunks.len());
}
