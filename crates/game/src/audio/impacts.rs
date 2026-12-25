//! What a hit sounds like: how hard it was and what the car's body struck.

use super::noise::Noise;
use config::Config;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Ground,
    Stone,
    Wood,
    Metal,
    Tree,
    Fence,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpactIn {
    pub dv_ms: f64,
    pub side: f32,
    pub material: Material,
}

#[derive(Default)]
pub struct Impacts {}

impl Impacts {
    pub fn step(&mut self, _hits: &[ImpactIn], _dt_s: f64, _cfg: &Config) -> Vec<Noise> {
        Vec::new()
    }
}
