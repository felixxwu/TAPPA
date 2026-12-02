//! Geometry for the H-key debug view: force arrows per wheel and axle, the car's see-through collision hull and the ground tile borders (`wheel_force_debug.gd`).

use crate::streamer::Streamer;
use gdcompat::Vec3;
use physics::car::Car;

/// World position then RGBA.
pub type Vertex = [f32; 7];

const SUSPENSION: [f32; 4] = [0.2, 1.0, 0.2, 1.0];
const FRICTION: [f32; 4] = [1.0, 0.2, 0.2, 1.0];
const DOWNFORCE: [f32; 4] = [0.3, 0.6, 1.0, 1.0];
const ASSIST: [f32; 4] = [1.0, 0.9, 0.2, 1.0];
const HULL: [f32; 4] = [1.0, 1.0, 1.0, 0.18];
/// Border colour by ground detail level: near, mid, far.
const BORDERS: [[f32; 4]; 3] = [[1.0, 1.0, 1.0, 0.8], [1.0, 0.6, 0.1, 0.8], [0.9, 0.2, 0.9, 0.8]];
/// Tiles with no corner or centre this close to the car (metres) are left out.
const BORDER_REACH_M: f64 = 200.0;
const BORDER_STEP_M: f64 = 6.0;
const BORDER_LIFT_M: f64 = 0.15;
const FILL_ALPHA: f32 = 0.3;
const FILL_STEP_M: f64 = 12.0;
const METRES_PER_N: f32 = 0.00025;
const METRES_PER_NM: f32 = 0.0001;

fn vertex(p: Vec3, c: [f32; 4]) -> Vertex {
    [p.x, p.y, p.z, c[0], c[1], c[2], c[3]]
}

/// Appends a shaft and two barbs as line-list pairs; nothing for a force too small to see.
fn arrow(out: &mut Vec<Vertex>, from: Vec3, delta: Vec3, color: [f32; 4]) {
    let length = delta.length();
    if length < 0.01 {
        return;
    }
    let to = from + delta;
    let head = delta.normalized() * (length * 0.3).min(0.15);
    let mut perp = delta.cross(Vec3::UP);
    if perp.length() < 0.01 {
        perp = delta.cross(Vec3::new(1.0, 0.0, 0.0));
    }
    let barb = perp.normalized() * (head.length() * 0.5);
    for (a, b) in [(from, to), (to, to - head + barb), (to, to - head - barb)] {
        out.extend([vertex(a, color), vertex(b, color)]);
    }
}

/// Line-list vertices for the force arrows.
pub fn arrows(car: &Car) -> Vec<Vertex> {
    let mut out = Vec::new();
    for &i in car.drivetrain.live_contacts() {
        let c = &car.drivetrain.contacts[i];
        arrow(&mut out, c.cp, car.vehicle.wheels[i].contact_normal * (c.n_force as f32 * METRES_PER_N), SUSPENSION);
        let applied = c.fwd * (c.impulse_long * 60.0) as f32 + c.side * (c.impulse_lat * 60.0) as f32;
        arrow(&mut out, c.cp, applied * METRES_PER_N, FRICTION);
    }
    for (at, force) in car.downforce() {
        arrow(&mut out, at, force * METRES_PER_N, DOWNFORCE);
    }
    let t = &car.vehicle.transform;
    let roof = t.origin + t.basis.column(1) * 1.5;
    arrow(&mut out, roof, -t.basis.column(0) * (car.steer_assist_readout as f32 * METRES_PER_NM), ASSIST);
    out
}

/// Line-list vertices outlining the loaded ground tiles near the car, draped on the terrain.
pub fn tile_borders(car: &Car, streamer: &Streamer) -> Vec<Vertex> {
    let (s, here) = (&streamer.terrain.settings, car.vehicle.transform.origin);
    let mut out = Vec::new();
    for &(level, coord) in streamer.chunks.keys() {
        let Some(&color) = BORDERS.get(level as usize) else { continue };
        let side = if level == 0 { s.near_tile_m } else { s.chunk_m };
        let (x, z) = (coord[0] as f64 * side, coord[1] as f64 * side);
        let (dx, dz) = (here.x as f64 - (x + side / 2.0), here.z as f64 - (z + side / 2.0));
        if dx.hypot(dz) > BORDER_REACH_M {
            continue;
        }
        let corners = [[x, z], [x + side, z], [x + side, z + side], [x, z + side]];
        let steps = (side / BORDER_STEP_M).ceil() as usize;
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            let at = |k: usize| {
                let t = k as f64 / steps as f64;
                let (x, z) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                vertex(Vec3::new(x as f32, (streamer.terrain.bake.height(x, z) + BORDER_LIFT_M) as f32, z as f32), color)
            };
            for k in 0..steps {
                out.extend([at(k), at(k + 1)]);
            }
        }
    }
    out
}

/// Triangle-list vertices tinting the drawn ground near the car by its detail level, in the border colours.
pub fn tile_fills(car: &Car, streamer: &Streamer) -> Vec<Vertex> {
    let (s, here) = (&streamer.terrain.settings, car.vehicle.transform.origin);
    let mut out = Vec::new();
    for &(level, coord) in streamer.chunks.keys() {
        let Some(&[r, g, b, _]) = BORDERS.get(level as usize) else { continue };
        // A far chunk is not drawn while the same ground has a mid mesh.
        if level == 2 && streamer.chunks.contains_key(&(1, coord)) {
            continue;
        }
        let side = if level == 0 { s.near_tile_m } else { s.chunk_m };
        let (x, z) = (coord[0] as f64 * side, coord[1] as f64 * side);
        if (here.x as f64 - (x + side / 2.0)).hypot(here.z as f64 - (z + side / 2.0)) > BORDER_REACH_M {
            continue;
        }
        let mask = if level == 0 { 0 } else { streamer.holes.get(&coord).copied().unwrap_or(0) };
        let cells = (side / FILL_STEP_M).round() as usize;
        let per_tile = (s.near_tile_m / FILL_STEP_M).round() as usize;
        for cz in 0..cells {
            for cx in 0..cells {
                if mask != 0 && terrain::covered(mask, cx, cz, per_tile, cells / per_tile) {
                    continue;
                }
                let at = |i: usize, k: usize| {
                    let (x, z) = (x + i as f64 * FILL_STEP_M, z + k as f64 * FILL_STEP_M);
                    vertex(Vec3::new(x as f32, (streamer.terrain.bake.height(x, z) + BORDER_LIFT_M) as f32, z as f32), [r, g, b, FILL_ALPHA])
                };
                let (a, b, c, d) = (at(cx, cz), at(cx + 1, cz), at(cx + 1, cz + 1), at(cx, cz + 1));
                out.extend([a, b, c, a, c, d]);
            }
        }
    }
    out
}

/// Triangle-list vertices for the hull prism.
pub fn hull(car: &Car) -> Vec<Vertex> {
    let t = &car.vehicle.transform;
    let p: Vec<Vertex> = car.hull_points.iter().map(|p| vertex(t.origin + t.basis.xform(Vec3::new(p[0], p[1], p[2])), HULL)).collect();
    let n = p.len() / 2;
    let mut out = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        out.extend([p[2 * i], p[2 * j], p[2 * j + 1], p[2 * i], p[2 * j + 1], p[2 * i + 1]]);
    }
    for i in 1..n.saturating_sub(1) {
        out.extend([p[0], p[2 * i], p[2 * i + 2], p[1], p[2 * i + 3], p[2 * i + 1]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arrow_is_a_shaft_and_two_barbs_and_a_tiny_force_draws_nothing() {
        let mut out = Vec::new();
        arrow(&mut out, Vec3::ZERO, Vec3::UP * 2.0, ASSIST);
        assert_eq!(out.len(), 6);
        assert_eq!(out[1][1], 2.0);
        arrow(&mut out, Vec3::ZERO, Vec3::UP * 0.001, ASSIST);
        assert_eq!(out.len(), 6);
    }
}
