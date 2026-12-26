//! Bends a car's drawn body to its dents: long triangles are split when the car loads so there is something to bend, then vertices are pushed when it is hit.

use crate::batches::Vertex;
use crate::car::WheelMount;
use glam::Vec3;
use std::collections::HashMap;

const LONGEST_EDGE_M: f32 = 0.28;
const CRUMPLE: f32 = 0.35;
const CRUMPLE_CELL_M: f32 = 0.24;
const FACETED_FROM_M: f32 = 0.015;
const SCUFFED_AT_M: f32 = 0.15;
const SCUFF: [f32; 2] = [0.25, 1.5];

fn middle(a: &Vertex, b: &Vertex) -> Vertex {
    let half = |x: [f32; 3], y: [f32; 3]| (Vec3::from(x) + Vec3::from(y)) * 0.5;
    Vertex {
        pos: half(a.pos, b.pos).to_array(),
        u: (a.u + b.u) * 0.5,
        normal: half(a.normal, b.normal).normalize_or(Vec3::from(a.normal)).to_array(),
        v: (a.v + b.v) * 0.5,
        color: std::array::from_fn(|i| (a.color[i] + b.color[i]) * 0.5),
    }
}

pub fn split(triangles: impl Iterator<Item = [Vertex; 3]>) -> Vec<Vertex> {
    let mut left: Vec<[Vertex; 3]> = triangles.collect();
    let mut out = Vec::new();
    while let Some(t) = left.pop() {
        let long: [bool; 3] = std::array::from_fn(|i| Vec3::from(t[i].pos).distance_squared(Vec3::from(t[(i + 1) % 3].pos)) > LONGEST_EDGE_M * LONGEST_EDGE_M);
        let from = |i: usize| (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
        match long.iter().filter(|l| **l).count() {
            0 => out.extend(t),
            1 => {
                let (a, b, c) = from(long.iter().position(|l| *l).unwrap_or(0));
                let m = middle(&a, &b);
                left.extend([[a, m, c], [m, b, c]]);
            }
            2 => {
                let (a, b, c) = from(long.iter().position(|l| !*l).unwrap_or(0));
                let (m, k) = (middle(&b, &c), middle(&c, &a));
                left.extend([[a, b, m], [a, m, k], [k, m, c]]);
            }
            _ => {
                let [a, b, c] = t;
                let (ab, bc, ca) = (middle(&a, &b), middle(&b, &c), middle(&c, &a));
                left.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
            }
        }
    }
    out
}

fn lattice(x: i32, y: i32, z: i32) -> Vec3 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    let mut next = || {
        h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
        (h & 0xffff) as f32 / 32767.5 - 1.0
    };
    Vec3::new(next(), next(), next())
}

fn noise(at: Vec3) -> Vec3 {
    let p = at / CRUMPLE_CELL_M;
    let (base, t) = (p.floor(), p - p.floor());
    let [x, y, z] = base.to_array().map(|v| v as i32);
    let row = |dy: i32, dz: i32| lattice(x, y + dy, z + dz).lerp(lattice(x + 1, y + dy, z + dz), t.x);
    let sheet = |dz: i32| row(0, dz).lerp(row(1, dz), t.y);
    sheet(0).lerp(sheet(1), t.z)
}

fn beside_wheel(at: Vec3, w: &WheelMount) -> f32 {
    let hub = Vec3::from(w.hub);
    if hub.x * at.x <= 0.0 {
        return 0.0;
    }
    let out = (((at.y - hub.y).hypot(at.z - hub.z)) / w.radius.max(0.01) - 1.0).clamp(0.0, 1.0);
    (1.0 - out * out * (3.0 - 2.0 * out)) * (at.x / hub.x).min(1.0)
}

#[derive(Clone, Copy)]
struct Bent {
    pos: Vec3,
    depth: f32,
    worn: f32,
}

fn bend(at: Vec3, wheels: &[(WheelMount, Vec3)], push: &dyn Fn(Vec3) -> Vec3) -> Bent {
    let offset = wheels.iter().fold(push(at), |o, (w, moved)| o.lerp(*moved, beside_wheel(at, w)));
    let depth = offset.length();
    if depth == 0.0 {
        return Bent { pos: at, depth, worn: 1.0 };
    }
    let crumple = noise(at);
    let shade = SCUFF[0] + (SCUFF[1] - SCUFF[0]) * (crumple.y * 0.5 + 0.5);
    Bent { pos: at + offset + crumple * depth * CRUMPLE, depth, worn: 1.0 + (shade - 1.0) * (depth / SCUFFED_AT_M).min(1.0) }
}

pub fn bent(at: Vec3, wheels: &[(WheelMount, Vec3)], push: &dyn Fn(Vec3) -> Vec3) -> Vec3 {
    bend(at, wheels, push).pos
}

pub struct Body {
    rest: Vec<Vertex>,
    corners: Vec<Vec3>,
    corner_of: Vec<u32>,
}

impl Body {
    pub fn new(rest: Vec<Vertex>) -> Body {
        let mut corners = Vec::new();
        let mut seen = HashMap::new();
        let corner_of = rest
            .iter()
            .map(|v| {
                *seen.entry(v.pos.map(f32::to_bits)).or_insert_with(|| {
                    corners.push(Vec3::from(v.pos));
                    corners.len() as u32 - 1
                })
            })
            .collect();
        Body { rest, corners, corner_of }
    }

    pub fn rest(&self) -> &[Vertex] {
        &self.rest
    }

    pub fn dent(&self, wheels: &[(WheelMount, Vec3)], push: &dyn Fn(Vec3) -> Vec3) -> Vec<Vertex> {
        let bent: Vec<Bent> = self.corners.iter().map(|&at| bend(at, wheels, push)).collect();
        let mut out = self.rest.clone();
        for (t, corner) in out.chunks_exact_mut(3).zip(self.corner_of.chunks_exact(3)) {
            let [a, b, c] = [0, 1, 2].map(|i| bent[corner[i] as usize]);
            for (v, to) in t.iter_mut().zip([a, b, c]) {
                v.pos = to.pos.to_array();
                v.color[..3].iter_mut().for_each(|c| *c *= to.worn);
            }
            if a.depth.max(b.depth).max(c.depth) > FACETED_FROM_M {
                let face = (b.pos - a.pos).cross(c.pos - a.pos).normalize_or_zero();
                let was: Vec3 = t.iter().map(|v| Vec3::from(v.normal)).sum();
                let face = if face.dot(was) < 0.0 { -face } else { face };
                if face != Vec3::ZERO {
                    t.iter_mut().for_each(|v| v.normal = face.to_array());
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashSet;

    fn at(x: f32, y: f32, z: f32) -> Vertex {
        Vertex { pos: [x, y, z], normal: [0.0, 1.0, 0.0], color: [1.0; 4], ..Default::default() }
    }

    fn panel() -> Vec<Vertex> {
        let [a, b, c, d, e] = [at(0.0, 0.0, 0.0), at(1.7, 0.0, 0.1), at(1.6, 0.0, 1.1), at(0.1, 0.0, 0.9), at(3.0, 0.0, 0.5)];
        split([[a, c, b], [a, d, c], [b, c, e]].into_iter())
    }

    fn open_edges(tris: &[Vertex]) -> usize {
        let key = |v: &Vertex| v.pos.map(f32::to_bits);
        let mut seen: HashMap<_, usize> = HashMap::new();
        for t in tris.chunks_exact(3) {
            for i in 0..3 {
                let (a, b) = (key(&t[i]), key(&t[(i + 1) % 3]));
                *seen.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
            }
        }
        let on_rim = |p: [u32; 3]| {
            let [x, _, z] = p.map(f32::from_bits);
            let rim = [[0.0, 0.0], [1.7, 0.1], [3.0, 0.5], [1.6, 1.1], [0.1, 0.9]];
            (0..5).filter(|&i| {
                let (a, b): ([f32; 2], [f32; 2]) = (rim[i], rim[(i + 1) % 5]);
                ((b[0] - a[0]) * (z - a[1]) - (b[1] - a[1]) * (x - a[0])).abs() < 1e-4
            }).fold(0u32, |m, i| m | 1 << i)
        };
        seen.iter().filter(|((a, b), n)| **n == 1 && on_rim(*a) & on_rim(*b) == 0).count()
    }

    #[test]
    fn splitting_leaves_no_long_edges_and_opens_no_cracks() {
        let tris = panel();
        for t in tris.chunks_exact(3) {
            for i in 0..3 {
                assert!(Vec3::from(t[i].pos).distance(Vec3::from(t[(i + 1) % 3].pos)) <= LONGEST_EDGE_M + 1e-4);
            }
        }
        assert_eq!(open_edges(&tris), 0);
    }

    #[test]
    fn a_dented_panel_moves_in_one_piece() {
        let tris = panel();
        let bent = Body::new(tris.clone()).dent(&[], &|p| Vec3::new(0.0, -0.3 * (1.0 - p.x / 3.0).max(0.0), 0.0));
        let mut went: HashMap<[u32; 3], [f32; 3]> = HashMap::new();
        for (a, b) in tris.iter().zip(&bent) {
            assert_eq!(*went.entry(a.pos.map(f32::to_bits)).or_insert(b.pos), b.pos);
        }
        assert!(bent.iter().any(|v| v.pos[1] < -0.2));
    }

    #[test]
    fn a_corner_several_triangles_share_is_bent_once() {
        let tris = panel();
        let places: HashSet<_> = tris.iter().map(|v| v.pos.map(f32::to_bits)).collect();
        let bends = Cell::new(0);
        Body::new(tris.clone()).dent(&[], &|_| {
            bends.set(bends.get() + 1);
            Vec3::X * 0.1
        });
        assert!(places.len() * 2 < tris.len());
        assert_eq!(bends.get(), places.len());
    }

    #[test]
    fn no_dents_leaves_the_body_as_it_was() {
        let tris = panel();
        let same = Body::new(tris.clone()).dent(&[], &|_| Vec3::ZERO);
        assert!(tris.iter().zip(&same).all(|(a, b)| a.pos == b.pos && a.normal == b.normal && a.color == b.color));
    }

    #[test]
    fn the_arch_goes_where_its_wheel_went() {
        let wheel = WheelMount { hub: [0.7, 0.0, 0.0], radius: 0.3, width: 0.2, front: true, room: f32::INFINITY };
        let moved = Vec3::new(-0.1, 0.0, 0.0);
        let arch = Body::new([at(0.8, 0.3, 0.0); 3].to_vec()).dent(&[(wheel, moved)], &|_| Vec3::new(-0.5, 0.0, 0.0));
        assert!((arch[0].pos[0] - 0.7).abs() < 0.02 + 0.1 * CRUMPLE);
        let far = Body::new([at(0.8, 0.0, 1.5); 3].to_vec()).dent(&[(wheel, moved)], &|_| Vec3::new(-0.5, 0.0, 0.0));
        assert!(far[0].pos[0] < 0.4);
    }
}
