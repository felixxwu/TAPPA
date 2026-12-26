//! The cockpit camera's fake interior: dash, windscreen frame, mirror and a steering wheel, the same for every car, built around the driver's eye and drawn by the car renderer.

use crate::batches::Vertex;
use crate::car::{CarPart, CarSource, WheelMount};

pub const WHEEL_HUB: [f32; 3] = [0.0, -0.36, -0.48];
pub const WHEEL_FACING: f32 = std::f32::consts::FRAC_PI_2;
const WHEEL_RADIUS: f32 = 0.18;
const WHEEL_TUBE: f32 = 0.022;

const DASH: [f32; 3] = [0.3, 0.3, 0.32];
const TRIM: [f32; 3] = [0.2, 0.2, 0.22];
const GAUGE: [f32; 3] = [0.85, 0.85, 0.78];
const MARK: [f32; 3] = [0.95, 0.5, 0.1];

#[derive(Default)]
struct Mesh {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Mesh {
    fn quad(&mut self, p: [[f32; 3]; 4], normal: [f32; 3], color: [f32; 3]) {
        let base = self.vertices.len() as u32;
        for q in p {
            self.vertices.push(Vertex { pos: q, u: 0.5, normal, v: 0.5, color: [color[0], color[1], color[2], 0.0] });
        }
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }

    fn prism(&mut self, c: [[f32; 3]; 8], color: [f32; 3]) {
        let mid = c.iter().fold([0.0; 3], |a, p| [a[0] + p[0] / 8.0, a[1] + p[1] / 8.0, a[2] + p[2] / 8.0]);
        let faces = [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
        for f in faces {
            let p = f.map(|i| c[i]);
            let (a, b) = (sub(p[1], p[0]), sub(p[3], p[0]));
            let mut n = norm(cross(a, b));
            let centre = [(p[0][0] + p[2][0]) / 2.0, (p[0][1] + p[2][1]) / 2.0, (p[0][2] + p[2][2]) / 2.0];
            if dot(n, sub(centre, mid)) < 0.0 {
                n = [-n[0], -n[1], -n[2]];
            }
            self.quad(p, n, color);
        }
    }

    fn block(&mut self, lo: [f32; 3], hi: [f32; 3], color: [f32; 3]) {
        let c = |x: f32, y: f32, z: f32| [x, y, z];
        self.prism([c(lo[0], lo[1], lo[2]), c(hi[0], lo[1], lo[2]), c(hi[0], lo[1], hi[2]), c(lo[0], lo[1], hi[2]), c(lo[0], hi[1], lo[2]), c(hi[0], hi[1], lo[2]), c(hi[0], hi[1], hi[2]), c(lo[0], hi[1], hi[2])], color);
    }

    fn bar(&mut self, a: [f32; 3], b: [f32; 3], w: f32, color: [f32; 3]) {
        let d = norm(sub(b, a));
        let side = norm(cross(d, if d[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let up = cross(side, d);
        let h = w / 2.0;
        let ring = |p: [f32; 3]| [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[s, u]| [p[0] + (side[0] * s + up[0] * u) * h, p[1] + (side[1] * s + up[1] * u) * h, p[2] + (side[2] * s + up[2] * u) * h]);
        let (r0, r1) = (ring(a), ring(b));
        self.prism([r0[0], r0[1], r0[2], r0[3], r1[0], r1[1], r1[2], r1[3]], color);
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt().max(1e-9);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn interior() -> Mesh {
    let mut m = Mesh::default();
    let c = |x: f32, y: f32, z: f32| [x, y, z];
    m.prism([c(-1.0, -0.75, -1.15), c(1.0, -0.75, -1.15), c(1.0, -0.75, -0.62), c(-1.0, -0.75, -0.62), c(-1.0, -0.30, -1.15), c(1.0, -0.30, -1.15), c(1.0, -0.36, -0.62), c(-1.0, -0.36, -0.62)], DASH);
    m.block([-0.2, -0.37, -0.78], [0.2, -0.27, -0.615], TRIM);
    for x in [-0.09, 0.09] {
        let (y0, y1, z) = (-0.355, -0.285, -0.613);
        m.quad([c(x - 0.06, y0, z), c(x + 0.06, y0, z), c(x + 0.06, y1, z), c(x - 0.06, y1, z)], [0.0, 0.0, 1.0], GAUGE);
    }
    m.bar([0.0, -0.39, -0.48], [0.0, -0.47, -0.7], 0.06, TRIM);
    for s in [-1.0, 1.0] {
        m.bar([s * 0.95, -0.32, -1.1], [s * 0.78, 0.40, -0.5], 0.07, TRIM);
        let (inner, outer) = (s * 0.95, s * 1.05);
        m.block([inner.min(outer), -0.8, -1.12], [inner.max(outer), -0.25, 0.3], TRIM);
    }
    m.block([-0.82, 0.40, -0.55], [0.82, 0.48, -0.2], TRIM);
    m.bar([0.0, 0.41, -0.5], [0.0, 0.30, -0.56], 0.02, TRIM);
    m.block([-0.11, 0.25, -0.59], [0.11, 0.31, -0.55], TRIM);
    m
}

fn steering_wheel() -> Mesh {
    let mut m = Mesh::default();
    let (n, tube) = (28, 6);
    let at = |i: usize, j: usize| {
        let (a, b) = (i as f32 / n as f32 * std::f32::consts::TAU, j as f32 / tube as f32 * std::f32::consts::TAU);
        let r = WHEEL_RADIUS + WHEEL_TUBE * b.cos();
        ([WHEEL_TUBE * b.sin(), r * a.cos(), r * a.sin()], [b.sin(), b.cos() * a.cos(), b.cos() * a.sin()])
    };
    for i in 0..n {
        for j in 0..tube {
            let p = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            let top = (i as f32 + 0.5) / n as f32 * std::f32::consts::TAU;
            let color = if top.cos() > 0.97 { MARK } else { TRIM };
            let normal = norm([p[0].1[0] + p[2].1[0], p[0].1[1] + p[2].1[1], p[0].1[2] + p[2].1[2]]);
            m.quad(p.map(|q| q.0), normal, color);
        }
    }
    for a in [std::f32::consts::FRAC_PI_2, -std::f32::consts::FRAC_PI_2, std::f32::consts::PI] {
        m.bar([0.0, 0.0, 0.0], [0.0, WHEEL_RADIUS * a.cos(), WHEEL_RADIUS * a.sin()], 0.03, TRIM);
    }
    m.block([-0.03, -0.05, -0.05], [0.03, 0.05, 0.05], DASH);
    m
}

pub fn source() -> CarSource {
    let (a, b) = (interior(), steering_wheel());
    CarSource {
        parts: vec![
            CarPart { vertices: a.vertices, indices: a.indices, texture: None, color: [1.0; 4], wheel: false, wheel_index: 0 },
            CarPart { vertices: b.vertices, indices: b.indices, texture: None, color: [1.0; 4], wheel: true, wheel_index: 0 },
        ],
        wheels: vec![WheelMount { hub: WHEEL_HUB, radius: WHEEL_RADIUS, width: WHEEL_TUBE * 2.0, front: false, room: f32::INFINITY }],
        rig: None,
    }
}

pub fn wheel_pose(road_angle: f32, ratio: f32) -> crate::car::WheelPose {
    crate::car::WheelPose { hub: WHEEL_HUB, steer: WHEEL_FACING, lean: 0.0, spin: -road_angle * ratio }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::wheel_matrix;
    use glam::Vec3;

    #[test]
    fn steering_left_turns_the_top_of_the_rim_left_and_it_faces_the_driver() {
        let top = Vec3::new(0.0, WHEEL_RADIUS, 0.0);
        let hub = Vec3::from(WHEEL_HUB);
        let still = wheel_matrix(&wheel_pose(0.0, 10.0)).transform_point3(top) - hub;
        assert!(still.x.abs() < 1e-5 && still.y > 0.0, "straight ahead the band is at the top: {still}");
        let left = wheel_matrix(&wheel_pose(0.1, 10.0)).transform_point3(top) - hub;
        assert!(left.x < -0.05, "turning left moves the top of the rim left: {left}");
        assert!(left.z.abs() < 1e-5, "the rim stays square to the driver: {left}");
    }

    #[test]
    fn every_part_has_whole_triangles_inside_its_vertices() {
        for p in source().parts {
            assert_eq!(p.indices.len() % 3, 0);
            assert!(p.indices.iter().all(|&i| (i as usize) < p.vertices.len()));
        }
    }

    #[test]
    fn the_ground_beside_the_car_is_hidden_below_the_side_windows() {
        let mesh = interior();
        let at = |i: u32| Vec3::from(mesh.vertices[i as usize].pos);
        let hit = |ray: Vec3| {
            mesh.indices.chunks_exact(3).any(|t| {
                let m = glam::Mat3::from_cols(at(t[0]), at(t[1]), at(t[2]));
                let w = m.inverse() * ray;
                m.determinant().abs() > 1e-9 && w.min_element() >= -1e-4
            })
        };
        for side in [-1.0, 1.0] {
            for back in 0..=10 {
                for y in [-0.3, -0.5, -0.7] {
                    let to = Vec3::new(side, y, back as f32 * 0.1 - 1.0);
                    assert!(hit(to), "the driver sees through the car's side towards {to}");
                }
            }
        }
    }

    #[test]
    fn faces_of_different_colours_never_share_a_plane_where_they_overlap() {
        let overlap = |a: &[Vec3], b: &[Vec3]| {
            let normal = (a[1] - a[0]).cross(a[3] - a[0]).normalize();
            let same_plane = b.iter().all(|p| (*p - a[0]).dot(normal).abs() < 1e-3);
            let span = |q: &[Vec3], axis: Vec3| q.iter().map(|p| p.dot(axis)).fold((f32::MAX, f32::MIN), |s, d| (s.0.min(d), s.1.max(d)));
            same_plane
                && [a, b].iter().all(|q| {
                    (0..4).all(|k| {
                        let axis = (q[(k + 1) % 4] - q[k]).cross(normal).normalize();
                        let (x, y) = (span(a, axis), span(b, axis));
                        x.1.min(y.1) - x.0.max(y.0) > 1e-3
                    })
                })
        };
        for mesh in [interior(), steering_wheel()] {
            let quads: Vec<(Vec<Vec3>, [f32; 4])> = mesh.vertices.chunks_exact(4).map(|q| (q.iter().map(|v| Vec3::from(v.pos)).collect(), q[0].color)).collect();
            for (i, (a, color)) in quads.iter().enumerate() {
                for (b, other) in &quads[..i] {
                    assert!(color == other || !overlap(a, b), "these two faces flicker through each other: {a:?} and {b:?}");
                }
            }
        }
    }
}
