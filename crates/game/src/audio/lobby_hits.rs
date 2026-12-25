//! Crashes of another player's car, told from its falling health alone.

use super::noise::Noise;
use config::Config;
use std::collections::VecDeque;

#[derive(Default)]
pub struct LobbyHits {
    recent: VecDeque<(f64, f64)>,
    last: Option<(f64, f64)>,
}

impl LobbyHits {
    pub fn step(&mut self, hp: f64, now_s: f64, cfg: &Config) -> Option<Noise> {
        if !hp.is_finite() {
            return None;
        }
        let before = self.recent.back().map(|&(_, hp)| hp);
        let compare_s = cfg.f64("sfx_lobby_compare_s");
        self.recent.retain(|&(at_s, _)| now_s - at_s <= compare_s);
        let lost = self.recent.iter().map(|&(_, hp)| hp).fold(hp, f64::max) - hp;
        self.recent.push_back((now_s, hp));
        let wrecked = hp <= 0.0 && before.is_some_and(|b| b > 0.0);
        let fell = lost > 0.0 && lost >= cfg.f64("sfx_lobby_min_fall");
        if !(wrecked || fell) {
            return None;
        }
        self.recent.clear();
        self.recent.push_back((now_s, hp));
        if wrecked {
            return Some(noise("wreck", 0.0));
        }
        let gap_s = cfg.f64("sfx_impact_gap_s");
        if self.last.is_some_and(|(at_s, last)| now_s - at_s < gap_s && lost < 2.0 * last) {
            return None;
        }
        self.last = Some((now_s, lost));
        let big = cfg.f64("sfx_lobby_big_fall");
        let id = if lost >= big {
            "hit_big"
        } else if lost >= cfg.f64("sfx_lobby_medium_fall") {
            "hit_medium"
        } else {
            "hit_small"
        };
        Some(noise(id, -20.0 * (1.0 - (lost / big).min(1.0).sqrt())))
    }
}

fn noise(id: &'static str, gain_db: f64) -> Noise {
    Noise { id, gain_db, pan: 0.0, at: None }
}
