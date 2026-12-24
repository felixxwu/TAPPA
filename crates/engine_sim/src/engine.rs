//! The engine (EngineSim): the flywheel, clutch, gearbox and boost state one car steps per substep.

use crate::config::EngineConfig;
use serde_json::{json, Value};
use gdcompat::{is_equal_approx, lerpf, move_toward, Rng};
use std::f64::consts::TAU;

pub const BOV_BOOST_THRESHOLD: f64 = 0.3;
pub const BOV_OPEN_THROTTLE: f64 = 0.1;
pub const BOV_CLOSED_THROTTLE: f64 = 0.05;
pub const THROTTLE_DEADBAND: f64 = 0.001;
pub const TORQUE_RAMP_TIME: f64 = 0.1;
pub const MIN_REDLINE_IDLE_RATIO: f64 = 1.5;

pub const CLUTCH_OPEN_PEDAL: f64 = 0.95;
pub const CLUTCH_HOLD_PEAK_TORQUES: f64 = 1.5;

#[derive(Clone, Debug)]
pub struct Engine {
    pub config: EngineConfig,
    pub omega: f64,
    pub gear: i32,
    pub auto: bool,
    pub clutch_pedal: f64,
    pub shift_timer: f64,
    pub throttle: f64,
    pub torque_ramp: f64,
    pub limiting: bool,
    limiter_timer: f64,
    pub fuel_cut: bool,
    pub killed: bool,
    pub omega_turbo: f64,
    pub boost: f64,
    pub bov_event: bool,
    pub antilag_active: bool,
    pub sc_boost: f64,
    pub nitrous_charge: f64,
    pub nitrous_active: bool,
    pub nitrous_delivering: bool,
    pub nitrous_event: bool,
    pub nitrous_emptied: bool,
    pub prev_nitrous: bool,
    has_nitrous: bool,
    bov_armed: bool,
    pub prev_shifting: bool,
    pub misfire_level: f64,
    pub misfire_timer: f64,
    rev_limit_scale: f64,
    pub misfire_count: i64,
    pub limiter_cut_count: i64,
    pub rng: Rng,
    pub shift_up_speeds: Vec<f64>,
}

impl Engine {
    pub fn new(config: EngineConfig) -> Self {
        let has_nitrous = config.has_nitrous();
        let mut e = Engine {
            omega: 0.0,
            gear: 1,
            auto: config.auto_gearbox,
            clutch_pedal: 0.0,
            shift_timer: 0.0,
            throttle: 0.0,
            torque_ramp: 1.0,
            limiting: false,
            limiter_timer: 0.0,
            fuel_cut: false,
            killed: false,
            omega_turbo: 0.0,
            boost: 0.0,
            bov_event: false,
            antilag_active: false,
            sc_boost: 0.0,
            nitrous_charge: if has_nitrous { config.nitrous_tank_seconds } else { 0.0 },
            nitrous_active: false,
            nitrous_delivering: false,
            nitrous_event: false,
            nitrous_emptied: false,
            prev_nitrous: false,
            has_nitrous,
            bov_armed: false,
            prev_shifting: false,
            misfire_level: 0.0,
            misfire_timer: 0.0,
            rev_limit_scale: 1.0,
            misfire_count: 0,
            limiter_cut_count: 0,
            rng: Rng::new(0),
            shift_up_speeds: Vec::new(),
            config,
        };
        e.omega = e.idle_omega();
        e.compute_shift_speeds();
        e
    }

    pub fn is_lifting_off(throttle: f64) -> bool {
        throttle <= THROTTLE_DEADBAND
    }

    pub fn rev_limit_scale(&self) -> f64 {
        self.rev_limit_scale
    }

    pub fn set_rev_limit_scale(&mut self, value: f64) {
        let v = value.clamp(0.05, 1.0);
        if is_equal_approx(v, self.rev_limit_scale) {
            return;
        }
        self.rev_limit_scale = v;
        self.compute_shift_speeds();
    }

    pub fn idle_omega(&self) -> f64 {
        self.config.idle_rpm * TAU / 60.0
    }

    pub fn redline_omega(&self) -> f64 {
        let capped = self.config.redline_rpm * self.rev_limit_scale * TAU / 60.0;
        capped.max(self.idle_omega() * MIN_REDLINE_IDLE_RATIO)
    }

    pub fn rpm(&self) -> f64 {
        self.omega * 60.0 / TAU
    }

    pub fn ratio(&self) -> f64 {
        let c = &self.config;
        if self.gear < 0 {
            return -c.reverse_ratio * c.final_drive;
        }
        if self.gear == 0 {
            return 0.0;
        }
        c.gear_ratios[self.gear as usize - 1] * c.final_drive
    }

    pub fn in_gear(&self) -> bool {
        self.gear != 0 && self.clutch_pedal < CLUTCH_OPEN_PEDAL
    }

    pub fn request_shift(&mut self, direction: i32) {
        if self.shift_timer > 0.0 {
            return;
        }
        let target = (self.gear + direction).clamp(-1, self.config.gear_ratios.len() as i32);
        if target == self.gear {
            return;
        }
        self.gear = target;
        self.shift_timer = self.config.shift_time;
    }

    pub fn update_auto(&mut self, throttle_in: f64, airspeed: f64) {
        if self.shift_timer > 0.0 {
            return;
        }
        if self.gear == 0 {
            self.gear = 1;
            return;
        }
        if self.gear < 1 {
            return;
        }
        let n = self.config.gear_ratios.len() as i32;
        if self.gear < n && airspeed > self.shift_up_speeds[self.gear as usize - 1] && throttle_in > 0.1 {
            self.request_shift(1);
        } else if self.gear > 1 && airspeed < self.downshift_speed(self.gear) {
            self.request_shift(-1);
        }
    }

    fn downshift_speed(&self, g: i32) -> f64 {
        self.shift_up_speeds[g as usize - 2] * (1.0 - self.config.shift_hysteresis)
    }

    fn compute_shift_speeds(&mut self) {
        let n = self.config.gear_ratios.len();
        let mut speeds = vec![0.0; n];
        speeds[n - 1] = f64::INFINITY;
        for g in 1..n {
            let gr = self.config.gear_ratios[g - 1] * self.config.final_drive;
            let redline_v = self.redline_omega() / gr * self.config.wheel_radius;
            speeds[g - 1] = redline_v * self.config.upshift_redline_fraction;
        }
        self.shift_up_speeds = speeds;
    }

    pub fn select_reverse(&mut self, rear_omega: f64) -> bool {
        if self.gear >= 0 && rear_omega.abs() * self.config.wheel_radius < 1.0 {
            self.gear = -1;
        }
        self.gear < 0
    }

    pub fn select_forward(&mut self, rear_omega: f64) -> bool {
        if self.gear < 1 && rear_omega * self.config.wheel_radius > -1.0 {
            self.gear = 1;
        }
        self.gear >= 1
    }

    fn step_nitrous(&mut self, h: f64, combusting: bool) -> bool {
        self.nitrous_event = false;
        self.nitrous_emptied = false;
        let unlimited = self.config.nitrous_unlimited;
        let on = self.nitrous_active && combusting && (unlimited || self.nitrous_charge > 0.0);
        if on {
            self.nitrous_event = !self.prev_nitrous;
            if !unlimited {
                self.nitrous_charge = (self.nitrous_charge - h).max(0.0);
                self.nitrous_emptied = self.nitrous_charge <= 0.0;
            }
        }
        self.prev_nitrous = on;
        self.nitrous_delivering = on;
        on
    }

    pub fn nitrous_fraction(&self) -> f64 {
        let tank = self.config.nitrous_tank_seconds;
        if tank <= 0.0 || self.config.nitrous_boost_gain <= 0.0 {
            return 0.0;
        }
        (self.nitrous_charge / tank).clamp(0.0, 1.0)
    }

    pub fn reset(&mut self) {
        let idle = self.idle_omega();
        let Engine {
            omega,
            gear,
            clutch_pedal,
            shift_timer,
            throttle,
            torque_ramp,
            limiting,
            limiter_timer,
            fuel_cut,
            killed,
            omega_turbo,
            boost,
            bov_event,
            antilag_active,
            sc_boost,
            nitrous_charge,
            nitrous_active,
            nitrous_delivering,
            nitrous_event,
            nitrous_emptied,
            prev_nitrous,
            has_nitrous,
            bov_armed,
            prev_shifting,
            misfire_timer,
            config,
            auto: _,
            misfire_level: _,
            rev_limit_scale: _,
            misfire_count: _,
            limiter_cut_count: _,
            rng: _,
            shift_up_speeds: _,
        } = self;
        *omega = idle;
        *gear = 1;
        *has_nitrous = config.has_nitrous();
        *nitrous_charge = if *has_nitrous { config.nitrous_tank_seconds } else { 0.0 };
        for level in [clutch_pedal, shift_timer, throttle, torque_ramp, omega_turbo, boost, sc_boost, misfire_timer, limiter_timer] {
            *level = 0.0;
        }
        for flag in [limiting, fuel_cut, killed, bov_event, antilag_active, nitrous_active, nitrous_delivering, nitrous_event, nitrous_emptied, prev_nitrous, bov_armed, prev_shifting] {
            *flag = false;
        }
    }

    pub fn step(&mut self, h: f64, throttle_in: f64, driveline_omega: f64, declutch: bool) -> f64 {
        if self.killed {
            return self.step_killed(h);
        }
        self.throttle = throttle_in;
        self.shift_timer = (self.shift_timer - h).max(0.0);
        let limited = self.update_limiter(h);
        self.fuel_cut = limited || self.update_misfire(h);
        let r = self.rpm();
        let c = &self.config;
        let blown = c.has_supercharger_physics();
        let friction = c.engine_friction_base
            + c.engine_friction_slope * r / 1000.0
            + c.turbo_parasitic_friction
            + if blown { supercharger_parasitic(r, c.supercharger_parasitic_coef) } else { 0.0 };
        let mut crank = -friction;
        self.step_turbo(h, throttle_in);
        let c = &self.config;
        self.sc_boost = if blown { supercharger_boost_fraction(r, c.supercharger_rpm_ref) } else { 0.0 };
        let lifting_off = Self::is_lifting_off(self.throttle);
        let combusting = !lifting_off && self.shift_timer <= 0.0 && !self.fuel_cut;
        let nitrous_on = if self.has_nitrous { self.step_nitrous(h, combusting) } else { false };
        self.torque_ramp = if combusting { 1.0 } else { move_toward(self.torque_ramp, 0.0, h / TORQUE_RAMP_TIME) };
        let c = &self.config;
        if self.torque_ramp > 0.0 {
            crank += self.torque_ramp
                * self.throttle
                * c.peak_torque
                * c.global_torque_scale
                * self.torque_fraction(r)
                * boost_torque_factor(self.boost, c.turbo_boost_gain, c.turbo_boost_response)
                * (1.0 + self.sc_boost * c.supercharger_boost_gain)
                * if nitrous_on { 1.0 + c.nitrous_boost_gain } else { 1.0 };
        }

        let c = &self.config;
        let gr = self.ratio();
        let input_omega = driveline_omega * gr;
        let engaged = self.in_gear()
            && !declutch
            && self.shift_timer <= 0.0
            && input_omega.abs() < self.redline_omega() * 1.05
            && (throttle_in > 0.001 || driveline_omega.abs() * c.wheel_radius > c.clutch_engage_speed);
        let mut clutch_torque = 0.0;
        if engaged {
            let slip = self.omega - input_omega;
            let lock = slip / (h * (1.0 / c.engine_inertia + gr * gr / c.axle_inertia));
            let pedal = self.clutch_pedal.clamp(0.0, 1.0);
            let capacity = if pedal <= 0.0 { c.clutch_max_torque } else { (c.peak_torque * CLUTCH_HOLD_PEAK_TORQUES * (1.0 - pedal)).min(c.clutch_max_torque) };
            clutch_torque = lock.clamp(-capacity, capacity);
            let sustainable = crank + (self.omega - self.idle_omega()) * c.engine_inertia / h;
            clutch_torque = clutch_torque.min(sustainable.max(0.0));
        }

        self.omega += (crank - clutch_torque) / c.engine_inertia * h;
        self.omega = self.omega.clamp(self.idle_omega(), self.redline_omega() * 1.02);
        clutch_torque * gr
    }

    fn step_killed(&mut self, h: f64) -> f64 {
        self.throttle = 0.0;
        self.fuel_cut = true;
        self.limiting = false;
        self.torque_ramp = 0.0;
        self.boost = 0.0;
        self.sc_boost = 0.0;
        self.omega_turbo = 0.0;
        self.antilag_active = false;
        self.nitrous_delivering = false;
        self.nitrous_event = false;
        self.nitrous_emptied = false;
        let c = &self.config;
        let friction = c.engine_friction_base + c.engine_friction_slope * self.rpm() / 1000.0;
        self.omega = (self.omega - friction.max(0.0) / c.engine_inertia * h).max(0.0);
        0.0
    }

    pub fn update_limiter(&mut self, h: f64) -> bool {
        let over = self.omega >= self.redline_omega();
        if self.limiting {
            self.limiter_timer = (self.limiter_timer - h).max(0.0);
            self.limiting = over || self.limiter_timer > 0.0;
        } else if over {
            self.limiting = true;
            self.limiter_timer = self.config.rev_limiter_cut_time;
            self.limiter_cut_count += 1;
        }
        self.limiting
    }

    pub fn update_misfire(&mut self, h: f64) -> bool {
        if self.misfire_level <= 0.0 {
            self.misfire_timer = 0.0;
            return false;
        }
        if self.misfire_timer > 0.0 {
            self.misfire_timer -= h;
            return self.misfire_timer > 0.0;
        }
        let c = &self.config;
        let load_frac = 0.5 * self.throttle.clamp(0.0, 1.0) + 0.5 * (self.rpm() / c.redline_rpm).clamp(0.0, 1.0);
        let rate = misfire_rate(self.misfire_level, load_frac, c.damage_misfire_rate_max, c.damage_misfire_load_bias);
        let (dmin, dmax) = (c.damage_misfire_duration_min, c.damage_misfire_duration_max);
        if (self.rng.randf() as f64) < rate * h {
            self.misfire_timer = self.rng.randf_range(dmin as f32, dmax as f32) as f64;
            self.misfire_count += 1;
            return true;
        }
        false
    }

    pub fn torque_fraction(&self, at_rpm: f64) -> f64 {
        torque_fraction(at_rpm, self.config.peak_torque_rpm, self.config.redline_rpm)
    }

    fn step_turbo(&mut self, h: f64, throttle_in: f64) {
        let c = &self.config;
        if !c.turbo_enabled {
            self.omega_turbo = 0.0;
            self.boost = 0.0;
            self.antilag_active = false;
            self.bov_armed = false;
            return;
        }
        let exhaust_throttle = if self.shift_timer > 0.0 { 0.0 } else { throttle_in };
        let drive = turbo_exhaust_drive(self.rpm(), exhaust_throttle, c.turbo_drive_gain, c.turbo_antilag, c.turbo_antilag_drive);
        self.omega_turbo = (self.omega_turbo + turbo_shaft_accel(drive, self.omega_turbo, c.turbo_drag_coef, c.turbo_inertia) * h).max(0.0);
        self.boost = boost_fraction(self.omega_turbo, c.turbo_omega_ref);
        let shifting = self.shift_timer > 0.0;
        if self.boost > BOV_BOOST_THRESHOLD {
            let lifted = self.bov_armed && throttle_in <= BOV_CLOSED_THROTTLE;
            let shift_began = shifting && !self.prev_shifting;
            self.bov_event |= lifted || shift_began;
        }
        self.antilag_active = c.turbo_antilag && throttle_in <= 0.05 && self.boost > 0.05;
        self.bov_armed = throttle_in > BOV_OPEN_THROTTLE || (self.bov_armed && throttle_in > BOV_CLOSED_THROTTLE);
        self.prev_shifting = shifting;
    }

    pub fn boost_reading(&self) -> f64 {
        self.boost.max(self.sc_boost)
    }

    pub fn snapshot(&self) -> Value {
        json!({
            "omega": self.omega, "gear": self.gear, "auto": self.auto, "shift_timer": self.shift_timer,
            "throttle": self.throttle, "_torque_ramp": self.torque_ramp, "limiting": self.limiting,
            "_limiter_timer": self.limiter_timer,
            "fuel_cut": self.fuel_cut, "killed": self.killed, "omega_turbo": self.omega_turbo,
            "boost": self.boost, "bov_event": self.bov_event, "antilag_active": self.antilag_active,
            "sc_boost": self.sc_boost, "nitrous_charge": self.nitrous_charge,
            "nitrous_active": self.nitrous_active, "nitrous_delivering": self.nitrous_delivering,
            "nitrous_event": self.nitrous_event, "nitrous_emptied": self.nitrous_emptied,
            "_prev_nitrous": self.prev_nitrous, "_bov_armed": self.bov_armed,
            "_prev_shifting": self.prev_shifting, "misfire_level": self.misfire_level,
            "_misfire_timer": self.misfire_timer, "rev_limit_scale": self.rev_limit_scale,
            "misfire_count": self.misfire_count, "limiter_cut_count": self.limiter_cut_count,
            "rng_state": self.rng.state() as i64,
        })
    }

    pub fn restore(&mut self, s: &Value) {
        let f = |k: &str| s[k].as_f64().unwrap_or(0.0);
        let b = |k: &str| s[k].as_bool().unwrap_or(false);
        let i = |k: &str| s[k].as_i64().unwrap_or(0);
        self.omega = f("omega");
        self.gear = (i("gear") as i32).clamp(-1, self.config.gear_ratios.len() as i32);
        self.auto = b("auto");
        self.shift_timer = f("shift_timer");
        self.throttle = f("throttle");
        self.torque_ramp = f("_torque_ramp");
        self.limiting = b("limiting");
        self.limiter_timer = f("_limiter_timer");
        self.fuel_cut = b("fuel_cut");
        self.killed = b("killed");
        self.omega_turbo = f("omega_turbo");
        self.boost = f("boost");
        self.bov_event = b("bov_event");
        self.antilag_active = b("antilag_active");
        self.sc_boost = f("sc_boost");
        self.nitrous_charge = f("nitrous_charge");
        self.nitrous_active = b("nitrous_active");
        self.nitrous_delivering = b("nitrous_delivering");
        self.nitrous_event = b("nitrous_event");
        self.nitrous_emptied = b("nitrous_emptied");
        self.prev_nitrous = b("_prev_nitrous");
        self.bov_armed = b("_bov_armed");
        self.prev_shifting = b("_prev_shifting");
        self.misfire_level = f("misfire_level");
        self.misfire_timer = f("_misfire_timer");
        self.misfire_count = i("misfire_count");
        self.limiter_cut_count = i("limiter_cut_count");
        self.rng.set_state(i("rng_state") as u64);
        self.set_rev_limit_scale(s["rev_limit_scale"].as_f64().unwrap_or(1.0));
    }
}

pub fn misfire_rate(level: f64, load_frac: f64, rate_max: f64, bias: f64) -> f64 {
    if level <= 0.0 {
        return 0.0;
    }
    let load_factor = bias + (1.0 - bias) * load_frac.clamp(0.0, 1.0);
    rate_max * level.clamp(0.0, 1.0) * load_factor
}

pub fn boost_fraction(turbo_omega: f64, omega_ref: f64) -> f64 {
    if omega_ref <= 0.0 {
        return 0.0;
    }
    let r = turbo_omega / omega_ref;
    (r * r).clamp(0.0, 1.0)
}

pub fn torque_fraction(at_rpm: f64, peak_rpm: f64, redline_rpm: f64) -> f64 {
    if at_rpm >= redline_rpm {
        return 0.0;
    }
    if at_rpm <= peak_rpm {
        return lerpf(0.7, 1.0, at_rpm / peak_rpm);
    }
    lerpf(1.0, 0.7, (at_rpm - peak_rpm) / (redline_rpm - peak_rpm))
}

pub fn peak_power_share(peak_rpm: f64, redline_rpm: f64) -> f64 {
    const STEPS: usize = 200;
    if redline_rpm <= 0.0 {
        return 0.0;
    }
    (0..STEPS).map(|i| redline_rpm * i as f64 / STEPS as f64).map(|r| torque_fraction(r, peak_rpm, redline_rpm) * r).fold(0.0, f64::max) / redline_rpm
}

pub fn boost_torque_factor(boost_frac: f64, gain: f64, response: f64) -> f64 {
    1.0 + boost_frac.clamp(0.0, 1.0).powf(response.max(0.0)) * gain
}

pub fn supercharger_boost_fraction(engine_rpm: f64, rpm_ref: f64) -> f64 {
    if rpm_ref <= 0.0 {
        return 0.0;
    }
    (engine_rpm / rpm_ref).clamp(0.0, 1.0)
}

pub fn supercharger_parasitic(engine_rpm: f64, coef: f64) -> f64 {
    coef * engine_rpm.max(0.0) / 1000.0
}

pub fn turbo_exhaust_drive(engine_rpm: f64, throttle_in: f64, drive_gain: f64, antilag: bool, antilag_drive: f64) -> f64 {
    let drive = drive_gain * throttle_in.clamp(0.0, 1.0) * engine_rpm.max(0.0);
    if antilag {
        drive.max(antilag_drive)
    } else {
        drive
    }
}

pub fn turbo_shaft_accel(exhaust_drive: f64, turbo_omega: f64, drag_coef: f64, inertia: f64) -> f64 {
    (exhaust_drive - drag_coef * turbo_omega * turbo_omega) / inertia.max(1.0e-9)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> EngineConfig {
        EngineConfig {
            idle_rpm: 1000.0,
            redline_rpm: 7000.0,
            peak_torque: 300.0,
            peak_torque_rpm: 4000.0,
            gear_ratios: vec![3.5, 2.2, 1.5, 1.1, 0.8],
            final_drive: 3.7,
            reverse_ratio: 3.2,
            wheel_radius: 0.32,
            shift_time: 0.2,
            shift_hysteresis: 0.1,
            upshift_redline_fraction: 0.8,
            engine_inertia: 0.2,
            axle_inertia: 2.0,
            engine_friction_base: 15.0,
            engine_friction_slope: 2.0,
            rev_limiter_cut_time: 0.07,
            damage_misfire_rate_max: 8.0,
            damage_misfire_load_bias: 0.4,
            ..EngineConfig::default()
        }
    }

    fn engine() -> Engine {
        let mut e = Engine::new(cfg());
        e.rng.seed(1);
        e
    }

    fn count_misfires(e: &mut Engine, steps: usize) -> usize {
        e.throttle = 1.0;
        e.omega = e.redline_omega() * 0.5;
        (0..steps).filter(|_| e.update_misfire(0.001)).count()
    }

    #[test]
    fn pcg_reseed_and_state_round_trip_reproduce() {
        let mut a = Rng::new(1);
        let first: Vec<f32> = (0..4).map(|_| a.randf()).collect();
        let mut b = Rng::new(1);
        assert_eq!(first, (0..4).map(|_| b.randf()).collect::<Vec<_>>());
        let st = b.state();
        let next = b.randf();
        let mut c = Rng::new(99);
        c.set_state(st);
        assert_eq!(c.randf(), next);
        assert!(first.iter().all(|x| (0.0..=1.0).contains(x)));
    }

    #[test]
    fn killed_engine_delivers_nothing_spins_down_and_reset_revives() {
        let mut e = engine();
        e.gear = 1;
        e.omega = e.redline_omega() * 0.5;
        e.killed = true;
        for _ in 0..5000 {
            assert_eq!(e.step(0.001, 1.0, 50.0, false), 0.0);
        }
        assert_eq!(e.rpm(), 0.0);
        assert_eq!(e.throttle, 0.0);
        e.reset();
        assert!(!e.killed);
        assert!(e.step(0.001, 1.0, 0.0, false) > 0.0);
    }

    #[test]
    fn rev_limiter_bounces_just_under_the_redline_in_neutral() {
        let mut e = engine();
        e.gear = 0;
        e.omega = e.redline_omega() - 5.0;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for i in 0..3000 {
            e.step(0.001, 1.0, 0.0, false);
            if i > 200 {
                lo = lo.min(e.omega);
                hi = hi.max(e.omega);
            }
        }
        assert!(hi < e.redline_omega() * 1.03);
        assert!(lo < e.redline_omega());
        assert!(lo > e.redline_omega() * 0.8);
        assert!(e.limiter_cut_count > 3);
    }

    #[test]
    fn a_limiter_cut_lasts_its_set_time_however_slowly_the_revs_fall() {
        let mut e = engine();
        e.omega = e.redline_omega();
        assert!(e.update_limiter(0.001));
        e.omega = e.redline_omega() - 0.001;
        let ticks = (0..5000).take_while(|_| e.update_limiter(0.001)).count() as f64;
        assert!((ticks * 0.001 - e.config.rev_limiter_cut_time).abs() < 0.003);
    }

    #[test]
    fn a_limiter_cut_holds_while_the_wheels_keep_the_engine_past_the_redline() {
        let mut e = engine();
        e.omega = e.redline_omega() * 1.01;
        assert!((0..5000).all(|_| e.update_limiter(0.001)));
        assert_eq!(e.limiter_cut_count, 1);
        e.omega = e.redline_omega() * 0.99;
        assert!(!e.update_limiter(0.001));
    }

    #[test]
    fn a_limiter_cut_resumes_from_a_snapshot_with_the_same_time_left() {
        let mut a = engine();
        a.omega = a.redline_omega();
        a.update_limiter(0.001);
        a.omega *= 0.99;
        (0..10).for_each(|_| assert!(a.update_limiter(0.001)));
        let mut b = engine();
        b.restore(&a.snapshot());
        let left = |e: &mut Engine| (0..5000).take_while(|_| e.update_limiter(0.001)).count();
        assert_eq!(left(&mut a), left(&mut b));
    }

    #[test]
    fn limiter_cut_count_counts_onsets_not_ticks_and_survives_reset() {
        let mut e = engine();
        e.gear = 0;
        e.omega = e.redline_omega() - 5.0;
        for _ in 0..5000 {
            if e.limiting {
                break;
            }
            e.step(0.001, 1.0, 0.0, false);
        }
        assert!(e.limiting);
        let first = e.limiter_cut_count;
        assert_eq!(first, 1);
        for _ in 0..5 {
            if !e.limiting {
                break;
            }
            e.step(1.0e-6, 1.0, 0.0, false);
        }
        assert_eq!(e.limiter_cut_count, first);
        for _ in 0..3000 {
            e.step(0.001, 1.0, 0.0, false);
        }
        assert!(e.limiter_cut_count > first);
        let before = e.limiter_cut_count;
        e.reset();
        assert!(e.limiter_cut_count >= before);
    }

    #[test]
    fn misfire_rate_zero_when_healthy_and_rises_with_load() {
        assert_eq!(misfire_rate(0.0, 1.0, 9.0, 0.5), 0.0);
        let idle = misfire_rate(1.0, 0.0, 10.0, 0.5);
        let loaded = misfire_rate(1.0, 1.0, 10.0, 0.5);
        assert!(idle > 0.0);
        assert!(loaded > idle);
    }

    #[test]
    fn healthy_engine_never_cuts() {
        let mut e = engine();
        assert_eq!(count_misfires(&mut e, 3000), 0);
        assert_eq!(e.misfire_count, 0);
    }

    #[test]
    fn damaged_engine_cuts_intermittently_and_counts_onsets() {
        let mut e = engine();
        e.misfire_level = 1.0;
        let cuts = count_misfires(&mut e, 3000);
        assert!(cuts > 0 && cuts < 3000);
        assert!(e.misfire_count > 0);
        assert!(e.misfire_count as usize <= cuts);
    }

    #[test]
    fn misfire_kills_crank_torque() {
        let mut e = engine();
        e.gear = 0;
        e.omega = e.idle_omega() + 50.0;
        let before_fire = e.omega;
        e.step(0.01, 1.0, 0.0, false);
        assert!(e.omega > before_fire);
        e.misfire_level = 1.0;
        e.misfire_timer = 1.0;
        e.torque_ramp = 0.0;
        let before_cut = e.omega;
        e.step(0.01, 1.0, 0.0, false);
        assert!(e.fuel_cut);
        assert!(e.omega < before_cut);
    }

    #[test]
    fn shift_up_speeds_increase_and_stay_below_redline_speed() {
        let e = engine();
        let c = cfg();
        let n = c.gear_ratios.len();
        assert_eq!(e.shift_up_speeds.len(), n);
        assert!(e.shift_up_speeds[n - 1].is_infinite());
        for g in 1..n {
            let v = e.shift_up_speeds[g - 1];
            assert!(v > 0.0);
            if g >= 2 {
                assert!(v > e.shift_up_speeds[g - 2]);
            }
            let gr = c.gear_ratios[g - 1] * c.final_drive;
            assert!(v < e.redline_omega() / gr * c.wheel_radius);
        }
    }

    #[test]
    fn rev_limit_scale_lowers_redline_and_shift_points_and_is_clamped() {
        let mut e = engine();
        let full = e.redline_omega();
        let before = e.shift_up_speeds.clone();
        e.set_rev_limit_scale(0.6);
        assert!(e.redline_omega() < full);
        for (b, a) in before.iter().zip(&e.shift_up_speeds) {
            if b.is_infinite() {
                assert!(a.is_infinite());
            } else {
                assert!(a < b);
            }
        }
        e.set_rev_limit_scale(1.0);
        assert!((e.redline_omega() - full).abs() < 1e-6);
        e.set_rev_limit_scale(5.0);
        assert!((e.redline_omega() - full).abs() < 1e-6);
        e.set_rev_limit_scale(0.0);
        assert!(e.redline_omega() >= e.idle_omega() * MIN_REDLINE_IDLE_RATIO - 1e-6);
        assert!(e.redline_omega() > e.idle_omega());
    }

    #[test]
    fn auto_box_upshifts_past_shift_point_but_not_on_wheelspin_revs() {
        let mut e = engine();
        e.auto = true;
        e.omega = e.redline_omega();
        e.update_auto(1.0, 0.0);
        assert_eq!(e.gear, 1);
        e.set_rev_limit_scale(0.6);
        e.update_auto(1.0, e.shift_up_speeds[0] + 1.0);
        assert_eq!(e.gear, 2);
    }

    #[test]
    fn manual_shift_walks_reverse_neutral_first_and_starts_the_shift_timer() {
        let mut e = engine();
        e.request_shift(-1);
        assert_eq!(e.gear, 0);
        assert!(e.shift_timer > 0.0);
        e.request_shift(-1);
        assert_eq!(e.gear, 0);
        e.shift_timer = 0.0;
        e.request_shift(-1);
        assert_eq!(e.gear, -1);
        e.shift_timer = 0.0;
        e.request_shift(-1);
        assert_eq!(e.gear, -1);
        assert!(e.ratio() < 0.0);
    }

    #[test]
    fn a_pressed_clutch_pedal_cuts_the_drive_and_a_half_pressed_one_slips() {
        let drive = |pedal: f64| {
            let mut e = engine();
            e.auto = false;
            e.gear = 1;
            e.shift_timer = 0.0;
            e.omega = e.redline_omega() * 0.6;
            e.clutch_pedal = pedal;
            let c = e.config.clone();
            let speed = 5.0;
            e.step(1.0 / 240.0, 1.0, speed / c.wheel_radius, false)
        };
        let (open, half, shut) = (drive(0.0), drive(0.9), drive(1.0));
        assert_eq!(shut, 0.0, "a flat clutch pedal sends nothing to the wheels");
        assert!(open.abs() > half.abs() && half.abs() > 0.0, "a half pedal passes less than none");
    }

    #[test]
    fn reverse_needs_a_near_standstill_and_first_needs_the_car_not_rolling_backwards() {
        let mut e = engine();
        assert!(!e.select_reverse(100.0));
        assert!(e.select_reverse(0.0));
        assert!(!e.select_forward(-100.0));
        assert!(e.select_forward(0.0));
        e.gear = -1;
        assert!(e.select_forward(100.0));
    }

    #[test]
    fn a_lift_feeds_the_flywheel_into_a_slower_driveline() {
        let mut e = engine();
        let c = cfg();
        e.gear = c.gear_ratios.len() as i32;
        let input_omega = e.idle_omega() * 1.5;
        let driveline = input_omega / e.ratio();
        assert!(driveline.abs() * c.wheel_radius > c.clutch_engage_speed);
        e.omega = e.redline_omega() * 0.5;
        let mut delivered = 0.0;
        for _ in 0..96 {
            delivered += e.step(1.0 / 480.0, 0.0, driveline, false);
        }
        assert!(delivered > 0.0);
        assert!((e.omega - input_omega).abs() < input_omega * 0.1);
        assert!(e.omega >= e.idle_omega());
    }

    #[test]
    fn engine_braking_grows_with_rpm() {
        let mut e = engine();
        e.gear = 0;
        e.omega = e.redline_omega() * 0.4;
        let lo = e.omega;
        e.step(0.001, 0.0, 0.0, false);
        let drop_lo = lo - e.omega;
        e.omega = e.redline_omega() * 0.9;
        let hi = e.omega;
        e.step(0.001, 0.0, 0.0, false);
        let drop_hi = hi - e.omega;
        assert!(drop_lo > 0.0);
        assert!(drop_hi > drop_lo);
    }

    #[test]
    fn handbrake_declutch_lets_the_engine_rev_and_sends_no_wheel_torque() {
        let mut e = engine();
        e.omega = e.idle_omega();
        for _ in 0..500 {
            e.step(0.001, 1.0, 0.0, false);
        }
        let engaged_rpm = e.rpm();
        e.omega = e.idle_omega();
        let mut wheel = 1.0;
        for _ in 0..500 {
            wheel = e.step(0.001, 1.0, 0.0, true);
        }
        assert!(e.rpm() > engaged_rpm + 1000.0);
        assert!(wheel.abs() < 1e-4);
    }

    #[test]
    fn lifting_off_is_throttle_position_only() {
        assert!(Engine::is_lifting_off(0.0));
        assert!(!Engine::is_lifting_off(1.0));
        assert!(!Engine::is_lifting_off(0.5));
    }

    #[test]
    fn limiter_releases_through_friction_under_a_sustained_cut() {
        let mut e = engine();
        e.gear = 0;
        e.omega = e.redline_omega() - 5.0;
        for _ in 0..5000 {
            if e.limiting {
                break;
            }
            e.step(0.001, 1.0, 0.0, false);
        }
        assert!(e.limiting);
        e.torque_ramp = 0.0;
        let before = e.omega;
        e.step(0.001, 1.0, 0.0, false);
        assert!(e.limiting);
        assert!(e.omega < before);
        let released = (0..20000).any(|_| {
            e.step(0.001, 1.0, 0.0, false);
            !e.limiting
        });
        assert!(released);
    }

    #[test]
    fn a_fuel_cut_at_wide_open_throttle_still_drags_the_revs_down() {
        let mut e = engine();
        e.gear = 0;
        let start = e.redline_omega() * 0.85;
        e.omega = start;
        e.step(0.001, 0.0, 0.0, false);
        assert!(start - e.omega > 0.0);
        e.omega = start;
        e.misfire_level = 1.0;
        e.misfire_timer = 0.01;
        e.torque_ramp = 0.0;
        e.step(0.001, 1.0, 0.0, false);
        assert!(start - e.omega > 0.0);
    }

    #[test]
    fn turbo_spools_with_throttle_and_bleeds_without_it() {
        let mut e = Engine::new(EngineConfig { turbo_enabled: true, turbo_boost_gain: 0.5, ..cfg() });
        e.gear = 0;
        e.omega = e.redline_omega() * 0.6;
        for _ in 0..4000 {
            e.omega = e.redline_omega() * 0.6;
            e.step(0.001, 1.0, 0.0, false);
        }
        assert!(e.boost > 0.0 && e.boost <= 1.0);
        let spooled = e.omega_turbo;
        for _ in 0..4000 {
            e.omega = e.redline_omega() * 0.6;
            e.step(0.001, 0.0, 0.0, false);
        }
        assert!(e.omega_turbo < spooled);
        assert!(e.bov_event);
    }

    #[test]
    fn a_trigger_eased_shut_blows_off_once_like_a_snapped_one() {
        let blow_offs = |pedal: &[f64]| {
            let mut e = Engine::new(EngineConfig { turbo_enabled: true, turbo_boost_gain: 0.5, ..cfg() });
            e.gear = 0;
            e.omega_turbo = e.config.turbo_omega_ref;
            pedal
                .iter()
                .filter(|&&throttle| {
                    e.step(1.0 / 60.0, throttle, 0.0, false);
                    std::mem::take(&mut e.bov_event)
                })
                .count()
        };
        assert_eq!(blow_offs(&[1.0, 0.0, 0.0]), 1);
        assert_eq!(blow_offs(&[1.0, 0.5, 0.08, 0.0, 0.0]), 1);
        assert_eq!(blow_offs(&[1.0, 0.08, 0.07, 0.08]), 0);
        assert_eq!(blow_offs(&[0.0, 0.08, 0.0]), 0);
    }

    #[test]
    fn nitrous_drains_only_while_combusting_and_refills_on_reset() {
        let mut e = Engine::new(EngineConfig { nitrous_boost_gain: 0.3, nitrous_tank_seconds: 2.0, ..cfg() });
        e.gear = 0;
        e.nitrous_active = true;
        e.step(0.1, 0.0, 0.0, false);
        assert_eq!(e.nitrous_charge, 2.0);
        e.omega = e.idle_omega() + 10.0;
        e.step(0.1, 1.0, 0.0, false);
        assert!(e.nitrous_delivering && e.nitrous_event);
        assert!(e.nitrous_charge < 2.0);
        e.reset();
        assert_eq!(e.nitrous_charge, 2.0);
        assert!(e.nitrous_fraction() > 0.99);
    }

    #[test]
    fn unlimited_nitrous_never_drains() {
        let mut e = Engine::new(EngineConfig { nitrous_boost_gain: 0.3, nitrous_tank_seconds: 2.0, nitrous_unlimited: true, ..cfg() });
        e.gear = 0;
        e.nitrous_active = true;
        for _ in 0..50 {
            e.omega = e.idle_omega() + 10.0;
            e.step(0.1, 1.0, 0.0, false);
        }
        assert!(e.nitrous_delivering);
        assert_eq!(e.nitrous_charge, 2.0);
        assert!(!e.nitrous_emptied);
    }

    #[test]
    fn a_killed_engine_reports_no_nitrous_event_or_empty_tank() {
        let mut e = Engine::new(EngineConfig { nitrous_boost_gain: 0.3, nitrous_tank_seconds: 2.0, ..cfg() });
        e.gear = 0;
        e.nitrous_active = true;
        e.omega = e.idle_omega() + 10.0;
        e.step(0.1, 1.0, 0.0, false);
        assert!(e.nitrous_event);
        e.killed = true;
        e.step(0.1, 1.0, 0.0, false);
        assert!(!e.nitrous_event);
        assert!(!e.nitrous_emptied);
        assert!(!e.nitrous_delivering);
    }

    #[test]
    fn snapshot_restore_round_trips_including_rng_state() {
        let mut e = engine();
        e.misfire_level = 1.0;
        e.set_rev_limit_scale(0.7);
        for _ in 0..500 {
            e.step(0.001, 1.0, 5.0, false);
        }
        let snap = e.snapshot();
        let mut f = Engine::new(cfg());
        f.restore(&snap);
        assert_eq!(f.snapshot(), snap);
        assert_eq!(f.shift_up_speeds, e.shift_up_speeds);
        for _ in 0..100 {
            assert_eq!(e.step(0.001, 1.0, 5.0, false), f.step(0.001, 1.0, 5.0, false));
        }
    }

    #[test]
    fn restore_clamps_a_gear_the_current_gearbox_does_not_have() {
        let e = engine();
        let mut snap = e.snapshot();
        snap["gear"] = json!(e.config.gear_ratios.len() as i64 + 3);
        let mut f = Engine::new(cfg());
        f.restore(&snap);
        assert_eq!(f.gear, e.config.gear_ratios.len() as i32);
        assert!(f.ratio().is_finite());
    }

    #[test]
    fn restore_reads_a_negative_i64_rng_state_as_u64() {
        let mut e = engine();
        let mut snap = e.snapshot();
        snap["rng_state"] = json!(-8118860953540874668i64);
        e.restore(&snap);
        assert_eq!(e.rng.state(), (-8118860953540874668i64) as u64);
        assert_eq!(e.snapshot()["rng_state"], snap["rng_state"]);
    }
}
