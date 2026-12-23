//! The level's road samples and gravel patches in spatial buckets, and the nearest-road queries over them.

use crate::vec::{dot3, len2, lerpf, looking_at, normalized, smoothstep, Pose};
use std::collections::HashMap;

const BUCKET: f64 = 20.0;
const REACH: f64 = 15.0;
const PATCH_CELL: f64 = 32.0;

fn key(gx: i64, gz: i64) -> i64 {
    gx * 100003 + gz
}

fn cell(v: f64, size: f64) -> i64 {
    (v / size).floor() as i64
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadFrame {
    pub across_m: Option<f32>,
    pub half_width_m: f32,
    pub along_m: f32,
    pub junction: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadPoint {
    pub dist_m: f32,
    pub height_m: f32,
    pub half_width_m: f32,
    pub tarmac: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatchHit {
    pub signed_dist_m: f32,
    pub index: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SurfaceMix {
    pub road: f32,
    pub tarmac: f32,
}

impl SurfaceMix {
    pub const OFF_ROAD: SurfaceMix = SurfaceMix { road: 0.0, tarmac: 0.0 };
    pub const GRAVEL: SurfaceMix = SurfaceMix { road: 1.0, tarmac: 0.0 };

    pub fn gravel(self) -> f32 {
        self.road - self.tarmac
    }
}

pub const POSE_LIFT_M: f64 = 1.0;

struct SegmentHit {
    dx: f32,
    dz: f32,
    t: f64,
    abx: f64,
    abz: f64,
}

#[derive(Default, Debug, Clone)]
pub struct Roads {
    pub sx: Vec<f32>,
    pub sz: Vec<f32>,
    pub sw: Vec<f32>,
    pub sh: Vec<f32>,
    pub sa: Vec<f32>,
    pub sc: Vec<i32>,
    pub st: Vec<f32>,
    pub patches: Vec<Vec<[f32; 2]>>,
    buckets: HashMap<i64, Vec<usize>>,
    pbuckets: HashMap<i64, Vec<usize>>,
}

impl Roads {
    #[allow(clippy::too_many_arguments)]
    pub fn new(sx: Vec<f32>, sz: Vec<f32>, sw: Vec<f32>, sh: Vec<f32>, sa: Vec<f32>, sc: Vec<i32>, st: Vec<f32>, patches: Vec<Vec<[f32; 2]>>) -> Roads {
        let mut r = Roads { sx, sz, sw, sh, sa, sc, st, patches, ..Default::default() };
        r.bucket_patches();
        r.bucket_samples();
        r
    }

    fn bucket_patches(&mut self) {
        for (pi, poly) in self.patches.iter().enumerate() {
            if poly.is_empty() {
                continue;
            }
            let mut lo = [f32::INFINITY; 2];
            let mut hi = [f32::NEG_INFINITY; 2];
            for q in poly {
                for k in 0..2 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
            let (x0, x1) = (cell(lo[0] as f64 - PATCH_CELL, PATCH_CELL), cell(hi[0] as f64 + PATCH_CELL, PATCH_CELL));
            let (z0, z1) = (cell(lo[1] as f64 - PATCH_CELL, PATCH_CELL), cell(hi[1] as f64 + PATCH_CELL, PATCH_CELL));
            for gx in x0..=x1 {
                for gz in z0..=z1 {
                    self.pbuckets.entry(key(gx, gz)).or_default().push(pi);
                }
            }
        }
    }

    fn bucket_samples(&mut self) {
        for i in 0..self.sx.len().saturating_sub(1) {
            if self.sc[i] != self.sc[i + 1] {
                continue;
            }
            let (ax, bx) = (self.sx[i] as f64, self.sx[i + 1] as f64);
            let (az, bz) = (self.sz[i] as f64, self.sz[i + 1] as f64);
            for gx in cell(ax.min(bx) - REACH, BUCKET)..=cell(ax.max(bx) + REACH, BUCKET) {
                for gz in cell(az.min(bz) - REACH, BUCKET)..=cell(az.max(bz) + REACH, BUCKET) {
                    self.buckets.entry(key(gx, gz)).or_default().push(i);
                }
            }
        }
    }

    fn segments(&self, x: f64, z: f64) -> &[usize] {
        self.buckets.get(&key(cell(x, BUCKET), cell(z, BUCKET))).map_or(&[], Vec::as_slice)
    }

    fn project(&self, i: usize, x: f64, z: f64) -> SegmentHit {
        let (ax, az) = (self.sx[i] as f64, self.sz[i] as f64);
        let abx = self.sx[i + 1] as f64 - ax;
        let abz = self.sz[i + 1] as f64 - az;
        let t = (((x - ax) * abx + (z - az) * abz) / (abx * abx + abz * abz).max(1e-9)).clamp(0.0, 1.0);
        SegmentHit { dx: (x - ax - abx * t) as f32, dz: (z - az - abz * t) as f32, t, abx, abz }
    }

    fn closest(&self, segs: impl Iterator<Item = usize>, x: f64, z: f64) -> (f64, usize) {
        let mut best = (f64::INFINITY, 0);
        for i in segs {
            let h = self.project(i, x, z);
            let d = (h.dx * h.dx + h.dz * h.dz) as f64;
            if d < best.0 {
                best = (d, i);
            }
        }
        best
    }

    pub fn nearest_sample(&self, x: f64, z: f64) -> usize {
        let (d, i) = self.closest(self.segments(x, z).iter().copied(), x, z);
        if d <= REACH * REACH {
            return i;
        }
        let all = (0..self.sx.len().saturating_sub(1)).filter(|&i| self.sc[i] == self.sc[i + 1]);
        self.closest(all, x, z).1
    }

    pub fn road_frame(&self, x: f64, z: f64) -> RoadFrame {
        let mut best = RoadFrame { across_m: None, half_width_m: 0.0, along_m: 0.0, junction: 0.0 };
        let mut best_d = f64::INFINITY;
        for &i in self.segments(x, z) {
            let h = self.project(i, x, z);
            let d = len2(h.dx, h.dz);
            if (d as f64) < best_d {
                best_d = d as f64;
                let (ax, az) = (self.sx[i] as f64, self.sz[i] as f64);
                let side = if h.abx * (z - az) - h.abz * (x - ax) >= 0.0 { d } else { -d };
                best.across_m = Some(side);
                best.half_width_m = lerpf(self.sw[i] as f64, self.sw[i + 1] as f64, h.t) as f32;
                best.along_m = lerpf(self.sa[i] as f64, self.sa[i + 1] as f64, h.t) as f32;
            }
        }
        best
    }

    pub fn nearest(&self, x: f64, z: f64) -> Option<RoadPoint> {
        let mut best: Option<RoadPoint> = None;
        for &i in self.segments(x, z) {
            let h = self.project(i, x, z);
            let d = len2(h.dx, h.dz);
            if best.is_none_or(|b| d < b.dist_m) {
                let at = |a: &[f32]| lerpf(a[i] as f64, a[i + 1] as f64, h.t) as f32;
                best = Some(RoadPoint { dist_m: d, height_m: at(&self.sh), half_width_m: at(&self.sw), tarmac: at(&self.st) });
            }
        }
        best
    }

    pub fn patch_at(&self, x: f64, z: f64) -> Option<PatchHit> {
        let mut best: Option<PatchHit> = None;
        if let Some(list) = self.pbuckets.get(&key(cell(x, PATCH_CELL), cell(z, PATCH_CELL))) {
            for &pi in list {
                let d = polygon_distance(&self.patches[pi], x, z) as f32;
                if best.is_none_or(|b| d < b.signed_dist_m) {
                    best = Some(PatchHit { signed_dist_m: d, index: pi });
                }
            }
        }
        best
    }

    pub fn surface_at(&self, x: f64, z: f64) -> SurfaceMix {
        let (road, tarmac) = self.nearest(x, z).map_or((0.0, 0.0), |n| {
            let (d, half) = (n.dist_m as f64, n.half_width_m as f64);
            let road = 1.0 - smoothstep(half - 0.5, half + 0.5, d);
            (road, road * n.tarmac as f64)
        });
        let pad = self.patch_at(x, z).map_or(0.0, |p| 1.0 - smoothstep(-0.5, 0.5, p.signed_dist_m as f64));
        SurfaceMix { road: road.max(pad) as f32, tarmac: tarmac as f32 }
    }

    pub fn road_pose(&self, p: [f32; 2], facing: [f32; 3], height: &dyn Fn(f64, f64) -> f64) -> Pose {
        let i = self.nearest_sample(p[0] as f64, p[1] as f64);
        let a = [self.sx[i], self.sz[i]];
        let ab = [self.sx[i + 1] - a[0], self.sz[i + 1] - a[1]];
        let pa = [p[0] - a[0], p[1] - a[1]];
        let t = (((pa[0] * ab[0] + pa[1] * ab[1]) as f64) / ((ab[0] * ab[0] + ab[1] * ab[1]) as f64).max(1e-9)).clamp(0.0, 1.0) as f32;
        let q = [a[0] + ab[0] * t, a[1] + ab[1] * t];
        let mut dir = normalized([ab[0], 0.0, ab[1]]);
        if dot3(dir, facing) < 0.0 {
            dir = [-dir[0], -dir[1], -dir[2]];
        }
        let y = (height(q[0] as f64, q[1] as f64) + POSE_LIFT_M) as f32;
        Pose { basis: looking_at(dir, [0.0, 1.0, 0.0]), origin: [q[0], y, q[1]] }
    }
}

pub fn polygon_distance(poly: &[[f32; 2]], x: f64, z: f64) -> f64 {
    let p = [x as f32, z as f32];
    let mut best = f64::INFINITY;
    let mut inside = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[j], poly[i]);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let pa = [p[0] - a[0], p[1] - a[1]];
        let t = (((pa[0] * ab[0] + pa[1] * ab[1]) as f64) / ((ab[0] * ab[0] + ab[1] * ab[1]) as f64).max(1e-9)).clamp(0.0, 1.0) as f32;
        let q = [a[0] + ab[0] * t, a[1] + ab[1] * t];
        best = best.min(len2(p[0] - q[0], p[1] - q[1]) as f64);
        if (a[1] as f64 > z) != (b[1] as f64 > z) && x < a[0] as f64 + (z - a[1] as f64) / (b[1] as f64 - a[1] as f64) * ab[0] as f64 {
            inside = !inside;
        }
        j = i;
    }
    if inside {
        -best
    } else {
        best
    }
}
