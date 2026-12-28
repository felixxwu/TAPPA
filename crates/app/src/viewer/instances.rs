//! Which trees, tufts, buildings and ground chunks are drawn now: the key that names each, and the instance it becomes.

use super::layout::{translation, Layout, Tufts};
use super::load::Kept;
use super::TUNED;
use crate::stream::{Keys, Swap, Want};
use assets::bake::LevelBake;
use game::Game;
use render::Instance;
use std::collections::{BTreeMap, HashMap};

const NEAR_TILE_M: f32 = 24.0;
const CHUNK_M: f32 = 96.0;
const COVER_CELL_M: f32 = 8.0;
const COVER_CULL_SLACK_M: f64 = COVER_CELL_M as f64 * 1.5;
const TERRAIN_DROP_M: [f32; 4] = [0.0, 0.4, 1.2, 4.0];
const HORIZON_REACH_M: f32 = 820.0;
const HORIZON_SINK_M: f32 = 30.0;
const TREES_ALWAYS_DRAWN_M: f64 = 100.0;
const TERRAIN: u64 = 1 << 60;
const COVER: u64 = 2 << 60;
const TREE: u64 = 3 << 60;
const BUILDING: u64 = 4 << 60;
pub(super) const LINE: u64 = 5 << 60;
pub(super) const TRAPS: u64 = 6 << 60;
const KIND_MASK: u64 = 0xF << 60;
const GAME_COVER: u64 = COVER | 1 << 59;
pub(super) const ALL_BUT_COVER: u64 = 0;
pub(super) const COVER_PART: u64 = 1;
const TILE_BIAS: i64 = 2048;
const COORD_BIAS: i64 = 1 << 19;
const TILES_PER_CHUNK: usize = (CHUNK_M / NEAR_TILE_M) as usize;
const ALL_TILES: i64 = (1 << (TILES_PER_CHUNK * TILES_PER_CHUNK)) - 1;
pub(super) type Cuts = HashMap<u64, Vec<u8>, foldhash::fast::FixedState>;

#[derive(Default)]
pub(super) struct GroundShown {
    rev: Option<u64>,
    pub(super) keys: Keys,
    pub(super) cuts: Cuts,
}

impl GroundShown {
    pub(super) fn follow(&mut self, streamer: Option<&game::streamer::Streamer>, layout: &Layout) -> bool {
        let rev = streamer.map(|s| s.ground_rev());
        if rev == self.rev {
            return false;
        }
        self.rev = rev;
        self.cuts.clear();
        let keys = streamer.map(|s| ground_keys(&s.chunks, &s.horizon_cut, &s.holes, layout, &mut self.cuts)).unwrap_or_default();
        let changed = keys != self.keys;
        self.keys = keys;
        changed
    }
}

#[derive(Default)]
pub(super) struct RoadTrees {
    row: Option<i64>,
    ids: Vec<i32>,
}

impl RoadTrees {
    pub(super) fn seen_from(&mut self, bake: &LevelBake, row: i64) -> &[i32] {
        if self.row != Some(row) {
            self.ids = bake.decoded_row_from(self.row.unwrap_or(-1), &self.ids, row);
            self.row = Some(row);
        }
        &self.ids
    }
}

fn tuft_of(tufts: &Tufts, layer: &str, far: bool) -> Option<usize> {
    tufts.get(layer)?[far as usize]
}

fn drawn_trees(bake: &LevelBake, from_road: &[i32], eye: [f32; 2]) -> Vec<i32> {
    let mut trees = from_road.to_vec();
    for id in bake.trees_near(eye[0], eye[1], TREES_ALWAYS_DRAWN_M) {
        if from_road.binary_search(&id).is_err() {
            trees.push(id);
        }
    }
    trees
}

pub(super) fn wanted_but_cover(inp: &Kept, layout: &Layout, from_road: &[i32], ground: &Keys, game: &Game, eye: [f32; 2]) -> (Keys, usize) {
    let mut keys = ground.clone();
    let trees = drawn_trees(&inp.bake.raw, from_road, eye);
    keys.extend(trees.iter().map(|&id| match game.felled.is_fallen(id as u32) {
        true => TREE | (game.felled.rev() as u64 & 0xFFFF) << 24 | id as u64,
        false => TREE | id as u64,
    }));
    for i in 0..layout.buildings.len() {
        keys.insert(BUILDING | i as u64);
    }
    (keys, trees.len())
}

fn game_cover_key(t: [i64; 2], li: usize, k: usize) -> u64 {
    GAME_COVER | ((t[0] + TILE_BIAS) as u64 & 0xFFF) << 44 | ((t[1] + TILE_BIAS) as u64 & 0xFFF) << 32 | (li as u64 & 0xFF) << 24 | k as u64
}

fn game_cover_layer(cover: &game::cover::Cover, at: u64) -> Option<&game::cover::Layer> {
    let t = [(at >> 44 & 0xFFF) as i64 - TILE_BIAS, (at >> 32 & 0xFFF) as i64 - TILE_BIAS];
    cover.tiles.get(&t)?.get((at >> 24 & 0xFF) as usize)
}

#[derive(Default)]
pub(super) struct LayerShown {
    on: Vec<bool>,
    count: usize,
    bounds: [[f32; 2]; 2],
}

impl LayerShown {
    fn new(layer: &game::cover::Layer, drawable: bool) -> LayerShown {
        if !drawable {
            return LayerShown::default();
        }
        let spots = || layer.data.chunks_exact(12).map(|at| glam::Vec2::new(at[3], at[11]));
        let bounds = [spots().fold(glam::Vec2::MAX, glam::Vec2::min).to_array(), spots().fold(glam::Vec2::MIN, glam::Vec2::max).to_array()];
        LayerShown { on: vec![false; layer.data.len() / 12], count: 0, bounds }
    }

    fn already_right(&self, eye: [f32; 2], reach: f64) -> bool {
        let [lo, hi] = self.bounds;
        let away = |gap: fn(f64, f64) -> f64| (0..2).map(|i| gap(lo[i] as f64 - eye[i] as f64, eye[i] as f64 - hi[i] as f64).powi(2)).sum::<f64>().sqrt();
        match self.count {
            0 => self.on.is_empty() || away(|before, after| before.max(after).max(0.0)) > reach,
            n => n == self.on.len() && away(|before, after| before.min(after)) <= reach,
        }
    }
}

pub(super) struct TileShown {
    picked_from: [i64; 2],
    layers: Vec<LayerShown>,
}

fn tuft_index(at: u64) -> usize {
    (at & 0xFF_FFFF) as usize
}

pub(super) type CoverShown = BTreeMap<[i64; 2], TileShown>;

pub(super) fn camera_cell(eye: [f32; 2]) -> [i64; 2] {
    eye.map(|v| (v / COVER_CELL_M).floor() as i64)
}

fn staggered_cell(t: [i64; 2], eye: [f32; 2]) -> [i64; 2] {
    let shift = (t[0] + 3 * t[1]).rem_euclid(COVER_CELL_M as i64) as f32;
    camera_cell(eye.map(|v| v + shift))
}

pub(super) fn cover_changes(tufts: &Tufts, cover: &game::cover::Cover, eye: [f32; 2], shown: &mut CoverShown) -> Swap {
    let mut swap = Swap::default();
    for (t, tile) in shown.extract_if(.., |t, _| !cover.tiles.contains_key(t)) {
        for (li, layer) in tile.layers.iter().enumerate() {
            swap.gone.extend(layer.on.iter().enumerate().filter(|(_, on)| **on).map(|(k, _)| game_cover_key(t, li, k)));
        }
    }
    for (&t, layers) in &cover.tiles {
        let cell = staggered_cell(t, eye);
        let tile = shown.entry(t).or_insert_with(|| TileShown { picked_from: [i64::MIN; 2], layers: layers.iter().map(|l| LayerShown::new(l, tuft_of(tufts, &l.key, l.far).is_some())).collect() });
        if tile.picked_from != cell {
            tile.picked_from = cell;
            for (li, (layer, shown)) in layers.iter().zip(&mut tile.layers).enumerate() {
                pick_tufts(layer, eye, shown, &mut |k, near| if near { &mut swap.come } else { &mut swap.gone }.push(game_cover_key(t, li, k)));
            }
        }
    }
    swap
}

fn pick_tufts(layer: &game::cover::Layer, eye: [f32; 2], shown: &mut LayerShown, flipped: &mut dyn FnMut(usize, bool)) {
    let reach_m = TUNED.cover_reach_m[layer.far as usize] as f64 + COVER_CULL_SLACK_M;
    if shown.already_right(eye, reach_m) {
        return;
    }
    let reach = reach_m.powi(2);
    for (k, (at, on)) in layer.data.chunks_exact(12).zip(&mut shown.on).enumerate() {
        let (dx, dz) = (at[3] as f64 - eye[0] as f64, at[11] as f64 - eye[1] as f64);
        let near = dx * dx + dz * dz <= reach;
        if near != *on {
            *on = near;
            shown.count = if near { shown.count + 1 } else { shown.count - 1 };
            flipped(k, near);
        }
    }
}

pub(super) struct Wanted<'a> {
    inp: &'a Kept,
    layout: &'a Layout,
    game: &'a Game,
    cuts: &'a Cuts,
    cover_layer: Option<(u64, &'a game::cover::Layer, u32)>,
}

impl<'a> Wanted<'a> {
    pub(super) fn new(inp: &'a Kept, layout: &'a Layout, game: &'a Game, cuts: &'a Cuts) -> Wanted<'a> {
        Wanted { inp, layout, game, cuts, cover_layer: None }
    }

    fn cover_layer(&mut self, at: u64) -> (&'a game::cover::Layer, u32) {
        let id = at >> 24;
        match self.cover_layer {
            Some((held, layer, mesh)) if held == id => (layer, mesh),
            _ => {
                let layer = game_cover_layer(&self.game.cover, at).expect("a cover key outlived its tile");
                let mesh = self.layout.mesh_ids[tuft_of(&self.layout.tufts, &layer.key, layer.far).unwrap_or(0)];
                self.cover_layer = Some((id, layer, mesh));
                (layer, mesh)
            }
        }
    }

    pub(super) fn instance(&mut self, key: u64) -> Want {
        let (inp, layout, cuts, felled) = (self.inp, self.layout, self.cuts, &self.game.felled);
        let (chunks, ground) = (self.game.streamer.as_ref().map(|s| &s.chunks), self.game.streamer.as_ref().map(|s| &*s.terrain));
        let bake = &inp.bake.raw;
        let at = key & !KIND_MASK;
        let mesh = |m: usize| layout.mesh_ids[m];
        let rows12 = |f: &[f32]| [[f[0], f[1], f[2], f[3]], [f[4], f[5], f[6], f[7]], [f[8], f[9], f[10], f[11]]];
        let inst = |rows, mesh_id, draw_distance, custom| Instance { rows, mesh_id, draw_distance, lod_range: 0.0, custom };
        match key & KIND_MASK {
            TERRAIN => chunks.and_then(|c| game_terrain(layout, c, cuts.get(&key), at)).unwrap_or_else(|| Want { instance: bytemuck::Zeroable::zeroed(), terrain: None }),
            COVER => {
                let (layer, mesh) = self.cover_layer(at & !(1 << 59));
                let k = tuft_index(at);
                let far = layer.far as usize;
                let at = &layer.data[k * 12..k * 12 + 12];
                let snow = ground.map_or(0.0, |t| t.snow_at(at[3] as f64, at[11] as f64));
                Want { instance: inst(rows12(at), mesh, TUNED.cover_reach_m[far], far as f32 + snow as f32 * 0.25), terrain: None }
            }
            TREE => {
                let id = (at & 0xFF_FFFF) as usize;
                let mut rows = rows12(&bake.tree_xf[id * 12..id * 12 + 12]);
                if let Some(t) = felled.pose(id as u32) {
                    rows = std::array::from_fn(|i| [t.basis.rows[i][0], t.basis.rows[i][1], t.basis.rows[i][2], [t.origin.x, t.origin.y, t.origin.z][i]]);
                }
                let snow = ground.is_some_and(|t| t.snow()) as usize;
                let kind = bake.tree_kind[id] as usize;
                let layer = inp.tree_layer_of[snow].get(kind).copied().unwrap_or(0.0);
                Want { instance: inst(rows, mesh(layout.card), TUNED.tree_draw_m, layer), terrain: None }
            }
            LINE => {
                let (m, rows) = layout.active[(at & 0xFFFF) as usize];
                Want { instance: inst(rows, mesh(m), TUNED.tree_draw_m, 0.0), terrain: None }
            }
            TRAPS => {
                let (rows, reach) = layout.traps.unwrap_or_default();
                Want { instance: Instance { rows, mesh_id: mesh(layout.trap_slot.0), draw_distance: 1.0e6, lod_range: reach, custom: 0.0 }, terrain: None }
            }
            _ => {
                let (m, rows) = layout.buildings[at as usize];
                Want { instance: inst(rows, mesh(m), TUNED.tree_draw_m, 0.0), terrain: None }
            }
        }
    }
}

fn ground_key(level: u8, coord: [i64; 2], tag: i64) -> u64 {
    TERRAIN | (level as u64) << 56 | ((tag & 0xFFFF) as u64) << 40 | ((coord[0] + COORD_BIAS) as u64 & 0xFFFFF) << 20 | ((coord[1] + COORD_BIAS) as u64 & 0xFFFFF)
}

fn ground_of(at: u64) -> (u8, [i64; 2]) {
    let c = |shift: u32| (at >> shift & 0xFFFFF) as i64 - COORD_BIAS;
    ((at >> 56 & 0x3) as u8, [c(20), c(0)])
}

fn ground_tag(at: u64) -> i64 {
    (at >> 40 & 0xFFFF) as i64
}

pub(super) fn ground_keys(chunks: &HashMap<(u8, [i64; 2]), terrain::Chunk>, horizon_cut: &BTreeMap<[i64; 2], Vec<u8>>, holes: &BTreeMap<[i64; 2], i64>, layout: &Layout, cuts: &mut Cuts) -> Keys {
    let covered = |level: u8, coord: &[i64; 2]| if level == 1 || level == 2 { holes.get(coord).copied().unwrap_or(0) } else { 0 };
    chunks
        .iter()
        .filter(|((level, coord), _)| layout.levels.contains_key(&(*level as i64)) && !(*level == 2 && chunks.contains_key(&(1, *coord))) && covered(*level, coord) != ALL_TILES)
        .map(|((level, coord), c)| {
            if *level != 3 {
                return ground_key(*level, *coord, if *level == 0 { c.stitch } else { covered(*level, coord) });
            }
            let cut = horizon_cut.get(coord).cloned().unwrap_or_default();
            let key = ground_key(3, *coord, cut_tag(&cut) as i64);
            cuts.insert(key, cut);
            key
        })
        .collect()
}

fn cut_tag(cut: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    cut.hash(&mut h);
    if cut.is_empty() { 0 } else { h.finish() & 0xFFFF }
}

fn horizon_cells() -> usize {
    terrain::Settings::default().horizon_blocks() as usize
}

fn sunk_vertices(cut: Option<&Vec<u8>>) -> Vec<bool> {
    let Some(cut) = cut.filter(|c| !c.is_empty()) else { return Vec::new() };
    let h = horizon_cells();
    let n = h + 1;
    let cell = |x: i64, z: i64| x < 0 || z < 0 || x >= h as i64 || z >= h as i64 || cut[z as usize * h + x as usize] == 1;
    (0..n * n).map(|i| { let (x, z) = ((i % n) as i64, (i / n) as i64); cell(x - 1, z - 1) && cell(x, z - 1) && cell(x - 1, z) && cell(x, z) }).collect()
}

fn terrain_reach(level: i64) -> f32 {
    if level == 3 { HORIZON_REACH_M } else { 0.0 }
}

fn sink(sunk: &[bool], i: usize) -> f32 {
    if sunk.get(i).copied().unwrap_or(false) { HORIZON_SINK_M } else { 0.0 }
}

fn covered_vertices(mask: i64, n: usize, cells_per_tile: usize) -> Vec<bool> {
    if mask == 0 {
        return Vec::new();
    }
    let cell = |x: i64, z: i64| {
        let last = n as i64 - 2;
        x < 0 || z < 0 || x > last || z > last || terrain::covered(mask, x as usize, z as usize, cells_per_tile, TILES_PER_CHUNK)
    };
    let mut out: Vec<bool> = (0..n * n).map(|i| { let (x, z) = ((i % n) as i64, (i / n) as i64); cell(x - 1, z - 1) && cell(x, z - 1) && cell(x - 1, z) && cell(x, z) }).collect();
    let skirts: Vec<bool> = terrain::perimeter(n).iter().map(|&v| out[v as usize]).collect();
    out.extend(skirts);
    out
}

fn game_terrain(layout: &Layout, chunks: &HashMap<(u8, [i64; 2]), terrain::Chunk>, cut: Option<&Vec<u8>>, at: u64) -> Option<Want> {
    let (level, coord) = ground_of(at);
    let c = chunks.get(&(level, coord))?;
    let n = (CHUNK_M as f64 / c.job.stride).round() as usize + 1;
    let (sunk, collapse) = if level == 1 || level == 2 { (covered_vertices(ground_tag(at), n, (NEAR_TILE_M as f64 / c.job.stride).round() as usize), true) } else { (sunk_vertices(cut), false) };
    let l = *layout.levels.get(&(level as i64))?;
    let a = &c.arrays;
    if a.verts.len() != layout.vertex_counts[l] {
        return None;
    }
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for v in &a.verts {
        lo = [lo[0].min(v[0]), lo[1].min(v[2])];
        hi = [hi[0].max(v[0]), hi[1].max(v[2])];
    }
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let mut out: Vec<[f32; 4]> = Vec::with_capacity(a.verts.len() * 3);
    let floor = a.verts.iter().map(|v| v[1]).fold(f32::MAX, f32::min) - HORIZON_SINK_M;
    for i in 0..a.verts.len() {
        let (v, uv, uv2) = (a.verts[i], a.uvs[i], a.uv2s[i]);
        if collapse && sunk.get(i).copied().unwrap_or(false) {
            out.push([0.0, floor, 0.0, uv[0]]);
        } else {
            out.push([v[0] - mid[0], v[1] - sink(&sunk, i), v[2] - mid[1], uv[0]]);
        }
        out.push(a.colors[i]);
        out.push([uv[1], uv2[0], uv2[1], 0.0]);
    }
    let rows = translation([c.job.origin[0] + mid[0], -TERRAIN_DROP_M[level as usize], c.job.origin[1] + mid[1]]);
    let instance = Instance { rows, mesh_id: layout.terrain_ids[l], draw_distance: 1.0e6, lod_range: terrain_reach(level as i64), custom: 0.0 };
    Some(Want { instance, terrain: Some((l, bytemuck::cast_slice(&out).to_vec())) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_key_finds_its_own_tuft_again() {
        let layer = |key: &str| game::cover::Layer { key: key.into(), far: false, data: vec![0.0; 36] };
        let mut cover = game::cover::Cover::default();
        cover.tiles.insert([-3, 7], vec![layer("fern:0"), layer("fern:1")]);
        let key = game_cover_key([-3, 7], 1, 2);
        assert_eq!(key & KIND_MASK, COVER);
        let at = key & !KIND_MASK & !(1 << 59);
        assert_eq!((game_cover_layer(&cover, at).unwrap().key.as_str(), tuft_index(at)), ("fern:1", 2));
        assert!(game_cover_layer(&cover, game_cover_key([3, 7], 1, 2) & !KIND_MASK).is_none(), "no such tile");
    }

    #[test]
    fn swapping_tufts_along_a_drive_keeps_exactly_those_in_reach() {
        let row = |key: &str, z: f32| game::cover::Layer { key: key.into(), far: false, data: (-200..200).flat_map(|x| [1.0, 0.0, 0.0, x as f32, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, z]).collect() };
        let mut cover = game::cover::Cover::default();
        cover.tiles.insert([0, 0], vec![row("fern:0", 0.0), row("no mesh", 0.0)]);
        cover.tiles.insert([5, 0], vec![row("fern:0", 3.0)]);
        let tufts = Tufts::from([("fern:0".into(), [Some(0), None])]);
        let (mut shown, mut drawn) = (CoverShown::new(), std::collections::BTreeSet::new());
        let mut drive = |cover: &game::cover::Cover, x: f32| {
            let swap = cover_changes(&tufts, cover, [x, 0.0], &mut shown);
            assert!(swap.gone.iter().all(|k| drawn.remove(k)), "only drawn tufts go");
            assert!(swap.come.iter().all(|k| drawn.insert(*k)), "only new tufts come");
            let picked: Vec<f32> = drawn.iter().map(|k| k & !KIND_MASK & !(1 << 59)).map(|at| (game_cover_layer(cover, at).unwrap(), tuft_index(at))).map(|(l, k)| (assert_eq!(l.key, "fern:0"), l.data[k * 12 + 3] - x).1.abs()).collect();
            (picked.len(), picked.into_iter().fold(0.0, f32::max), swap)
        };
        let reach = TUNED.cover_reach_m[0];
        for x in 0..60 {
            let (count, farthest, _) = drive(&cover, x as f32);
            assert!(count >= 2 * (2.0 * reach) as usize && farthest as f64 <= reach as f64 + 2.0 * COVER_CULL_SLACK_M, "{count} tufts up to {farthest} m at {x}");
        }
        assert!(drive(&cover, 59.0).2.is_empty(), "standing still changes nothing");
        cover.tiles.remove(&[0, 0]);
        let (count, _, swap) = drive(&cover, 59.0);
        assert!(count > 0 && swap.gone.len() >= count / 2 && swap.come.is_empty(), "a dropped tile takes its tufts along");
    }

    #[test]
    fn a_layer_is_only_left_alone_when_none_of_its_tufts_would_flip() {
        let spots: Vec<[f32; 2]> = (0..64).map(|i| [(i % 8) as f32 * 4.0, (i / 8) as f32 * 4.0]).collect();
        let layer = game::cover::Layer { key: "fern:0".into(), far: false, data: spots.iter().flat_map(|[x, z]| [1.0, 0.0, 0.0, *x, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, *z]).collect() };
        let mut shown = LayerShown::new(&layer, true);
        let mut left_alone = [0; 2];
        for step in 0..400 {
            let eye = [step as f32 - 200.0, step as f32 * 0.3 - 40.0];
            let reach = TUNED.cover_reach_m[0] as f64 + COVER_CULL_SLACK_M;
            let near = |[x, z]: &[f32; 2]| ((x - eye[0]) as f64).hypot((z - eye[1]) as f64) <= reach;
            let right = spots.iter().map(near).eq(shown.on.iter().copied());
            if shown.already_right(eye, reach) {
                assert!(right, "step {step} skipped a tuft that should flip");
                left_alone[usize::from(shown.count > 0)] += 1;
            }
            pick_tufts(&layer, eye, &mut shown, &mut |_, _| {});
            assert_eq!(shown.count, shown.on.iter().filter(|on| **on).count());
        }
        assert!(left_alone.iter().all(|n| *n > 20), "far off and close by are both cheap: {left_alone:?}");
        assert!(LayerShown::new(&layer, false).already_right([0.0; 2], 100.0), "a layer with no mesh draws nothing");
    }

    #[test]
    fn cover_tiles_are_picked_again_at_different_moments_of_a_drive_but_each_every_cell() {
        let picks = |t: [i64; 2]| (1..=64).filter(|&m| staggered_cell(t, [m as f32, 0.0]) != staggered_cell(t, [m as f32 - 1.0, 0.0])).collect::<Vec<i32>>();
        let mut moments: Vec<i32> = (0..8).map(|x| picks([x, 0])[0]).collect();
        moments.sort();
        assert_eq!(moments, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(picks([3, -5]).windows(2).all(|w| w[1] - w[0] == COVER_CELL_M as i32));
    }

    #[test]
    fn a_tree_beside_the_camera_is_drawn_even_if_the_road_never_sees_it() {
        let mut bake = LevelBake { size: 1000.0, tree_tile_n: 10, vis_every: 1, vis_add_start: vec![0, 1], vis_add: vec![0], vis_rem_start: vec![0, 0], ..Default::default() };
        for [x, z] in [[-450.0f32, -450.0], [450.0, 450.0]] {
            std::sync::Arc::make_mut(&mut bake.tree_xf).extend([1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, z]);
        }
        bake.tree_tile_first = std::iter::once(0).chain(std::iter::repeat_n(1, 99)).chain([2]).collect();
        assert_eq!(drawn_trees(&bake, &bake.decoded_row(0), [0.0, 0.0]), [0], "only what the road sees");
        assert_eq!(drawn_trees(&bake, &bake.decoded_row(0), [440.0, 450.0]), [0, 1], "the hidden tree beside the camera too");
        assert_eq!(drawn_trees(&bake, &bake.decoded_row(0), [-440.0, -450.0]), [0], "a tree in both lists once");
    }

    #[test]
    fn the_trees_seen_from_the_road_are_decoded_again_only_on_a_new_row() {
        let two_rows = LevelBake { vis_add: vec![4, 9], vis_add_start: vec![0, 1, 2], vis_rem_start: vec![0, 0, 0], ..Default::default() };
        let mut road = RoadTrees::default();
        assert_eq!(road.seen_from(&two_rows, 0), [4]);
        assert_eq!(road.seen_from(&LevelBake::default(), 0), [4], "the same row is kept, not decoded");
        assert_eq!(road.seen_from(&two_rows, 1), [4, 9]);
        assert!(road.seen_from(&two_rows, -1).is_empty(), "off the road's rows");
    }

    #[test]
    fn ground_keys_round_trip_level_coord_and_a_16_bit_tag() {
        let k = ground_key(2, [-7, 12], 0xBEEF);
        assert_eq!(ground_of(k & !KIND_MASK), (2, [-7, 12]));
        assert_eq!(ground_tag(k & !KIND_MASK), 0xBEEF);
        assert_eq!(k & KIND_MASK, TERRAIN);
    }

    #[test]
    fn horizon_blocks_cut_at_different_cells_get_different_keys() {
        let cells = horizon_cells() * horizon_cells();
        let key = |cut: &[u8]| ground_key(3, [0, 0], cut_tag(cut) as i64);
        let mut keys: Vec<u64> = (0..cells).map(|i| key(&(0..cells).map(|c| (c == i) as u8).collect::<Vec<_>>())).collect();
        keys.push(key(&[]));
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), cells + 1);
    }

    #[test]
    fn only_vertices_wholly_inside_covered_tiles_collapse() {
        let (n, per) = (9, 2);
        assert!(covered_vertices(0, n, per).is_empty());
        let one = covered_vertices(1, n, per);
        assert_eq!(one.len(), n * n + terrain::perimeter(n).len());
        assert!(one[n + 1], "inside the covered tile");
        assert!(one[0], "the chunk corner: its outside cells count as covered");
        assert!(!one[2 * n + 2], "the tile's inner corner is shared with uncovered cells");
        assert!(!one[4 * n + 4]);
        let skirt_of_corner = n * n;
        assert!(one[skirt_of_corner], "a skirt follows its grid vertex");
    }

    #[test]
    fn horizon_sinks_only_inside_covered_cells() {
        let h = horizon_cells();
        let mut cut = vec![0u8; h * h];
        for (x, z) in [(5, 5), (6, 5), (5, 6), (6, 6)] {
            cut[z * h + x] = 1;
        }
        let sunk = sunk_vertices(Some(&cut));
        assert_eq!(sunk.iter().filter(|s| **s).count(), 1);
        assert!(sunk[6 * (h + 1) + 6]);
        assert!(sunk_vertices(None).is_empty());
    }
}
