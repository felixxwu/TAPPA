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
