//! The player car as a whole: `scripts/car.gd`'s per-tick driving logic on top of the drivetrain, damage model and `vehicle.rs` suspension, driving one Jolt body.

use crate::damage::{Damage, DamageConfig, WHEEL_NAMES};
use crate::bushes::Bushes;
use crate::static_world::Trees;
use crate::tree_fall::{plough_keep, plough_restore_velocity, should_fell_sized, TreeFallConfig};
use crate::vehicle::{arr, quat_from_basis, Vehicle, WheelParams, STEP};
use crate::world::{DynamicRules, GodotWorld};
use crate::{BodySpec, Shape};
use engine_sim::geometry::{ground_camber, wheel_frame, AxleGeometry};
use engine_sim::drivetrain::{
    engine_config_from_json, Chassis, Controls, DriveMode, Drivetrain, DrivetrainConfig, WheelIn, WheelSpec,
};
use engine_sim::surface::Surface;
use gdcompat::{clampf, move_toward, wrapf, Basis, Transform3D, Vec3};
use serde_json::{json, Value};

const LEVEL_ASSIST_DAMPING: f32 = 0.35;
const SPIN_ASSIST_DAMPING: f64 = 0.35;
/// How soon a turn-rate gap counts as closed when it is turned into a yaw torque for the readout: the torque that would close it in this long.
const YAW_CLOSE_S: f64 = 0.25;

/// The turning story of one tick, in yaw torque about the centre of mass (N m, positive turns the nose left), for the H overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct YawReadout {
    /// What the steering input wants right now: the torque that would bring the car to its turn rate in `YAW_CLOSE_S`.
    pub wants: f64,
    /// The same for what the handling model asks for, eased toward the input (`steer_request_rate`).
    pub requested: f64,
    /// What the tyres make: the yaw moment of every tyre force this tick.
    pub tyres: f64,
    /// The spin assist's push.
    pub assist: f64,
    /// A full-scale torque for this car: its weight times half its wheelbase.
    pub scale: f64,
}
/// What the tyres twist the steering with, about each steered wheel's own steering axis (N m, positive = towards a left turn).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RackReadout {
    /// The sum over the steered wheels: what a steering wheel's motor would be asked to push against.
    pub torque: f64,
    /// Each wheel's share, in the car's wheel order (0 for an unsteered wheel).
    pub wheels: [f64; 4],
}
const GRAVITY: f64 = 9.8;
/// The project default (`physics/3d/default_angular_damp`), which the body adds to its own 0 in combine mode.
const ANGULAR_DAMP: f32 = 0.1;

/// One physics tick of driver input in `TickInput` layout: ten action strengths, then a bitmask of the actions that went down this tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct CarInput(pub [f32; 11]);

impl CarInput {
    const ACCELERATE: usize = 0;
    const BRAKE_REVERSE: usize = 1;
    const STEER_LEFT: usize = 2;
    const STEER_RIGHT: usize = 3;
    const HANDBRAKE: usize = 4;
    const SHIFT_UP: usize = 5;
    const SHIFT_DOWN: usize = 6;
    const NITROUS: usize = 7;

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

/// The `GameConfig` fields `car.gd` reads each tick.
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
    pub spin_assist_angle: f64,
    pub level_assist_torque: f64,
    pub level_assist_grounded: f64,
    pub redline_rpm: f64,
    pub deep_snow_drag: f64,
    pub crosswind_gust_wavelength_m: f64,
    pub crosswind_nose_on_fraction: f64,
}

/// A weather condition's crosswind, as `Crosswind.wind_params` resolves it: a steady push plus a seeded gust along a world heading.
#[derive(Clone, Copy, Debug)]
pub struct Wind {
    pub strength: f64,
    pub gust: f64,
    pub dir_deg: f64,
    pub seed: i64,
}

/// `Crosswind.magnitude_at`: signed force along the wind heading, a pure function of metres driven and the seed.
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
            // Godot dumps have no such key: off.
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
            // Godot dumps have no such key: off.
            spin_assist_accel: c["spin_assist_accel"].as_f64().unwrap_or(0.0),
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
        cooling_failure_hp_fraction: num(c, "cooling_failure_hp_fraction"),
        overheat_temp_threshold_c: num(c, "overheat_temp_threshold_c"),
        engine_temp_max_c: num(c, "engine_temp_max_c"),
        engine_heat_c_per_s: num(c, "engine_heat_c_per_s"),
        // The recorded car setups predate the next keys read this way; fitting a car then supplies them.
        engine_heat_nitrous_c_per_s: c["engine_heat_nitrous_c_per_s"].as_f64().unwrap_or(0.0),
        engine_cooling_retain_per_s: num(c, "engine_cooling_retain_per_s"),
        engine_cooling_still_share: c["engine_cooling_still_share"].as_f64().unwrap_or(1.0),
        engine_cooling_ref_mps: c["engine_cooling_ref_mps"].as_f64().unwrap_or(1.0),
        overheat_hp_drain_per_s: num(c, "overheat_hp_drain_per_s"),
        damage_regen_hp_per_s: num(c, "damage_regen_hp_per_s"),
        damage_misfire_health_threshold: num(c, "damage_misfire_health_threshold"),
        damage_misfire_level_max: num(c, "damage_misfire_level_max"),
        damage_rev_limit_min_fraction: num(c, "damage_rev_limit_min_fraction"),
        damage_wheel_toe_gain: num(c, "damage_wheel_toe_gain"),
        damage_wheel_toe_max: num(c, "damage_wheel_toe_max"),
        damage_damper_wear_gain: c["damage_damper_wear_gain"].as_f64().unwrap_or(0.0),
        damage_damper_wear_max: c["damage_damper_wear_max"].as_f64().unwrap_or(0.0),
    }
}

fn vec3_of(v: &Value) -> Vec3 {
    Vec3::new(v[0].as_f64().unwrap() as f32, v[1].as_f64().unwrap() as f32, v[2].as_f64().unwrap() as f32)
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

/// The wheel angle, away from the front axle's own direction of travel, that gives the most cornering grip: where full steering points.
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
    /// The player's steering choice: on, the wheels chase the asked-for turn rate and catch slides; off, the input only picks a share of grip.
    pub steer_assist: bool,
    /// A racing wheel is driving: the steering input is the front wheel angle as a share of full lock, with no turn-rate request, counter-steer or assists in between.
    pub direct_steering: bool,
    pub handbrake_locked: bool,
    pub approach_velocity: Vec3,
    /// How far each wheel node turned this tick from ground roll (radians, forward positive); Godot's wheel node does this on its own and the drawn tyre ends up offset by it.
    pub wheel_roll: Vec<f32>,
    /// Brake lamp level 0..1: the driver's foot brake before it is scaled for steering, not the automatic hold that parks a stopped car (`car.gd` `brake_lamp`).
    pub brake_lamp: f64,
    fall: TreeFallConfig,
    pub weather: String,
    pub wind: Option<Wind>,
    pub wind_odometer: f64,
    /// The collision hull's corners in body space, [top, bottom] per corner walked round the car.
    pub hull_points: Vec<[f32; 3]>,
    /// This tick's spin-assist yaw torque (N m, positive turns the nose left), for the debug arrows.
    pub steer_assist_readout: f64,
    pub yaw: YawReadout,
    /// The steering torque the tyres make this tick (see `read_rack`).
    pub rack: RackReadout,
    /// The steering input as the handling model asks for it: eased toward the real input at `steer_request_rate`.
    pub steer_request: f64,
    /// This tick's wanted and requested turn rates about the car's up axis (rad/s), for `yaw`.
    yaw_rates: Option<(f64, f64)>,
    /// Tree indices the car felled since the game last drained this.
    pub felled_trees: Vec<u32>,
    pending_reset: Option<Transform3D>,
    /// The body without cargo, and the car and cargo mass it was last given.
    front_axle: Vec3,
    rear_axle: Vec3,
}

/// The least height the collision hull keeps between its raised floor and its top.
const HULL_MIN_THICKNESS_M: f32 = 0.1;

/// `hull` with every point below the floor lifted onto it: the floor is `clearance` above where the ground is when the highest wheel's
/// suspension is fully compressed (hardpoint, less the compressed spring, less the tyre). Never past `HULL_MIN_THICKNESS_M` under the top.
pub fn raised_floor(hull: &[[f32; 3]], wheels: &[Value], clearance: f32) -> Vec<[f32; 3]> {
    let bumped = wheels
        .iter()
        .filter_map(|w| {
            let (p, h) = (&w["props"], vec3_of(&w["hardpoint"]));
            let f = |k: &str| p[k].as_f64().map(|v| v as f32);
            Some(h.y - (f("wheel_rest_length")? - f("suspension_travel")?).max(0.0) - f("wheel_radius")?)
        })
        .fold(f32::MIN, f32::max);
    if clearance <= 0.0 || bumped == f32::MIN {
        return hull.to_vec();
    }
    let top = hull.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
    let floor = (bumped + clearance).min(top - HULL_MIN_THICKNESS_M);
    hull.iter().map(|p| [p[0], p[1].max(floor), p[2]]).collect()
}

impl Car {
    /// `spawn` for a `CarSetup` built by the `config` crate.
    pub fn spawn_from(gw: &mut GodotWorld, setup: &config::CarSetup, pos: [f32; 3], rot: [f32; 4], game_seed: i64) -> Car {
        Car::spawn(gw, &setup.to_json(), pos, rot, game_seed)
    }

    /// Builds the car from the `car_setup.json` the Godot run wrote and drops its body into `gw` at `pos`/`rot`.
    pub fn spawn(gw: &mut GodotWorld, setup: &Value, pos: [f32; 3], rot: [f32; 4], game_seed: i64) -> Car {
        let config = &setup["config"];
        let body = &setup["body"];
        let mass = body["mass"].as_f64().unwrap() as f32;
        let com = vec3_of(&body["center_of_mass"]);
        let hull: Vec<[f32; 3]> = body["shapes"][0]["points"].as_array().expect("car_setup.json has no hull points").iter().map(|p| [0, 1, 2].map(|i| p[i].as_f64().unwrap() as f32)).collect();
        let extent = |h: &[[f32; 3]]| (0..3).map(|k| h.iter().map(|p| p[k]).fold(f32::MIN, f32::max) - h.iter().map(|p| p[k]).fold(f32::MAX, f32::min)).fold(f32::MAX, f32::min);
        let authored = Shape::convex_hull(&hull, crate::static_world::margin(extent(&hull))).with_center_of_mass(arr(com));
        // The body collides with a hull whose floor is raised clear of the ground at full bump, so a bottomed-out landing hits on the
        // tyres and bump stops rather than the floor; its mass, centre of mass and inertia stay the authored hull's, so it handles the same.
        let hull = raised_floor(&hull, setup["wheels"].as_array().map_or(&[][..], Vec::as_slice), config["hull_floor_clearance_m"].as_f64().unwrap_or(0.0) as f32);
        let shape = Shape::convex_hull(&hull, crate::static_world::margin(extent(&hull))).with_center_of_mass(arr(com));
        let id = gw.add_dynamic(&shape, pos, rot, BodySpec { mass, ..BodySpec::default() }, DynamicRules { angular_damp: ANGULAR_DAMP, ..DynamicRules::default() });
        gw.world.set_mass_from(id, &authored, mass);

        let wheels = setup["wheels"].as_array().unwrap();
        // A car with a damping ratio gets its dampers worked out from its springs, rebound 1.5 times compression.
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
        // How far each spring is compressed standing still: the axle's share of the weight over the spring's force per metre.
        // The share comes from where the centre of mass sits between the axles, so a car with a heavy nose sits lower there.
        {
            let (mut zf, mut zr, mut nf, mut nr) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for p in &params {
                if p.traction {
                    zr += p.hardpoint.z as f64;
                    nr += 1.0;
                } else {
                    zf += p.hardpoint.z as f64;
                    nf += 1.0;
                }
            }
            if nf > 0.0 && nr > 0.0 && (zr / nr - zf / nf).abs() > 1e-3 {
                let (zf, zr) = (zf / nf, zr / nr);
                let front_share = ((zr - com.z as f64) / (zr - zf)).clamp(0.0, 1.0);
                for p in params.iter_mut() {
                    let (axle_share, n) = if p.traction { (1.0 - front_share, nr) } else { (front_share, nf) };
                    let rate = p.stiffness as f64 * mass as f64;
                    if rate > 0.0 {
                        p.ride_compression = (mass as f64 * GRAVITY * axle_share / n / rate) as f32;
                    }
                }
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
                    wheel_radius: f("wheel_radius"),
                    rest_length: f("wheel_rest_length"),
                    suspension_stiffness: f("suspension_stiffness"),
                    damping_compression: p.damping_compression as f64,
                    damping_relaxation: p.damping_relaxation as f64,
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

        let mode = DriveMode::from_index(setup["drive_mode"].as_i64().unwrap());
        let drivetrain = Drivetrain::new(
            DrivetrainConfig::from_json(config, &setup["weather_grip"]),
            engine_config_from_json(config),
            mode,
            specs,
        );
        Car {
            id,
            vehicle: Vehicle::new(id, mass, params),
            drivetrain,
            damage: Damage::new(game_seed),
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
            wheel_roll: Vec::new(),
            brake_lamp: 0.0,
            fall: TreeFallConfig { tree_fell_speed_kmh: config["tree_fell_speed_kmh"].as_f64().unwrap(), tree_plough_keep_max: config["tree_plough_keep_max"].as_f64().unwrap() },
            weather: config["weather"].as_str().unwrap_or("dry").to_string(),
            wind: (config["weather"].as_str() == Some("storm")).then(|| Wind {
                strength: num(config, "storm_wind_strength"),
                gust: num(config, "storm_wind_gust"),
                dir_deg: num(config, "storm_wind_dir_deg"),
                seed: config["track_seed"].as_i64().unwrap_or(0),
            }),
            wind_odometer: 0.0,
            hull_points: hull,
            steer_assist_readout: 0.0,
            yaw: YawReadout::default(),
            rack: RackReadout::default(),
            steer_request: 0.0,
            yaw_rates: None,
            felled_trees: Vec::new(),
            pending_reset: None,
            front_axle: front,
            rear_axle: rear,
        }
    }

    pub fn mass(&self) -> f64 {
        self.vehicle.mass as f64
    }

    pub fn is_grounded(&self) -> bool {
        self.vehicle.wheels_in_contact() >= 3
    }

    /// `car.gd _physics_process`: read the input, step the drivetrain and queue every force and torque the car adds before Jolt steps.
    pub fn physics_process(&mut self, gw: &mut GodotWorld, input: &CarInput, surface: Option<&dyn Surface>) {
        let delta = 1.0 / 60.0;
        let lv = self.vehicle.linear_velocity;
        self.approach_velocity = lv;
        let live = !self.controls_locked;
        {
            let engine = &mut self.drivetrain.engine;
            engine.nitrous_active = live && input.pressed(CarInput::NITROUS);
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
            .map(|(w, p)| {
                let frame = wheel_frame(&p.geometry, p.side, p.travel_from_ride(w.suspension_length), w.steering, p.radius as f64, p.steers);
                // The tyre's lean off the ground (its camber on the car plus how far the ground tilts under it), towards the car's right.
                let lean = if cambered && w.in_contact {
                    let n = self.vehicle.transform.basis.transposed().xform(w.contact_normal);
                    p.side * ground_camber(frame.camber, p.side, n)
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
        let throttle = if live { input.axis(CarInput::BRAKE_REVERSE, CarInput::ACCELERATE) } else { 0.0 };
        let fwd_pedal = throttle.max(0.0);
        let rev_pedal = (-throttle).max(0.0);
        let lv = self.vehicle.linear_velocity;
        let nose = -self.vehicle.transform.basis.column(2);
        let forward_speed = lv.dot(nose) as f64;
        let moving_forward = forward_speed > 1.0;
        let rear_omega = self.drivetrain.rear_omega;
        let engine = &mut self.drivetrain.engine;
        let (mut drive, mut brake_input, mut brake_hold) = (0.0f64, 0.0f64, false);
        if engine.auto {
            if rev_pedal > 0.0 && moving_forward {
                brake_input = 1.0;
            } else if rev_pedal > 0.0 {
                if engine.select_reverse(rear_omega) {
                    drive = rev_pedal;
                } else {
                    brake_input = 1.0;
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
            if engine.gear < 0 {
                drive = rev_pedal;
                brake_input = fwd_pedal;
            } else {
                drive = fwd_pedal;
                brake_input = rev_pedal;
            }
            if drive < 0.01 && brake_input < 0.01 && speed < 2.0 {
                brake_input = 1.0;
                brake_hold = true;
            }
        }
        self.brake_lamp = if brake_hold { 0.0 } else { brake_input };
        let handbrake = self.controls_locked || self.handbrake_locked || input.pressed(CarInput::HANDBRAKE);
        let pinned = brake_input >= 1.0;
        DriveInputs { drive, brake_input, handbrake, declutch: handbrake, pinned }
    }

    fn yaw(&self) -> f64 {
        let fwd = self.vehicle.transform.basis.column(2);
        (fwd.x as f64).atan2(fwd.z as f64)
    }

    fn apply_parking_hold(&mut self, gw: &mut GodotWorld, braked: bool, speed: f64, delta: f64) {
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

    fn apply_heading_hold(&mut self, gw: &mut GodotWorld) {
        let k = self.tuning.parking_hold_stiffness;
        if k <= 0.0 {
            return;
        }
        let error = wrapf(self.hold_anchor_yaw - self.yaw(), -std::f64::consts::PI, std::f64::consts::PI);
        let rate = self.vehicle.angular_velocity.y as f64;
        let accel = error * k - rate * 2.0 * k.sqrt();
        self.add_angular_accel(gw, Vec3::UP, accel);
    }

    /// Turns the body about `axis` at `accel` rad/s² whatever its inertia, returning the torque that took.
    fn add_angular_accel(&self, gw: &mut GodotWorld, axis: Vec3, accel: f64) -> f64 {
        let inv_tensor = Basis { rows: gw.world.mass_state(self.id).inv_inertia_world };
        if inv_tensor.determinant() == 0.0 {
            return 0.0;
        }
        let torque = scale(inv_tensor.inverse().xform(axis), accel);
        gw.world.add_torque(self.id, arr(torque));
        torque.dot(axis) as f64
    }

    /// The aero downforce as (world point, force) at the front and rear axle.
    pub fn downforce(&self) -> [(Vec3, Vec3); 2] {
        let basis = self.vehicle.transform.basis;
        let per_unit = scale(-basis.column(1), self.vehicle.linear_velocity.length_squared() as f64);
        let at = |axle: Vec3| self.vehicle.transform.origin + basis.xform(axle);
        [(at(self.front_axle), scale(per_unit, self.tuning.downforce_front)), (at(self.rear_axle), scale(per_unit, self.tuning.downforce_rear))]
    }

    fn apply_aero(&mut self, gw: &mut GodotWorld, delta: f64) {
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

    /// Deep-snow bog, per wheel at its contact, weighted by how far off the road that wheel is.
    /// Fills `yaw` for the overlay from this tick's turn rates, tyre moment and assist.
    fn read_yaw(&mut self, gw: &GodotWorld, tyres: f64) {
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

    /// The tyres' twist on each steered wheel about its steering axis: the patch's force times its lever arm from where the axis
    /// meets the ground, projected on the axis. The lever is the mechanical trail and scrub (from the geometry, which moves with
    /// suspension travel) plus the tyre's own pneumatic trail, which fades as the tyre reaches its grip limit.
    fn read_rack(&mut self, delta: f64) {
        let basis = self.vehicle.transform.basis;
        let pneumatic = self.drivetrain.cfg.camber.pneumatic_trail_m;
        let mut rack = RackReadout::default();
        for (i, (p, w)) in self.vehicle.params.iter().zip(&self.vehicle.wheels).enumerate() {
            let c = &self.drivetrain.contacts[i];
            if !p.steers || !c.live || i >= rack.wheels.len() {
                continue;
            }
            let frame = wheel_frame(&p.geometry, p.side, p.travel_from_ride(w.suspension_length), w.steering, p.radius as f64, true);
            let trail = frame.trail_m as f64 + pneumatic * (1.0 - c.slip_use).max(0.0);
            // From the axis's foot on the ground to the contact patch, in the car's frame (+z is behind the car).
            let arm = basis.xform(Vec3::new(-frame.axis_ground.x, 0.0, trail as f32));
            let force = c.fwd * (c.impulse_long / delta) as f32 + c.side * (c.impulse_lat / delta) as f32;
            let twist = arm.cross(force).dot(basis.xform(frame.axis_dir)) as f64;
            rack.wheels[i] = twist;
            rack.torque += twist;
        }
        self.rack = rack;
    }

    fn apply_deep_snow_drag(&mut self, gw: &mut GodotWorld) {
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

    /// The storm's lateral push: fixed world heading, stronger the more broadside the car is.
    fn apply_crosswind(&mut self, gw: &mut GodotWorld, delta: f64) {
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

    /// `car.gd reset_to`: queue a teleport applied after the next step, zero motion and release the parking hold.
    pub fn reset_to(&mut self, gw: &mut GodotWorld, xform: Transform3D) {
        gw.world.set_active(self.id, true);
        gw.world.set_body_state(self.id, arr(xform.origin), quat_from_basis(&xform.basis), [0.0; 3], [0.0; 3]);
        self.pending_reset = Some(xform);
        self.suppress_impact_frames = 2;
        self.steering = 0.0;
        self.hold_anchor_set = false;
        self.drivetrain.rear_omega = 0.0;
        self.drivetrain.front_omega.iter_mut().for_each(|o| *o = 0.0);
        self.drivetrain.engine.reset();
        self.vehicle.sync(gw);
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
            // The hands do the driving: the wheel's angle is the road wheels' angle, at once (the wheel itself has the inertia).
            self.steer_request = steer_input;
            self.steering = clampf(steer_input * t.steer_limit, -t.steer_limit, t.steer_limit);
            self.apply_wheel_steering();
            return;
        }
        let given = if steer_demand <= t.steer_deadzone { 0.0 } else { steer_input };
        // The handling model asks for an eased copy of the input, so a key's full lock comes in over a moment rather than a tick.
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
            // The input asks for a turn rate, as a share of the fastest turn grip allows, on top of turning the nose back toward the direction of travel; the wheels aim to close the gap.
            let up = self.vehicle.transform.basis.column(1);
            let max_rate = t.yaw_rate_scale.max(0.01) * (self.drivetrain.grip_force() / self.mass()).max(0.1) / front.v_long.abs().max(t.tire_norm_floor);
            let turn = self.vehicle.angular_velocity.dot(up) as f64 * signf(front.v_long) / max_rate;
            // Pointing the nose back where the car is going only counts near a centred stick, so holding steer can hold a drift.
            let straighten = |s: f64| if t.yaw_straighten_until > 0.0 { clampf(1.0 - s.abs() / t.yaw_straighten_until, 0.0, 1.0) } else { 1.0 };
            let slip_turn = self.chassis_slip_angle() / max_rate;
            let wanted = clampf(input + slip_turn * straighten(input), -1.0, 1.0);
            let raw = clampf(given + slip_turn * straighten(given), -1.0, 1.0);
            let dir = signf(front.v_long);
            self.yaw_rates = Some((raw * max_rate * dir, wanted * max_rate * dir));
            let gain = if self.steer_assist { t.yaw_hold_gain } else { 0.0 };
            let share = clampf(input + gain * (wanted - turn), -1.0, 1.0);
            // Near a standstill there is no direction of travel to aim from, so the input turns the wheels directly.
            let aimed = null_angle + share * peak_grip_angle(front.slip_peak);
            // On the power in a slide, AWD fronts pull the way they point, so they turn into the corner while the driven rears keep pushing.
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
        self.apply_wheel_steering();
    }

    /// Hands the steering angle (and the damage toe and damper wear) to each wheel.
    fn apply_wheel_steering(&mut self) {
        for (p, w) in self.vehicle.params.iter().zip(self.vehicle.wheels.iter_mut()) {
            let toe = WHEEL_NAMES.iter().position(|n| *n == p.name).map_or(0.0, |i| self.damage.wheel_toe[i]);
            let base = if p.traction { 0.0 } else { self.steering };
            w.steering = (base + toe) as f32;
            w.damper_wear = WHEEL_NAMES.iter().position(|n| *n == p.name).map_or(0.0, |i| self.damage.damper_wear[i]) as f32;
        }
    }

    fn chassis_slip_angle(&self) -> f64 {
        let local = self.vehicle.transform.basis.transposed().xform(self.vehicle.linear_velocity);
        if local.x * local.x + local.z * local.z <= 4.0 || local.z >= 0.0 {
            return 0.0;
        }
        ((-local.x) as f64).atan2((-local.z) as f64)
    }

    fn apply_spin_protection(&mut self, gw: &mut GodotWorld, handbrake: bool) {
        let t = &self.tuning;
        if t.spin_assist_accel > 0.0 && t.spin_assist_angle > 0.0 && !handbrake {
            let slip = self.chassis_slip_angle();
            let excess = slip.abs() - t.spin_assist_angle;
            if excess > 0.0 {
                let spin_scale = clampf(excess / t.spin_assist_angle, 0.0, 1.0);
                let up = self.vehicle.transform.basis.column(1);
                let yaw_rate = self.vehicle.angular_velocity.dot(up) as f64;
                let yaw = spin_scale * t.spin_assist_accel * (signf(slip) - yaw_rate * SPIN_ASSIST_DAMPING);
                self.steer_assist_readout += self.add_angular_accel(gw, up, yaw);
            }
        }
    }

    fn apply_level_assist(&mut self, gw: &mut GodotWorld) {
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

    /// What follows the Jolt step: `car.gd _integrate_forces` (impact damage, regen, thermal) then the suspension sync.
    pub fn after_step(&mut self, gw: &mut GodotWorld, mut trees: Option<&mut Trees>) {
        let mut s = gw.world.body_state(self.id);
        if let Some(x) = self.pending_reset.take() {
            gw.world.set_body_state(self.id, arr(x.origin), quat_from_basis(&x.basis), [s[7], s[8], s[9]], [s[10], s[11], s[12]]);
            self.suppress_impact_frames = 2;
            self.vehicle.sync(gw);
            return;
        }
        let mut state_lv = Vec3::new(s[7], s[8], s[9]);
        if let Some(trees) = trees.as_deref_mut() {
            if let Some(v) = self.react_to_trees(gw, trees, state_lv) {
                gw.world.set_body_state(self.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], arr(v), [s[10], s[11], s[12]]);
                s = gw.world.body_state(self.id);
                state_lv = v;
            }
        }
        let step = STEP as f64;
        if self.suppress_impact_frames > 0 {
            self.suppress_impact_frames -= 1;
        } else {
            let dv = (self.approach_velocity - state_lv).length() as f64;
            self.damage.register_deceleration(dv, step, Vec3::new(s[0], s[1], s[2]), &self.dcfg);
        }
        self.damage.regen(step, &self.dcfg);
        if self.damage.thermal {
            let red = self.tuning.redline_rpm.max(1.0);
            if self.drivetrain.engine.nitrous_delivering {
                self.damage.engine_temp += self.dcfg.engine_heat_nitrous_c_per_s * step;
            }
            self.damage.thermal_step(step, self.drivetrain.engine.rpm() / red, self.vehicle.linear_velocity.length() as f64, &self.dcfg);
        }
        self.vehicle.sync(gw);
        self.update_wheel_roll();
    }

    /// `VehicleBody3D`'s own wheel turn: ground speed along the steered wheel's forward over the radius; an airborne wheel keeps its last turn, fading by 1% a tick.
    fn update_wheel_roll(&mut self) {
        let v = &self.vehicle;
        self.wheel_roll.resize(v.wheels.len(), 0.0);
        for ((r, w), p) in self.wheel_roll.iter_mut().zip(&v.wheels).zip(&v.params) {
            if !w.in_contact {
                *r *= 0.99;
                continue;
            }
            let (s, c) = w.steering.sin_cos();
            let mut forward = v.transform.basis.xform(Vec3::new(-s, 0.0, -c));
            forward = forward - w.contact_normal * forward.dot(w.contact_normal);
            let velocity = self.approach_velocity + v.angular_velocity.cross(w.contact_point - v.transform.origin);
            *r = forward.dot(velocity) * STEP / p.radius;
        }
    }

    /// The tree half of `_integrate_forces`: fell every tree the hull touched fast enough, and give back some of the shed forward speed when nothing solid is left. Returns the new linear velocity when it changes.
    fn react_to_trees(&mut self, gw: &mut GodotWorld, trees: &mut Trees, state_lv: Vec3) -> Option<Vec3> {
        let approach = self.approach_velocity;
        let speed = approach.length() as f64;
        let mut keep = 1.0f64;
        let mut any_felled = false;
        let mut solid = false;
        let mut felled = Vec::new();
        for c in gw.world.contacts() {
            let (other, sub) = if c.a == self.id { (c.b, c.sub_b) } else if c.b == self.id { (c.a, c.sub_a) } else { continue };
            let Some((idx, size)) = trees.hit(other, sub) else { continue };
            if should_fell_sized(speed, size, &self.fall) {
                felled.push(idx);
                keep = keep.min(plough_keep(size, &self.fall));
                any_felled = true;
            } else {
                solid = true;
            }
        }
        for idx in felled {
            trees.fell(gw, idx);
            self.felled_trees.push(idx as u32);
        }
        (any_felled && !solid).then(|| plough_restore_velocity(approach, state_lv, keep, speed))
    }

    /// One whole game tick: `physics_process`, the Jolt step, then `after_step`.
    pub fn tick(&mut self, gw: &mut GodotWorld, input: &CarInput, surface: Option<&dyn Surface>, trees: Option<&mut Trees>, bushes: Option<&mut Bushes>) {
        self.physics_process(gw, input, surface);
        if let Some(b) = bushes {
            b.step(self, gw);
        }
        gw.step(STEP);
        self.after_step(gw, trees);
    }

    /// The `Car.snapshot()` dictionary the Godot replay records at the top of a tick.
    pub fn snapshot(&self, gw: &GodotWorld) -> Value {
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
                "invulnerable": d.invulnerable, "max_hp": d.max_hp, "rng_state": d.rng_state as i64, "thermal": d.thermal,
                "wheel_toe": toe,
                "damper_wear": d.damper_wear,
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
        // The highest wheel at full bump puts the ground at 0.05 - 0.1 - 0.3 = -0.35, so the floor is at -0.1.
        assert!(raised.iter().all(|p| p[1] >= -0.1 - 1e-6));
        assert_eq!(raised.iter().map(|p| p[1]).fold(f32::MIN, f32::max), 0.2, "the top doesn't move");
        assert_eq!(raised_floor(&hull, &wheels, 0.0), hull, "no clearance asked, no change");
        let thin = raised_floor(&hull, &wheels, 10.0);
        assert!(thin.iter().all(|p| p[1] <= 0.2 && p[1] >= 0.2 - HULL_MIN_THICKNESS_M - 1e-6), "never thinner than the least thickness");
    }
}
