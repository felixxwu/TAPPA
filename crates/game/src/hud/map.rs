//! Shared minimap types and colours.

pub type V = [f32; 2];

/// The minimap's ground beyond the level's edge.
pub const OUTSIDE: [f32; 4] = [0.06, 0.058, 0.05, 1.0];
pub const ROUTE: [f32; 4] = [0.25, 0.8, 0.95, 1.0];
