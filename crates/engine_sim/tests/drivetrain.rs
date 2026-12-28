//! Drives a four-wheeled drivetrain without a physics world and checks the forces and wheel speeds against hand calculation.

use engine_sim::config::EngineConfig;
use engine_sim::drivetrain::*;
use engine_sim::geometry::CamberTyre;
use gdcompat::{Basis, Transform3D, Vec3};
use serde_json::json;
use std::f32::consts::FRAC_PI_2;

const DT: f64 = 1.0 / 60.0;
const RADIUS: f64 = 0.3;
const LOAD: f64 = 3000.0;
const SLIDING: f64 = 0.7;
const AXLE_INERTIA: f64 = 1.3;
const SPEEDS_HELD: f64 = 1e9;
const COAST: Controls = Controls { throttle: 0.0, brake: 0.0, handbrake: false, declutch: true };
const POWER: Controls = Controls { throttle: 1.0, brake: 0.0, handbrake: false, declutch: false };
const BRAKE: Controls = Controls { throttle: 0.0, brake: 1.0, handbrake: false, declutch: true };
const ALL_MODES: [DriveMode; 3] = [DriveMode::Rwd, DriveMode::Awd, DriveMode::Fwd];

fn close(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} is not {b}");
}

fn cfg() -> DrivetrainConfig {
    DrivetrainConfig {
        wheel_radius: RADIUS,
        axle_inertia: AXLE_INERTIA,
        wheel_friction_slip_front: 1.0,
        wheel_friction_slip_rear: 1.0,
        global_grip_mult: 1.0,
        brake_grip_mult: 1.0,
        brake_bias_front: 0.5,
        traction_ellipse_ratio: 1.0,
        tire_norm_floor: 1.0,
        tire_slip_peak: 0.1,
        sliding_grip_ratio: SLIDING,
        tire_fall_span: 1.0,
        ..Default::default()
    }
}

fn held() -> DrivetrainConfig {
    DrivetrainConfig { axle_inertia: SPEEDS_HELD, ..cfg() }
}

struct Rig {
    d: Drivetrain,
    chassis: Chassis,
    wheels: Vec<WheelIn>,
}

impl Rig {
    fn new(cfg: DrivetrainConfig, mode: DriveMode) -> Self {
        let spec = |name: &str, x: f32, front: bool| WheelSpec {
            name: name.into(),
            use_as_traction: !front,
            use_as_steering: front,
            hardpoint: Vec3::new(x, 0.5, if front { -1.0 } else { 1.0 }),
            down: Vec3::new(0.0, -1.0, 0.0),
            wheel_radius: RADIUS,
            rest_length: 0.2,
            suspension_stiffness: 30.0,
            damping_compression: 2.0,
            damping_relaxation: 1.0,
        };
        let specs = vec![spec("fl", -1.0, true), spec("fr", 1.0, true), spec("rl", -1.0, false), spec("rr", 1.0, false)];
        let wheels = specs
            .iter()
            .map(|s| WheelIn { in_contact: true, contact_point: s.hardpoint + Vec3::new(0.0, -0.4, 0.0), contact_normal: Vec3::new(0.0, 1.0, 0.0), ..Default::default() })
            .collect();
        let chassis = Chassis { transform: Transform3D::IDENTITY, linear_velocity: Vec3::ZERO, angular_velocity: Vec3::ZERO, mass: 1000.0, sprung_mass: 1000.0 };
        Rig { d: Drivetrain::new(cfg, EngineConfig::default(), mode, specs), chassis, wheels }
    }

    fn airborne(cfg: DrivetrainConfig, mode: DriveMode) -> Self {
        let mut rig = Rig::new(cfg, mode);
        rig.wheels.fill(WheelIn::default());
        rig
    }

    fn moving(mut self, right: f32, forward: f32) -> Self {
        self.chassis.linear_velocity = Vec3::new(right, 0.0, -forward);
        self
    }

    fn rolling_at(mut self, speed: f64) -> Self {
        self.d.wheel_w.fill(speed / RADIUS);
        self
    }

    fn step(&mut self, ctl: Controls) -> DriveOut {
        self.d.step(&self.chassis, &self.wheels, None, DT, &ctl).clone()
    }

    fn right_and_forward(&mut self, ctl: Controls) -> (f64, f64) {
        let total = self.step(ctl).forces.iter().fold(Vec3::ZERO, |sum, f| sum + f.0);
        (total.x as f64, -total.z as f64)
    }
}

#[test]
fn a_suspension_pushes_by_its_compression_and_the_damping_of_its_direction() {
    let mut rig = Rig::new(cfg(), DriveMode::Rwd);
    let load = |rig: &Rig| rig.d.wheel_normal_force(&rig.chassis, 1, &rig.wheels[1]);
    close(load(&rig), LOAD, 1.0);
    rig.chassis.linear_velocity = Vec3::new(0.0, -1.0, 0.0);
    close(load(&rig), LOAD + 2000.0, 1.0);
    rig.chassis.linear_velocity = Vec3::new(0.0, 1.0, 0.0);
    close(load(&rig), LOAD - 1000.0, 1.0);
    rig.chassis.linear_velocity = Vec3::new(0.0, 100.0, 0.0);
    assert_eq!(load(&rig), 0.0, "a spring never pulls the car down");
    rig.chassis.linear_velocity = Vec3::ZERO;
    rig.chassis.angular_velocity = Vec3::new(0.0, 0.0, 1.0);
    close(load(&rig), LOAD - 1000.0, 1.0);
    rig.wheels[1].in_contact = false;
    assert_eq!(load(&rig), 0.0);
}

#[test]
fn a_point_on_the_body_moves_with_the_car_and_its_rotation_about_the_origin() {
    let chassis = Chassis {
        transform: Transform3D::new(Basis::IDENTITY, Vec3::new(5.0, 2.0, 1.0)),
        linear_velocity: Vec3::new(1.0, 0.0, 0.0),
        angular_velocity: Vec3::new(0.0, 0.0, 2.0),
        mass: 1.0,
        sprung_mass: 1.0,
    };
    assert_eq!(chassis.velocity_at(Vec3::new(6.0, 2.0, 1.0)), Vec3::new(1.0, 2.0, 0.0));
}

#[test]
fn a_steered_wheel_turns_about_the_cars_own_up_and_stays_flat_on_the_ground() {
    let mut rig = Rig::new(cfg(), DriveMode::Rwd);
    let tilt = Basis::axis_angle(Vec3::new(0.48, 0.6, 0.64), 1.1);
    rig.chassis.transform = Transform3D::new(tilt, Vec3::ZERO);
    for steering in [-0.5f32, 0.4] {
        let wheel = WheelIn { steering, contact_normal: tilt.column(1), ..Default::default() };
        let heading = rig.d.wheel_forward(&rig.chassis, &wheel);
        let expected = -tilt.column(2) * steering.cos() - tilt.column(0) * steering.sin();
        assert!((heading - expected).length() < 1e-5, "{heading:?} is not {expected:?}");
    }
    let normal = Vec3::new(0.0, 0.8, 0.6);
    rig.chassis.transform = Transform3D::IDENTITY;
    let uphill = rig.d.wheel_forward(&rig.chassis, &WheelIn { contact_normal: normal, ..Default::default() });
    assert!((uphill - Vec3::new(0.0, 0.6, -0.8)).length() < 1e-5, "{uphill:?}");
}

#[test]
fn a_wheel_rolling_straight_at_ground_speed_makes_no_force() {
    let (right, forward) = Rig::new(held(), DriveMode::Rwd).moving(0.0, 10.0).rolling_at(10.0).right_and_forward(COAST);
    close(right, 0.0, 1.0);
    close(forward, 0.0, 1.0);
}

#[test]
fn locked_wheels_drag_against_the_way_the_car_slides() {
    for (vx, vf) in [(0.0, 10.0), (0.0, -10.0), (10.0, 0.0), (6.0, 8.0), (-6.0, 8.0)] {
        let (right, forward) = Rig::new(held(), DriveMode::Rwd).moving(vx, vf).right_and_forward(COAST);
        close(right, -4.0 * LOAD * SLIDING * vx as f64 / 10.0, 5.0);
        close(forward, -4.0 * LOAD * SLIDING * vf as f64 / 10.0, 5.0);
    }
}

#[test]
fn an_uneven_grip_ellipse_weights_slip_along_the_wheel_then_gives_back_less_force() {
    let mut rig = Rig::new(DrivetrainConfig { traction_ellipse_ratio: 2.0, ..held() }, DriveMode::Rwd).moving(6.0, 8.0);
    let (right, forward) = rig.right_and_forward(COAST);
    let slip = 1.6f64.hypot(0.6);
    close(right, -4.0 * LOAD * SLIDING * 0.6 / slip, 5.0);
    close(forward, -4.0 * LOAD * SLIDING * 1.6 / slip / 2.0, 5.0);
    close(rig.d.wheel_grip_usage(0), slip / 0.1, 1e-3);
}

#[test]
fn each_axle_grips_by_its_own_tyre() {
    let cfg = DrivetrainConfig { wheel_friction_slip_front: 1.0, wheel_friction_slip_rear: 0.5, ..held() };
    let mut rig = Rig::new(cfg, DriveMode::Rwd).moving(10.0, 0.0);
    rig.step(COAST);
    for (wheel, grip) in [(0, 1.0), (1, 1.0), (2, 0.5), (3, 0.5)] {
        close(rig.d.wheel_force_n(wheel), LOAD * SLIDING * grip, 2.0);
    }
    close(rig.d.grip_force(), LOAD * 3.0, 2.0);
}

#[test]
fn a_wider_tyre_grips_better_and_a_loaded_one_peaks_at_more_slip() {
    let cfg = DrivetrainConfig {
        tire_ref_pressure: LOAD,
        tire_load_sensitivity: 1.0,
        tire_stiffness_load_exponent: 1.0,
        wheel_width_front: 1.0,
        wheel_width_rear: 0.8,
        ..held()
    };
    let mut rig = Rig::new(cfg, DriveMode::Rwd);
    rig.step(COAST);
    close(rig.d.contacts[0].mu, 1.0, 1e-3);
    close(rig.d.contacts[2].mu, 0.8, 1e-3);
    close(rig.d.contacts[0].slip_peak, 0.1, 1e-4);
    close(rig.d.contacts[2].slip_peak, 0.125, 1e-4);
}

#[test]
fn better_brakes_grip_harder_only_while_the_pedal_slows_the_wheel() {
    let cfg = || DrivetrainConfig { brake_grip_mult: 1.5, ..held() };
    let forward = |speed: f64, ctl| Rig::new(cfg(), DriveMode::Rwd).moving(0.0, 10.0).rolling_at(speed).right_and_forward(ctl).1;
    let slide = 4.0 * LOAD * SLIDING;
    close(forward(0.0, BRAKE), -slide * 1.5, 5.0);
    close(forward(0.0, COAST), -slide, 5.0);
    close(forward(30.0, BRAKE), slide, 5.0);
    close(Rig::new(cfg(), DriveMode::Rwd).moving(0.0, -10.0).right_and_forward(BRAKE).1, slide * 1.5, 5.0);
}

#[test]
fn a_leaning_tyre_pushes_the_way_it_leans_and_loses_grip() {
    let force = |thrust: f64, grip_loss: f64, slide: f32, lean: f32| {
        let cfg = DrivetrainConfig { camber: CamberTyre { thrust, grip_loss, ..Default::default() }, ..held() };
        let mut rig = Rig::new(cfg, DriveMode::Rwd).moving(slide, 10.0).rolling_at(10.0);
        rig.wheels.iter_mut().for_each(|w| w.lean = lean);
        rig.right_and_forward(COAST).0
    };
    close(force(0.5, 0.0, 0.0, 0.2), 4.0 * LOAD, 5.0);
    close(force(0.5, 0.0, 0.0, -0.2), -4.0 * LOAD, 5.0);
    let upright = force(0.0, 2.0, 10.0, 0.0);
    close(force(0.0, 2.0, 10.0, 0.5) / upright, 0.5, 1e-3);
    close(force(0.0, 2.0, 10.0, 2.0), 0.0, 1e-3);
}

#[test]
fn a_launch_gets_extra_grip_from_revs_but_a_burnout_does_not() {
    let grip = |ctl: Controls, revs: f64| {
        let cfg = DrivetrainConfig { low_speed_grip_boost_kmh: 36.0, low_speed_grip_boost_max: 2.0, low_speed_grip_boost_rev_start: 0.5, ..held() };
        let mut rig = Rig::new(cfg, DriveMode::Rwd).moving(5.0, 0.0);
        rig.d.engine.omega = revs * rig.d.engine.redline_omega();
        rig.right_and_forward(ctl).0 / (-4.0 * LOAD * SLIDING)
    };
    close(grip(COAST, 1.0), 1.5, 0.02);
    close(grip(COAST, 0.75), 1.25, 0.02);
    close(grip(COAST, 0.4), 1.0, 1e-3);
    close(grip(BRAKE, 1.0), 1.5, 0.02);
    close(grip(Controls { throttle: 1.0, ..BRAKE }, 1.0), 1.0, 1e-3);
}

#[test]
fn a_crawling_car_loses_half_its_sideways_drift_a_tick_and_never_reverses_it() {
    let drift = 0.01f32;
    let cfg = DrivetrainConfig { tire_norm_floor: 0.001, ..held() };
    let (right, _) = Rig::new(cfg, DriveMode::Rwd).moving(drift, 0.0).right_and_forward(COAST);
    close(right * DT / 1000.0, -0.5 * drift as f64, 1e-5);
}

#[test]
fn a_leaning_tyre_nudges_a_crawling_car_no_harder_than_its_small_slip_allows() {
    let camber = CamberTyre { thrust: 0.5, ..Default::default() };
    let mut rig = Rig::new(DrivetrainConfig { tire_norm_floor: 0.01, camber, ..held() }, DriveMode::Rwd);
    rig.wheels.iter_mut().for_each(|w| w.lean = 0.2);
    let (right, _) = rig.right_and_forward(COAST);
    close(right * DT / 1000.0, 0.5 * 0.1 * 0.01, 1e-6);
}

#[test]
fn a_nearly_rolling_wheel_settles_on_ground_speed_without_overshooting() {
    let mut rig = Rig::new(cfg(), DriveMode::Rwd).moving(0.0, 1.0).rolling_at(1.05);
    rig.step(COAST);
    for i in 0..4 {
        close(rig.d.wheel_omega(i) * RADIUS, 1.0, 1e-5);
    }
}

#[test]
fn the_ground_slows_a_spinning_wheel_by_the_force_it_gives_the_car() {
    let mut rig = Rig::new(cfg(), DriveMode::Rwd).moving(0.0, 10.0).rolling_at(30.0);
    let (_, forward) = rig.right_and_forward(COAST);
    close(forward, 4.0 * LOAD * SLIDING, 5.0);
    let lost = LOAD * SLIDING * RADIUS / (AXLE_INERTIA / 2.0) * DT;
    for i in 0..4 {
        close(rig.d.wheel_omega(i), 30.0 / RADIUS - lost, 0.02);
    }
}

#[test]
fn tyre_forces_act_at_the_contact_with_only_part_of_its_height_rolling_the_body() {
    let mut rig = Rig::new(DrivetrainConfig { wheel_roll_influence: 0.25, ..held() }, DriveMode::Rwd);
    let place = Vec3::new(5.0, 2.0, 1.0);
    rig.chassis.transform.origin = place;
    rig.wheels.iter_mut().for_each(|w| w.contact_point = w.contact_point + place);
    let out = rig.step(COAST);
    assert_eq!(out.forces.len(), 8);
    for (i, at) in [Vec3::new(-1.0, 0.025, -1.0), Vec3::new(1.0, 0.025, -1.0), Vec3::new(-1.0, 0.025, 1.0), Vec3::new(1.0, 0.025, 1.0)].into_iter().enumerate() {
        assert!((out.forces[2 * i].1 - at).length() < 1e-5);
        assert!((out.forces[2 * i + 1].1 - at).length() < 1e-5);
    }
}

#[test]
fn the_engine_turns_only_the_wheels_the_layout_drives() {
    for (mode, front, rear) in [(DriveMode::Rwd, false, true), (DriveMode::Awd, true, true), (DriveMode::Fwd, true, false)] {
        let mut rig = Rig::airborne(DrivetrainConfig { diff_center_split_front: 0.3, ..cfg() }, mode);
        rig.step(POWER);
        for i in 0..4 {
            let driven = if i < 2 { front } else { rear };
            assert_eq!(rig.d.wheel_omega(i) > 0.0, driven, "{mode:?} wheel {i}");
            assert_eq!(rig.d.is_wheel_driven(i), driven, "{mode:?} wheel {i}");
        }
        assert_eq!(rig.d.rear_omega, rig.d.wheel_omega(2));
        if mode == DriveMode::Awd {
            close(rig.d.wheel_omega(0) / rig.d.wheel_omega(2), 0.3 / 0.7, 1e-6);
        }
    }
}

#[test]
fn an_axle_gains_the_same_speed_from_the_same_torque_wherever_it_is() {
    let speed = |mode, wheel: usize| {
        let mut rig = Rig::airborne(cfg(), mode);
        rig.step(POWER);
        rig.d.wheel_omega(wheel)
    };
    close(speed(DriveMode::Rwd, 2), speed(DriveMode::Fwd, 0), 1e-9);
}

#[test]
fn the_driveline_turns_at_the_mean_speed_of_the_driven_wheels() {
    for (mode, mean) in [(DriveMode::Rwd, 35.0), (DriveMode::Awd, 25.0), (DriveMode::Fwd, 15.0)] {
        let mut rig = Rig::airborne(cfg(), mode);
        rig.d.wheel_w = vec![10.0, 20.0, 30.0, 40.0];
        close(rig.d.driveline_omega(), mean, 1e-9);
    }
}

#[test]
fn a_locked_diff_joins_only_the_wheels_it_drives() {
    let speeds = |mode, centre: f64, handbrake: bool| {
        let mut rig = Rig::airborne(DrivetrainConfig { diff_lock_axle: 1.0, diff_lock_center: centre, ..cfg() }, mode);
        rig.d.wheel_w = vec![10.0, 20.0, 30.0, 40.0];
        rig.step(Controls { handbrake, ..COAST });
        rig.d.wheel_w.iter().map(|w| w.round()).collect::<Vec<_>>()
    };
    assert_eq!(speeds(DriveMode::Rwd, 1.0, false), [10.0, 20.0, 35.0, 35.0]);
    assert_eq!(speeds(DriveMode::Fwd, 1.0, false), [15.0, 15.0, 30.0, 40.0]);
    assert_eq!(speeds(DriveMode::Awd, 1.0, false), [25.0; 4]);
    assert_eq!(speeds(DriveMode::Awd, 1.0, true), [15.0, 15.0, 35.0, 35.0], "the handbrake opens the centre diff");
}

#[test]
fn brake_bias_shares_the_pedal_between_the_axles_and_the_handbrake_holds_only_the_rear() {
    let lost = |bias: f64, ctl| {
        let cfg = DrivetrainConfig { brake_bias_front: bias, brake_torque: 100.0, handbrake_torque: 300.0, ..cfg() };
        let mut rig = Rig::airborne(cfg, DriveMode::Rwd);
        rig.d.wheel_w.fill(50.0);
        rig.step(ctl);
        (50.0 - rig.d.wheel_omega(0), 50.0 - rig.d.wheel_omega(2))
    };
    let (front, rear) = lost(0.0, BRAKE);
    assert_eq!(front, 0.0);
    close(rear, 200.0 / AXLE_INERTIA * DT, 1e-9);
    let (all_front, none_rear) = lost(1.0, BRAKE);
    assert_eq!(none_rear, 0.0);
    close(all_front, rear, 1e-9);
    close(lost(0.25, BRAKE).0, all_front * 0.25, 1e-9);
    close(lost(0.25, BRAKE).1, rear * 0.75, 1e-9);
    close(lost(0.25, Controls { brake: 0.5, ..BRAKE }).0, all_front * 0.125, 1e-9);
    let (front, rear) = lost(0.5, Controls { handbrake: true, ..COAST });
    assert_eq!(front, 0.0);
    close(rear, 300.0 / AXLE_INERTIA * DT, 1e-9);
}

#[test]
fn a_hard_brake_stops_a_wheel_without_turning_it_backwards() {
    let mut rig = Rig::airborne(DrivetrainConfig { brake_torque: 1e6, ..cfg() }, DriveMode::Rwd);
    rig.d.wheel_w.fill(50.0);
    rig.step(BRAKE);
    assert_eq!(rig.d.wheel_w, vec![0.0; 4]);
}

#[test]
fn abs_eases_the_pedal_on_a_locking_axle_but_never_the_handbrake() {
    for mode in ALL_MODES {
        let lost = |abs_enabled: bool, handbrake: bool| {
            let cfg = DrivetrainConfig {
                abs_enabled,
                abs_release_ratio: 0.4,
                abs_min_speed: 2.0,
                brake_torque: 100.0,
                handbrake_torque: 70.0,
                wheel_friction_slip_front: 0.0,
                wheel_friction_slip_rear: 0.0,
                ..cfg()
            };
            let mut rig = Rig::new(cfg, mode).moving(0.0, 10.0).rolling_at(5.0);
            let start = rig.d.wheel_omega(0);
            rig.step(Controls { handbrake, ..BRAKE });
            (start - rig.d.wheel_omega(0), start - rig.d.wheel_omega(2))
        };
        let (front, rear) = lost(false, false);
        let (front_abs, rear_abs) = lost(true, false);
        close(front_abs / front, 0.6, 1e-9);
        close(rear_abs / rear, 0.6, 1e-9);
        close(lost(true, true).1 - rear_abs, 70.0 / AXLE_INERTIA * DT, 1e-9);
    }
}

#[test]
fn abs_latches_past_the_peak_and_lets_go_only_well_under_it() {
    let latched = |slip: f64, before: bool, speed: f32| {
        let cfg = DrivetrainConfig { abs_enabled: true, abs_slip_margin: 0.2, abs_min_speed: 2.0, ..held() };
        let mut rig = Rig::new(cfg, DriveMode::Rwd).moving(0.0, speed).rolling_at(speed as f64 * (1.0 - slip));
        rig.d.contacts.iter_mut().for_each(|c| c.abs_active = before);
        rig.step(BRAKE);
        rig.d.abs_light().unwrap()
    };
    assert!(latched(0.13, false, 10.0), "past the peak and its margin");
    assert!(!latched(0.11, false, 10.0), "inside the margin it stays off");
    assert!(latched(0.11, true, 10.0) && latched(0.09, true, 10.0), "inside the margin it stays on");
    assert!(!latched(0.07, true, 10.0), "well under the peak");
    assert!(!latched(-0.5, true, 10.0), "a spinning wheel is not a locking one");
    assert!(!latched(1.0, true, 1.0), "too slow for ABS");
}

#[test]
fn a_wheel_in_the_air_reads_no_grip_or_force() {
    let mut rig = Rig::new(held(), DriveMode::Rwd).moving(0.0, 10.0).rolling_at(10.8);
    rig.step(COAST);
    close(rig.d.wheel_grip_usage(2), 0.8, 1e-3);
    close(rig.d.wheel_long_grip_usage(2), 0.8, 1e-3);
    assert_eq!(rig.d.drive_wheelspin_excess(), 0.0);
    assert_eq!(rig.d.live_contacts(), &[0, 1, 2, 3]);
    assert!(rig.d.wheel_force_n(2) > 0.0);

    rig.wheels[2].in_contact = false;
    rig.step(COAST);
    assert_eq!(rig.d.live_contacts(), &[0, 1, 3]);
    assert_eq!((rig.d.wheel_grip_usage(2), rig.d.wheel_long_grip_usage(2), rig.d.wheel_force_n(2)), (0.0, 0.0, 0.0));
}

#[test]
fn wheelspin_is_read_from_the_worst_driven_wheel() {
    let mut rig = Rig::new(held(), DriveMode::Rwd).moving(0.0, 10.0).rolling_at(10.0);
    rig.d.wheel_w[0] = 20.0 / RADIUS;
    rig.d.wheel_w[2] = 12.0 / RADIUS;
    rig.d.wheel_w[3] = 13.0 / RADIUS;
    rig.step(COAST);
    close(rig.d.drive_wheelspin_excess(), 2.0, 1e-3);
}

#[test]
fn the_steering_reads_the_front_axle_weighted_by_load() {
    let mut rig = Rig::new(DrivetrainConfig { traction_ellipse_ratio: 2.0, ..held() }, DriveMode::Rwd);
    rig.step(COAST);
    let set = |c: &mut WheelContact, load: f64, x: f64| {
        c.n_force = load;
        c.slip_angle = x;
        c.slip_lat_norm = 2.0 * x;
        c.slip_long_norm = 3.0 * x;
        c.slip_peak = 4.0 * x;
        c.v_long = 5.0 * x;
        c.road_weight = 6.0 * x;
        c.tarmac_weight = 7.0 * x;
    };
    set(&mut rig.d.contacts[0], 3000.0, 1.0);
    set(&mut rig.d.contacts[1], 1000.0, 5.0);
    set(&mut rig.d.contacts[2], 9000.0, 100.0);
    rig.d.contacts[1].abs_active = true;
    let s = rig.d.front_axle_state();
    assert!(s.in_contact && s.abs_active);
    let read = [s.slip_angle, s.slip_lat_norm, s.slip_long_norm, s.slip_peak, s.v_long, s.road_weight, s.tarmac_weight];
    assert_eq!(read, [2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0]);
    assert_eq!(s.long_used, 1.5, "slip along the wheel counts by the grip ellipse");
    close(s.lat_used, 4.0 / 12.0, 1e-9);

    rig.d.contacts[1].abs_active = false;
    assert!(!rig.d.front_axle_state().abs_active);
    rig.wheels[0].in_contact = false;
    rig.wheels[1].in_contact = false;
    rig.step(COAST);
    assert!(!rig.d.front_axle_state().in_contact, "the rear wheels do not steer");
}

#[test]
fn a_slip_angle_points_the_same_way_in_reverse() {
    let contact = |v_long: f64, s_lat: f64| {
        let mut c = WheelContact { v_long, s_lat, slip_use: 9.0, slip_long_norm: 9.0, ..Default::default() };
        prime_contact_slip(&cfg(), &mut c);
        c
    };
    let forward = contact(4.0, 3.0);
    close(forward.v_ref, 5.0, 1e-9);
    close(forward.slip_lat_norm, 0.6, 1e-9);
    close(forward.slip_angle, 0.75f64.atan(), 1e-9);
    assert_eq!((forward.slip_use, forward.slip_long_norm), (0.0, 0.0));
    close(contact(-4.0, 3.0).slip_angle, -0.75f64.atan(), 1e-9);
    assert_eq!(contact(0.0, 3.0).slip_angle, 0.0);
    close(contact(0.1, 0.0).v_ref, 1.0, 1e-9);
}

#[test]
fn deep_snow_drags_on_the_wheel_by_how_far_it_is_off_the_road() {
    let drag = |road| deep_snow_force(Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 2.0), road, 4.0);
    assert_eq!(drag(0.0), Vec3::new(-48.0, 0.0, 0.0));
    assert_eq!(drag(0.75), Vec3::new(-12.0, 0.0, 0.0));
    assert_eq!(drag(1.0), Vec3::ZERO);
}

#[test]
fn a_wheel_knows_how_icy_the_ground_under_it_is() {
    struct Road;
    impl engine_sim::surface::Surface for Road {
        fn surface_at(&self, _x: f64, _z: f64) -> engine_sim::surface::SurfaceMix {
            engine_sim::surface::SurfaceMix { road: 1.0, tarmac: 0.0 }
        }
    }
    let ice = |ice_noise_cutoff: f64, deep_snow_depth_m: f64| {
        let mut rig = Rig::new(DrivetrainConfig { ice_noise_cutoff, deep_snow_depth_m, ..cfg() }, DriveMode::Rwd);
        rig.d.step(&rig.chassis, &rig.wheels, Some(&Road), DT, &COAST);
        rig.d.contacts.iter().map(|c| c.ice_weight).collect::<Vec<_>>()
    };
    let (all_ice, no_ice) = (-1.0, 1.0);
    assert_eq!(ice(all_ice, 0.1), [1.0; 4]);
    assert_eq!(ice(no_ice, 0.1), [0.0; 4]);
    assert_eq!(ice(all_ice, 0.0), [0.0; 4], "ice needs snow");
}

#[test]
fn a_change_of_weather_or_grip_setting_is_felt_at_once() {
    let weather_grip = [("rain".to_string(), 0.6), ("fog".to_string(), 0.9)].into();
    let mut d = Rig::new(DrivetrainConfig { weather_grip, ..cfg() }, DriveMode::Rwd).d;
    let mut grip = |weather: &str, global: f64| {
        d.cfg.weather = weather.into();
        d.cfg.global_grip_mult = global;
        d.surface_tire_params(None, Vec3::ZERO).mu_mult
    };
    close(grip("dry", 1.0), 1.0, 1e-9);
    close(grip("rain", 1.0), 0.6, 1e-9);
    close(grip("rain", 0.5), 0.3, 1e-9);
    close(grip("fog", 0.5), 0.45, 1e-9);

    let mut rig = Rig::new(DrivetrainConfig { global_grip_mult: 0.5, ..held() }, DriveMode::Rwd).moving(10.0, 0.0);
    close(rig.right_and_forward(COAST).0, -4.0 * LOAD * SLIDING * 0.5, 5.0);
}

#[test]
fn a_drawn_wheel_turns_by_its_speed_and_wraps_each_revolution() {
    let mut rig = Rig::airborne(held(), DriveMode::Rwd);
    rig.d.wheel_w.fill(12.0);
    rig.d.spin_angle[1] = 6.2;
    rig.step(COAST);
    close(rig.d.spin_angle[0], 0.2, 1e-6);
    close(rig.d.spin_angle[1], 6.4 - std::f64::consts::TAU, 1e-6);
}

#[test]
fn a_restored_drivetrain_carries_on_exactly_where_the_saved_one_was() {
    let cfg = || DrivetrainConfig { abs_enabled: true, ..cfg() };
    let mut saved = Rig::new(cfg(), DriveMode::Awd).moving(1.0, 10.0).rolling_at(4.0);
    saved.step(Controls { declutch: false, ..BRAKE });
    let snapshot = saved.d.snapshot();
    assert_eq!(snapshot["abs_active"]["fl"], json!(true));
    let mut loaded = Rig::new(cfg(), DriveMode::Awd).moving(1.0, 10.0);
    loaded.d.restore(&snapshot);
    assert_eq!(loaded.d.snapshot(), snapshot);
    assert_eq!(loaded.step(POWER).forces, saved.step(POWER).forces);
    assert_eq!(loaded.d.snapshot(), saved.d.snapshot());
}

#[test]
fn a_reset_car_forgets_its_drive_and_moves_like_a_new_one() {
    let cfg = || DrivetrainConfig { abs_enabled: true, ..cfg() };
    let mut used = Rig::new(cfg(), DriveMode::Awd).moving(1.0, 10.0).rolling_at(4.0);
    used.step(Controls { throttle: 1.0, ..BRAKE });
    used.d.reset();
    assert_eq!((used.d.wheel_w.clone(), used.d.rear_omega, used.d.abs_light()), (vec![0.0; 4], 0.0, Some(false)));
    assert!(used.d.live_contacts().is_empty());
    let mut fresh = Rig::new(cfg(), DriveMode::Awd).moving(1.0, 10.0);
    assert_eq!(used.step(POWER).forces, fresh.step(POWER).forces);
    assert_eq!(used.d.wheel_w, fresh.d.wheel_w);
}

#[test]
fn a_drive_mode_setting_picks_its_layout_and_an_unknown_one_drives_the_rear() {
    assert_eq!([0, 1, 2, 9].map(DriveMode::from_index), [DriveMode::Rwd, DriveMode::Awd, DriveMode::Fwd, DriveMode::Rwd]);
}

#[test]
fn a_turned_car_is_pushed_in_the_worlds_directions() {
    let mut rig = Rig::new(held(), DriveMode::Rwd);
    let turned = Transform3D::new(Basis::axis_angle(Vec3::new(0.0, 1.0, 0.0), FRAC_PI_2), Vec3::ZERO);
    rig.chassis.transform = turned;
    rig.wheels.iter_mut().for_each(|w| w.contact_point = turned.xform(w.contact_point));
    rig.chassis.linear_velocity = Vec3::new(-10.0, 0.0, 0.0);
    let (right, forward) = rig.right_and_forward(COAST);
    close(right, 4.0 * LOAD * SLIDING, 5.0);
    close(forward, 0.0, 5.0);
    assert!(rig.d.contacts.iter().all(|c| c.v_long > 9.99), "it is driving forwards, not sideways");
}

const UP: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };

fn front_yaw_torque_after_turning(mut rig: Rig, turn: f64, wheel_slip: f64) -> f64 {
    for w in &mut rig.wheels[..2] {
        w.steering = turn as f32;
    }
    let v = rig.chassis.linear_velocity;
    let along = v.x as f64 * -turn.sin() + -v.z as f64 * turn.cos();
    for w in &mut rig.d.wheel_w[..2] {
        *w = (along + wheel_slip) / RADIUS;
    }
    let out = rig.step(COAST);
    out.forces[..4].iter().map(|&(force, at)| at.cross(force).dot(UP) as f64).sum()
}

fn settled(right: f32, forward: f32, wheel_slip: f64) -> Rig {
    let mut rig = Rig::new(held(), DriveMode::Fwd).moving(right, forward).rolling_at(forward as f64 + wheel_slip);
    for _ in 0..60 {
        rig.step(COAST);
    }
    rig
}

#[test]
fn turning_the_front_wheels_by_the_angle_found_gives_the_yaw_torque_asked_for() {
    for slip in [0.0, 1.0, 6.0] {
        for want in [-2500.0, -800.0, 800.0, 2500.0] {
            let turn = settled(0.0, 20.0, slip).d.front_turn_for(YawWant::Torque(want), Vec3::ZERO, UP).turn;
            close(front_yaw_torque_after_turning(settled(0.0, 20.0, slip), turn, slip), want, 60.0);
        }
    }
}

#[test]
fn a_spinning_front_wheel_turns_further_for_full_steering_than_a_rolling_one() {
    let full = |slip: f64| settled(0.0, 20.0, slip).d.front_turn_for(YawWant::Share(1.0), Vec3::ZERO, UP).turn;
    let (rolling, spinning) = (full(0.0), full(8.0));
    assert!(rolling > 0.05 && rolling < 0.12, "a rolling tyre stops near its peak slip: {rolling}");
    assert!(spinning > rolling * 3.0, "{spinning} spinning vs {rolling} rolling");
}

#[test]
fn a_yaw_torque_out_of_reach_gets_the_same_angle_as_full_steering() {
    let rig = settled(3.0, 20.0, 2.0);
    let turn = |want| rig.d.front_turn_for(want, Vec3::ZERO, UP).turn;
    close(turn(YawWant::Torque(1e9)), turn(YawWant::Share(1.0)), 1e-9);
    close(turn(YawWant::Torque(-1e9)), turn(YawWant::Share(-1.0)), 1e-9);
}

#[test]
fn no_steering_leaves_the_front_wheels_pointing_the_way_they_travel() {
    let rig = settled(4.0, 20.0, 0.0);
    close(rig.d.front_turn_for(YawWant::Share(0.0), Vec3::ZERO, UP).turn, rig.d.front_axle_state().slip_angle, 0.01);
}

#[test]
fn a_car_rolling_backwards_still_gets_the_yaw_torque_asked_for() {
    let turn = settled(0.0, -10.0, 0.0).d.front_turn_for(YawWant::Torque(1500.0), Vec3::ZERO, UP).turn;
    assert!(turn < 0.0, "backwards, the wheels turn the other way: {turn}");
    close(front_yaw_torque_after_turning(settled(0.0, -10.0, 0.0), turn, 0.0), 1500.0, 60.0);
}
