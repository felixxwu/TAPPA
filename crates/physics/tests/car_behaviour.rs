//! Behaviour of the car on flat ground: driving, grip-servo steering and snapshots.

use engine_sim::drivetrain::DriveMode;
use engine_sim::surface::Surface;
use gdcompat::{Transform3D, Vec3};
use physics::bushes::{BushField, BushParams, Bushes};
use props::Bush;
use physics::car::{peak_grip_angle, wind_magnitude, Car, CarInput, Wind};
use physics::impact::{Impact, Scrape, Struck};
use physics::restore::restore_car;
use physics::static_world::{TreeParams, Trees};
use physics::testing::{baseline_car, fixture_cars, synthetic_setup, CarConfig};
use physics::vehicle::arr;
use physics::world::GameWorld;
use physics::Shape;
use serde_json::{json, Value};

const TEST_GRIP_MULT: f64 = 0.9;
const FWD_PEDAL: usize = 0;
const BRAKE: usize = 1;
const STEER_LEFT: usize = 2;
const STEER_RIGHT: usize = 3;
const HANDBRAKE: usize = 4;

fn input(set: &[usize]) -> CarInput {
    let mut a = [0.0f32; 11];
    for &i in set {
        a[i] = 1.0;
    }
    CarInput(a)
}

struct Sim {
    gw: GameWorld,
    car: Car,
    setup: Value,
}

fn template() -> Option<Value> {
    Some(physics::testing::template())
}

fn ground(gw: &mut GameWorld) {
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
}

impl Sim {
    fn new(cfg: &CarConfig, tweak: impl FnOnce(&mut Value)) -> Option<Sim> {
        let mut setup = synthetic_setup(cfg, &template()?);
        setup["config"]["global_grip_mult"] = json!(TEST_GRIP_MULT);
        tweak(&mut setup["config"]);
        let mut gw = GameWorld::new();
        ground(&mut gw);
        let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut sim = Sim { gw, car, setup };
        sim.run(&CarInput::default(), 150);
        Some(sim)
    }

    fn run(&mut self, i: &CarInput, ticks: usize) {
        for _ in 0..ticks {
            self.car.tick(&mut self.gw, i, None, None, None);
        }
    }

    fn pos(&self) -> Vec3 {
        self.car.vehicle.transform.origin
    }

    fn nose(&self) -> Vec3 {
        -self.car.vehicle.transform.basis.column(2)
    }

    fn set_velocity(&mut self, v: [f32; 3]) {
        self.set_motion(v, [0.0; 3]);
    }

    fn set_motion(&mut self, v: [f32; 3], spin: [f32; 3]) {
        let s = self.gw.world.body_state(self.car.id);
        self.gw.world.set_body_state(self.car.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], v, spin);
        self.car.vehicle.sync(&mut self.gw);
    }
}

macro_rules! sim {
    ($cfg:expr) => {
        sim!($cfg, |_c: &mut Value| {})
    };
    ($cfg:expr, $tweak:expr) => {
        match Sim::new(&$cfg, $tweak) {
            Some(s) => s,
            None => return,
        }
    };
}

#[test]
fn car_settles_on_ground() {
    let sim = sim!(baseline_car());
    assert!(sim.pos().y > 0.1 && sim.pos().y < 1.5, "rides at suspension height, y = {}", sim.pos().y);
    assert!(sim.car.vehicle.linear_velocity.length() < 0.3);
    assert!(sim.car.is_grounded());
}

#[test]
fn every_fixture_layout_settles_grounded() {
    for cfg in fixture_cars() {
        let sim = sim!(cfg);
        assert!(sim.car.is_grounded(), "{} did not settle on four wheels", cfg.id);
    }
}

#[test]
fn accelerate_moves_car_forward() {
    let mut sim = sim!(baseline_car());
    let (start, nose) = (sim.pos(), sim.nose());
    sim.run(&input(&[FWD_PEDAL]), 90);
    assert!((sim.pos() - start).dot(nose) > 2.0, "W drives the car along its nose");
}

#[test]
fn manual_reverse_gear_drives_on_the_throttle_pedal_alone() {
    let mut sim = sim!(baseline_car(), |c: &mut Value| c["auto_gearbox"] = json!(false));
    let shift_down = |sim: &mut Sim| {
        let mut a = [0.0f32; 11];
        a[10] = (1u32 << 6) as f32;
        sim.run(&CarInput(a), 1);
        sim.run(&CarInput::default(), 120);
    };
    shift_down(&mut sim);
    shift_down(&mut sim);
    assert_eq!(sim.car.drivetrain.engine.gear, -1, "two shifts down from first reach reverse");
    let (start, nose) = (sim.pos(), sim.nose());
    sim.run(&input(&[FWD_PEDAL]), 90);
    assert!((sim.pos() - start).dot(nose) < -1.0, "in reverse gear the throttle drives backwards");
}

fn slowest_on_throttle_from_reverse(cfg: &CarConfig, forward_speed: f32) -> (f32, i32) {
    let mut sim = Sim::new(cfg, |_| {}).unwrap();
    sim.set_velocity([0.0, 0.0, -forward_speed]);
    sim.car.drivetrain.engine.gear = -1;
    let omega = forward_speed as f64 / sim.car.drivetrain.cfg.wheel_radius;
    sim.car.drivetrain.wheel_w.iter_mut().for_each(|w| *w = omega);
    sim.car.drivetrain.rear_omega = omega;
    let mut slowest = f32::MAX;
    for _ in 0..90 {
        sim.run(&input(&[FWD_PEDAL]), 1);
        slowest = slowest.min(sim.car.vehicle.linear_velocity.length());
    }
    (slowest, sim.car.drivetrain.engine.gear)
}

#[test]
fn throttle_drives_on_when_a_car_in_reverse_already_rolls_forwards_but_stops_it_rolling_backwards_first() {
    for cfg in fixture_cars() {
        let (slowest, gear) = slowest_on_throttle_from_reverse(&cfg, 6.0);
        assert!(gear >= 1 && slowest > 5.0, "{} braked to {slowest} m/s in gear {gear}", cfg.id);
        let (slowest, _) = slowest_on_throttle_from_reverse(&cfg, -6.0);
        assert!(slowest < 1.0, "{} never stopped rolling backwards: {slowest}", cfg.id);
    }
}

#[test]
fn a_light_brake_slows_a_moving_car_less_than_a_full_one_in_either_gearbox() {
    for auto in [true, false] {
        let speed_after = |pedal: f32| {
            let mut sim = Sim::new(&baseline_car(), |c| c["auto_gearbox"] = json!(auto)).unwrap();
            sim.set_velocity([0.0, 0.0, -20.0]);
            let omega = 20.0 / sim.car.drivetrain.cfg.wheel_radius;
            sim.car.drivetrain.wheel_w.iter_mut().for_each(|w| *w = omega);
            let mut a = [0.0f32; 11];
            a[BRAKE] = pedal;
            sim.run(&CarInput(a), 30);
            sim.car.vehicle.linear_velocity.length()
        };
        let (off, light, full) = (speed_after(0.0), speed_after(0.2), speed_after(1.0));
        assert!(off > light + 0.2 && light > full + 1.0, "automatic {auto}: {off} m/s with no brake, {light} with a light one, {full} with a full one");
    }
}

#[test]
fn holding_brake_with_accelerate_still_drives_the_wheels() {
    let mut sim = sim!(baseline_car(), |c: &mut Value| c["brake_torque"] = json!(1.0));
    let (start, nose) = (sim.pos(), sim.nose());
    sim.run(&input(&[FWD_PEDAL, BRAKE]), 90);
    assert!((sim.pos() - start).dot(nose) > 1.0, "throttle is not cancelled by a brake too weak to hold the engine");
}

#[test]
fn the_low_speed_grip_boost_is_off_during_a_burnout() {
    let spin = |boost: f64| {
        let mut sim = Sim::new(&baseline_car(), |c| {
            c["low_speed_grip_boost_max"] = json!(boost);
            c["low_speed_grip_boost_rev_start"] = json!(0.0);
            c["brake_torque"] = json!(1.0);
        })?;
        sim.run(&input(&[FWD_PEDAL, BRAKE]), 60);
        Some(sim.car.drivetrain.rear_omega)
    };
    let (Some(none), Some(big)) = (spin(1.0), spin(5.0)) else { return };
    assert_eq!(none, big);
}

#[test]
fn locked_car_ignores_accelerate() {
    let mut sim = sim!(baseline_car());
    sim.car.controls_locked = true;
    let start = sim.pos();
    sim.run(&input(&[FWD_PEDAL]), 90);
    assert!((sim.pos() - start).length() < 0.3);
}

#[test]
fn handbrake_holds_against_a_steady_push() {
    let mut sim = sim!(baseline_car());
    let (pinned, nose) = (sim.pos(), sim.nose());
    let push = arr(nose * (sim.car.vehicle.mass * 2.0));
    for _ in 0..60 {
        sim.gw.world.add_force(sim.car.id, push);
        sim.car.tick(&mut sim.gw, &input(&[HANDBRAKE]), None, None, None);
    }
    assert!((sim.pos() - pinned).length() < 0.25, "the held car resists a sub-cap push");
}

#[test]
fn reset_returns_to_start_and_stops_the_car() {
    let mut sim = sim!(baseline_car());
    let start = Transform3D::new(sim.car.vehicle.transform.basis, sim.pos());
    sim.run(&input(&[FWD_PEDAL, STEER_LEFT]), 120);
    assert!((sim.pos() - start.origin).length() > 1.0, "precondition: the car moved");
    sim.car.reset_to(&mut sim.gw, start);
    assert_eq!(sim.car.steering, 0.0);
    assert_eq!(sim.car.snapshot(&sim.gw)["_pending_reset"], json!(true));
    sim.run(&CarInput::default(), 2);
    assert!((sim.pos() - start.origin).length() < 0.3, "back at the start");
    assert!(sim.car.vehicle.linear_velocity.length() < 0.5);
    assert_eq!(sim.car.snapshot(&sim.gw)["_pending_reset"], json!(false));
}

#[test]
fn a_reset_mid_corner_leaves_the_front_wheels_straight() {
    let mut sim = sim!(baseline_car(), |c: &mut Value| c["steer_request_rate"] = json!(5.0));
    let start = Transform3D::new(sim.car.vehicle.transform.basis, sim.pos());
    sim.run(&input(&[FWD_PEDAL, STEER_LEFT]), 120);
    assert!(sim.car.steering > 0.0, "precondition: the car was steering left");
    sim.car.reset_to(&mut sim.gw, start);
    for tick in 0..30 {
        sim.run(&CarInput::default(), 1);
        assert!(sim.car.steering.abs() < 0.01, "tick {tick}: nobody is steering, yet the wheels turned to {}", sim.car.steering);
    }
}

#[test]
fn a_reset_mid_slide_leaves_nothing_of_the_drive_behind() {
    let mut sim = sim!(baseline_car());
    let start = Transform3D::new(sim.car.vehicle.transform.basis, sim.pos());
    sim.run(&input(&[FWD_PEDAL, STEER_LEFT]), 120);
    sim.run(&input(&[BRAKE, STEER_LEFT]), 5);
    let grip_use = |sim: &Sim| (0..4).map(|i| sim.car.drivetrain.wheel_grip_usage(i)).fold(0.0, f64::max);
    let turned = |sim: &Sim| sim.car.vehicle.wheels.iter().map(|w| w.steering.abs()).fold(0.0, f32::max);
    let rolled = |sim: &Sim| (0..4).map(|i| sim.car.drivetrain.wheel_omega(i).abs()).fold(0.0, f64::max);
    assert!(grip_use(&sim) > 0.0 && turned(&sim) > 0.0 && rolled(&sim) > 0.0 && sim.car.brake_lamp > 0.0, "precondition: braking in a corner");
    sim.car.reset_to(&mut sim.gw, start);
    assert_eq!(grip_use(&sim), 0.0, "the tyres no longer slide");
    assert_eq!(turned(&sim), 0.0, "the drawn wheels point ahead");
    assert_eq!(rolled(&sim), 0.0, "the drawn wheels stand still");
    assert_eq!(sim.car.brake_lamp, 0.0);
    assert_eq!(sim.car.rack.torque, 0.0, "a force feedback wheel is let go");
    assert_eq!(sim.car.drivetrain.engine.throttle, 0.0);
}

#[test]
fn a_reset_is_not_read_as_a_crash() {
    let mut sim = sim!(baseline_car());
    sim.set_velocity([0.0, 0.0, -30.0]);
    let start = Transform3D::new(sim.car.vehicle.transform.basis, Vec3::new(5.0, 0.8, 5.0));
    let before = sim.car.damage.snapshot().hp;
    sim.car.reset_to(&mut sim.gw, start);
    sim.run(&CarInput::default(), 3);
    assert_eq!(sim.car.damage.snapshot().hp, before);
}

fn speed_after_coasting(drag: f64) -> Option<f64> {
    let mut sim = Sim::new(&baseline_car(), |c| c["drag_coefficient"] = json!(drag))?;
    sim.set_velocity([0.0, 0.0, -30.0]);
    sim.run(&CarInput::default(), 60);
    Some(sim.car.vehicle.linear_velocity.length() as f64)
}

#[test]
fn aero_drag_decelerates_at_speed() {
    let (Some(draggy), Some(slippery)) = (speed_after_coasting(2.0), speed_after_coasting(0.0)) else { return };
    assert!(draggy < slippery - 1.0, "{draggy} vs {slippery}");
}

fn rear_suspension_length(downforce: f64) -> Option<f32> {
    let mut sim = Sim::new(&baseline_car(), |c| c["downforce_rear"] = json!(downforce))?;
    sim.set_velocity([0.0, 0.0, -30.0]);
    sim.run(&CarInput::default(), 20);
    Some(sim.car.vehicle.wheels[2].suspension_length)
}

#[test]
fn rear_downforce_compresses_the_rear_axle_at_speed() {
    let (Some(pressed), Some(free)) = (rear_suspension_length(5.0), rear_suspension_length(0.0)) else { return };
    assert!(pressed < free, "{pressed} vs {free}");
}

#[test]
fn downforce_is_inert_at_standstill() {
    let (Some(a), Some(b)) = (rear_suspension_length(0.0), rear_suspension_length(0.0)) else { return };
    assert_eq!(a, b, "same inputs give the same sim");
    let mut sim = sim!(baseline_car(), |c: &mut Value| c["downforce_rear"] = json!(5.0));
    let mut still = sim!(baseline_car());
    sim.run(&CarInput::default(), 20);
    still.run(&CarInput::default(), 20);
    assert!((sim.car.vehicle.wheels[2].suspension_length - still.car.vehicle.wheels[2].suspension_length).abs() < 1e-3);
}

fn yaw_rate_after_slide(accel: f64, handbrake: bool) -> Option<f32> {
    let mut sim = Sim::new(&baseline_car(), |c| {
        c["spin_assist_accel"] = json!(accel);
        c["spin_assist_angle"] = json!(0.2);
    })?;
    sim.set_velocity([8.0, 0.0, -8.0]);
    let i = if handbrake { input(&[HANDBRAKE]) } else { CarInput::default() };
    sim.run(&i, 5);
    Some(sim.car.vehicle.angular_velocity.y)
}

#[test]
fn spin_assist_yaws_the_nose_back_toward_travel() {
    let (Some(on), Some(off)) = (yaw_rate_after_slide(1.5, false), yaw_rate_after_slide(0.0, false)) else { return };
    assert!(on < off - 0.01, "a car sliding to its left (travel +x) is turned that way: {on} vs {off}");
}

#[test]
fn spin_assist_uses_its_own_strength_with_a_wheel() {
    let yaw = |direct: bool, wheel_accel: f64| {
        let mut sim = Sim::new(&baseline_car(), |c| {
            c["spin_assist_accel"] = json!(1.5);
            c["spin_assist_accel_wheel"] = json!(wheel_accel);
            c["spin_assist_angle"] = json!(0.2);
        })?;
        sim.car.direct_steering = direct;
        sim.set_velocity([8.0, 0.0, -8.0]);
        sim.run(&CarInput::default(), 5);
        Some(sim.car.vehicle.angular_velocity.y)
    };
    let (Some(pad), Some(wheel_off), Some(wheel_on)) = (yaw(false, 0.0), yaw(true, 0.0), yaw(true, 1.5)) else { return };
    assert!(pad < wheel_off - 0.01, "a wheel strength of 0 leaves the wheel without the assist: {pad} vs {wheel_off}");
    assert!((wheel_on - pad).abs() < 1e-3, "the wheel strength is what a wheel gets: {wheel_on} vs {pad}");
}

#[test]
fn spin_assist_is_suppressed_by_the_handbrake() {
    let (Some(on), Some(off)) = (yaw_rate_after_slide(1.5, true), yaw_rate_after_slide(0.0, true)) else { return };
    assert!((on - off).abs() < 1e-3, "{on} vs {off}");
}

fn upright_after_roll(torque: f64) -> Option<f32> {
    let mut sim = Sim::new(&baseline_car(), |c| c["level_assist_torque"] = json!(torque))?;
    let a = 0.5f32;
    let q = [0.0, 0.0, (a / 2.0).sin(), (a / 2.0).cos()];
    sim.gw.world.set_body_state(sim.car.id, [0.0, 20.0, 0.0], q, [0.0; 3], [0.0; 3]);
    sim.car.vehicle.sync(&mut sim.gw);
    sim.run(&CarInput::default(), 30);
    Some(sim.car.vehicle.transform.basis.column(1).y)
}

#[test]
fn level_assist_rights_a_rolled_car_in_the_air() {
    let (Some(on), Some(off)) = (upright_after_roll(3000.0), upright_after_roll(0.0)) else { return };
    assert!(on > off, "{on} vs {off}");
}

#[test]
fn head_on_collision_costs_hp() {
    let mut sim = sim!(baseline_car());
    sim.gw.add_static(&Shape::boxed([10.0, 3.0, 0.5]), [0.0, 2.0, -12.0], 1, 1);
    let max = sim.car.damage.snapshot().hp;
    sim.set_velocity([0.0, 0.0, -25.0]);
    sim.run(&CarInput::default(), 90);
    assert!(sim.car.damage.snapshot().hp < max);
}

fn radiator_sim(cfg: &CarConfig) -> Sim {
    let mut sim = Sim::new(cfg, |c| {
        c["radiator_breaks_at_m"] = json!(0.3);
        c["dent_depth_m"] = json!(1.5);
        c["dent_radius_m"] = json!(1.1);
        c["dent_deepest_m"] = json!(0.6);
        c["impact_max_loss"] = json!(1000.0);
    })
    .unwrap();
    sim.car.damage.thermal = true;
    sim
}

fn kmh_to_break_the_radiator(car: &physics::car::Car) -> f64 {
    let (cfg, max_hp) = (&car.dcfg, car.damage.max_hp);
    cfg.impact_ref_speed_kmh * (cfg.radiator_breaks_at_m / cfg.dent_depth_m * max_hp / cfg.impact_ref_hp_loss).sqrt()
}

fn radiator_broken_by_a_wall(cfg: &CarConfig, toward: Vec3, speed_of_threshold: f64) -> bool {
    let mut sim = radiator_sim(cfg);
    let kmh = kmh_to_break_the_radiator(&sim.car) * speed_of_threshold;
    let half = Vec3::new(cfg.body[0], cfg.body[1], cfg.body[2]) * 0.5;
    let reach = (half * toward).length() + 0.6;
    let size = [if toward.x == 0.0 { 5.0 } else { 0.5 }, 3.0, if toward.z == 0.0 { 5.0 } else { 0.5 }];
    let at = sim.pos() + toward * reach;
    sim.gw.add_static(&Shape::boxed(size), [at.x, 2.0, at.z], 1, 1);
    let v = toward * (kmh / 3.6) as f32;
    sim.set_velocity([v.x, v.y, v.z]);
    sim.run(&CarInput::default(), 30);
    assert!(sim.car.damage.impact_loss_total > 0.0, "the car never hit the wall");
    sim.car.damage.cooling_broken
}

#[test]
fn a_real_head_on_hit_hard_enough_to_cave_in_the_nose_breaks_the_radiator() {
    for cfg in &fixture_cars() {
        assert!(radiator_broken_by_a_wall(cfg, Vec3::new(0.0, 0.0, -1.0), 1.5), "{}", cfg.mass);
        assert!(!radiator_broken_by_a_wall(cfg, Vec3::new(0.0, 0.0, -1.0), 0.85), "{}", cfg.mass);
    }
}

#[test]
fn real_side_and_rear_hits_leave_the_radiator_whole() {
    for cfg in &fixture_cars() {
        for toward in [Vec3::new(1.0, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0)] {
            assert!(!radiator_broken_by_a_wall(cfg, toward, 1.6), "{toward:?}");
        }
    }
}

#[test]
fn real_hard_landings_on_wheels_and_roof_leave_the_radiator_whole() {
    for cfg in &fixture_cars() {
        for roll in [0.0f32, std::f32::consts::PI] {
            let mut sim = radiator_sim(cfg);
            let fall = kmh_to_break_the_radiator(&sim.car) as f32 * 1.6 / 3.6;
            let s = sim.gw.world.body_state(sim.car.id);
            sim.gw.world.set_body_state(sim.car.id, [s[0], 2.5, s[2]], [0.0, 0.0, (roll * 0.5).sin(), (roll * 0.5).cos()], [0.0, -fall, 0.0], [0.0; 3]);
            sim.car.vehicle.sync(&mut sim.gw);
            sim.run(&CarInput::default(), 60);
            assert!(sim.car.damage.impact_loss_total > 0.0, "roll {roll}: the car never landed hard");
            assert!(!sim.car.damage.cooling_broken, "roll {roll}");
        }
    }
}

fn speed_after_felling_a_small_tree(wall: Option<([f32; 3], [f32; 3])>) -> f32 {
    let mut sim = Sim::new(&baseline_car(), |_| {}).unwrap();
    let xf = vec![1.0, 0.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 1.0, -8.0];
    let params = TreeParams { radius: 0.5, height: 6.0, min_hitbox_height: 2.0, full_height: 16.0, collision_m: 50.0 };
    let mut trees = Trees::new(xf, vec![0, 1], 1, 100.0, params);
    trees.update(&mut sim.gw, &[[0.0, 0.0]]);
    if let Some((half, at)) = wall {
        sim.gw.add_static(&Shape::boxed(half), at, 1, 1);
    }
    sim.set_velocity([0.0, 0.0, -20.0]);
    for _ in 0..60 {
        sim.car.tick(&mut sim.gw, &CarInput::default(), None, Some(&mut trees), None);
        if !sim.car.felled_trees.is_empty() {
            return -sim.car.vehicle.linear_velocity.z;
        }
    }
    panic!("the car never felled the tree");
}

#[test]
fn felling_a_tree_against_a_wall_does_not_push_the_car_on_into_the_wall() {
    let open = speed_after_felling_a_small_tree(None);
    assert!(open > 10.0, "a small tree alone barely slows the car: {open}");
    let against_wall = speed_after_felling_a_small_tree(Some(([10.0, 3.0, 0.5], [0.0, 2.0, -8.0])));
    assert!(against_wall < 2.0, "the wall behind the tree stops the car: {against_wall}");
    let half_width = baseline_car().body[0] * 0.5;
    let beside_wall = speed_after_felling_a_small_tree(Some(([0.5, 3.0, 20.0], [half_width + 0.5, 2.0, 0.0])));
    assert!(beside_wall > 10.0, "a wall the car only slides along takes nothing back: {beside_wall}");
}

#[test]
fn the_tree_the_car_hits_is_the_one_that_falls() {
    let tree = |x: f32, z: f32| [1.0, 0.0, 0.0, x, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 1.0, z];
    let xf = [tree(-20.0, 20.0), tree(20.0, 20.0), tree(0.0, -8.0), tree(-20.0, -20.0)].concat();
    let params = TreeParams { radius: 0.5, height: 6.0, min_hitbox_height: 2.0, full_height: 16.0, collision_m: 50.0 };
    let mut trees = Trees::new(xf, vec![0, 4], 1, 100.0, params);
    let mut sim = Sim::new(&baseline_car(), |_| {}).unwrap();
    trees.update(&mut sim.gw, &[[0.0, 0.0]]);
    sim.set_velocity([0.0, 0.0, -20.0]);
    for _ in 0..60 {
        sim.car.tick(&mut sim.gw, &CarInput::default(), None, Some(&mut trees), None);
    }
    assert_eq!(sim.car.felled_trees, [2]);
}

fn first_felling_between_two_trees(heights: [f32; 2], speed: f32) -> (Vec<u32>, f32) {
    let tree = |x: f32, height: f32| [1.0, 0.0, 0.0, x, 0.0, height, 0.0, 0.0, 0.0, 0.0, 1.0, -8.0];
    let reach = baseline_car().body[0] * 0.5;
    let xf = [tree(-reach, heights[0]), tree(reach, heights[1])].concat();
    let params = TreeParams { radius: 0.5, height: 6.0, min_hitbox_height: 2.0, full_height: 16.0, collision_m: 50.0 };
    let mut trees = Trees::new(xf, vec![0, 2], 1, 100.0, params);
    let mut sim = Sim::new(&baseline_car(), |_| {}).unwrap();
    trees.update(&mut sim.gw, &[[0.0, 0.0]]);
    sim.set_velocity([0.0, 0.0, -speed]);
    for _ in 0..120 {
        sim.car.tick(&mut sim.gw, &CarInput::default(), None, Some(&mut trees), None);
        if !sim.car.felled_trees.is_empty() {
            return (sim.car.felled_trees.clone(), -sim.car.vehicle.linear_velocity.z);
        }
    }
    panic!("the car never felled a tree");
}

#[test]
fn two_trees_hit_at_once_fall_together() {
    let (mut felled, _) = first_felling_between_two_trees([3.0, 3.0], 20.0);
    felled.sort_unstable();
    assert_eq!(felled, [0, 1]);
}

#[test]
fn a_tree_too_big_to_fell_stops_the_car_whatever_falls_beside_it() {
    for heights in [[3.0, 16.0], [16.0, 3.0]] {
        let (felled, speed) = first_felling_between_two_trees(heights, 6.0);
        assert_eq!(felled.len(), 1, "{heights:?}");
        assert!(speed < 2.0, "{heights:?}: driven on into the standing tree at {speed}");
    }
}

#[test]
fn a_gentle_drive_costs_no_hp() {
    let mut sim = sim!(baseline_car());
    let max = sim.car.damage.snapshot().hp;
    sim.run(&input(&[FWD_PEDAL]), 120);
    assert_eq!(sim.car.damage.snapshot().hp, max);
}

fn bush_up_to(top: f32, [x, z]: [f32; 2]) -> Bush {
    Bush { foot: [x, top - 1.0, z].map(f64::from), height: 1.0, radius: 1.0, yaw: 0.0, scale: 1.0 }
}

fn speed_lost_over_a_bush(lift: f32, top: f32) -> f32 {
    let mut sim = Sim::new(&baseline_car(), |_| {}).unwrap();
    let s = sim.gw.world.body_state(sim.car.id);
    sim.gw.world.set_body_state(sim.car.id, [s[0], s[1] + lift, s[2]], [s[3], s[4], s[5], s[6]], [0.0, 0.0, -20.0], [0.0; 3]);
    sim.car.vehicle.sync(&mut sim.gw);
    let params = BushParams { hit_radius_frac: 1.0, drag_strength: 0.2, drag_torque: 0.0, min_speed_mps: 1.0 };
    let mut bushes = Bushes::new(params);
    bushes.tiles.insert([0, 0], BushField::new(&[bush_up_to(top, [0.0, sim.pos().z - 1.5])]));
    for _ in 0..12 {
        sim.car.tick(&mut sim.gw, &CarInput::default(), None, None, Some(&mut bushes));
    }
    20.0 + sim.car.vehicle.linear_velocity.z
}

#[test]
fn a_car_jumping_clear_over_a_bush_is_not_slowed_by_it() {
    let driven = speed_lost_over_a_bush(0.0, 0.6);
    assert!(driven > 3.0, "driving through it sheds speed: {driven}");
    let brushed = speed_lost_over_a_bush(2.0, 4.0);
    assert!(brushed > 3.0, "a jump lower than its top still hits it: {brushed}");
    let cleared = speed_lost_over_a_bush(2.0, 0.6);
    assert!(cleared < 1.0, "a jump over its top misses it: {cleared}");
    let below = speed_lost_over_a_bush(0.0, -0.5);
    let open_ground = speed_lost_over_a_bush(0.0, -50.0);
    assert_eq!(below, open_ground, "a bush down the bank, its top below the wheels, is missed");
    assert!(driven > open_ground + 2.0, "{driven} through the bush, {open_ground} without");
}

fn speed_lost_sliding_beside_a_bush(from_centre: impl Fn(f32, f32) -> [f32; 2]) -> f32 {
    let mut sim = Sim::new(&baseline_car(), |_| {}).unwrap();
    sim.set_velocity([10.0, 0.0, 0.0]);
    let nose = sim.car.hull_points.iter().map(|p| p[2]).fold(f32::MAX, f32::min);
    let tail = sim.car.hull_points.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
    let [x, z] = from_centre(nose, tail);
    let params = BushParams { hit_radius_frac: 1.0, drag_strength: 0.2, drag_torque: 0.0, min_speed_mps: 1.0 };
    let mut bushes = Bushes::new(params);
    let at = sim.pos();
    bushes.tiles.insert([0, 0], BushField::new(&[bush_up_to(4.0, [at.x + x, at.z + z])]));
    sim.car.tick(&mut sim.gw, &CarInput::default(), None, None, Some(&mut bushes));
    10.0 - sim.car.vehicle.linear_velocity.x
}

#[test]
fn a_bush_drags_on_the_nose_and_tail_as_it_does_on_the_middle() {
    let hits: [(&str, fn(f32, f32) -> [f32; 2]); 3] = [("middle", |_, _| [0.8, 0.0]), ("nose", |nose, _| [0.4, nose - 0.4]), ("tail", |_, tail| [0.4, tail + 0.4])];
    for (part, at) in hits {
        let lost = speed_lost_sliding_beside_a_bush(at);
        assert!(lost > 1.5, "{part}: {lost}");
    }
    let misses: [(&str, fn(f32, f32) -> [f32; 2]); 3] = [("side", |_, _| [1.3, 0.0]), ("nose", |nose, _| [0.0, nose - 1.3]), ("tail", |_, tail| [0.0, tail + 1.3])];
    for (part, at) in misses {
        let lost = speed_lost_sliding_beside_a_bush(at);
        assert!(lost < 1.0, "clear of the {part}: {lost}");
    }
}

fn drifted_along_x(wind: Option<Wind>) -> Option<f32> {
    let mut sim = Sim::new(&baseline_car(), |_| {})?;
    sim.car.wind = wind;
    let start = sim.pos().x;
    sim.run(&CarInput::default(), 60);
    Some(sim.pos().x - start)
}

#[test]
fn a_crosswind_pushes_the_car_along_its_heading() {
    let m = baseline_car().mass;
    let gale = Wind { strength: 50.0 * m, gust: 0.0, dir_deg: 0.0, seed: 3 };
    let (Some(pushed), Some(calm)) = (drifted_along_x(Some(gale)), drifted_along_x(None)) else { return };
    assert!(pushed - calm > 0.3, "{pushed} vs {calm}");
}

#[test]
fn wind_only_accumulates_distance_when_there_is_wind() {
    let mut sim = sim!(baseline_car());
    sim.set_velocity([0.0, 0.0, -10.0]);
    sim.run(&CarInput::default(), 30);
    assert_eq!(sim.car.wind_odometer, 0.0);
    sim.car.wind = Some(Wind { strength: 1.0, gust: 0.0, dir_deg: 0.0, seed: 1 });
    sim.run(&CarInput::default(), 30);
    assert!(sim.car.wind_odometer > 1.0);
}

#[test]
fn the_gust_profile_is_pure_and_bounded() {
    for seed in [1, 2, 90210] {
        for d in [0.0, 17.3, 400.0, 12345.6] {
            let a = wind_magnitude(d, seed, 100.0, 40.0, 400.0);
            assert_eq!(a, wind_magnitude(d, seed, 100.0, 40.0, 400.0));
            assert!((60.0..=140.0).contains(&a), "{a}");
        }
    }
    assert_eq!(wind_magnitude(5.0, 1, 100.0, 0.0, 400.0), 100.0);
}

struct OffRoad;
impl Surface for OffRoad {
    fn surface_at(&self, _x: f64, _z: f64) -> engine_sim::surface::SurfaceMix {
        engine_sim::surface::SurfaceMix::OFF_ROAD
    }
}

fn speed_after_deep_snow(drag: f64) -> Option<f32> {
    let mut sim = Sim::new(&baseline_car(), |c| c["deep_snow_drag"] = json!(drag))?;
    sim.set_velocity([0.0, 0.0, -20.0]);
    for _ in 0..60 {
        sim.car.tick(&mut sim.gw, &CarInput::default(), Some(&OffRoad), None, None);
    }
    Some(sim.car.vehicle.linear_velocity.length())
}

#[test]
fn deep_snow_bogs_a_car_off_the_road() {
    let (Some(bogged), Some(clear)) = (speed_after_deep_snow(800.0), speed_after_deep_snow(0.0)) else { return };
    assert!(bogged < clear - 1.0, "{bogged} vs {clear}");
}

#[test]
fn standstill_full_input_reaches_the_mechanical_stop_and_never_passes_it() {
    let Some(mut sim) = Sim::new(&baseline_car(), |_| {}) else { return };
    let limit = sim.setup["config"]["steer_limit"].as_f64().unwrap();
    for _ in 0..240 {
        sim.run(&input(&[STEER_LEFT]), 1);
        assert!(sim.car.steering.abs() <= limit + 1e-9);
    }
    assert!((sim.car.steering.abs() - limit).abs() < 1e-6, "{} vs {limit}", sim.car.steering);
}

#[test]
fn released_wheels_centre_themselves_at_a_standstill() {
    let Some(mut sim) = Sim::new(&baseline_car(), |_| {}) else { return };
    sim.run(&input(&[STEER_LEFT]), 120);
    assert!(sim.car.steering.abs() > 0.05);
    sim.run(&CarInput::default(), 240);
    assert!(sim.car.steering.abs() < 0.02, "{}", sim.car.steering);
}

#[test]
fn airborne_fronts_fall_back_to_direct_input() {
    let Some(mut sim) = Sim::new(&baseline_car(), |_| {}) else { return };
    sim.gw.world.set_body_state(sim.car.id, [0.0, 50.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0; 3], [0.0; 3]);
    sim.car.vehicle.sync(&mut sim.gw);
    let limit = sim.setup["config"]["steer_limit"].as_f64().unwrap();
    sim.run(&input(&[STEER_LEFT]), 60);
    assert!(!sim.car.is_grounded());
    assert!((sim.car.steering.abs() - limit).abs() < 1e-6);
}

#[test]
fn the_car_still_turns_while_braking_hard() {
    let Some(mut sim) = Sim::new(&baseline_car(), |_| {}) else { return };
    sim.set_velocity([0.0, 0.0, -15.0]);
    let yaw0 = sim.car.vehicle.transform.basis.column(2);
    sim.run(&input(&[BRAKE, STEER_LEFT]), 40);
    let yaw1 = sim.car.vehicle.transform.basis.column(2);
    assert!((yaw0 - yaw1).length() > 0.05, "heading changed while braking and steering");
}

fn wheel_off_travel(cfg: &CarConfig, v: [f32; 3], keys: &[usize], ticks: usize) -> Option<(f64, f64)> {
    let mut sim = Sim::new(cfg, |c| {
        c["yaw_hold_gain"] = json!(0.0);
    })?;
    sim.set_velocity(v);
    sim.run(&input(keys), ticks);
    let front = sim.car.drivetrain.front_axle_state();
    Some((-front.slip_angle, peak_grip_angle(front.slip_peak)))
}

#[test]
fn full_steering_sits_just_short_of_the_peak_grip_angle_and_throttle_never_moves_undriven_wheels() {
    for cfg in fixture_cars() {
        let Some((coast, peak)) = wheel_off_travel(&cfg, [0.0, 0.0, -15.0], &[STEER_LEFT], 30) else { return };
        let mode = Sim::new(&cfg, |_| {}).unwrap().car.drivetrain.drive_mode;
        if !matches!(mode, DriveMode::Rwd) {
            continue;
        }
        let (power, _) = wheel_off_travel(&cfg, [0.0, 0.0, -15.0], &[FWD_PEDAL, STEER_LEFT], 30).unwrap();
        assert!((coast - power).abs() < 0.02, "{}: {coast} coasting vs {power} on the throttle", cfg.id);
        assert!(coast > peak * 0.7 && coast < peak + 0.02, "{}: {coast} vs a peak at {peak}", cfg.id);
    }
}

#[test]
fn steering_holds_its_side_while_sliding_under_power_either_way() {
    let steer_after = |cfg: &CarConfig, v: [f32; 3], keys: &[usize]| {
        let mut sim = Sim::new(cfg, |_| {})?;
        sim.set_velocity(v);
        sim.run(&input(keys), 40);
        Some(sim.car.steering)
    };
    for cfg in fixture_cars() {
        for side in [-2.5, 2.5] {
            let v = [side, 0.0, -6.0];
            let Some(left) = steer_after(&cfg, v, &[FWD_PEDAL, STEER_LEFT]) else { return };
            let free = steer_after(&cfg, v, &[FWD_PEDAL]).unwrap();
            assert!(left > free + 0.1, "{} sliding {side}: left steering points left of where the wheels would trail ({left} vs {free})", cfg.id);
        }
    }
}

fn yaw_rate_with_hold(cfg: &CarConfig, gain: f64, spin: f32, keys: &[usize], ticks: usize) -> Option<f32> {
    let mut sim = Sim::new(cfg, |c| {
        c["yaw_hold_gain"] = json!(gain);
        c["spin_assist_accel"] = json!(0.0);
    })?;
    sim.set_motion([0.0, 0.0, -15.0], [0.0, spin, 0.0]);
    sim.run(&input(keys), ticks);
    Some(sim.car.vehicle.angular_velocity.y)
}

#[test]
fn a_centred_stick_countersteers_a_rotating_car() {
    for cfg in fixture_cars() {
        for spin in [-1.0, 1.0] {
            let Some(held) = yaw_rate_with_hold(&cfg, 1.0, spin, &[], 20) else { return };
            let free = yaw_rate_with_hold(&cfg, 0.0, spin, &[], 20).unwrap();
            assert!(held.abs() < free.abs() - 0.02, "{} spinning {spin}: held {held} vs free {free}", cfg.id);
        }
    }
}

fn slide_angle_with(cfg: &CarConfig, gain: f64, straighten_until: f64, from: usize, to: usize) -> Option<f32> {
    let mut sim = Sim::new(cfg, |c| {
        c["yaw_hold_gain"] = json!(gain);
        c["yaw_straighten_until"] = json!(straighten_until);
        c["spin_assist_accel"] = json!(0.0);
    })?;
    sim.set_velocity([5.0, 0.0, -12.0]);
    sim.run(&input(&[FWD_PEDAL]), from);
    let mut sum = 0.0;
    for _ in from..to {
        sim.run(&input(&[FWD_PEDAL]), 1);
        let (v, n) = (sim.car.vehicle.linear_velocity, sim.nose());
        sum += (n.x * v.z - n.z * v.x).atan2(n.x * v.x + n.z * v.z).abs();
    }
    Some(sum / (to - from) as f32)
}

#[test]
fn a_centred_stick_points_the_nose_where_the_car_is_going() {
    for cfg in fixture_cars() {
        let Some(held) = slide_angle_with(&cfg, 1.0, 0.25, 30, 120) else { return };
        let free = slide_angle_with(&cfg, 0.0, 0.25, 30, 120).unwrap();
        assert!(held < free * 0.75, "{}: held {held} vs free {free}", cfg.id);
    }
}

fn biggest_drift_angle(cfg: &CarConfig, gain: f64, straighten_until: f64, rate_scale: f64) -> Option<f32> {
    let mut sim = Sim::new(cfg, |c| {
        c["yaw_hold_gain"] = json!(gain);
        c["yaw_straighten_until"] = json!(straighten_until);
        c["yaw_rate_scale"] = json!(rate_scale);
        c["diff_center_split_front"] = json!(0.5);
    })?;
    sim.set_velocity([0.0, 0.0, -20.0]);
    let mut most = 0.0f32;
    for _ in 0..240 {
        sim.run(&input(&[FWD_PEDAL, STEER_RIGHT]), 1);
        let (v, n) = (sim.car.vehicle.linear_velocity, sim.nose());
        if v.x * v.x + v.z * v.z > 4.0 {
            most = most.max((n.x * v.z - n.z * v.x).atan2(n.x * v.x + n.z * v.z).abs());
        }
    }
    Some(most)
}

#[test]
fn a_higher_yaw_rate_scale_lets_a_held_stick_rotate_the_car_further() {
    for cfg in fixture_cars() {
        let Some(free) = biggest_drift_angle(&cfg, 0.0, 0.0, 1.0) else { return };
        if free < 0.5 {
            continue;
        }
        let tight = biggest_drift_angle(&cfg, 1.0, 0.25, 1.0).unwrap();
        let loose = biggest_drift_angle(&cfg, 1.0, 0.25, 2.0).unwrap();
        assert!(loose > tight, "{}: scale 2 {loose} vs scale 1 {tight}", cfg.id);
    }
}

#[test]
fn a_held_stick_lets_a_car_that_can_drift_keep_a_big_angle() {
    for cfg in fixture_cars() {
        let Some(free) = biggest_drift_angle(&cfg, 0.0, 0.0, 1.0) else { return };
        if free < 0.5 {
            continue;
        }
        let kept = biggest_drift_angle(&cfg, 1.0, 0.25, 1.5).unwrap();
        let always = biggest_drift_angle(&cfg, 1.0, 0.0, 1.5).unwrap();
        assert!(kept > always + 0.2, "{}: held stick {kept} vs always straightening {always}", cfg.id);
    }
}

#[test]
fn throttle_in_a_slide_turns_spinning_front_wheels_further_into_the_corner() {
    for cfg in fixture_cars() {
        let run = |keys: &[usize]| {
            let mut sim = Sim::new(&cfg, |c| c["peak_torque"] = json!(600.0))?;
            sim.set_motion([8.0, 0.0, -14.0], [0.0, 0.8, 0.0]);
            let mut furthest = f64::MIN;
            for _ in 0..60 {
                sim.run(&input(keys), 1);
                furthest = furthest.max(-sim.car.drivetrain.front_axle_state().slip_angle);
            }
            Some((furthest, sim.car.drivetrain.drive_mode))
        };
        let (Some((coast, mode)), Some((power, _))) = (run(&[STEER_LEFT]), run(&[FWD_PEDAL, STEER_LEFT])) else { return };
        if matches!(mode, DriveMode::Rwd) {
            assert!((power - coast).abs() < 0.05, "{}: {power} on the throttle vs {coast} coasting", cfg.id);
        } else {
            assert!(power > coast + 0.15, "{}: {power} on the throttle vs {coast} coasting", cfg.id);
        }
    }
}

#[test]
fn switching_the_steering_assist_off_steers_as_with_no_yaw_hold() {
    let cfg = baseline_car();
    let run = |gain: f64, assist: bool| {
        let mut sim = Sim::new(&cfg, |c| c["yaw_hold_gain"] = json!(gain))?;
        sim.car.steer_assist = assist;
        sim.set_motion([0.0, 0.0, -15.0], [0.0, 1.0, 0.0]);
        sim.run(&CarInput::default(), 20);
        Some(sim.car.steering)
    };
    let (Some(off), Some(none), Some(on)) = (run(1.0, false), run(0.0, true), run(1.0, true)) else { return };
    assert_eq!(off, none);
    assert!((on - off).abs() > 0.01, "the assist changes the steering: {on} vs {off}");
}

#[test]
fn holding_left_still_turns_left_with_the_yaw_hold_on() {
    for cfg in fixture_cars() {
        let Some(r) = yaw_rate_with_hold(&cfg, 1.0, 0.0, &[STEER_LEFT], 40) else { return };
        assert!(r > 0.02, "{}: {r}", cfg.id);
    }
}

#[test]
fn peak_grip_angle_grows_with_the_peak_slip_and_never_passes_a_right_angle() {
    assert_eq!(peak_grip_angle(0.0), 0.0);
    assert!(peak_grip_angle(0.1) < peak_grip_angle(0.2));
    assert!((peak_grip_angle(5.0) - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
}

#[test]
fn snapshot_is_stable_and_round_trips_through_restore() {
    let Some(mut a) = Sim::new(&baseline_car(), |_| {}) else { return };
    a.run(&input(&[FWD_PEDAL, STEER_LEFT]), 90);
    let snap = a.car.snapshot(&a.gw);
    assert_eq!(snap, a.car.snapshot(&a.gw), "reading a snapshot changes nothing");
    assert_eq!(serde_json::from_str::<Value>(&snap.to_string()).unwrap(), snap, "JSON safe");

    let mut b = Sim::new(&baseline_car(), |_| {}).unwrap();
    restore_car(&mut b.car, &mut b.gw, &snap);
    let again = b.car.snapshot(&b.gw);
    for k in ["steering", "damage", "drivetrain", "_hold_anchor_set", "controls_locked", "_suppress_impact_frames"] {
        assert_eq!(again[k], snap[k], "{k} survives a restore");
    }
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&again), keys(&snap));
}

#[test]
fn a_restore_runs_the_suspension_on_the_recorded_worn_dampers() {
    let Some(mut a) = Sim::new(&baseline_car(), |_| {}) else { return };
    a.car.damage.damper_wear = [0.5; 4];
    a.set_velocity([0.0, -1.0, 0.0]);
    a.run(&CarInput::default(), 1);
    let snap = a.car.snapshot(&a.gw);
    let body_after = |wear_before: f32| {
        let mut b = Sim::new(&baseline_car(), |_| {}).unwrap();
        for w in &mut b.car.vehicle.wheels {
            w.damper_wear = wear_before;
        }
        restore_car(&mut b.car, &mut b.gw, &snap);
        b.gw.world.body_state(b.car.id)
    };
    assert_eq!(body_after(0.0), body_after(0.5));
}

#[test]
fn a_grippy_car_dropped_on_the_ground_comes_to_rest() {
    let Some(mut sim) = Sim::new(&baseline_car(), |c| {
        c["low_speed_grip_boost_max"] = json!(30.0);
        c["low_speed_grip_boost_kmh"] = json!(30.0);
    }) else {
        return;
    };
    let s = sim.gw.world.body_state(sim.car.id);
    sim.gw.world.set_body_state(sim.car.id, [s[0], s[1] + 1.0, s[2]], [s[3], s[4], s[5], s[6]], [0.3, 0.0, 0.0], [0.0; 3]);
    sim.run(&CarInput::default(), 300);
    for _ in 0..30 {
        sim.run(&CarInput::default(), 1);
        let v = sim.car.vehicle.linear_velocity.length();
        assert!(v < 0.02, "still shaking at {v} m/s");
    }
}

#[test]
fn the_steering_request_eases_toward_the_input_at_its_rate_or_at_once_at_zero() {
    for cfg in fixture_cars() {
        let request_after = |rate: f64, ticks: usize| -> Option<f64> {
            let mut sim = Sim::new(&cfg, |c| c["steer_request_rate"] = json!(rate))?;
            sim.set_velocity([0.0, 0.0, -15.0]);
            sim.run(&input(&[STEER_LEFT]), ticks);
            Some(sim.car.steer_request)
        };
        let Some(first) = request_after(5.0, 1) else { return };
        assert!(first > 0.0 && first < 0.5, "{}: one tick in, the request has only begun to move ({first})", cfg.id);
        let later = request_after(5.0, 120).unwrap();
        assert!(later > 0.95, "{}: two seconds in, it has caught up ({later})", cfg.id);
        assert!(request_after(0.0, 1).unwrap() > 0.99, "{}: rate 0 follows the input at once", cfg.id);
    }
}

#[test]
fn the_yaw_readout_points_the_way_the_car_is_asked_to_turn() {
    for cfg in fixture_cars() {
        for (key, sign) in [(STEER_LEFT, 1.0), (STEER_RIGHT, -1.0)] {
            let Some(mut sim) = Sim::new(&cfg, |c| c["steer_request_rate"] = json!(10.0)) else { return };
            sim.set_velocity([0.0, 0.0, -15.0]);
            let (mut asked, mut tyres) = (0.0, 0.0);
            for _ in 0..20 {
                sim.run(&input(&[key]), 1);
                let y = sim.car.yaw;
                (asked, tyres) = (asked + y.asked, tyres + y.tyres);
                assert!(y.scale > 0.0);
                assert_eq!(y.input, sim.car.steer_request, "{}: the input reads as eased, not as the key", cfg.id);
                assert!(y.input * sign > 0.0 && y.input.abs() < 1.0, "{}: {}", cfg.id, y.input);
            }
            assert!(asked * sign > 0.0, "{} {sign}: the steering asks to turn that way ({asked})", cfg.id);
            assert!(tyres * sign > 0.0, "{} {sign}: the tyres turn the car that way ({tyres})", cfg.id);
        }
    }
}

#[test]
fn the_input_readout_ignores_a_slide_the_driver_is_not_steering_in() {
    for cfg in fixture_cars() {
        let Some(mut sim) = Sim::new(&cfg, |_| {}) else { return };
        sim.set_velocity([5.0, 0.0, -14.0]);
        sim.run(&input(&[]), 5);
        assert_eq!(sim.car.yaw.input, 0.0, "{}", cfg.id);
        assert!(sim.car.yaw.asked < 0.0, "{}: the steering itself asks to straighten ({})", cfg.id, sim.car.yaw.asked);
    }
}

fn front_heading_x(cfg: &CarConfig, tweak: impl FnOnce(&mut Value)) -> Option<(f32, f32)> {
    let sim = Sim::new(cfg, tweak)?;
    let heading = |side: f32| {
        let i = sim.car.vehicle.params.iter().position(|p| p.steers && p.side == side).unwrap();
        sim.car.drivetrain.contacts[i].fwd.x
    };
    Some((heading(-1.0), heading(1.0)))
}

#[test]
fn toe_in_points_the_two_front_wheels_towards_each_other_and_none_leaves_them_square() {
    for cfg in fixture_cars() {
        let Some((l0, r0)) = front_heading_x(&cfg, |_| {}) else { return };
        assert!(l0.abs() < 1e-3 && r0.abs() < 1e-3, "{}: no toe, both point dead ahead ({l0}, {r0})", cfg.id);
        let (l, r) = front_heading_x(&cfg, |c| c["static_toe_deg_front"] = json!(1.0)).unwrap();
        assert!(l > 1e-3 && r < -1e-3, "{}: toe-in turns the left nose right and the right nose left ({l}, {r})", cfg.id);
        let (l, r) = front_heading_x(&cfg, |c| c["static_toe_deg_front"] = json!(-1.0)).unwrap();
        assert!(l < -1e-3 && r > 1e-3, "{}: toe-out does the opposite ({l}, {r})", cfg.id);
    }
}

fn slide_left_over(cfg: &CarConfig, tweak: impl FnOnce(&mut Value)) -> Option<f32> {
    let mut sim = Sim::new(cfg, tweak)?;
    sim.set_velocity([6.0, 0.0, 0.0]);
    sim.run(&CarInput::default(), 30);
    Some(sim.car.vehicle.linear_velocity.x.abs())
}

#[test]
fn camber_off_the_ground_costs_grip_only_when_the_tyre_is_set_to_lose_it() {
    for cfg in fixture_cars() {
        let Some(plain) = slide_left_over(&cfg, |c| c["static_camber_deg_front"] = json!(6.0)) else { return };
        let costs = slide_left_over(&cfg, |c| {
            c["static_camber_deg_front"] = json!(6.0);
            c["static_camber_deg_rear"] = json!(6.0);
            c["tire_camber_grip_loss"] = json!(60.0);
        })
        .unwrap();
        let rest = slide_left_over(&cfg, |c| {
            c["static_camber_deg_rear"] = json!(6.0);
        })
        .unwrap();
        assert!(costs > plain + 0.05, "{}: leaning tyres with a grip loss hold the slide less well ({costs} vs {plain})", cfg.id);
        assert!((plain - rest).abs() < 0.2, "{}: with no grip loss set, camber alone leaves grip as it was ({plain} vs {rest})", cfg.id);
    }
}

fn rack_torque_turning(cfg: &CarConfig, key: usize, tweak: impl FnOnce(&mut Value)) -> Option<f64> {
    rack_torque_over(cfg, key, 30, tweak)
}

fn rack_torque_over(cfg: &CarConfig, key: usize, ticks: usize, tweak: impl FnOnce(&mut Value)) -> Option<f64> {
    let mut sim = Sim::new(cfg, tweak)?;
    sim.set_velocity([0.0, 0.0, -15.0]);
    let mut sum = 0.0;
    for _ in 0..ticks {
        sim.run(&input(&[key]), 1);
        sum += sim.car.rack.torque;
    }
    Some(sum)
}

#[test]
fn a_car_with_no_steering_geometry_reads_no_rack_torque() {
    for cfg in fixture_cars() {
        let Some(t) = rack_torque_turning(&cfg, STEER_LEFT, |_| {}) else { return };
        assert!(t.abs() < 1e-6, "{}: no trail or scrub means no lever arm ({t})", cfg.id);
    }
}

#[test]
fn trail_makes_the_tyres_try_to_straighten_the_wheels() {
    for cfg in fixture_cars() {
        for (key, sign) in [(STEER_LEFT, 1.0), (STEER_RIGHT, -1.0)] {
            let Some(with_trail) = rack_torque_turning(&cfg, key, |c| c["mech_trail_m_front"] = json!(0.03)) else { return };
            assert!(with_trail * sign < 0.0, "{} {sign}: the torque opposes the turn ({with_trail})", cfg.id);
        }
    }
}

#[test]
fn the_tyres_own_pneumatic_trail_adds_to_the_pull_while_below_the_limit_and_fades_at_it() {
    let (mut below, mut at_limit) = (0, 0);
    for cfg in fixture_cars() {
        let run = |pneumatic: f64| {
            let mut sim = Sim::new(&cfg, |c| {
                c["mech_trail_m_front"] = json!(0.03);
                c["tire_pneumatic_trail_m"] = json!(pneumatic);
            })?;
            sim.set_velocity([0.0, 0.0, -15.0]);
            let mut ticks = Vec::new();
            for _ in 0..60 {
                sim.run(&input(&[STEER_LEFT]), 1);
                let uses: Vec<f64> = sim.car.vehicle.params.iter().enumerate().filter(|(_, p)| p.steers).map(|(i, _)| sim.car.drivetrain.contacts[i].slip_use).collect();
                let (lo, hi) = (uses.iter().copied().fold(f64::MAX, f64::min), uses.iter().copied().fold(0.0f64, f64::max));
                ticks.push((sim.car.rack.torque, lo, hi));
            }
            Some(ticks)
        };
        let (Some(plain), Some(with)) = (run(0.0), run(0.03)) else { return };
        for ((a, ..), (b, lo, hi)) in plain.iter().zip(&with) {
            if *hi < 0.9 && a.abs() > 1.0 {
                assert!(b.abs() > a.abs(), "{}: below the limit pneumatic trail adds to the pull ({b} vs {a}, use {hi})", cfg.id);
                below += 1;
            } else if *lo >= 1.0 {
                assert!((b - a).abs() <= 1e-6 * (a.abs() + 1.0), "{}: at the limit it has faded ({b} vs {a})", cfg.id);
                at_limit += 1;
            }
        }
    }
    assert!(below > 0 && at_limit > 0, "the run covered both regimes ({below}, {at_limit})");
}

#[test]
fn geometry_numbers_do_not_move_the_car_when_every_axle_is_neutral() {
    let Some(a) = rack_torque_turning(&baseline_car(), STEER_LEFT, |_| {}) else { return };
    let b = rack_torque_turning(&baseline_car(), STEER_LEFT, |c| {
        for k in ["static_toe_deg_front", "static_camber_deg_front", "tire_camber_grip_loss"] {
            c[k] = json!(0.0);
        }
    })
    .unwrap();
    assert_eq!(a, b);
}

#[test]
fn authored_static_camber_holds_at_the_cars_own_ride_height_whatever_the_gain() {
    for cfg in fixture_cars() {
        let Some(sim) = Sim::new(&cfg, |c| {
            c["static_camber_deg_front"] = json!(-2.0);
            c["camber_gain_deg_per_m_front"] = json!(-30.0);
        }) else {
            return;
        };
        for (p, w) in sim.car.vehicle.params.iter().zip(&sim.car.vehicle.wheels).filter(|(p, _)| p.steers) {
            let frame = engine_sim::geometry::wheel_frame(&p.geometry, p.side, p.travel_from_ride(w.suspension_length), w.steering, p.radius as f64, true);
            let deg = (frame.camber as f64).to_degrees();
            assert!((deg + 2.0).abs() < 0.5, "{}: standing still, the front tyre leans at its authored static camber ({deg})", cfg.id);
        }
    }
}

fn front_rear_travel(sim: &Sim) -> (f64, f64) {
    let v = &sim.car.vehicle;
    let (mut f, mut nf, mut r, mut nr) = (0.0, 0.0, 0.0, 0.0);
    for (p, w) in v.params.iter().zip(&v.wheels) {
        let c = p.travel_from_ride(w.suspension_length);
        if p.steers { f += c; nf += 1.0 } else { r += c; nr += 1.0 }
    }
    (f / nf, r / nr)
}

fn travel_after(cfg: &CarConfig, brake: bool, ticks: usize) -> Option<((f64, f64), bool)> {
    let mut sim = Sim::new(cfg, |_| {})?;
    sim.set_velocity([0.0, 0.0, -6.0]);
    let mut grounded = true;
    for _ in 0..ticks {
        sim.run(&input(if brake { &[BRAKE] } else { &[] }), 1);
        grounded &= sim.car.vehicle.wheels.iter().all(|w| w.in_contact);
    }
    Some((front_rear_travel(&sim), grounded))
}

#[test]
fn braking_on_flat_ground_dives_the_nose_and_lifts_the_tail() {
    for cfg in fixture_cars() {
        let Some(((fb, rb), grounded)) = travel_after(&cfg, true, 30) else { return };
        let ((fc, rc), _) = travel_after(&cfg, false, 30).unwrap();
        assert!(grounded, "{}: a wheel left the ground", cfg.id);
        assert!(fb > fc, "{}: braking front {fb} vs coasting {fc}", cfg.id);
        assert!(rb < rc, "{}: braking rear {rb} vs coasting {rc}", cfg.id);
    }
}

fn wheel_input(left: f32, right: f32) -> CarInput {
    let mut a = [0.0f32; 11];
    a[FWD_PEDAL] = 0.3;
    a[STEER_LEFT] = left;
    a[STEER_RIGHT] = right;
    CarInput(a)
}

fn steering_after(cfg: &CarConfig, direct: bool, left: f32, right: f32, slide: bool) -> Option<f64> {
    let mut sim = Sim::new(cfg, |_| {})?;
    sim.car.direct_steering = direct;
    sim.set_velocity(if slide { [6.0, 0.0, -14.0] } else { [0.0, 0.0, -14.0] });
    sim.run(&wheel_input(left, right), 30);
    Some(sim.car.steering)
}

#[test]
fn direct_steering_turns_the_wheels_in_proportion_to_the_wheel_angle() {
    for cfg in fixture_cars() {
        let Some(zero) = steering_after(&cfg, true, 0.0, 0.0, false) else { return };
        assert!(zero.abs() < 1e-9, "{}: a centred wheel steers straight ({zero})", cfg.id);
        let mut last = 0.0;
        for s in [0.25f32, 0.5, 0.75, 1.0] {
            let left = steering_after(&cfg, true, s, 0.0, false).unwrap();
            let right = steering_after(&cfg, true, 0.0, s, false).unwrap();
            assert!(left.abs() > last, "{}: more wheel angle, more road-wheel angle", cfg.id);
            assert!((left + right).abs() < 1e-9, "{}: left and right mirror each other", cfg.id);
            assert!(left * right < 0.0, "{}: they turn opposite ways", cfg.id);
            last = left.abs();
        }
        let half = steering_after(&cfg, true, 0.5, 0.0, false).unwrap().abs();
        assert!((half * 2.0 - last).abs() < 1e-6, "{}: half the wheel is half the lock", cfg.id);
    }
}

#[test]
fn direct_steering_ignores_the_assists_that_would_counter_steer_a_slide() {
    for cfg in fixture_cars() {
        let Some(direct) = steering_after(&cfg, true, 0.0, 0.0, true) else { return };
        assert!(direct.abs() < 1e-9, "{}: the driver, not the car, decides to catch the slide ({direct})", cfg.id);
        let assisted = steering_after(&cfg, false, 0.0, 0.0, true).unwrap();
        assert!(assisted.abs() > 1e-4, "{}: the assisted car does counter-steer here, so the test can tell them apart ({assisted})", cfg.id);
    }
}

fn rear_wheel_gap(lock: f64) -> Option<f64> {
    let mut sim = Sim::new(&baseline_car(), |c| {
        c["diff_lock_axle"] = json!(lock);
        c["diff_preload_nm"] = json!(50.0);
    })?;
    sim.run(&input(&[FWD_PEDAL, STEER_LEFT]), 240);
    let d = &sim.car.drivetrain;
    let rear: Vec<f64> = (0..d.specs.len()).filter(|&i| d.specs[i].use_as_traction).map(|i| d.wheel_w[i]).collect();
    Some((rear[0] - rear[1]).abs())
}

#[test]
fn a_locked_rear_diff_keeps_the_rear_wheels_on_one_speed_in_a_corner_and_an_open_one_does_not() {
    let (Some(locked), Some(open)) = (rear_wheel_gap(1.0), rear_wheel_gap(0.0)) else { return };
    assert!(locked < 1e-6, "a locked axle turns both wheels at one speed: {locked}");
    assert!(open > locked, "an open axle lets the inside wheel turn slower: {open}");
}

fn crash(at: [f32; 3], half: [f32; 3], speed: [f32; 3]) -> Option<Sim> {
    let mut sim = Sim::new(&baseline_car(), |c| {
        c["damage_wheel_toe_max"] = json!(0.3);
        c["dent_depth_m"] = json!(0.5);
        c["dent_radius_m"] = json!(1.0);
    })?;
    let o = sim.pos();
    sim.gw.add_static(&Shape::boxed(half), [o.x + at[0], o.y + at[1], o.z + at[2]], 1, 1);
    sim.set_velocity(speed);
    sim.run(&CarInput::default(), 30);
    assert!(sim.car.damage.hp < sim.car.damage.max_hp, "the car hit it");
    Some(sim)
}

#[test]
fn driving_into_a_wall_dents_the_nose_and_not_the_tail() {
    let Some(sim) = crash([0.0, 0.0, -2.6], [3.0, 2.0, 0.2], [0.0, 0.0, -12.0]) else { return };
    let d = &sim.car.damage.dents;
    assert!(d.sample(Vec3::new(0.0, 0.0, -1.9)).z > 0.05, "{:?}", d.sample(Vec3::new(0.0, 0.0, -1.9)));
    assert_eq!(d.sample(Vec3::new(0.0, 0.0, 1.9)), Vec3::ZERO);
}

#[test]
fn sliding_into_a_post_ahead_of_a_wheel_bends_that_wheel_and_moves_its_suspension() {
    let hp = baseline_car().wheel_hardpoints();
    let Some(mut sim) = crash([-1.1, 0.0, hp[0][1] - 0.35], [0.15, 2.0, 0.15], [-9.0, 0.0, 0.0]) else { return };
    let d = &sim.car.damage;
    let bent = |i: usize| d.wheel_toe[i].abs();
    assert!(bent(0) > 0.02 && bent(0) > 4.0 * bent(3), "{:?}", d.wheel_toe);
    assert!(d.mounts[0].moved.x > 0.02, "{:?}", d.mounts);
    assert!(sim.car.vehicle.wheels[0].position.x > sim.car.vehicle.params[0].hardpoint.x + 0.02, "the wheel hangs from the moved mount");
    sim.car.damage.repair();
    sim.run(&CarInput::default(), 3);
    assert!((sim.car.vehicle.wheels[0].position.x - sim.car.vehicle.params[0].hardpoint.x).abs() < 1e-3);
}

#[test]
fn a_raised_mount_lets_its_corner_of_the_body_sit_lower() {
    let Some(mut sim) = Sim::new(&baseline_car(), |_| {}) else { return };
    let corner = |s: &Sim| s.car.vehicle.transform.xform(s.car.vehicle.params[0].hardpoint).y;
    let before = corner(&sim);
    sim.car.damage.mounts[0].moved.y = 0.1;
    sim.run(&CarInput::default(), 240);
    assert!(sim.car.vehicle.wheels[0].in_contact);
    assert!(corner(&sim) < before - 0.02, "{before} -> {}", corner(&sim));
}

#[test]
fn a_dented_car_survives_a_snapshot_and_restore() {
    let hp = baseline_car().wheel_hardpoints();
    let Some(a) = crash([-1.1, 0.0, hp[0][1] - 0.35], [0.15, 2.0, 0.15], [-9.0, 0.0, 0.0]) else { return };
    let snap = a.car.snapshot(&a.gw);
    let mut b = Sim::new(&baseline_car(), |_| {}).unwrap();
    b.car.dcfg = a.car.dcfg.clone();
    restore_car(&mut b.car, &mut b.gw, &snap);
    assert_eq!(b.car.damage.snapshot(), a.car.damage.snapshot());
}

#[test]
fn a_car_landing_on_its_roof_or_a_corner_stays_on_top_of_the_ground() {
    const N: u32 = 65;
    let bumpy: Vec<f32> = (0..N * N).map(|i| 0.4 * ((i % N) as f32 * 0.7).sin() * ((i / N) as f32 * 0.5).cos()).collect();
    for roll in [std::f32::consts::PI, 2.4] {
        for drop in 0..8 {
            let mut gw = GameWorld::new();
            gw.add_static(&Shape::height_map(&bumpy, N, N), [0.0; 3], 1, 1);
            let (sin, cos) = (roll * 0.5).sin_cos();
            let mut car = Car::spawn(&mut gw, &synthetic_setup(&baseline_car(), &physics::testing::template()), [0.0, 2.0 + drop as f32 * 0.03, 0.0], [0.0, 0.0, sin, cos], 1);
            let s = gw.world.body_state(car.id);
            gw.world.set_body_state(car.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], [0.0, -8.0, -10.0], [0.0; 3]);
            car.vehicle.sync(&mut gw);
            for _ in 0..90 {
                car.tick(&mut gw, &CarInput::default(), None, None, None);
            }
            let y = car.vehicle.transform.origin.y;
            assert!(y > -0.5, "rolled {roll}, drop {drop}: the car fell through the ground to {y}");
        }
    }
}

fn beside_a_wall(name: &str, side: f32, speed: [f32; 3]) -> Sim {
    let mut sim = Sim::new(&baseline_car(), |_| {}).unwrap();
    let wall = sim.gw.add_static(&Shape::boxed([0.5, 3.0, 200.0]), [side * (baseline_car().body[0] * 0.5 + 0.55), 2.0, 0.0], 1, 1);
    sim.gw.set_name(wall, name);
    sim.set_velocity(speed);
    sim
}

fn hardest(impacts: &[Impact]) -> Impact {
    *impacts.iter().max_by(|a, b| a.dv_ms.total_cmp(&b.dv_ms)).expect("the car hit something")
}

#[test]
fn a_crash_reports_its_side_its_strength_and_what_was_struck() {
    for (name, struck) in [
        ("Building", Struck::Stone),
        ("Shop", Struck::Stone),
        ("EdgeWall", Struck::Stone),
        ("LogPile3", Struck::Wood),
        ("Collision", Struck::Fence),
        ("", Struck::Ground),
    ] {
        let mut sim = beside_a_wall(name, -1.0, [-6.0, 0.0, 0.0]);
        sim.run(&CarInput::default(), 10);
        let hit = hardest(&sim.car.impacts);
        assert_eq!(hit.struck, struck, "{name}");
        assert!(hit.at.x < 0.0, "{name}: hit on the left, at {:?}", hit.at);
        assert!(hit.dv_ms > 1.0 && hit.dv_ms < 12.0, "{name}: {}", hit.dv_ms);
    }
    let mut sim = beside_a_wall("Building", 1.0, [6.0, 0.0, 0.0]);
    sim.run(&CarInput::default(), 10);
    assert!(hardest(&sim.car.impacts).at.x > 0.0);
}

#[test]
fn a_tree_is_reported_as_a_tree_even_when_the_hit_fells_it() {
    for (height, falls) in [(3.0, true), (16.0, false)] {
        let mut sim = Sim::new(&baseline_car(), |_| {}).unwrap();
        let params = TreeParams { radius: 0.5, height: 6.0, min_hitbox_height: 2.0, full_height: 16.0, collision_m: 50.0 };
        let mut trees = Trees::new(vec![1.0, 0.0, 0.0, 0.0, 0.0, height, 0.0, 0.0, 0.0, 0.0, 1.0, -8.0], vec![0, 1], 1, 100.0, params);
        trees.update(&mut sim.gw, &[[0.0, 0.0]]);
        sim.set_velocity([0.0, 0.0, -10.0]);
        for _ in 0..90 {
            sim.car.tick(&mut sim.gw, &CarInput::default(), None, Some(&mut trees), None);
            if !sim.car.impacts.is_empty() {
                break;
            }
        }
        assert_eq!(!sim.car.felled_trees.is_empty(), falls);
        assert_eq!(sim.car.impacts.first().map(|i| i.struck), Some(Struck::Tree));
    }
}

#[test]
fn landing_on_the_wheels_is_no_impact() {
    let mut sim = sim!(baseline_car());
    let s = sim.gw.world.body_state(sim.car.id);
    sim.gw.world.set_body_state(sim.car.id, [s[0], s[1] + 0.3, s[2]], [s[3], s[4], s[5], s[6]], [0.0, 0.0, -10.0], [0.0; 3]);
    sim.car.vehicle.sync(&mut sim.gw);
    assert!(!sim.car.is_grounded());
    sim.run(&CarInput::default(), 90);
    assert!(sim.car.is_grounded());
    assert_eq!((sim.car.impacts.len(), sim.car.scrape), (0, None));
}

#[test]
fn a_reset_reports_no_impact_and_forgets_the_last_ones() {
    let mut sim = beside_a_wall("Building", -1.0, [-6.0, 0.0, -20.0]);
    while sim.car.scrape.is_none() {
        sim.run(&CarInput::default(), 1);
    }
    assert!(!sim.car.impacts.is_empty());
    let start = Transform3D::new(sim.car.vehicle.transform.basis, Vec3::new(50.0, sim.pos().y, 5.0));
    sim.car.reset_to(&mut sim.gw, start);
    assert_eq!((sim.car.impacts.len(), sim.car.scrape), (0, None));
    sim.run(&CarInput::default(), 10);
    assert_eq!((sim.car.impacts.len(), sim.car.scrape), (0, None));
}

#[test]
fn a_knock_that_does_no_damage_and_one_on_an_invulnerable_car_are_still_reported() {
    let mut sim = beside_a_wall("Building", -1.0, [0.0; 3]);
    fastest_scrape_pushed_left(&mut sim, 40);
    assert_eq!(sim.car.damage.hp, sim.car.damage.max_hp);
    assert!(hardest(&sim.car.impacts).dv_ms > 0.0);

    let mut sim = beside_a_wall("Building", -1.0, [-6.0, 0.0, 0.0]);
    sim.car.damage.invulnerable = true;
    sim.run(&CarInput::default(), 10);
    assert_eq!(sim.car.damage.hp, sim.car.damage.max_hp);
    assert!(hardest(&sim.car.impacts).dv_ms > 1.0);
}

fn fastest_scrape_pushed_left(sim: &mut Sim, ticks: usize) -> Scrape {
    let mut found: Vec<Scrape> = Vec::new();
    for _ in 0..ticks {
        sim.gw.world.add_force(sim.car.id, [-20_000.0, 0.0, 0.0]);
        sim.run(&CarInput::default(), 1);
        found.extend(sim.car.scrape);
    }
    found.into_iter().max_by(|a, b| a.speed_ms.total_cmp(&b.speed_ms)).expect("the car touches the wall")
}

#[test]
fn sliding_along_a_wall_scrapes_at_the_cars_speed_and_resting_against_it_does_not() {
    let sliding = fastest_scrape_pushed_left(&mut beside_a_wall("Building", -1.0, [-1.0, 0.0, -15.0]), 20);
    assert!((12.0..17.0).contains(&sliding.speed_ms), "{sliding:?}");
    assert_eq!(sliding.struck, Struck::Stone);
    assert!(sliding.at.x < 0.0);
    let mut sim = beside_a_wall("Building", -1.0, [0.0; 3]);
    fastest_scrape_pushed_left(&mut sim, 60);
    let resting = fastest_scrape_pushed_left(&mut sim, 20);
    assert!(resting.speed_ms < 0.1, "{resting:?}");
}

#[test]
fn nothing_scrapes_once_the_car_is_clear_of_the_wall() {
    let mut sim = beside_a_wall("Building", -1.0, [-1.0, 0.0, -15.0]);
    fastest_scrape_pushed_left(&mut sim, 20);
    sim.set_velocity([6.0, 0.0, -15.0]);
    sim.run(&CarInput::default(), 20);
    assert_eq!(sim.car.scrape, None);
}
