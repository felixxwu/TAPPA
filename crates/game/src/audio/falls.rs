//! A felled tree: its crack when the car breaks it and its thud when it lands.

use super::noise::Noise;
use config::Config;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falling {
    pub size: f64,
    pub speed_ms: f64,
    pub at: [f32; 3],
    pub lands_in_s: f64,
}

#[derive(Default)]
pub struct Falls {}

impl Falls {
    pub fn start(&mut self, _tree: Falling, _cfg: &Config) -> Noise {
        Noise { id: "tree_crack", gain_db: f64::NEG_INFINITY, pan: 0.0, at: None }
    }

    pub fn step(&mut self, _dt_s: f64, _cfg: &Config) -> Vec<Noise> {
        Vec::new()
    }

    pub fn clear(&mut self) {}
}
