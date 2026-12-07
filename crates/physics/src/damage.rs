//! Per-car HP and attrition state plus the maths that degrade a damaged car; a whole-file port of `scripts/damage_model.gd` that `car.rs` owns the way it owns the drivetrain.
//! GDScript signals become return values and counters: `register_deceleration` returns the HP lost (the caller emits the impact cue) and `gave_up_count` counts `gave_up` emissions.

use gdcompat::{clampf, fnv1a32, lerpf, Rng, Vec3};

pub const WHEEL_NAMES: [&str; 4] = ["WheelFL", "WheelFR", "WheelRL", "WheelRR"];
const MPS_TO_KMH: f64 = 3.6;

/// The `GameConfig` knobs the damage model reads, copied from their script defaults.
#[derive(Clone, Debug)]
pub struct DamageConfig {
    pub gravity: f64,
    pub impact_threshold_g: f64,
    pub impact_ref_speed_kmh: f64,
    pub impact_ref_hp_loss: f64,
    pub impact_max_loss: f64,
    pub cooling_failure_hp_fraction: f64,
    pub overheat_temp_threshold_c: f64,
    pub engine_temp_max_c: f64,
    pub engine_heat_c_per_s: f64,
    pub engine_heat_nitrous_c_per_s: f64,
    pub engine_cooling_retain_per_s: f64,
    /// The share of that cooling a standing car gets; the rest comes with airflow, all of it by `engine_cooling_ref_mps`.
    pub engine_cooling_still_share: f64,
    pub engine_cooling_ref_mps: f64,
    pub overheat_hp_drain_per_s: f64,
    pub damage_regen_hp_per_s: f64,
    pub damage_misfire_health_threshold: f64,
    pub damage_misfire_level_max: f64,
    pub damage_rev_limit_min_fraction: f64,
    pub damage_wheel_toe_gain: f64,
    pub damage_wheel_toe_max: f64,
    pub damage_damper_wear_gain: f64,
    pub damage_damper_wear_max: f64,
}

impl Default for DamageConfig {
    fn default() -> Self {
        DamageConfig {
            gravity: 9.8,
            impact_threshold_g: 4.0,
            impact_ref_speed_kmh: 30.0,
            impact_ref_hp_loss: 560.0,
            impact_max_loss: 640.0,
            cooling_failure_hp_fraction: 0.5,
            overheat_temp_threshold_c: 120.0,
            engine_temp_max_c: 140.0,
            engine_heat_c_per_s: 4.0,
            engine_heat_nitrous_c_per_s: 8.0,
            engine_cooling_retain_per_s: 0.95,
            engine_cooling_still_share: 0.4,
            engine_cooling_ref_mps: 21.0,
            overheat_hp_drain_per_s: 15.0,
            damage_regen_hp_per_s: 0.0,
            damage_misfire_health_threshold: 0.6,
            damage_misfire_level_max: 0.9,
            damage_rev_limit_min_fraction: 0.6,
            damage_wheel_toe_gain: 0.25,
            damage_wheel_toe_max: 0.48,
            damage_damper_wear_gain: 0.15,
            damage_damper_wear_max: 0.35,
        }
    }
}

/// The recorded per-tick damage state, as `DamageModel.snapshot()` writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageSnapshot {
    pub max_hp: f64,
    pub hp: f64,
    pub wheel_toe: [f64; 4],
    pub damper_wear: [f64; 4],
    pub thermal: bool,
    pub invulnerable: bool,
    pub cooling_broken: bool,
    pub engine_temp: f64,
    pub gave_up: bool,
    pub rng_state: u64,
}

#[derive(Clone, Debug)]
pub struct Damage {
    pub max_hp: f64,
    pub hp: f64,
    pub wheel_toe: [f64; 4],
    pub damper_wear: [f64; 4],
    pub thermal: bool,
    pub invulnerable: bool,
    pub cooling_broken: bool,
    pub engine_temp: f64,
    pub gave_up: bool,
    pub gave_up_count: u32,
    /// HP lost to impacts so far (what Godot's `damaged` signal carries); the game reads the difference per tick.
    pub impact_loss_total: f64,
    rng: Rng,
    // Its own stream, so damper rolls leave the wheel-bend sequence alone.
    wear_rng: Rng,
}

impl Damage {
    /// A fresh model whose RNG stream matches `RngStreams.make("damage")` under `game_seed`.
    pub fn new(game_seed: i64) -> Self {
        Damage {
            max_hp: 1000.0,
            hp: 1000.0,
            wheel_toe: [0.0; 4],
            damper_wear: [0.0; 4],
            thermal: false,
            invulnerable: false,
            cooling_broken: false,
            engine_temp: 0.0,
            gave_up: false,
            gave_up_count: 0,
            impact_loss_total: 0.0,
            rng: Rng::new(fnv1a32(&format!("{}/damage/0", game_seed)) as u64),
            wear_rng: Rng::new(fnv1a32(&format!("{}/dampers/0", game_seed)) as u64),
        }
    }

    pub fn field(&mut self, max_hp: f64, hp: f64, toe: &[f64]) {
        self.max_hp = max_hp.max(1.0);
        self.hp = clampf(hp, 0.0, self.max_hp);
        self.set_toe_from_slice(toe);
    }

    pub fn snapshot(&self) -> DamageSnapshot {
        DamageSnapshot {
            max_hp: self.max_hp,
            hp: self.hp,
            wheel_toe: self.wheel_toe,
            damper_wear: self.damper_wear,
            thermal: self.thermal,
            invulnerable: self.invulnerable,
            cooling_broken: self.cooling_broken,
            engine_temp: self.engine_temp,
            gave_up: self.gave_up,
            rng_state: self.rng.state(),
        }
    }

    pub fn restore(&mut self, s: &DamageSnapshot) {
        self.max_hp = s.max_hp;
        self.hp = s.hp;
        self.wheel_toe = s.wheel_toe;
        self.damper_wear = s.damper_wear;
        self.thermal = s.thermal;
        self.invulnerable = s.invulnerable;
        self.cooling_broken = s.cooling_broken;
        self.engine_temp = s.engine_temp;
        self.gave_up = s.gave_up;
        self.rng.set_state(s.rng_state);
    }

    /// Loads toe in `WHEEL_NAMES` order; a short slice leaves the remaining wheels straight.
    pub fn set_toe_from_slice(&mut self, toe: &[f64]) {
        self.wheel_toe = [0.0; 4];
        for (i, t) in toe.iter().take(4).enumerate() {
            self.wheel_toe[i] = *t;
        }
    }

    pub fn reset_wheel_toe(&mut self) {
        self.wheel_toe = [0.0; 4];
    }

    /// Bends each wheel by a random amount and direction, scaled by the hit's share of max HP and clamped to the toe limit.
    pub fn nudge_wheels(&mut self, hp_loss: f64, cfg: &DamageConfig) {
        if hp_loss <= 0.0 || self.max_hp <= 0.0 {
            return;
        }
        let strength = clampf(hp_loss / self.max_hp, 0.0, 1.0);
        let base = strength * cfg.damage_wheel_toe_gain;
        for t in self.wheel_toe.iter_mut() {
            let dir = if self.rng.randf() < 0.5 { 1.0 } else { -1.0 };
            let delta = dir * base * self.rng.randf_range(0.5, 1.0) as f64;
            *t = clampf(*t + delta, -cfg.damage_wheel_toe_max, cfg.damage_wheel_toe_max);
        }
    }

    /// Weakens each damper by a small random amount, scaled like the wheel bend.
    pub fn wear_dampers(&mut self, hp_loss: f64, cfg: &DamageConfig) {
        if hp_loss <= 0.0 || self.max_hp <= 0.0 {
            return;
        }
        let base = clampf(hp_loss / self.max_hp, 0.0, 1.0) * cfg.damage_damper_wear_gain;
        for w in self.damper_wear.iter_mut() {
            *w = (*w + base * self.wear_rng.randf_range(0.25, 1.0) as f64).min(cfg.damage_damper_wear_max);
        }
    }

    /// 0 at full HP, 1 at 0 HP.
    pub fn damage_fraction(&self) -> f64 {
        if self.max_hp <= 0.0 {
            return 0.0;
        }
        clampf(1.0 - self.hp / self.max_hp, 0.0, 1.0)
    }

    /// How far past the "damage starts costing power" point the car is, in [0, 1]; the one ramp behind misfire and the rev cap.
    pub fn damage_ramp(&self, cfg: &DamageConfig) -> f64 {
        self.health_ramp(cfg).max(self.overheat_ramp(cfg))
    }

    pub fn overheat_ramp(&self, cfg: &DamageConfig) -> f64 {
        if !self.thermal {
            return 0.0;
        }
        let span = (cfg.engine_temp_max_c - cfg.overheat_temp_threshold_c).max(0.001);
        clampf((self.engine_temp - cfg.overheat_temp_threshold_c) / span, 0.0, 1.0)
    }

    fn health_ramp(&self, cfg: &DamageConfig) -> f64 {
        if self.max_hp <= 0.0 {
            return 0.0;
        }
        let threshold = cfg.damage_misfire_health_threshold;
        if threshold <= 0.0 {
            return if self.hp <= 0.0 { 1.0 } else { 0.0 };
        }
        let health = self.hp / self.max_hp;
        clampf((threshold - health) / threshold, 0.0, 1.0)
    }

    /// The damage ramp scaled by the misfire cap, so even a 0 HP engine still makes progress.
    pub fn misfire_level(&self, cfg: &DamageConfig) -> f64 {
        self.damage_ramp(cfg) * clampf(cfg.damage_misfire_level_max, 0.0, 1.0)
    }

    /// Fraction of redline still usable: 1 while healthy, falling with the ramp to a positive floor.
    pub fn rev_limit_fraction(&self, cfg: &DamageConfig) -> f64 {
        let floor_frac = clampf(cfg.damage_rev_limit_min_fraction, 0.05, 1.0);
        lerpf(1.0, floor_frac, self.damage_ramp(cfg))
    }

    /// HP a shed velocity (m/s) costs: a square law reaching `impact_ref_hp_loss` at `impact_ref_speed_kmh`.
    pub fn hp_loss_for_speed(speed_mps: f64, cfg: &DamageConfig) -> f64 {
        let v = speed_mps * MPS_TO_KMH;
        let r = cfg.impact_ref_speed_kmh;
        cfg.impact_ref_hp_loss * v * v / (r * r).max(1e-6)
    }

    /// The unified entry point: HP lost for the velocity shed in one tick, free below the braking-proof g threshold and capped per hit. Returns the HP lost.
    pub fn register_deceleration(&mut self, dv_mps: f64, dt: f64, _contact_point: Vec3, cfg: &DamageConfig) -> f64 {
        if dt <= 0.0 || self.invulnerable {
            return 0.0;
        }
        let floor_mps = cfg.impact_threshold_g * cfg.gravity * dt;
        if dv_mps <= floor_mps {
            return 0.0;
        }
        let loss = Self::hp_loss_for_speed(dv_mps, cfg);
        if loss <= 0.0 {
            return 0.0;
        }
        let loss = loss.min(cfg.impact_max_loss);
        self.nudge_wheels(loss, cfg);
        self.wear_dampers(loss, cfg);
        self.apply_loss(loss);
        self.impact_loss_total += loss;
        loss
    }

    /// Drains HP down to 0; with `thermal` on, reaching 0 counts one `gave_up` until a repair or a heal re-arms it.
    pub fn apply_loss(&mut self, amount: f64) {
        if self.invulnerable {
            return;
        }
        if self.hp > 0.0 {
            self.gave_up = false;
        }
        self.hp = if self.hp > 0.0 { (self.hp - amount).max(0.0) } else { self.hp };
        if self.thermal && self.hp <= 0.0 && !self.gave_up {
            self.gave_up = true;
            self.gave_up_count += 1;
        }
    }

    /// One tick of the thermal chain; `rpm_frac` is rpm over redline and `speed_mps` the air through the radiator. Returns the HP the overheat drained.
    pub fn thermal_step(&mut self, dt: f64, rpm_frac: f64, speed_mps: f64, cfg: &DamageConfig) -> f64 {
        if !self.thermal || dt <= 0.0 {
            return 0.0;
        }
        if !self.cooling_broken && self.max_hp > 0.0 && self.hp <= self.max_hp * cfg.cooling_failure_hp_fraction {
            self.cooling_broken = true;
        }
        self.engine_temp += cfg.engine_heat_c_per_s * rpm_frac.max(0.0) * dt;
        if !self.cooling_broken {
            let air = cfg.engine_cooling_still_share + (1.0 - cfg.engine_cooling_still_share) * speed_mps / cfg.engine_cooling_ref_mps.max(0.001);
            self.engine_temp *= cfg.engine_cooling_retain_per_s.powf(dt * air);
        }
        self.engine_temp = self.engine_temp.min(cfg.engine_temp_max_c);
        if self.engine_temp <= cfg.overheat_temp_threshold_c {
            return 0.0;
        }
        let before = self.hp;
        self.apply_loss(cfg.overheat_hp_drain_per_s * dt);
        before - self.hp
    }

    pub fn temp_fraction(&self, cfg: &DamageConfig) -> f64 {
        clampf(self.engine_temp / cfg.overheat_temp_threshold_c.max(0.001), 0.0, 1.0)
    }

    pub fn is_overheating(&self, cfg: &DamageConfig) -> bool {
        self.thermal && self.engine_temp > cfg.overheat_temp_threshold_c
    }

    /// The rest-stop repair: full HP, cooling fixed, wheels straight, `gave_up` re-armed.
    pub fn repair(&mut self) {
        self.hp = self.max_hp;
        self.cooling_broken = false;
        self.gave_up = false;
        self.reset_wheel_toe();
        self.damper_wear = [0.0; 4];
    }

    /// Gives back HP, shrinking wheel toe by the same share of the remaining damage. Returns the HP regained.
    pub fn heal(&mut self, amount: f64) -> f64 {
        let before = self.hp;
        let missing_before = self.max_hp - self.hp;
        self.hp = self.max_hp.min(self.hp + amount);
        if missing_before > 0.0 {
            let keep = (self.max_hp - self.hp) / missing_before;
            for t in self.wheel_toe.iter_mut().chain(self.damper_wear.iter_mut()) {
                *t *= keep;
            }
        }
        self.hp - before
    }

    /// The self-heal tick. Returns the HP regained.
    pub fn regen(&mut self, dt: f64, cfg: &DamageConfig) -> f64 {
        if dt <= 0.0 || cfg.damage_regen_hp_per_s <= 0.0 || self.gave_up {
            return 0.0;
        }
        self.heal(cfg.damage_regen_hp_per_s * dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 60.0;

    fn model() -> Damage {
        let mut d = Damage::new(1);
        d.field(1000.0, 1000.0, &[]);
        d
    }

    fn mps(kmh: f64) -> f64 {
        kmh / MPS_TO_KMH
    }

    fn dv_at_g(g: f64, cfg: &DamageConfig) -> f64 {
        g * cfg.gravity * DT
    }

    fn thermal_cfg() -> DamageConfig {
        DamageConfig {
            cooling_failure_hp_fraction: 0.5,
            overheat_temp_threshold_c: 120.0,
            engine_temp_max_c: 140.0,
            engine_heat_c_per_s: 2.0,
            engine_heat_nitrous_c_per_s: 8.0,
            engine_cooling_retain_per_s: 0.98,
            engine_cooling_still_share: 1.0,
            engine_cooling_ref_mps: 20.0,
            overheat_hp_drain_per_s: 50.0,
            ..Default::default()
        }
    }

    fn thermal_model() -> Damage {
        let mut d = model();
        d.thermal = true;
        d.repair();
        d
    }

    fn damage_cfg(threshold: f64, misfire_max: f64, rev_floor: f64) -> DamageConfig {
        DamageConfig {
            damage_misfire_health_threshold: threshold,
            damage_misfire_level_max: misfire_max,
            damage_rev_limit_min_fraction: rev_floor,
            ..Default::default()
        }
    }

    #[test]
    fn hp_loss_is_zero_at_rest_and_follows_a_square_law() {
        let cfg = DamageConfig::default();
        assert_eq!(Damage::hp_loss_for_speed(0.0, &cfg), 0.0);
        let at_ref = Damage::hp_loss_for_speed(mps(cfg.impact_ref_speed_kmh), &cfg);
        assert!((at_ref - cfg.impact_ref_hp_loss).abs() < 1e-3);
        let half = Damage::hp_loss_for_speed(mps(cfg.impact_ref_speed_kmh * 0.5), &cfg);
        assert!(half < at_ref * 0.4);
    }

    #[test]
    fn below_the_threshold_g_costs_nothing() {
        let cfg = DamageConfig::default();
        let mut d = model();
        assert_eq!(d.register_deceleration(dv_at_g(1.0, &cfg), DT, Vec3::ZERO, &cfg), 0.0);
        assert_eq!(d.hp, 1000.0);
    }

    #[test]
    fn a_hard_deceleration_costs_hp_and_matches_the_capped_square_law() {
        let cfg = DamageConfig::default();
        let mut d = model();
        let dv = mps(cfg.impact_ref_speed_kmh);
        let expected = Damage::hp_loss_for_speed(dv, &cfg).min(cfg.impact_max_loss);
        let loss = d.register_deceleration(dv, DT, Vec3::ZERO, &cfg);
        assert!((loss - expected).abs() < 1e-3);
        assert!((d.hp - (1000.0 - expected)).abs() < 1e-3);
    }

    #[test]
    fn a_single_spike_is_capped_and_cannot_empty_the_pool() {
        let cfg = DamageConfig::default();
        let mut d = model();
        let loss = d.register_deceleration(1.0e6, DT, Vec3::ZERO, &cfg);
        assert!((loss - cfg.impact_max_loss).abs() < 1e-3);
        assert!(d.hp > 0.0);
    }

    #[test]
    fn a_stopped_car_takes_no_further_damage() {
        let cfg = DamageConfig::default();
        let mut d = model();
        d.register_deceleration(1.0e6, DT, Vec3::ZERO, &cfg);
        let after_one = d.hp;
        for _ in 0..200 {
            d.register_deceleration(0.0, DT, Vec3::ZERO, &cfg);
        }
        assert_eq!(d.hp, after_one);
    }

    #[test]
    fn repeated_spikes_bottom_out_at_zero() {
        let cfg = DamageConfig::default();
        let mut d = model();
        let mut hits = 0;
        while d.hp > 0.0 && hits < 20 {
            d.register_deceleration(1.0e6, DT, Vec3::ZERO, &cfg);
            hits += 1;
        }
        assert!(hits < 20);
        d.register_deceleration(1.0e6, DT, Vec3::ZERO, &cfg);
        assert_eq!(d.hp, 0.0);
    }

    #[test]
    fn a_soft_graze_costs_a_little_but_less_than_a_crash() {
        let cfg = DamageConfig::default();
        let mut d = model();
        let loss = d.register_deceleration(0.9, DT, Vec3::ZERO, &cfg);
        assert!(loss > 0.0 && loss < cfg.impact_ref_hp_loss * 0.25);
    }

    #[test]
    fn an_invulnerable_car_takes_no_damage_and_keeps_its_steering() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        d.invulnerable = true;
        let toe = d.wheel_toe;
        d.register_deceleration(1.0e6, DT, Vec3::ZERO, &cfg);
        for _ in 0..6000 {
            d.thermal_step(DT, 1.0, 0.0, &cfg);
        }
        assert_eq!(d.hp, 1000.0);
        assert_eq!(d.wheel_toe, toe);
    }

    #[test]
    fn damage_fraction_tracks_hp() {
        let mut d = model();
        assert_eq!(d.damage_fraction(), 0.0);
        d.hp = 500.0;
        assert!((d.damage_fraction() - 0.5).abs() < 1e-9);
        d.hp = 0.0;
        assert_eq!(d.damage_fraction(), 1.0);
    }

    #[test]
    fn the_ramp_is_zero_above_the_threshold_and_one_at_zero_hp() {
        let cfg = damage_cfg(0.5, 0.8, 0.6);
        let mut d = model();
        assert_eq!(d.damage_ramp(&cfg), 0.0);
        d.hp = 600.0;
        assert_eq!(d.damage_ramp(&cfg), 0.0);
        d.hp = 250.0;
        assert!((d.damage_ramp(&cfg) - 0.5).abs() < 1e-9);
        d.hp = 0.0;
        assert!((d.damage_ramp(&cfg) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn misfire_follows_the_ramp_to_the_configured_cap_for_any_cap() {
        let mut d = model();
        d.hp = 0.0;
        for cap in [0.25, 0.5, 0.9] {
            let cfg = damage_cfg(0.5, cap, 0.6);
            assert!((d.misfire_level(&cfg) - cap).abs() < 1e-9);
            assert!(d.misfire_level(&cfg) < 1.0);
        }
        let cfg = damage_cfg(0.5, 0.8, 0.6);
        d.hp = 250.0;
        assert!((d.misfire_level(&cfg) - d.damage_ramp(&cfg) * 0.8).abs() < 1e-9);
    }

    #[test]
    fn the_rev_cap_falls_monotonically_to_a_positive_floor() {
        let cfg = damage_cfg(0.5, 0.8, 0.6);
        let mut d = model();
        assert_eq!(d.rev_limit_fraction(&cfg), 1.0);
        let mut prev = 1.0;
        for hp in [500.0, 400.0, 300.0, 200.0, 100.0, 0.0] {
            d.hp = hp;
            let f = d.rev_limit_fraction(&cfg);
            assert!(f <= prev + 1e-9);
            prev = f;
        }
        assert!((prev - 0.6).abs() < 1e-9);
        for floor in [0.2, 0.5, 0.9] {
            let cfg = damage_cfg(0.5, 0.8, floor);
            assert!((d.rev_limit_fraction(&cfg) - floor).abs() < 1e-9);
        }
    }

    #[test]
    fn toe_loads_in_order_and_a_short_slice_fields_straight() {
        let mut d = Damage::new(1);
        d.field(1000.0, 1000.0, &[0.01, -0.02, 0.03, -0.04]);
        assert_eq!(d.wheel_toe, [0.01, -0.02, 0.03, -0.04]);
        d.field(1000.0, 1000.0, &[]);
        assert_eq!(d.wheel_toe, [0.0; 4]);
        d.field(1000.0, 1000.0, &[0.1]);
        assert_eq!(d.wheel_toe, [0.1, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn nudging_bends_within_the_clamp_and_zero_strength_is_a_no_op() {
        let cfg = DamageConfig::default();
        let mut d = model();
        d.nudge_wheels(0.0, &cfg);
        assert_eq!(d.wheel_toe, [0.0; 4]);
        d.nudge_wheels(cfg.impact_max_loss, &cfg);
        assert!(d.wheel_toe.iter().any(|t| t.abs() > 1e-9));
        for _ in 0..50 {
            d.nudge_wheels(cfg.impact_max_loss, &cfg);
        }
        assert!(d.wheel_toe.iter().all(|t| t.abs() <= cfg.damage_wheel_toe_max + 1e-9));
    }

    #[test]
    fn healing_straightens_the_wheels_as_the_health_climbs() {
        let mut d = Damage::new(1);
        d.hp = 500.0;
        d.wheel_toe = [0.2; 4];
        d.wear_dampers(500.0, &DamageConfig::default());
        let worn = d.damper_wear;
        assert!(worn.iter().all(|w| *w > 0.0));
        d.heal(250.0);
        assert_eq!(d.wheel_toe, [0.1; 4]);
        assert_eq!(d.damper_wear, worn.map(|w| w * 0.5));
        d.heal(1000.0);
        assert_eq!((d.hp, d.wheel_toe), (1000.0, [0.0; 4]));
    }

    #[test]
    fn a_deceleration_bends_wheels_and_a_repair_straightens_them() {
        let cfg = DamageConfig::default();
        let mut d = model();
        assert!(d.register_deceleration(30.0, DT, Vec3::ZERO, &cfg) > 0.0);
        assert!(d.wheel_toe.iter().any(|t| t.abs() > 1e-9));
        d.repair();
        assert_eq!(d.wheel_toe, [0.0; 4]);
        assert_eq!(d.hp, d.max_hp);
    }

    #[test]
    fn the_same_seed_bends_the_wheels_the_same_way() {
        let cfg = DamageConfig::default();
        let (mut a, mut b) = (model(), model());
        a.nudge_wheels(300.0, &cfg);
        b.nudge_wheels(300.0, &cfg);
        assert_eq!(a.wheel_toe, b.wheel_toe);
    }

    #[test]
    fn snapshot_restore_round_trips_including_the_rng() {
        let cfg = DamageConfig::default();
        let mut a = model();
        a.nudge_wheels(300.0, &cfg);
        let snap = a.snapshot();
        let mut b = Damage::new(99);
        b.restore(&snap);
        a.nudge_wheels(300.0, &cfg);
        b.nudge_wheels(300.0, &cfg);
        assert_eq!(a.snapshot(), b.snapshot());
    }

    #[test]
    fn apply_loss_floors_at_zero_without_giving_up_when_thermal_is_off() {
        let mut d = Damage::new(1);
        d.field(800.0, 30.0, &[]);
        d.apply_loss(100.0);
        d.apply_loss(500.0);
        assert_eq!(d.hp, 0.0);
        assert_eq!(d.gave_up_count, 0);
    }

    #[test]
    fn a_zero_hp_car_is_maximally_weakened_but_drivable() {
        let cfg = DamageConfig::default();
        let mut d = Damage::new(1);
        d.field(800.0, 800.0, &[]);
        assert!(d.register_deceleration(100000.0, DT, Vec3::ZERO, &cfg) > 0.0);
        d.apply_loss(100000.0);
        assert_eq!(d.hp, 0.0);
        assert_eq!(d.damage_fraction(), 1.0);
        assert_eq!(d.damage_ramp(&cfg), 1.0);
        assert!((d.misfire_level(&cfg) - clampf(cfg.damage_misfire_level_max, 0.0, 1.0)).abs() < 1e-9);
        assert!(d.rev_limit_fraction(&cfg) > 0.0);
    }

    #[test]
    fn regen_adds_rate_times_dt_and_never_exceeds_max() {
        let mut cfg = DamageConfig::default();
        let mut d = Damage::new(1);
        d.field(1000.0, 400.0, &[]);
        cfg.damage_regen_hp_per_s = 0.0;
        assert_eq!(d.regen(1.0, &cfg), 0.0);
        cfg.damage_regen_hp_per_s = 10.0;
        assert!((d.regen(0.5, &cfg) - 5.0).abs() < 1e-9);
        assert!((d.hp - 405.0).abs() < 1e-9);
        cfg.damage_regen_hp_per_s = 10000.0;
        d.field(1000.0, 990.0, &[]);
        assert!((d.regen(1.0, &cfg) - 10.0).abs() < 1e-9);
        assert_eq!(d.hp, 1000.0);
        assert_eq!(d.regen(1.0, &cfg), 0.0);
    }

    #[test]
    fn regen_eases_toe_in_step_with_hp() {
        let cfg = DamageConfig { damage_regen_hp_per_s: 10.0, ..Default::default() };
        let mut d = Damage::new(1);
        d.field(1000.0, 980.0, &[0.2, -0.1, 0.05, -0.3]);
        d.regen(1.0, &cfg);
        for (t, w) in d.wheel_toe.iter().zip([0.1, -0.05, 0.025, -0.15]) {
            assert!((t - w).abs() < 1e-9);
        }
        d.regen(1.0, &cfg);
        assert_eq!(d.hp, 1000.0);
        assert_eq!(d.wheel_toe, [0.0; 4]);
    }

    #[test]
    fn regen_at_a_zero_rate_leaves_wheels_bent_and_a_given_up_car_does_not_mend() {
        let mut cfg = DamageConfig::default();
        let mut d = thermal_model();
        d.field(1000.0, 400.0, &[0.2, -0.1, 0.05, -0.3]);
        d.regen(1.0, &cfg);
        assert_eq!(d.wheel_toe, [0.2, -0.1, 0.05, -0.3]);
        cfg.damage_regen_hp_per_s = 5.0;
        d.apply_loss(d.max_hp);
        d.regen(1.0, &cfg);
        assert_eq!(d.hp, 0.0);
    }

    #[test]
    fn cooling_breaks_at_the_failure_fraction_and_stays_broken() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        d.hp = 501.0;
        d.thermal_step(0.1, 1.0, 0.0, &cfg);
        assert!(!d.cooling_broken);
        d.hp = 500.0;
        d.thermal_step(0.1, 0.0, 0.0, &cfg);
        assert!(d.cooling_broken);
        d.hp = 900.0;
        d.thermal_step(0.1, 0.0, 0.0, &cfg);
        assert!(d.cooling_broken);
    }

    #[test]
    fn the_engine_heats_faster_at_higher_revs() {
        let cfg = thermal_cfg();
        let (mut low, mut high) = (thermal_model(), thermal_model());
        low.cooling_broken = true;
        high.cooling_broken = true;
        low.thermal_step(1.0, 0.2, 0.0, &cfg);
        high.thermal_step(1.0, 1.0, 0.0, &cfg);
        assert!(low.engine_temp > 0.0 && high.engine_temp > low.engine_temp);
    }

    #[test]
    fn working_cooling_sheds_more_from_a_hotter_engine_and_settles() {
        let cfg = thermal_cfg();
        let (mut cool, mut hot) = (thermal_model(), thermal_model());
        cool.engine_temp = 50.0;
        hot.engine_temp = 100.0;
        cool.thermal_step(1.0, 0.0, 0.0, &cfg);
        hot.thermal_step(1.0, 0.0, 0.0, &cfg);
        assert!(100.0 - hot.engine_temp > 50.0 - cool.engine_temp);
        let mut d = thermal_model();
        for _ in 0..6000 {
            d.thermal_step(0.1, 0.5, 0.0, &cfg);
        }
        let settled = cfg.engine_heat_c_per_s * 0.5 / -cfg.engine_cooling_retain_per_s.ln();
        assert!((d.engine_temp - settled).abs() < settled * 0.05);
    }

    #[test]
    fn broken_cooling_skips_only_the_cooling() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        d.cooling_broken = true;
        d.engine_temp = 100.0;
        d.thermal_step(1.0, 0.0, 0.0, &cfg);
        assert_eq!(d.engine_temp, 100.0);
        d.thermal_step(1.0, 0.5, 0.0, &cfg);
        assert!((d.engine_temp - (100.0 + cfg.engine_heat_c_per_s * 0.5)).abs() < 1e-3);
    }

    #[test]
    fn the_gauge_reads_temperature_over_the_threshold() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        d.engine_temp = cfg.overheat_temp_threshold_c * 0.5;
        assert!((d.temp_fraction(&cfg) - 0.5).abs() < 1e-3);
        d.engine_temp = cfg.engine_temp_max_c;
        assert_eq!(d.temp_fraction(&cfg), 1.0);
    }

    #[test]
    fn only_an_overheating_engine_drains_hp_and_it_misfires() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        d.cooling_broken = true;
        d.hp = 400.0;
        d.engine_temp = cfg.overheat_temp_threshold_c - 5.0;
        assert_eq!(d.thermal_step(0.01, 0.0, 0.0, &cfg), 0.0);
        d.engine_temp = cfg.overheat_temp_threshold_c + 1.0;
        assert!(d.thermal_step(0.1, 0.0, 0.0, &cfg) > 0.0);
        assert!(d.hp < 400.0);
        assert!(d.is_overheating(&cfg));
        assert!(d.misfire_level(&cfg) > 0.0);
    }

    #[test]
    fn reaching_zero_gives_up_once_and_a_repair_rearms() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        d.apply_loss(2000.0);
        d.apply_loss(10.0);
        assert_eq!(d.gave_up_count, 1);
        d.cooling_broken = true;
        d.engine_temp = 135.0;
        d.wheel_toe[0] = 0.05;
        d.repair();
        assert_eq!(d.hp, d.max_hp);
        assert!(!d.cooling_broken);
        assert_eq!(d.engine_temp, 135.0);
        assert_eq!(d.wheel_toe[0], 0.0);
        d.apply_loss(2000.0);
        assert_eq!(d.gave_up_count, 2);
        let _ = cfg;
    }

    #[test]
    fn with_the_chain_off_damage_never_gives_up() {
        let cfg = thermal_cfg();
        let mut d = model();
        d.apply_loss(5000.0);
        assert_eq!(d.gave_up_count, 0);
        d.cooling_broken = true;
        assert_eq!(d.thermal_step(1.0, 1.0, 0.0, &cfg), 0.0);
    }

    #[test]
    fn a_car_healed_part_way_after_giving_up_can_give_up_again() {
        let mut d = thermal_model();
        d.apply_loss(d.max_hp);
        d.hp = 1.0;
        d.apply_loss(d.max_hp);
        assert_eq!(d.gave_up_count, 2);
    }

    #[test]
    fn a_moving_car_cools_faster_than_a_standing_one() {
        let cfg = DamageConfig { engine_cooling_still_share: 0.5, ..thermal_cfg() };
        let (mut still, mut moving) = (thermal_model(), thermal_model());
        (still.engine_temp, moving.engine_temp) = (100.0, 100.0);
        still.thermal_step(1.0, 0.0, 0.0, &cfg);
        moving.thermal_step(1.0, 0.0, cfg.engine_cooling_ref_mps, &cfg);
        assert!(moving.engine_temp < still.engine_temp && still.engine_temp < 100.0);
    }
}
