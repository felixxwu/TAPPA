//! The level's ground and roads for the editor: one `LabGround` runs the game's own road build and ground height (crates/bake `ground`) and hands JS flat arrays.

use bake::ground::{chains, parse_patches, parse_yards, Ground, Terrain};
use props::{LogPile, RoadPoint};
use wasm_bindgen::prelude::*;

const NO_ROAD_M: f32 = 1000.0;

pub struct NearRoad {
    pub dist: f64,
    pub half_width: f64,
    pub sample: usize,
    pub t: f64,
}

#[wasm_bindgen]
pub struct LabGround {
    ground: Ground,
    kept: Vec<usize>,
}

impl LabGround {
    pub fn from_json(json: &str, heightmap: Vec<f32>, size: f64) -> LabGround {
        let d: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        let all = chains(&d);
        let kept = (0..all.len()).filter(|&i| all[i].len() >= 2).collect();
        LabGround { ground: Ground::build(Terrain::new(size, heightmap), &all, parse_patches(&d), parse_yards(&d)), kept }
    }

    pub fn height(&self, x: f64, z: f64) -> f64 {
        self.ground.ground(x, z)
    }

    pub fn nearest_road(&self, x: f64, z: f64) -> Option<NearRoad> {
        let r = &self.ground.roads;
        if r.sx.len() < 2 {
            return None;
        }
        let i = r.nearest_sample(x, z);
        let (ax, az) = (r.sx[i] as f64, r.sz[i] as f64);
        let (abx, abz) = (r.sx[i + 1] as f64 - ax, r.sz[i + 1] as f64 - az);
        let t = (((x - ax) * abx + (z - az) * abz) / (abx * abx + abz * abz).max(1e-9)).clamp(0.0, 1.0);
        let dist = (x - ax - abx * t).hypot(z - az - abz * t);
        Some(NearRoad { dist, half_width: r.sw[i] as f64 + (r.sw[i + 1] as f64 - r.sw[i] as f64) * t, sample: i, t })
    }

    pub fn log_pile(&self, index: usize, x: f32, z: f32) -> LogPile {
        let height = |x: f64, z: f64| self.height(x, z);
        let road = if self.ground.roads.sx.len() < 2 {
            RoadPoint { xz: [x, z - NO_ROAD_M], basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] }
        } else {
            let pose = self.ground.roads.road_pose([x, z], [0.0, 0.0, -1.0], &height);
            RoadPoint { xz: [pose.origin[0], pose.origin[2]], basis: pose.basis }
        };
        LogPile::beside_road(index, [x, z], &road, &height)
    }

    fn slope(&self, i: usize) -> Option<f64> {
        let r = &self.ground.roads;
        if r.sc[i] != r.sc[i + 1] {
            return None;
        }
        let run = ((r.sx[i + 1] - r.sx[i]) as f64).hypot((r.sz[i + 1] - r.sz[i]) as f64);
        (run > 1e-6).then(|| (r.sh[i + 1] - r.sh[i]) as f64 / run)
    }
}

#[wasm_bindgen]
impl LabGround {
    #[wasm_bindgen(constructor)]
    pub fn new(json: &str, heightmap: Vec<f32>, size: f64) -> LabGround {
        LabGround::from_json(json, heightmap, size)
    }

    pub fn samples(&self) -> Vec<f32> {
        let r = &self.ground.roads;
        let mut out = Vec::with_capacity(r.sx.len() * 8);
        for i in 0..r.sx.len() {
            out.extend([r.sx[i], r.sz[i], r.sw[i], r.sh[i], r.st[i], self.kept[r.sc[i] as usize] as f32, self.ground.seg[i] as f32, r.sa[i]]);
        }
        out
    }

    pub fn junctions(&self) -> Vec<f32> {
        self.ground.junctions().iter().flatten().copied().collect()
    }

    pub fn patch_heights(&self) -> Vec<f32> {
        self.ground.patch_heights().to_vec()
    }

    pub fn steep_samples(&self, max_grade_percent: f64) -> Vec<f32> {
        let n = self.ground.roads.sx.len();
        let mut out = vec![0.0f32; n];
        for i in 0..n.saturating_sub(1) {
            out[i] = self.slope(i).is_some_and(|s| s.abs() * 100.0 > max_grade_percent) as u8 as f32;
        }
        out
    }

    pub fn bend_samples(&self, max_delta_deg: f64) -> Vec<f32> {
        let r = &self.ground.roads;
        let n = r.sx.len();
        let mut pitch = vec![f32::NAN; n];
        for i in 0..n.saturating_sub(1) {
            pitch[i] = self.slope(i).map_or(f32::NAN, |s| s.atan().to_degrees() as f32);
        }
        let mut out = vec![0.0f32; n];
        for i in 1..n.saturating_sub(1) {
            if pitch[i].is_nan() || pitch[i - 1].is_nan() || r.sc[i] != r.sc[i - 1] {
                continue;
            }
            out[i] = (((pitch[i] - pitch[i - 1]).abs() as f64) > max_delta_deg) as u8 as f32;
        }
        out
    }

    pub fn natural(&self, x: f64, z: f64) -> f64 {
        self.ground.terrain.natural(x, z)
    }

    pub fn grid(&self, x0: f64, z0: f64, cell: f64, n: usize) -> Vec<f32> {
        let m = (n + 1) * (n + 1);
        let mut out = vec![0f32; 2 * m];
        for r in 0..=n {
            for c in 0..=n {
                let (h, near) = self.ground.ground_near(x0 + c as f64 * cell, z0 + r as f64 * cell);
                out[r * (n + 1) + c] = h as f32;
                out[m + r * (n + 1) + c] = near.map_or(1000.0, |n| n.dist_m - n.half_width_m);
            }
        }
        out
    }
}

#[wasm_bindgen]
pub fn polygon_distance(xz: &[f32], x: f64, z: f64) -> f64 {
    let poly: Vec<[f32; 2]> = xz.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
    level::polygon_distance(&poly, x, z)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVEL: &str = r#"{
      "roads": [
        [{"x":-60,"z":0,"w":3,"tension":1,"tarmac":true},{"x":0,"z":0,"w":3,"tension":1},{"x":60,"z":5,"w":3,"tension":1}],
        [{"x":0,"z":0,"w":3,"tension":1},{"x":0,"z":40,"w":3,"tension":1},{"x":30,"z":45,"w":3,"tension":1},{"x":28,"z":30,"w":3,"tension":1},{"x":0,"z":25,"w":3,"tension":1}],
        [{"x":50,"z":-50,"w":3,"tension":1}]
      ],
      "gravelPatches": [[{"x":55,"z":-20},{"x":75,"z":-20},{"x":75,"z":0},{"x":55,"z":0}]]
    }"#;

    fn lab() -> LabGround {
        let n = 20;
        let hm: Vec<f32> = (0..(n + 1) * (n + 1)).map(|i| ((i % (n + 1)) as f32 * 0.7).sin() * 4.0 + (i / (n + 1)) as f32 * 0.3).collect();
        LabGround::from_json(LEVEL, hm, 200.0)
    }

    #[test]
    fn a_gravel_yard_keeps_the_terrain_and_a_patch_levels_it() {
        let level = LEVEL.replace("\"gravelPatches\"", "\"gravelYards\": [[{\"x\":-60,\"z\":-70},{\"x\":-30,\"z\":-70},{\"x\":-30,\"z\":-40},{\"x\":-60,\"z\":-40}]], \"gravelPatches\"");
        let n = 20;
        let hm: Vec<f32> = (0..(n + 1) * (n + 1)).map(|i| ((i % (n + 1)) as f32 * 0.7).sin() * 4.0 + (i / (n + 1)) as f32 * 0.3).collect();
        let lab = LabGround::from_json(&level, hm, 200.0);
        let (yx, yz, px, pz) = (-45.0, -55.0, 65.0, -10.0);
        assert_eq!(lab.ground.ground(yx, yz), lab.ground.terrain.natural(yx, yz));
        assert_ne!(lab.ground.ground(px, pz), lab.ground.terrain.natural(px, pz));
        assert!(lab.ground.roads.patch_at(yx, yz).unwrap().signed_dist_m <= 0.0, "the yard still counts as gravel");
        assert_eq!(lab.patch_heights().len(), 1, "only the patch is levelled");
    }

    #[test]
    fn a_road_ending_in_a_yard_meets_the_terrain_there() {
        let road = r#""roads": [[{"x":-95,"z":-90,"w":3,"tension":1},{"x":-75,"z":-70,"w":3,"tension":1},{"x":-45,"z":-55,"w":3,"tension":1}]]"#;
        let yard = r#""gravelYards": [[{"x":-60,"z":-70},{"x":-30,"z":-70},{"x":-30,"z":-40},{"x":-60,"z":-40}]]"#;
        let n = 20;
        let hm: Vec<f32> = (0..(n + 1) * (n + 1)).map(|i| ((i % (n + 1)) as f32 * 0.7).sin() * 4.0 + (i / (n + 1)) as f32 * 0.3).collect();
        let gap = |json: String| {
            let lab = LabGround::from_json(&json, hm.clone(), 200.0);
            (lab.ground.ground(-45.0, -55.0) - lab.ground.terrain.natural(-45.0, -55.0)).abs()
        };
        let (with, without) = (gap(format!("{{{road},{yard}}}")), gap(format!("{{{road}}}")));
        assert!(with < 0.08, "ledge of {with} m at the end of the road");
        assert!(without > with, "the ease should change something ({without} vs {with})");
    }

    #[test]
    fn grid_matches_ground_height() {
        let lab = lab();
        let (x0, z0, cell, n) = (-70.0, -45.0, 1.5, 60);
        let g = lab.grid(x0, z0, cell, n);
        let m = (n + 1) * (n + 1);
        for r in (0..=n).step_by(3) {
            for c in (0..=n).step_by(3) {
                let want = lab.ground.ground(x0 + c as f64 * cell, z0 + r as f64 * cell);
                assert_eq!(g[r * (n + 1) + c], want as f32);
            }
        }
        assert!(g[m..].iter().any(|&d| d < 0.0) && g[m..].iter().any(|&d| d == 1000.0));
    }

    #[test]
    fn samples_describe_roads_and_junctions() {
        let lab = lab();
        let s = lab.samples();
        assert_eq!(s.len() % 8, 0);
        let rows: Vec<&[f32]> = s.chunks(8).collect();
        assert!(rows.iter().all(|r| r[3].is_finite() && r[5] < 2.0));
        assert!(rows.iter().any(|r| r[5] == 1.0 && r[6] == 3.0), "the hairpin chain's last segment is sampled");
        assert_eq!(lab.junctions().len(), 3, "the two roads meet at one junction");
        assert_eq!(lab.patch_heights().len(), 1);
        assert!(lab.patch_heights()[0].is_finite());
    }

    #[test]
    fn nearest_road_is_unlimited() {
        let lab = lab();
        let on = lab.nearest_road(-30.0, 1.0).unwrap();
        assert!(on.dist < 2.0 && (on.half_width - 3.0).abs() < 1e-3);
        assert!(lab.nearest_road(-90.0, -90.0).unwrap().dist > 50.0);
    }

    #[test]
    fn polygon_distance_is_signed() {
        let square = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0];
        assert!((polygon_distance(&square, 5.0, 5.0) + 5.0).abs() < 1e-6);
        assert!((polygon_distance(&square, 13.0, 5.0) - 3.0).abs() < 1e-6);
    }

    #[test]
    fn no_roads_means_no_road_answers() {
        let lab = LabGround::from_json("{}", Vec::new(), 100.0);
        assert!(lab.nearest_road(0.0, 0.0).is_none());
        assert_eq!(lab.height(3.0, 4.0), 0.0);
        assert!(lab.steep_samples(10.0).is_empty());
    }

    #[test]
    fn nearby_junctions_share_the_blend() {
        let level = r#"{
          "roads": [
            [{"x":-80,"z":0,"w":3,"tension":1},{"x":-12,"z":0,"w":3,"tension":1},{"x":0,"z":0,"w":3,"tension":1},{"x":12,"z":0,"w":3,"tension":1},{"x":80,"z":0,"w":3,"tension":1}],
            [{"x":-12,"z":-50,"w":3,"tension":1},{"x":-12,"z":-20,"w":3,"tension":1},{"x":-12,"z":0,"w":3,"tension":1}],
            [{"x":12,"z":30,"w":3,"tension":1},{"x":12,"z":0,"w":3,"tension":1}]
          ]
        }"#;
        let n = 20;
        let hm: Vec<f32> = (0..(n + 1) * (n + 1)).map(|i| (i / (n + 1)) as f32).collect();
        let lab = LabGround::from_json(level, hm, 200.0);
        let s = lab.samples();
        let rows: Vec<&[f32]> = s.chunks(8).collect();
        let mid: Vec<f32> = rows.iter().filter(|r| r[5] == 0.0 && r[0] > -12.0 && r[0] < 12.0).map(|r| r[3]).collect();
        let step = (1..mid.len()).map(|i| (mid[i] - mid[i - 1]).abs()).fold(0f32, f32::max);
        assert!(step < 0.3, "a step between two nearby junctions: {step}");
    }

    #[test]
    fn a_through_road_keeps_its_height_and_the_side_road_meets_it() {
        let level = r#"{
          "roads": [
            [{"x":-60,"z":0,"w":3,"tension":1},{"x":0,"z":0,"w":3,"tension":1},{"x":60,"z":0,"w":3,"tension":1}],
            [{"x":0,"z":40,"w":3,"tension":1},{"x":0,"z":20,"w":3,"tension":1},{"x":0,"z":0,"w":3,"tension":1}]
          ]
        }"#;
        let n = 20;
        let hm: Vec<f32> = (0..(n + 1) * (n + 1)).map(|i| if i / (n + 1) > 10 { 8.0 } else { 0.0 }).collect();
        let lab = LabGround::from_json(level, hm, 200.0);
        let s = lab.samples();
        let rows: Vec<&[f32]> = s.chunks(8).collect();
        let main: Vec<f32> = rows.iter().filter(|r| r[5] == 0.0).map(|r| r[3]).collect();
        let worst = main.iter().fold(0f32, |m, &h| m.max(h.abs()));
        assert!(worst < 0.05, "the through road is lifted by the side road: {worst}");
        let side_end = rows.iter().filter(|r| r[5] == 1.0).last().unwrap()[3];
        assert!(side_end.abs() < 0.05, "the side road should meet the through road's level: {side_end}");
    }

    #[test]
    fn bend_samples_flags_only_changes_in_gradient() {
        let level = r#"{
          "roads": [
            [{"x":-60,"z":0,"w":3,"tension":1},{"x":0,"z":0,"w":3,"tension":1},{"x":60,"z":0,"w":3,"tension":1}]
          ]
        }"#;
        let n = 20;
        let hm: Vec<f32> = (0..(n + 1) * (n + 1)).map(|i| if i % (n + 1) > 10 { 30.0 } else { 0.0 }).collect();
        let lab = LabGround::from_json(level, hm, 200.0);
        let flags = lab.bend_samples(0.5);
        let rows: Vec<Vec<f32>> = lab.samples().chunks(8).map(|c| c.to_vec()).collect();
        let mut changed = 0;
        for i in 1..rows.len() - 1 {
            let pitch = |k: usize| (rows[k + 1][3] - rows[k][3]).atan2(rows[k + 1][0] - rows[k][0]);
            let d = ((pitch(i) - pitch(i - 1)).abs() as f64).to_degrees();
            assert_eq!(flags[i], (d > 0.5) as u8 as f32, "sample {i} delta {d}");
            changed += flags[i] as u32;
        }
        assert!(changed > 0, "the climb start and summit are bends");
        assert!(lab.bend_samples(180.0).iter().all(|&f| f == 0.0), "no bend is a 180 degree turn");
    }

    #[test]
    fn road_bend_angle_is_capped_at_the_configured_maximum() {
        let level = r#"{
          "roads": [
            [{"x":-80,"z":0,"w":3,"tension":1},{"x":0,"z":0,"w":3,"tension":1},{"x":80,"z":0,"w":3,"tension":1}]
          ]
        }"#;
        let n = 20;
        let hm: Vec<f32> = (0..(n + 1) * (n + 1)).map(|i| if (8..=12).contains(&(i % (n + 1))) { 40.0 } else { 0.0 }).collect();
        let lab = LabGround::from_json(level, hm, 200.0);
        let s = lab.samples();
        let rows: Vec<&[f32]> = s.chunks(8).collect();
        let pitch = |i: usize| ((rows[i + 1][3] - rows[i][3]) as f64).atan2((rows[i + 1][0] - rows[i][0]) as f64).to_degrees();
        let mut worst = 0f64;
        for i in 1..rows.len() - 2 {
            worst = worst.max((pitch(i) - pitch(i - 1)).abs());
        }
        assert!(worst <= *bake::ground::MAX_BEND_DEG + 0.01, "bend {worst} over the cap {}", *bake::ground::MAX_BEND_DEG);
        assert!(rows.iter().all(|r| r[3] < 40.0), "the ridge is eased down");
    }

    #[test]
    fn steep_samples_flags_only_segments_above_the_grade() {
        let level = r#"{
          "roads": [
            [{"x":-80,"z":0,"w":3,"tension":1},{"x":-50,"z":0,"w":3,"tension":1},{"x":-20,"z":0,"w":3,"tension":1}],
            [{"x":20,"z":0,"w":3,"tension":1},{"x":50,"z":0,"w":3,"tension":1},{"x":80,"z":0,"w":3,"tension":1}]
          ]
        }"#;
        let n = 20;
        let hm: Vec<f32> = (0..(n + 1) * (n + 1)).map(|i| (i % (n + 1)) as f32 * 6.0).collect();
        let lab = LabGround::from_json(level, hm, 200.0);
        let s = lab.samples();
        let rows: Vec<&[f32]> = s.chunks(8).collect();
        let flags = lab.steep_samples(10.0);
        assert_eq!(flags.len(), rows.len());
        let (mut steep, mut breaks) = (0, 0);
        for i in 0..rows.len() - 1 {
            if rows[i][5] != rows[i + 1][5] {
                assert_eq!(flags[i], 0.0, "a segment across two chains is not a road segment");
                breaks += 1;
                continue;
            }
            let run = ((rows[i + 1][0] - rows[i][0]) as f64).hypot((rows[i + 1][1] - rows[i][1]) as f64);
            let grade = ((rows[i + 1][3] - rows[i][3]) as f64).abs() / run * 100.0;
            assert_eq!(flags[i], (grade > 10.0) as u8 as f32, "sample {i} grade {grade}");
            steep += flags[i] as u32;
        }
        assert!(steep > 0 && breaks > 0, "the slope test needs steep road and a chain break ({steep} steep, {breaks} breaks)");
        assert!(lab.steep_samples(1000.0).iter().all(|&f| f == 0.0), "no segment exceeds a huge grade");
    }
}
