//! Pure ground-chunk building: heights, vertex arrays, stitching and holes (no scheduling, no scene).

pub mod cache;
pub mod cover;
pub mod placement;
pub mod planner;
mod mesh;

pub use mesh::{
    covered, indices_for, mesh_height, perimeter, stitch_mask, tile_samples, Arrays, Mesh, STITCH_BLEND_M,
};

use gdcompat::{lerpf, smoothstep, Color, Vec3};
use level::Bake;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const HORIZON_SKIRT_M: f64 = 30.0;
pub const HALO: usize = 1;
const SUN: Vec3 = Vec3::new(-1.0, 1.4, 0.6);

#[derive(Clone, Debug)]
pub struct Settings {
    pub chunk_m: f64,
    pub near_tile_m: f64,
    pub near_stride_m: f64,
    pub mid_stride_m: f64,
    pub far_stride_m: f64,
    pub horizon_block_chunks: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { chunk_m: 96.0, near_tile_m: 24.0, near_stride_m: 1.5, mid_stride_m: 6.0, far_stride_m: 12.0, horizon_block_chunks: 12 }
    }
}

impl Settings {
    pub fn tiles_per_chunk(&self) -> i64 {
        (self.chunk_m / self.near_tile_m).round() as i64
    }

    pub fn horizon_blocks(&self) -> i64 {
        self.horizon_block_chunks.max(1)
    }

    pub fn chunk_of_tile(&self, t: [i64; 2]) -> [i64; 2] {
        let tpc = self.tiles_per_chunk();
        [t[0].div_euclid(tpc), t[1].div_euclid(tpc)]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    pub ao_bush_ground: f64,
    pub snow_bank_width_m: f64,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning { ao_bush_ground: 0.25, snow_bank_width_m: 2.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Near = 0,
    Mid = 1,
    Far = 2,
    Horizon = 3,
}

impl Level {
    pub fn from_index(i: i64) -> Option<Level> {
        [Level::Near, Level::Mid, Level::Far, Level::Horizon].get(usize::try_from(i).ok()?).copied()
    }

    pub fn skirt_drop(self) -> f64 {
        [3.0, 6.0, 12.0, HORIZON_SKIRT_M][self as usize]
    }
}

#[derive(Clone, Debug)]
pub struct Job {
    pub coord: [i64; 2],
    pub level: Level,
    pub tile: bool,
    pub origin: [f32; 2],
    pub size_m: f64,
    pub stride: f64,
    pub n: usize,
}

#[derive(Clone, Debug)]
pub struct Chunk {
    pub job: Job,
    pub heights: Vec<f32>,
    pub arrays: Arrays,
    pub stitch: i64,
}

impl Chunk {
    pub fn drawn_height(&self, snow_depth_m: f64, x: f64, z: f64) -> f64 {
        let vertex = |k: usize| self.arrays.verts[k][1] as f64 + snow_depth_m * self.arrays.uvs[k][1] as f64;
        mesh_height(vertex, self.job.stride, self.job.origin, self.job.size_m, x, z)
    }
}

#[derive(Clone, Debug)]
pub struct TileCollision {
    pub samples: Vec<f32>,
    pub n: usize,
    pub stride: f64,
    pub position: [f32; 3],
}

pub struct Terrain {
    pub bake: std::sync::Arc<Bake>,
    pub settings: Settings,
    pub tuning: Tuning,
    cover: std::sync::Arc<Vec<u8>>,
    tints: HashMap<i64, Color>,
    bush_ids: HashSet<i64>,
    snow: std::sync::atomic::AtomicBool,
    sun: Vec3,
    cache: std::sync::RwLock<std::sync::Arc<cache::ChunkCache>>,
}

impl Terrain {
    pub fn new(bake: impl Into<std::sync::Arc<Bake>>, cover: std::sync::Arc<Vec<u8>>, kinds: &Value, settings: Settings, tuning: Tuning) -> Terrain {
        Terrain {
            cover,
            tints: cover::tints(kinds),
            bush_ids: cover::bush_ids(kinds),
            snow: std::sync::atomic::AtomicBool::new(false),
            sun: SUN.normalized(),
            cache: Default::default(),
            bake: bake.into(),
            settings,
            tuning,
        }
    }

    pub fn job(&self, level: Level, coord: [i64; 2]) -> Job {
        let s = &self.settings;
        let tile = level == Level::Near;
        let stride = [s.near_stride_m, s.mid_stride_m, s.far_stride_m, s.chunk_m][level as usize];
        let size_m = match level {
            Level::Near => s.near_tile_m,
            Level::Horizon => s.chunk_m * s.horizon_blocks() as f64,
            _ => s.chunk_m,
        };
        let (k, ox, oz) = (size_m as f32, coord[0] as f32, coord[1] as f32);
        Job {
            coord,
            level,
            tile,
            origin: [ox * k, oz * k],
            size_m,
            stride,
            n: (size_m / stride) as usize + 1,
        }
    }

    pub fn heights(&self, job: &Job) -> Vec<f32> {
        let m = job.n + 2 * HALO;
        let hl = HALO as i64;
        (0..m * m)
            .map(|k| {
                let gx = (k % m) as i64 - hl;
                let gz = (k / m) as i64 - hl;
                self.bake.height(job.origin[0] as f64 + gx as f64 * job.stride, job.origin[1] as f64 + gz as f64 * job.stride) as f32
            })
            .collect()
    }

    pub fn cache(&self) -> std::sync::Arc<cache::ChunkCache> {
        self.cache.read().unwrap().clone()
    }

    pub fn use_cache(&self, shared: std::sync::Arc<cache::ChunkCache>) {
        *self.cache.write().unwrap() = shared;
    }

    pub fn build(&self, job: &Job, mask: i64) -> Chunk {
        let snowy = self.snow();
        self.cache().get_or_build(job, mask, snowy, || self.build_fresh(job, mask, snowy))
    }

    fn build_fresh(&self, job: &Job, mask: i64, snowy: bool) -> Chunk {
        let heights = self.heights(job);
        let n = job.n;
        let count = n * n + 4 * (n - 1);
        let mut a = Arrays {
            verts: vec![[0.0; 3]; count],
            colors: vec![[0.0; 4]; count],
            uvs: vec![[0.0; 2]; count],
            uv2s: vec![[0.0; 2]; count],
        };
        for i in 0..n * n {
            self.pack_at(job, &heights, &mut a, i, snowy);
        }
        let stitch = if job.tile { mask } else { 0 };
        self.shape_edges(&mut a.verts, &heights, job, stitch);
        for (k, &src) in perimeter(n).iter().enumerate() {
            let src = src as usize;
            a.colors[n * n + k] = a.colors[src];
            a.uvs[n * n + k] = a.uvs[src];
            a.uv2s[n * n + k] = [-1.0, a.uv2s[src][1]];
        }
        Chunk { job: job.clone(), heights, arrays: a, stitch }
    }

    pub fn restitch(&self, tile: &mut Chunk, mask: i64) {
        let (n, m) = (tile.job.n, tile.job.n + 2 * HALO);
        for (i, v) in tile.arrays.verts[..n * n].iter_mut().enumerate() {
            v[1] = tile.heights[(i / n + HALO) * m + i % n + HALO];
        }
        self.shape_edges(&mut tile.arrays.verts, &tile.heights, &tile.job, mask);
        tile.stitch = mask;
    }

    fn shape_edges(&self, verts: &mut [[f32; 3]], heights: &[f32], job: &Job, stitch: i64) {
        let n = job.n;
        if stitch != 0 {
            self.stitch(verts, heights, n, job.stride, stitch);
        }
        let drop = job.level.skirt_drop();
        for (k, &src) in perimeter(n).iter().enumerate() {
            let v = verts[src as usize];
            verts[n * n + k] = [v[0], v[1] - drop as f32, v[2]];
        }
    }

    fn pack_at(&self, job: &Job, heights: &[f32], a: &mut Arrays, i: usize, snowy: bool) {
        let (n, hl) = (job.n as i64, HALO as i64);
        let m = n + 2 * hl;
        let s = job.stride;
        let (gx, gz) = (i as i64 % n, i as i64 / n);
        let row = (gz + hl) * m;
        let at = |k: i64| heights[k as usize] as f64;
        let h = heights[(row + gx + hl) as usize];
        let dhx = (at(row + gx + 1 + hl) - at(row + gx - 1 + hl)) / (2.0 * s);
        let dhz = (at(row + m + gx + hl) - at(row - m + gx + hl)) / (2.0 * s);
        let normal = Vec3::new((-dhx) as f32, 1.0, (-dhz) as f32).normalized();
        a.verts[i] = [(gx as f64 * s) as f32, h, (gz as f64 * s) as f32];
        self.pack_vertex(a, i, job.origin[0] as f64 + gx as f64 * s, job.origin[1] as f64 + gz as f64 * s, normal, snowy);
    }

    fn pack_vertex(&self, a: &mut Arrays, i: usize, px: f64, pz: f64, normal: Vec3, snowy: bool) {
        let grid = self.bake.raw.size as i64;
        let mut light = 0.55 + 0.45 * (normal.dot(self.sun) as f64).max(0.0);
        let mut tint = cover::ground_multiplier(&self.cover, grid, &self.tints, px, pz);
        let snow = f64::from(snowy);
        light *= lerpf(cover::bush_shade(&self.cover, grid, &self.bush_ids, px, pz, self.tuning.ao_bush_ground), 1.0, snow);
        let mut lift = 0.0;
        if snow > 0.0 {
            let w = snow as f32;
            let to_white = |c: f32| c + w * (1.0 - c);
            tint = Color { r: to_white(tint.r), g: to_white(tint.g), b: to_white(tint.b), a: tint.a };
            lift = self.bake.road_nearest(px, pz).map_or(snow, |near| {
                let edge = near.half_width_m as f64 + 0.5;
                snow * smoothstep(edge, edge + self.tuning.snow_bank_width_m, near.dist_m as f64)
            });
        }
        a.uvs[i] = [snow as f32, lift as f32];
        a.colors[i] = [(light * tint.r as f64) as f32, (light * tint.g as f64) as f32, (light * tint.b as f64) as f32, normal.y];
    }

    pub fn snow_at(&self, _x: f64, _z: f64) -> f64 {
        f64::from(self.snow())
    }

    pub fn snow(&self) -> bool {
        self.snow.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn set_snow(&self, on: bool) {
        self.snow.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn stitch(&self, verts: &mut [[f32; 3]], heights: &[f32], n: usize, stride: f64, mask: i64) {
        let hl = HALO;
        let m = n + 2 * hl;
        let r = ((self.settings.mid_stride_m / stride).round() as usize).max(1);
        let depth = (STITCH_BLEND_M / stride) as usize;
        let cell = |e: usize, j: usize, d: Option<usize>| -> (usize, usize) {
            match (e < 2, d) {
                (true, None) => (if e == 0 { 0 } else { n - 1 }, j),
                (true, Some(d)) => (if e == 0 { d } else { n - 1 - d }, j),
                (false, None) => (j, if e == 2 { 0 } else { n - 1 }),
                (false, Some(d)) => (j, if e == 2 { d } else { n - 1 - d }),
            }
        };
        for e in 0..4 {
            if mask & (1 << e) == 0 {
                continue;
            }
            let edge: Vec<f32> = (0..n)
                .map(|j| {
                    let (x, y) = cell(e, j, None);
                    heights[(y + hl) * m + x + hl]
                })
                .collect();
            for j in 0..n {
                let j0 = j / r * r;
                let j1 = (j0 + r).min(n - 1);
                let span = (j1 - j0).max(1);
                let delta = lerpf(edge[j0] as f64, edge[j1] as f64, (j - j0) as f64 / span as f64) - edge[j] as f64;
                if delta == 0.0 {
                    continue;
                }
                for d in 0..depth {
                    let w = 1.0 - d as f64 * stride / STITCH_BLEND_M;
                    let (x, y) = cell(e, j, Some(d));
                    let v = &mut verts[y * n + x];
                    v[1] = (v[1] as f64 + w * delta) as f32;
                }
            }
        }
    }

    pub fn collision_tile(&self, t: [i64; 2], ground: &Chunk) -> TileCollision {
        let (s, job) = (&self.settings, &ground.job);
        let off = match job.level {
            Level::Near => [0, 0],
            Level::Mid => {
                let per_tile = (s.near_tile_m / s.mid_stride_m) as i64;
                let tpc = s.tiles_per_chunk();
                [(t[0] - job.coord[0] * tpc) * per_tile, (t[1] - job.coord[1] * tpc) * per_tile]
            }
            _ => panic!("collision comes from a near or mid grid"),
        };
        let n = (s.near_tile_m / job.stride) as usize + 1;
        let half = s.near_tile_m * 0.5;
        TileCollision {
            samples: tile_samples(&ground.heights, job.n + 2 * HALO, n, [off[0] as usize, off[1] as usize]),
            n,
            stride: job.stride,
            position: [(t[0] as f64 * s.near_tile_m + half) as f32, 0.0, (t[1] as f64 * s.near_tile_m + half) as f32],
        }
    }
}

#[cfg(test)]
mod tests;
