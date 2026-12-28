//! Every catalogue car driven twice, on its handling curves and on its suspension mounting points, to show both handle alike.

use engine_sim::geometry::wheel_frame;
use physics::car::{Car, CarInput};
use physics::world::GameWorld;
use physics::Shape;
use serde_json::{json, Value};

const THROTTLE: usize = 0;
const BRAKE: usize = 1;
const LEFT: usize = 2;
const RIGHT: usize = 3;
const HANDBRAKE: usize = 4;
const TICKS: usize = 240;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ground {
    Flat,
    Ripples,
    Ramp,
}

struct Drive {
    name: &'static str,
    ground: Ground,
    speed: f32,
    pedals: fn(usize) -> [f32; 11],
}

fn held(keys: &[(usize, f32)]) -> [f32; 11] {
    let mut a = [0.0; 11];
    keys.iter().for_each(|&(k, v)| a[k] = v);
    a
}

fn drives() -> Vec<Drive> {
    let d = |name, ground, speed, pedals| Drive { name, ground, speed, pedals };
    vec![
        d("gentle corner", Ground::Flat, 20.0, |_| held(&[(THROTTLE, 0.3), (LEFT, 0.1)])),
        d("hard corner", Ground::Flat, 25.0, |_| held(&[(THROTTLE, 0.4), (LEFT, 0.6)])),
        d("slalom", Ground::Flat, 25.0, |t| held(&[(THROTTLE, 0.3), (if t / 40 % 2 == 0 { LEFT } else { RIGHT }, 0.4)])),
        d("brake into a corner", Ground::Flat, 30.0, |t| held(&[(BRAKE, if t < 90 { 0.7 } else { 0.0 }), (RIGHT, if t < 45 { 0.0 } else { 0.35 })])),
        d("handbrake turn", Ground::Flat, 20.0, |t| held(&[(LEFT, 0.7), (HANDBRAKE, if (20..50).contains(&t) { 1.0 } else { 0.0 })])),
        d("ripples under one side", Ground::Ripples, 20.0, |_| held(&[(THROTTLE, 0.3), (LEFT, 0.1)])),
        d("jump and land", Ground::Ramp, 22.0, |t| held(&[(THROTTLE, 0.4), (RIGHT, if t < 100 { 0.0 } else { 0.25 })])),
    ]
}

#[derive(Clone, Copy, Debug, Default)]
struct Feel {
    lateral_g: f64,
    yaw_deg: f64,
    balance_deg: f64,
    end_speed: f64,
    rack_torque: f64,
}

impl Feel {
    fn numbers(&self) -> [f64; 5] {
        [self.lateral_g, self.yaw_deg, self.balance_deg, self.end_speed, self.rack_torque]
    }
}

const NAMES: [&str; 5] = ["lateral g", "degrees turned", "front minus rear slip", "end speed", "steering torque"];

fn world(ground: Ground) -> GameWorld {
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([1000.0, 1.0, 1000.0]), [0.0, -1.0, 0.0], 1, 1);
    match ground {
        Ground::Flat => {}
        Ground::Ripples => (0..25).for_each(|i| {
            gw.add_static(&Shape::boxed_r([10.0, 0.035, 0.6], 0.0), [-10.0, 0.035, -8.0 - 3.0 * i as f32], 1, 1);
        }),
        Ground::Ramp => {
            let points = [[-20.0, 0.0, -12.0], [20.0, 0.0, -12.0], [-20.0, 0.0, -20.5], [20.0, 0.0, -20.5], [-20.0, 0.9, -20.0], [20.0, 0.9, -20.0]];
            gw.add_static(&Shape::convex_hull(&points, 0.0), [0.0; 3], 1, 1);
        }
    }
    gw
}

fn feel(setup: &Value, drive: &Drive) -> Feel {
    let runs: Vec<Feel> = (-4..=4).map(|i| once(setup, &Drive { speed: drive.speed * (1.0 + i as f32 * 0.005), ..*drive })).collect();
    let usual = |f: fn(&Feel) -> f64| {
        let mut all: Vec<f64> = runs.iter().map(f).collect();
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    };
    Feel { lateral_g: usual(|f| f.lateral_g), yaw_deg: usual(|f| f.yaw_deg), balance_deg: usual(|f| f.balance_deg), end_speed: usual(|f| f.end_speed), rack_torque: usual(|f| f.rack_torque) }
}

fn once(setup: &Value, drive: &Drive) -> Feel {
    let mut gw = world(drive.ground);
    let mut car = Car::spawn(&mut gw, setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    car.direct_steering = true;
    for _ in 0..120 {
        car.tick(&mut gw, &CarInput::default(), None, None, None);
    }
    let s = gw.world.body_state(car.id);
    gw.world.set_body_state(car.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], [0.0, 0.0, -drive.speed], [0.0; 3]);
    car.vehicle.sync(&mut gw);
    let mut out = Feel::default();
    for t in 0..TICKS {
        car.tick(&mut gw, &CarInput((drive.pedals)(t)), None, None, None);
        let (v, d) = (&car.vehicle, &car.drivetrain);
        let axle = |rear: bool| {
            let slips: Vec<f64> = d.live_contacts().iter().filter(|&&i| d.specs[i].use_as_traction == rear).map(|&i| d.contacts[i].slip_angle.abs()).collect();
            slips.iter().sum::<f64>() / slips.len().max(1) as f64
        };
        let spin = v.angular_velocity.y as f64;
        out.lateral_g += v.linear_velocity.length() as f64 * spin.abs() / 9.81 / TICKS as f64;
        out.yaw_deg += spin.to_degrees() / 60.0;
        out.balance_deg += (axle(false) - axle(true)).to_degrees() / TICKS as f64;
        out.rack_torque += car.rack.torque.abs() / TICKS as f64;
    }
    out.end_speed = car.vehicle.linear_velocity.length() as f64;
    out
}

fn on_curves(setup: &Value) -> Value {
    let mut s = setup.clone();
    for w in s["wheels"].as_array_mut().unwrap() {
        w["props"]["mounts"] = Value::Null;
    }
    s
}

fn catalogue() -> Vec<(String, Value)> {
    let (mut authored, cat) = (config::Config::defaults(), config::Catalogue::authored());
    for spin_assist in ["spin_assist_accel", "spin_assist_accel_wheel"] {
        authored.set(spin_assist, config::Value::Float(0.0)).unwrap();
    }
    let id = |i: usize| cat.cars[i].get("id").and_then(config::Value::as_str).unwrap().to_string();
    (0..cat.cars.len()).map(|i| (id(i), cat.apply_car(&mut authored.clone(), &authored, i as _).to_json())).collect()
}

fn with_grip(setup: &Value, k: f64) -> Value {
    let mut s = setup.clone();
    s["config"]["global_grip_mult"] = json!(s["config"]["global_grip_mult"].as_f64().unwrap() * k);
    s
}

fn drift(old: &Feel, new: &Feel) -> [f64; 5] {
    let (a, b) = (old.numbers(), new.numbers());
    std::array::from_fn(|i| (a[i] - b[i]).abs())
}

fn allowed(plain: &Value, drive: &Drive, old: &Feel) -> [f64; 5] {
    let floor = [old.lateral_g * 0.02, 3.0, 0.12 + old.balance_deg.abs() * 0.04, 0.15 + old.end_speed * 0.01, old.rack_torque * 0.1];
    if drive.ground == Ground::Flat {
        return floor;
    }
    let swings = [0.98, 0.99, 1.01, 1.02].map(|k| drift(old, &feel(&with_grip(plain, k), drive)));
    std::array::from_fn(|i| floor[i] + swings.iter().map(|s| s[i]).fold(0.0, f64::max))
}

fn changes(id: &str, setup: &Value) -> Vec<String> {
    let plain = on_curves(setup);
    let mut out = Vec::new();
    for d in drives() {
        let (old, new) = (feel(&plain, &d), feel(setup, &d));
        let (moved, limit) = (drift(&old, &new), allowed(&plain, &d, &old));
        for i in (0..5).filter(|&i| moved[i] > limit[i]) {
            out.push(format!("{id}, {}: {} moved {:.3} from {:.3}, allowed {:.3}", d.name, NAMES[i], moved[i], old.numbers()[i], limit[i]));
        }
    }
    out
}

fn mounted_axles(setup: &Value) -> usize {
    setup["wheels"].as_array().unwrap().iter().filter(|w| !w["props"]["mounts"].is_null()).count() / 2
}

#[test]
fn every_car_handles_on_its_mounting_points_as_it_does_on_its_curves() {
    let cars = catalogue();
    let found: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = cars.iter().map(|(id, setup)| scope.spawn(move || changes(id, setup))).collect();
        runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
    });
    assert!(cars.iter().any(|(_, s)| mounted_axles(s) == 2), "no car has mounting points on both axles, so nothing was compared");
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn moving_a_mounting_point_a_few_centimetres_is_noticed() {
    let (id, setup) = catalogue().into_iter().find(|(_, s)| s["wheels"][0]["props"]["mounts"]["upper"].is_array()).expect("a car with front wishbones");
    for (part, down) in [("upper", 0.04), ("link", 0.02)] {
        let mut s = setup.clone();
        for w in s["wheels"].as_array_mut().unwrap().iter_mut().take(2) {
            let at = &mut w["props"]["mounts"][part];
            let points: Vec<&mut Value> = if part == "link" { vec![at] } else { at.as_array_mut().unwrap().iter_mut().collect() };
            points.into_iter().for_each(|p| p[1] = json!(p[1].as_f64().unwrap() - down));
        }
        assert!(!changes(&id, &s).is_empty(), "{id}: the {part} mounts dropped {down} m and no drive showed it");
    }
}

#[test]
fn every_wheel_points_where_its_curves_said_through_its_travel() {
    let mut found = Vec::new();
    for (id, setup) in catalogue() {
        let mut gw = world(Ground::Flat);
        let (old, new) = (Car::spawn(&mut gw, &on_curves(&setup), [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1), Car::spawn(&mut gw, &setup, [20.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1));
        let hidden = setup["config"]["hidden_bump_travel"].as_f64().unwrap();
        for (a, b) in old.vehicle.params.iter().zip(&new.vehicle.params) {
            let Some(table) = b.geometry.solved else {
                assert_eq!(a.geometry, b.geometry);
                continue;
            };
            let (droop, stop) = (-b.ride_compression as f64, (b.rest_length - b.ride_compression) as f64 - hidden);
            let [low, high] = table.reach();
            assert!(low <= droop && high >= stop - 1e-6, "{id} {}: the arms bind at {low:.2}..{high:.2} m, the wheel travels {droop:.2}..{stop:.2} m", b.name);
            for i in 0..=40 {
                let x = droop + (stop - droop) * i as f64 / 40.0;
                for rack in [-0.5, -0.2, 0.0, 0.2, 0.5].into_iter().filter(|r| b.steers || *r == 0.0) {
                    let f = |p: &physics::vehicle::WheelParams| wheel_frame(&p.geometry, p.side, x, rack, p.radius as f64, p.steers);
                    let (was, is) = (f(a), f(b));
                    let near = x.abs() <= 0.06;
                    let off = [(is.yaw - was.yaw).to_degrees().abs(), (is.camber - was.camber).to_degrees().abs()];
                    let limit = if near { [0.1, 0.7] } else { [1.4, 5.6] };
                    if off[0] > limit[0] || off[1] > limit[1] {
                        found.push(format!("{id} {} at {x:+.3} m, rack {rack}: heading off {:.2} deg, lean off {:.2} deg", b.name, off[0], off[1]));
                    }
                }
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn every_mounting_point_is_somewhere_a_car_could_have_one() {
    for (id, setup) in catalogue() {
        for w in setup["wheels"].as_array().unwrap() {
            let (m, name) = (&w["props"]["mounts"], &w["name"]);
            let half_track = w["hardpoint"][0].as_f64().unwrap().abs();
            let radius = w["props"]["wheel_radius"].as_f64().unwrap();
            let lists = ["lower", "upper", "pivots"].iter().flat_map(|k| m[*k].as_array().into_iter().flatten());
            for p in lists.chain([&m["link"], &m["strut_top"]].into_iter().filter(|p| p.is_array())) {
                let [x, y, z] = [0, 1, 2].map(|i| p[i].as_f64().unwrap());
                assert!(x > if m["pivots"].is_array() { -0.2 } else { 0.1 } && x < half_track, "{id} {name}: {p} is not between the car's middle and the wheel");
                assert!(y > -radius * 0.75 && y < 0.8, "{id} {name}: {p} is dragging on the ground or through the bonnet");
                assert!(z.abs() < 0.9, "{id} {name}: {p} is nowhere near the axle");
            }
        }
    }
}

#[test]
fn a_solid_axle_stays_square_to_the_road_while_the_body_rolls() {
    let mut setup = physics::testing::synthetic_setup(&physics::testing::baseline_car(), &physics::testing::template());
    setup["wheels"].as_array_mut().unwrap().iter_mut().skip(2).for_each(|w| w["props"]["solid_axle"] = json!(true));
    let mut gw = world(Ground::Flat);
    let mut car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    (0..120).for_each(|_| car.tick(&mut gw, &CarInput::default(), None, None, None));
    let s = gw.world.body_state(car.id);
    gw.world.set_body_state(car.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], [6.0, 0.0, 0.0], [0.0; 3]);
    car.vehicle.sync(&mut gw);
    let mut most = 0.0f32;
    for _ in 0..20 {
        car.tick(&mut gw, &CarInput::default(), None, None, None);
        let v = &car.vehicle;
        let roll = v.transform.basis.column(0).y.asin();
        let lean = |i: usize| wheel_frame(&v.params[i].geometry, v.params[i].side, v.geometry_travel(i), 0.0, 0.3, false).camber;
        assert!(lean(0) == 0.0 && lean(1) == 0.0, "the independent front follows its own numbers");
        for i in [2, 3].into_iter().filter(|_| v.wheels.iter().all(|w| w.in_contact)) {
            assert!((lean(i) - v.params[i].side * roll).abs() < 0.01, "wheel {i} leans {} on a body rolled {roll}", lean(i));
            most = most.max(roll.abs());
        }
    }
    assert!(most > 0.02, "the body never rolled ({most})");
}
