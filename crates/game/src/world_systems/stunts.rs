//! Money for risky driving: drifts, reverse entries, speed, jumps, trees passed close and spectators bowled over, paid once each one ends.

use config::Config;
use std::collections::HashMap;

/// What the car is doing this tick; `near` is each tree close by with the gap to the car's side in metres.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub slip: f64,
    pub speed: f64,
    pub wheels_down: usize,
    pub near: HashMap<u32, f64>,
    /// Spectators knocked down this tick.
    pub knocked: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Payout {
    pub label: &'static str,
    pub money: i64,
}

/// A drift or jump that has just paid: how long it lasted and how far the car travelled.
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
    near: HashMap<u32, Tree>,
    /// Metres travelled so far in the drift and in the jump under way.
    drift_m: f64,
    jump_m: f64,
    /// The drifts and jumps that paid in the latest `step`, for the stats.
    pub ended: Vec<Ended>,
    /// Spectators hit in one go, and the time since the last.
    bowled: usize,
    bowl_gap: f64,
    /// The car has stood on its wheels since it was last placed, so dropping in isn't a jump.
    settled: bool,
    /// Everything paid so far, so a delivery's banner can leave it out.
    pub earned: i64,
    message: Option<(String, f64)>,
}

impl Streak {
    /// Counts the time `on`; once it has been off for `grace` seconds, returns how long it lasted.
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
        let sliding = grounded && r.speed >= f("stunt_drift_min_speed_mps");
        let angle = r.slip.abs().to_degrees();
        let drifting = sliding && angle >= f("stunt_drift_min_angle_deg") && angle < 90.0;
        // Travelling tail first but still sideways; dead straight is only reversing.
        let backwards = sliding && angle >= 90.0 && angle <= f("stunt_reverse_max_angle_deg");
        let fast = r.speed >= f("stunt_fast_speed_mps");
        let jumping = self.settled && r.wheels_down == 0;
        let mut out = Vec::new();
        self.ended.clear();
        let metres = r.speed * dt;
        self.drift_m += if drifting { metres } else { 0.0 };
        self.jump_m += if jumping { metres } else { 0.0 };
        // Pays only if the car gets its nose back in front without losing its speed, so a spin-out earns nothing.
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
        out
    }

    /// A hit spoils the drift, the reverse entry, the speed run and the trees close by; a jump survives, as every landing is a hit.
    pub fn hit(&mut self) {
        (self.drift, self.reverse, self.fast) = Default::default();
        self.drift_m = 0.0;
        self.spoil_near();
    }

    pub fn spoil_near(&mut self) {
        self.near.values_mut().for_each(|t| t.pays = false);
    }

    /// The car was put somewhere else: nothing under way counts.
    pub fn reset(&mut self) {
        (self.drift, self.reverse, self.fast, self.jump) = Default::default();
        (self.drift_m, self.jump_m) = (0.0, 0.0);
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
