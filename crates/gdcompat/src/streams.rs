//! Seeded RNG streams (`rng_streams.gd`) and the order-independent scatter hash (`scatter_math.gd`).

use crate::hash::{hash, Value};
use crate::{fnv1a32, Rng};
use std::collections::HashSet;

pub const CELL_M: f32 = 0.5;

/// `RngStreams.make`: the same (game_seed, name, id) always draws the same numbers.
pub fn make_stream(game_seed: i64, name: &str, id: i64) -> Rng {
    Rng::new(fnv1a32(&format!("{game_seed}/{name}/{id}")) as u64)
}

/// `ScatterMath.hash01`: a pure pseudo-random in [0, 1) for (cx, cz, seed, salt).
pub fn hash01(cx: i64, cz: i64, seed: i64, salt: i64) -> f64 {
    let h = hash(&Value::Array(vec![Value::Int(cx), Value::Int(cz), Value::Int(seed), Value::Int(salt)]));
    (h as i64 % 1000003) as f64 / 1000003.0
}

/// `ScatterMath.cell_of`: the road-grid cell containing world-XZ point (x, z).
pub fn cell_of(x: f32, z: f32) -> (i32, i32) {
    ((x / CELL_M).floor() as i32, (z / CELL_M).floor() as i32)
}

pub fn on_road(x: f32, z: f32, road_cells: &HashSet<(i32, i32)>) -> bool {
    road_cells.contains(&cell_of(x, z))
}
