//! Ground cover (grass, bushes) the game keeps built around the car, as `ground_cover.gd`'s tile streaming does; the app draws from these tufts.
use std::collections::BTreeMap;
use terrain::placement::placements;

pub const TILE: f64 = 32.0;
const DIAG: f64 = TILE * 0.71;
const CORE_RING: i64 = 1;
const EXTRA_TILES_PER_TICK: usize = 2;

/// One cover layer's tufts in a tile: key `"<kind>:<layer>"`, whether it is the far (bush dome) set, 12 floats per tuft.
pub struct Layer {
    pub key: String,
    pub far: bool,
    pub data: Vec<f32>,
}

#[derive(Default)]
pub struct Cover {
    pub tiles: BTreeMap<[i64; 2], Vec<Layer>>,
    rev: u32,
}

impl Cover {
    /// Changes whenever a tile is built or dropped, so a drawer knows to re-pick what to show.
    pub fn rev(&self) -> u32 {
        self.rev
    }

    /// Builds the tiles within `far_reach` of `at` (the 3x3 around it always, the rest a couple per tick, nearest first) and drops the far ones.
    pub fn stream(&mut self, at: [f64; 2], far_reach: f64, grid: i64, cov: &[u8], kinds: &serde_json::Value, height: &dyn Fn(f64, f64) -> f64) {
        if cov.is_empty() {
            return;
        }
        let reach = far_reach + DIAG;
        let before = self.tiles.len();
        self.tiles.retain(|t, _| centre_dist(*t, at) <= reach + TILE);
        let mut dropped = before != self.tiles.len();
        let core = [(at[0] / TILE).floor() as i64, (at[1] / TILE).floor() as i64];
        let limit = grid as f64 * 0.5 + TILE;
        let mut missing = Vec::new();
        for tz in ((at[1] - reach) / TILE).floor() as i64..=((at[1] + reach) / TILE).floor() as i64 {
            for tx in ((at[0] - reach) / TILE).floor() as i64..=((at[0] + reach) / TILE).floor() as i64 {
                let t = [tx, tz];
                let (cx, cz) = ((tx as f64 + 0.5) * TILE, (tz as f64 + 0.5) * TILE);
                if !self.tiles.contains_key(&t) && centre_dist(t, at) <= reach && cx.abs() < limit && cz.abs() < limit {
                    missing.push(t);
                }
            }
        }
        missing.sort_by(|a, b| centre_dist(*a, at).total_cmp(&centre_dist(*b, at)));
        let mut extra = 0;
        for t in missing {
            let is_core = (t[0] - core[0]).abs().max((t[1] - core[1]).abs()) <= CORE_RING;
            if !is_core {
                if extra == EXTRA_TILES_PER_TICK {
                    continue;
                }
                extra += 1;
            }
            let end = [((t[0] + 1) as f64 * TILE) as f32, ((t[1] + 1) as f64 * TILE) as f32];
            let placed = placements(cov, grid, kinds, [0.0, 0.0], 1.0, height, 1.0, Some(([(t[0] as f64 * TILE) as f32, (t[1] as f64 * TILE) as f32], end)));
            let near = placed.near.into_iter().map(|(key, data)| Layer { key, far: false, data });
            let far = placed.far.into_iter().map(|(key, data)| Layer { key, far: true, data });
            self.tiles.insert(t, near.chain(far).collect());
            dropped = true;
        }
        if dropped {
            self.rev = self.rev.wrapping_add(1);
        }
    }
}

fn centre_dist(t: [i64; 2], at: [f64; 2]) -> f64 {
    let (cx, cz) = ((t[0] as f64 + 0.5) * TILE, (t[1] as f64 + 0.5) * TILE);
    ((cx - at[0]).powi(2) + (cz - at[1]).powi(2)).sqrt()
}
