//! The sat nav's turn arrow: which junction on the route ahead it floats over and the arrow's shape (`route_arrow.gd`).

use super::map::V;

pub const SHOW_M: f32 = 70.0;
pub const EXIT_M: f32 = 10.0;
pub const HEIGHT: f32 = 2.0;
pub const BOB_M: f32 = 0.2;

fn dist2(a: V, b: V) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

pub fn nearest_point(pts: &[V], p: V) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, &q) in pts.iter().enumerate() {
        if best.map_or(true, |b| dist2(q, p) < dist2(pts[b], p)) {
            best = Some(i);
        }
    }
    best
}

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

pub fn ahead(pts: &[V], mut i: usize, metres: f32) -> usize {
    let mut d = 0.0;
    while i + 1 < pts.len() && d < metres {
        d += dist2(pts[i], pts[i + 1]).sqrt();
        i += 1;
    }
    i
}

pub const ARROW_MESH: [[f32; 3]; 9] = [
    [-2.0, -0.35, 0.0], [0.5, -0.35, 0.0], [0.5, 0.35, 0.0],
    [-2.0, -0.35, 0.0], [0.5, 0.35, 0.0], [-2.0, 0.35, 0.0],
    [0.5, -1.1, 0.0], [2.0, 0.0, 0.0], [0.5, 1.1, 0.0],
];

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

pub fn corners(pos: [f32; 3], x: V, eye: [f32; 3]) -> [[f32; 3]; 9] {
    let r = rows(pos, x, eye);
    ARROW_MESH.map(|v| [0, 1, 2].map(|i| r[i * 4] * v[0] + r[i * 4 + 1] * v[1] + r[i * 4 + 2] * v[2] + r[i * 4 + 3]))
}
