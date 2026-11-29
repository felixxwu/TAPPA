//! The level queries against what Godot computed at the same points (tools/parity/level_queries.gd) on the real Hafren bake.

use assets::bake::LevelBake;
use level::{Bake, Pose, FRAME_RANGE};
use std::path::PathBuf;

const ROW: usize = 33;

fn bake_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/levels/hafren_5km.bake.bin")
}

fn ulps(a: f64, b: f64) -> u32 {
    let (a, b) = (a as f32, b as f32);
    if a == b || (a.is_nan() && b.is_nan()) {
        return 0;
    }
    let ord = |v: f32| {
        let i = v.to_bits() as i32;
        if i < 0 { i32::MIN.wrapping_sub(i) } else { i }
    };
    ord(a).wrapping_sub(ord(b)).unsigned_abs()
}

struct Tally {
    worst: u32,
    off_by_one: usize,
    total: usize,
}

impl Tally {
    fn check(&mut self, what: &str, i: usize, got: f64, want: f64) {
        let u = ulps(got, want);
        self.total += 1;
        self.off_by_one += (u == 1) as usize;
        self.worst = self.worst.max(u);
        assert!(u <= 1, "{what} at sample {i}: rust {got} vs godot {want} ({u} ulp)");
    }
}

fn pose_values(p: &Pose) -> [f64; 12] {
    let mut out = [0.0; 12];
    for (k, v) in p.basis.iter().chain(std::iter::once(&p.origin)).flatten().enumerate() {
        out[k] = *v as f64;
    }
    out
}

#[test]
fn level_queries_match_godot() {
    let Some(path) = parity::reference("level_queries.bin") else { return };
    let bake_file = bake_path();
    if !bake_file.is_file() {
        assert!(!parity::required(), "{} is missing; run tools/fetch_bakes.sh", bake_file.display());
        return;
    }
    let bake = Bake::new(LevelBake::load(&std::fs::read(bake_file).unwrap()).unwrap());
    let raw = std::fs::read(path).unwrap();
    let f: Vec<f64> = raw.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
    let count = f[0] as usize;
    assert_eq!(f.len(), 1 + 12 + count * ROW);
    let mut t = Tally { worst: 0, off_by_one: 0, total: 0 };
    let h = |x: f64, z: f64| bake.height(x, z);

    let spawn = pose_values(&bake.spawn_pose(&h));
    for (k, want) in f[1..13].iter().enumerate() {
        t.check("spawn_pose", k, spawn[k], *want);
    }

    let half = bake.raw.size / 2.0;
    for i in 0..count {
        let r = &f[13 + i * ROW..13 + (i + 1) * ROW];
        let (x, z) = (r[0], r[1]);
        assert_eq!(bake.height(x, z).to_bits(), r[2].to_bits(), "height at sample {i}");
        let (ix, iz) = (((x + half) / bake.cell()).floor() as i64, ((z + half) / bake.cell()).floor() as i64);
        assert_eq!(bake.grid_height(ix, iz).to_bits(), r[3].to_bits(), "grid_height at sample {i}");

        let near = bake.road_nearest(x, z);
        let surface = bake.surface_at(x, z);
        let frame = bake.roads.road_frame(x, z);
        let (fx, fz) = (((x + half) / 2.0).floor() as i64, ((z + half) / 2.0).floor() as i64);
        let texel = bake.frame_texel(fx, fz);
        for k in 0..4 {
            t.check("road_nearest", i, near[k] as f64, r[4 + k]);
            t.check("road_frame", i, frame[k] as f64, r[12 + k]);
            t.check("frame_texel", i, texel[k] as f64, r[16 + k]);
        }
        t.check("surface_at.x", i, surface[0] as f64, r[8]);
        t.check("surface_at.y", i, surface[1] as f64, r[9]);
        t.check("patch_distance", i, bake.patch_distance(x, z), r[10]);
        assert_eq!(bake.nearest_sample(x, z) as f64, r[11], "nearest_sample at sample {i}");
        assert_eq!(bake.frame_tarmac(fx, fz).to_bits(), r[20].to_bits(), "frame_tarmac at sample {i}");

        let facing = if i % 2 == 0 { [1.0, 0.0, 0.0] } else { [-0.3, 0.0, 0.9] };
        let pose = pose_values(&bake.road_pose([x as f32, z as f32], facing, &h));
        for k in 0..12 {
            t.check("road_pose", i, pose[k], r[21 + k]);
        }
    }
    println!("level parity: {} values, worst {} ulp, {} off by one ulp, frame range {FRAME_RANGE}", t.total, t.worst, t.off_by_one);
}
