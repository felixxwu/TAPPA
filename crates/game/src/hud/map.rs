//! Discovery fog: how the car's drive reveals the minimap's ground.

use super::discovery::Discovery;

pub type V = [f32; 2];

pub const REVEAL_TICK_S: f32 = 0.25;
pub const REVEAL_RADIUS_M: f64 = 250.0;
pub const REVEAL_FEATHER_M: f64 = 60.0;
pub const REVEAL_CELL_M: f64 = 10.0;
pub const FOG: [f32; 4] = [0.06, 0.058, 0.05, 1.0];
pub const ROUTE: [f32; 4] = [0.25, 0.8, 0.95, 1.0];

/// True when the car should be stamped now rather than at the next tick: nothing stamped yet (fresh start) or it jumped far (teleport, saved pose).
pub fn reveal_now(revealed_at: Option<V>, at: V) -> bool {
    revealed_at.map_or(true, |r| ((at[0] - r[0]).powi(2) + (at[1] - r[1]).powi(2)).sqrt() > REVEAL_RADIUS_M as f32 * 0.5)
}

/// Stamps the car into the grid unless it has moved less than a cell since the last stamp; true if anything new showed.
pub fn reveal_at_car(d: &mut Discovery, revealed_at: &mut Option<V>, at: V) -> bool {
    if let Some(r) = *revealed_at {
        if ((at[0] - r[0]).powi(2) + (at[1] - r[1]).powi(2)).sqrt() < d.cell_m as f32 {
            return false;
        }
    }
    *revealed_at = Some(at);
    d.stamp(at, REVEAL_RADIUS_M, REVEAL_FEATHER_M)
}
