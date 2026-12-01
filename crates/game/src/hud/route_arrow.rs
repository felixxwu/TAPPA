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

/// Where the arrow floats: `x` is the horizontal direction it points; it is turned about its own length to face `eye`, so it never shows edge-on. Returns the three rows of the affine that places `ARROW_MESH` (the renderer's instance format).
pub fn rows(pos: [f32; 3], x: V, eye: [f32; 3]) -> [f32; 12] {
    let x = [x[0], 0.0, x[1]];
    let c = [eye[0] - pos[0], eye[1] - pos[1], eye[2] - pos[2]];
    let len = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-6);
    let c = c.map(|v| v / len);
    let dot = c[0] * x[0] + c[1] * x[1] + c[2] * x[2];
    let side = [c[0] - x[0] * dot, c[1] - x[1] * dot, c[2] - x[2] * dot];
    let sl = (side[0] * side[0] + side[1] * side[1] + side[2] * side[2]).sqrt();
    let n = if sl > 0.2 { side.map(|v| v / sl) } else { [0.0, 1.0, 0.0] };
    let y = [n[1] * x[2] - n[2] * x[1], n[2] * x[0] - n[0] * x[2], n[0] * x[1] - n[1] * x[0]];
    [0, 1, 2].map(|i| [x[i], y[i], n[i], pos[i]]).concat().try_into().unwrap()
}

/// The arrow's corners in world space (`rows` applied to `ARROW_MESH`).
pub fn corners(pos: [f32; 3], x: V, eye: [f32; 3]) -> [[f32; 3]; 9] {
    let r = rows(pos, x, eye);
    ARROW_MESH.map(|v| [0, 1, 2].map(|i| r[i * 4] * v[0] + r[i * 4 + 1] * v[1] + r[i * 4 + 2] * v[2] + r[i * 4 + 3]))
}
