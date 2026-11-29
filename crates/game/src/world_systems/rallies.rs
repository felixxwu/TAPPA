//! `LevelRallies`' pure rules: which baked line a rally end draws and where its spectator groups stand.

use gdcompat::hash::{hash, Value as H};

const AREA_HALF_L: f64 = 25.0;
const CROWD_SIDE_M: f64 = 5.6;
const CROWD_STEP_M: f64 = 7.0;
pub const CROWD_R: f64 = 2.2;
pub const CROWD_N: usize = 6;
const CONTROL_ZONE: (f64, f64) = (-5.0, 13.0);

/// The baked variant (by seed) a rally end draws, picked by a hash of its rally and end; `None` with none baked.
pub fn variant_for(rally: &str, end: &str, seeds: &[i64]) -> Option<i64> {
    let mut sorted = seeds.to_vec();
    sorted.sort_unstable();
    let h = hash(&H::Str(&format!("{rally}/{end}"))) ;
    sorted.get(h as usize % sorted.len().max(1)).copied()
}

/// Spectator group centres {x, z} along both sides of a line at (x, z) turned by `yaw`, leaving out the start control.
pub fn crowd_groups(x: f64, z: f64, yaw: f64) -> Vec<(f64, f64)> {
    let (s, c) = yaw.sin_cos();
    let mut out = Vec::new();
    for side in [-1.0, 1.0] {
        let mut along = -AREA_HALF_L + CROWD_R;
        while along <= AREA_HALF_L - CROWD_R {
            if along < CONTROL_ZONE.0 || along > CONTROL_ZONE.1 {
                let (lx, lz) = (side * CROWD_SIDE_M, along);
                out.push((x + c * lx + s * lz, z - s * lx + c * lz));
            }
            along += CROWD_STEP_M;
        }
    }
    out
}
