//! A skidpad: a synthetic car held in a corner at rising speed, to read its balance below the limit.

use gdcompat::Vec3;
use physics::car::{Car, CarInput};
use physics::testing::{baseline_car, synthetic_setup, CarConfig};
use physics::world::GameWorld;
use physics::Shape;
use serde_json::json;

const STEER_ANGLE_RAD: f64 = 0.06;
const SETTLE_TICKS: usize = 150;
const CORNER_TICKS: usize = 300;
const SAMPLE_TICKS: usize = 60;

struct Balance {
    lateral_g: f64,
    front_minus_rear_slip_rad: f64,
}

fn corner(cfg: &CarConfig, exponent: f64, speed_ms: f32) -> Balance {
    let mut setup = synthetic_setup(cfg, &physics::testing::template());
    setup["config"]["tire_stiffness_load_exponent"] = json!(exponent);
    let cg_z = cfg.wheelbase * (0.5 - cfg.weight_front as f32);
    setup["body"]["center_of_mass"] = json!([0.0, -0.2, cg_z]);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([2000.0, 1.0, 2000.0]), [0.0, -1.0, 0.0], 1, 1);
    let mut car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    for _ in 0..SETTLE_TICKS {
        car.tick(&mut gw, &CarInput::default(), None, None, None);
    }
    car.direct_steering = true;
    let limit = setup["config"]["steer_limit"].as_f64().unwrap();
    let mut input = [0.0f32; 11];
    input[2] = (STEER_ANGLE_RAD / limit) as f32;

    let s = gw.world.body_state(car.id);
    gw.world.set_body_state(car.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], [0.0, 0.0, -speed_ms], [0.0; 3]);
    car.vehicle.sync(&mut gw);
    let (mut g, mut diff) = (0.0, 0.0);
    for tick in 0..CORNER_TICKS {
        let speed = car.vehicle.linear_velocity.length();
        input[0] = ((speed_ms - speed) * 0.5).clamp(0.0, 1.0);
        car.tick(&mut gw, &CarInput(input), None, None, None);
        if tick >= CORNER_TICKS - SAMPLE_TICKS {
            let d = &car.drivetrain;
            let axle = |rear: bool| {
                let slips: Vec<f64> = d.live_contacts().iter().filter(|&&i| d.specs[i].use_as_traction == rear).map(|&i| d.contacts[i].slip_angle.abs()).collect();
                slips.iter().sum::<f64>() / slips.len().max(1) as f64
            };
            let v: Vec3 = car.vehicle.linear_velocity;
            g += (v.length() * car.vehicle.angular_velocity.y.abs()) as f64 / 9.81;
            diff += axle(false) - axle(true);
        }
    }
    Balance { lateral_g: g / SAMPLE_TICKS as f64, front_minus_rear_slip_rad: diff / SAMPLE_TICKS as f64 }
}

fn nose_heavy() -> CarConfig {
    CarConfig { weight_front: 0.62, ..baseline_car() }
}

#[test]
fn load_sensitive_stiffness_gives_a_nose_heavy_car_more_understeer_on_the_skidpad() {
    let flat = corner(&nose_heavy(), 0.0, 14.0);
    let loaded = corner(&nose_heavy(), 0.3, 14.0);
    assert!(flat.lateral_g > 0.1, "precondition: the car is cornering ({} g)", flat.lateral_g);
    assert!(
        loaded.front_minus_rear_slip_rad > flat.front_minus_rear_slip_rad,
        "front minus rear slip {} rad with the exponent, {} rad without",
        loaded.front_minus_rear_slip_rad,
        flat.front_minus_rear_slip_rad
    );
}

#[test]
#[ignore]
fn print_the_skidpad_table_for_tuning() {
    for weight_front in [0.45, 0.50, 0.62] {
        let cfg = CarConfig { weight_front, ..baseline_car() };
        for exponent in [0.0, 0.1, 0.2, 0.3] {
            for speed_ms in [8.0, 12.0, 16.0, 20.0, 24.0] {
                let b = corner(&cfg, exponent, speed_ms);
                println!("front {weight_front:.2} exp {exponent:.1} {speed_ms:>4} m/s: {:.2} g, front-rear {:+.2} deg", b.lateral_g, b.front_minus_rear_slip_rad.to_degrees());
            }
        }
    }
}
