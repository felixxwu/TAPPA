//! The player car as a whole: the per-tick driving logic on top of the drivetrain, damage model and `vehicle.rs` suspension, driving one Jolt body.

use crate::damage::{Damage, DamageConfig, WHEEL_NAMES};
use crate::dents::{Hit, Hub};
use crate::bushes::Bushes;
use crate::impact::{Impact, Scrape, Struck, Touch};
use crate::static_world::Trees;
use crate::tree_fall::{plough_keep, plough_restore_velocity, should_fell_sized, stopped_by, TreeFallConfig};
use crate::vehicle::{arr, quat_from_basis, Vehicle, WheelParams, STEP};
use crate::world::{DynamicRules, GameWorld};
use crate::{BodySpec, Shape};
use engine_sim::geometry::{ground_camber, wheel_frame, AxleGeometry};
use engine_sim::linkage::Mounts;
use engine_sim::drivetrain::{
    engine_config_from_json, Chassis, Controls, DriveMode, Drivetrain, DrivetrainConfig, WheelIn, WheelSpec,
};
use engine_sim::surface::Surface;
use gdcompat::{clampf, move_toward, wrapf, Basis, Transform3D, Vec3};
use serde_json::{json, Value};

const LEVEL_ASSIST_DAMPING: f32 = 0.35;
const SPIN_ASSIST_DAMPING: f64 = 0.35;
const YAW_CLOSE_S: f64 = 0.25;

pub const SNOW_WEATHER: &str = "snow";
pub const STORM_WEATHER: &str = "storm";

pub fn ambient_cooling_retain(weather: &str, cfg: &DamageConfig) -> f64 {
    match weather {
        SNOW_WEATHER => cfg.snow_ambient_cooling_retain_per_s,
        STORM_WEATHER => cfg.storm_ambient_cooling_retain_per_s,
        _ => 1.0,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct YawReadout {
    pub wants: f64,
    pub requested: f64,
    pub tyres: f64,
    pub assist: f64,
    pub scale: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RackReadout {
    pub torque: f64,
    pub wheels: [f64; 4],
}
const GRAVITY: f64 = 9.8;
const ANGULAR_DAMP: f32 = 0.1;

#[derive(Clone, Copy, Debug, Default)]
pub struct CarInput(pub [f32; 11]);

impl CarInput {
    pub const ACCELERATE: usize = 0;
    const BRAKE_REVERSE: usize = 1;
    const STEER_LEFT: usize = 2;
    const STEER_RIGHT: usize = 3;
    pub const HANDBRAKE: usize = 4;
    const SHIFT_UP: usize = 5;
    const SHIFT_DOWN: usize = 6;
    pub const NITROUS: usize = 7;
    const CLUTCH: usize = 9;

    fn down(&self, i: usize) -> bool {
        (self.0[10] as u32) >> i & 1 == 1
    }

    fn strength(&self, i: usize) -> f32 {
        if self.0[i] > 0.0 {
            self.0[i]
        } else if self.down(i) {
            1.0
        } else {
            0.0
        }
    }

    fn pressed(&self, i: usize) -> bool {
        self.0[i] > 0.0 || self.down(i)
    }

    fn axis(&self, neg: usize, pos: usize) -> f64 {
        (self.strength(pos) - self.strength(neg)) as f64
    }
}

#[derive(Clone, Debug, Default)]
pub struct Tuning {
    pub drag_coefficient: f64,
    pub rolling_resistance: f64,
    pub downforce_front: f64,
    pub downforce_rear: f64,
    pub steer_limit: f64,
    pub steer_speed: f64,
    pub steer_deadzone: f64,
    pub tire_norm_floor: f64,
    pub counter_steer_fwd: f64,
    pub counter_steer_rwd: f64,
    pub counter_steer_awd: f64,
    pub yaw_hold_gain: f64,
    pub yaw_straighten_until: f64,
    pub yaw_rate_scale: f64,
    pub steer_request_rate: f64,
    pub drift_pull_awd: f64,
    pub drift_pull_angle: f64,
    pub handbrake_lock_speed: f64,
    pub parking_hold_stiffness: f64,
    pub parking_hold_damping: f64,
    pub parking_hold_grip: f64,
    pub parking_hold_slack: f64,
    pub spin_assist_accel: f64,
    pub spin_assist_accel_wheel: f64,
    pub spin_assist_angle: f64,
    pub level_assist_torque: f64,
    pub level_assist_grounded: f64,
    pub redline_rpm: f64,
    pub deep_snow_drag: f64,
    pub crosswind_gust_wavelength_m: f64,
    pub crosswind_nose_on_fraction: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Wind {
    pub strength: f64,
    pub gust: f64,
    pub dir_deg: f64,
    pub seed: i64,
}

pub fn wind_magnitude(distance_m: f64, seed: i64, strength: f64, gust: f64, wavelength_m: f64) -> f64 {
    if gust == 0.0 {
        return strength;
    }
    let mut wl = if wavelength_m > 0.0 { wavelength_m } else { 1.0 };
    let (mut amp, mut sum, mut norm) = (1.0, 0.0, 0.0);
    for k in 0..3i64 {
        sum += amp * (std::f64::consts::TAU * distance_m / wl + wind_phase(seed, k)).sin();
        norm += amp;
        amp *= 0.5;
        wl *= 0.5;
    }
    strength + gust * (sum / norm)
}

fn wind_phase(seed: i64, k: i64) -> f64 {
    let mask = 0x7FFF_FFFFi64;
    let mut h = seed.wrapping_mul(2654435761).wrapping_add((k + 1) * 2246822519) & mask;
    h = ((h ^ (h >> 15)).wrapping_mul(668265263)) & mask;
    h = (h ^ (h >> 13)) & mask;
    h as f64 / 2147483648.0 * std::f64::consts::TAU
}

fn num(c: &Value, k: &str) -> f64 {
    c[k].as_f64().unwrap_or_else(|| panic!("config key {k} missing"))
}

impl Tuning {
    pub fn from_json(c: &Value) -> Tuning {
        Tuning {
            drag_coefficient: num(c, "drag_coefficient"),
            rolling_resistance: num(c, "rolling_resistance"),
            downforce_front: num(c, "downforce_front"),
            downforce_rear: num(c, "downforce_rear"),
            steer_limit: num(c, "steer_limit"),
            steer_speed: num(c, "steer_speed"),
            steer_deadzone: num(c, "steer_deadzone"),
            tire_norm_floor: num(c, "tire_norm_floor"),
            counter_steer_fwd: num(c, "counter_steer_speed_fwd"),
            counter_steer_rwd: num(c, "counter_steer_speed_rwd"),
            counter_steer_awd: num(c, "counter_steer_speed_awd"),
            yaw_hold_gain: c["yaw_hold_gain"].as_f64().unwrap_or(0.0),
            yaw_straighten_until: c["yaw_straighten_until"].as_f64().unwrap_or(0.0),
            yaw_rate_scale: c["yaw_rate_scale"].as_f64().unwrap_or(1.0),
            steer_request_rate: c["steer_request_rate"].as_f64().unwrap_or(0.0),
            drift_pull_awd: c["drift_pull_awd"].as_f64().unwrap_or(0.0),
            drift_pull_angle: c["drift_pull_angle"].as_f64().unwrap_or(0.0),
            handbrake_lock_speed: num(c, "handbrake_lock_speed"),
            parking_hold_stiffness: num(c, "parking_hold_stiffness"),
            parking_hold_damping: num(c, "parking_hold_damping"),
            parking_hold_grip: num(c, "parking_hold_grip"),
            parking_hold_slack: num(c, "parking_hold_slack"),
            spin_assist_accel: c["spin_assist_accel"].as_f64().unwrap_or(0.0),
            spin_assist_accel_wheel: c["spin_assist_accel_wheel"].as_f64().unwrap_or(0.0),
            spin_assist_angle: num(c, "spin_assist_angle"),
            level_assist_torque: num(c, "level_assist_torque"),
            level_assist_grounded: num(c, "level_assist_grounded"),
            redline_rpm: num(c, "redline_rpm"),
            deep_snow_drag: num(c, "deep_snow_drag"),
            crosswind_gust_wavelength_m: num(c, "crosswind_gust_wavelength_m"),
            crosswind_nose_on_fraction: num(c, "crosswind_nose_on_fraction"),
        }
    }
}

pub fn damage_config_from_json(c: &Value) -> DamageConfig {
    DamageConfig {
        gravity: GRAVITY,
        impact_threshold_g: num(c, "impact_threshold_g"),
        impact_ref_speed_kmh: num(c, "impact_ref_speed_kmh"),
        impact_ref_hp_loss: num(c, "impact_ref_hp_loss"),
        impact_max_loss: num(c, "impact_max_loss"),
        radiator_break_speed_kmh: num(c, "radiator_break_speed_kmh"),
        radiator_break_angle_deg: num(c, "radiator_break_angle_deg"),
        overheat_temp_threshold_c: num(c, "overheat_temp_threshold_c"),
        engine_temp_max_c: num(c, "engine_temp_max_c"),
        engine_heat_c_per_s: num(c, "engine_heat_c_per_s"),
        engine_heat_nitrous_c_per_s: c["engine_heat_nitrous_c_per_s"].as_f64().unwrap_or(0.0),
        engine_cooling_retain_per_s: num(c, "engine_cooling_retain_per_s"),
        engine_cooling_still_share: c["engine_cooling_still_share"].as_f64().unwrap_or(1.0),
        engine_cooling_ref_mps: c["engine_cooling_ref_mps"].as_f64().unwrap_or(1.0),
        snow_cooling_mult: num(c, "snow_cooling_mult"),
        snow_ambient_cooling_retain_per_s: num(c, "snow_ambient_cooling_retain_per_s"),
        storm_ambient_cooling_retain_per_s: num(c, "storm_ambient_cooling_retain_per_s"),
        overheat_hp_drain_per_s: num(c, "overheat_hp_drain_per_s"),
        damage_regen_hp_per_s: num(c, "damage_regen_hp_per_s"),
        damage_misfire_health_threshold: num(c, "damage_misfire_health_threshold"),
        damage_misfire_level_max: num(c, "damage_misfire_level_max"),
        damage_rev_limit_min_fraction: num(c, "damage_rev_limit_min_fraction"),
        dent_depth_m: num(c, "dent_depth_m"),
        dent_radius_m: num(c, "dent_radius_m"),
        dent_deepest_m: num(c, "dent_deepest_m"),
        damage_wheel_toe_max: num(c, "damage_wheel_toe_max"),
        damage_wheel_move_max_m: num(c, "damage_wheel_move_max_m"),
        damage_damper_wear_gain: c["damage_damper_wear_gain"].as_f64().unwrap_or(0.0),
        damage_damper_wear_max: c["damage_damper_wear_max"].as_f64().unwrap_or(0.0),
    }
}

fn vec3_of(v: &Value) -> Vec3 {
    Vec3::new(v[0].as_f64().unwrap() as f32, v[1].as_f64().unwrap() as f32, v[2].as_f64().unwrap() as f32)
}

fn vec3_from(v: [f32; 3]) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

fn signf(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

fn scale(v: Vec3, s: f64) -> Vec3 {
    v * (s as f32)
}

pub fn peak_grip_angle(slip_peak: f64) -> f64 {
    slip_peak.clamp(0.0, 1.0).asin()
}

struct DriveInputs {
    drive: f64,
    brake_input: f64,
    handbrake: bool,
    declutch: bool,
    pinned: bool,
}

pub struct Car {
    pub id: u32,
    pub vehicle: Vehicle,
    pub drivetrain: Drivetrain,
    pub damage: Damage,
    pub dcfg: DamageConfig,
    pub tuning: Tuning,
    pub steering: f64,
    pub hold_anchor: Vec3,
    pub hold_anchor_set: bool,
    pub record_contacts: bool,
    pub hold_anchor_yaw: f64,
    pub suppress_impact_frames: i64,
    pub controls_locked: bool,
    pub steer_assist: bool,
    pub direct_steering: bool,
    pub handbrake_locked: bool,
    pub approach_velocity: Vec3,
    pub brake_lamp: f64,
    fall: TreeFallConfig,
    pub weather: String,
    pub wind: Option<Wind>,
    pub wind_odometer: f64,
    pub hull_points: Vec<[f32; 3]>,
    pub steer_assist_readout: f64,
    pub yaw: YawReadout,
    pub rack: RackReadout,
    pub steer_request: f64,
    yaw_rates: Option<(f64, f64)>,
    pub felled_trees: Vec<u32>,
    pub impacts: Vec<Impact>,
    pub scrape: Option<Scrape>,
    pending_reset: Option<Transform3D>,
    mass_shape: Shape,
    front_axle: Vec3,
    rear_axle: Vec3,
}

const HULL_MIN_THICKNESS_M: f32 = 0.1;
const HULL_LANDING_HEIGHT_M: f32 = 0.6;

fn nitrous_heat(engine: &engine_sim::engine::Engine, dcfg: &DamageConfig, step: f64) -> f64 {
    if engine.nitrous_delivering && !engine.config.nitrous_heatless {
        dcfg.engine_heat_nitrous_c_per_s * step
    } else {
        0.0
    }
}

pub fn raised_floor(hull: &[[f32; 3]], wheels: &[Value], clearance: f32) -> Vec<[f32; 3]> {
    let bumped = wheels
        .iter()
        .filter_map(|w| {
            let (p, h) = (&w["props"], vec3_of(&w["hardpoint"]));
            let f = |k: &str| p[k].as_f64().map(|v| v as f32);
            Some(h.y - (f("wheel_rest_length")? - f("suspension_travel")?).max(0.0) - f("wheel_radius")?)
        })
        .reduce(f32::max);
    let Some(bumped) = bumped.filter(|_| clearance > 0.0) else {
        return hull.to_vec();
    };
    let top = hull.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
    let floor = (bumped + clearance).min(top - HULL_MIN_THICKNESS_M);
    hull.iter().map(|p| [p[0], p[1].max(floor), p[2]]).collect()
}

fn stretched_up(hull: &[[f32; 3]], height: f32) -> Vec<[f32; 3]> {
    let (lo, hi) = hull.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
    let stretch = (height / (hi - lo)).max(1.0);
    hull.iter().map(|p| [p[0], lo + (p[1] - lo) * stretch, p[2]]).collect()
}

impl Car {
    pub fn spawn_from(gw: &mut GameWorld, setup: &config::CarSetup, pos: [f32; 3], rot: [f32; 4], game_seed: i64) -> Car {
        Car::spawn(gw, &setup.to_json(), pos, rot, game_seed)
    }

    pub fn spawn(gw: &mut GameWorld, setup: &Value, pos: [f32; 3], rot: [f32; 4], game_seed: i64) -> Car {
        let config = &setup["config"];
        let body = &setup["body"];
        let mass = body["mass"].as_f64().unwrap() as f32;
        let com = vec3_of(&body["center_of_mass"]);
        let hull: Vec<[f32; 3]> = body["shapes"][0]["points"].as_array().expect("car setup has no hull points").iter().map(|p| [0, 1, 2].map(|i| p[i].as_f64().unwrap() as f32)).collect();
        let extent = |h: &[[f32; 3]]| (0..3).map(|k| h.iter().map(|p| p[k]).fold(f32::MIN, f32::max) - h.iter().map(|p| p[k]).fold(f32::MAX, f32::min)).fold(f32::MAX, f32::min);
        let authored = Shape::convex_hull(&hull, crate::static_world::margin(extent(&hull))).with_center_of_mass(arr(com));
        let corner = |pick: fn(f32, f32) -> f32| vec3_from(hull.iter().copied().reduce(|a, b| [0, 1, 2].map(|k| pick(a[k], b[k]))).unwrap_or_default());
        let (body_lo, body_hi) = (corner(f32::min), corner(f32::max));
        let hull = raised_floor(&hull, setup["wheels"].as_array().map_or(&[][..], Vec::as_slice), config["hull_floor_clearance_m"].as_f64().unwrap_or(0.0) as f32);
        let hull = stretched_up(&hull, HULL_LANDING_HEIGHT_M);
        let shape = Shape::convex_hull(&hull, crate::static_world::margin(extent(&hull))).with_center_of_mass(arr(com));
        let id = gw.add_dynamic(&shape, pos, rot, BodySpec { mass, reports_contacts: true, ..BodySpec::default() }, DynamicRules { angular_damp: ANGULAR_DAMP, ..DynamicRules::default() });

        let wheels = setup["wheels"].as_array().unwrap();
        let ratio = config["damping_ratio"].as_f64().unwrap_or(0.0);
        let damping = |p: &Value, k: &str, share: f64| match p["suspension_stiffness"].as_f64() {
            Some(rate) if ratio > 0.0 => (ratio * share * rate.sqrt()) as f32,
            _ => p[k].as_f64().unwrap() as f32,
        };
        let mut params: Vec<WheelParams> = wheels
            .iter()
            .map(|w| {
                let p = &w["props"];
                let f = |k: &str| p[k].as_f64().unwrap() as f32;
                WheelParams {
                    name: w["name"].as_str().unwrap().to_string(),
                    hardpoint: vec3_of(&w["hardpoint"]),
                    radius: f("wheel_radius"),
                    rest_length: f("wheel_rest_length"),
                    travel: f("suspension_travel"),
                    stiffness: f("suspension_stiffness"),
                    damping_compression: damping(&w["props"], "damping_compression", 0.8),
                    damping_relaxation: damping(&w["props"], "damping_relaxation", 1.2),
                    max_force: f("suspension_max_force"),
                    bump_start: config["bump_stop_start"].as_f64().unwrap_or(0.0) as f32,
                    bump_rate: config["bump_stop_rate"].as_f64().unwrap_or(0.0) as f32,
                    roll_influence: f("wheel_roll_influence"),
                    steers: p["use_as_steering"].as_bool().unwrap(),
                    traction: p["use_as_traction"].as_bool().unwrap(),
                    geometry: AxleGeometry::from_json(config, !p["use_as_traction"].as_bool().unwrap()),
                    side: if vec3_of(&w["hardpoint"]).x > 0.0 { 1.0 } else { -1.0 },
                    ride_compression: 0.0,
                }
            })
            .collect();
        let (mut front, mut rear, mut nf, mut nr) = (Vec3::ZERO, Vec3::ZERO, 0.0f32, 0.0f32);
        for p in &params {
            if p.traction {
                nr += 1.0;
            } else {
                nf += 1.0;
            }
        }
        for p in &params {
            if p.traction {
                rear = rear + p.hardpoint / nr;
            } else {
                front = front + p.hardpoint / nf;
            }
        }
        if nf > 0.0 && nr > 0.0 && (rear.z - front.z).abs() > 1e-3 {
            let front_share = ((rear.z as f64 - com.z as f64) / (rear.z as f64 - front.z as f64)).clamp(0.0, 1.0);
            for p in params.iter_mut() {
                let (axle_share, n) = if p.traction { (1.0 - front_share, nr as f64) } else { (front_share, nf as f64) };
                let rate = p.stiffness as f64 * mass as f64;
                if rate > 0.0 {
                    p.ride_compression = (mass as f64 * GRAVITY * axle_share / n / rate) as f32;
                }
            }
        }
        let hidden_travel = config["hidden_bump_travel"].as_f64().unwrap_or(0.0);
        for (p, w) in params.iter_mut().zip(wheels) {
            let bump_stop = (p.rest_length - p.ride_compression) as f64 - hidden_travel;
            p.geometry = p.geometry.mounted(Mounts::from_json(&w["props"]["mounts"]), p.hardpoint.x.abs() as f64, p.radius as f64, bump_stop, p.steers);
            if w["props"]["solid_axle"] == true {
                p.geometry = p.geometry.on_solid_axle(p.hardpoint.x.abs() as f64);
            }
        }
        let specs: Vec<WheelSpec> = params
            .iter()
            .zip(wheels)
            .map(|(p, w)| {
                let q = &w["props"];
                let f = |k: &str| q[k].as_f64().unwrap();
                WheelSpec {
                    name: p.name.clone(),
                    use_as_traction: p.traction,
                    use_as_steering: p.steers,
                    hardpoint: p.hardpoint,
                    down: Vec3::new(0.0, -1.0, 0.0),
                    wheel_radius: f("wheel_radius"),
                    rest_length: f("wheel_rest_length"),
                    suspension_stiffness: f("suspension_stiffness"),
                    damping_compression: p.damping_compression as f64,
                    damping_relaxation: p.damping_relaxation as f64,
                }
            })
            .collect();

        let mode = DriveMode::from_index(setup["drive_mode"].as_i64().unwrap());
        let drivetrain = Drivetrain::new(
            DrivetrainConfig::from_json(config, &setup["weather_grip"]),
            engine_config_from_json(config),
            mode,
            specs,
        );
        let hubs = WHEEL_NAMES.map(|n| {
            let p = params.iter().find(|p| p.name == n)?;
            Some(Hub { at: p.hardpoint - Vec3::UP * (p.rest_length - p.ride_compression), radius: p.radius })
        });
        let mut damage = Damage::new(game_seed);
        damage.fit_body(body_lo, body_hi, hubs);
        let mut car = Car {
            id,
            vehicle: Vehicle::new(id, mass, params),
            drivetrain,
            damage,
            dcfg: damage_config_from_json(config),
            tuning: Tuning::from_json(config),
            steering: 0.0,
            hold_anchor: Vec3::ZERO,
            hold_anchor_set: false,
            record_contacts: false,
            hold_anchor_yaw: 0.0,
            suppress_impact_frames: 2,
            controls_locked: false,
            steer_assist: true,
            direct_steering: false,
            handbrake_locked: false,
            approach_velocity: Vec3::ZERO,
            brake_lamp: 0.0,
            fall: TreeFallConfig { tree_fell_speed_kmh: config["tree_fell_speed_kmh"].as_f64().unwrap(), tree_plough_keep_max: config["tree_plough_keep_max"].as_f64().unwrap() },
            weather: config["weather"].as_str().unwrap_or("dry").to_string(),
            wind: None,
            wind_odometer: 0.0,
            hull_points: hull,
            steer_assist_readout: 0.0,
            yaw: YawReadout::default(),
            rack: RackReadout::default(),
            steer_request: 0.0,
            yaw_rates: None,
            felled_trees: Vec::new(),
            impacts: Vec::new(),
            scrape: None,
            pending_reset: None,
            mass_shape: authored,
            front_axle: front,
            rear_axle: rear,
        };
        car.set_mass(gw, mass);
        car
    }

    pub fn set_mass(&mut self, gw: &mut GameWorld, mass: f32) {
        self.vehicle.mass = mass;
        gw.world.set_mass_from(self.id, &self.mass_shape, mass);
    }

    pub fn mass(&self) -> f64 {
        self.vehicle.mass as f64
    }

    pub fn is_grounded(&self) -> bool {
        self.vehicle.wheels_in_contact() >= 3
    }

    pub fn physics_process(&mut self, gw: &mut GameWorld, input: &CarInput, surface: Option<&dyn Surface>) {
        let delta = 1.0 / 60.0;
        let lv = self.vehicle.linear_velocity;
        self.approach_velocity = lv;
        let live = !self.controls_locked;
        {
            let engine = &mut self.drivetrain.engine;
            engine.nitrous_active = live && (input.pressed(CarInput::NITROUS) || (engine.config.nitrous_unlimited && input.strength(CarInput::ACCELERATE) > 0.0));
            engine.clutch_pedal = if live && !engine.auto { input.0[CarInput::CLUTCH].clamp(0.0, 1.0) as f64 } else { 0.0 };
            if live && !engine.auto {
                if input.down(CarInput::SHIFT_UP) {
                    engine.request_shift(1);
                }
                if input.down(CarInput::SHIFT_DOWN) {
                    engine.request_shift(-1);
                }
            }
        }
        let speed = lv.length() as f64;
        let steer_input = if live { input.axis(CarInput::STEER_RIGHT, CarInput::STEER_LEFT) } else { 0.0 };
        let steer_demand = steer_input.abs();
        let inputs = self.resolve_drive_inputs(input, speed);

        self.apply_parking_hold(gw, inputs.handbrake || inputs.pinned, speed, delta);
        self.drivetrain.engine.misfire_level = self.damage.misfire_level(&self.dcfg);
        self.drivetrain.engine.set_rev_limit_scale(self.damage.rev_limit_fraction(&self.dcfg));

        let chassis = Chassis {
            transform: self.vehicle.transform,
            linear_velocity: lv,
            angular_velocity: self.vehicle.angular_velocity,
            mass: self.mass(),
            sprung_mass: self.vehicle.mass as f64,
        };
        let cambered = self.drivetrain.cfg.camber.uses_camber();
        let wheels: Vec<WheelIn> = self
            .vehicle
            .wheels
            .iter()
            .zip(&self.vehicle.params)
            .enumerate()
            .map(|(i, (w, p))| {
                let frame = wheel_frame(&p.geometry, p.side, self.vehicle.geometry_travel(i), w.steering, p.radius as f64, p.steers);
                let lean = if cambered && w.in_contact {
                    let n = self.vehicle.transform.basis.transposed().xform(w.contact_normal);
                    p.side * ground_camber(frame.camber + p.side * w.mount.lean(), p.side, n)
                } else {
                    0.0
                };
                WheelIn { in_contact: w.in_contact, contact_point: w.contact_point, contact_normal: w.contact_normal, steering: frame.yaw, lean }
            })
            .collect();
        let ctl = Controls { throttle: inputs.drive, brake: inputs.brake_input, handbrake: inputs.handbrake, declutch: inputs.declutch };
        let out = self.drivetrain.step(&chassis, &wheels, surface, delta, &ctl);
        let up = self.vehicle.transform.basis.column(1);
        let c = gw.world.mass_state(self.id).center_of_mass;
        let com = Vec3::new(c[0], c[1], c[2]) - self.vehicle.transform.origin;
        let mut tyres = 0.0;
        for (f, offset) in out.forces {
            tyres += (offset - com).cross(f).dot(up) as f64;
            gw.world.add_force_at(self.id, arr(f), arr(offset));
        }

        self.read_rack(delta);
        self.apply_aero(gw, delta);
        self.update_steering(delta, steer_input, steer_demand, clampf(inputs.drive, 0.0, 1.0));
        self.steer_assist_readout = 0.0;
        self.apply_spin_protection(gw, inputs.handbrake);
        self.apply_level_assist(gw);
        self.read_yaw(gw, tyres);
    }

    fn resolve_drive_inputs(&mut self, input: &CarInput, speed: f64) -> DriveInputs {
        let live = !self.controls_locked;
        let (fwd_pedal, rev_pedal) = if live { (input.strength(CarInput::ACCELERATE) as f64, input.strength(CarInput::BRAKE_REVERSE) as f64) } else { (0.0, 0.0) };
        let lv = self.vehicle.linear_velocity;
        let nose = -self.vehicle.transform.basis.column(2);
        let forward_speed = lv.dot(nose) as f64;
        let moving_forward = forward_speed > 1.0;
        let rear_omega = self.drivetrain.rear_omega;
        let engine = &mut self.drivetrain.engine;
        let (mut drive, mut brake_input, mut brake_hold) = (0.0f64, 0.0f64, false);
        if engine.auto {
            if fwd_pedal > 0.0 && rev_pedal > 0.0 {
                if engine.select_forward(rear_omega) {
                    drive = fwd_pedal;
                    brake_input = rev_pedal;
                } else {
                    brake_input = 1.0;
                }
            } else if rev_pedal > 0.0 {
                if !moving_forward && engine.select_reverse(rear_omega) {
                    drive = rev_pedal;
                } else {
                    brake_input = rev_pedal;
                }
            } else if fwd_pedal > 0.0 {
                if engine.select_forward(rear_omega) {
                    drive = fwd_pedal;
                } else {
                    brake_input = 1.0;
                }
            } else if speed < 2.0 {
                brake_input = 1.0;
                brake_hold = true;
            }
            engine.update_auto(drive, forward_speed.max(0.0));
        } else {
            drive = fwd_pedal;
            brake_input = rev_pedal;
            if drive < 0.01 && brake_input < 0.01 && speed < 2.0 {
                brake_input = 1.0;
                brake_hold = true;
            }
        }
        self.brake_lamp = if brake_hold { 0.0 } else { brake_input };
        let handbrake = self.controls_locked || self.handbrake_locked || input.pressed(CarInput::HANDBRAKE);
        let pinned = brake_input >= 1.0 && drive < 0.01;
        DriveInputs { drive, brake_input, handbrake, declutch: handbrake, pinned }
    }

    fn yaw(&self) -> f64 {
        let fwd = self.vehicle.transform.basis.column(2);
        (fwd.x as f64).atan2(fwd.z as f64)
    }

    fn apply_parking_hold(&mut self, gw: &mut GameWorld, braked: bool, speed: f64, delta: f64) {
        let t = self.tuning.clone();
        if !(braked && speed < t.handbrake_lock_speed && self.is_grounded()) || delta <= 0.0 {
            self.hold_anchor_set = false;
            return;
        }
        let position = self.vehicle.transform.origin;
        if !self.hold_anchor_set {
            self.hold_anchor = position;
            self.hold_anchor_yaw = self.yaw();
            self.hold_anchor_set = true;
        }
        self.apply_heading_hold(gw);
        let mut offset = position - self.hold_anchor;
        offset.y = 0.0;
        let lv = self.vehicle.linear_velocity;
        let v_h = Vec3::new(lv.x, 0.0, lv.z);
        let accel = scale(-offset, t.parking_hold_stiffness) - scale(v_h, t.parking_hold_damping);
        let mut hold = scale(accel, self.mass());
        let cap = t.parking_hold_grip * self.mass() * GRAVITY;
        if hold.length() as f64 > cap {
            hold = scale(hold.normalized(), cap);
            self.hold_anchor = position - scale(offset.normalized(), t.parking_hold_slack);
            self.hold_anchor.y = position.y;
        }
        gw.world.add_force(self.id, arr(hold));
    }

    fn apply_heading_hold(&mut self, gw: &mut GameWorld) {
        let k = self.tuning.parking_hold_stiffness;
        if k <= 0.0 {
            return;
        }
        let error = wrapf(self.hold_anchor_yaw - self.yaw(), -std::f64::consts::PI, std::f64::consts::PI);
        let rate = self.vehicle.angular_velocity.y as f64;
        let accel = error * k - rate * 2.0 * k.sqrt();
        self.add_angular_accel(gw, Vec3::UP, accel);
    }

    fn add_angular_accel(&self, gw: &mut GameWorld, axis: Vec3, accel: f64) -> f64 {
        let inv_tensor = Basis { rows: gw.world.mass_state(self.id).inv_inertia_world };
        if inv_tensor.determinant() == 0.0 {
            return 0.0;
        }
        let torque = scale(inv_tensor.inverse().xform(axis), accel);
        gw.world.add_torque(self.id, arr(torque));
        torque.dot(axis) as f64
    }

    pub fn downforce(&self) -> [(Vec3, Vec3); 2] {
        let basis = self.vehicle.transform.basis;
        let per_unit = scale(-basis.column(1), self.vehicle.linear_velocity.length_squared() as f64);
        let at = |axle: Vec3| self.vehicle.transform.origin + basis.xform(axle);
        [(at(self.front_axle), scale(per_unit, self.tuning.downforce_front)), (at(self.rear_axle), scale(per_unit, self.tuning.downforce_rear))]
    }

    fn apply_aero(&mut self, gw: &mut GameWorld, delta: f64) {
        let t = &self.tuning;
        let lv = self.vehicle.linear_velocity;
        let id = self.id;
        gw.world.add_force(id, arr(scale(scale(-lv, lv.length() as f64), t.drag_coefficient)));
        let rolling = t.rolling_resistance * self.mass() * 9.8 * self.vehicle.wheels_in_contact() as f64 / 4.0;
        gw.world.add_force(id, arr(scale(-lv.limit_length(1.0), rolling)));
        self.apply_deep_snow_drag(gw);
        let (t, id) = (&self.tuning, self.id);
        let v2 = lv.length_squared() as f64;
        let basis = self.vehicle.transform.basis;
        let down = -basis.column(1);
        let front = scale(scale(down, v2), t.downforce_front);
        let rear = scale(scale(down, v2), t.downforce_rear);
        gw.world.add_force_at(id, arr(front), arr(basis.xform(self.front_axle)));
        gw.world.add_force_at(id, arr(rear), arr(basis.xform(self.rear_axle)));
        self.apply_crosswind(gw, delta);
    }

    fn read_yaw(&mut self, gw: &GameWorld, tyres: f64) {
        let up = self.vehicle.transform.basis.column(1);
        let inv = Basis { rows: gw.world.mass_state(self.id).inv_inertia_world };
        let per = inv.xform(up).dot(up) as f64;
        let inertia = if per > 0.0 { 1.0 / per } else { 0.0 };
        let now = self.vehicle.angular_velocity.dot(up) as f64;
        let torque = |rate: f64| inertia * (rate - now) / YAW_CLOSE_S;
        let (wants, requested) = self.yaw_rates.map_or((0.0, 0.0), |(w, r)| (torque(w), torque(r)));
        let wheelbase = (self.front_axle - self.rear_axle).length() as f64;
        self.yaw = YawReadout { wants, requested, tyres, assist: self.steer_assist_readout, scale: self.mass() * 9.81 * wheelbase * 0.5 };
    }

    fn read_rack(&mut self, delta: f64) {
        let basis = self.vehicle.transform.basis;
        let pneumatic = self.drivetrain.cfg.camber.pneumatic_trail_m;
        let mut rack = RackReadout::default();
        for (i, (p, w)) in self.vehicle.params.iter().zip(&self.vehicle.wheels).enumerate() {
            let c = &self.drivetrain.contacts[i];
            if !p.steers || !c.live || i >= rack.wheels.len() {
                continue;
            }
            let frame = wheel_frame(&p.geometry, p.side, self.vehicle.geometry_travel(i), w.steering, p.radius as f64, true);
            let trail = frame.trail_m as f64 + pneumatic * (1.0 - c.slip_use).max(0.0);
            let arm = basis.xform(Vec3::new(-frame.axis_ground.x, 0.0, trail as f32));
            let force = c.fwd * (c.impulse_long / delta) as f32 + c.side * (c.impulse_lat / delta) as f32;
            let twist = arm.cross(force).dot(basis.xform(frame.axis_dir)) as f64;
            rack.wheels[i] = twist;
            rack.torque += twist;
        }
        self.rack = rack;
    }

    fn apply_deep_snow_drag(&mut self, gw: &mut GameWorld) {
        let drag = self.tuning.deep_snow_drag;
        let n = self.vehicle.wheels.len();
        if drag <= 0.0 || n == 0 {
            return;
        }
        let per_wheel = drag / n as f64;
        let origin = self.vehicle.transform.origin;
        let (lv, av) = (self.vehicle.linear_velocity, self.vehicle.angular_velocity);
        for &i in self.drivetrain.live_contacts() {
            let c = &self.drivetrain.contacts[i];
            let offset = c.cp - origin;
            let f = engine_sim::drivetrain::deep_snow_force(lv, av, offset, c.road_weight, per_wheel);
            if f != Vec3::ZERO {
                gw.world.add_force_at(self.id, arr(f), arr(offset));
            }
        }
    }

    fn apply_crosswind(&mut self, gw: &mut GameWorld, delta: f64) {
        let Some(w) = self.wind else { return };
        let lv = self.vehicle.linear_velocity;
        self.wind_odometer += ((lv.x * lv.x + lv.z * lv.z) as f64).sqrt() * delta;
        let magnitude = wind_magnitude(self.wind_odometer, w.seed, w.strength, w.gust, self.tuning.crosswind_gust_wavelength_m);
        let rad = w.dir_deg.to_radians();
        let dir = Vec3::new(rad.cos() as f32, 0.0, rad.sin() as f32);
        let nose_on = self.tuning.crosswind_nose_on_fraction;
        let exposure = nose_on + (1.0 - nose_on) * (dir.dot(self.vehicle.transform.basis.column(0)) as f64).abs();
        gw.world.add_force(self.id, arr(scale(dir, magnitude * exposure)));
    }

    pub fn reset_to(&mut self, gw: &mut GameWorld, xform: Transform3D) {
        gw.world.set_active(self.id, true);
        gw.world.set_body_state(self.id, arr(xform.origin), quat_from_basis(&xform.basis), [0.0; 3], [0.0; 3]);
        self.stop_driving();
        self.pending_reset = Some(xform);
        self.suppress_impact_frames = 2;
        self.pose_wheels();
        self.vehicle.sync(gw);
    }

    fn stop_driving(&mut self) {
        let Car {
            steering,
            steer_request,
            hold_anchor_set,
            approach_velocity,
            brake_lamp,
            steer_assist_readout,
            yaw,
            rack,
            yaw_rates,
            drivetrain,
            impacts,
            scrape,
            id: _,
            vehicle: _,
            damage: _,
            dcfg: _,
            tuning: _,
            hold_anchor: _,
            hold_anchor_yaw: _,
            record_contacts: _,
            suppress_impact_frames: _,
            controls_locked: _,
            steer_assist: _,
            direct_steering: _,
            handbrake_locked: _,
            fall: _,
            weather: _,
            wind: _,
            wind_odometer: _,
            hull_points: _,
            felled_trees: _,
            pending_reset: _,
            mass_shape: _,
            front_axle: _,
            rear_axle: _,
        } = self;
        (*steering, *steer_request) = (0.0, 0.0);
        *hold_anchor_set = false;
        *approach_velocity = Vec3::ZERO;
        *brake_lamp = 0.0;
        *steer_assist_readout = 0.0;
        *yaw = YawReadout::default();
        *rack = RackReadout::default();
        *yaw_rates = None;
        impacts.clear();
        *scrape = None;
        drivetrain.reset();
    }

    fn counter_steer_speed(&self) -> f64 {
        match self.drivetrain.drive_mode {
            DriveMode::Fwd => self.tuning.counter_steer_fwd,
            DriveMode::Awd => self.tuning.counter_steer_awd,
            _ => self.tuning.counter_steer_rwd,
        }
    }

    fn update_steering(&mut self, delta: f64, steer_input: f64, steer_demand: f64, throttle: f64) {
        let t = self.tuning.clone();
        let front = self.drivetrain.front_axle_state();
        let mut target;
        let mut null_angle = 0.0;
        self.yaw_rates = None;
        if self.direct_steering {
            self.steer_request = steer_input;
            self.steering = clampf(steer_input * t.steer_limit, -t.steer_limit, t.steer_limit);
            self.pose_wheels();
            return;
        }
        let given = if steer_demand <= t.steer_deadzone { 0.0 } else { steer_input };
        let ease = if t.steer_request_rate > 0.0 { 1.0 - (-t.steer_request_rate * delta).exp() } else { 1.0 };
        self.steer_request += (given - self.steer_request) * ease;
        if !front.in_contact || front.slip_peak <= 0.0 {
            target = steer_input * t.steer_limit;
        } else {
            null_angle = self.steering + front.slip_angle;
            let mut travel = 1.0;
            if t.tire_norm_floor > 0.0 {
                travel = clampf(front.v_long.abs() / t.tire_norm_floor, 0.0, 1.0);
            }
            let input = self.steer_request;
            let up = self.vehicle.transform.basis.column(1);
            let max_rate = t.yaw_rate_scale.max(0.01) * (self.drivetrain.grip_force() / self.mass()).max(0.1) / front.v_long.abs().max(t.tire_norm_floor);
            let turn = self.vehicle.angular_velocity.dot(up) as f64 * signf(front.v_long) / max_rate;
            let straighten = |s: f64| if t.yaw_straighten_until > 0.0 { clampf(1.0 - s.abs() / t.yaw_straighten_until, 0.0, 1.0) } else { 1.0 };
            let slip_turn = self.chassis_slip_angle() / max_rate;
            let wanted = clampf(input + slip_turn * straighten(input), -1.0, 1.0);
            let raw = clampf(given + slip_turn * straighten(given), -1.0, 1.0);
            let dir = signf(front.v_long);
            self.yaw_rates = Some((raw * max_rate * dir, wanted * max_rate * dir));
            let gain = if self.steer_assist { t.yaw_hold_gain } else { 0.0 };
            let share = clampf(input + gain * (wanted - turn), -1.0, 1.0);
            let aimed = null_angle + share * peak_grip_angle(front.slip_peak);
            let aimed = if self.steer_assist && matches!(self.drivetrain.drive_mode, DriveMode::Awd) {
                let nose_in = -self.chassis_slip_angle() * signf(input);
                let sliding = clampf(nose_in / t.drift_pull_angle.max(0.01), 0.0, 1.0);
                aimed + (signf(input) * t.steer_limit - aimed) * t.drift_pull_awd * throttle * input.abs() * sliding
            } else {
                aimed
            };
            target = aimed * travel + input * t.steer_limit * (1.0 - travel);
        }
        let counter_steering = self.steering != null_angle
            && (signf(target - null_angle) != signf(self.steering - null_angle) || (target - null_angle).abs() < (self.steering - null_angle).abs());
        let rate = if counter_steering { self.counter_steer_speed() } else { t.steer_speed };
        self.steering = clampf(move_toward(self.steering, target, rate * delta), -t.steer_limit, t.steer_limit);
        let _ = &mut target;
        self.pose_wheels();
    }

    pub fn pose_wheels(&mut self) {
        for ((p, w), spec) in self.vehicle.params.iter().zip(self.vehicle.wheels.iter_mut()).zip(self.drivetrain.specs.iter_mut()) {
            let corner = WHEEL_NAMES.iter().position(|n| *n == p.name);
            let toe = corner.map_or(0.0, |i| self.damage.wheel_toe[i]);
            w.mount = corner.map(|i| self.damage.mounts[i]).unwrap_or_default();
            spec.hardpoint = p.hardpoint + w.mount.moved;
            spec.down = w.mount.down;
            let base = if p.traction { 0.0 } else { self.steering };
            w.steering = (base + toe) as f32;
            w.damper_wear = corner.map_or(0.0, |i| self.damage.damper_wear[i]) as f32;
        }
    }

    fn chassis_slip_angle(&self) -> f64 {
        let local = self.vehicle.transform.basis.transposed().xform(self.vehicle.linear_velocity);
        if local.x * local.x + local.z * local.z <= 4.0 || local.z >= 0.0 {
            return 0.0;
        }
        ((-local.x) as f64).atan2((-local.z) as f64)
    }

    fn apply_spin_protection(&mut self, gw: &mut GameWorld, handbrake: bool) {
        let t = &self.tuning;
        let accel = if self.direct_steering { t.spin_assist_accel_wheel } else { t.spin_assist_accel };
        if accel > 0.0 && t.spin_assist_angle > 0.0 && !handbrake {
            let slip = self.chassis_slip_angle();
            let excess = slip.abs() - t.spin_assist_angle;
            if excess > 0.0 {
                let spin_scale = clampf(excess / t.spin_assist_angle, 0.0, 1.0);
                let up = self.vehicle.transform.basis.column(1);
                let yaw_rate = self.vehicle.angular_velocity.dot(up) as f64;
                let yaw = spin_scale * accel * (signf(slip) - yaw_rate * SPIN_ASSIST_DAMPING);
                self.steer_assist_readout += self.add_angular_accel(gw, up, yaw);
            }
        }
    }

    fn apply_level_assist(&mut self, gw: &mut GameWorld) {
        let t = &self.tuning;
        if t.level_assist_torque <= 0.0 {
            return;
        }
        let mut strength = t.level_assist_torque;
        let mut reference_up = Vec3::UP;
        if self.vehicle.wheels.iter().all(|w| w.in_contact) {
            strength *= t.level_assist_grounded;
            if strength <= 0.0 {
                return;
            }
            let sum = self.vehicle.wheels.iter().filter(|w| w.in_contact).fold(Vec3::ZERO, |a, w| a + w.contact_normal);
            reference_up = if sum.is_zero_approx() { Vec3::UP } else { sum.normalized() };
        }
        let up = self.vehicle.transform.basis.column(1);
        let av = self.vehicle.angular_velocity;
        let roll_pitch_rate = av - up * av.dot(up);
        let torque = scale(up.cross(reference_up), strength) - scale(scale(roll_pitch_rate, strength), LEVEL_ASSIST_DAMPING as f64);
        gw.world.add_torque(self.id, arr(torque));
    }

    fn body_hit(&self, gw: &GameWorld) -> Option<Hit> {
        let (mut at, mut push, mut total) = (Vec3::ZERO, Vec3::ZERO, 0.0f32);
        for p in gw.world.contact_points() {
            let (sign, point) = match self.id {
                id if id == p.a => (-1.0, p.point_a),
                id if id == p.b => (1.0, p.point_b),
                _ => continue,
            };
            let normal = vec3_from(p.normal);
            let strength = vec3_from(p.impulse_on_b).dot(normal);
            if strength > 0.0 {
                at = at + vec3_from(point) * strength;
                push = push + normal * (sign * strength);
                total += strength;
            }
        }
        if total <= 0.0 || push.length() < 1e-3 * total {
            return None;
        }
        let inverse = self.vehicle.transform.inverse();
        Some(Hit { at: inverse.xform(at / total), push: inverse.basis.xform(push).normalized() })
    }

    fn hardest_touch(&self, gw: &GameWorld, trees: Option<&Trees>) -> Option<Touch> {
        let mut hardest: Option<(f32, Touch)> = None;
        for p in gw.world.contact_points() {
            let (point, other, sub) = match self.id {
                id if id == p.a => (p.point_a, p.b, p.sub_b),
                id if id == p.b => (p.point_b, p.a, p.sub_a),
                _ => continue,
            };
            let normal = vec3_from(p.normal);
            let strength = vec3_from(p.impulse_on_b).dot(normal);
            if strength <= hardest.map_or(0.0, |(s, _)| s) {
                continue;
            }
            let tree = trees.is_some_and(|t| t.hit(other, sub).is_some());
            let struck = if tree { Struck::Tree } else { Struck::from_body_name(gw.name_of(other)) };
            hardest = Some((strength, Touch { point: vec3_from(point), normal, struck }));
        }
        hardest.map(|(_, touch)| touch)
    }

    fn scrape_along(&self, gw: &GameWorld, touch: &Touch, linear: Vec3, spin: Vec3) -> Scrape {
        let arm = touch.point - vec3_from(gw.world.mass_state(self.id).center_of_mass);
        let v = linear + spin.cross(arm);
        let along = v - touch.normal * v.dot(touch.normal);
        Scrape { at: self.vehicle.transform.inverse().xform(touch.point), speed_ms: along.length() as f64, struck: touch.struck }
    }

    pub fn after_step(&mut self, gw: &mut GameWorld, mut trees: Option<&mut Trees>) {
        self.scrape = None;
        let s = gw.world.body_state(self.id);
        if let Some(x) = self.pending_reset.take() {
            gw.world.set_body_state(self.id, arr(x.origin), quat_from_basis(&x.basis), [s[7], s[8], s[9]], [s[10], s[11], s[12]]);
            self.suppress_impact_frames = 2;
            self.vehicle.sync(gw);
            return;
        }
        let mut state_lv = Vec3::new(s[7], s[8], s[9]);
        let touch = self.hardest_touch(gw, trees.as_deref());
        if let Some(trees) = trees.as_deref_mut() {
            if let Some(v) = self.react_to_trees(gw, trees, state_lv) {
                gw.world.set_body_state(self.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], arr(v), [s[10], s[11], s[12]]);
                state_lv = v;
            }
        }
        let step = STEP as f64;
        if self.suppress_impact_frames > 0 {
            self.suppress_impact_frames -= 1;
        } else {
            let dv = (self.approach_velocity - state_lv).length() as f64;
            let hit = self.body_hit(gw);
            if let Some(touch) = touch {
                self.scrape = Some(self.scrape_along(gw, &touch, state_lv, Vec3::new(s[10], s[11], s[12])));
                self.impacts.extend(hit.map(|h| Impact { at: h.at, dv_ms: dv, struck: touch.struck }));
            }
            self.damage.register_deceleration(dv, step, hit, &self.dcfg);
        }
        self.damage.regen(step, &self.dcfg);
        if self.damage.thermal {
            let red = self.tuning.redline_rpm.max(1.0);
            self.damage.engine_temp += nitrous_heat(&self.drivetrain.engine, &self.dcfg, step);
            let working_mult = if self.weather == SNOW_WEATHER { self.dcfg.snow_cooling_mult } else { 1.0 };
            let ambient_retain = ambient_cooling_retain(&self.weather, &self.dcfg);
            self.damage.thermal_step(step, self.drivetrain.engine.rpm() / red, self.vehicle.linear_velocity.length() as f64, working_mult, ambient_retain, &self.dcfg);
        }
        self.vehicle.sync(gw);
    }

    fn react_to_trees(&mut self, gw: &mut GameWorld, trees: &mut Trees, state_lv: Vec3) -> Option<Vec3> {
        let approach = self.approach_velocity;
        let speed = approach.length() as f64;
        let mut keep = 1.0f64;
        let mut any_felled = false;
        let mut solid = false;
        let mut felled = Vec::new();
        let mut others = Vec::new();
        for c in gw.world.contact_points() {
            let (other, sub, away) = if c.a == self.id { (c.b, c.sub_b, -1.0) } else if c.b == self.id { (c.a, c.sub_a, 1.0) } else { continue };
            let Some((idx, size)) = trees.hit(other, sub) else {
                let normal = vec3_from(c.normal) * away;
                if others.last() != Some(&normal) {
                    others.push(normal);
                }
                continue;
            };
            if should_fell_sized(speed, size, &self.fall) {
                felled.push(idx);
                keep = keep.min(plough_keep(size, &self.fall));
                any_felled = true;
            } else {
                solid = true;
            }
        }
        for idx in felled {
            if trees.fell(gw, idx) {
                self.felled_trees.push(idx);
            }
        }
        (any_felled && !solid).then(|| others.iter().fold(plough_restore_velocity(approach, state_lv, keep, speed), |v, &away| stopped_by(v, state_lv, away)))
    }

    pub fn tick(&mut self, gw: &mut GameWorld, input: &CarInput, surface: Option<&dyn Surface>, trees: Option<&mut Trees>, bushes: Option<&mut Bushes>) {
        self.physics_process(gw, input, surface);
        if let Some(b) = bushes {
            b.step(self, gw);
        }
        gw.step(STEP);
        self.after_step(gw, trees);
    }

    pub fn snapshot(&self, gw: &GameWorld) -> Value {
        let t = &self.vehicle.transform;
        let col = |i: usize| t.basis.column(i);
        let mut basis = Vec::new();
        for i in 0..3 {
            let c = col(i);
            basis.extend([c.x as f64, c.y as f64, c.z as f64]);
        }
        let mut wheels = serde_json::Map::new();
        for (p, w) in self.vehicle.params.iter().zip(&self.vehicle.wheels) {
            wheels.insert(
                p.name.clone(),
                json!({
                    "in_contact": w.in_contact,
                    "contact_point": [w.contact_point.x, w.contact_point.y, w.contact_point.z],
                    "contact_normal": [w.contact_normal.x, w.contact_normal.y, w.contact_normal.z],
                    "steering": w.steering,
                    "position": [w.position.x, w.position.y, w.position.z],
                }),
            );
        }
        let d = self.damage.snapshot();
        let toe: serde_json::Map<String, Value> = WHEEL_NAMES.iter().zip(d.wheel_toe).map(|(n, v)| (n.to_string(), json!(v))).collect();
        let a = self.hold_anchor;
        json!({
            "basis": basis,
            "origin": [t.origin.x, t.origin.y, t.origin.z],
            "linear_velocity": [self.vehicle.linear_velocity.x, self.vehicle.linear_velocity.y, self.vehicle.linear_velocity.z],
            "angular_velocity": [self.vehicle.angular_velocity.x, self.vehicle.angular_velocity.y, self.vehicle.angular_velocity.z],
            "sleeping": !gw.world.is_active(self.id),
            "steering": self.steering,
            "mass": self.mass(),
            "_hold_anchor": [a.x, a.y, a.z],
            "_hold_anchor_set": self.hold_anchor_set,
            "_hold_anchor_yaw": self.hold_anchor_yaw,
            "_suppress_impact_frames": self.suppress_impact_frames,
            "_pending_reset": self.pending_reset.is_some(),
            "_wind_odometer": self.wind_odometer,
            "_wind_gust": self.wind.map_or(0.0, |w| w.gust),
            "_wind_id": self.weather,
            "controls_locked": self.controls_locked,
            "handbrake_locked": self.handbrake_locked,
            "wheels": wheels,
            "last_contacts": if self.record_contacts { crate::contacts::last_contacts(gw, self.id) } else { json!([]) },
            "drivetrain": self.drivetrain.snapshot(),
            "damage": {
                "_gave_up": d.gave_up, "cooling_broken": d.cooling_broken, "engine_temp": d.engine_temp, "hp": d.hp,
                "invulnerable": d.invulnerable, "max_hp": d.max_hp, "wear_rng_state": d.wear_rng_state as i64, "thermal": d.thermal,
                "wheel_toe": toe,
                "damper_wear": d.damper_wear,
                "dents": d.dents.to_flat(),
            },
        })
    }
}

#[cfg(test)]
mod raised_floor_tests {
    use super::*;
    use serde_json::json;

    fn wheel(hardpoint_y: f64) -> Value {
        json!({"hardpoint": [0.0, hardpoint_y, 0.0], "props": {"wheel_rest_length": 0.5, "suspension_travel": 0.4, "wheel_radius": 0.3}})
    }

    #[test]
    fn the_floor_clears_the_ground_at_full_bump_and_the_top_stays() {
        let hull = vec![[1.0, 0.2, 1.0], [1.0, -0.3, 1.0], [-1.0, 0.2, -1.0], [-1.0, -0.3, -1.0]];
        let wheels = [wheel(0.0), wheel(0.05)];
        let raised = raised_floor(&hull, &wheels, 0.25);
        assert!(raised.iter().all(|p| p[1] >= -0.1 - 1e-6));
        assert_eq!(raised.iter().map(|p| p[1]).fold(f32::MIN, f32::max), 0.2, "the top doesn't move");
        assert_eq!(raised_floor(&hull, &wheels, 0.0), hull, "no clearance asked, no change");
        let thin = raised_floor(&hull, &wheels, 10.0);
        assert!(thin.iter().all(|p| p[1] <= 0.2 && p[1] >= 0.2 - HULL_MIN_THICKNESS_M - 1e-6), "never thinner than the least thickness");
    }
}

#[cfg(test)]
mod nitrous_heat_tests {
    use super::*;
    use engine_sim::config::EngineConfig;
    use engine_sim::engine::Engine;

    fn firing(heatless: bool) -> Engine {
        let mut e = Engine::new(EngineConfig { nitrous_boost_gain: 0.3, nitrous_tank_seconds: 2.0, nitrous_heatless: heatless, ..Default::default() });
        e.nitrous_delivering = true;
        e
    }

    #[test]
    fn firing_nitrous_heats_the_engine_until_it_is_heatless() {
        let dcfg = DamageConfig::default();
        assert_eq!(nitrous_heat(&firing(false), &dcfg, 0.1), dcfg.engine_heat_nitrous_c_per_s * 0.1);
        assert_eq!(nitrous_heat(&firing(true), &dcfg, 0.1), 0.0);
    }

    #[test]
    fn a_tank_that_is_not_firing_adds_no_nitrous_heat() {
        let dcfg = DamageConfig::default();
        let mut e = firing(false);
        e.nitrous_delivering = false;
        assert_eq!(nitrous_heat(&e, &dcfg, 0.1), 0.0);
    }
}
