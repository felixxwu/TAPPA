//! The level's solid scenery besides trees and fences, as box bodies: buildings, shops, log piles, upright obstacle boxes and the edge wall. Plain data in, `BoxPart`s out; `StaticBodies::add_to` puts them in the Jolt world.
use crate::static_world::margin;
use crate::world::GameWorld;
use crate::{BoxPart, Shape};
use props::LogPile;

pub const WALL_THICKNESS_M: f32 = 10.0;
pub const WALL_ABOVE_GROUND_M: f32 = 100.0;
pub const WALL_BELOW_GROUND_M: f32 = 10.0;
const BUILDING_SINK_M: f64 = 0.1;
const IDENT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Building,
    Shop,
    YardFence,
    LogPile,
    EdgeWall,
    ParkedCar,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Building => "building",
            Kind::Shop => "shop",
            Kind::YardFence => "yard_fence",
            Kind::LogPile => "log_pile",
            Kind::EdgeWall => "edge_wall",
            Kind::ParkedCar => "parked_car",
        }
    }
}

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

fn rotated(v: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

pub fn building_floor(x: f64, z: f64, rot: f64, length: f64, width: f64, height_at: &dyn Fn(f64, f64) -> f64) -> f32 {
    let mut ground = f64::INFINITY;
    for (cx, cy) in [(0.0f32, 0.0f32), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        let off = rotated([cx * length as f32 / 2.0, cy * width as f32 / 2.0], rot as f32);
        ground = ground.min(height_at(x + off[0] as f64, z + off[1] as f64));
    }
    (ground - BUILDING_SINK_M) as f32
}

pub fn building(x: f64, z: f64, rot: f64, length: f64, width: f64, height: f32, height_at: &dyn Fn(f64, f64) -> f64) -> StaticBody {
    let (l, w) = (length as f32, width as f32);
    let origin_y = building_floor(x, z, rot, length, width, height_at);
    let angle = (-rot) as f32;
    let center = [x as f32, origin_y + height / 2.0, z as f32];
    StaticBody { kind: Kind::Building, name: "Building".into(), boxes: vec![part([l / 2.0, height / 2.0, w / 2.0], center, yaw_quat(angle), 0)] }
}

pub fn shop(x: f64, z: f64, yaw: f64, bx: [f32; 5], height_at: &dyn Fn(f64, f64) -> f64) -> StaticBody {
    let y = yaw as f32;
    let (s, c) = y.sin_cos();
    let local = [(bx[0] + bx[1]) * 0.5, bx[4] * 0.5, (bx[2] + bx[3]) * 0.5];
    let center = [x as f32 + c * local[0] + s * local[2], height_at(x, z) as f32 + local[1], z as f32 - s * local[0] + c * local[2]];
    let half = [(bx[1] - bx[0]) / 2.0, bx[4] / 2.0, (bx[3] - bx[2]) / 2.0];
    StaticBody { kind: Kind::Shop, name: "Shop".into(), boxes: vec![part(half, center, yaw_quat(y), 0)] }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub x: f32,
    pub z: f32,
    pub l: f32,
    pub w: f32,
    pub bottom: f32,
    pub top: f32,
    pub yaw: f32,
}

pub fn pieces(foot: [f32; 3], yaw: f32, list: &[Piece]) -> Vec<BoxPart> {
    let (s, c) = yaw.sin_cos();
    list.iter()
        .enumerate()
        .map(|(id, p)| {
            let center = [foot[0] + c * p.x + s * p.z, foot[1] + (p.bottom + p.top) / 2.0, foot[2] - s * p.x + c * p.z];
            part([p.l / 2.0, (p.top - p.bottom) / 2.0, p.w / 2.0], center, yaw_quat(yaw + p.yaw), id as u32)
        })
        .collect()
}

pub fn yard_fence(boxes: Vec<BoxPart>) -> StaticBody {
    StaticBody { kind: Kind::YardFence, name: "Collision".into(), boxes }
}

pub fn parked_car(center: [f32; 3], half: [f32; 3], yaw: f32) -> StaticBody {
    StaticBody { kind: Kind::ParkedCar, name: "ParkedCar".into(), boxes: vec![part(half, center, yaw_quat(yaw), 0)] }
}

pub fn log_pile(pile: &LogPile) -> StaticBody {
    let (size, up) = (pile.size(), pile.columns[1]);
    let h = size[1] / 2.0;
    let center = [0, 1, 2].map(|k| pile.foot[k] + up[k] * h);
    StaticBody { kind: Kind::LogPile, name: format!("LogPile{}", pile.index), boxes: vec![part([size[0] / 2.0, h, size[2] / 2.0], center, quat_from_columns(pile.columns), 0)] }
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

pub fn edge_wall(size: f32, lowest_ground: f32, highest_ground: f32) -> StaticBody {
    let half = size * 0.5;
    let (foot, top) = (lowest_ground - WALL_BELOW_GROUND_M, highest_ground + WALL_ABOVE_GROUND_M);
    let boxes = (0..4)
        .map(|side| {
            let dir = rotated([1.0, 0.0], side as f32 * std::f32::consts::PI * 0.5);
            let full = [WALL_THICKNESS_M, top - foot, size + 2.0 * WALL_THICKNESS_M];
            let dims = if side % 2 == 0 { full } else { [full[2], full[1], full[0]] };
            let reach = half + WALL_THICKNESS_M * 0.5;
            let center = [dir[0] * reach, (foot + top) * 0.5, dir[1] * reach];
            part([dims[0] / 2.0, dims[1] / 2.0, dims[2] / 2.0], center, IDENT, side)
        })
        .collect();
    StaticBody { kind: Kind::EdgeWall, name: "EdgeWall".into(), boxes }
}

pub fn upright_boxes(points: &[[f32; 3]], height: f32) -> Vec<[f32; 3]> {
    points.iter().map(|p| [p[0], p[1] + height * 0.5, p[2]]).collect()
}

pub fn obstacle_parts(points: &[[f32; 3]], radius: f32, height: f32) -> Vec<BoxPart> {
    let half = [radius, height / 2.0, radius];
    upright_boxes(points, height).into_iter().enumerate().map(|(i, c)| part(half, c, IDENT, i as u32)).collect()
}

#[derive(Default)]
pub struct StaticBodies {
    pub bodies: Vec<StaticBody>,
    pub ids: Vec<u32>,
}

impl StaticBodies {
    pub fn new(bodies: Vec<StaticBody>) -> StaticBodies {
        StaticBodies { bodies, ids: Vec::new() }
    }

    pub fn add_to(&mut self, gw: &mut GameWorld) {
        for b in &self.bodies {
            let id = gw.add_static(&Shape::compound_boxes(&b.boxes), [0.0; 3], 1, 1);
            gw.set_name(id, &b.name);
            self.ids.push(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn one_piece_filling_the_box_is_the_same_solid_as_the_box() {
        let (yaw, bounds) = (0.7, [-5.0, 9.0, -3.0, 4.0, 4.0]);
        let whole = Piece { x: 2.0, z: 0.5, l: 14.0, w: 7.0, bottom: 0.0, top: 4.0, yaw: 0.0 };
        let (a, b) = (shop(100.0, 50.0, yaw, bounds, FLAT).boxes[0], pieces([100.0, 10.0, 50.0], yaw as f32, &[whole])[0]);
        assert_eq!((a.half, a.rot), (b.half, b.rot));
        assert!(a.center.iter().zip(b.center).all(|(a, b)| (a - b).abs() < 1e-4), "{a:?} {b:?}");
    }

    #[test]
    fn a_turned_piece_keeps_its_own_turn_and_place_on_top_of_the_buildings() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let roof = Piece { x: 4.0, z: 0.0, l: 2.0, w: 6.0, bottom: 3.0, top: 5.0, yaw: 0.3 };
        let p = pieces([10.0, 1.0, 20.0], quarter, &[roof, roof])[1];
        assert!((p.center[0] - 10.0).abs() < 1e-5 && (p.center[2] - 16.0).abs() < 1e-5, "{:?}", p.center);
        assert_eq!((p.center[1], p.half, p.id), (5.0, [1.0, 1.0, 3.0], 1));
        assert!((p.rot[1] - ((quarter + 0.3) / 2.0).sin()).abs() < 1e-6);
    }

    #[test]
    fn a_log_pile_box_stands_upright_on_the_piles_foot() {
        let road = props::RoadPoint { xz: [0.0, 0.0], basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] };
        let pile = LogPile::beside_road(1, [2.0, 0.0], &road, FLAT);
        let body = log_pile(&pile);
        let b = body.boxes[0];
        assert!(b.rot[0].abs() < 1e-6 && b.rot[2].abs() < 1e-6, "a pure yaw: {:?}", b.rot);
        assert_eq!(body.name, "LogPile1");
        assert_eq!([b.center[0], b.center[2]], [pile.foot[0], pile.foot[2]]);
        assert!((b.center[1] - b.half[1] - pile.foot[1]).abs() < 1e-5);
    }

    #[test]
    fn the_edge_wall_closes_all_four_sides() {
        let w = edge_wall(1000.0, -300.0, 500.0);
        assert_eq!(w.boxes.len(), 4);
        for b in &w.boxes {
            let reach = b.center[0].abs().max(b.center[2].abs());
            assert!((reach - 505.0).abs() < 1e-3);
            assert!(b.center[1] - b.half[1] < -300.0 && b.center[1] + b.half[1] > 500.0, "{b:?}");
        }
    }

    #[test]
    fn upright_boxes_rest_on_their_ground_point() {
        let c = upright_boxes(&[[1.0, 5.0, 2.0]], 4.0);
        assert_eq!(c, [[1.0, 7.0, 2.0]]);
        assert_eq!(obstacle_parts(&[[1.0, 5.0, 2.0]], 0.5, 4.0)[0].half, [0.5, 2.0, 0.5]);
    }
}
