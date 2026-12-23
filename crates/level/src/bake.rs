//! The level bake read back at run time: its height grid, quantised road frame and spawn poses.

use crate::roads::{PatchHit, RoadFrame, RoadPoint, Roads, SurfaceMix, POSE_LIFT_M};
use crate::vec::{looking_at, Pose};
use assets::bake::LevelBake;

pub const FRAME_RANGE: f64 = 16.0;
pub const ALONG_PERIOD: f64 = 64.0;

pub struct Bake {
    pub raw: LevelBake,
    pub roads: Roads,
}

impl Bake {
    pub fn new(raw: LevelBake) -> Bake {
        let roads = Roads::new(raw.sx.clone(), raw.sz.clone(), raw.sw.clone(), raw.sh.clone(), raw.sa.clone(), raw.sc.clone(), raw.st.clone(), raw.patches.clone());
        Bake { raw, roads }
    }

    pub fn cell(&self) -> f64 {
        self.raw.size / (self.raw.n - 1) as f64
    }

    pub fn grid_height(&self, ix: i64, iz: i64) -> f64 {
        let n = self.raw.n;
        let o = ((iz.clamp(0, n - 1) * n + ix.clamp(0, n - 1)) * 2) as usize;
        let v = u16::from_le_bytes([self.raw.heights[o], self.raw.heights[o + 1]]);
        self.raw.height_base + v as f64 / 100.0
    }

    pub fn height(&self, x: f64, z: f64) -> f64 {
        self.raw.height(x, z)
    }

    fn frame_offset(&self, ix: i64, iz: i64) -> usize {
        let n = self.raw.frame_n;
        ((iz.clamp(0, n - 1) * n + ix.clamp(0, n - 1)) * 4) as usize
    }

    pub fn frame_texel(&self, ix: i64, iz: i64) -> RoadFrame {
        let o = self.frame_offset(ix, iz);
        let f = &self.raw.frame;
        RoadFrame {
            across_m: Some((f[o] as f64 / 255.0 * 2.0 * FRAME_RANGE - FRAME_RANGE) as f32),
            half_width_m: (f[o + 1] as f64 / 255.0 * FRAME_RANGE) as f32,
            along_m: (f[o + 2] as f64 / 255.0 * ALONG_PERIOD) as f32,
            junction: ((f[o + 3] & 15) as f64 / 15.0) as f32,
        }
    }

    pub fn frame_tarmac(&self, ix: i64, iz: i64) -> f64 {
        (self.raw.frame[self.frame_offset(ix, iz) + 3] >> 4) as f64 / 15.0
    }

    pub fn nearest_sample(&self, x: f64, z: f64) -> usize {
        self.roads.nearest_sample(x, z)
    }

    pub fn road_nearest(&self, x: f64, z: f64) -> Option<RoadPoint> {
        self.roads.nearest(x, z)
    }

    pub fn surface_at(&self, x: f64, z: f64) -> SurfaceMix {
        self.roads.surface_at(x, z)
    }

    pub fn patch_distance(&self, x: f64, z: f64) -> Option<f64> {
        self.roads.patch_at(x, z).map(|p: PatchHit| p.signed_dist_m as f64)
    }

    pub fn spawn_pose(&self, height: &dyn Fn(f64, f64) -> f64) -> Pose {
        let s = &self.raw.spawn_nodes;
        if s.len() < 2 {
            let y = (height(0.0, 0.0) + POSE_LIFT_M) as f32;
            return Pose { basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], origin: [0.0, y, 0.0] };
        }
        let (ax, az) = (s[0][0] as f32, s[0][1] as f32);
        let (bx, bz) = (s[1][0] as f32, s[1][1] as f32);
        let ay = (height(ax as f64, az as f64) + POSE_LIFT_M) as f32;
        let d = [bx - ax, 0.0 - ay, bz - az];
        Pose { basis: looking_at([d[0], d[1] * 0.0, d[2]], [0.0, 1.0, 0.0]), origin: [ax, ay, az] }
    }

    pub fn road_pose(&self, p: [f32; 2], facing: [f32; 3], height: &dyn Fn(f64, f64) -> f64) -> Pose {
        if self.roads.sx.len() < 2 {
            return self.spawn_pose(height);
        }
        self.roads.road_pose(p, facing, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::polygon_distance;

    fn bake() -> Bake {
        let n = 11usize;
        let mut raw = LevelBake { size: 100.0, step: 10.0, n: n as i64, height_base: 5.0, frame_n: 51, ..Default::default() };
        for _iz in 0..n {
            for ix in 0..n {
                raw.heights.extend_from_slice(&((ix * 100) as u16).to_le_bytes());
            }
        }
        raw.frame = vec![0; 51 * 51 * 4];
        raw.frame[0..4].copy_from_slice(&[255, 128, 64, 0xF8]);
        let xs = [-40.0f32, -20.0, 0.0, 20.0, 40.0];
        raw.sx = xs.to_vec();
        raw.sz = vec![0.0; 5];
        raw.sw = vec![3.0; 5];
        raw.sh = vec![2.0; 5];
        raw.sa = xs.iter().map(|x| x + 40.0).collect();
        raw.sc = vec![0; 5];
        raw.st = vec![1.0; 5];
        raw.patches = vec![vec![[30.0, 20.0], [40.0, 20.0], [40.0, 30.0], [30.0, 30.0]]];
        raw.spawn_nodes = vec![[-40.0, 0.0], [40.0, 0.0]];
        Bake::new(raw)
    }

    #[test]
    fn height_is_the_grid_at_nodes_and_linear_between() {
        let b = bake();
        assert_eq!(b.height(-50.0, 0.0), 5.0);
        assert_eq!(b.height(0.0, 17.0), 10.0);
        assert!((b.height(-45.0, 3.0) - 5.5).abs() < 1e-12);
    }

    #[test]
    fn height_repeats_the_edge_outside_the_square() {
        let b = bake();
        assert_eq!(b.height(5000.0, -5000.0), b.height(50.0, -50.0));
        assert_eq!(b.height(-5000.0, 5000.0), b.height(-50.0, 50.0));
    }

    #[test]
    fn grid_and_frame_indices_clamp() {
        let b = bake();
        assert_eq!(b.grid_height(-3, 99), b.grid_height(0, 10));
        assert_eq!(b.frame_texel(-5, -5), b.frame_texel(0, 0));
        assert_eq!(b.frame_texel(0, 0).across_m, Some(16.0));
        assert_eq!(b.frame_texel(0, 0).junction, 8.0 / 15.0);
        assert_eq!(b.frame_tarmac(0, 0), 15.0 / 15.0);
    }

    #[test]
    fn nearest_reports_distance_height_halfwidth_and_tarmac() {
        let b = bake();
        assert_eq!(b.road_nearest(10.0, 4.0), Some(RoadPoint { dist_m: 4.0, height_m: 2.0, half_width_m: 3.0, tarmac: 1.0 }));
        assert_eq!(b.road_nearest(10.0, 400.0), None);
        assert_eq!(b.nearest_sample(25.0, 1.0), 3);
    }

    #[test]
    fn nearest_sample_far_from_the_road_scans_every_segment() {
        let b = bake();
        assert_eq!(b.nearest_sample(-500.0, 900.0), 0);
        assert_eq!(b.nearest_sample(500.0, 900.0), 3);
    }

    #[test]
    fn nearest_sample_off_the_road_ignores_a_farther_road_that_shares_the_bucket() {
        let mut raw = LevelBake { size: 100.0, n: 2, heights: vec![0; 8], frame_n: 1, ..Default::default() };
        raw.sx = vec![34.0, 34.0, -16.0, -16.0];
        raw.sz = vec![-40.0, 40.0, -40.0, 40.0];
        raw.sw = vec![3.0; 4];
        raw.sh = vec![0.0; 4];
        raw.sa = vec![0.0, 80.0, 0.0, 80.0];
        raw.sc = vec![0, 0, 1, 1];
        raw.st = vec![0.0; 4];
        let b = Bake::new(raw);
        assert_eq!(b.nearest_sample(0.5, 5.0), 2);
        assert_eq!(b.road_pose([0.5, 5.0], [0.0, 0.0, 1.0], &|_, _| 0.0).origin, [-16.0, 1.0, 5.0]);
    }

    #[test]
    fn surface_is_road_on_the_road_and_gravel_off_it() {
        let b = bake();
        assert_eq!(b.surface_at(0.0, 0.0), SurfaceMix { road: 1.0, tarmac: 1.0 });
        assert_eq!(b.surface_at(0.0, 10.0), SurfaceMix::OFF_ROAD);
    }

    #[test]
    fn the_edge_of_a_tarmac_road_blends_into_grass_with_no_gravel_between() {
        let b = bake();
        let edge = (0..1000).map(|i| b.surface_at(0.0, i as f64 * 0.01)).find(|s| s.road > 0.2 && s.road < 0.8).unwrap();
        assert_eq!(edge.tarmac, edge.road);
        assert_eq!(edge.gravel(), 0.0);
    }

    #[test]
    fn a_gravel_patch_is_road_weight_but_not_tarmac() {
        let b = bake();
        let s = b.surface_at(35.0, 25.0);
        assert_eq!(s, SurfaceMix::GRAVEL);
        assert!(b.patch_distance(35.0, 25.0).unwrap() < 0.0);
        assert_eq!(b.patch_distance(45.0, 25.0), Some(5.0));
        assert_eq!(b.patch_distance(-100.0, -100.0), None);
    }

    #[test]
    fn polygon_distance_is_negative_inside() {
        let sq = [[0.0f32, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        assert_eq!(polygon_distance(&sq, 1.0, 2.0), -1.0);
        assert_eq!(polygon_distance(&sq, 7.0, 2.0), 3.0);
    }

    #[test]
    fn spawn_pose_starts_on_the_first_node_facing_the_second() {
        let b = bake();
        let p = b.spawn_pose(&|_, _| 3.0);
        assert_eq!(p.origin, [-40.0, 4.0, 0.0]);
        assert_eq!(p.basis[2], [-1.0, 0.0, 0.0]);
        assert_eq!(p.basis[1], [0.0, 1.0, 0.0]);
    }

    #[test]
    fn road_pose_faces_the_way_nearest_the_request_and_sits_above_the_height() {
        let b = bake();
        let fwd = b.road_pose([5.0, 3.0], [1.0, 0.0, 0.0], &|_, _| 7.0);
        let back = b.road_pose([5.0, 3.0], [-1.0, 0.0, 0.0], &|_, _| 7.0);
        assert_eq!(fwd.origin, [5.0, 8.0, 0.0]);
        assert_eq!(fwd.basis[2], [-1.0, 0.0, 0.0]);
        assert_eq!(back.basis[2], [1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_bake_without_road_poses_at_the_spawn() {
        let mut raw = LevelBake { size: 10.0, n: 2, heights: vec![0; 8], ..Default::default() };
        raw.frame_n = 1;
        let b = Bake::new(raw);
        assert_eq!(b.road_pose([1.0, 1.0], [0.0, 0.0, 1.0], &|_, _| 2.0).origin, [0.0, 3.0, 0.0]);
    }
}
