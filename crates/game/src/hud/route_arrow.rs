//! The sat nav's turn arrow: which junction on the route ahead it floats over and the arrow's shape (`route_arrow.gd`).

use super::map::V;

pub const SHOW_M: f32 = 70.0;
pub const EXIT_M: f32 = 10.0;
pub const REROUTE_M: f32 = 40.0;
pub const HEIGHT: f32 = 2.0;
pub const BOB_M: f32 = 0.2;

fn dist2(a: V, b: V) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// Index of the route point nearest `p` (the first on ties).
pub fn nearest_point(pts: &[V], p: V) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, &q) in pts.iter().enumerate() {
        if best.map_or(true, |b| dist2(q, p) < dist2(pts[b], p)) {
            best = Some(i);
        }
    }
    best
}

/// The first junction after point `at` and within `reach` metres along the route.
pub fn next_junction(pts: &[V], junction: &[bool], at: Option<usize>, reach: f32) -> Option<usize> {
    let mut d = 0.0;
    for i in at? + 1..pts.len() {
        d += dist2(pts[i - 1], pts[i]).sqrt();
        if d > reach {
            return None;
        }
        if junction[i] {
            return Some(i);
        }
    }
    None
}

/// The route point `metres` along the route past point `i` (or the last point).
pub fn ahead(pts: &[V], mut i: usize, metres: f32) -> usize {
    let mut d = 0.0;
    while i + 1 < pts.len() && d < metres {
        d += dist2(pts[i], pts[i + 1]).sqrt();
        i += 1;
    }
    i
}

/// Whether the route must be worked out again: new target, car drove or strayed `REROUTE_M`.
pub fn needs_reroute(pts: &[V], from: Option<V>, same_target: bool, p: V) -> bool {
    let near = nearest_point(pts, p).map(|i| dist2(pts[i], p).sqrt());
    !same_target || from.map_or(true, |f| dist2(p, f).sqrt() > REROUTE_M) || near.map_or(true, |d| d > REROUTE_M * 0.5)
}

/// A flat arrow 4 m long pointing along +X, lying in the XY plane: three triangles' worth of corners.
pub const ARROW_MESH: [[f32; 3]; 9] = [
    [-2.0, -0.35, 0.0], [0.5, -0.35, 0.0], [0.5, 0.35, 0.0],
    [-2.0, -0.35, 0.0], [0.5, 0.35, 0.0], [-2.0, 0.35, 0.0],
    [0.5, -1.1, 0.0], [2.0, 0.0, 0.0], [0.5, 1.1, 0.0],
];
