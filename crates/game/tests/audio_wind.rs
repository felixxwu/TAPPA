//! Wind, and what the driving sounds are told about the car each frame.

use config::Config;
use game::audio::driving::{heard, layers, DrivingIn, WheelIn, WIND};
use game::audio::Audio;
use game::Game;
use gdcompat::{Transform3D, Vec3};
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use synth::layer::{LayerFrame, Peak};
use synth::mix::LAYERS_PER_CAR;

const SILENT: [LayerFrame; LAYERS_PER_CAR] = [LayerFrame { amp: 0.0, hz: 0.0, q: 0.0, grain_hz: 0.0, grain_attack_ms: 0.0, grain_release_ms: 0.0, pan: 0.0, peaks: [Peak { hz: 0.0, db: 0.0, q: 0.0 }; 2] }; LAYERS_PER_CAR];

fn config() -> Config {
    let mut cfg = Config::defaults();
    cfg.set_num("sfx_layer_floor_db", -200.0).unwrap();
    cfg
}

fn wind(input: DrivingIn) -> LayerFrame {
    layers(&input, &config())[WIND]
}

fn at_share_of_full(share: f64) -> LayerFrame {
    wind(DrivingIn { speed_ms: share * Config::defaults().f64("sfx_wind_full_ms"), ..Default::default() })
}

fn game() -> Game {
    let setup = synthetic_setup(&baseline_car(), &physics::testing::template());
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    g.fitted.set_num("sfx_layer_floor_db", -200.0).unwrap();
    g.audio = Audio::new(&g.config, 0, false, false);
    g
}

fn moving_game() -> Game {
    let mut g = game();
    g.car.vehicle.linear_velocity = Vec3::new(0.0, 0.0, 40.0);
    g
}

fn heard_from(g: &mut Game, camera: Option<[f32; 3]>) -> [LayerFrame; LAYERS_PER_CAR] {
    g.update_engine_audio(camera);
    g.audio.take_layers().unwrap()
}

#[test]
fn wind_is_silent_parked_and_grows_louder_and_higher_with_speed() {
    assert_eq!(at_share_of_full(0.0), LayerFrame::default());
    let (slow, fast) = (at_share_of_full(0.5), at_share_of_full(1.0));
    assert!(slow.amp > 0.0 && fast.amp > slow.amp && fast.hz > slow.hz, "{slow:?} {fast:?}");
}

#[test]
fn wind_stops_growing_louder_far_past_its_full_speed() {
    assert_eq!(at_share_of_full(10.0).amp, at_share_of_full(20.0).amp);
}

#[test]
fn a_layer_fades_with_distance_and_is_gone_at_the_farthest() {
    let cfg = Config::defaults();
    let hum = LayerFrame { amp: 0.5, hz: 300.0, q: 1.0, ..Default::default() };
    assert_eq!(heard(hum, 0.0, &cfg), hum);
    assert!((heard(hum, -20.0, &cfg).amp - 0.05).abs() < 1e-6);
    let loud = LayerFrame { amp: 1.0e6, ..hum };
    assert_eq!(heard(loud, cfg.f64("engine_audio_max_attenuation_db"), &cfg), LayerFrame::default());
}

#[test]
fn a_layer_too_quiet_to_hear_is_switched_off() {
    let mut cfg = Config::defaults();
    cfg.set_num("sfx_layer_floor_db", -40.0).unwrap();
    let hum = |amp: f32| LayerFrame { amp, hz: 300.0, q: 1.0, ..Default::default() };
    assert_eq!(heard(hum(0.009), 0.0, &cfg), LayerFrame::default());
    assert_eq!(heard(hum(0.011), 0.0, &cfg), hum(0.011));
}

#[test]
fn a_broken_number_from_the_physics_is_silence() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(wind(DrivingIn { speed_ms: bad, ..Default::default() }), LayerFrame::default(), "speed {bad}");
        assert_eq!(wind(DrivingIn { speed_ms: 40.0, volume_db: bad, ..Default::default() }), LayerFrame::default(), "volume {bad}");
    }
    let mut g = game();
    g.car.vehicle.linear_velocity.x = f32::NAN;
    assert_eq!(heard_from(&mut g, None), SILENT);
}

#[test]
fn switching_sound_effects_off_silences_the_driving_sounds() {
    let mut cfg = Config::defaults();
    cfg.set("sfx_enabled", config::Value::Bool(false)).unwrap();
    assert_eq!(layers(&DrivingIn { speed_ms: 40.0, ..Default::default() }, &cfg), SILENT);
}

#[test]
fn a_moving_car_has_wind_even_with_a_dead_engine() {
    let mut g = moving_game();
    let alive = heard_from(&mut g, None)[WIND];
    g.car.drivetrain.engine.killed = true;
    assert!(alive.amp > 0.0);
    assert_eq!(heard_from(&mut g, None)[WIND], alive);
    g.update_engine_audio(None);
    assert!(g.audio.take_engine_frame().unwrap().silent);
}

#[test]
fn wind_fades_as_the_camera_leaves_the_car() {
    let mut g = moving_game();
    let near = heard_from(&mut g, Some([0.0, 2.0, 0.0]))[WIND];
    let away = heard_from(&mut g, Some([40.0, 2.0, 0.0]))[WIND];
    assert!(away.amp > 0.0 && away.amp < near.amp);
    assert_eq!(heard_from(&mut g, Some([1.0e6, 0.0, 0.0])), SILENT);
}

#[test]
fn putting_the_car_back_on_the_road_silences_it_at_once() {
    let mut g = moving_game();
    g.car.reset_to(&mut g.world, Transform3D::IDENTITY);
    assert_eq!(heard_from(&mut g, None), SILENT);
}

#[test]
fn layers_are_handed_over_once_and_never_by_a_headless_game() {
    let mut g = moving_game();
    heard_from(&mut g, None);
    assert!(g.audio.take_layers().is_none());
    g.audio = Audio::new(&g.config, 0, true, false);
    g.update_engine_audio(None);
    assert!(g.audio.take_layers().is_none());
}

#[test]
fn a_parked_car_stands_on_two_wheels_a_side_each_carrying_about_a_quarter() {
    let mut g = game();
    for _ in 0..240 {
        g.tick(&Default::default());
    }
    g.fitted.set_num("mass", g.car.vehicle.mass as f64).unwrap();
    let input = g.driving_in(-3.0);
    assert_eq!((input.volume_db, input.wheels.iter().filter(|w| w.right).count()), (-3.0, 2));
    assert!(input.wheels.iter().all(|w| w.live && (0.5..1.5).contains(&w.load) && w.slip_ms() < 0.5), "{input:?}");
    for (wheel, spec) in input.wheels.iter().zip(&g.car.drivetrain.specs) {
        assert_eq!(wheel.right, spec.hardpoint.x > 0.0);
    }
}

#[test]
fn the_cars_speed_counts_every_direction_it_moves_in() {
    let mut g = game();
    g.car.vehicle.linear_velocity = Vec3::new(2.0, 3.0, -6.0);
    assert_eq!(g.driving_in(0.0).speed_ms, 7.0);
}

#[test]
fn each_wheel_reports_its_own_contact_and_tread_speed() {
    let mut g = game();
    g.fitted.set_num("mass", 1000.0).unwrap();
    g.fitted.set_num("wheel_radius", 0.5).unwrap();
    for i in 0..4 {
        let n = i as f64;
        g.car.drivetrain.wheel_w[i] = 40.0 + 2.0 * n;
        let c = &mut g.car.drivetrain.contacts[i];
        c.live = true;
        (c.v_long, c.s_lat, c.n_force) = (17.0 + n, 4.0, 2450.0 * (n + 1.0));
        (c.slip_use, c.slide_ratio) = (1.5 + n, 0.25);
        (c.road_weight, c.tarmac_weight) = (0.9 - 0.1 * n, 0.1 * n);
    }
    for (i, wheel) in g.driving_in(0.0).wheels.into_iter().enumerate() {
        let n = i as f64;
        let right = g.car.drivetrain.specs[i].hardpoint.x > 0.0;
        let expected = WheelIn { live: true, right, ground_ms: 17.0 + n, tread_ms: 20.0 + n, side_ms: 4.0, slip_use: 1.5 + n, load: wheel.load, road: 0.9 - 0.1 * n, tarmac: 0.1 * n, ice: 0.0 };
        assert_eq!(wheel, expected, "wheel {i}");
        assert!((wheel.load - (n + 1.0)).abs() < 1e-9, "wheel {i} carries {}", wheel.load);
        assert_eq!(wheel.slip_ms(), 5.0, "3 m/s of spin and 4 m/s sideways");
    }
}

#[test]
fn a_wheel_in_the_air_reports_its_spin_and_nothing_it_last_felt_on_the_ground() {
    let mut g = game();
    g.fitted.set_num("wheel_radius", 0.5).unwrap();
    g.car.drivetrain.wheel_w.fill(40.0);
    for contact in &mut g.car.drivetrain.contacts {
        contact.live = false;
        (contact.v_long, contact.s_lat, contact.slip_use, contact.n_force) = (20.0, 5.0, 3.0, 4000.0);
        (contact.road_weight, contact.tarmac_weight) = (0.7, 0.3);
    }
    for w in g.driving_in(0.0).wheels {
        assert_eq!(w, WheelIn { right: w.right, tread_ms: 20.0, ..Default::default() });
    }
}

#[test]
fn deep_snow_makes_all_ground_snowy() {
    let mut g = game();
    g.car.drivetrain.cfg.deep_snow_depth_m = 0.0;
    assert!(!g.driving_in(0.0).snowy);
    g.car.drivetrain.cfg.deep_snow_depth_m = 0.1;
    assert!(g.driving_in(0.0).snowy);
}
