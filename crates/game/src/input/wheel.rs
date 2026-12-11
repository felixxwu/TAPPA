//! A racing wheel as a driving input: raw axis readings (the code `gilrs` gives each axis) become steering and pedal strengths
//! through a calibration the player's set-up wizard (`viewer --setup-wheel`) writes to `wheel.json`.
//!
//! Steering is a position in -1..=1 (negative left); pedals are 0..=1. While a calibrated wheel is the active device the game
//! steers directly (`Car::direct_steering`): the wheel angle is the road-wheel angle.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The storage key the calibration is kept under.
pub const WHEEL_FILE: &str = "wheel.json";

/// A pedal: the raw reading with the foot off and with it flat down (either may be the larger).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PedalCal {
    pub code: String,
    pub released: f32,
    pub pressed: f32,
}

impl PedalCal {
    pub fn value(&self, raw: f32) -> f32 {
        let span = self.pressed - self.released;
        if span.abs() < 0.05 { 0.0 } else { ((raw - self.released) / span).clamp(0.0, 1.0) }
    }
}

/// The wheel: raw readings at the centre and at each full lock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SteerCal {
    pub code: String,
    pub left: f32,
    pub centre: f32,
    pub right: f32,
}

impl SteerCal {
    /// -1 (full left) to +1 (full right) before deadzone and curve.
    pub fn position(&self, raw: f32) -> f32 {
        let (end, sign) = if (raw - self.centre) * (self.right - self.centre) >= 0.0 { (self.right, 1.0) } else { (self.left, -1.0) };
        let span = (end - self.centre).abs();
        if span < 0.05 { 0.0 } else { sign * ((raw - self.centre).abs() / span).min(1.0) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WheelConfig {
    pub steer: Option<SteerCal>,
    pub throttle: Option<PedalCal>,
    pub brake: Option<PedalCal>,
    /// Share of the wheel's travel that gives full lock: 1 is the whole range, 0.5 reaches full lock at half the turn.
    pub lock_share: f32,
    /// Steering within this much of the centre reads as straight.
    pub deadzone: f32,
    /// Exponent applied to the steering position: 1 is linear, above 1 softens the middle.
    pub linearity: f32,
}

impl Default for WheelConfig {
    fn default() -> Self {
        WheelConfig { steer: None, throttle: None, brake: None, lock_share: 1.0, deadzone: 0.01, linearity: 1.0 }
    }
}

impl WheelConfig {
    pub fn from_json(text: &str) -> Option<WheelConfig> {
        serde_json::from_str(text).ok()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Live readings run through a `WheelConfig`.
#[derive(Default)]
pub struct Wheel {
    pub config: WheelConfig,
    raw: HashMap<String, f32>,
}

impl Wheel {
    pub fn new(config: WheelConfig) -> Self {
        Wheel { config, raw: HashMap::new() }
    }

    pub fn feed(&mut self, code: &str, value: f32) {
        self.raw.insert(code.to_string(), value);
    }

    /// Whether the wheel has reported since it was calibrated, so a configured but unplugged wheel leaves keyboard and pad in charge.
    pub fn active(&self) -> bool {
        self.config.steer.as_ref().is_some_and(|s| self.raw.contains_key(&s.code))
    }

    /// -1 (left) to +1 (right).
    pub fn steer(&self) -> f32 {
        let Some(s) = &self.config.steer else { return 0.0 };
        let Some(&raw) = self.raw.get(&s.code) else { return 0.0 };
        let c = &self.config;
        let p = (s.position(raw) / c.lock_share.clamp(0.1, 1.0)).clamp(-1.0, 1.0);
        if p.abs() <= c.deadzone {
            return 0.0;
        }
        let live = (p.abs() - c.deadzone) / (1.0 - c.deadzone);
        p.signum() * live.powf(c.linearity.max(0.1))
    }

    fn pedal(&self, cal: &Option<PedalCal>) -> f32 {
        cal.as_ref().and_then(|p| self.raw.get(&p.code).map(|&r| p.value(r))).unwrap_or(0.0)
    }

    pub fn throttle(&self) -> f32 {
        self.pedal(&self.config.throttle)
    }

    pub fn brake(&self) -> f32 {
        self.pedal(&self.config.brake)
    }
}

/// The set-up steps, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Rest,
    Left,
    Right,
    Throttle,
    Brake,
    Done,
}

impl Step {
    pub fn prompt(self) -> &'static str {
        match self {
            Step::Rest => "Wiggle the wheel and press each pedal once so each reports, then let go of everything (hands and feet off) and press Enter.",
            Step::Left => "Turn the wheel all the way LEFT and hold it there, then press Enter.",
            Step::Right => "Turn the wheel all the way RIGHT and hold it there, then press Enter.",
            Step::Throttle => "Press the THROTTLE pedal flat down and hold it, then press Enter.",
            Step::Brake => "Press the BRAKE pedal flat down and hold it, then press Enter.",
            Step::Done => "Done.",
        }
    }
}

/// Learns a `WheelConfig` from what the player does at each step: the axis that moved furthest from its resting value is the one meant.
pub struct Wizard {
    step: Step,
    latest: HashMap<String, f32>,
    rest: HashMap<String, f32>,
    config: WheelConfig,
    left: Option<(String, f32)>,
}

impl Default for Wizard {
    fn default() -> Self {
        Self::new()
    }
}

impl Wizard {
    pub fn new() -> Self {
        Wizard { step: Step::Rest, latest: HashMap::new(), rest: HashMap::new(), config: WheelConfig::default(), left: None }
    }

    pub fn step(&self) -> Step {
        self.step
    }

    pub fn feed(&mut self, code: &str, value: f32) {
        self.latest.insert(code.to_string(), value);
    }

    pub fn config(&self) -> &WheelConfig {
        &self.config
    }

    /// The axis (not in `skip`) now furthest from its resting value, with that rest value and the current one.
    fn moved(&self, skip: &[&str]) -> Option<(String, f32, f32)> {
        self.latest
            .iter()
            .filter(|(c, _)| !skip.contains(&c.as_str()))
            .filter_map(|(c, &now)| self.rest.get(c).map(|&r| (c.clone(), r, now)))
            .max_by(|a, b| (a.2 - a.1).abs().total_cmp(&(b.2 - b.1).abs()))
            .filter(|(_, r, now)| (now - r).abs() >= 0.2)
    }

    /// Takes what the player did in the current step and moves on; `Err` says what to ask again.
    pub fn advance(&mut self) -> Result<Step, String> {
        match self.step {
            Step::Rest => {
                if self.latest.is_empty() {
                    return Err("No axis has reported anything yet: wiggle the wheel and pedals once, then try again.".into());
                }
                self.rest = self.latest.clone();
                self.step = Step::Left;
            }
            Step::Left => {
                let (code, rest, now) = self.moved(&[]).ok_or("No axis moved: turn the wheel further.")?;
                self.config.steer = Some(SteerCal { code: code.clone(), left: now, centre: rest, right: rest });
                self.left = Some((code, now));
                self.step = Step::Right;
            }
            Step::Right => {
                let steer = self.config.steer.as_ref().ok_or("Turn the wheel left first.")?.code.clone();
                let now = *self.latest.get(&steer).ok_or("The wheel stopped reporting.")?;
                let s = self.config.steer.as_mut().ok_or("Turn the wheel left first.")?;
                if (now - s.centre) * (s.left - s.centre) >= 0.0 || (now - s.centre).abs() < 0.2 {
                    return Err("The wheel is not turned right of centre: turn it all the way right.".into());
                }
                s.right = now;
                self.step = Step::Throttle;
            }
            Step::Throttle => {
                let steer = self.config.steer.as_ref().map(|s| s.code.clone()).unwrap_or_default();
                let (code, rest, now) = self.moved(&[&steer]).ok_or("No pedal moved: press the throttle flat down.")?;
                self.config.throttle = Some(PedalCal { code, released: rest, pressed: now });
                self.step = Step::Brake;
            }
            Step::Brake => {
                let steer = self.config.steer.as_ref().map(|s| s.code.clone()).unwrap_or_default();
                let throttle = self.config.throttle.as_ref().map(|p| p.code.clone()).unwrap_or_default();
                let (code, rest, now) = self.moved(&[&steer, &throttle]).ok_or("No second pedal moved: press the brake flat down.")?;
                self.config.brake = Some(PedalCal { code, released: rest, pressed: now });
                self.step = Step::Done;
            }
            Step::Done => {}
        }
        Ok(self.step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cal() -> WheelConfig {
        WheelConfig {
            steer: Some(SteerCal { code: "s".into(), left: -1.0, centre: 0.0, right: 1.0 }),
            throttle: Some(PedalCal { code: "t".into(), released: 1.0, pressed: -1.0 }),
            brake: Some(PedalCal { code: "b".into(), released: -1.0, pressed: 1.0 }),
            ..WheelConfig::default()
        }
    }

    #[test]
    fn steering_runs_from_full_left_to_full_right_and_is_zero_at_the_centre() {
        let mut w = Wheel::new(cal());
        for (raw, want) in [(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0)] {
            w.feed("s", raw);
            assert!((w.steer() - want).abs() < 1e-5, "{raw} -> {}", w.steer());
        }
        w.feed("s", 0.5);
        assert!(w.steer() > 0.0);
        w.feed("s", -0.5);
        assert!(w.steer() < 0.0, "left of centre steers left");
    }

    #[test]
    fn steering_grows_with_the_wheel_angle_and_stays_in_range() {
        let mut w = Wheel::new(cal());
        let mut last = -2.0;
        for i in -20..=20 {
            w.feed("s", i as f32 / 10.0);
            let v = w.steer();
            assert!((-1.0..=1.0).contains(&v));
            assert!(v >= last, "never goes back down as the wheel turns right");
            last = v;
        }
    }

    #[test]
    fn an_off_centre_wheel_and_unequal_ranges_still_reach_full_lock_each_way() {
        let c = WheelConfig { steer: Some(SteerCal { code: "s".into(), left: 0.1, centre: 0.4, right: 0.9 }), ..WheelConfig::default() };
        let mut w = Wheel::new(c);
        w.feed("s", 0.1);
        assert!((w.steer() + 1.0).abs() < 1e-5);
        w.feed("s", 0.9);
        assert!((w.steer() - 1.0).abs() < 1e-5);
        w.feed("s", 0.4);
        assert_eq!(w.steer(), 0.0);
    }

    #[test]
    fn pedals_read_zero_released_one_down_whichever_way_the_axis_runs() {
        let mut w = Wheel::new(cal());
        w.feed("t", 1.0);
        w.feed("b", -1.0);
        assert_eq!((w.throttle(), w.brake()), (0.0, 0.0));
        w.feed("t", -1.0);
        w.feed("b", 1.0);
        assert_eq!((w.throttle(), w.brake()), (1.0, 1.0));
        w.feed("t", 0.0);
        assert!((w.throttle() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn deadzone_lock_share_and_linearity_shape_the_steering() {
        let mut c = cal();
        c.deadzone = 0.1;
        let mut w = Wheel::new(c.clone());
        w.feed("s", 0.05);
        assert_eq!(w.steer(), 0.0, "inside the deadzone");
        w.feed("s", 1.0);
        assert!((w.steer() - 1.0).abs() < 1e-5, "the deadzone does not cost the full lock");
        c.deadzone = 0.0;
        c.lock_share = 0.5;
        let mut w = Wheel::new(c.clone());
        w.feed("s", 0.5);
        assert!((w.steer() - 1.0).abs() < 1e-5, "half the turn is full lock");
        c.lock_share = 1.0;
        c.linearity = 2.0;
        let mut w = Wheel::new(c);
        w.feed("s", 0.5);
        assert!(w.steer() < 0.5 && w.steer() > 0.0, "a curve softens the middle");
    }

    #[test]
    fn the_wheel_is_active_only_after_it_has_reported() {
        let mut w = Wheel::new(cal());
        assert!(!w.active());
        w.feed("t", 1.0);
        assert!(!w.active(), "a pedal alone is not the wheel");
        w.feed("s", 0.0);
        assert!(w.active());
        assert!(!Wheel::default().active(), "no calibration, never active");
    }

    #[test]
    fn a_config_round_trips_through_json_and_a_bad_file_is_ignored() {
        let c = cal();
        assert_eq!(WheelConfig::from_json(&c.to_json()), Some(c));
        assert_eq!(WheelConfig::from_json("not json"), None);
        assert!(WheelConfig::from_json("{}").is_some(), "missing fields take their defaults");
    }

    /// Drives the wizard like a player would: every step, the named axes move and the rest sit still.
    fn run_wizard(moves: &[(Step, &[(&str, f32)])]) -> Wizard {
        let mut z = Wizard::new();
        for (c, v) in [("s", 0.0), ("t", 1.0), ("b", -1.0), ("noise", 0.3)] {
            z.feed(c, v);
        }
        assert_eq!(z.advance(), Ok(Step::Left));
        for (step, axes) in moves {
            assert_eq!(z.step(), *step);
            for (c, v) in *axes {
                z.feed(c, *v);
            }
            z.advance().unwrap();
        }
        z
    }

    #[test]
    fn the_wizard_finds_the_wheel_and_both_pedals_from_what_moved() {
        let z = run_wizard(&[
            (Step::Left, &[("s", -0.9), ("noise", 0.32)]),
            (Step::Right, &[("s", 0.95)]),
            (Step::Throttle, &[("s", 0.0), ("t", -1.0)]),
            (Step::Brake, &[("t", 1.0), ("b", 0.8)]),
        ]);
        assert_eq!(z.step(), Step::Done);
        let c = z.config();
        let s = c.steer.as_ref().unwrap();
        assert_eq!((s.code.as_str(), s.left, s.centre, s.right), ("s", -0.9, 0.0, 0.95));
        let t = c.throttle.as_ref().unwrap();
        assert_eq!((t.code.as_str(), t.released, t.pressed), ("t", 1.0, -1.0));
        let b = c.brake.as_ref().unwrap();
        assert_eq!((b.code.as_str(), b.released, b.pressed), ("b", -1.0, 0.8));
    }

    #[test]
    fn the_wizard_asks_again_when_nothing_moved_or_the_wheel_went_the_wrong_way() {
        let mut z = Wizard::new();
        assert!(z.advance().is_err(), "nothing has reported");
        for (c, v) in [("s", 0.0), ("t", 1.0)] {
            z.feed(c, v);
        }
        z.advance().unwrap();
        assert!(z.advance().is_err(), "the wheel did not move");
        z.feed("s", -0.8);
        z.advance().unwrap();
        z.feed("s", -0.8);
        assert!(z.advance().is_err(), "still turned left on the right step");
        assert_eq!(z.step(), Step::Right);
    }
}
