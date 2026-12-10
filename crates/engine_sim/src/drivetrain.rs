//! Port of `scripts/drivetrain.gd`: wheel spin states, ABS and the combined-slip tyre forces, with no physics world behind it.
//! A `Chassis` and per-wheel `WheelIn`s go in (what Godot's body and wheel raycasts reported); the forces to apply come out.

use crate::config::EngineConfig;
use crate::engine::Engine;
use crate::surface::{surface_tire_params, Surface, SurfaceParams};
use crate::tire::{grip_curve, grip_fraction, load_factor, low_speed_grip_boost};
use gdcompat::{clampf, move_toward, Transform3D, Vec3};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::f64::consts::TAU;

pub const SPIN_SUBSTEPS: usize = 8;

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

/// The slice of `GameConfig` the drivetrain reads. `weather`, `deep_snow_depth_m` and `global_grip_mult` are live values that change mid-drive.
#[derive(Clone, Debug, Default)]
pub struct DrivetrainConfig {
    pub wheel_radius: f64,
    pub wheel_friction_slip_front: f64,
    pub wheel_friction_slip_rear: f64,
    pub wheel_width_front: f64,
    pub wheel_width_rear: f64,
    pub tire_ref_pressure: f64,
    pub tire_load_sensitivity: f64,
    pub brake_torque: f64,
    pub brake_bias: f64,
    /// Tyre grip along the wheel while the brake pedal is down, against its grip otherwise.
    pub brake_grip_mult: f64,
    pub handbrake_torque: f64,
    pub axle_inertia: f64,
    pub abs_enabled: bool,
    pub abs_min_speed: f64,
    pub abs_slip_margin: f64,
    pub abs_release_ratio: f64,
    pub traction_ellipse_ratio: f64,
    pub tire_norm_floor: f64,
    /// What camber does to the tyre (all 0 = camber is ignored).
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
    pub tire_snow_grip_mult: f64,
    pub tire_tarmac_grip_mult: f64,
    pub weather: String,
    pub global_grip_mult: f64,
    pub deep_snow_depth_m: f64,
    /// `WeatherLibrary.grip_mult` per condition id; an id missing here (or dry) is 1.0.
    pub weather_grip: BTreeMap<String, f64>,
}

impl DrivetrainConfig {
    /// Reads the fields from a `GameConfig` dump (`car_setup.json`'s `config`) and the weather grip table.
    pub fn from_json(config: &Value, weather_grip: &Value) -> Self {
        let f = |k: &str| config[k].as_f64().unwrap_or_else(|| panic!("config.{k} is not a number"));
        Self {
            wheel_radius: f("wheel_radius"),
            wheel_friction_slip_front: f("wheel_friction_slip_front"),
            wheel_friction_slip_rear: f("wheel_friction_slip_rear"),
            wheel_width_front: f("wheel_width_front"),
            wheel_width_rear: f("wheel_width_rear"),
            tire_ref_pressure: f("tire_ref_pressure"),
            tire_load_sensitivity: f("tire_load_sensitivity"),
            brake_torque: f("brake_torque"),
            brake_bias: f("brake_bias"),
            brake_grip_mult: config["brake_grip_mult"].as_f64().unwrap_or(1.0),
            handbrake_torque: f("handbrake_torque"),
            axle_inertia: f("axle_inertia"),
            abs_enabled: config["abs_enabled"].as_bool().expect("config.abs_enabled is not a bool"),
            abs_min_speed: f("abs_min_speed"),
            abs_slip_margin: f("abs_slip_margin"),
            abs_release_ratio: f("abs_release_ratio"),
            traction_ellipse_ratio: f("traction_ellipse_ratio"),
            tire_norm_floor: f("tire_norm_floor"),
            camber: crate::geometry::CamberTyre::from_json(config),
            low_speed_grip_boost_kmh: f("low_speed_grip_boost_kmh"),
            low_speed_grip_boost_max: f("low_speed_grip_boost_max"),
            // Godot dumps have no such key: ramp from zero revs.
            low_speed_grip_boost_rev_start: config["low_speed_grip_boost_rev_start"].as_f64().unwrap_or(0.0),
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

/// A wheel's fixed properties: its rest-pose mount and the suspension numbers `wheel_normal_force` reads.
#[derive(Clone, Debug)]
pub struct WheelSpec {
    pub name: String,
    pub use_as_traction: bool,
    pub use_as_steering: bool,
    pub hardpoint: Vec3,
    pub wheel_radius: f64,
    pub rest_length: f64,
    pub suspension_stiffness: f64,
    pub damping_compression: f64,
    pub damping_relaxation: f64,
}

/// What Godot's `VehicleWheel3D` reported this tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct WheelIn {
    pub in_contact: bool,
    pub contact_point: Vec3,
    pub contact_normal: Vec3,
    pub steering: f32,
    /// The tyre's lean off the ground in radians, positive towards the car's right (its `side` axis); 0 for an upright tyre.
    pub lean: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Chassis {
    pub transform: Transform3D,
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
    pub mass: f64,
    /// The mass the springs were made for: the car without cargo.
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

/// One wheel's context for a tick: chassis-derived values fixed across the spin substeps, and what the substeps accumulate.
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
    pub mu: f64,
    pub impulse_long: f64,
    pub impulse_lat: f64,
    pub v_ref: f64,
    pub slip_lat_norm: f64,
    pub slip_angle: f64,
    pub slip_use: f64,
    /// Lean off the ground, radians, positive towards `side`.
    pub lean: f64,
    pub slip_long_norm: f64,
    pub force_n: f64,
    pub road_weight: f64,
    pub abs_active: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DriveOut {
    /// `(force, offset from the chassis origin)` in the order `car.apply_force` was called: longitudinal then lateral, per live contact.
    pub forces: Vec<(Vec3, Vec3)>,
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
}

#[derive(Clone, Debug)]
pub struct Drivetrain {
    pub cfg: DrivetrainConfig,
    pub engine: Engine,
    pub drive_mode: DriveMode,
    pub specs: Vec<WheelSpec>,
    pub rear_omega: f64,
    pub front_omega: Vec<f64>,
    pub spin_angle: Vec<f64>,
    pub contacts: Vec<WheelContact>,
    live: Vec<usize>,
    weather_mu: f64,
    weather_mu_id: String,
    weather_mu_global: f64,
    braking: bool,
}

impl Drivetrain {
    pub fn new(cfg: DrivetrainConfig, engine_cfg: EngineConfig, drive_mode: DriveMode, specs: Vec<WheelSpec>) -> Self {
        let n = specs.len();
        Self {
            cfg,
            engine: Engine::new(engine_cfg),
            drive_mode,
            rear_omega: 0.0,
            front_omega: vec![0.0; n],
            spin_angle: vec![0.0; n],
            contacts: vec![WheelContact::default(); n],
            live: Vec::with_capacity(n),
            specs,
            weather_mu: 1.0,
            weather_mu_id: String::new(),
            weather_mu_global: 1.0,
            braking: false,
        }
    }

    fn front_indices(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.specs.len()).filter(|&i| !self.specs[i].use_as_traction)
    }

    pub fn snapshot(&self) -> Value {
        let (mut front, mut spin, mut abs_on) = (Map::new(), Map::new(), Map::new());
        for i in self.front_indices() {
            front.insert(self.specs[i].name.clone(), json!(self.front_omega[i]));
        }
        for (i, s) in self.specs.iter().enumerate() {
            spin.insert(s.name.clone(), json!(self.spin_angle[i]));
            abs_on.insert(s.name.clone(), json!(self.contacts[i].abs_active));
        }
        json!({
            "rear_omega": self.rear_omega, "front_omega": front, "spin_angle": spin, "abs_active": abs_on,
            "_weather_mu": self.weather_mu, "_weather_mu_id": self.weather_mu_id, "_weather_mu_global": self.weather_mu_global,
            "engine": self.engine.snapshot(),
        })
    }

    pub fn restore(&mut self, s: &Value) {
        self.rear_omega = s["rear_omega"].as_f64().unwrap();
        for i in 0..self.specs.len() {
            let name = &self.specs[i].name;
            if let Some(v) = s["front_omega"][name].as_f64() {
                self.front_omega[i] = v;
            }
            self.spin_angle[i] = s["spin_angle"][name].as_f64().unwrap();
            self.contacts[i].abs_active = s["abs_active"][name].as_bool().unwrap();
        }
        self.weather_mu = s["_weather_mu"].as_f64().unwrap();
        self.weather_mu_id = s["_weather_mu_id"].as_str().unwrap().to_string();
        self.weather_mu_global = s["_weather_mu_global"].as_f64().unwrap();
        self.engine.restore(&s["engine"]);
    }

    pub fn step(&mut self, ch: &Chassis, wheels: &[WheelIn], surface: Option<&dyn Surface>, delta: f64, ctl: &Controls) -> DriveOut {
        let r = self.cfg.wheel_radius;
        let n = self.specs.len();
        self.live.clear();
        for i in 0..n {
            self.contacts[i].live = false;
            self.contacts[i].force_n = 0.0;
            let w = &wheels[i];
            if !w.in_contact {
                continue;
            }
            let n_force = self.wheel_normal_force(ch, i, w);
            if n_force <= 0.0 {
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
            c.slip_peak = surf.slip_peak;
            c.slide_ratio = surf.slide_ratio;
            c.road_weight = surf.road_weight;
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
        let front_brake = total_brake * self.cfg.brake_bias;
        let rear_brake_foot = total_brake * (1.0 - self.cfg.brake_bias);
        let rear_brake_hb = if ctl.handbrake { self.cfg.handbrake_torque } else { 0.0 };
        let axle_inertia = self.cfg.axle_inertia;
        let front_inertia = axle_inertia * 0.5;
        let front_n = self.front_indices().count() as f64;
        let front_spool_inertia = front_inertia * front_n;
        let front_spool_brake = front_brake * front_n;
        let fronts: Vec<usize> = self.front_indices().collect();
        for _ in 0..SPIN_SUBSTEPS {
            let mut rear_reaction = 0.0;
            let mut front_reaction = 0.0;
            let mut front_reaction_each = vec![0.0; n];
            for k in 0..self.live.len() {
                let i = self.live[k];
                let f = self.tire_force(ch, i, self.omega_of(i) * r, h);
                self.contacts[i].impulse_long += f.0 as f64 * h;
                self.contacts[i].impulse_lat += f.1 as f64 * h;
                self.update_abs_active(i);
                if self.specs[i].use_as_traction {
                    rear_reaction += f.0 as f64 * r;
                } else {
                    front_reaction += f.0 as f64 * r;
                    front_reaction_each[i] = f.0 as f64 * r;
                }
            }
            let rear_abs_scale = self.abs_release_scale(AbsGroup::Rear);
            let front_abs_scale = self.abs_release_scale(AbsGroup::Front);
            let combined_abs_scale = self.abs_release_scale(AbsGroup::All);
            let drive_torque = self.engine.step(h, ctl.throttle, self.driveline_omega(), ctl.declutch);
            match self.drive_mode {
                DriveMode::Awd => {
                    if ctl.handbrake {
                        self.rear_omega += -rear_reaction / axle_inertia * h;
                        self.rear_omega = move_toward(
                            self.rear_omega,
                            0.0,
                            (rear_brake_foot * rear_abs_scale + rear_brake_hb) / axle_inertia * h,
                        );
                        let mut spool = self.front_avg_omega();
                        spool += -front_reaction / front_spool_inertia * h;
                        spool = move_toward(spool, 0.0, front_spool_brake * front_abs_scale / front_spool_inertia * h);
                        for &i in &fronts {
                            self.front_omega[i] = spool;
                        }
                    } else {
                        let inertia = axle_inertia + front_spool_inertia;
                        self.rear_omega += (drive_torque - rear_reaction - front_reaction) / inertia * h;
                        self.rear_omega = move_toward(
                            self.rear_omega,
                            0.0,
                            (rear_brake_foot + front_spool_brake) * combined_abs_scale / inertia * h,
                        );
                        for &i in &fronts {
                            self.front_omega[i] = self.rear_omega;
                        }
                    }
                }
                DriveMode::Fwd => {
                    self.rear_omega += -rear_reaction / axle_inertia * h;
                    self.rear_omega = move_toward(
                        self.rear_omega,
                        0.0,
                        (rear_brake_foot * rear_abs_scale + rear_brake_hb) / axle_inertia * h,
                    );
                    let mut spool = self.front_avg_omega();
                    spool += (drive_torque - front_reaction) / front_spool_inertia * h;
                    spool = move_toward(spool, 0.0, front_spool_brake * front_abs_scale / front_spool_inertia * h);
                    for &i in &fronts {
                        self.front_omega[i] = spool;
                    }
                }
                DriveMode::Rwd => {
                    self.rear_omega += (drive_torque - rear_reaction) / axle_inertia * h;
                    self.rear_omega = move_toward(
                        self.rear_omega,
                        0.0,
                        (rear_brake_foot * rear_abs_scale + rear_brake_hb) / axle_inertia * h,
                    );
                    for &i in &fronts {
                        let mut omega = self.front_omega[i];
                        omega += -front_reaction_each[i] / front_inertia * h;
                        let wheel_abs_scale = if self.contacts[i].abs_active { 1.0 - self.cfg.abs_release_ratio } else { 1.0 };
                        omega = move_toward(omega, 0.0, front_brake * wheel_abs_scale / front_inertia * h);
                        self.front_omega[i] = omega;
                    }
                }
            }
        }

        let up = ch.transform.basis.column(1);
        let mut out = DriveOut::default();
        for k in 0..self.live.len() {
            let i = self.live[k];
            let c = &mut self.contacts[i];
            let long_force = c.fwd * c.impulse_long as f32 / delta as f32;
            let lat_force = c.side * c.impulse_lat as f32 / delta as f32;
            let offset = c.cp - ch.transform.origin;
            let vertical = up * up.dot(offset);
            let rolled_offset = (offset - vertical) + vertical * self.cfg.wheel_roll_influence as f32;
            out.forces.push((long_force, rolled_offset));
            out.forces.push((lat_force, rolled_offset));
            c.force_n = (long_force + lat_force).length() as f64;
        }
        for i in 0..n {
            self.spin_angle[i] = (self.spin_angle[i] + self.omega_of(i) * delta) % TAU;
        }
        out
    }

    fn omega_of(&self, i: usize) -> f64 {
        if self.specs[i].use_as_traction {
            self.rear_omega
        } else {
            self.front_omega[i]
        }
    }

    pub fn wheel_omega(&self, i: usize) -> f64 {
        self.omega_of(i)
    }

    pub fn front_axle_driven(&self) -> bool {
        self.front_indices().next().is_some_and(|i| self.is_wheel_driven(i))
    }

    pub fn is_wheel_driven(&self, i: usize) -> bool {
        match self.drive_mode {
            DriveMode::Awd => true,
            DriveMode::Fwd => !self.specs[i].use_as_traction,
            DriveMode::Rwd => self.specs[i].use_as_traction,
        }
    }

    pub fn driveline_omega(&self) -> f64 {
        if self.drive_mode == DriveMode::Fwd {
            self.front_avg_omega()
        } else {
            self.rear_omega
        }
    }

    fn front_avg_omega(&self) -> f64 {
        let fronts: Vec<usize> = self.front_indices().collect();
        if fronts.is_empty() {
            return self.rear_omega;
        }
        let total: f64 = fronts.iter().map(|&i| self.front_omega[i]).sum();
        total / fronts.len() as f64
    }

    /// Indices of the wheels that were on the ground this tick.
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

    /// The most sideways force all the tyres on the ground can make right now, in newtons: what caps how fast the car can turn.
    pub fn grip_force(&self) -> f64 {
        self.live.iter().map(|&i| self.contacts[i].mu * self.contacts[i].n_force).sum()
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
        }
        s.in_contact = weight > 0.0;
        if weight > 0.0 {
            s.slip_angle /= weight;
            s.slip_lat_norm /= weight;
            s.slip_long_norm /= weight;
            s.slip_peak /= weight;
            s.v_long /= weight;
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
        if !cfg.abs_enabled || c.v_ref < cfg.abs_min_speed || c.slip_long_norm >= 0.0 {
            c.abs_active = false;
            return;
        }
        let usage = grip_fraction(-c.slip_long_norm, c.slip_peak);
        if usage > 1.0 + cfg.abs_slip_margin {
            c.abs_active = true;
        } else if usage < 1.0 - cfg.abs_slip_margin {
            c.abs_active = false;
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
        // A leaning tyre pushes sideways towards its lean, as if it carried a little extra lateral slip; the push
        // is also let past the "stop the slide in one tick" cap below, which would otherwise zero it at no sideslip.
        let camber = cfg.camber.uses_camber();
        let thrust = if camber { cfg.camber.thrust * c.lean } else { 0.0 };
        let s_lat = c.slip_lat_norm + thrust;
        let er = cfg.traction_ellipse_ratio;
        let (sx, sy) = ((s_long * er) as f32, s_lat as f32);
        let s = (sx * sx + sy * sy).sqrt() as f64;
        c.slip_use = grip_fraction(s, c.slip_peak);
        c.slip_long_norm = s_long;
        if s < 0.0001 {
            return (0.0, 0.0);
        }
        let rev = self.engine.omega / self.engine.redline_omega();
        let camber_grip = if camber { (1.0 - cfg.camber.grip_loss * c.lean * c.lean).max(0.0) } else { 1.0 };
        let mu = c.mu * camber_grip * low_speed_grip_boost(cfg.low_speed_grip_boost_kmh, cfg.low_speed_grip_boost_max, ch.linear_velocity.length() as f64, rev, cfg.low_speed_grip_boost_rev_start);
        let scale = |v: f32| v / s as f32 * mu as f32 * c.n_force as f32 * grip_curve(c.slip_peak, c.slide_ratio, s) as f32;
        let (fx, fy) = (scale(sx), scale(sy));
        let mut f_long = fx as f64 / er;
        if self.braking && s_long_v * c.v_long < 0.0 {
            f_long *= cfg.brake_grip_mult;
        }
        let mut f_lat = fy as f64;
        let share = ch.mass / self.specs.len() as f64;
        let spin_mass = cfg.axle_inertia * 0.5 / (cfg.wheel_radius * cfg.wheel_radius);
        let long_cap = s_long_v.abs() * share.min(spin_mass) / h;
        f_long = clampf(f_long, -long_cap, long_cap);
        // Never push sideways harder than stops the slide in one tick, or a parked car shakes; half, as a push at the ground also rolls the car.
        let lat_cap = 0.5 * (s_lat_v + thrust * c.v_ref).abs() * share / (h * SPIN_SUBSTEPS as f64);
        f_lat = clampf(f_lat, -lat_cap, lat_cap);
        (f_long as f32, f_lat as f32)
    }

    /// The memoised weather μ times the global grip multiplier, re-resolved only when either changes.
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
        let down = -ch.transform.basis.column(1);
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

    pub fn wheel_side(&self, ch: &Chassis, w: &WheelIn) -> Vec3 {
        self.wheel_forward(ch, w).cross(w.contact_normal).normalized()
    }
}

/// `Vector3.rotated` with Godot's `sinf`/`cosf` (the `libm` crate), not the platform's, which differ by an ulp on some angles.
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

/// The chassis-derived half of a contact's slip state, resolved once per tick; `tire_force` needs it filled first.
pub fn prime_contact_slip(cfg: &DrivetrainConfig, c: &mut WheelContact) {
    c.v_ref = (c.v_long * c.v_long + c.s_lat * c.s_lat).sqrt().max(cfg.tire_norm_floor);
    c.slip_lat_norm = c.s_lat / c.v_ref;
    let sign = if c.v_long > 0.0 { 1.0 } else if c.v_long < 0.0 { -1.0 } else { 0.0 };
    c.slip_angle = (c.s_lat * sign).atan2(c.v_long.abs());
    c.slip_use = 0.0;
    c.slip_long_norm = 0.0;
}

/// The ploughing force one buried wheel adds to the chassis, from its contact's velocity and how much road is under it.
pub fn deep_snow_force(vel: Vec3, ang_vel: Vec3, offset: Vec3, road_weight: f64, per_wheel: f64) -> Vec3 {
    let off_road = 1.0 - road_weight;
    if off_road <= 0.0 {
        return Vec3::ZERO;
    }
    let v_at = vel + ang_vel.cross(offset);
    -v_at * per_wheel as f32 * off_road as f32
}

/// An `EngineConfig` from a `GameConfig` dump; fields the dump lacks keep their defaults.
pub fn engine_config_from_json(config: &Value) -> EngineConfig {
    let mut e = EngineConfig::default();
    let num = |k: &str, slot: &mut f64| {
        if let Some(v) = config[k].as_f64() {
            *slot = v;
        }
    };
    let flag = |k: &str, slot: &mut bool| {
        if let Some(v) = config[k].as_bool() {
            *slot = v;
        }
    };
    num("idle_rpm", &mut e.idle_rpm);
    num("redline_rpm", &mut e.redline_rpm);
    num("peak_torque", &mut e.peak_torque);
    num("peak_torque_rpm", &mut e.peak_torque_rpm);
    num("reverse_ratio", &mut e.reverse_ratio);
    num("final_drive", &mut e.final_drive);
    num("wheel_radius", &mut e.wheel_radius);
    flag("auto_gearbox", &mut e.auto_gearbox);
    num("shift_time", &mut e.shift_time);
    num("shift_hysteresis", &mut e.shift_hysteresis);
    num("upshift_redline_fraction", &mut e.upshift_redline_fraction);
    num("engine_inertia", &mut e.engine_inertia);
    num("axle_inertia", &mut e.axle_inertia);
    num("clutch_max_torque", &mut e.clutch_max_torque);
    num("clutch_engage_speed", &mut e.clutch_engage_speed);
    num("engine_friction_base", &mut e.engine_friction_base);
    num("engine_friction_slope", &mut e.engine_friction_slope);
    num("rev_limiter_band", &mut e.rev_limiter_band);
    num("global_torque_scale", &mut e.global_torque_scale);
    flag("turbo_enabled", &mut e.turbo_enabled);
    num("turbo_inertia", &mut e.turbo_inertia);
    num("turbo_omega_ref", &mut e.turbo_omega_ref);
    num("turbo_boost_gain", &mut e.turbo_boost_gain);
    num("turbo_boost_response", &mut e.turbo_boost_response);
    num("turbo_parasitic_friction", &mut e.turbo_parasitic_friction);
    num("turbo_drive_gain", &mut e.turbo_drive_gain);
    num("turbo_drag_coef", &mut e.turbo_drag_coef);
    flag("turbo_antilag", &mut e.turbo_antilag);
    num("turbo_antilag_drive", &mut e.turbo_antilag_drive);
    num("supercharger_boost_gain", &mut e.supercharger_boost_gain);
    num("supercharger_rpm_ref", &mut e.supercharger_rpm_ref);
    num("supercharger_parasitic_coef", &mut e.supercharger_parasitic_coef);
    num("nitrous_boost_gain", &mut e.nitrous_boost_gain);
    num("nitrous_tank_seconds", &mut e.nitrous_tank_seconds);
    num("damage_misfire_rate_max", &mut e.damage_misfire_rate_max);
    num("damage_misfire_load_bias", &mut e.damage_misfire_load_bias);
    num("damage_misfire_duration_min", &mut e.damage_misfire_duration_min);
    num("damage_misfire_duration_max", &mut e.damage_misfire_duration_max);
    if let Some(a) = config["gear_ratios"].as_array() {
        e.gear_ratios = a.iter().filter_map(Value::as_f64).collect();
    }
    e
}
