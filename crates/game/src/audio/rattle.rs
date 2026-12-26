//! The rattle of a damaged car's loose parts, shaken by a sudden rise in the load on a wheel.

use super::car_noises::level_db;
use super::noise::Noise;
use config::Config;

const SLOWEST_MS: f64 = 2.0;
const RANGE_DB: f64 = 14.0;
const TICK_SLACK_S: f64 = 1e-9;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RattleIn {
    pub loads: [f64; 4],
    pub right: [bool; 4],
    pub damage: f64,
    pub speed_ms: f64,
}

#[derive(Default)]
pub struct Rattle {
    loads: Option<[f64; 4]>,
    wait_s: f64,
}

impl Rattle {
    pub fn settle(&mut self) {
        *self = Rattle::default();
    }

    pub fn step(&mut self, now: &RattleIn, dt_s: f64, cfg: &Config) -> Option<Noise> {
        self.wait_s -= dt_s;
        let last = self.loads.replace(now.loads)?;
        let jolt = cfg.f64("sfx_rattle_jolt");
        let loose = now.damage.is_finite() && now.damage > cfg.f64("sfx_rattle_from_damage").max(0.0);
        let moving = now.speed_ms.is_finite() && now.speed_ms >= SLOWEST_MS;
        if !loose || !moving || self.wait_s > TICK_SLACK_S {
            return None;
        }
        let (mut hardest, mut sides, mut jolted) = (0.0f64, 0.0, 0.0);
        for ((load, before), right) in now.loads.into_iter().zip(last).zip(now.right) {
            let rise = load - before;
            if rise.is_finite() && rise >= jolt {
                hardest = hardest.max(rise);
                sides += if right { 1.0 } else { -1.0 };
                jolted += 1.0;
            }
        }
        if jolted == 0.0 {
            return None;
        }
        self.wait_s = cfg.f64("sfx_rattle_gap_s");
        let share = now.damage.min(1.0) * (hardest / cfg.f64("sfx_rattle_full")).min(1.0);
        let pan = (sides / jolted * cfg.f64("sfx_side_pan")) as f32;
        Some(Noise { id: "rattle", gain_db: level_db(RANGE_DB, share), pan, at: None })
    }
}
