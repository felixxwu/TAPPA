//! The car's own noises: landing, bottoming out, gear shifts and the handbrake.

use super::noise::Noise;
use config::Config;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarNow {
    pub wheels_down: usize,
    pub fall_ms: f64,
    pub into_stop: [f64; 4],
    pub right: [bool; 4],
    pub gear: i32,
    pub handbrake: bool,
}

#[derive(Default)]
pub struct CarNoises {}

impl CarNoises {
    pub fn settle(&mut self, _now: &CarNow) {}

    pub fn step(&mut self, _now: &CarNow, _dt_s: f64, _cfg: &Config) -> Vec<Noise> {
        Vec::new()
    }
}
