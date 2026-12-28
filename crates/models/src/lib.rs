//! Seeded generators for the level's models (buildings, farms, shops, start lines, spectators, trees), shared by the bakes and the labs.

pub mod adverts;
pub mod aero;
pub mod arch;
pub mod buildings;
pub mod crops;
pub mod farms;
pub mod prims;
pub mod shops;
pub mod spectators;
pub mod speed_trap;
pub mod start_lines;
pub mod suspension;
pub mod trees;

#[derive(Default, Clone, Debug)]
pub struct Mesh {
    pub pos: Vec<f32>,
    pub nrm: Vec<f32>,
    pub uv: Vec<f32>,
    pub col: Vec<f32>,
}

const SUN: [f64; 3] = [0.4, 0.8, 0.45];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    pub x: f64,
    pub z: f64,
    pub l: f64,
    pub w: f64,
    pub bottom: f64,
    pub top: f64,
    pub yaw: f64,
}

impl Solid {
    pub fn standing(x: f64, z: f64, l: f64, w: f64, top: f64) -> Solid {
        Solid { x, z, l, w, bottom: 0.0, top, yaw: 0.0 }
    }

    pub fn row(&self) -> [f64; 7] {
        [self.x, self.z, self.l, self.w, self.bottom, self.top, self.yaw].map(prims::r3)
    }

    pub fn holds(&self, p: [f64; 3], slack: f64) -> bool {
        let (s, c) = self.yaw.sin_cos();
        let (dx, dz) = (p[0] - self.x, p[2] - self.z);
        (c * dx - s * dz).abs() <= self.l / 2.0 + slack && (s * dx + c * dz).abs() <= self.w / 2.0 + slack && p[1] >= self.bottom - slack && p[1] <= self.top + slack
    }
}

pub(crate) const WALL_M: f64 = 0.1;

pub(crate) fn open_front(l: f64, w: f64, wall_h: f64, posts: impl Iterator<Item = f64>, post_z: f64, post_m: f64, roof: [f64; 2]) -> Vec<Solid> {
    let mut out = vec![Solid::standing(0.0, (WALL_M - w) / 2.0, l, WALL_M, wall_h)];
    out.extend([-1.0, 1.0].map(|side| Solid::standing(side * (l - WALL_M) / 2.0, 0.0, WALL_M, w, wall_h)));
    out.extend(posts.map(|x| Solid::standing(x, post_z, post_m, post_m, wall_h)));
    out.push(Solid { bottom: roof[0], ..Solid::standing(0.0, 0.0, l, w, roof[1]) });
    out
}

#[cfg(test)]
pub(crate) fn points_between(mesh: &Mesh, low: f32, high: f32) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for t in mesh.pos.chunks(9) {
        let at = |a: f32, b: f32| -> [f32; 3] { std::array::from_fn(|k| t[k] + (t[3 + k] - t[k]) * a + (t[6 + k] - t[k]) * b) };
        for i in 0..=24 {
            for j in 0..=24 - i {
                let p = at(i as f32 / 24.0, j as f32 / 24.0);
                if (low..=high).contains(&p[1]) {
                    out.push(p.map(f64::from));
                }
            }
        }
    }
    out
}

pub fn sunlight(normal: [f64; 3]) -> f64 {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    0.65 + 0.35 * (dot(normal, SUN) / dot(SUN, SUN).sqrt()).max(0.0)
}

impl Mesh {
    pub fn lit_at_yaw(mut self, yaw: f64) -> Mesh {
        let (s, c) = yaw.sin_cos();
        for (col, n) in self.col.chunks_mut(3).zip(self.nrm.chunks(3)) {
            let [x, y, z] = [n[0] as f64, n[1] as f64, n[2] as f64];
            let k = sunlight([x * c + z * s, y, z * c - x * s]) / sunlight([x, y, z]);
            col.iter_mut().for_each(|v| *v = (*v as f64 * k) as f32);
        }
        self
    }

    pub fn tris(&self) -> usize {
        self.pos.len() / 9
    }
}

pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(seed)
    }

    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B79F5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_model_is_lit_from_the_same_side_of_the_world_and_keeps_its_paint() {
        let paint = [0.8f32, 0.5, 0.2];
        let wall = |n: [f32; 3]| Mesh { nrm: n.to_vec(), col: paint.map(|p| (p as f64 * sunlight(n.map(f64::from))) as f32).to_vec(), ..Default::default() };
        let quarter = std::f64::consts::FRAC_PI_2;
        let turned = wall([0.0, 0.0, 1.0]).lit_at_yaw(quarter);
        for (got, want) in turned.col.iter().zip(&wall([1.0, 0.0, 0.0]).col) {
            assert!((got - want).abs() < 1e-6, "a front wall turned to face +x should be lit as a +x wall: {got}, not {want}");
        }
        assert!(sunlight([0.0, 0.0, 1.0]) > sunlight([0.0, 0.0, -1.0]));
    }
}
