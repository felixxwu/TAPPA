//! Money for risky driving: drifts, reverse entries, 360s, speed, jumps, trees passed close and spectators bowled over, paid once each one ends.

use config::Config;
use gdcompat::wrapf;
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const SPIN_STEP_RAD: f64 = PI / 18.0;
const SPIN_SHORT_RAD: f64 = PI / 9.0;
const LANDING_S: f64 = 0.4;
const SPINS: [&str; 3] = ["360", "720", "1080"];

#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub slip: f64,
    pub speed: f64,
    pub wheels_down: usize,
    pub tipped: bool,
    pub near: HashMap<u32, f64>,
    pub knocked: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Payout {
    pub label: &'static str,
    pub money: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ended {
    pub label: &'static str,
    pub seconds: f64,
    pub metres: f64,
    pub money: i64,
}

#[derive(Clone, Copy, Default)]
struct Streak {
    held: f64,
    out: f64,
}

#[derive(Clone, Copy, Default)]
struct Spin {
    last_slip: f64,
    turned: f64,
    furthest: f64,
    stalled_s: f64,
}

impl Spin {
    fn from(slip: f64) -> Spin {
        let turned = if slip.abs() < FRAC_PI_2 { slip } else { 0.0 };
        Spin { last_slip: slip, turned, furthest: turned, stalled_s: 0.0 }
    }

    fn step(&mut self, dt: f64, slip: f64, grace: f64) -> usize {
        self.turned += wrapf(slip - self.last_slip, -PI, PI);
        self.last_slip = slip;
        let way = if self.furthest == 0.0 { self.turned } else { self.furthest }.signum();
        let gained = (self.turned - self.furthest) * way;
        if gained >= SPIN_STEP_RAD {
            (self.furthest, self.stalled_s) = (self.turned, 0.0);
            return 0;
        }
        self.stalled_s += dt;
        if gained > -SPIN_STEP_RAD && self.stalled_s < grace {
            return 0;
        }
        self.end(slip)
    }

    fn end(&mut self, slip: f64) -> usize {
        let far = self.furthest.abs().max(self.turned.abs());
        *self = Spin::from(slip);
        ((far + SPIN_SHORT_RAD) / TAU) as usize
    }

    fn past_backwards(&self) -> bool {
        self.turned.abs() > PI
    }
}

struct Tree {
    pays: bool,
    gap: f64,
}

#[derive(Default)]
pub struct Stunts {
    drift: Streak,
    reverse: Streak,
    fast: Streak,
    jump: Streak,
    spin: Spin,
    down_s: f64,
    near: HashMap<u32, Tree>,
    drift_m: f64,
    jump_m: f64,
    pub ended: Vec<Ended>,
    bowled: usize,
    bowl_gap: f64,
    settled: bool,
    pub earned: i64,
    message: Option<(String, f64)>,
}

impl Streak {
    fn step(&mut self, dt: f64, on: bool, grace: f64) -> Option<f64> {
        if on {
            self.held += dt;
            self.out = 0.0;
        } else if self.held > 0.0 {
            self.out += dt;
            if self.out >= grace {
                return Some(std::mem::take(self).held);
            }
        }
        None
    }
}

impl Stunts {
    pub fn step(&mut self, dt: f64, r: &Reading, c: &Config) -> Vec<Payout> {
        let f = |k: &str| c.f64(k);
        let grounded = r.wheels_down >= 3;
        self.settled |= grounded;
        self.down_s = if r.wheels_down == 0 { 0.0 } else { self.down_s + dt };
        let turns = if r.tipped {
            self.spin = Spin::from(r.slip);
            0
        } else if r.speed < f("stunt_drift_min_speed_mps") {
            self.spin.end(r.slip)
        } else {
            self.spin.step(dt, r.slip, f("stunt_grace_s"))
        };
        let spinning = self.spin.past_backwards();
        if spinning {
            self.drop_slides();
        }
        let sliding = grounded && !spinning && r.speed >= f("stunt_drift_min_speed_mps");
        let angle = r.slip.abs().to_degrees();
        let drifting = sliding && angle >= f("stunt_drift_min_angle_deg") && angle < 90.0;
        let backwards = sliding && angle >= 90.0 && angle <= f("stunt_reverse_max_angle_deg");
        let fast = r.speed >= f("stunt_fast_speed_mps");
        let jumping = self.settled && r.wheels_down == 0;
        let mut out = Vec::new();
        self.ended.clear();
        let metres = r.speed * dt;
        self.drift_m += if drifting { metres } else { 0.0 };
        self.jump_m += if jumping { metres } else { 0.0 };
        if let Some(held) = self.reverse.step(dt, backwards, f("stunt_grace_s")) {
            if held >= f("stunt_reverse_min_s") && sliding && angle < 90.0 {
                out.push(Payout { label: "Reverse entry", money: (held * f("stunt_reverse_money_per_s")).round() as i64 });
            }
        }
        for (label, streak, on, per_s, min_s, travelled) in [
            ("Drift", &mut self.drift, drifting, f("stunt_drift_money_per_s"), f("stunt_min_s"), Some(&mut self.drift_m)),
            ("Speed", &mut self.fast, fast, f("stunt_fast_money_per_s"), f("stunt_min_s"), None),
            ("Jump", &mut self.jump, jumping, f("stunt_jump_money_per_s"), f("stunt_jump_min_s"), Some(&mut self.jump_m)),
        ] {
            let Some(held) = streak.step(dt, on, f("stunt_grace_s")) else { continue };
            let tracked = travelled.is_some();
            let metres = travelled.map_or(0.0, std::mem::take);
            if held >= min_s {
                let money = (held * per_s).round() as i64;
                out.push(Payout { label, money });
                if tracked {
                    self.ended.push(Ended { label, seconds: held, metres, money });
                }
            }
        }
        self.bowled += r.knocked;
        self.bowl_gap = if r.knocked > 0 { 0.0 } else { self.bowl_gap + dt };
        if self.bowled > 0 && self.bowl_gap >= f("stunt_grace_s") {
            out.push(Payout { label: "Bowling", money: (std::mem::take(&mut self.bowled) as f64 * f("stunt_bowling_money")).round() as i64 });
        }
        let fast_enough = r.speed >= f("stunt_near_miss_min_speed_mps");
        for (&id, &gap) in &r.near {
            let t = self.near.entry(id).or_insert(Tree { pays: fast_enough, gap });
            t.gap = t.gap.min(gap);
        }
        let (far, near, radius) = (f("stunt_near_miss_money"), f("stunt_near_miss_max_money"), f("stunt_near_miss_radius_m"));
        self.near.retain(|id, t| {
            let here = r.near.contains_key(id);
            if !here && t.pays {
                out.push(Payout { label: "Near miss", money: (near + (far - near) * (t.gap / radius).clamp(0.0, 1.0)).round() as i64 });
            }
            here
        });
        if turns > 0 {
            out.push(Payout { label: SPINS[turns.min(SPINS.len()) - 1], money: (turns as f64 * f("stunt_spin_money")).round() as i64 });
        }
        out
    }

    pub fn settle(&mut self, c: &Config) -> Vec<Payout> {
        let stopped = Reading { wheels_down: 4, ..Default::default() };
        self.step(c.f64("stunt_grace_s"), &stopped, c)
    }

    pub fn hit(&mut self) {
        self.fast = Streak::default();
        self.drop_slides();
        if self.down_s > LANDING_S {
            self.spin = Spin::default();
        }
        self.spoil_near();
    }

    fn drop_slides(&mut self) {
        (self.drift, self.reverse) = Default::default();
        self.drift_m = 0.0;
    }

    pub fn spoil_near(&mut self) {
        self.near.values_mut().for_each(|t| t.pays = false);
    }

    pub fn reset(&mut self) {
        (self.drift, self.reverse, self.fast, self.jump) = Default::default();
        (self.drift_m, self.jump_m) = (0.0, 0.0);
        self.spin = Spin::default();
        self.near.clear();
        self.bowled = 0;
        self.settled = false;
    }

    pub fn say(&mut self, text: String, seconds: f64) {
        self.message = Some((text, seconds));
    }

    pub fn fade(&mut self, dt: f64) {
        if let Some((_, left)) = &mut self.message {
            *left -= dt;
        }
        self.message.take_if(|m| m.1 <= 0.0);
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|m| m.0.as_str())
    }
}
