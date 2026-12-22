//! Puts a `Car` into the state a snapshot recorded, so a test can run a single tick from any recorded row.

use crate::car::Car;
use crate::damage::{DamageSnapshot, WHEEL_NAMES};
use crate::vehicle::{arr, quat_from_basis};
use crate::world::GameWorld;
use gdcompat::{Basis, Vec3};
use serde_json::Value;

fn v3(v: &Value) -> Vec3 {
    Vec3::new(v[0].as_f64().unwrap() as f32, v[1].as_f64().unwrap() as f32, v[2].as_f64().unwrap() as f32)
}

pub fn restore_car(car: &mut Car, gw: &mut GameWorld, s: &Value) {
    let b = &s["basis"];
    let col = |i: usize| Vec3::new(b[3 * i].as_f64().unwrap() as f32, b[3 * i + 1].as_f64().unwrap() as f32, b[3 * i + 2].as_f64().unwrap() as f32);
    let basis = Basis::from_columns(col(0), col(1), col(2));
    gw.world.set_body_state(car.id, arr(v3(&s["origin"])), quat_from_basis(&basis), arr(v3(&s["linear_velocity"])), arr(v3(&s["angular_velocity"])));
    let d = &s["damage"];
    let damper_wear: [f64; 4] = std::array::from_fn(|i| d["damper_wear"][i].as_f64().unwrap_or(0.0));
    for (p, w) in car.vehicle.params.iter().zip(car.vehicle.wheels.iter_mut()) {
        let rec = &s["wheels"][&p.name];
        w.damper_wear = WHEEL_NAMES.iter().position(|n| *n == p.name).map_or(0.0, |i| damper_wear[i]) as f32;
        w.suspension_length = p.hardpoint.y - rec["position"][1].as_f64().unwrap() as f32;
        w.steering = rec["steering"].as_f64().unwrap() as f32;
    }
    car.vehicle.sync(gw);
    car.vehicle.transform = gdcompat::Transform3D::new(basis, v3(&s["origin"]));
    car.vehicle.linear_velocity = v3(&s["linear_velocity"]);
    car.vehicle.angular_velocity = v3(&s["angular_velocity"]);
    for (p, w) in car.vehicle.params.iter().zip(car.vehicle.wheels.iter_mut()) {
        let rec = &s["wheels"][&p.name];
        w.in_contact = rec["in_contact"].as_bool().unwrap();
        w.contact_point = v3(&rec["contact_point"]);
        w.contact_normal = v3(&rec["contact_normal"]);
    }
    car.steering = s["steering"].as_f64().unwrap();
    car.hold_anchor = v3(&s["_hold_anchor"]);
    car.hold_anchor_set = s["_hold_anchor_set"].as_bool().unwrap();
    car.hold_anchor_yaw = s["_hold_anchor_yaw"].as_f64().unwrap();
    car.suppress_impact_frames = s["_suppress_impact_frames"].as_i64().unwrap();
    car.wind_odometer = s["_wind_odometer"].as_f64().unwrap_or(0.0);
    car.controls_locked = s["controls_locked"].as_bool().unwrap();
    car.handbrake_locked = s["handbrake_locked"].as_bool().unwrap();
    car.drivetrain.restore(&s["drivetrain"]);
    let mut toe = [0.0; 4];
    for (i, n) in WHEEL_NAMES.iter().enumerate() {
        toe[i] = d["wheel_toe"][n].as_f64().unwrap_or(0.0);
    }
    car.damage.restore(&DamageSnapshot {
        max_hp: d["max_hp"].as_f64().unwrap(),
        hp: d["hp"].as_f64().unwrap(),
        wheel_toe: toe,
        damper_wear,
        thermal: d["thermal"].as_bool().unwrap(),
        invulnerable: d["invulnerable"].as_bool().unwrap(),
        cooling_broken: d["cooling_broken"].as_bool().unwrap(),
        engine_temp: d["engine_temp"].as_f64().unwrap(),
        gave_up: d["_gave_up"].as_bool().unwrap(),
        rng_state: d["rng_state"].as_i64().unwrap() as u64,
        wear_rng_state: d["wear_rng_state"].as_i64().unwrap() as u64,
    });
}
