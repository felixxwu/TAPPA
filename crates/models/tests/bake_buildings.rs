use assets::buildings::{parse_bin, Building};
use std::path::{Path, PathBuf};
use std::process::Command;

const REBAKE: &str = "run: cargo run -p models --release --bin bake_buildings tools/levels/hafren_5km.json";

fn levels() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/levels")
}

fn entries(path: PathBuf) -> Vec<Building> {
    parse_bin(&std::fs::read(path).unwrap()).unwrap()
}

fn atlas(path: PathBuf) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(std::fs::read(path).unwrap())).read_info().unwrap();
    let mut px = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut px).unwrap();
    (info.width, info.height, px)
}

fn differs(a: &[f32], b: &[f32], rounding: f32) -> bool {
    a.len() != b.len() || a.iter().zip(b).any(|(a, b)| (a - b).abs() > rounding)
}

#[test]
fn bake_without_a_level_path_prints_usage_and_fails() {
    let out = Command::new(env!("CARGO_BIN_EXE_bake_buildings")).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage: bake_buildings"));
}

#[test]
fn the_committed_buildings_and_atlas_are_what_the_generators_make_now() {
    let dir = std::env::temp_dir().join(format!("tappa_buildings_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_bake_buildings")).arg(levels().join("hafren_5km.json")).arg(&dir).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let (fresh, fresh_atlas) = (entries(dir.join("hafren_5km.buildings.bin")), atlas(dir.join("buildings_atlas.png")));
    std::fs::remove_dir_all(&dir).unwrap();

    let committed = entries(levels().join("hafren_5km.buildings.bin"));
    assert_eq!(fresh.len(), committed.len(), "the buildings bin is stale; {REBAKE}");
    for (i, (f, c)) in fresh.iter().zip(&committed).enumerate() {
        let moved = differs(&f.p, &c.p, 0.0021) || differs(&f.n, &c.n, 0.0021) || differs(&f.c, &c.c, 0.0021) || differs(&f.uv, &c.uv, 1e-5);
        assert!(f.head == c.head && !moved, "entry {i} of the buildings bin is stale; {REBAKE}");
    }

    let (w, h, px) = atlas(levels().join("buildings_atlas.png"));
    assert_eq!((fresh_atlas.0, fresh_atlas.1), (w, h), "the atlas is stale; {REBAKE}");
    let stale = fresh_atlas.2.chunks(4).zip(px.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2)).count();
    assert_eq!(stale, 0, "{stale} atlas pixels are stale; {REBAKE}");
}

#[test]
fn every_building_is_lit_from_the_same_side_of_the_world_whichever_way_it_faces() {
    let houses: Vec<Building> = entries(levels().join("hafren_5km.buildings.bin")).into_iter().filter(|b| b.head["kind"].is_null()).collect();
    assert!(!houses.is_empty());
    for b in houses {
        let (s, c) = b.head["rot"].as_f64().unwrap().sin_cos();
        for (n, col) in b.n.chunks(3).zip(b.c.chunks(3)) {
            let [x, y, z] = [n[0] as f64, n[1] as f64, n[2] as f64];
            let want = models::sunlight([x * c - z * s, y, x * s + z * c]);
            assert!((col[0] as f64 - want).abs() < 0.0021, "a wall of the building at {}, {} has light {}, not {want}", b.head["x"], b.head["z"], col[0]);
        }
    }
}
