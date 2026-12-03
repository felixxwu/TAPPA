//! The level's ground and roads for the editor: one `LabGround` runs the game's own road build and ground height (crates/bake `ground`) and hands JS flat arrays.

use bake::ground::{chains, parse_patches, parse_yards, Ground, Terrain};
use wasm_bindgen::prelude::*;

/// The road nearest a point, searched without a distance limit.
pub struct NearRoad {
    pub dist: f64,
    pub half_width: f64,
    /// Index of the road sample the nearest segment starts at.
    pub sample: usize,
    /// Where along that segment, 0 to 1.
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

    /// The ground's height with the roads and gravel patches levelled in.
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
}

#[wasm_bindgen]
impl LabGround {
    /// `json` is `{roads, gravelPatches}` as the editor saves them; an empty `heightmap` means flat ground.
    #[wasm_bindgen(constructor)]
    pub fn new(json: &str, heightmap: Vec<f32>, size: f64) -> LabGround {
        LabGround::from_json(json, heightmap, size)
    }

    /// Road samples, 8 numbers each: x, z, half-width, height, tarmac, chain, segment, metres along the chain.
    pub fn samples(&self) -> Vec<f32> {
        let r = &self.ground.roads;
        let mut out = Vec::with_capacity(r.sx.len() * 8);
        for i in 0..r.sx.len() {
            out.extend([r.sx[i], r.sz[i], r.sw[i], r.sh[i], r.st[i], self.kept[r.sc[i] as usize] as f32, self.ground.seg[i] as f32, r.sa[i]]);
        }
        out
    }

    /// Junctions, 3 numbers each: x, z, half-width.
    pub fn junctions(&self) -> Vec<f32> {
        self.ground.junctions().iter().flatten().copied().collect()
    }

    pub fn patch_heights(&self) -> Vec<f32> {
        self.ground.patch_heights().to_vec()
    }

    /// The ground's height at (x, z) with no roads: the saved height grid.
    pub fn natural(&self, x: f64, z: f64) -> f64 {
        self.ground.terrain.natural(x, z)
    }

    /// A (n+1) x (n+1) window of vertices, row by row from (x0, z0): the heights, then how far each is beyond the road's edge (1000 with no road near).
    pub fn grid(&self, x0: f64, z0: f64, cell: f64, n: usize) -> Vec<f32> {
        let m = (n + 1) * (n + 1);
        let mut out = vec![0f32; 2 * m];
        for r in 0..=n {
            for c in 0..=n {
                let (h, near) = self.ground.ground_near(x0 + c as f64 * cell, z0 + r as f64 * cell);
                out[r * (n + 1) + c] = h as f32;
                out[m + r * (n + 1) + c] = if near[0] == f32::INFINITY { 1000.0 } else { near[0] - near[2] };
            }
        }
        out
    }
}

/// Signed metres from (x, z) to a polygon's edge, negative inside; `xz` is x, z pairs.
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
        assert!(lab.ground.roads.patch_at(yx, yz)[0] <= 0.0, "the yard still counts as gravel");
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
    }
}
