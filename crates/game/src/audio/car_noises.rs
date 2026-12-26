//! The car's own noises: landing, bottoming out, gear shifts and the handbrake.

use super::noise::Noise;
use config::Config;

const LAND_MIN_MS: f64 = 0.8;
const LAND_RANGE_DB: f64 = 18.0;
const BOTTOM_RANGE_DB: f64 = 12.0;
const REARM_TRAVEL: f64 = 0.05;
const SHIFT_GAP_S: f64 = 0.1;
const TICK_SLACK_S: f64 = 1e-9;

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
pub struct CarNoises {
    last: CarNow,
    dropping: bool,
    air_s: f64,
    in_stop: [bool; 4],
    bottom_wait_s: f64,
    shift_wait_s: f64,
}

pub fn level_db(range_db: f64, share: f64) -> f64 {
    -range_db * (1.0 - share.clamp(0.0, 1.0).sqrt())
}

fn centred(id: &'static str) -> Noise {
    Noise { id, gain_db: 0.0, pan: 0.0, at: None }
}

impl CarNoises {
    pub fn settle(&mut self, now: &CarNow) {
        *self = CarNoises { last: *now, dropping: true, in_stop: now.into_stop.map(|share| share > 0.0), ..Default::default() };
    }

    pub fn step(&mut self, now: &CarNow, dt_s: f64, cfg: &Config) -> Vec<Noise> {
        self.bottom_wait_s -= dt_s;
        self.shift_wait_s -= dt_s;
        let mut noises = Vec::new();
        noises.extend(self.land(now, dt_s, cfg));
        noises.extend(self.bottom_out(now, cfg));
        if now.gear != self.last.gear && self.shift_wait_s <= TICK_SLACK_S {
            self.shift_wait_s = SHIFT_GAP_S;
            noises.push(centred("gear_shift"));
        }
        if now.handbrake && !self.last.handbrake {
            noises.push(centred("handbrake"));
        }
        self.last = *now;
        noises
    }

    fn land(&mut self, now: &CarNow, dt_s: f64, cfg: &Config) -> Option<Noise> {
        if now.wheels_down == 0 {
            self.air_s += dt_s;
            return None;
        }
        let air_s = std::mem::take(&mut self.air_s);
        if std::mem::take(&mut self.dropping) {
            if air_s > 0.0 {
                self.bottom_wait_s = cfg.f64("sfx_bottom_gap_s");
            }
            return None;
        }
        let heard = air_s > 0.0 && air_s + TICK_SLACK_S >= cfg.f64("sfx_land_air_s") && now.fall_ms >= LAND_MIN_MS;
        heard.then(|| Noise { gain_db: level_db(LAND_RANGE_DB, now.fall_ms / cfg.f64("sfx_land_full_ms")), ..centred("land") })
    }

    fn bottom_out(&mut self, now: &CarNow, cfg: &Config) -> Option<Noise> {
        let rearm = -REARM_TRAVEL / (1.0 - cfg.f64("bump_stop_start")).max(REARM_TRAVEL);
        let (mut deepest, mut sides, mut entered) = (0.0f64, 0.0, 0.0);
        for ((in_stop, share), right) in self.in_stop.iter_mut().zip(now.into_stop).zip(now.right) {
            if *in_stop {
                *in_stop = share > rearm;
            } else if share > 0.0 {
                *in_stop = true;
                deepest = deepest.max(share);
                sides += if right { 1.0 } else { -1.0 };
                entered += 1.0;
            }
        }
        if entered == 0.0 || self.bottom_wait_s > TICK_SLACK_S {
            return None;
        }
        self.bottom_wait_s = cfg.f64("sfx_bottom_gap_s");
        let pan = (sides / entered * cfg.f64("sfx_side_pan")) as f32;
        Some(Noise { gain_db: level_db(BOTTOM_RANGE_DB, deepest), pan, ..centred("bottom_out") })
    }
}
