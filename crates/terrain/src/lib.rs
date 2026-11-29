//! Pure ground-chunk building: heights, vertex arrays, stitching and holes, ported from `level_streamer.gd`'s build path (no scheduling, no scene).

pub mod cover;
pub mod placement;
pub mod planner;
mod mesh;

pub use mesh::{
    coarse_mesh, covered, edge_cell, indices_for, mesh_height, perimeter, stitch_mask, tile_samples, Arrays, Mesh, STITCH_BLEND_M,
};

use cover::{BIOME_CELL, BIOME_SNOW};
use gdcompat::{clampf, lerpf, smoothstep, Color, Vec3};
use level::Bake;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const HORIZON_SKIRT_M: f64 = 30.0;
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

/// The two `GameConfig` fields the ground colouring reads.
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

/// One square to build: a near tile, a mid or far chunk, or a horizon block.
#[derive(Clone, Debug)]
pub struct Job {
    pub coord: [i64; 2],
    pub level: Level,
    pub tile: bool,
    pub origin: [f32; 2],
    pub size_m: f64,
    pub stride: f64,
    pub n: usize,
    pub halo: usize,
}

#[derive(Clone, Debug)]
pub struct Chunk {
    pub job: Job,
    pub heights: Vec<f32>,
    pub arrays: Arrays,
    pub stitch: i64,
}

#[derive(Clone, Debug)]
pub struct TileCollision {
    pub samples: Vec<f32>,
    pub n: usize,
    pub stride: f64,
    pub position: [f32; 3],
}

pub struct Terrain {
    pub bake: Bake,
    pub settings: Settings,
    pub tuning: Tuning,
    cover: Vec<u8>,
    tints: HashMap<i64, Color>,
    bush_ids: HashSet<i64>,
    biome: Vec<u8>,
    biome_n: i64,
    sun: Vec3,
}

impl Terrain {
    /// `level` is the parsed level JSON (`LevelData.level`).
    pub fn new(bake: Bake, level: &Value, settings: Settings, tuning: Tuning) -> Terrain {
        let kinds = &level["coverKinds"];
        let biome = cover::decode_biome(level, bake.raw.size);
        let biome_n = if biome.is_empty() { 0 } else { (bake.raw.size / BIOME_CELL).ceil() as i64 };
        Terrain {
            cover: cover::decode_cover(level),
            tints: cover::tints(kinds),
            bush_ids: cover::bush_ids(kinds),
            biome,
            biome_n,
            sun: SUN.normalized(),
            bake,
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
            halo: usize::from(level != Level::Far),
        }
    }

    /// The (n + 2·halo)² height grid of a job, row-major.
    pub fn heights(&self, job: &Job) -> Vec<f32> {
        let m = job.n + 2 * job.halo;
        let hl = job.halo as i64;
        (0..m * m)
            .map(|k| {
                let gx = (k % m) as i64 - hl;
                let gz = (k / m) as i64 - hl;
                self.bake.height(job.origin[0] as f64 + gx as f64 * job.stride, job.origin[1] as f64 + gz as f64 * job.stride) as f32
            })
            .collect()
    }

    /// The finished vertex arrays of a job (skirts included); `mask` is the near tile's stitch mask and is ignored for other jobs.
    pub fn build(&self, job: &Job, mask: i64) -> Chunk {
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
            self.pack_at(job, &heights, &mut a, i);
        }
        let stitch = if job.tile { mask } else { 0 };
        if stitch != 0 {
            self.stitch(&mut a.verts, &heights, n, job.halo, job.stride, stitch);
        }
        let drop = job.level.skirt_drop();
        for (k, &src) in perimeter(n).iter().enumerate() {
            let src = src as usize;
            let v = a.verts[src];
            a.verts[n * n + k] = [v[0], v[1] - drop as f32, v[2]];
            a.colors[n * n + k] = a.colors[src];
            a.uvs[n * n + k] = a.uvs[src];
            a.uv2s[n * n + k] = [-1.0, a.uv2s[src][1]];
        }
        Chunk { job: job.clone(), heights, arrays: a, stitch }
    }

    fn pack_at(&self, job: &Job, heights: &[f32], a: &mut Arrays, i: usize) {
        let (n, hl) = (job.n as i64, job.halo as i64);
        let m = n + 2 * hl;
        let s = job.stride;
        let (gx, gz) = (i as i64 % n, i as i64 / n);
        let row = (gz + hl) * m;
        let at = |k: i64| heights[k as usize] as f64;
        let h = heights[(row + gx + hl) as usize];
        let xl = (gx - 1).max(-hl);
        let xr = (gx + 1).min(n - 1 + hl);
        let zd = (gz - 1).max(-hl);
        let zu = (gz + 1).min(n - 1 + hl);
        let dhx = (at(row + xr + hl) - at(row + xl + hl)) / ((xr - xl) as f64 * s);
        let dhz = (at((zu + hl) * m + gx + hl) - at((zd + hl) * m + gx + hl)) / ((zu - zd) as f64 * s);
        let normal = Vec3::new((-dhx) as f32, 1.0, (-dhz) as f32).normalized();
        a.verts[i] = [(gx as f64 * s) as f32, h, (gz as f64 * s) as f32];
        self.pack_vertex(a, i, job.origin[0] as f64 + gx as f64 * s, job.origin[1] as f64 + gz as f64 * s, normal);
    }

    /// Sun shading and the cover's tint into the colour, uprightness into alpha, snow and its lift into UV.
    fn pack_vertex(&self, a: &mut Arrays, i: usize, px: f64, pz: f64, normal: Vec3) {
        let grid = self.bake.raw.size as i64;
        let mut light = 0.55 + 0.45 * (normal.dot(self.sun) as f64).max(0.0);
        let mut tint = cover::ground_multiplier(&self.cover, grid, &self.tints, px, pz);
        let snow = self.snow_at(px, pz);
        light *= lerpf(cover::bush_shade(&self.cover, grid, &self.bush_ids, px, pz, self.tuning.ao_bush_ground), 1.0, snow);
        let mut lift = 0.0;
        if snow > 0.0 {
            let w = snow as f32;
            let to_white = |c: f32| c + w * (1.0 - c);
            tint = Color { r: to_white(tint.r), g: to_white(tint.g), b: to_white(tint.b), a: tint.a };
            let near = self.bake.road_nearest(px, pz);
            let edge = near[2] as f64 + 0.5;
            lift = snow * smoothstep(edge, edge + self.tuning.snow_bank_width_m, near[0] as f64);
        }
        a.uvs[i] = [snow as f32, lift as f32];
        a.colors[i] = [(light * tint.r as f64) as f32, (light * tint.g as f64) as f32, (light * tint.b as f64) as f32, normal.y];
    }

    /// 0 in forest to 1 in snow, blended between the centres of the biome mask's cells.
    pub fn snow_at(&self, x: f64, z: f64) -> f64 {
        if self.biome_n < 2 {
            return 0.0;
        }
        let half = self.bake.raw.size / 2.0;
        let top = self.biome_n as f64 - 1.0;
        let fc = clampf((x + half) / BIOME_CELL - 0.5, 0.0, top);
        let fr = clampf((z + half) / BIOME_CELL - 0.5, 0.0, top);
        let c = (fc as i64).min(self.biome_n - 2);
        let r = (fr as i64).min(self.biome_n - 2);
        let i = (r * self.biome_n + c) as usize;
        let n = self.biome_n as usize;
        let snowy = |k: usize| f64::from(self.biome[k] == BIOME_SNOW);
        lerpf(
            lerpf(snowy(i), snowy(i + 1), fc - c as f64),
            lerpf(snowy(i + n), snowy(i + n + 1), fc - c as f64),
            fr - r as f64,
        )
    }

    /// Pulls a near tile's masked edge vertices onto the straight line between the mid grid's samples, fading out over `STITCH_BLEND_M`.
    pub fn stitch(&self, verts: &mut [[f32; 3]], heights: &[f32], n: usize, hl: usize, stride: f64, mask: i64) {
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
                let delta = lerpf(edge[j0] as f64, edge[j1] as f64, (j - j0) as f64 / r as f64) - edge[j] as f64;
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

    /// The collision samples of near tile `t` from the grid of `level` (`Near`, or `Mid` while no near mesh exists), as `_collide_tile` cuts them.
    pub fn collision_tile(&self, t: [i64; 2], level: Level) -> TileCollision {
        let s = &self.settings;
        let (job, off) = match level {
            Level::Near => (self.job(Level::Near, t), [0, 0]),
            Level::Mid => {
                let c = self.settings.chunk_of_tile(t);
                let per_tile = (s.near_tile_m / s.mid_stride_m) as i64;
                let tpc = s.tiles_per_chunk();
                (self.job(Level::Mid, c), [(t[0] - c[0] * tpc) * per_tile, (t[1] - c[1] * tpc) * per_tile])
            }
            _ => panic!("collision comes from a near or mid grid"),
        };
        let heights = self.heights(&job);
        let n = (s.near_tile_m / job.stride) as usize + 1;
        let half = s.near_tile_m * 0.5;
        TileCollision {
            samples: tile_samples(&heights, job.n + 2, n, [off[0] as usize, off[1] as usize]),
            n,
            stride: job.stride,
            position: [(t[0] as f64 * s.near_tile_m + half) as f32, 0.0, (t[1] as f64 * s.near_tile_m + half) as f32],
        }
    }
}

#[cfg(test)]
mod tests;
