//! The level's standing obstacles in the Jolt world: the baked trees as per-tile hitbox bodies (a port of `level_trees.gd`'s `_build_hitboxes`), felled by the car.

use crate::world::GodotWorld;
use crate::{BoxPart, Shape};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const TILE_M: f32 = 100.0;
const MARGIN_FRACTION: f32 = 0.08;
const DEFAULT_MARGIN: f32 = 0.04;
const GROUND_LIFT: f32 = 0.2;

/// Godot's convex radius for a shape: the default margin, shrunk for thin shapes.
pub fn margin(min_extent: f32) -> f32 {
    DEFAULT_MARGIN.min(min_extent * MARGIN_FRACTION)
}

#[derive(Clone, Copy, Debug)]
pub struct TreeParams {
    pub radius: f32,
    pub height: f32,
    pub min_hitbox_height: f32,
    pub full_height: f32,
    pub collision_m: f32,
}

impl TreeParams {
    pub fn from_config(c: &Value) -> TreeParams {
        let f = |k: &str| c[k].as_f64().unwrap() as f32;
        TreeParams {
            radius: f("tree_collision_radius_m"),
            height: f("tree_collision_height_m"),
            min_hitbox_height: f("level_tree_min_hitbox_height_m"),
            full_height: f("level_tree_full_height_m"),
            collision_m: f("level_tree_collision_m"),
        }
    }
}

struct TileBody {
    body: u32,
    /// Tree index of each box currently in the compound, in compound order.
    ids: Vec<u32>,
}

/// Tree hitboxes near the car, one static compound body per 100 m tile, built and dropped the way `LevelTrees._update_collision` does.
pub struct Trees {
    xf: Vec<f32>,
    tile_first: Vec<i32>,
    tile_n: i64,
    size: f32,
    pub params: TreeParams,
    tiles: HashMap<usize, TileBody>,
    fallen: HashSet<u32>,
}

impl Trees {
    pub fn new(xf: Vec<f32>, tile_first: Vec<i32>, tile_n: i64, level_size: f64, params: TreeParams) -> Trees {
        Trees { xf, tile_first, tile_n, size: level_size as f32, params, tiles: HashMap::new(), fallen: HashSet::new() }
    }

    fn tile_rect(&self, i: usize) -> [f32; 2] {
        let n = self.tile_n as usize;
        [(i % n) as f32 * TILE_M - self.size / 2.0, (i / n) as f32 * TILE_M - self.size / 2.0]
    }

    fn distance_to(&self, i: usize, x: f32, z: f32) -> f32 {
        let [ox, oz] = self.tile_rect(i);
        let dx = (ox - x).max(x - (ox + TILE_M)).max(0.0);
        let dz = (oz - z).max(z - (oz + TILE_M)).max(0.0);
        (dx * dx + dz * dz).sqrt()
    }

    fn cells_near(&self, x: f32, z: f32, reach: f32) -> Vec<usize> {
        let n = self.tile_n;
        let half = self.size / 2.0;
        let cell = |v: f32| (((v + half) / TILE_M).floor() as i64).clamp(0, n - 1);
        let mut out = Vec::new();
        for tz in cell(z - reach)..=cell(z + reach) {
            for tx in cell(x - reach)..=cell(x + reach) {
                out.push((tz * n + tx) as usize);
            }
        }
        out
    }

    fn boxes(&self, first: usize, end: usize) -> Vec<u32> {
        (first..end).map(|i| i as u32).filter(|i| !self.fallen.contains(i) && self.xf[*i as usize * 12 + 5] >= self.params.min_hitbox_height).collect()
    }

    fn shape(&self, ids: &[u32]) -> Shape {
        let half = [self.params.radius, self.params.height * 0.5, self.params.radius];
        let radius = margin(half.iter().cloned().fold(f32::MAX, f32::min));
        let parts: Vec<BoxPart> = ids.iter().enumerate().map(|(n, &i)| BoxPart { half, radius, center: self.center(i), rot: [0.0, 0.0, 0.0, 1.0], id: n as u32 }).collect();
        Shape::compound_boxes(&parts)
    }

    pub fn center(&self, i: u32) -> [f32; 3] {
        let k = i as usize * 12;
        [self.xf[k + 3], self.xf[k + 7] + GROUND_LIFT + self.params.height * 0.5, self.xf[k + 11]]
    }

    /// Spots of the trees too short for a hitbox inside the square at `min`: the car drags through them like bushes.
    pub fn saplings(&self, min: [f32; 2], size: f32) -> Vec<[f32; 2]> {
        let reach = size * 0.5;
        let mut out = Vec::new();
        for i in self.cells_near(min[0] + reach, min[1] + reach, reach) {
            for id in self.tile_first[i] as u32..self.tile_first[i + 1] as u32 {
                let [x, _, z] = self.center(id);
                let inside = (min[0]..min[0] + size).contains(&x) && (min[1]..min[1] + size).contains(&z);
                if inside && self.xf[id as usize * 12 + 5] < self.params.min_hitbox_height {
                    out.push([x, z]);
                }
            }
        }
        out
    }

    /// Builds the tiles within `collision_m` of the car and drops those past twice that.
    pub fn update(&mut self, gw: &mut GodotWorld, x: f32, z: f32) {
        let near = self.params.collision_m;
        let mut far: Vec<usize> = self.tiles.keys().copied().filter(|&i| self.distance_to(i, x, z) > near * 2.0).collect();
        far.sort_unstable();
        for i in far {
            gw.remove(self.tiles.remove(&i).unwrap().body);
        }
        for i in self.cells_near(x, z, near) {
            if self.tiles.contains_key(&i) || self.distance_to(i, x, z) > near {
                continue;
            }
            let (first, end) = (self.tile_first[i] as usize, self.tile_first[i + 1] as usize);
            let ids = self.boxes(first, end);
            if ids.is_empty() {
                continue;
            }
            let body = gw.add_static(&self.shape(&ids), [0.0; 3], 1, 1);
            gw.set_name(body, "Collision");
            self.tiles.insert(i, TileBody { body, ids });
        }
    }

    /// The tree a contact with static body `body`'s box number `sub` touched, and its size factor (1 at `full_height` and above).
    pub fn hit(&self, body: u32, sub: u32) -> Option<(u32, f64)> {
        let t = self.tiles.values().find(|t| t.body == body)?;
        let idx = *t.ids.get(sub as usize)?;
        let h = self.xf[idx as usize * 12 + 5] / self.params.full_height;
        Some((idx, h.clamp(0.0, 1.0) as f64))
    }

    /// Every standing tree with a hitbox within `reach` of a spot, and how far its trunk is.
    pub fn standing_near(&self, x: f32, z: f32, reach: f32) -> Vec<(u32, f32)> {
        let mut out = Vec::new();
        for i in self.cells_near(x, z, reach) {
            for id in self.boxes(self.tile_first[i] as usize, self.tile_first[i + 1] as usize) {
                let [tx, _, tz] = self.center(id);
                let d = (tx - x).hypot(tz - z);
                if d <= reach {
                    out.push((id, d));
                }
            }
        }
        out
    }

    /// Takes the tree's box out of its tile's body.
    pub fn fell(&mut self, gw: &mut GodotWorld, idx: u32) {
        if !self.fallen.insert(idx) {
            return;
        }
        let Some(key) = self.tiles.iter().find(|(_, t)| t.ids.contains(&idx)).map(|(k, _)| *k) else { return };
        let tile = self.tiles.get_mut(&key).unwrap();
        tile.ids.retain(|&i| i != idx);
        let (body, ids) = (tile.body, tile.ids.clone());
        if ids.is_empty() {
            self.tiles.remove(&key);
            gw.remove(body);
            return;
        }
        let shape = self.shape(&ids);
        gw.world.set_body_shape(body, &shape);
    }
}

const CHUNK_M: f32 = 250.0;
const POST_STEP: f32 = 2.5;
const HEDGE_STEP: f32 = 1.0;
const ROAD_CLEAR_M: f32 = 0.75;
const FENCE_REACH_M: f32 = 150.0;

/// The level's stock fences and hedges as one static compound per 250 m chunk (a port of `level_fences.gd`), built near the car.
pub struct Fences {
    chunks: HashMap<(i32, i32), Vec<BoxPart>>,
    live: HashMap<(i32, i32), u32>,
}

fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
}

impl Fences {
    /// `height` is the ground height; `road` gives (metres to the nearest road, its half width) there.
    pub fn new(fences: &[Value], height: &dyn Fn(f64, f64) -> f64, road: &dyn Fn(f64, f64) -> (f32, f32)) -> Fences {
        let mut f = Fences { chunks: HashMap::new(), live: HashMap::new() };
        let clear = |p: [f32; 2]| {
            let (d, half) = road(p[0] as f64, p[1] as f64);
            d > half + ROAD_CLEAR_M
        };
        let span_clear = |a: [f32; 2], b: [f32; 2]| clear(a) && clear(b) && clear(lerp2(a, b, 0.5));
        let ground = |p: [f32; 2]| height(p[0] as f64, p[1] as f64) as f32;
        for fence in fences {
            let pts: Vec<[f32; 2]> = fence["pts"].as_array().map(|a| a.iter().map(|p| [p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32]).collect()).unwrap_or_default();
            if pts.len() < 2 {
                continue;
            }
            let hedge = fence["kind"].as_str() == Some("hedge");
            let step = if hedge { HEDGE_STEP } else { POST_STEP };
            let mut line = Vec::new();
            for w in pts.windows(2) {
                let n = (dist2(w[0], w[1]) / step).ceil() as i32;
                for k in 0..n {
                    line.push(lerp2(w[0], w[1], k as f32 / n as f32));
                }
            }
            line.push(*pts.last().unwrap());
            for w in line.windows(2) {
                if !span_clear(w[0], w[1]) {
                    continue;
                }
                let avg = (ground(w[0]) + ground(w[1])) / 2.0;
                if hedge {
                    f.add(w[0], w[1], 1.4, 1.7, avg);
                } else {
                    f.add(w[0], w[1], 0.1, 1.05, avg);
                }
            }
        }
        f
    }

    fn add(&mut self, a: [f32; 2], b: [f32; 2], width: f32, height: f32, ground: f32) {
        let mid = lerp2(a, b, 0.5);
        let d = [b[0] - a[0], b[1] - a[1]];
        let half = [(d[0] * d[0] + d[1] * d[1]).sqrt() / 2.0, height / 2.0, width / 2.0];
        let yaw = -d[1].atan2(d[0]);
        let key = ((mid[0] / CHUNK_M).floor() as i32, (mid[1] / CHUNK_M).floor() as i32);
        let list = self.chunks.entry(key).or_default();
        let id = list.len() as u32;
        list.push(BoxPart {
            half,
            radius: margin(half.iter().cloned().fold(f32::MAX, f32::min)),
            center: [mid[0], ground + height / 2.0 - 0.1, mid[1]],
            rot: [0.0, (yaw / 2.0).sin(), 0.0, (yaw / 2.0).cos()],
            id,
        });
    }

    /// The boxes of chunk `key`, for comparing against Godot's bodies.
    pub fn chunk(&self, key: (i32, i32)) -> &[BoxPart] {
        self.chunks.get(&key).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn update(&mut self, gw: &mut GodotWorld, x: f32, z: f32) {
        let dist = |k: &(i32, i32)| {
            let (ox, oz) = (k.0 as f32 * CHUNK_M, k.1 as f32 * CHUNK_M);
            let dx = (ox - x).max(x - (ox + CHUNK_M)).max(0.0);
            let dz = (oz - z).max(z - (oz + CHUNK_M)).max(0.0);
            (dx * dx + dz * dz).sqrt()
        };
        let mut far: Vec<(i32, i32)> = self.live.keys().copied().filter(|k| dist(k) > FENCE_REACH_M * 2.0).collect();
        far.sort_unstable();
        for k in far {
            gw.remove(self.live.remove(&k).unwrap());
        }
        let mut near: Vec<(i32, i32)> = self.chunks.keys().copied().filter(|k| dist(k) <= FENCE_REACH_M && !self.live.contains_key(k)).collect();
        near.sort_unstable();
        for k in near {
            let id = gw.add_static(&Shape::compound_boxes(&self.chunks[&k]), [0.0; 3], 1, 1);
            gw.set_name(id, "Collision");
            self.live.insert(k, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_trees_below_the_hitbox_height_are_saplings() {
        let tree = |x: f32, h: f32| [1.0, 0.0, 0.0, x, 0.0, h, 0.0, 0.0, 0.0, 0.0, 1.0, 10.0];
        let xf = [tree(10.0, 2.0), tree(20.0, 9.0), tree(80.0, 2.0)].concat();
        let p = TreeParams { radius: 0.3, height: 3.0, min_hitbox_height: 6.0, full_height: 22.0, collision_m: 60.0 };
        let trees = Trees::new(xf, vec![0, 3], 1, 100.0, p);
        assert_eq!(trees.saplings([0.0, 0.0], 50.0), vec![[10.0, 10.0]]);
    }
}
