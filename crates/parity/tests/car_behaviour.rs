//! Behaviour of the Rust car on flat ground, ported from `test_car.gd`, `test_grip_servo_steering.gd` and `test_car_snapshot.gd`.
//! Cars are synthetic (`physics::testing`); only the untuned `GameConfig` defaults come from the recorded `car_setup.json`.

use engine_sim::surface::Surface;
use gdcompat::{Transform3D, Vec3};
use physics::car::{grip_servo_step, lateral_grip_share, longitudinal_demand_scale, wind_magnitude, Car, CarInput, Wind};
use physics::restore::restore_car;
use physics::testing::{baseline_car, fixture_cars, synthetic_setup, CarConfig};
use physics::vehicle::arr;
use physics::world::GodotWorld;
use physics::Shape;
use serde_json::{json, Value};

const FWD_PEDAL: usize = 0;
const BRAKE: usize = 1;
const STEER_LEFT: usize = 2;
const HANDBRAKE: usize = 4;

fn input(set: &[usize]) -> CarInput {
    let mut a = [0.0f32; 11];
    for &i in set {
        a[i] = 1.0;
    }
    CarInput(a)
}

struct Sim {
    gw: GodotWorld,
    car: Car,
    setup: Value,
}

fn template() -> Option<Value> {
    let p = parity::reference("car_setup.json")?;
    Some(serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap())
}

fn ground(gw: &mut GodotWorld) {
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
}

impl Sim {
    fn new(cfg: &CarConfig, tweak: impl FnOnce(&mut Value)) -> Option<Sim> {
        let mut setup = synthetic_setup(cfg, &template()?);
        tweak(&mut setup["config"]);
        let mut gw = GodotWorld::new();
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
        let s = self.gw.world.body_state(self.car.id);
        self.gw.world.set_body_state(self.car.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], v, [0.0; 3]);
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

fn yaw_rate_after_slide(torque: f64, handbrake: bool) -> Option<f32> {
    let mut sim = Sim::new(&baseline_car(), |c| {
        c["spin_assist_torque"] = json!(torque);
        c["spin_assist_angle"] = json!(0.2);
    })?;
    sim.set_velocity([8.0, 0.0, -8.0]);
    let i = if handbrake { input(&[HANDBRAKE]) } else { CarInput::default() };
    sim.run(&i, 5);
    Some(sim.car.vehicle.angular_velocity.y)
}

#[test]
fn spin_assist_yaws_the_nose_back_toward_travel() {
    let (Some(on), Some(off)) = (yaw_rate_after_slide(2000.0, false), yaw_rate_after_slide(0.0, false)) else { return };
    assert!(on < off - 0.01, "a car sliding to its left (travel +x) is turned that way: {on} vs {off}");
}

#[test]
fn spin_assist_is_suppressed_by_the_handbrake() {
    let (Some(on), Some(off)) = (yaw_rate_after_slide(2000.0, true), yaw_rate_after_slide(0.0, true)) else { return };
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

#[test]
fn a_gentle_drive_costs_no_hp() {
    let mut sim = sim!(baseline_car());
    let max = sim.car.damage.snapshot().hp;
    sim.run(&input(&[FWD_PEDAL]), 120);
    assert_eq!(sim.car.damage.snapshot().hp, max);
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
    fn surface_at(&self, _x: f64, _z: f64) -> [f32; 2] {
        [0.0, 0.0]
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

#[test]
fn servo_step_is_proportional_zero_at_setpoint_and_reverses() {
    assert_eq!(grip_servo_step(0.0, 0.2), 0.0);
    assert_eq!(grip_servo_step(0.4, 0.2), 2.0 * grip_servo_step(0.2, 0.2));
    assert_eq!(grip_servo_step(-0.3, 0.2), -grip_servo_step(0.3, 0.2));
    assert_eq!(grip_servo_step(0.3, 0.4), 2.0 * grip_servo_step(0.3, 0.2));
}

#[test]
fn a_single_demand_is_left_untouched_and_two_pinned_demands_land_on_the_circle() {
    assert_eq!(longitudinal_demand_scale(0.6, 0.0), 1.0);
    assert_eq!(longitudinal_demand_scale(0.0, 0.7), 1.0);
    let s = longitudinal_demand_scale(1.0, 1.0);
    assert!((s * 2.0f64.sqrt() - 1.0).abs() < 1e-6);
}

#[test]
fn the_scale_never_amplifies_and_more_steering_takes_more_from_the_pedal() {
    let mut last = 1.0;
    for k in 0..=10 {
        let s = longitudinal_demand_scale(1.0, k as f64 / 10.0);
        assert!(s <= 1.0 && s <= last + 1e-12);
        last = s;
    }
}

#[test]
fn the_lateral_share_never_amplifies_ignores_sign_and_shrinks_with_spend() {
    let mut last = f64::MAX;
    for k in 0..=10 {
        let spent = k as f64 / 10.0;
        let share = lateral_grip_share(0.8, spent);
        assert!(share <= 0.8 + 1e-12 && share > 0.0);
        assert!(share <= last + 1e-12);
        assert_eq!(share, lateral_grip_share(0.8, -spent));
        last = share;
    }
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
