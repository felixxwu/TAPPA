//! Crashes of another player's car, told from its falling health alone.

use super::noise::Noise;
use config::Config;

#[derive(Default)]
pub struct LobbyHits {}

impl LobbyHits {
    pub fn step(&mut self, _hp: f64, _now_s: f64, _cfg: &Config) -> Option<Noise> {
        None
    }
}
