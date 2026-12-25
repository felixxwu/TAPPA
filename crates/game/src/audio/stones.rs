//! Stones pinging off the underside on gravel: decides when the next one hits, how hard and on which side.

use super::driving::{DrivingIn, WheelIn};
use config::Config;
use gdcompat::streams::make_stream;
use gdcompat::Rng;

const SLOWEST_MS: f64 = 0.5;
const SKID_SLIP_MS: f64 = 1.0;
const LONGEST_STEP_S: f64 = 0.25;
const QUIETEST_DB: f64 = -18.0;
const BIG_ONES_RARITY: i32 = 3;

pub struct Stones {
    rng: Rng,
    since_s: f64,
    due: f64,
}

impl Stones {
    pub fn new(seed: i64) -> Stones {
        let mut rng = make_stream(seed, "stones", 0);
        let due = wait(&mut rng);
        Stones { rng, since_s: f64::INFINITY, due }
    }

    pub fn step(&mut self, input: &DrivingIn, dt_s: f64, cfg: &Config) -> Option<(f64, f32)> {
        if !(dt_s > 0.0 && dt_s <= LONGEST_STEP_S) {
            return None;
        }
        let open_s = (self.since_s + dt_s - cfg.f64("sfx_stone_gap_s")).clamp(0.0, dt_s);
        self.since_s += dt_s;
        let rates = input.wheels.map(|w| if input.snowy { 0.0 } else { hits_per_s(&w, cfg) });
        let total: f64 = rates.iter().sum();
        if !(total > 0.0 && open_s > 0.0) {
            return None;
        }
        self.due -= total * open_s;
        if self.due > 0.0 {
            return None;
        }
        self.since_s = 0.0;
        self.due = (self.due + wait(&mut self.rng)).max(0.0);
        let mut pick = f64::from(self.rng.randf()) * total;
        let hit = rates.iter().position(|&r| {
            pick -= r;
            r > 0.0 && pick <= 0.0
        })?;
        let side = if input.wheels[hit].right { 1.0 } else { -1.0 };
        let pan = side * cfg.f64("sfx_side_pan") as f32 * self.rng.randf_range(0.5, 1.0);
        let size = f64::from(self.rng.randf()).powi(BIG_ONES_RARITY);
        Some((QUIETEST_DB * (1.0 - size), pan))
    }
}

fn wait(rng: &mut Rng) -> f64 {
    -f64::from(1.0 - rng.randf()).max(1e-9).ln()
}

fn hits_per_s(wheel: &WheelIn, cfg: &Config) -> f64 {
    let speed = wheel.ground_ms.abs().max(wheel.tread_ms.abs());
    if !(wheel.live && speed >= SLOWEST_MS && speed.is_finite()) {
        return 0.0;
    }
    let gravel = (wheel.road - wheel.tarmac).clamp(0.0, 1.0);
    let skidding = wheel.slip_use > cfg.f64("sfx_skid_start_use") && wheel.slip_ms() > SKID_SLIP_MS;
    let share = (speed / cfg.f64("sfx_roll_full_ms")).min(1.0);
    cfg.f64("sfx_stone_rate_hz") / 4.0 * gravel * share * if skidding { 2.0 } else { 1.0 }
}
