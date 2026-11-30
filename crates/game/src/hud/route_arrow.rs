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

/// Where the arrow floats: `x` is the horizontal direction it points; it is turned about its own length to face `eye`, so it never shows edge-on.
pub fn corners(pos: [f32; 3], x: V, eye: [f32; 3]) -> [[f32; 3]; 9] {
    let x = [x[0], 0.0, x[1]];
    let c = [eye[0] - pos[0], eye[1] - pos[1], eye[2] - pos[2]];
    let len = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-6);
    let c = c.map(|v| v / len);
    let dot = c[0] * x[0] + c[1] * x[1] + c[2] * x[2];
    let side = [c[0] - x[0] * dot, c[1] - x[1] * dot, c[2] - x[2] * dot];
    let sl = (side[0] * side[0] + side[1] * side[1] + side[2] * side[2]).sqrt();
    let n = if sl > 0.2 { side.map(|v| v / sl) } else { [0.0, 1.0, 0.0] };
    let y = [n[1] * x[2] - n[2] * x[1], n[2] * x[0] - n[0] * x[2], n[0] * x[1] - n[1] * x[0]];
    ARROW_MESH.map(|v| [0, 1, 2].map(|i| pos[i] + x[i] * v[0] + y[i] * v[1]))
}

/// Screen spot of world point `p` seen from a camera with columns `basis` at `origin`, vertical field of view `fov_deg`; `None` behind the camera.
pub fn project(basis: [[f32; 3]; 3], origin: [f32; 3], fov_deg: f32, screen: V, p: [f32; 3]) -> Option<V> {
    let d = [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
    let dot = |c: [f32; 3]| c[0] * d[0] + c[1] * d[1] + c[2] * d[2];
    let depth = -dot(basis[2]);
    if depth < 0.1 {
        return None;
    }
    let t = (fov_deg.to_radians() / 2.0).tan();
    let ndc = [dot(basis[0]) / depth / (t * screen[0] / screen[1]), dot(basis[1]) / depth / t];
    Some([(ndc[0] + 1.0) / 2.0 * screen[0], (1.0 - ndc[1]) / 2.0 * screen[1]])
}

/// Fills a triangle with one-pixel rows (the UI has only rectangles).
pub fn fill_triangle(out: &mut ui::DrawList, t: [V; 3], color: ui::theme::Color) {
    let (lo, hi) = (t.iter().map(|p| p[1]).fold(f32::MAX, f32::min).max(-1.0), t.iter().map(|p| p[1]).fold(f32::MIN, f32::max).min(4096.0));
    let mut y = lo.floor();
    while y <= hi {
        let yc = y + 0.5;
        let mut xs = (f32::MAX, f32::MIN);
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            if (a[1] <= yc) != (b[1] <= yc) {
                let x = a[0] + (yc - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                xs = (xs.0.min(x), xs.1.max(x));
            }
        }
        if xs.0 < xs.1 {
            out.solid(ui::Rect::new(xs.0.round(), y, (xs.1.round() - xs.0.round()).max(1.0), 1.0), color);
        }
        y += 1.0;
    }
}
