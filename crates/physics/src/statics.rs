//! The level's solid scenery besides trees and fences, as the box bodies Godot builds for it: buildings, shops, log piles, upright obstacle boxes and the edge wall. Plain data in, `BoxPart`s out; `StaticBodies::add_to` puts them in the Jolt world.
use crate::static_world::margin;
use crate::world::GodotWorld;
use crate::{BoxPart, Shape};

pub const WALL_THICKNESS_M: f32 = 10.0;
pub const WALL_HEIGHT_M: f32 = 400.0;
const IDENT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Building,
    Shop,
    LogPile,
    EdgeWall,
    ParkedCar,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Building => "building",
            Kind::Shop => "shop",
            Kind::LogPile => "log_pile",
            Kind::EdgeWall => "edge_wall",
            Kind::ParkedCar => "parked_car",
        }
    }
}

/// One Godot StaticBody3D: its boxes, already in world space.
#[derive(Clone, Debug)]
pub struct StaticBody {
    pub kind: Kind,
    pub name: String,
    pub boxes: Vec<BoxPart>,
}

fn part(half: [f32; 3], center: [f32; 3], rot: [f32; 4], id: u32) -> BoxPart {
    BoxPart { half, radius: margin(half.iter().cloned().fold(f32::MAX, f32::min)), center, rot, id }
}

fn yaw_quat(angle: f32) -> [f32; 4] {
    [0.0, (angle / 2.0).sin(), 0.0, (angle / 2.0).cos()]
}

/// Godot's `Vector2.rotated`, in f32.
fn rotated(v: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

/// A building's baked footprint (`LevelBuildings._building`): `height` is the tallest vertex of its mesh. `height_at` is the ground.
pub fn building(x: f64, z: f64, rot: f64, length: f64, width: f64, height: f32, height_at: &dyn Fn(f64, f64) -> f64) -> StaticBody {
    let (l, w, rot32) = (length as f32, width as f32, rot as f32);
    let mut ground = f64::INFINITY;
    for (cx, cy) in [(0.0f32, 0.0f32), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        let off = rotated([cx * l / 2.0, cy * w / 2.0], rot32);
        ground = ground.min(height_at(x + off[0] as f64, z + off[1] as f64));
    }
    let origin_y = (ground - 0.1) as f32;
    let angle = (-rot) as f32;
    let center = [x as f32, origin_y + height / 2.0, z as f32];
    StaticBody { kind: Kind::Building, name: "Building".into(), boxes: vec![part([l / 2.0, height / 2.0, w / 2.0], center, yaw_quat(angle), 0)] }
}

/// A shop's box (`LevelBuildings._shop`): `bx` is the baked `[x0, x1, z0, z1, height]` in the shop's own frame, turned by `yaw` about its origin on the ground.
pub fn shop(x: f64, z: f64, yaw: f64, bx: [f32; 5], height_at: &dyn Fn(f64, f64) -> f64) -> StaticBody {
    let y = yaw as f32;
    let (s, c) = y.sin_cos();
    let local = [(bx[0] + bx[1]) * 0.5, bx[4] * 0.5, (bx[2] + bx[3]) * 0.5];
    let center = [x as f32 + c * local[0] + s * local[2], height_at(x, z) as f32 + local[1], z as f32 - s * local[0] + c * local[2]];
    let half = [(bx[1] - bx[0]) / 2.0, bx[4] / 2.0, (bx[3] - bx[2]) / 2.0];
    StaticBody { kind: Kind::Shop, name: "Shop".into(), boxes: vec![part(half, center, yaw_quat(y), 0)] }
}

/// A for-sale car's box (`park_stock`'s frozen display car): `half` extents about `center`, turned `yaw` about y.
pub fn parked_car(center: [f32; 3], half: [f32; 3], yaw: f32) -> StaticBody {
    StaticBody { kind: Kind::ParkedCar, name: "ParkedCar".into(), boxes: vec![part(half, center, yaw_quat(yaw), 0)] }
}

/// Start line triangles lower than this get no collision, so flat road paint snags no wheel (`LevelBuildings.MIN_SOLID_Y`).
pub const START_LINE_MIN_SOLID_Y: f32 = 0.3;

/// The collision triangles of a baked start line (`LevelBuildings._start_line`): `p` is its baked points, three per triangle; triangles with any point above the `ground` under it are kept, with the winding flipped as `_convert` does.
pub fn start_line_faces(p: &[f32], ground: &dyn Fn(f32, f32) -> f32) -> Vec<[f32; 3]> {
    let pt = |k: usize| [p[k * 3], p[k * 3 + 1], p[k * 3 + 2]];
    let mut out = Vec::new();
    for t in (0..p.len() / 3 / 3 * 3).step_by(3) {
        let tri = [pt(t), pt(t + 2), pt(t + 1)];
        if tri.iter().any(|v| v[1] - ground(v[0], v[2]) > START_LINE_MIN_SOLID_Y) {
            out.extend(tri);
        }
    }
    out
}

pub const LOG_RADIUS_M: f32 = 0.16;
pub const LOG_LENGTH_M: f32 = 4.0;
pub const LOG_CLEAR_M: f32 = 7.0;

pub fn log_section_width(base_count: i64, radius: f32) -> f32 {
    base_count as f32 * radius * 2.05 + 0.3
}

/// Where a log pile stands (`LevelView._log_pile`), given the road pose under it: the pile is pushed out to `LOG_CLEAR_M` from the road, and its box turned a quarter turn off the road's heading.
/// `road_basis` holds the pose's columns x, y, z; `road_xz` is the pose origin on the ground plane.
pub fn log_pile(index: usize, at: [f32; 2], road_basis: [[f32; 3]; 3], road_xz: [f32; 2], height_at: &dyn Fn(f64, f64) -> f64) -> (StaticBody, [f32; 2]) {
    let rows = 4 + (index % 3) as i64;
    let base = 7 + (index % 4) as i64;
    let sections = 1 + (index % 2) as i64;
    let away = [at[0] - road_xz[0], at[1] - road_xz[1]];
    let len = (away[0] * away[0] + away[1] * away[1]).sqrt();
    let at = if len < LOG_CLEAR_M { [road_xz[0] + away[0] / len * LOG_CLEAR_M, road_xz[1] + away[1] / len * LOG_CLEAR_M] } else { at };
    let size = [sections as f32 * log_section_width(base, LOG_RADIUS_M), LOG_RADIUS_M * (2.0 + (rows - 1) as f32 * 1.75), 4.15];
    let o = orthonormalized(road_basis);
    let (s, c) = (std::f32::consts::PI / 2.0).sin_cos();
    let turn = |v: [f32; 3]| [c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]];
    let cols = [turn(o[0]), turn(o[1]), turn(o[2])];
    let origin = [at[0], height_at(at[0] as f64, at[1] as f64) as f32 - 0.1, at[1]];
    let h = size[1] / 2.0;
    let center = [origin[0] + cols[1][0] * h, origin[1] + cols[1][1] * h, origin[2] + cols[1][2] * h];
    let body = StaticBody { kind: Kind::LogPile, name: format!("LogPile{index}"), boxes: vec![part([size[0] / 2.0, h, size[2] / 2.0], center, quat_from_columns(cols), 0)] };
    (body, at)
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

fn sub_scaled(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] - b[0] * k, a[1] - b[1] * k, a[2] - b[2] * k]
}

/// Godot's `Basis.orthonormalized`, on columns.
fn orthonormalized(c: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let x = norm(c[0]);
    let y = norm(sub_scaled(c[1], x, dot(x, c[1])));
    let z = norm(sub_scaled(sub_scaled(c[2], x, dot(x, c[2])), y, dot(y, c[2])));
    [x, y, z]
}

fn quat_from_columns(c: [[f32; 3]; 3]) -> [f32; 4] {
    let (m00, m10, m20) = (c[0][0], c[0][1], c[0][2]);
    let (m01, m11, m21) = (c[1][0], c[1][1], c[1][2]);
    let (m02, m12, m22) = (c[2][0], c[2][1], c[2][2]);
    let tr = m00 + m11 + m22;
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
    };
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
}

/// The four slabs round the level (`LevelStreamer._ready`), `size` metres on a side and centred on the origin.
pub fn edge_wall(size: f32) -> StaticBody {
    let half = size * 0.5;
    let boxes = (0..4)
        .map(|side| {
            let dir = rotated([1.0, 0.0], side as f32 * std::f32::consts::PI * 0.5);
            let full = [WALL_THICKNESS_M, WALL_HEIGHT_M, size + 2.0 * WALL_THICKNESS_M];
            let dims = if side % 2 == 0 { full } else { [full[2], full[1], full[0]] };
            let reach = half + WALL_THICKNESS_M * 0.5;
            let center = [dir[0] * reach, WALL_HEIGHT_M * 0.5 - 50.0, dir[1] * reach];
            part([dims[0] / 2.0, dims[1] / 2.0, dims[2] / 2.0], center, IDENT, side)
        })
        .collect();
    StaticBody { kind: Kind::EdgeWall, name: "EdgeWall".into(), boxes }
}

/// `ObstacleBody._upright_boxes`: ground points to the centres of boxes standing on them.
pub fn upright_boxes(points: &[[f32; 3]], height: f32) -> Vec<[f32; 3]> {
    points.iter().map(|p| [p[0], p[1] + height * 0.5, p[2]]).collect()
}

/// An obstacle body of one shared box size standing on every point (`ObstacleBody.build`).
pub fn obstacle_parts(points: &[[f32; 3]], radius: f32, height: f32) -> Vec<BoxPart> {
    let half = [radius, height / 2.0, radius];
    upright_boxes(points, height).into_iter().enumerate().map(|(i, c)| part(half, c, IDENT, i as u32)).collect()
}

/// Every non-tree static body of the level, added to the Jolt world once at load.
#[derive(Default)]
pub struct StaticBodies {
    pub bodies: Vec<StaticBody>,
    pub ids: Vec<u32>,
}

impl StaticBodies {
    pub fn new(bodies: Vec<StaticBody>) -> StaticBodies {
        StaticBodies { bodies, ids: Vec::new() }
    }

    pub fn add_to(&mut self, gw: &mut GodotWorld) {
        for b in &self.bodies {
            let id = gw.add_static(&Shape::compound_boxes(&b.boxes), [0.0; 3], 1, 1);
            gw.set_name(id, &b.name);
            self.ids.push(id);
        }
    }

    pub fn remove_from(&mut self, gw: &mut GodotWorld) {
        for id in self.ids.drain(..) {
            gw.remove(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_line_keeps_only_triangles_standing_above_the_road_and_flips_winding() {
        let p = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, 0.0, 1.0];
        let faces = start_line_faces(&p, &|_, _| 0.0);
        assert_eq!(faces, vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 2.0, 0.0]]);
    }

    const FLAT: &dyn Fn(f64, f64) -> f64 = &|_, _| 10.0;

    #[test]
    fn a_building_box_stands_on_the_lowest_ground_and_turns_with_the_footprint() {
        let low = |x: f64, _z: f64| if x > 100.0 { 8.0 } else { 10.0 };
        let b = building(100.0, 50.0, 0.5, 20.0, 10.0, 6.0, &low);
        let p = b.boxes[0];
        assert_eq!(p.half, [10.0, 3.0, 5.0]);
        assert!((p.center[1] - (8.0 - 0.1 + 3.0)).abs() < 1e-5);
        assert!((p.rot[1] - (-0.25f32).sin()).abs() < 1e-6);
    }

    #[test]
    fn a_shop_box_turns_about_its_origin() {
        let s = shop(10.0, 20.0, std::f64::consts::FRAC_PI_2, [0.0, 4.0, -1.0, 1.0, 3.0], FLAT);
        let p = s.boxes[0];
        assert!((p.center[0] - 10.0).abs() < 1e-5 && (p.center[2] - 18.0).abs() < 1e-5, "{:?}", p.center);
        assert!((p.center[1] - 11.5).abs() < 1e-5);
        assert_eq!(p.half, [2.0, 1.5, 1.0]);
    }

    #[test]
    fn a_log_pile_near_the_road_is_pushed_out_and_kept_upright() {
        let basis = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let (body, at) = log_pile(1, [2.0, 0.0], basis, [0.0, 0.0], FLAT);
        assert!((at[0] - LOG_CLEAR_M).abs() < 1e-5);
        let q = body.boxes[0].rot;
        assert!(q[0].abs() < 1e-6 && q[2].abs() < 1e-6, "still a pure yaw: {q:?}");
        assert_eq!(body.name, "LogPile1");
        assert!(body.boxes[0].center[1] > 10.0 - 0.1);
    }

    #[test]
    fn the_edge_wall_closes_all_four_sides() {
        let w = edge_wall(1000.0);
        assert_eq!(w.boxes.len(), 4);
        for b in &w.boxes {
            let reach = b.center[0].abs().max(b.center[2].abs());
            assert!((reach - 505.0).abs() < 1e-3);
        }
    }

    #[test]
    fn upright_boxes_rest_on_their_ground_point() {
        let c = upright_boxes(&[[1.0, 5.0, 2.0]], 4.0);
        assert_eq!(c, [[1.0, 7.0, 2.0]]);
        assert_eq!(obstacle_parts(&[[1.0, 5.0, 2.0]], 0.5, 4.0)[0].half, [0.5, 2.0, 0.5]);
    }
}
