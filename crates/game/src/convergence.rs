//! Convergent upgrades: a performance card closes a share of the gap between the car and its class's ceiling, so a slow car gains
//! more from each card than a fast one and every car of a class ends a run close to the others (never level: the faster car keeps
//! a small edge, because a share of a gap never closes it). See `features/rally-runs.md`, "Upgrades close the gap".

use config::{Catalogue, Config, Value as C};

/// What a performance card works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Sustained power-to-weight, through engine boost (turbo, supercharger).
    Power,
    /// Power-to-weight for as long as the button is held (nitrous): sized like Power, but not counted as the car's own.
    Burst,
    /// Power-to-weight, by taking weight off.
    Mass,
    /// Tyre grip.
    Grip,
    /// Brake torque per kilogram.
    Brake,
}

impl Axis {
    pub fn parse(s: &str) -> Option<Axis> {
        Some(match s {
            "power" => Axis::Power,
            "burst" => Axis::Burst,
            "mass" => Axis::Mass,
            "grip" => Axis::Grip,
            "brake" => Axis::Brake,
            _ => return None,
        })
    }
}

/// A car's figures on the three axes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Figures {
    pub w_per_kg: f64,
    pub grip: f64,
    pub brake_per_kg: f64,
}

const RPM_TO_RAD_S: f64 = std::f64::consts::TAU / 60.0;

/// Stock figures of catalogue car `index` as fielded from `authored` (its engine's own boost counted).
pub fn stock(cat: &Catalogue, authored: &Config, index: usize) -> Figures {
    let mut cfg = authored.clone();
    cat.apply_car(&mut cfg, authored, index);
    fielded(&cfg)
}

/// The class of catalogue car `spec` (1 when it gives none).
pub fn class_of(spec: &C) -> i64 {
    spec.get("class").and_then(C::as_i64).unwrap_or(1)
}

/// Class `class`'s ceiling: its best car on each axis, times `over`.
pub fn ceiling(cat: &Catalogue, authored: &Config, class: i64, over: f64) -> Figures {
    let mut best = Figures::default();
    for (i, _) in cat.cars.iter().enumerate().filter(|(_, s)| class_of(s) == class) {
        let f = stock(cat, authored, i);
        best.w_per_kg = best.w_per_kg.max(f.w_per_kg);
        best.grip = best.grip.max(f.grip);
        best.brake_per_kg = best.brake_per_kg.max(f.brake_per_kg);
    }
    Figures { w_per_kg: best.w_per_kg * over, grip: best.grip * over, brake_per_kg: best.brake_per_kg * over }
}

/// `now` moved `share` of the way to `ceil` (never back, if it is already past).
pub fn closed(now: f64, ceil: f64, share: f64) -> f64 {
    now + (ceil - now).max(0.0) * share.clamp(0.0, 1.0)
}

/// The share `n` closings of `share` each add up to.
pub fn repeated(share: f64, n: u32) -> f64 {
    1.0 - (1.0 - share.clamp(0.0, 1.0)).powi(n as i32)
}

/// The car's peak power in watts as fielded, with full boost: the most torque × engine speed on the engine's torque curve.
pub fn power_w(cfg: &Config) -> f64 {
    let on = |k: &str| matches!(cfg.get(k), Some(C::Bool(true)));
    let turbo = if on("turbo_enabled") { 1.0 + cfg.f64("turbo_boost_gain") } else { 1.0 };
    let sc = if on("supercharger_enabled") { 1.0 + cfg.f64("supercharger_boost_gain") } else { 1.0 };
    let share = engine_sim::engine::peak_power_share(cfg.f64("peak_torque_rpm"), cfg.f64("redline_rpm"));
    cfg.f64("peak_torque") * cfg.f64("redline_rpm") * RPM_TO_RAD_S * share * turbo * sc
}

/// The fielded car's figures.
pub fn fielded(cfg: &Config) -> Figures {
    let mass = cfg.f64("mass").max(1.0);
    Figures { w_per_kg: power_w(cfg) / mass, grip: grip(cfg), brake_per_kg: cfg.f64("brake_torque") / mass }
}

fn grip(cfg: &Config) -> f64 {
    (cfg.f64("wheel_friction_slip_front") + cfg.f64("wheel_friction_slip_rear")) * 0.5
}

fn put(cfg: &mut Config, f: &str, x: f64) {
    let _ = cfg.set_num(f, x);
}

fn scale_grip(cfg: &mut Config, to: f64) {
    let now = grip(cfg);
    if now > 0.0 {
        for f in ["wheel_friction_slip_front", "wheel_friction_slip_rear"] {
            put(cfg, f, cfg.f64(f) * to / now);
        }
    }
}

/// The car develops on its own: every axis closes `share` of its gap, `stages` times (engine, tyres, brakes; no part fitted).
pub fn develop(cfg: &mut Config, ceil: &Figures, share: f64, stages: u32) {
    if stages == 0 {
        return;
    }
    let s = repeated(share, stages);
    let f = fielded(cfg);
    if f.w_per_kg > 0.0 {
        put(cfg, "peak_torque", cfg.f64("peak_torque") * closed(f.w_per_kg, ceil.w_per_kg, s) / f.w_per_kg);
    }
    scale_grip(cfg, closed(f.grip, ceil.grip, s));
    put(cfg, "brake_torque", closed(f.brake_per_kg, ceil.brake_per_kg, s) * cfg.f64("mass").max(1.0));
}

/// Card on `axis` closes `share` of the car's gap on it. `gain_key` is the boost the card sizes (Power and Burst: its
/// `*_boost_gain`, holding whatever the engine came with, which the card adds to); `min_mass` is the least a Lightweight card may leave.
pub fn apply_card(cfg: &mut Config, axis: Axis, gain_key: &str, ceil: &Figures, share: f64, min_mass: f64) {
    let f = fielded(cfg);
    let mass = cfg.f64("mass").max(1.0);
    let gain = if f.w_per_kg > 0.0 { closed(f.w_per_kg, ceil.w_per_kg, share) / f.w_per_kg - 1.0 } else { 0.0 };
    match axis {
        // Boost factors multiply, so the card's own factor grows by the step the car needs.
        Axis::Power => put(cfg, gain_key, (1.0 + cfg.f64(gain_key)) * (1.0 + gain) - 1.0),
        // Nitrous is on only while held, so it isn't in the car's figure: its gain is the step itself, on top of any it came with.
        Axis::Burst => put(cfg, gain_key, cfg.f64(gain_key) + gain),
        Axis::Mass => {
            let power = power_w(cfg);
            let target = closed(f.w_per_kg, ceil.w_per_kg, share);
            if target > 0.0 {
                put(cfg, "mass", (power / target).clamp(min_mass, mass));
            }
        }
        Axis::Grip => scale_grip(cfg, closed(f.grip, ceil.grip, share)),
        Axis::Brake => put(cfg, "brake_torque", closed(f.brake_per_kg, ceil.brake_per_kg, share) * mass),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_of_the_gap_moves_a_far_car_further_and_never_past_the_ceiling() {
        let (slow, fast, ceil, s) = (50.0, 100.0, 130.0, 0.35);
        assert!(closed(slow, ceil, s) - slow > closed(fast, ceil, s) - fast);
        let (mut a, mut b) = (slow, fast);
        for _ in 0..50 {
            (a, b) = (closed(a, ceil, s), closed(b, ceil, s));
            assert!(a <= ceil && b <= ceil);
            assert!(b > a, "the faster car stays ahead");
        }
        assert_eq!(closed(150.0, ceil, s), 150.0, "a car past the ceiling isn't pulled back");
    }

    #[test]
    fn repeated_closings_add_up_like_one_after_another() {
        let (now, ceil, s) = (40.0, 90.0, 0.2);
        let one_by_one = (0..4).fold(now, |x, _| closed(x, ceil, s));
        assert!((one_by_one - closed(now, ceil, repeated(s, 4))).abs() < 1e-9);
    }

    /// A synthetic car: `w_per_kg` from a 1000 kg body, and the grip and brake figures given.
    fn car(w_per_kg: f64, grip: f64, brake_per_kg: f64) -> Config {
        let mut c = Config::defaults();
        for (k, v) in [("mass", 1000.0), ("redline_rpm", 6000.0), ("peak_torque", w_per_kg * 1000.0 / (6000.0 * RPM_TO_RAD_S)), ("wheel_friction_slip_front", grip), ("wheel_friction_slip_rear", grip), ("brake_torque", brake_per_kg * 1000.0), ("turbo_boost_gain", 0.0), ("supercharger_boost_gain", 0.0)] {
            c.set_num(k, v).unwrap();
        }
        c
    }

    #[test]
    fn two_cars_given_the_same_cards_end_closer_with_the_faster_still_ahead() {
        let ceil = Figures { w_per_kg: 150.0, grip: 1.2, brake_per_kg: 3.0 };
        let (mut slow, mut fast) = (car(50.0, 0.8, 1.0), car(110.0, 1.0, 2.0));
        let gap = |a: &Config, b: &Config| {
            let (a, b) = (fielded(a), fielded(b));
            [b.w_per_kg - a.w_per_kg, b.grip - a.grip, b.brake_per_kg - a.brake_per_kg]
        };
        let before = gap(&slow, &fast);
        let _ = slow.set("turbo_enabled", C::Bool(true));
        let _ = fast.set("turbo_enabled", C::Bool(true));
        for c in [&mut slow, &mut fast] {
            apply_card(c, Axis::Power, "turbo_boost_gain", &ceil, 0.3, 0.0);
            apply_card(c, Axis::Mass, "", &ceil, 0.3, 700.0);
            apply_card(c, Axis::Grip, "", &ceil, 0.3, 0.0);
            apply_card(c, Axis::Brake, "", &ceil, 0.3, 0.0);
        }
        let after = gap(&slow, &fast);
        for i in 0..3 {
            assert!(after[i] < before[i], "axis {i}: {before:?} -> {after:?}");
            assert!(after[i] > 0.0, "axis {i}: the faster car stays ahead");
        }
        assert!(slow.f64("mass") >= 700.0, "Lightweight leaves at least the floor");
    }

    #[test]
    fn development_moves_every_axis_towards_the_ceiling_with_no_card() {
        let ceil = Figures { w_per_kg: 150.0, grip: 1.2, brake_per_kg: 3.0 };
        let mut c = car(60.0, 0.9, 1.5);
        let was = fielded(&c);
        develop(&mut c, &ceil, 0.1, 3);
        let now = fielded(&c);
        assert!(now.w_per_kg > was.w_per_kg && now.w_per_kg < ceil.w_per_kg);
        assert!(now.grip > was.grip && now.grip < ceil.grip);
        assert!(now.brake_per_kg > was.brake_per_kg && now.brake_per_kg < ceil.brake_per_kg);
    }

    #[test]
    fn a_burst_card_sizes_nitrous_without_raising_the_sustained_figure() {
        let ceil = Figures { w_per_kg: 150.0, grip: 1.2, brake_per_kg: 3.0 };
        let mut c = car(60.0, 0.9, 1.5);
        let was = fielded(&c).w_per_kg;
        apply_card(&mut c, Axis::Burst, "nitrous_boost_gain", &ceil, 0.3, 0.0);
        assert!(c.f64("nitrous_boost_gain") > 0.0);
        assert_eq!(fielded(&c).w_per_kg, was);
    }
}
