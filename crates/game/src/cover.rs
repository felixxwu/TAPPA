//! Ground cover (grass, bushes) the game keeps built around the car, streamed by tile; the app draws from these tufts.
use std::collections::{BTreeMap, BTreeSet};
use terrain::cover::COVER_TILE as TILE;
use terrain::placement::placements;

const DIAG: f64 = TILE * 0.71;
const CORE_RING: i64 = 1;
const EXTRA_TILES_PER_TICK: usize = 2;

pub struct Layer {
    pub key: String,
    pub far: bool,
    pub data: Vec<f32>,
}

pub fn build_tile(grid: i64, cov: &[u8], kinds: &serde_json::Value, tile: [i64; 2], height: &dyn Fn(f64, f64) -> f64) -> Vec<Layer> {
    let placed = placements(cov, grid, kinds, tile, height);
    let near = placed.near.into_iter().map(|(key, data)| Layer { key, far: false, data });
    let far = placed.far.into_iter().map(|(key, data)| Layer { key, far: true, data });
    near.chain(far).collect()
}

#[derive(Default)]
pub struct Cover {
    pub tiles: BTreeMap<[i64; 2], Vec<Layer>>,
    building: BTreeSet<[i64; 2]>,
}

impl Cover {
    pub fn stream(&mut self, at: [f64; 2], far_reach: f64, grid: i64, build: impl Fn([i64; 2]) -> Vec<Layer>) {
        self.building.clear();
        for t in self.wanted(at, far_reach, grid) {
            self.tiles.insert(t, build(t));
        }
    }

    pub fn request(&mut self, at: [f64; 2], far_reach: f64, grid: i64) -> Vec<[i64; 2]> {
        let wanted = self.wanted(at, far_reach, grid);
        self.building.extend(&wanted);
        wanted
    }

    pub fn attach(&mut self, tile: [i64; 2], layers: Vec<Layer>) {
        if self.building.remove(&tile) {
            self.tiles.insert(tile, layers);
        }
    }

    fn wanted(&mut self, at: [f64; 2], far_reach: f64, grid: i64) -> Vec<[i64; 2]> {
        let reach = far_reach + DIAG;
        let keep = |t: &[i64; 2]| centre_dist(*t, at) <= reach + TILE;
        self.tiles.retain(|t, _| keep(t));
        self.building.retain(keep);
        let core = [(at[0] / TILE).floor() as i64, (at[1] / TILE).floor() as i64];
        let limit = grid as f64 * 0.5 + TILE;
        let mut missing = Vec::new();
        for tz in ((at[1] - reach) / TILE).floor() as i64..=((at[1] + reach) / TILE).floor() as i64 {
            for tx in ((at[0] - reach) / TILE).floor() as i64..=((at[0] + reach) / TILE).floor() as i64 {
                let t = [tx, tz];
                let (cx, cz) = ((tx as f64 + 0.5) * TILE, (tz as f64 + 0.5) * TILE);
                let had = self.tiles.contains_key(&t) || self.building.contains(&t);
                if !had && centre_dist(t, at) <= reach && cx.abs() < limit && cz.abs() < limit {
                    missing.push(t);
                }
            }
        }
        missing.sort_by(|a, b| centre_dist(*a, at).total_cmp(&centre_dist(*b, at)));
        let mut extra = 0;
        missing.retain(|t| {
            let is_core = (t[0] - core[0]).abs().max((t[1] - core[1]).abs()) <= CORE_RING;
            extra += usize::from(!is_core);
            is_core || extra <= EXTRA_TILES_PER_TICK
        });
        missing
    }
}

fn centre_dist(t: [i64; 2], at: [f64; 2]) -> f64 {
    let (cx, cz) = ((t[0] as f64 + 0.5) * TILE, (t[1] as f64 + 0.5) * TILE);
    ((cx - at[0]).powi(2) + (cz - at[1]).powi(2)).sqrt()
}
