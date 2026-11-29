//! LevelData as LevelBake._roads() builds it at run time: the road samples and gravel patches in spatial buckets.

use crate::vec::{dot3, len2, lerpf, looking_at, normalized, smoothstep, Pose};
use std::collections::HashMap;

const BUCKET: f64 = 20.0;
const FALLOFF: f64 = 1.0;
const PATCH_CELL: f64 = 32.0;

fn key(gx: i64, gz: i64) -> i64 {
    gx * 100003 + gz
}

fn cell(v: f64, size: f64) -> i64 {
    (v / size).floor() as i64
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
        let reach = FALLOFF + 14.0;
        for i in 0..self.sx.len().saturating_sub(1) {
            if self.sc[i] != self.sc[i + 1] {
                continue;
            }
            let (ax, bx) = (self.sx[i] as f64, self.sx[i + 1] as f64);
            let (az, bz) = (self.sz[i] as f64, self.sz[i + 1] as f64);
            for gx in cell(ax.min(bx) - reach, BUCKET)..=cell(ax.max(bx) + reach, BUCKET) {
                for gz in cell(az.min(bz) - reach, BUCKET)..=cell(az.max(bz) + reach, BUCKET) {
                    self.buckets.entry(key(gx, gz)).or_default().push(i);
                }
            }
        }
    }

    fn segments(&self, x: f64, z: f64) -> &[usize] {
        self.buckets.get(&key(cell(x, BUCKET), cell(z, BUCKET))).map_or(&[], Vec::as_slice)
    }

    /// Distance components from (x, z) to the point of segment i nearest it, and that point's position along the segment.
    fn project(&self, i: usize, x: f64, z: f64) -> (f32, f32, f64, f64, f64) {
        let (ax, az) = (self.sx[i] as f64, self.sz[i] as f64);
        let abx = self.sx[i + 1] as f64 - ax;
        let abz = self.sz[i + 1] as f64 - az;
        let t = (((x - ax) * abx + (z - az) * abz) / (abx * abx + abz * abz).max(1e-9)).clamp(0.0, 1.0);
        ((x - ax - abx * t) as f32, (z - az - abz * t) as f32, t, abx, abz)
    }

    pub fn nearest_sample(&self, x: f64, z: f64) -> usize {
        let found = self.segments(x, z);
        let all: Vec<usize>;
        let segs = if found.is_empty() {
            all = (0..self.sx.len().saturating_sub(1)).filter(|&i| self.sc[i] == self.sc[i + 1]).collect();
            &all
        } else {
            found
        };
        let mut best = f64::INFINITY;
        let mut best_i = 0;
        for &i in segs {
            let (dx, dz, ..) = self.project(i, x, z);
            let d = (dx * dx + dz * dz) as f64;
            if d < best {
                best = d;
                best_i = i;
            }
        }
        best_i
    }

    /// LevelData.road_frame with no junctions (the bake has none): (signed across, half-width, along, 0); across is INF away from any road.
    pub fn road_frame(&self, x: f64, z: f64) -> [f32; 4] {
        let mut best = [f32::INFINITY, 0.0, 0.0];
        let mut best_d = f64::INFINITY;
        for &i in self.segments(x, z) {
            let (dx, dz, t, abx, abz) = self.project(i, x, z);
            let d = len2(dx, dz);
            if (d as f64) < best_d {
                best_d = d as f64;
                let (ax, az) = (self.sx[i] as f64, self.sz[i] as f64);
                let side = if abx * (z - az) - abz * (x - ax) >= 0.0 { d } else { -d };
                best = [side, lerpf(self.sw[i] as f64, self.sw[i + 1] as f64, t) as f32, lerpf(self.sa[i] as f64, self.sa[i + 1] as f64, t) as f32];
            }
        }
        [best[0], best[1], best[2], 0.0]
    }

    /// (distance, road height, half-width, tarmac weight) at the nearest road point; distance is INF away from any road.
    pub fn nearest(&self, x: f64, z: f64) -> [f32; 4] {
        let mut best = [f32::INFINITY, 0.0, 0.0, 0.0];
        for &i in self.segments(x, z) {
            let (dx, dz, t, ..) = self.project(i, x, z);
            let d = len2(dx, dz);
            if d < best[0] {
                let at = |a: &[f32]| lerpf(a[i] as f64, a[i + 1] as f64, t) as f32;
                best = [d, at(&self.sh), at(&self.sw), at(&self.st)];
            }
        }
        best
    }

    /// (signed distance, patch index) of the nearest gravel patch within PATCH_CELL; (INF, -1) when none.
    pub fn patch_at(&self, x: f64, z: f64) -> [f32; 2] {
        let mut best = (f32::INFINITY, -1);
        if let Some(list) = self.pbuckets.get(&key(cell(x, PATCH_CELL), cell(z, PATCH_CELL))) {
            for &pi in list {
                let d = polygon_distance(&self.patches[pi], x, z);
                if d < best.0 as f64 {
                    best = (d as f32, pi as i32);
                }
            }
        }
        [best.0, best.1 as f32]
    }

    /// (road weight, tarmac weight) under a wheel.
    pub fn surface_at(&self, x: f64, z: f64) -> [f32; 2] {
        let near = self.nearest(x, z);
        let (nx, nz, nw) = (near[0] as f64, near[2] as f64, near[3] as f64);
        let road = 1.0 - smoothstep(nz - 0.5, nz + 0.5, nx);
        let pad = 1.0 - smoothstep(-0.5, 0.5, self.patch_at(x, z)[0] as f64);
        [road.max(pad) as f32, (road * nw) as f32]
    }

    /// The nearest road point to `p`, facing along the road the way nearest `facing`, just above `height`.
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
        let y = (height(q[0] as f64, q[1] as f64) + 1.0) as f32;
        Pose { basis: looking_at(dir, [0.0, 1.0, 0.0]), origin: [q[0], y, q[1]] }
    }
}

/// Signed metres from (x, z) to a polygon's edge: negative inside.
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
