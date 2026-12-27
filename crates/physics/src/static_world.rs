//! The level's standing obstacles in the Jolt world: the baked trees as per-tile hitbox bodies, felled by the car.

use crate::world::GameWorld;
use crate::{BoxPart, Shape};
use props::{clear_of_road, Bush, FenceLine};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const TILE_M: f32 = 100.0;
const MARGIN_FRACTION: f32 = 0.08;
const DEFAULT_MARGIN: f32 = 0.04;
const GROUND_LIFT: f32 = 0.2;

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

pub fn trunk_widths(kinds: &[String], c: &Value) -> Vec<f32> {
    let share = c["tree_trunk_solid_share"].as_f64().unwrap() as f32;
    let species = |kind: &String| kind.rsplit('/').next().and_then(|f| f.split('.').next()).map(str::to_owned).unwrap_or_default();
    kinds.iter().map(|k| c["tree_trunk_width_fracs"][species(k)].as_f64().map_or(0.0, |w| w as f32 * share)).collect()
}

struct TileBody {
    body: u32,
    ids: Vec<u32>,
}

pub struct Trees {
    xf: Arc<Vec<f32>>,
    tile_first: Vec<i32>,
    tile_n: i64,
    size: f32,
    pub params: TreeParams,
    tiles: HashMap<usize, TileBody>,
    fallen: HashSet<u32>,
    kind: Vec<u8>,
    trunk_widths: Vec<f32>,
}

impl Trees {
    pub fn new(xf: impl Into<Arc<Vec<f32>>>, tile_first: Vec<i32>, tile_n: i64, level_size: f64, params: TreeParams) -> Trees {
        Trees { xf: xf.into(), tile_first, tile_n, size: level_size as f32, params, tiles: HashMap::new(), fallen: HashSet::new(), kind: Vec::new(), trunk_widths: Vec::new() }
    }

    pub fn with_trunks(mut self, kind: Vec<u8>, trunk_widths: Vec<f32>) -> Trees {
        (self.kind, self.trunk_widths) = (kind, trunk_widths);
        self
    }

    fn half_width(&self, i: u32) -> f32 {
        let k = i as usize * 12;
        let crown = self.xf[k].hypot(self.xf[k + 8]);
        let trunk = self.kind.get(i as usize).and_then(|&n| self.trunk_widths.get(n as usize)).unwrap_or(&0.0);
        (crown * trunk * 0.5).max(self.params.radius)
    }

    pub fn transforms(&self) -> &Arc<Vec<f32>> {
        &self.xf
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
        let parts: Vec<BoxPart> = ids
            .iter()
            .enumerate()
            .map(|(n, &i)| {
                let wide = self.half_width(i);
                let half = [wide, self.params.height * 0.5, wide];
                BoxPart { half, radius: margin(wide.min(half[1])), center: self.center(i), rot: [0.0, 0.0, 0.0, 1.0], id: n as u32 }
            })
            .collect();
        Shape::compound_boxes(&parts)
    }

    pub fn center(&self, i: u32) -> [f32; 3] {
        let k = i as usize * 12;
        [self.xf[k + 3], self.xf[k + 7] + GROUND_LIFT + self.params.height * 0.5, self.xf[k + 11]]
    }

    pub fn saplings(&self, min: [f32; 2], size: f32, radius: f64) -> Vec<Bush> {
        let reach = size * 0.5;
        let mut out = Vec::new();
        for i in self.cells_near(min[0] + reach, min[1] + reach, reach) {
            for id in self.tile_first[i] as u32..self.tile_first[i + 1] as u32 {
                let [x, _, z] = self.center(id);
                let inside = (min[0]..min[0] + size).contains(&x) && (min[1]..min[1] + size).contains(&z);
                let [height, foot] = [5, 7].map(|k| self.xf[id as usize * 12 + k]);
                if inside && height < self.params.min_hitbox_height {
                    out.push(Bush { foot: [x, foot, z].map(f64::from), height: height as f64, radius, yaw: 0.0, scale: 1.0 });
                }
            }
        }
        out
    }

    pub fn update(&mut self, gw: &mut GameWorld, spots: &[[f32; 2]]) {
        let near = self.params.collision_m;
        let mut far: Vec<usize> = self.tiles.keys().copied().filter(|&i| spots.iter().all(|&[x, z]| self.distance_to(i, x, z) > near * 2.0)).collect();
        far.sort_unstable();
        for i in far {
            gw.remove(self.tiles.remove(&i).unwrap().body);
        }
        for &[x, z] in spots {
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
    }

    pub fn hit(&self, body: u32, sub: u32) -> Option<(u32, f64)> {
        let t = self.tiles.values().find(|t| t.body == body)?;
        let idx = *t.ids.get(sub as usize)?;
        let h = self.xf[idx as usize * 12 + 5] / self.params.full_height;
        Some((idx, h.clamp(0.0, 1.0) as f64))
    }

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

    pub fn fell(&mut self, gw: &mut GameWorld, idx: u32) -> bool {
        if !self.fallen.insert(idx) {
            return false;
        }
        let Some(key) = self.tiles.iter().find(|(_, t)| t.ids.contains(&idx)).map(|(k, _)| *k) else { return true };
        let tile = self.tiles.get_mut(&key).unwrap();
        tile.ids.retain(|&i| i != idx);
        let (body, ids) = (tile.body, tile.ids.clone());
        if ids.is_empty() {
            self.tiles.remove(&key);
            gw.remove(body);
            return true;
        }
        let shape = self.shape(&ids);
        gw.world.set_body_shape(body, &shape);
        true
    }

    pub fn stand_all(&mut self, gw: &mut GameWorld) {
        let mut fallen: Vec<u32> = std::mem::take(&mut self.fallen).into_iter().collect();
        fallen.sort_unstable();
        for idx in fallen {
            let tile = self.tile_first.partition_point(|&first| first as u32 <= idx) - 1;
            if let Some(t) = self.tiles.remove(&tile) {
                gw.remove(t.body);
            }
        }
    }
}

const CHUNK_M: f32 = 250.0;
const FENCE_REACH_M: f32 = 150.0;

pub struct Fences {
    chunks: HashMap<(i32, i32), Vec<BoxPart>>,
    live: HashMap<(i32, i32), u32>,
}

fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

impl Fences {
    pub fn new(fences: &[Value], height: &dyn Fn(f64, f64) -> f64, road: &dyn Fn(f64, f64) -> (f32, f32)) -> Fences {
        let mut f = Fences { chunks: HashMap::new(), live: HashMap::new() };
        let clear = |x: f32, z: f32| {
            let (distance, half_width) = road(x as f64, z as f64);
            clear_of_road(distance, half_width)
        };
        let ground = |p: [f32; 2]| height(p[0] as f64, p[1] as f64) as f32;
        for fence in fences {
            let pts: Vec<[f32; 2]> = fence["pts"].as_array().map(|a| a.iter().map(|p| [p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32]).collect()).unwrap_or_default();
            let hedge = fence["kind"].as_str() == Some("hedge");
            for w in FenceLine::new(hedge, &pts, &clear).standing() {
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

    pub fn chunk(&self, key: (i32, i32)) -> &[BoxPart] {
        self.chunks.get(&key).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn update(&mut self, gw: &mut GameWorld, spots: &[[f32; 2]]) {
        let dist = |k: &(i32, i32)| {
            let (ox, oz) = (k.0 as f32 * CHUNK_M, k.1 as f32 * CHUNK_M);
            let to = |&[x, z]: &[f32; 2]| {
                let dx = (ox - x).max(x - (ox + CHUNK_M)).max(0.0);
                let dz = (oz - z).max(z - (oz + CHUNK_M)).max(0.0);
                (dx * dx + dz * dz).sqrt()
            };
            spots.iter().map(to).fold(f32::MAX, f32::min)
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
        let tree = |x: f32, h: f32| [1.0, 0.0, 0.0, x, 0.0, h, 0.0, 5.0, 0.0, 0.0, 1.0, 10.0];
        let xf = [tree(10.0, 2.0), tree(20.0, 9.0), tree(80.0, 2.0)].concat();
        let p = TreeParams { radius: 0.3, height: 3.0, min_hitbox_height: 6.0, full_height: 22.0, collision_m: 60.0 };
        let trees = Trees::new(xf, vec![0, 3], 1, 100.0, p);
        assert_eq!(trees.saplings([0.0, 0.0], 50.0, 1.5), vec![Bush { foot: [10.0, 5.0, 10.0], height: 2.0, radius: 1.5, yaw: 0.0, scale: 1.0 }]);
    }
}
