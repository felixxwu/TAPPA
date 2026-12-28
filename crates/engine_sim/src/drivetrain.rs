//! The drivetrain without a physics world: wheel spin, ABS and the combined-slip tyre forces, from chassis and wheel state in to forces out.

use crate::config::EngineConfig;
use crate::engine::Engine;
use crate::surface::{surface_tire_params, Surface, SurfaceParams};
use crate::tire::{grip_curve, grip_fraction, load_factor, low_speed_grip_boost, peak_slip_scale};
use gdcompat::{clampf, move_toward, Transform3D, Vec3};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, TAU};

pub const SPIN_SUBSTEPS: usize = 8;
const YAW_SEARCH_STEPS: f64 = 12.0;
const YAW_SEARCH_NARROWINGS: usize = 6;
const YAW_SEARCH_HALVINGS: usize = 14;
const YAW_REACH: f64 = 0.98;
const SLIP_SETTLE_S: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveMode {
    Rwd,
    Awd,
    Fwd,
}

impl DriveMode {
    pub fn from_index(i: i64) -> Self {
        match i {
            1 => DriveMode::Awd,
            2 => DriveMode::Fwd,
            _ => DriveMode::Rwd,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum AbsGroup {
    Rear,
    Front,
    All,
}

#[derive(Clone, Debug, Default)]
pub struct DrivetrainConfig {
    pub wheel_radius: f64,
    pub wheel_friction_slip_front: f64,
    pub wheel_friction_slip_rear: f64,
    pub wheel_width_front: f64,
    pub wheel_width_rear: f64,
    pub tire_ref_pressure: f64,
    pub tire_load_sensitivity: f64,
    pub tire_stiffness_load_exponent: f64,
    pub brake_torque: f64,
    pub brake_bias_front: f64,
    pub brake_grip_mult: f64,
    pub handbrake_torque: f64,
    pub axle_inertia: f64,
    pub diff_lock_axle: f64,
    pub diff_lock_center: f64,
    pub diff_preload_nm: f64,
    pub diff_center_split_front: f64,
    pub abs_enabled: bool,
    pub abs_min_speed: f64,
    pub abs_slip_margin: f64,
    pub abs_release_ratio: f64,
    pub traction_ellipse_ratio: f64,
    pub tire_norm_floor: f64,
    pub camber: crate::geometry::CamberTyre,
    pub low_speed_grip_boost_kmh: f64,
    pub low_speed_grip_boost_max: f64,
    pub low_speed_grip_boost_rev_start: f64,
    pub wheel_roll_influence: f64,
    pub tire_slip_peak: f64,
    pub sliding_grip_ratio: f64,
    pub grass_grip: f64,
    pub gravel_grip: f64,
    pub tarmac_grip: f64,
    pub grass_slip_peak: f64,
    pub gravel_slip_peak: f64,
    pub tarmac_slip_peak: f64,
    pub grass_slide_ratio: f64,
    pub gravel_slide_ratio: f64,
    pub tarmac_slide_ratio: f64,
    pub tire_fall_span: f64,
    pub grass_fall_span: f64,
    pub gravel_fall_span: f64,
    pub ice_grip: f64,
    pub ice_slip_peak: f64,
    pub ice_slide_ratio: f64,
    pub ice_fall_span: f64,
    pub ice_noise_freq_per_m: f64,
    pub ice_noise_cutoff: f64,
    pub tarmac_fall_span: f64,
    pub tire_snow_grip_mult: f64,
    pub tire_tarmac_grip_mult: f64,
    pub weather: String,
    pub global_grip_mult: f64,
    pub deep_snow_depth_m: f64,
    pub weather_grip: BTreeMap<String, f64>,
}

impl DrivetrainConfig {
    pub fn from_json(config: &Value, weather_grip: &Value) -> Self {
        let f = |k: &str| crate::config::num(config, k);
        Self {
            wheel_radius: f("wheel_radius"),
            wheel_friction_slip_front: f("wheel_friction_slip_front"),
            wheel_friction_slip_rear: f("wheel_friction_slip_rear"),
            wheel_width_front: f("wheel_width_front"),
            wheel_width_rear: f("wheel_width_rear"),
            tire_ref_pressure: f("tire_ref_pressure"),
            tire_load_sensitivity: f("tire_load_sensitivity"),
            tire_stiffness_load_exponent: f("tire_stiffness_load_exponent"),
            brake_torque: f("brake_torque"),
            brake_bias_front: f("brake_bias_front"),
            brake_grip_mult: f("brake_grip_mult"),
            handbrake_torque: f("handbrake_torque"),
            axle_inertia: f("axle_inertia"),
            diff_lock_axle: f("diff_lock_axle"),
            diff_lock_center: f("diff_lock_center"),
            diff_preload_nm: f("diff_preload_nm"),
            diff_center_split_front: f("diff_center_split_front"),
            abs_enabled: config["abs_enabled"].as_bool().expect("config.abs_enabled is not a bool"),
            abs_min_speed: f("abs_min_speed"),
            abs_slip_margin: f("abs_slip_margin"),
            abs_release_ratio: f("abs_release_ratio"),
            traction_ellipse_ratio: f("traction_ellipse_ratio"),
            tire_norm_floor: f("tire_norm_floor"),
            camber: crate::geometry::CamberTyre::from_json(config),
            low_speed_grip_boost_kmh: f("low_speed_grip_boost_kmh"),
            low_speed_grip_boost_max: f("low_speed_grip_boost_max"),
            low_speed_grip_boost_rev_start: f("low_speed_grip_boost_rev_start"),
            wheel_roll_influence: f("wheel_roll_influence"),
            tire_slip_peak: f("tire_slip_peak"),
            sliding_grip_ratio: f("sliding_grip_ratio"),
            grass_grip: f("grass_grip"),
            gravel_grip: f("gravel_grip"),
            tarmac_grip: f("tarmac_grip"),
            grass_slip_peak: f("grass_slip_peak"),
            gravel_slip_peak: f("gravel_slip_peak"),
            tarmac_slip_peak: f("tarmac_slip_peak"),
            grass_slide_ratio: f("grass_slide_ratio"),
            gravel_slide_ratio: f("gravel_slide_ratio"),
            tarmac_slide_ratio: f("tarmac_slide_ratio"),
            tire_fall_span: f("tire_fall_span"),
            grass_fall_span: f("grass_fall_span"),
            gravel_fall_span: f("gravel_fall_span"),
            ice_grip: f("ice_grip"),
            ice_slip_peak: f("ice_slip_peak"),
            ice_slide_ratio: f("ice_slide_ratio"),
            ice_fall_span: f("ice_fall_span"),
            ice_noise_freq_per_m: f("ice_noise_freq_per_m"),
            ice_noise_cutoff: f("ice_noise_cutoff"),
            tarmac_fall_span: f("tarmac_fall_span"),
            tire_snow_grip_mult: f("tire_snow_grip_mult"),
            tire_tarmac_grip_mult: f("tire_tarmac_grip_mult"),
            weather: config["weather"].as_str().unwrap_or("dry").to_string(),
            global_grip_mult: f("global_grip_mult"),
            deep_snow_depth_m: f("deep_snow_depth_m"),
            weather_grip: weather_grip
                .as_object()
                .map(|m| m.iter().filter_map(|(k, v)| v.as_f64().map(|v| (k.clone(), v))).collect())
                .unwrap_or_default(),
        }
    }

    fn weather_mu(&self, id: &str) -> f64 {
        self.weather_grip.get(id).copied().unwrap_or(1.0)
    }
}

#[derive(Clone, Debug)]
pub struct WheelSpec {
    pub name: String,
    pub use_as_traction: bool,
    pub use_as_steering: bool,
    pub hardpoint: Vec3,
    pub down: Vec3,
    pub wheel_radius: f64,
    pub rest_length: f64,
    pub suspension_stiffness: f64,
    pub damping_compression: f64,
    pub damping_relaxation: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WheelIn {
    pub in_contact: bool,
    pub contact_point: Vec3,
    pub contact_normal: Vec3,
    pub steering: f32,
    pub lean: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Chassis {
    pub transform: Transform3D,
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
    pub mass: f64,
    pub sprung_mass: f64,
}

impl Chassis {
    pub fn velocity_at(&self, point: Vec3) -> Vec3 {
        self.linear_velocity + self.angular_velocity.cross(point - self.transform.origin)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Controls {
    pub throttle: f64,
    pub brake: f64,
    pub handbrake: bool,
    pub declutch: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WheelContact {
    pub live: bool,
    pub cp: Vec3,
    pub fwd: Vec3,
    pub side: Vec3,
    pub v_long: f64,
    pub s_lat: f64,
    pub n_force: f64,
    pub slip_peak: f64,
    pub slide_ratio: f64,
    pub fall_span: f64,
    pub mu: f64,
    pub impulse_long: f64,
    pub impulse_lat: f64,
    pub v_ref: f64,
    pub slip_lat_norm: f64,
    pub slip_angle: f64,
    pub slip_use: f64,
    pub lean: f64,
    pub slip_long_norm: f64,
    pub steady_slip: f64,
    pub force_n: f64,
    pub road_weight: f64,
    pub tarmac_weight: f64,
    pub ice_weight: f64,
    pub abs_active: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DriveOut {
    pub forces: Vec<(Vec3, Vec3)>,
}

#[derive(Clone, Copy, Debug)]
pub enum YawWant {
    Torque(f64),
    Share(f64),
}

#[derive(Clone, Copy, Debug)]
pub struct FrontAim {
    pub turn: f64,
    pub torque: f64,
}

#[derive(Clone, Debug, Default)]
pub struct FrontAxleState {
    pub in_contact: bool,
    pub slip_angle: f64,
    pub slip_lat_norm: f64,
    pub slip_long_norm: f64,
    pub slip_peak: f64,
    pub v_long: f64,
    pub lat_used: f64,
    pub long_used: f64,
    pub road_weight: f64,
    pub tarmac_weight: f64,
    pub abs_active: bool,
}

#[derive(Clone, Debug)]
pub struct Drivetrain {
    pub cfg: DrivetrainConfig,
    pub engine: Engine,
    pub drive_mode: DriveMode,
    pub specs: Vec<WheelSpec>,
    pub rear_omega: f64,
    pub wheel_w: Vec<f64>,
    pub spin_angle: Vec<f64>,
    pub contacts: Vec<WheelContact>,
    live: Vec<usize>,
    weather_mu: f64,
    weather_mu_id: String,
    weather_mu_global: f64,
    braking: bool,
    burnout: bool,
    pub out: DriveOut,
    scratch: Scratch,
}

#[derive(Clone, Debug, Default)]
struct Scratch {
    fronts: Vec<usize>,
    rears: Vec<usize>,
    react: Vec<f64>,
}

impl Drivetrain {
    pub fn abs_light(&self) -> Option<bool> {
        self.cfg.abs_enabled.then(|| self.contacts.iter().any(|c| c.abs_active))
    }

    pub fn new(cfg: DrivetrainConfig, engine_cfg: EngineConfig, drive_mode: DriveMode, specs: Vec<WheelSpec>) -> Self {
        let n = specs.len();
        Self {
            cfg,
            engine: Engine::new(engine_cfg),
            drive_mode,
            rear_omega: 0.0,
            wheel_w: vec![0.0; n],
            spin_angle: vec![0.0; n],
            contacts: vec![WheelContact::default(); n],
            live: Vec::with_capacity(n),
            specs,
            weather_mu: 1.0,
            weather_mu_id: String::new(),
            weather_mu_global: 1.0,
            braking: false,
            burnout: false,
            out: DriveOut::default(),
            scratch: Scratch::default(),
        }
    }

    fn front_indices(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.specs.len()).filter(|&i| !self.specs[i].use_as_traction)
    }

    pub fn snapshot(&self) -> Value {
        let (mut wheel, mut spin, mut abs_on, mut steady) = (Map::new(), Map::new(), Map::new(), Map::new());
        for (i, s) in self.specs.iter().enumerate() {
            wheel.insert(s.name.clone(), json!(self.wheel_w[i]));
            spin.insert(s.name.clone(), json!(self.spin_angle[i]));
            abs_on.insert(s.name.clone(), json!(self.contacts[i].abs_active));
            steady.insert(s.name.clone(), json!(self.contacts[i].steady_slip));
        }
        json!({
            "rear_omega": self.rear_omega, "wheel_omega": wheel, "spin_angle": spin, "abs_active": abs_on, "steady_slip": steady,
            "_weather_mu": self.weather_mu, "_weather_mu_id": self.weather_mu_id, "_weather_mu_global": self.weather_mu_global,
            "engine": self.engine.snapshot(),
        })
    }

    pub fn restore(&mut self, s: &Value) {
        self.rear_omega = s["rear_omega"].as_f64().unwrap_or(0.0);
        for i in 0..self.specs.len() {
            let name = &self.specs[i].name;
            self.wheel_w[i] = s["wheel_omega"][name].as_f64().or_else(|| s["front_omega"][name].as_f64()).unwrap_or(self.rear_omega);
            self.spin_angle[i] = s["spin_angle"][name].as_f64().unwrap_or(0.0);
            self.contacts[i].abs_active = s["abs_active"][name].as_bool().unwrap_or(false);
            self.contacts[i].steady_slip = s["steady_slip"][name].as_f64().unwrap_or(0.0);
        }
        self.weather_mu = s["_weather_mu"].as_f64().unwrap_or(1.0);
        self.weather_mu_id = s["_weather_mu_id"].as_str().unwrap_or("").to_string();
        self.weather_mu_global = s["_weather_mu_global"].as_f64().unwrap_or(1.0);
        self.engine.restore(&s["engine"]);
    }

    pub fn reset(&mut self) {
        let Drivetrain {
            engine,
            rear_omega,
            wheel_w,
            contacts,
            live,
            braking,
            burnout,
            out,
            scratch: _,
            cfg: _,
            drive_mode: _,
            specs: _,
            spin_angle: _,
            weather_mu: _,
            weather_mu_id: _,
            weather_mu_global: _,
        } = self;
        engine.reset();
        *rear_omega = 0.0;
        wheel_w.fill(0.0);
        contacts.fill(WheelContact::default());
        live.clear();
        out.forces.clear();
        (*braking, *burnout) = (false, false);
    }

    pub fn step(&mut self, ch: &Chassis, wheels: &[WheelIn], surface: Option<&dyn Surface>, delta: f64, ctl: &Controls) -> &DriveOut {
        let r = self.cfg.wheel_radius;
        let n = self.specs.len();
        self.live.clear();
        for i in 0..n {
            self.contacts[i].live = false;
            self.contacts[i].force_n = 0.0;
            let w = &wheels[i];
            let n_force = self.wheel_normal_force(ch, i, w);
            if n_force <= 0.0 {
                self.contacts[i].abs_active = false;
                self.contacts[i].steady_slip = 0.0;
                continue;
            }
            let cp = w.contact_point;
            let fwd = self.wheel_forward(ch, w);
            let side = fwd.cross(w.contact_normal).normalized();
            let vel = ch.velocity_at(cp);
            let surf = self.surface_params(surface, cp);
            let steering = self.specs[i].use_as_steering;
            let (slip, width) = if steering {
                (self.cfg.wheel_friction_slip_front, self.cfg.wheel_width_front)
            } else {
                (self.cfg.wheel_friction_slip_rear, self.cfg.wheel_width_rear)
            };
            let mu = slip * surf.mu_mult * load_factor(self.cfg.tire_ref_pressure, self.cfg.tire_load_sensitivity, n_force, width);
            let c = &mut self.contacts[i];
            c.live = true;
            c.cp = cp;
            c.fwd = fwd;
            c.side = side;
            c.v_long = fwd.dot(vel) as f64;
            c.s_lat = -(side.dot(vel) as f64);
            c.n_force = n_force;
            c.slip_peak = surf.slip_peak * peak_slip_scale(self.cfg.tire_ref_pressure, self.cfg.tire_stiffness_load_exponent, n_force, width);
            c.slide_ratio = surf.slide_ratio;
            c.fall_span = surf.fall_span;
            c.road_weight = surf.road_weight;
            c.tarmac_weight = surf.tarmac_weight;
            c.ice_weight = surf.ice_weight;
            c.mu = mu;
            c.lean = w.lean as f64;
            c.impulse_long = 0.0;
            c.impulse_lat = 0.0;
            prime_contact_slip(&self.cfg, c);
            self.live.push(i);
        }

        let h = delta / SPIN_SUBSTEPS as f64;
        let total_brake = ctl.brake * self.cfg.brake_torque * 2.0;
        self.braking = ctl.brake > 0.0;
        self.burnout = self.braking && ctl.throttle > 0.0;
        let front_brake_foot = total_brake * self.cfg.brake_bias_front;
        let rear_brake_foot = total_brake * (1.0 - self.cfg.brake_bias_front);
        let rear_brake_hb = if ctl.handbrake { self.cfg.handbrake_torque } else { 0.0 };
        let Scratch { mut fronts, mut rears, mut react } = std::mem::take(&mut self.scratch);
        fronts.clear();
        fronts.extend(self.front_indices());
        rears.clear();
        rears.extend(self.rear_indices());
        let (front_n, rear_n) = (fronts.len().max(1) as f64, rears.len().max(1) as f64);
        let front_inertia = self.cfg.axle_inertia * 0.5;
        let rear_inertia = self.cfg.axle_inertia / rear_n;
        let (front_driven, rear_driven) = (self.drive_mode != DriveMode::Rwd, self.drive_mode != DriveMode::Fwd);
        let front_share = match self.drive_mode {
            DriveMode::Fwd => 1.0,
            DriveMode::Rwd => 0.0,
            DriveMode::Awd => self.cfg.diff_center_split_front.clamp(0.0, 1.0),
        };
        let centre_coupled = self.drive_mode == DriveMode::Awd && !ctl.handbrake;
        let release = 1.0 - self.cfg.abs_release_ratio;
        for _ in 0..SPIN_SUBSTEPS {
            react.clear();
            react.resize(n, 0.0);
            for k in 0..self.live.len() {
                let i = self.live[k];
                let f = self.tire_force(ch, i, self.omega_of(i) * r, h);
                self.contacts[i].impulse_long += f.0 as f64 * h;
                self.contacts[i].impulse_lat += f.1 as f64 * h;
                self.update_abs_active(i);
                react[i] = f.0 as f64 * r;
            }
            let (rear_abs_scale, front_abs_scale) = self.abs_release_scales(centre_coupled);
            let drive_torque = self.engine.step(h, ctl.throttle, self.driveline_omega(), ctl.declutch);
            let (t_front, t_rear) = (drive_torque * front_share, drive_torque * (1.0 - front_share));
            for &i in &rears {
                let share = if rear_driven { t_rear / rear_n } else { 0.0 };
                let abs = if rear_driven { rear_abs_scale } else if self.contacts[i].abs_active { release } else { 1.0 };
                let brake = (rear_brake_foot * abs + rear_brake_hb) / rear_n;
                let omega = self.wheel_w[i] + (share - react[i]) / rear_inertia * h;
                self.wheel_w[i] = move_toward(omega, 0.0, brake / rear_inertia * h);
            }
            for &i in &fronts {
                let share = if front_driven { t_front / front_n } else { 0.0 };
                let abs = if front_driven { front_abs_scale } else if self.contacts[i].abs_active { release } else { 1.0 };
                let omega = self.wheel_w[i] + (share - react[i]) / front_inertia * h;
                self.wheel_w[i] = move_toward(omega, 0.0, front_brake_foot * abs / front_n / front_inertia * h);
            }
            let (lock, preload) = (self.cfg.diff_lock_axle, self.cfg.diff_preload_nm);
            if rear_driven {
                couple_axle(&mut self.wheel_w, &rears, rear_inertia, lock, t_rear, preload, h);
            }
            if front_driven {
                couple_axle(&mut self.wheel_w, &fronts, front_inertia, lock, t_front, preload, h);
            }
            if centre_coupled {
                couple_centre(&mut self.wheel_w, &fronts, &rears, [front_inertia, rear_inertia], self.cfg.diff_lock_center, drive_torque, preload, h);
            }
        }
        self.rear_omega = avg_of(&self.wheel_w, rears.iter().copied());
        self.scratch = Scratch { fronts, rears, react };

        let up = ch.transform.basis.column(1);
        let settle = 1.0 - libm::exp(-delta / SLIP_SETTLE_S);
        self.out.forces.clear();
        for k in 0..self.live.len() {
            let i = self.live[k];
            let c = &mut self.contacts[i];
            let long_force = c.fwd * c.impulse_long as f32 / delta as f32;
            let lat_force = c.side * c.impulse_lat as f32 / delta as f32;
            c.steady_slip += (c.slip_long_norm - c.steady_slip) * settle;
            let offset = c.cp - ch.transform.origin;
            let vertical = up * up.dot(offset);
            let rolled_offset = (offset - vertical) + vertical * self.cfg.wheel_roll_influence as f32;
            self.out.forces.push((long_force, rolled_offset));
            self.out.forces.push((lat_force, rolled_offset));
            c.force_n = (long_force + lat_force).length() as f64;
        }
        for i in 0..n {
            self.spin_angle[i] = (self.spin_angle[i] + self.omega_of(i) * delta) % TAU;
        }
        &self.out
    }

    fn omega_of(&self, i: usize) -> f64 {
        self.wheel_w[i]
    }

    pub fn wheel_omega(&self, i: usize) -> f64 {
        self.omega_of(i)
    }

    pub fn is_wheel_driven(&self, i: usize) -> bool {
        match self.drive_mode {
            DriveMode::Awd => true,
            DriveMode::Fwd => !self.specs[i].use_as_traction,
            DriveMode::Rwd => self.specs[i].use_as_traction,
        }
    }

    pub fn driveline_omega(&self) -> f64 {
        avg_of(&self.wheel_w, (0..self.specs.len()).filter(|&i| self.is_wheel_driven(i)))
    }

    fn rear_indices(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.specs.len()).filter(|&i| self.specs[i].use_as_traction)
    }

    pub fn live_contacts(&self) -> &[usize] {
        &self.live
    }

    fn live_contact(&self, i: usize) -> Option<&WheelContact> {
        self.contacts[i].live.then(|| &self.contacts[i])
    }

    pub fn wheel_force_n(&self, i: usize) -> f64 {
        self.live_contact(i).map_or(0.0, |c| c.force_n)
    }

    pub fn wheel_grip_usage(&self, i: usize) -> f64 {
        self.live_contact(i).map_or(0.0, |c| c.slip_use)
    }

    pub fn wheel_long_grip_usage(&self, i: usize) -> f64 {
        self.live_contact(i).map_or(0.0, |c| grip_fraction(c.slip_long_norm.abs(), c.slip_peak))
    }

    pub fn drive_wheelspin_excess(&self) -> f64 {
        let mut worst = 0.0f64;
        for i in 0..self.specs.len() {
            if self.is_wheel_driven(i) {
                worst = worst.max(self.wheel_long_grip_usage(i) - 1.0);
            }
        }
        worst
    }

    pub fn grip_force(&self) -> f64 {
        self.live.iter().map(|&i| self.contacts[i].mu * self.contacts[i].n_force).sum()
    }

    fn front_yaw_torque(&self, turn: f64, com: Vec3, up: Vec3) -> f64 {
        let cfg = &self.cfg;
        let (sin, cos) = (libm::sin(turn), libm::cos(turn));
        let mut torque = 0.0;
        for &i in &self.live {
            if self.specs[i].use_as_traction {
                continue;
            }
            let c = &self.contacts[i];
            let v_side = c.s_lat * cos - c.v_long * sin;
            let thrust = if cfg.camber.uses_camber() { cfg.camber.thrust * c.lean } else { 0.0 };
            let (_, long, lat) = slip_push(cfg, c, c.steady_slip, v_side / c.v_ref + thrust);
            let fwd = c.fwd * cos as f32 - c.side * sin as f32;
            let side = c.side * cos as f32 + c.fwd * sin as f32;
            let push = fwd * (long / cfg.traction_ellipse_ratio as f32) + side * lat;
            torque += (c.cp - com).cross(push).dot(up) as f64 * c.mu * c.n_force;
        }
        torque
    }

    pub fn front_turn_for(&self, want: YawWant, com: Vec3, up: Vec3) -> FrontAim {
        let front = self.front_axle_state();
        let torque = |off_travel: f64| self.front_yaw_torque(front.slip_angle + off_travel, com, up);
        let forwards = if front.v_long < 0.0 { -1.0 } else { 1.0 };
        let strongest = |side: f64| {
            let angle = |k: f64| side * FRAC_PI_2 * (k / YAW_SEARCH_STEPS).powi(2);
            let pull = |k: f64| side * forwards * torque(angle(k));
            let mut best = (0.0, pull(0.0));
            for k in 1..=YAW_SEARCH_STEPS as usize {
                let p = pull(k as f64);
                if p > best.1 {
                    best = (k as f64, p);
                }
            }
            let (mut a, mut b) = ((best.0 - 1.0).max(0.0), (best.0 + 1.0).min(YAW_SEARCH_STEPS));
            for _ in 0..YAW_SEARCH_NARROWINGS {
                let (l, r) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
                if pull(l) < pull(r) { a = l } else { b = r }
            }
            angle((a + b) * 0.5)
        };
        let (mut right, mut left) = (strongest(-1.0), strongest(1.0));
        let (least, most) = (forwards * torque(right), forwards * torque(left));
        let wanted = match want {
            YawWant::Torque(t) => forwards * t,
            YawWant::Share(s) => {
                let rolling = forwards * torque(0.0);
                rolling + if s > 0.0 { s * (most - rolling) } else { -s * (least - rolling) }
            }
        };
        let spare = (most - least) * 0.5 * (1.0 - YAW_REACH);
        let reachable = clampf(wanted, least + spare, most - spare);
        for _ in 0..YAW_SEARCH_HALVINGS {
            let middle = (left + right) * 0.5;
            if forwards * torque(middle) < reachable { right = middle } else { left = middle }
        }
        FrontAim { turn: front.slip_angle + (left + right) * 0.5, torque: forwards * wanted }
    }

    pub fn front_axle_state(&self) -> FrontAxleState {
        let mut s = FrontAxleState::default();
        let mut weight = 0.0;
        for &i in &self.live {
            if self.specs[i].use_as_traction {
                continue;
            }
            let c = &self.contacts[i];
            let w = c.n_force;
            if w <= 0.0 {
                continue;
            }
            weight += w;
            s.slip_angle += c.slip_angle * w;
            s.slip_lat_norm += c.slip_lat_norm * w;
            s.slip_long_norm += c.slip_long_norm * w;
            s.slip_peak += c.slip_peak * w;
            s.v_long += c.v_long * w;
            s.road_weight += c.road_weight * w;
            s.tarmac_weight += c.tarmac_weight * w;
            s.abs_active |= c.abs_active;
        }
        s.in_contact = weight > 0.0;
        if weight > 0.0 {
            s.slip_angle /= weight;
            s.slip_lat_norm /= weight;
            s.slip_long_norm /= weight;
            s.slip_peak /= weight;
            s.v_long /= weight;
            s.road_weight /= weight;
            s.tarmac_weight /= weight;
            if s.slip_peak > 0.0 {
                let long_slip = (s.slip_long_norm * self.cfg.traction_ellipse_ratio).abs();
                s.lat_used = s.slip_lat_norm.abs() / s.slip_peak.max(long_slip);
                s.long_used = long_slip / s.slip_peak;
            }
        }
        s
    }

    fn update_abs_active(&mut self, i: usize) {
        let cfg = &self.cfg;
        let c = &mut self.contacts[i];
        let braking_slip = -c.slip_long_norm * c.v_long.signum();
        if !cfg.abs_enabled || !self.braking || c.v_ref < cfg.abs_min_speed || braking_slip <= 0.0 {
            c.abs_active = false;
            return;
        }
        let usage = grip_fraction(braking_slip, c.slip_peak);
        if usage > 1.0 + cfg.abs_slip_margin {
            c.abs_active = true;
        } else if usage < 1.0 - cfg.abs_slip_margin {
            c.abs_active = false;
        }
    }

    fn abs_release_scales(&self, centre_coupled: bool) -> (f64, f64) {
        let axles_turn_as_one = centre_coupled && self.cfg.diff_lock_center >= 1.0;
        if axles_turn_as_one {
            let all = self.abs_release_scale(AbsGroup::All);
            (all, all)
        } else {
            (self.abs_release_scale(AbsGroup::Rear), self.abs_release_scale(AbsGroup::Front))
        }
    }

    fn abs_release_scale(&self, group: AbsGroup) -> f64 {
        for &i in &self.live {
            let in_group = group == AbsGroup::All || (group == AbsGroup::Rear) == self.specs[i].use_as_traction;
            if in_group && self.contacts[i].abs_active {
                return 1.0 - self.cfg.abs_release_ratio;
            }
        }
        1.0
    }

    fn tire_force(&mut self, ch: &Chassis, i: usize, surface_vel: f64, h: f64) -> (f32, f32) {
        let cfg = &self.cfg;
        let c = &mut self.contacts[i];
        let s_long_v = surface_vel - c.v_long;
        let s_lat_v = c.s_lat;
        let s_long = s_long_v / c.v_ref;
        let camber = cfg.camber.uses_camber();
        let thrust = if camber { cfg.camber.thrust * c.lean } else { 0.0 };
        let s_lat = c.slip_lat_norm + thrust;
        let (s, fx, fy) = slip_push(cfg, c, s_long, s_lat);
        c.slip_use = grip_fraction(s, c.slip_peak);
        c.slip_long_norm = s_long;
        if s < 0.0001 {
            return (0.0, 0.0);
        }
        let rev = self.engine.omega / self.engine.redline_omega();
        let camber_grip = if camber { (1.0 - cfg.camber.grip_loss * c.lean * c.lean).max(0.0) } else { 1.0 };
        let boost = if self.burnout { 1.0 } else { low_speed_grip_boost(cfg.low_speed_grip_boost_kmh, cfg.low_speed_grip_boost_max, ch.linear_velocity.length() as f64, rev, cfg.low_speed_grip_boost_rev_start) };
        let mu = c.mu * camber_grip * boost;
        let scale = |push: f32| push * mu as f32 * c.n_force as f32;
        let (fx, fy) = (scale(fx), scale(fy));
        let mut f_long = fx as f64 / cfg.traction_ellipse_ratio;
        if self.braking && s_long_v * c.v_long < 0.0 {
            f_long *= cfg.brake_grip_mult;
        }
        let mut f_lat = fy as f64;
        let share = ch.mass / self.specs.len() as f64;
        let spin_mass = cfg.axle_inertia * 0.5 / (cfg.wheel_radius * cfg.wheel_radius);
        let long_cap = s_long_v.abs() * share.min(spin_mass) / h;
        f_long = clampf(f_long, -long_cap, long_cap);
        let lat_cap = 0.5 * (s_lat_v + thrust * c.v_ref).abs() * share / (h * SPIN_SUBSTEPS as f64);
        f_lat = clampf(f_lat, -lat_cap, lat_cap);
        (f_long as f32, f_lat as f32)
    }

    fn surface_params(&mut self, surface: Option<&dyn Surface>, cp: Vec3) -> SurfaceParams {
        if self.cfg.weather != self.weather_mu_id || self.cfg.global_grip_mult != self.weather_mu_global {
            self.weather_mu_id = self.cfg.weather.clone();
            self.weather_mu_global = self.cfg.global_grip_mult;
            self.weather_mu = self.cfg.weather_mu(&self.weather_mu_id) * self.cfg.global_grip_mult;
        }
        surface_tire_params(&self.cfg, self.weather_mu, surface, cp)
    }

    pub fn surface_tire_params(&mut self, surface: Option<&dyn Surface>, cp: Vec3) -> SurfaceParams {
        self.surface_params(surface, cp)
    }

    pub fn wheel_normal_force(&self, ch: &Chassis, i: usize, w: &WheelIn) -> f64 {
        if !w.in_contact {
            return 0.0;
        }
        let spec = &self.specs[i];
        let cp = w.contact_point;
        let down = ch.transform.basis.xform(spec.down);
        let hardpoint = ch.transform.xform(spec.hardpoint);
        let length = (cp - hardpoint).dot(down) as f64 - spec.wheel_radius;
        let compression = spec.rest_length - length;
        let proj_vel = w.contact_normal.dot(ch.velocity_at(cp)) as f64;
        let damping = if proj_vel < 0.0 { spec.damping_compression } else { spec.damping_relaxation };
        (ch.sprung_mass * (spec.suspension_stiffness * compression - damping * proj_vel)).max(0.0)
    }

    pub fn wheel_forward(&self, ch: &Chassis, w: &WheelIn) -> Vec3 {
        let n = w.contact_normal;
        let fwd = rotated(-ch.transform.basis.column(2), ch.transform.basis.column(1), w.steering);
        (fwd - n * n.dot(fwd)).normalized()
    }
}

fn rotated(v: Vec3, axis: Vec3, angle: f32) -> Vec3 {
    let (cosine, sine) = (libm::cosf(angle), libm::sinf(angle));
    let t = 1.0 - cosine;
    let (xy, xz, yz) = (axis.x * axis.y * t, axis.x * axis.z * t, axis.y * axis.z * t);
    let (xs, ys, zs) = (axis.x * sine, axis.y * sine, axis.z * sine);
    let row0 = Vec3::new(axis.x * axis.x + cosine * (1.0 - axis.x * axis.x), xy - zs, xz + ys);
    let row1 = Vec3::new(xy + zs, axis.y * axis.y + cosine * (1.0 - axis.y * axis.y), yz - xs);
    let row2 = Vec3::new(xz - ys, yz + xs, axis.z * axis.z + cosine * (1.0 - axis.z * axis.z));
    Vec3::new(row0.dot(v), row1.dot(v), row2.dot(v))
}

fn slip_push(cfg: &DrivetrainConfig, c: &WheelContact, s_long: f64, s_lat: f64) -> (f64, f32, f32) {
    let (sx, sy) = ((s_long * cfg.traction_ellipse_ratio) as f32, s_lat as f32);
    let s = (sx * sx + sy * sy).sqrt() as f64;
    if s < 0.0001 {
        return (s, 0.0, 0.0);
    }
    let grip = grip_curve(c.slip_peak, c.slide_ratio, c.fall_span, s) as f32;
    (s, sx / s as f32 * grip, sy / s as f32 * grip)
}

pub fn prime_contact_slip(cfg: &DrivetrainConfig, c: &mut WheelContact) {
    c.v_ref = (c.v_long * c.v_long + c.s_lat * c.s_lat).sqrt().max(cfg.tire_norm_floor);
    c.slip_lat_norm = c.s_lat / c.v_ref;
    let sign = if c.v_long > 0.0 { 1.0 } else if c.v_long < 0.0 { -1.0 } else { 0.0 };
    c.slip_angle = (c.s_lat * sign).atan2(c.v_long.abs());
    c.slip_use = 0.0;
    c.slip_long_norm = 0.0;
}

pub fn deep_snow_force(vel: Vec3, ang_vel: Vec3, offset: Vec3, road_weight: f64, per_wheel: f64) -> Vec3 {
    let off_road = 1.0 - road_weight;
    if off_road <= 0.0 {
        return Vec3::ZERO;
    }
    let v_at = vel + ang_vel.cross(offset);
    -v_at * per_wheel as f32 * off_road as f32
}

pub fn engine_config_from_json(config: &Value) -> EngineConfig {
    let num = |k: &str| crate::config::num(config, k);
    let flag = |k: &str| config[k].as_bool().unwrap_or_else(|| panic!("config key {k} missing"));
    let gears = || config["gear_ratios"].as_array().filter(|a| !a.is_empty())?.iter().map(Value::as_f64).collect::<Option<Vec<_>>>();
    EngineConfig {
        idle_rpm: num("idle_rpm"),
        redline_rpm: num("redline_rpm"),
        peak_torque: num("peak_torque"),
        peak_torque_rpm: num("peak_torque_rpm"),
        gear_ratios: gears().expect("config key gear_ratios missing"),
        reverse_ratio: num("reverse_ratio"),
        final_drive: num("final_drive"),
        wheel_radius: num("wheel_radius"),
        auto_gearbox: flag("auto_gearbox"),
        shift_time: num("shift_time"),
        shift_hysteresis: num("shift_hysteresis"),
        upshift_redline_fraction: num("upshift_redline_fraction"),
        engine_inertia: num("engine_inertia"),
        axle_inertia: num("axle_inertia"),
        clutch_max_torque: num("clutch_max_torque"),
        clutch_engage_speed: num("clutch_engage_speed"),
        engine_friction_base: num("engine_friction_base"),
        engine_friction_slope: num("engine_friction_slope"),
        rev_limiter_cut_time: num("rev_limiter_cut_time"),
        global_torque_scale: num("global_torque_scale"),
        turbo_enabled: flag("turbo_enabled"),
        turbo_inertia: num("turbo_inertia"),
        turbo_omega_ref: num("turbo_omega_ref"),
        turbo_boost_gain: num("turbo_boost_gain"),
        turbo_boost_response: num("turbo_boost_response"),
        turbo_parasitic_friction: num("turbo_parasitic_friction"),
        turbo_drive_gain: num("turbo_drive_gain"),
        turbo_drag_coef: num("turbo_drag_coef"),
        turbo_antilag: flag("turbo_antilag"),
        turbo_antilag_drive: num("turbo_antilag_drive"),
        supercharger_boost_gain: num("supercharger_boost_gain"),
        supercharger_rpm_ref: num("supercharger_rpm_ref"),
        supercharger_parasitic_coef: num("supercharger_parasitic_coef"),
        nitrous_boost_gain: num("nitrous_boost_gain"),
        nitrous_heat_c_per_s: num("nitrous_heat_c_per_s"),
        damage_misfire_rate_max: num("damage_misfire_rate_max"),
        damage_misfire_load_bias: num("damage_misfire_load_bias"),
        damage_misfire_duration_min: num("damage_misfire_duration_min"),
        damage_misfire_duration_max: num("damage_misfire_duration_max"),
    }
}

fn avg_of(w: &[f64], idx: impl Iterator<Item = usize>) -> f64 {
    let (sum, count) = idx.fold((0.0, 0usize), |(sum, count), i| (sum + w[i], count + 1));
    if count == 0 {
        return 0.0;
    }
    sum / count as f64
}

fn couple_axle(w: &mut [f64], axle: &[usize], inertia: f64, lock: f64, torque_in: f64, preload: f64, h: f64) {
    if axle.len() < 2 || lock <= 0.0 {
        return;
    }
    if lock >= 1.0 || axle.len() > 2 {
        let m = avg_of(w, axle.iter().copied());
        axle.iter().for_each(|&i| w[i] = m);
        return;
    }
    let (a, b) = (axle[0], axle[1]);
    let cap = lock * (torque_in.abs() + preload);
    let tau = ((w[a] - w[b]) / (h * 2.0 / inertia)).clamp(-cap, cap);
    w[a] -= tau / inertia * h;
    w[b] += tau / inertia * h;
}

#[allow(clippy::too_many_arguments)]
fn couple_centre(w: &mut [f64], fronts: &[usize], rears: &[usize], inertia: [f64; 2], lock: f64, torque_in: f64, preload: f64, h: f64) {
    if fronts.is_empty() || rears.is_empty() || lock <= 0.0 {
        return;
    }
    let (fa, ra) = (avg_of(w, fronts.iter().copied()), avg_of(w, rears.iter().copied()));
    let (fi, ri) = (inertia[0] * fronts.len() as f64, inertia[1] * rears.len() as f64);
    let (df, dr) = if lock >= 1.0 {
        let m = (fi * fa + ri * ra) / (fi + ri);
        (m - fa, m - ra)
    } else {
        let cap = lock * (torque_in.abs() + preload);
        let tau = ((fa - ra) / (h * (1.0 / fi + 1.0 / ri))).clamp(-cap, cap);
        (-tau / fi * h, tau / ri * h)
    };
    fronts.iter().for_each(|&i| w[i] += df);
    rears.iter().for_each(|&i| w[i] += dr);
}

#[cfg(test)]
mod diff_tests {
    use super::*;

    const H: f64 = 1.0 / 480.0;

    fn spread(w: &[f64]) -> f64 {
        (w[0] - w[1]).abs()
    }

    #[test]
    fn an_open_axle_diff_leaves_the_two_wheels_alone() {
        let mut w = vec![30.0, 10.0];
        couple_axle(&mut w, &[0, 1], 1.3, 0.0, 400.0, 50.0, H);
        assert_eq!(w, vec![30.0, 10.0]);
    }

    #[test]
    fn a_locked_axle_diff_puts_both_wheels_on_one_speed_keeping_their_mean() {
        let mut w = vec![30.0, 10.0];
        couple_axle(&mut w, &[0, 1], 1.3, 1.0, 0.0, 0.0, H);
        assert_eq!(w[0], w[1]);
        assert!((w[0] - 20.0).abs() < 1e-9);
    }

    #[test]
    fn a_limited_slip_diff_pulls_the_wheels_together_but_never_past_equal_and_with_a_cap() {
        let mut w = vec![30.0, 10.0];
        let before = spread(&w);
        couple_axle(&mut w, &[0, 1], 1.3, 0.5, 400.0, 50.0, H);
        assert!(spread(&w) < before, "the faster wheel is held back");
        assert!(w[0] > w[1], "a coupling never swaps which wheel is faster");
        let mut more = vec![30.0, 10.0];
        couple_axle(&mut more, &[0, 1], 1.3, 0.9, 400.0, 50.0, H);
        assert!(spread(&more) < spread(&w), "more lock closes the gap faster");
        let mut huge = vec![1000.0, 0.0];
        couple_axle(&mut huge, &[0, 1], 1.3, 0.5, 0.0, 50.0, H);
        assert!(spread(&huge) > 900.0, "the transferred torque is capped by the lock and the torque in");
    }

    #[test]
    fn a_diff_moves_no_net_speed_between_the_wheels() {
        let mut w = vec![30.0, 10.0];
        couple_axle(&mut w, &[0, 1], 1.3, 0.6, 300.0, 50.0, H);
        assert!(((w[0] + w[1]) - 40.0).abs() < 1e-9);
    }

    #[test]
    fn the_centre_diff_follows_the_same_rules_between_the_axles() {
        let run = |lock: f64| {
            let mut w = vec![30.0, 30.0, 10.0, 10.0];
            couple_centre(&mut w, &[0, 1], &[2, 3], [1.3, 1.3], lock, 200.0, 50.0, H);
            w
        };
        assert_eq!(run(0.0), vec![30.0, 30.0, 10.0, 10.0]);
        let locked = run(1.0);
        assert!(locked.iter().all(|&x| (x - 20.0).abs() < 1e-9));
        let slip = run(0.5);
        assert!(slip[0] < 30.0 && slip[2] > 10.0 && slip[0] > slip[2]);
        assert_eq!(slip[0], slip[1]);
        assert_eq!(slip[2], slip[3]);
    }

    fn close(w: &[f64], expected: &[f64]) {
        assert!(w.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-9), "{w:?} is not {expected:?}");
    }

    #[test]
    fn a_limited_slip_diff_passes_its_lock_share_of_the_torque_and_preload() {
        for torque in [100.0, -100.0] {
            let mut w = vec![1000.0, 0.0];
            couple_axle(&mut w, &[0, 1], 2.0, 0.5, torque, 20.0, H);
            let moved = 60.0 / 2.0 * H;
            close(&w, &[1000.0 - moved, moved]);

            let mut w = vec![1000.0, 1000.0, 0.0, 0.0];
            couple_centre(&mut w, &[0, 1], &[2, 3], [1.0, 3.0], 0.5, torque, 20.0, H);
            let (front, rear) = (60.0 / 2.0 * H, 60.0 / 6.0 * H);
            close(&w, &[1000.0 - front, 1000.0 - front, rear, rear]);
        }
    }

    #[test]
    fn a_diff_strong_enough_to_close_the_gap_stops_at_one_shared_speed() {
        let mut w = vec![30.0, 10.0];
        couple_axle(&mut w, &[0, 1], 2.0, 0.5, 1e6, 0.0, H);
        close(&w, &[20.0, 20.0]);
        for lock in [0.5, 1.0] {
            let mut w = vec![30.0, 30.0, 10.0, 10.0];
            couple_centre(&mut w, &[0, 1], &[2, 3], [1.0, 3.0], lock, 1e6, 0.0, H);
            close(&w, &[15.0; 4]);
        }
    }
}

#[cfg(test)]
mod abs_tests {
    use super::*;

    fn wheel(name: &str, traction: bool) -> WheelSpec {
        WheelSpec {
            name: name.into(),
            use_as_traction: traction,
            use_as_steering: !traction,
            hardpoint: Vec3::ZERO,
            down: Vec3::new(0.0, -1.0, 0.0),
            wheel_radius: 0.3,
            rest_length: 0.2,
            suspension_stiffness: 30.0,
            damping_compression: 2.0,
            damping_relaxation: 2.0,
        }
    }

    fn abs_light_after_a_tick(forward_speed: f32, wheel_surface_speed: f64, brake: f64, handbrake: bool) -> bool {
        let cfg = DrivetrainConfig {
            abs_enabled: true,
            abs_min_speed: 2.0,
            abs_slip_margin: 0.15,
            wheel_radius: 0.3,
            axle_inertia: 1.3,
            brake_torque: 2000.0,
            handbrake_torque: 4000.0,
            brake_grip_mult: 1.0,
            wheel_friction_slip_rear: 1.0,
            global_grip_mult: 1.0,
            traction_ellipse_ratio: 1.0,
            tire_norm_floor: 1.0,
            tire_slip_peak: 0.1,
            sliding_grip_ratio: 0.7,
            tire_fall_span: 1.0,
            ..Default::default()
        };
        let mut d = Drivetrain::new(cfg, EngineConfig::default(), DriveMode::Fwd, vec![wheel("rear", true)]);
        d.wheel_w[0] = wheel_surface_speed / 0.3;
        let chassis = Chassis {
            transform: Transform3D::IDENTITY,
            linear_velocity: Vec3::new(0.0, 0.0, -forward_speed),
            angular_velocity: Vec3::ZERO,
            mass: 1000.0,
            sprung_mass: 1000.0,
        };
        let ground = WheelIn { in_contact: true, contact_point: Vec3::new(0.0, -0.4, 0.0), contact_normal: Vec3::new(0.0, 1.0, 0.0), ..Default::default() };
        d.step(&chassis, &[ground], None, 1.0 / 60.0, &Controls { throttle: 0.0, brake, handbrake, declutch: handbrake });
        assert_eq!(d.live_contacts(), &[0], "the wheel carries load");
        d.abs_light().unwrap()
    }

    #[test]
    fn abs_works_on_a_wheel_the_foot_brake_locks_in_either_direction() {
        assert!(abs_light_after_a_tick(10.0, 0.0, 1.0, false), "rolling forwards");
        assert!(abs_light_after_a_tick(-10.0, 0.0, 1.0, false), "rolling backwards");
    }

    #[test]
    fn abs_stays_off_when_the_foot_brake_is_up() {
        assert!(!abs_light_after_a_tick(10.0, 0.0, 0.0, true), "a handbrake slide");
        assert!(!abs_light_after_a_tick(-10.0, -20.0, 0.0, false), "wheelspin in reverse");
    }

    #[test]
    fn a_wheel_off_the_ground_drops_its_abs_latch() {
        let cfg = DrivetrainConfig { abs_enabled: true, wheel_radius: 0.3, axle_inertia: 1.3, ..Default::default() };
        let spec = WheelSpec {
            name: "wheel".into(),
            use_as_traction: true,
            use_as_steering: false,
            hardpoint: Vec3::ZERO,
            down: Vec3::new(0.0, -1.0, 0.0),
            wheel_radius: 0.3,
            rest_length: 0.2,
            suspension_stiffness: 30.0,
            damping_compression: 2.0,
            damping_relaxation: 2.0,
        };
        let mut d = Drivetrain::new(cfg, EngineConfig::default(), DriveMode::Rwd, vec![spec]);
        d.contacts[0].abs_active = true;
        let chassis = Chassis { transform: Transform3D::IDENTITY, linear_velocity: Vec3::ZERO, angular_velocity: Vec3::ZERO, mass: 1000.0, sprung_mass: 1000.0 };
        let controls = Controls { throttle: 0.0, brake: 1.0, handbrake: false, declutch: false };
        d.step(&chassis, &[WheelIn::default()], None, 1.0 / 60.0, &controls);
        assert_eq!(d.abs_light(), Some(false));
    }

    fn awd_with_a_front_wheel_latched(centre_lock: f64) -> Drivetrain {
        let cfg = DrivetrainConfig { abs_enabled: true, abs_release_ratio: 0.4, diff_lock_center: centre_lock, wheel_radius: 0.3, axle_inertia: 1.3, ..Default::default() };
        let specs = vec![wheel("fl", false), wheel("fr", false), wheel("rl", true), wheel("rr", true)];
        let mut d = Drivetrain::new(cfg, EngineConfig::default(), DriveMode::Awd, specs);
        d.live = vec![0, 1, 2, 3];
        d.contacts[0].abs_active = true;
        d
    }

    #[test]
    fn a_solidly_locked_awd_car_releases_both_axles_when_one_latches() {
        let d = awd_with_a_front_wheel_latched(1.0);
        let (rear, front) = d.abs_release_scales(true);
        assert_eq!(rear, front, "one locked driveline releases both axles together");
        assert!(rear < 1.0);

        let (rear_with_handbrake, front_with_handbrake) = d.abs_release_scales(false);
        assert_eq!(rear_with_handbrake, 1.0, "with the handbrake on, the rear axle keeps its own brake");
        assert!(front_with_handbrake < 1.0);
    }

    #[test]
    fn an_awd_car_whose_axles_can_turn_apart_keeps_braking_with_the_axle_that_still_grips() {
        for centre_lock in [0.0, 0.5] {
            let (rear, front) = awd_with_a_front_wheel_latched(centre_lock).abs_release_scales(true);
            assert_eq!(rear, 1.0, "centre lock {centre_lock}");
            assert!(front < 1.0, "centre lock {centre_lock}");
        }
    }
}
