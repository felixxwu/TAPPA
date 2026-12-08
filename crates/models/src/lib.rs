//! Seeded generators for the level's models (buildings, farms, shops, start lines, spectators, trees), shared by the bakes and the labs.

pub mod aero;
pub mod buildings;
pub mod crops;
pub mod farms;
pub mod prims;
pub mod shops;
pub mod spectators;
pub mod start_lines;
pub mod trees;

/// Every generator returns one of these: flat triangles (3 vertices each, no index), one entry per vertex.
/// `nrm` (3 floats per vertex) and `uv` (2 per vertex) stay empty when a generator has none (spectators).
/// `col` is 3 floats per vertex, baked colour and sun shading.
#[derive(Default, Clone, Debug)]
pub struct Mesh {
    pub pos: Vec<f32>,
    pub nrm: Vec<f32>,
    pub uv: Vec<f32>,
    pub col: Vec<f32>,
}

impl Mesh {
    pub fn tris(&self) -> usize {
        self.pos.len() / 9
    }
}

/// The small seeded generator (mulberry32) every model JS file used, so a seed gives the same numbers as before.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(seed)
    }

    /// Next value in [0, 1).
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B79F5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}
