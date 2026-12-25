//! Per-car HP and attrition state plus the maths that degrade a damaged car; `car.rs` owns it the way it owns the drivetrain.

use crate::dents::{Dents, Hit, Hub, Mount};
use gdcompat::{clampf, fnv1a32, lerpf, Rng, Vec3};

pub const WHEEL_NAMES: [&str; 4] = ["WheelFL", "WheelFR", "WheelRL", "WheelRR"];
const MPS_TO_KMH: f64 = 3.6;

#[derive(Clone, Debug)]
pub struct DamageConfig {
    pub gravity: f64,
    pub impact_threshold_g: f64,
    pub impact_ref_speed_kmh: f64,
    pub impact_ref_hp_loss: f64,
    pub impact_max_loss: f64,
    pub radiator_break_speed_kmh: f64,
    pub radiator_break_angle_deg: f64,
    pub overheat_temp_threshold_c: f64,
    pub engine_temp_max_c: f64,
    pub engine_heat_c_per_s: f64,
    pub engine_heat_nitrous_c_per_s: f64,
    pub engine_cooling_retain_per_s: f64,
    pub engine_cooling_still_share: f64,
    pub engine_cooling_ref_mps: f64,
    pub snow_cooling_mult: f64,
    pub snow_ambient_cooling_retain_per_s: f64,
    pub storm_ambient_cooling_retain_per_s: f64,
    pub overheat_hp_drain_per_s: f64,
    pub damage_regen_hp_per_s: f64,
    pub damage_misfire_health_threshold: f64,
    pub damage_misfire_level_max: f64,
    pub damage_rev_limit_min_fraction: f64,
    pub dent_depth_m: f64,
    pub dent_radius_m: f64,
    pub dent_deepest_m: f64,
    pub damage_wheel_toe_max: f64,
    pub damage_wheel_move_max_m: f64,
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
            radiator_break_speed_kmh: 25.0,
            radiator_break_angle_deg: 35.0,
            overheat_temp_threshold_c: 120.0,
            engine_temp_max_c: 140.0,
            engine_heat_c_per_s: 4.0,
            engine_heat_nitrous_c_per_s: 8.0,
            engine_cooling_retain_per_s: 0.95,
            engine_cooling_still_share: 0.4,
            engine_cooling_ref_mps: 21.0,
            snow_cooling_mult: 1.3,
            snow_ambient_cooling_retain_per_s: 0.985,
            storm_ambient_cooling_retain_per_s: 0.98,
            overheat_hp_drain_per_s: 15.0,
            damage_regen_hp_per_s: 0.0,
            damage_misfire_health_threshold: 0.6,
            damage_misfire_level_max: 0.9,
            damage_rev_limit_min_fraction: 0.6,
            dent_depth_m: 0.5,
            dent_radius_m: 1.1,
            dent_deepest_m: 0.6,
            damage_wheel_toe_max: 0.48,
            damage_wheel_move_max_m: 0.15,
            damage_damper_wear_gain: 0.15,
            damage_damper_wear_max: 0.35,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DamageSnapshot {
    pub max_hp: f64,
    pub hp: f64,
    pub dents: Dents,
    pub mounts: [Mount; 4],
    pub wheel_toe: [f64; 4],
    pub damper_wear: [f64; 4],
    pub thermal: bool,
    pub invulnerable: bool,
    pub cooling_broken: bool,
    pub engine_temp: f64,
    pub gave_up: bool,
    pub wear_rng_state: u64,
}

#[derive(Clone, Debug)]
pub struct Damage {
    pub max_hp: f64,
    pub hp: f64,
    pub dents: Dents,
    pub mounts: [Mount; 4],
    pub wheel_toe: [f64; 4],
    pub damper_wear: [f64; 4],
    pub thermal: bool,
    pub invulnerable: bool,
    pub min_hp: f64,
    pub cooling_broken: bool,
    pub engine_temp: f64,
    pub gave_up: bool,
    pub gave_up_count: u32,
    pub impact_loss_total: f64,
    head_on_mps: f64,
    hubs: [Option<Hub>; 4],
    wear_rng: Rng,
}

impl Damage {
    pub fn new(game_seed: i64) -> Self {
        Damage {
            max_hp: 1000.0,
            hp: 1000.0,
            dents: Dents::default(),
            mounts: [Mount::STRAIGHT; 4],
            wheel_toe: [0.0; 4],
            damper_wear: [0.0; 4],
            thermal: false,
            invulnerable: false,
            min_hp: 0.0,
            cooling_broken: false,
            engine_temp: 0.0,
            gave_up: false,
            gave_up_count: 0,
            impact_loss_total: 0.0,
            head_on_mps: 0.0,
            hubs: [None; 4],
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
            dents: self.dents.clone(),
            mounts: self.mounts,
            wheel_toe: self.wheel_toe,
            damper_wear: self.damper_wear,
            thermal: self.thermal,
            invulnerable: self.invulnerable,
            cooling_broken: self.cooling_broken,
            engine_temp: self.engine_temp,
            gave_up: self.gave_up,
            wear_rng_state: self.wear_rng.state(),
        }
    }

    pub fn restore(&mut self, s: &DamageSnapshot) {
        self.max_hp = s.max_hp;
        self.hp = s.hp;
        self.dents = s.dents.clone();
        self.mounts = s.mounts;
        self.wheel_toe = s.wheel_toe;
        self.damper_wear = s.damper_wear;
        self.thermal = s.thermal;
        self.invulnerable = s.invulnerable;
        self.cooling_broken = s.cooling_broken;
        self.engine_temp = s.engine_temp;
        self.gave_up = s.gave_up;
        self.wear_rng.set_state(s.wear_rng_state);
    }

    pub fn carry_hp(&mut self, hp: f64) {
        if self.invulnerable {
            self.repair();
            self.engine_temp = 0.0;
        } else {
            self.hp = clampf(hp, 0.0, self.max_hp);
        }
    }

    pub fn toe_of(&self, wheel: &str) -> f64 {
        WHEEL_NAMES.iter().position(|n| *n == wheel).map_or(0.0, |i| self.wheel_toe[i])
    }

    pub fn set_toe_from_slice(&mut self, toe: &[f64]) {
        self.wheel_toe = [0.0; 4];
        for (i, t) in toe.iter().take(4).enumerate() {
            self.wheel_toe[i] = *t;
        }
    }

    pub fn fit_body(&mut self, lo: Vec3, hi: Vec3, hubs: [Option<Hub>; 4]) {
        self.dents = Dents::new(lo, hi);
        self.hubs = hubs;
        self.straighten();
    }

    fn straighten(&mut self) {
        self.dents.clear();
        self.mounts = [Mount::STRAIGHT; 4];
        self.wheel_toe = [0.0; 4];
    }

    fn corner_pushes(&self) -> [Vec3; 4] {
        std::array::from_fn(|i| self.hubs[i].map_or(Vec3::ZERO, |hub| self.dents.sample(hub.at)))
    }

    fn corners_hurt(&self, before: &[Vec3; 4], cfg: &DamageConfig) -> [f64; 4] {
        let now = self.corner_pushes();
        std::array::from_fn(|i| match self.hubs[i] {
            Some(_) => clampf((now[i] - before[i]).length() as f64 / cfg.damage_wheel_move_max_m.max(1e-6), 0.0, 1.0),
            None => 1.0,
        })
    }

    pub fn dent(&mut self, hit: Hit, hp_loss: f64, cfg: &DamageConfig) {
        if hp_loss <= 0.0 {
            return;
        }
        let depth = cfg.dent_depth_m * clampf(hp_loss / self.max_hp.max(1.0), 0.0, 1.0);
        self.dents.push(hit, depth as f32, cfg.dent_radius_m as f32, cfg.dent_deepest_m as f32);
        self.bend_wheels(cfg);
    }

    fn bend_wheels(&mut self, cfg: &DamageConfig) {
        for (i, hub) in self.hubs.iter().enumerate() {
            if let Some(hub) = hub {
                (self.wheel_toe[i], self.mounts[i]) = self.dents.bend(*hub, cfg.damage_wheel_toe_max as f32, cfg.damage_wheel_move_max_m as f32);
            }
        }
    }

    pub fn load_dents(&mut self, flat: &[f32], cfg: &DamageConfig) {
        self.dents.load_flat(flat);
        self.bend_wheels(cfg);
    }

    pub fn take_wear(&mut self, from: &Damage, cfg: &DamageConfig) {
        self.damper_wear = from.damper_wear;
        self.cooling_broken = from.cooling_broken;
        self.load_dents(&from.dents.to_flat(), cfg);
    }

    pub fn wear_dampers(&mut self, hp_loss: f64, corners_hurt: [f64; 4], cfg: &DamageConfig) {
        if hp_loss <= 0.0 || self.max_hp <= 0.0 {
            return;
        }
        let base = clampf(hp_loss / self.max_hp, 0.0, 1.0) * cfg.damage_damper_wear_gain;
        for (w, hurt) in self.damper_wear.iter_mut().zip(corners_hurt) {
            *w = (*w + base * hurt * self.wear_rng.randf_range(0.25, 1.0) as f64).min(cfg.damage_damper_wear_max);
        }
    }

    pub fn damage_fraction(&self) -> f64 {
        if self.max_hp <= 0.0 {
            return 0.0;
        }
        clampf(1.0 - self.hp / self.max_hp, 0.0, 1.0)
    }

    pub fn health_fraction(&self) -> f64 {
        if self.max_hp <= 0.0 {
            return 0.0;
        }
        clampf(self.hp / self.max_hp, 0.0, 1.0)
    }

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

    pub fn misfire_level(&self, cfg: &DamageConfig) -> f64 {
        self.damage_ramp(cfg) * clampf(cfg.damage_misfire_level_max, 0.0, 1.0)
    }

    pub fn rev_limit_fraction(&self, cfg: &DamageConfig) -> f64 {
        let floor_frac = clampf(cfg.damage_rev_limit_min_fraction, 0.05, 1.0);
        lerpf(1.0, floor_frac, self.damage_ramp(cfg))
    }

    pub fn hp_loss_for_speed(speed_mps: f64, cfg: &DamageConfig) -> f64 {
        let v = speed_mps * MPS_TO_KMH;
        let r = cfg.impact_ref_speed_kmh;
        cfg.impact_ref_hp_loss * v * v / (r * r).max(1e-6)
    }

    pub fn register_deceleration(&mut self, dv_mps: f64, dt: f64, hit: Option<Hit>, cfg: &DamageConfig) -> f64 {
        if dt <= 0.0 || self.invulnerable {
            return 0.0;
        }
        let floor_mps = cfg.impact_threshold_g * cfg.gravity * dt;
        if dv_mps <= floor_mps {
            self.head_on_mps = 0.0;
            return 0.0;
        }
        let min_along = cfg.radiator_break_angle_deg.to_radians().cos() as f32;
        let head_on = hit.is_some_and(|h| h.at.z < 0.0 && h.push.z >= min_along);
        self.head_on_mps = if head_on { self.head_on_mps + dv_mps } else { 0.0 };
        if self.head_on_mps * MPS_TO_KMH >= cfg.radiator_break_speed_kmh {
            self.cooling_broken = true;
        }
        let loss = Self::hp_loss_for_speed(dv_mps, cfg);
        if loss <= 0.0 {
            return 0.0;
        }
        let loss = loss.min(cfg.impact_max_loss);
        let before = self.corner_pushes();
        let corners_hurt = hit.map_or([1.0; 4], |hit| {
            self.dent(hit, loss, cfg);
            self.corners_hurt(&before, cfg)
        });
        self.wear_dampers(loss, corners_hurt, cfg);
        self.apply_loss(loss);
        self.impact_loss_total += loss;
        loss
    }

    pub fn apply_loss(&mut self, amount: f64) {
        if self.invulnerable {
            return;
        }
        if self.hp > 0.0 {
            self.gave_up = false;
        }
        self.hp = if self.hp > 0.0 { (self.hp - amount).max(self.min_hp.min(self.hp)) } else { self.hp };
        if self.thermal && self.hp <= 0.0 && !self.gave_up {
            self.gave_up = true;
            self.gave_up_count += 1;
        }
    }

    pub fn thermal_step(&mut self, dt: f64, rpm_frac: f64, speed_mps: f64, working_mult: f64, ambient_retain: f64, cfg: &DamageConfig) -> f64 {
        if !self.thermal || dt <= 0.0 {
            return 0.0;
        }
        self.engine_temp += cfg.engine_heat_c_per_s * rpm_frac.max(0.0) * dt;
        if self.cooling_broken {
            self.engine_temp *= ambient_retain.powf(dt);
        } else {
            let air = cfg.engine_cooling_still_share + (1.0 - cfg.engine_cooling_still_share) * speed_mps / cfg.engine_cooling_ref_mps.max(0.001);
            self.engine_temp *= cfg.engine_cooling_retain_per_s.powf(dt * air * working_mult);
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

    pub fn repair(&mut self) {
        self.hp = self.max_hp;
        self.cooling_broken = false;
        self.head_on_mps = 0.0;
        self.gave_up = false;
        self.straighten();
        self.damper_wear = [0.0; 4];
    }

    pub fn heal(&mut self, amount: f64, cfg: &DamageConfig) -> f64 {
        let before = self.hp;
        let missing_before = self.max_hp - self.hp;
        self.hp = self.max_hp.min(self.hp + amount);
        if missing_before > 0.0 {
            let keep = (self.max_hp - self.hp) / missing_before;
            for t in self.wheel_toe.iter_mut().chain(self.damper_wear.iter_mut()) {
                *t *= keep;
            }
            self.dents.ease(keep as f32);
            self.bend_wheels(cfg);
        }
        self.hp - before
    }

    pub fn regen(&mut self, dt: f64, cfg: &DamageConfig) -> f64 {
        if dt <= 0.0 || cfg.damage_regen_hp_per_s <= 0.0 || self.gave_up {
            return 0.0;
        }
        self.heal(cfg.damage_regen_hp_per_s * dt, cfg)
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
            overheat_temp_threshold_c: 120.0,
            engine_temp_max_c: 140.0,
            engine_heat_c_per_s: 2.0,
            engine_heat_nitrous_c_per_s: 8.0,
            engine_cooling_retain_per_s: 0.98,
            engine_cooling_still_share: 1.0,
            engine_cooling_ref_mps: 20.0,
            snow_ambient_cooling_retain_per_s: 0.99,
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
        assert_eq!(d.register_deceleration(dv_at_g(1.0, &cfg), DT, None, &cfg), 0.0);
        assert_eq!(d.hp, 1000.0);
    }

    #[test]
    fn a_hard_deceleration_costs_hp_and_matches_the_capped_square_law() {
        let cfg = DamageConfig::default();
        let mut d = model();
        let dv = mps(cfg.impact_ref_speed_kmh);
        let expected = Damage::hp_loss_for_speed(dv, &cfg).min(cfg.impact_max_loss);
        let loss = d.register_deceleration(dv, DT, None, &cfg);
        assert!((loss - expected).abs() < 1e-3);
        assert!((d.hp - (1000.0 - expected)).abs() < 1e-3);
    }

    #[test]
    fn a_single_spike_is_capped_and_cannot_empty_the_pool() {
        let cfg = DamageConfig::default();
        let mut d = model();
        let loss = d.register_deceleration(1.0e6, DT, None, &cfg);
        assert!((loss - cfg.impact_max_loss).abs() < 1e-3);
        assert!(d.hp > 0.0);
    }

    #[test]
    fn a_stopped_car_takes_no_further_damage() {
        let cfg = DamageConfig::default();
        let mut d = model();
        d.register_deceleration(1.0e6, DT, None, &cfg);
        let after_one = d.hp;
        for _ in 0..200 {
            d.register_deceleration(0.0, DT, None, &cfg);
        }
        assert_eq!(d.hp, after_one);
    }

    #[test]
    fn repeated_spikes_bottom_out_at_zero() {
        let cfg = DamageConfig::default();
        let mut d = model();
        let mut hits = 0;
        while d.hp > 0.0 && hits < 20 {
            d.register_deceleration(1.0e6, DT, None, &cfg);
            hits += 1;
        }
        assert!(hits < 20);
        d.register_deceleration(1.0e6, DT, None, &cfg);
        assert_eq!(d.hp, 0.0);
    }

    #[test]
    fn a_soft_graze_costs_a_little_but_less_than_a_crash() {
        let cfg = DamageConfig::default();
        let mut d = model();
        let loss = d.register_deceleration(0.9, DT, None, &cfg);
        assert!(loss > 0.0 && loss < cfg.impact_ref_hp_loss * 0.25);
    }

    #[test]
    fn damage_never_takes_a_car_below_its_floor_or_wrecks_it() {
        let cfg = DamageConfig::default();
        let mut d = thermal_model();
        d.min_hp = 1.0;
        for _ in 0..20 {
            d.register_deceleration(1.0e6, DT, None, &cfg);
        }
        assert_eq!((d.hp, d.gave_up, d.gave_up_count), (1.0, false, 0));
    }

    #[test]
    fn an_invulnerable_car_takes_no_damage_and_keeps_its_steering() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        d.invulnerable = true;
        let toe = d.wheel_toe;
        d.register_deceleration(1.0e6, DT, None, &cfg);
        for _ in 0..6000 {
            d.thermal_step(DT, 1.0, 0.0, 1.0, 1.0, &cfg);
        }
        assert_eq!(d.hp, 1000.0);
        assert_eq!(d.wheel_toe, toe);
    }

    #[test]
    fn health_fraction_is_hp_over_max_clamped_and_zero_without_a_max() {
        let mut d = model();
        assert_eq!(d.health_fraction(), 1.0);
        d.hp = 500.0;
        assert!((d.health_fraction() - 0.5).abs() < 1e-9);
        d.hp = -10.0;
        assert_eq!(d.health_fraction(), 0.0);
        d.hp = 500.0;
        d.max_hp = 0.0;
        assert_eq!(d.health_fraction(), 0.0);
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

    fn bodied() -> Damage {
        let mut d = model();
        let hub = |x: f32, z: f32| Some(Hub { at: Vec3::new(x, -0.1, z), radius: 0.3 });
        d.fit_body(Vec3::new(-0.9, -0.4, -2.0), Vec3::new(0.9, 0.7, 2.0), [hub(-0.7, -1.2), hub(0.7, -1.2), hub(-0.7, 1.2), hub(0.7, 1.2)]);
        d
    }

    const LEFT_WING: Hit = Hit { at: Vec3::new(-0.9, 0.0, -1.6), push: Vec3::new(1.0, 0.0, 0.0) };

    #[test]
    fn a_harder_hit_dents_deeper_and_a_hit_with_no_contact_leaves_no_dent() {
        let cfg = DamageConfig::default();
        let depth = |kmh: f64, hit: Option<Hit>| {
            let mut d = bodied();
            assert!(d.register_deceleration(mps(kmh), DT, hit, &cfg) > 0.0);
            d.dents.sample(LEFT_WING.at).length()
        };
        assert!(depth(20.0, Some(LEFT_WING)) > depth(10.0, Some(LEFT_WING)));
        assert_eq!(depth(20.0, None), 0.0);
    }

    #[test]
    fn a_fragile_car_is_as_battered_as_a_tough_one_when_its_health_runs_out() {
        let cfg = DamageConfig { dent_deepest_m: 100.0, ..Default::default() };
        let wrecked = |max_hp: f64, hits: usize| {
            let mut d = bodied();
            (d.max_hp, d.hp) = (max_hp, max_hp);
            (0..hits).for_each(|_| d.dent(LEFT_WING, max_hp / hits as f64, &cfg));
            d.dents.sample(LEFT_WING.at).length()
        };
        let tough = wrecked(1700.0, 1);
        for (max_hp, hits) in [(600.0, 1), (600.0, 12), (1700.0, 12)] {
            assert!((wrecked(max_hp, hits) - tough).abs() < 1e-3);
        }
    }

    #[test]
    fn dampers_wear_by_how_far_the_hit_pushed_their_own_corner() {
        let cfg = DamageConfig { damage_damper_wear_max: 100.0, ..Default::default() };
        let worn = |speed: f64, hit: Option<Hit>| {
            let mut d = bodied();
            d.register_deceleration(speed, DT, hit, &cfg);
            d.damper_wear
        };
        let hard = worn(8.0, Some(LEFT_WING));
        assert!(hard[0] > 0.0 && hard[1..] == [0.0; 3], "{hard:?}");
        assert!(worn(5.0, Some(LEFT_WING))[0] < hard[0]);
        let anywhere = worn(8.0, None);
        assert!(anywhere.iter().all(|w| *w > 0.0) && hard[0] <= anywhere[0], "a jolt with no contact shakes every corner");
    }

    #[test]
    fn a_refitted_body_keeps_its_dents_and_bent_wheels() {
        let cfg = DamageConfig::default();
        let (mut old, mut new) = (bodied(), bodied());
        old.register_deceleration(30.0, DT, Some(LEFT_WING), &cfg);
        old.cooling_broken = true;
        new.take_wear(&old, &cfg);
        assert!(new.cooling_broken);
        assert_eq!((&new.dents, new.mounts, new.wheel_toe, new.damper_wear), (&old.dents, old.mounts, old.wheel_toe, old.damper_wear));
    }

    #[test]
    fn healing_straightens_the_wheels_as_the_health_climbs() {
        let mut d = Damage::new(1);
        d.hp = 500.0;
        d.wheel_toe = [0.2; 4];
        d.wear_dampers(500.0, [1.0; 4], &DamageConfig::default());
        let worn = d.damper_wear;
        assert!(worn.iter().all(|w| *w > 0.0));
        d.heal(250.0, &DamageConfig::default());
        assert_eq!(d.wheel_toe, [0.1; 4]);
        assert_eq!(d.damper_wear, worn.map(|w| w * 0.5));
        d.heal(1000.0, &DamageConfig::default());
        assert_eq!((d.hp, d.wheel_toe), (1000.0, [0.0; 4]));
    }

    #[test]
    fn a_half_healed_wheel_stays_where_its_body_is_when_another_corner_is_knocked() {
        let cfg = DamageConfig { damage_wheel_toe_max: 0.05, damage_wheel_move_max_m: 0.02, ..Default::default() };
        let mut d = bodied();
        d.register_deceleration(30.0, DT, Some(LEFT_WING), &cfg);
        assert!((d.mounts[0].moved.length() - 0.02).abs() < 1e-6, "the crash bends the wheel to its limit");
        d.heal((d.max_hp - d.hp) * 0.5, &cfg);
        let healed = (d.wheel_toe[0], d.mounts[0]);
        d.dent(Hit { at: Vec3::new(0.9, 0.0, 1.9), push: Vec3::new(-1.0, 0.0, 0.0) }, 1.0, &cfg);
        assert_eq!((d.wheel_toe[0], d.mounts[0]), healed);
        d.heal(d.max_hp, &cfg);
        assert_eq!((d.wheel_toe, d.mounts, d.dents.any()), ([0.0; 4], [Mount::STRAIGHT; 4], false));
    }

    #[test]
    fn a_deceleration_bends_wheels_and_a_repair_straightens_them() {
        let cfg = DamageConfig::default();
        let mut d = bodied();
        assert!(d.register_deceleration(30.0, DT, Some(LEFT_WING), &cfg) > 0.0);
        assert!(d.wheel_toe[0] != 0.0 && d.wheel_toe[1..] == [0.0; 3]);
        d.repair();
        assert_eq!((d.wheel_toe, d.mounts, d.dents.any()), ([0.0; 4], [Mount::STRAIGHT; 4], false));
        assert_eq!(d.hp, d.max_hp);
    }

    #[test]
    fn snapshot_restore_round_trips_including_the_rng() {
        let cfg = DamageConfig::default();
        let mut a = model();
        a.dent(LEFT_WING, 300.0, &cfg);
        a.wear_dampers(300.0, [1.0; 4], &cfg);
        let snap = a.snapshot();
        let mut b = Damage::new(99);
        b.restore(&snap);
        a.wear_dampers(300.0, [1.0; 4], &cfg);
        b.wear_dampers(300.0, [1.0; 4], &cfg);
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
        assert!(d.register_deceleration(100000.0, DT, None, &cfg) > 0.0);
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

    const NOSE: Vec3 = Vec3::new(0.0, 0.0, -2.0);
    const BACKWARDS: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    fn radiator_cfg() -> DamageConfig {
        DamageConfig { radiator_break_speed_kmh: 25.0, radiator_break_angle_deg: 35.0, ..thermal_cfg() }
    }

    fn breaks(at: Vec3, push: Vec3, kmh: f64) -> bool {
        let mut d = thermal_model();
        d.register_deceleration(mps(kmh), DT, Some(Hit { at, push }), &radiator_cfg());
        d.cooling_broken
    }

    #[test]
    fn only_a_hard_hit_on_the_nose_breaks_the_radiator() {
        let hard = radiator_cfg().radiator_break_speed_kmh + 0.1;
        assert!(breaks(NOSE, BACKWARDS, hard));
        assert!(!breaks(NOSE, BACKWARDS, hard - 0.2));
        for (name, at, push) in [
            ("side", Vec3::new(0.9, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0)),
            ("front wing from the side", Vec3::new(0.9, 0.0, -1.6), Vec3::new(-1.0, 0.0, 0.0)),
            ("rear", Vec3::new(0.0, 0.0, 2.0), Vec3::new(0.0, 0.0, -1.0)),
            ("backwards push behind the middle", Vec3::new(0.0, 0.0, 1.0), BACKWARDS),
            ("roof", Vec3::new(0.0, 0.7, -0.5), Vec3::new(0.0, -1.0, 0.0)),
            ("landing", Vec3::new(0.0, -0.4, -1.5), Vec3::new(0.0, 1.0, 0.0)),
        ] {
            assert!(!breaks(at, push, hard * 2.0), "{name}");
        }
    }

    #[test]
    fn the_radiator_break_takes_a_push_close_to_the_cars_long_axis_both_ways() {
        let cfg = radiator_cfg();
        for (off_axis, broken) in [(cfg.radiator_break_angle_deg - 1.0, true), (cfg.radiator_break_angle_deg + 1.0, false)] {
            let (sin, cos) = (off_axis.to_radians().sin() as f32, off_axis.to_radians().cos() as f32);
            for push in [Vec3::new(sin, 0.0, cos), Vec3::new(0.0, sin, cos)] {
                assert_eq!(breaks(NOSE, push, cfg.radiator_break_speed_kmh * 2.0), broken, "{off_axis}");
            }
        }
    }

    #[test]
    fn a_head_on_hit_spread_over_ticks_adds_up_and_separate_knocks_do_not() {
        let cfg = radiator_cfg();
        let part = mps(cfg.radiator_break_speed_kmh * 0.6);
        let hit = Some(Hit { at: NOSE, push: BACKWARDS });
        let mut d = thermal_model();
        d.register_deceleration(part, DT, hit, &cfg);
        d.register_deceleration(0.0, DT, None, &cfg);
        d.register_deceleration(part, DT, hit, &cfg);
        assert!(!d.cooling_broken);
        d.register_deceleration(part, DT, hit, &cfg);
        assert!(d.cooling_broken);
    }

    #[test]
    fn a_repair_forgets_the_hit_in_progress() {
        let cfg = radiator_cfg();
        let part = mps(cfg.radiator_break_speed_kmh * 0.6);
        let hit = Some(Hit { at: NOSE, push: BACKWARDS });
        let mut d = thermal_model();
        d.register_deceleration(part, DT, hit, &cfg);
        d.repair();
        d.register_deceleration(part, DT, hit, &cfg);
        assert!(!d.cooling_broken);
    }

    #[test]
    fn low_health_alone_never_breaks_the_radiator() {
        let cfg = radiator_cfg();
        let mut d = thermal_model();
        d.hp = 1.0;
        d.thermal_step(0.1, 1.0, 0.0, 1.0, 1.0, &cfg);
        d.register_deceleration(mps(cfg.radiator_break_speed_kmh * 2.0), DT, None, &cfg);
        assert!(!d.cooling_broken);
    }

    #[test]
    fn an_invulnerable_car_keeps_its_radiator() {
        let cfg = radiator_cfg();
        let mut d = thermal_model();
        d.invulnerable = true;
        d.register_deceleration(mps(cfg.radiator_break_speed_kmh * 2.0), DT, Some(Hit { at: NOSE, push: BACKWARDS }), &cfg);
        assert!(!d.cooling_broken);
    }

    #[test]
    fn a_broken_radiator_stays_broken_as_the_car_heals_until_it_is_repaired() {
        let cfg = radiator_cfg();
        let mut d = thermal_model();
        d.register_deceleration(mps(cfg.radiator_break_speed_kmh * 2.0), DT, Some(Hit { at: NOSE, push: BACKWARDS }), &cfg);
        d.heal(d.max_hp, &cfg);
        d.thermal_step(0.1, 0.0, 0.0, 1.0, 1.0, &cfg);
        assert!(d.cooling_broken);
        d.repair();
        assert!(!d.cooling_broken);
    }

    #[test]
    fn the_engine_heats_faster_at_higher_revs() {
        let cfg = thermal_cfg();
        let (mut low, mut high) = (thermal_model(), thermal_model());
        low.cooling_broken = true;
        high.cooling_broken = true;
        low.thermal_step(1.0, 0.2, 0.0, 1.0, 1.0, &cfg);
        high.thermal_step(1.0, 1.0, 0.0, 1.0, 1.0, &cfg);
        assert!(low.engine_temp > 0.0 && high.engine_temp > low.engine_temp);
    }

    #[test]
    fn working_cooling_sheds_more_from_a_hotter_engine_and_settles() {
        let cfg = thermal_cfg();
        let (mut cool, mut hot) = (thermal_model(), thermal_model());
        cool.engine_temp = 50.0;
        hot.engine_temp = 100.0;
        cool.thermal_step(1.0, 0.0, 0.0, 1.0, 1.0, &cfg);
        hot.thermal_step(1.0, 0.0, 0.0, 1.0, 1.0, &cfg);
        assert!(100.0 - hot.engine_temp > 50.0 - cool.engine_temp);
        let mut d = thermal_model();
        for _ in 0..6000 {
            d.thermal_step(0.1, 0.5, 0.0, 1.0, 1.0, &cfg);
        }
        let settled = cfg.engine_heat_c_per_s * 0.5 / -cfg.engine_cooling_retain_per_s.ln();
        assert!((d.engine_temp - settled).abs() < settled * 0.05);
    }

    #[test]
    fn a_broken_radiator_in_dry_weather_does_not_cool_at_all() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        d.cooling_broken = true;
        d.engine_temp = 100.0;
        d.thermal_step(1.0, 0.0, 0.0, 1.0, 1.0, &cfg);
        assert_eq!(d.engine_temp, 100.0);
        d.thermal_step(1.0, 0.5, 0.0, 1.0, 1.0, &cfg);
        assert!((d.engine_temp - (100.0 + cfg.engine_heat_c_per_s * 0.5)).abs() < 1e-3);
    }

    #[test]
    fn a_broken_radiator_in_snow_cools_only_by_the_snow_ambient_rate() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        d.cooling_broken = true;
        d.engine_temp = 100.0;
        d.thermal_step(1.0, 0.0, 0.0, cfg.snow_cooling_mult, cfg.snow_ambient_cooling_retain_per_s, &cfg);
        assert!((d.engine_temp - 100.0 * cfg.snow_ambient_cooling_retain_per_s).abs() < 1e-3);
    }

    fn heat_under_load(d: &mut Damage, cfg: &DamageConfig, steps: usize, working_mult: f64, ambient_retain: f64) {
        for _ in 0..steps {
            d.thermal_step(0.1, 1.0, 0.0, working_mult, ambient_retain, cfg);
        }
    }

    #[test]
    fn a_broken_radiator_in_snow_levels_off_under_load_above_the_overheat_threshold() {
        let cfg = DamageConfig { engine_temp_max_c: 1000.0, ..thermal_cfg() };
        let (working, ambient) = (cfg.snow_cooling_mult, cfg.snow_ambient_cooling_retain_per_s);
        let mut d = thermal_model();
        d.cooling_broken = true;
        heat_under_load(&mut d, &cfg, 1000, working, ambient);
        let early = d.engine_temp;
        heat_under_load(&mut d, &cfg, 1000, working, ambient);
        assert!(d.engine_temp > early, "still climbing at first");
        heat_under_load(&mut d, &cfg, 10000, working, ambient);
        let settled = d.engine_temp;
        heat_under_load(&mut d, &cfg, 1000, working, ambient);
        assert!((d.engine_temp - settled).abs() < 0.5, "then it levels off");
        assert!(d.is_overheating(&cfg));
    }

    #[test]
    fn a_broken_radiator_still_overheats_under_full_load_in_dry_weather_and_snow() {
        let cfg = thermal_cfg();
        let mut dry = thermal_model();
        dry.cooling_broken = true;
        heat_under_load(&mut dry, &cfg, 1000, 1.0, 1.0);
        assert!(dry.is_overheating(&cfg));
        let mut snow = thermal_model();
        snow.cooling_broken = true;
        heat_under_load(&mut snow, &cfg, 1000, cfg.snow_cooling_mult, cfg.snow_ambient_cooling_retain_per_s);
        assert!(snow.is_overheating(&cfg));
    }

    #[test]
    fn only_snow_and_storms_cool_a_broken_radiator_by_the_air() {
        let cfg = DamageConfig { snow_ambient_cooling_retain_per_s: 0.99, storm_ambient_cooling_retain_per_s: 0.98, ..Default::default() };
        for weather in ["dry", "fog", "night"] {
            assert_eq!(crate::car::ambient_cooling_retain(weather, &cfg), 1.0, "{weather}");
        }
        for weather in ["snow", "storm"] {
            assert!(crate::car::ambient_cooling_retain(weather, &cfg) < 1.0, "{weather}");
        }
        assert!(crate::car::ambient_cooling_retain("storm", &cfg) < crate::car::ambient_cooling_retain("snow", &cfg));
    }

    #[test]
    fn snow_cools_a_working_radiator_faster() {
        let cfg = thermal_cfg();
        let (mut dry, mut snow) = (thermal_model(), thermal_model());
        (dry.engine_temp, snow.engine_temp) = (100.0, 100.0);
        dry.thermal_step(1.0, 0.0, 0.0, 1.0, 1.0, &cfg);
        snow.thermal_step(1.0, 0.0, 0.0, cfg.snow_cooling_mult, cfg.snow_ambient_cooling_retain_per_s, &cfg);
        assert!(snow.engine_temp < dry.engine_temp);
    }

    #[test]
    fn a_broken_radiator_cools_no_faster_at_speed_or_in_snow() {
        let cfg = thermal_cfg();
        let (mut standing, mut driving) = (thermal_model(), thermal_model());
        (standing.cooling_broken, driving.cooling_broken) = (true, true);
        (standing.engine_temp, driving.engine_temp) = (100.0, 100.0);
        standing.thermal_step(1.0, 0.0, 0.0, cfg.snow_cooling_mult, cfg.snow_ambient_cooling_retain_per_s, &cfg);
        driving.thermal_step(1.0, 0.0, cfg.engine_cooling_ref_mps * 2.0, cfg.snow_cooling_mult, cfg.snow_ambient_cooling_retain_per_s, &cfg);
        assert_eq!(standing.engine_temp, driving.engine_temp);
    }

    #[test]
    fn a_moving_car_cools_faster_than_a_standing_one() {
        let cfg = DamageConfig { engine_cooling_still_share: 0.5, ..thermal_cfg() };
        let (mut still, mut moving) = (thermal_model(), thermal_model());
        (still.engine_temp, moving.engine_temp) = (100.0, 100.0);
        still.thermal_step(1.0, 0.0, 0.0, 1.0, 1.0, &cfg);
        moving.thermal_step(1.0, 0.0, cfg.engine_cooling_ref_mps, 1.0, 1.0, &cfg);
        assert!(moving.engine_temp < still.engine_temp && still.engine_temp < 100.0);
    }

    #[test]
    fn airflow_cools_in_proportion_to_speed_on_top_of_the_standing_share() {
        let cfg = DamageConfig { engine_cooling_still_share: 0.4, ..thermal_cfg() };
        let mut d = thermal_model();
        d.engine_temp = 100.0;
        d.thermal_step(1.0, 0.0, cfg.engine_cooling_ref_mps * 0.5, 1.0, 1.0, &cfg);
        assert!((d.engine_temp - 100.0 * cfg.engine_cooling_retain_per_s.powf(0.7)).abs() < 1e-9);
    }

    #[test]
    fn overheating_drains_health_only_above_the_threshold() {
        let cfg = thermal_cfg();
        let lost = |temp: f64, thermal: bool| {
            let mut d = thermal_model();
            (d.engine_temp, d.thermal, d.cooling_broken) = (temp, thermal, true);
            let reported = d.thermal_step(0.5, 0.0, 0.0, 1.0, 1.0, &cfg);
            assert_eq!(reported, 1000.0 - d.hp);
            reported
        };
        assert_eq!(lost(cfg.overheat_temp_threshold_c + 1.0, true), cfg.overheat_hp_drain_per_s * 0.5);
        assert_eq!(lost(cfg.overheat_temp_threshold_c, true), 0.0);
        assert_eq!(lost(cfg.overheat_temp_threshold_c + 1.0, false), 0.0);
    }

    #[test]
    fn overheating_weakens_the_engine_from_the_threshold_to_the_hottest_it_gets() {
        let cfg = thermal_cfg();
        let (threshold, max) = (cfg.overheat_temp_threshold_c, cfg.engine_temp_max_c);
        let mut d = thermal_model();
        for (temp, ramp, overheating) in [(threshold * 0.5, 0.0, false), (threshold, 0.0, false), ((threshold + max) * 0.5, 0.5, true), (max, 1.0, true)] {
            d.engine_temp = temp;
            assert!((d.damage_ramp(&cfg) - ramp).abs() < 1e-9, "{temp}");
            assert_eq!(d.is_overheating(&cfg), overheating, "{temp}");
        }
        d.thermal = false;
        assert_eq!((d.damage_ramp(&cfg), d.is_overheating(&cfg)), (0.0, false));
    }

    #[test]
    fn the_temperature_gauge_fills_up_to_the_overheat_threshold() {
        let cfg = thermal_cfg();
        let mut d = thermal_model();
        for (share, shown) in [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (1.1, 1.0)] {
            d.engine_temp = cfg.overheat_temp_threshold_c * share;
            assert!((d.temp_fraction(&cfg) - shown).abs() < 1e-9, "{share}");
        }
    }

    #[test]
    fn a_car_gives_up_once_each_time_its_health_runs_out() {
        let mut d = thermal_model();
        d.apply_loss(999.0);
        assert_eq!((d.gave_up, d.gave_up_count), (false, 0));
        d.apply_loss(1.0);
        assert_eq!((d.gave_up, d.gave_up_count), (true, 1));
        d.apply_loss(1.0);
        assert_eq!((d.gave_up, d.gave_up_count), (true, 1));
        d.heal(100.0, &DamageConfig::default());
        d.apply_loss(50.0);
        assert_eq!((d.gave_up, d.gave_up_count), (false, 1));
        d.apply_loss(50.0);
        assert_eq!((d.gave_up, d.gave_up_count), (true, 2));
    }

    #[test]
    fn damper_wear_scales_with_the_hit_the_corner_and_the_gain_up_to_a_cap() {
        let worn = |hp_loss: f64, hurt: f64, gain: f64, max: f64| {
            let cfg = DamageConfig { damage_damper_wear_gain: gain, damage_damper_wear_max: max, ..Default::default() };
            let mut d = model();
            d.wear_dampers(hp_loss, [hurt; 4], &cfg);
            d.damper_wear
        };
        let full = worn(500.0, 1.0, 0.2, 100.0);
        assert!(full.iter().all(|w| (0.025..=0.1).contains(w)), "{full:?}");
        for halved in [worn(250.0, 1.0, 0.2, 100.0), worn(500.0, 0.5, 0.2, 100.0), worn(500.0, 1.0, 0.1, 100.0)] {
            assert!(halved.iter().zip(full).all(|(h, f)| (h * 2.0 - f).abs() < 1e-9), "{halved:?} {full:?}");
        }
        assert_eq!(worn(500.0, 1.0, 0.2, 0.01), [0.01; 4]);
    }

    #[test]
    fn a_corner_is_hurt_by_how_far_this_hit_moved_it_and_not_by_older_dents() {
        let cfg = DamageConfig { damage_wheel_move_max_m: 10.0, ..Default::default() };
        let mut d = bodied();
        let straight = d.corner_pushes();
        d.dent(LEFT_WING, 300.0, &cfg);
        let pushed = d.corner_pushes();
        let moved = pushed[0].length() as f64;
        assert!(moved > 0.0);
        assert!((d.corners_hurt(&straight, &cfg)[0] - moved / 10.0).abs() < 1e-9);
        assert_eq!(d.corners_hurt(&pushed, &cfg), [0.0; 4]);
    }

    #[test]
    fn carried_health_stays_in_range_and_an_invulnerable_car_starts_fresh() {
        let mut d = thermal_model();
        for (carried, hp) in [(400.0, 400.0), (5000.0, 1000.0), (-5.0, 0.0)] {
            d.carry_hp(carried);
            assert_eq!(d.hp, hp);
        }
        (d.invulnerable, d.engine_temp, d.cooling_broken) = (true, 100.0, true);
        d.carry_hp(400.0);
        assert_eq!((d.hp, d.engine_temp, d.cooling_broken), (1000.0, 0.0, false));
    }

    #[test]
    fn healing_a_car_at_full_health_leaves_its_wheels_as_they_are() {
        let mut d = Damage::new(1);
        d.field(1000.0, 1000.0, &[0.1]);
        assert_eq!(d.heal(10.0, &DamageConfig::default()), 0.0);
        assert_eq!(d.wheel_toe, [0.1, 0.0, 0.0, 0.0]);
    }
}
