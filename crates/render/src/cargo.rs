//! The delivery boxes and straps strapped to the car while cargo is aboard, built as one vertex-coloured car part (`scripts/car_cargo.gd`).

use crate::batches::Vertex;
use crate::car::CarPart;
use glam::{Mat3, Vec3};
use serde_json::Value;

pub mod layout;

const LAYOUTS: &str = include_str!("../../../models/car_cargo.json");
const BOX_COLOR: [f64; 3] = [0.62, 0.46, 0.3];
const STRAP_COLOR: [f64; 3] = [0.95, 0.5, 0.1];

/// The authored cargo for car `id`, or `None` when the lab has no layout for it.
pub fn part(id: &str) -> Option<CarPart> {
    let all: Value = serde_json::from_str(LAYOUTS).ok()?;
    part_from(all.get(id)?)
}

/// One cargo mesh from a layout `{boxes: [{x,y,z,w,h,d,yaw,color}], straps: [{points,side,width,color}]}`; `None` when it holds nothing.
pub fn part_from(layout: &Value) -> Option<CarPart> {
    let mut part = CarPart { vertices: vec![], indices: vec![], texture: None, color: [1.0; 4], wheel: false, wheel_index: 0 };
    for b in layout.get("boxes").and_then(Value::as_array).into_iter().flatten() {
        add_box(&mut part, b);
    }
    for s in layout.get("straps").and_then(Value::as_array).into_iter().flatten() {
        add_strap(&mut part, s);
    }
    (!part.indices.is_empty()).then_some(part)
}

fn num(v: &Value, k: &str) -> f32 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32
}

fn vec3(v: &Value) -> Vec3 {
    let at = |i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    Vec3::new(at(0), at(1), at(2))
}

fn color(item: &Value, fallback: [f64; 3]) -> [f32; 4] {
    let c = item.get("color").filter(|c| c.as_array().is_some_and(|a| a.len() >= 3)).map_or(Vec3::from(fallback.map(|c| c as f32)), vec3);
    [c.x, c.y, c.z, 1.0]
}

fn add_quad(part: &mut CarPart, q: [Vec3; 4], n: Vec3, color: [f32; 4]) {
    let base = part.vertices.len() as u32;
    let wind_back = (q[1] - q[0]).cross(q[2] - q[0]).dot(n) < 0.0;
    part.vertices.extend(q.iter().map(|p| Vertex { pos: p.to_array(), u: 0.0, normal: n.to_array(), v: 0.0, color }));
    let order: [u32; 6] = if wind_back { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] };
    part.indices.extend(order.iter().map(|i| base + i));
}

fn add_box(part: &mut CarPart, b: &Value) {
    let half = Vec3::new(num(b, "w"), num(b, "h"), num(b, "d")) * 0.5;
    let turn = Mat3::from_rotation_y(num(b, "yaw").to_radians());
    let centre = Vec3::new(num(b, "x"), num(b, "y") + half.y, num(b, "z"));
    let color = color(b, BOX_COLOR);
    for axis in 0..3 {
        for dir in [-1.0f32, 1.0] {
            let (mut n, mut u, mut v) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
            n[axis] = dir;
            u[(axis + 1) % 3] = 1.0;
            v[(axis + 2) % 3] = 1.0;
            let (c, u, v) = (n * half, u * half, v * half);
            let q = [c - u - v, c + u - v, c + u + v, c - u + v].map(|p| centre + turn * p);
            add_quad(part, q, turn * n, color);
        }
    }
}

fn add_strap(part: &mut CarPart, s: &Value) {
    let pts: Vec<Vec3> = s.get("points").and_then(Value::as_array).map_or(vec![], |p| p.iter().map(vec3).collect());
    let side = s.get("side").map_or(Vec3::Z, vec3) * s.get("width").and_then(Value::as_f64).unwrap_or(0.04) as f32 * 0.5;
    let color = color(s, STRAP_COLOR);
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let n = side.cross(b - a).normalize_or_zero();
        let q = [a - side, a + side, b + side, b - side];
        add_quad(part, q, n, color);
        add_quad(part, q, -n, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_box_and_a_strap_become_one_part() {
        let layout = json!({
            "boxes": [{"x": 0.0, "y": 1.0, "z": 0.0, "w": 0.4, "h": 0.2, "d": 0.4, "yaw": 30.0}],
            "straps": [{"points": [[0.0, 1.0, 0.0], [0.5, 1.2, 0.0]], "side": [0, 0, 1], "width": 0.04}]
        });
        let p = part_from(&layout).unwrap();
        assert_eq!(p.vertices.len(), 6 * 4 + 2 * 4);
        assert_eq!(p.indices.len(), 6 * 6 + 2 * 6);
        assert!(p.indices.iter().all(|&i| (i as usize) < p.vertices.len()));
    }

    #[test]
    fn boxes_rest_on_their_y_and_stay_inside_their_footprint() {
        let layout = json!({"boxes": [{"x": 0.5, "y": 2.0, "z": -1.0, "w": 0.4, "h": 0.2, "d": 0.2, "yaw": 0.0}]});
        let p = part_from(&layout).unwrap();
        let (lo, hi) = p.vertices.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v.pos[1]), a.1.max(v.pos[1])));
        assert!((lo - 2.0).abs() < 1e-5 && (hi - 2.2).abs() < 1e-5);
        assert!(p.vertices.iter().all(|v| (v.pos[0] - 0.5).abs() <= 0.2 + 1e-5 && (v.pos[2] + 1.0).abs() <= 0.1 + 1e-5));
    }

    #[test]
    fn an_empty_layout_carries_nothing() {
        assert!(part_from(&json!({})).is_none());
        assert!(part("no such car").is_none());
    }

    #[test]
    fn every_authored_layout_loads_with_valid_indices() {
        let all: Value = serde_json::from_str(LAYOUTS).unwrap();
        for (id, layout) in all.as_object().unwrap() {
            let p = part_from(layout).unwrap_or_else(|| panic!("{id} has no cargo"));
            assert!(p.indices.iter().all(|&i| (i as usize) < p.vertices.len()));
        }
    }
}
