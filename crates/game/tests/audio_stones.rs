//! Stones hitting the underside on loose ground.

use config::Config;
use game::audio::driving::{DrivingIn, WheelIn};
use game::audio::stones::Stones;
use game::audio::Audio;
use game::Game;
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use synth::mix::Command;
use synth::shot::Shot;

const FPS_60: f64 = 1.0 / 60.0;

fn config() -> Config {
    let mut cfg = Config::defaults();
    for (key, value) in [("sfx_stone_rate_hz", 5.0), ("sfx_stone_gap_s", 0.12), ("sfx_roll_full_ms", 30.0), ("sfx_side_pan", 0.6), ("sfx_skid_start_use", 0.9)] {
        cfg.set_num(key, value).unwrap();
    }
    cfg
}

fn gravel(ms: f64) -> DrivingIn {
    let wheel = |right| WheelIn { live: true, right, ground_ms: ms, tread_ms: ms, road: 1.0, load: 1.0, ..Default::default() };
    DrivingIn { speed_ms: ms, wheels: [wheel(false), wheel(true), wheel(false), wheel(true)], ..Default::default() }
}

fn each_wheel(mut input: DrivingIn, change: impl Fn(&mut WheelIn)) -> DrivingIn {
    input.wheels.iter_mut().for_each(change);
    input
}

fn thrown(input: &DrivingIn, seed: i64, dt: f64, seconds: f64) -> Vec<(f64, f64, f32)> {
    let (mut stones, cfg) = (Stones::new(seed), config());
    (1..=(seconds / dt).round() as usize).filter_map(|i| stones.step(input, dt, &cfg).map(|(gain, pan)| (i as f64 * dt, gain, pan))).collect()
}

fn count(input: &DrivingIn) -> usize {
    thrown(input, 1, FPS_60, 60.0).len()
}

#[test]
fn gravel_at_speed_ticks_now_and_then_and_never_inside_the_gap() {
    let hits = thrown(&gravel(40.0), 1, FPS_60, 60.0);
    let gaps: Vec<f64> = hits.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let (least, most) = gaps.iter().fold((f64::MAX, 0.0f64), |(a, b), &g| (a.min(g), b.max(g)));
    assert!(hits.len() > 60, "{}", hits.len());
    assert!(least >= 0.12 - 1e-9, "{least}");
    assert!(most > 2.0 * least, "a steady rattle: {least} {most}");
}

#[test]
fn small_stones_are_common_and_big_ones_rare() {
    let hits = thrown(&gravel(40.0), 1, FPS_60, 120.0);
    let share = |over: f64| hits.iter().filter(|h| h.1 > over).count() as f64 / hits.len() as f64;
    assert!(hits.iter().all(|h| (-30.0..=0.0).contains(&h.1)), "{hits:?}");
    assert!((0.02..0.2).contains(&share(-6.0)) && share(-15.0) < 0.5, "{} {}", share(-6.0), share(-15.0));
}

#[test]
fn stones_sound_on_the_side_of_their_wheel() {
    let hits = thrown(&gravel(40.0), 1, FPS_60, 60.0);
    assert!(hits.iter().all(|h| h.2.abs() > 0.0 && h.2.abs() <= 0.6), "{hits:?}");
    assert!(hits.iter().any(|h| h.2 > 0.0) && hits.iter().any(|h| h.2 < 0.0));
    let left_only = each_wheel(gravel(40.0), |w| w.live = !w.right);
    assert!(thrown(&left_only, 1, FPS_60, 30.0).iter().all(|h| h.2 < 0.0));
}

#[test]
fn faster_throws_more_and_so_do_spinning_and_sliding_wheels() {
    let slow = count(&gravel(3.0));
    assert!(slow > 0 && count(&gravel(30.0)) > 3 * slow);
    let spinning = each_wheel(gravel(3.0), |w| (w.tread_ms, w.slip_use) = (25.0, 4.0));
    assert!(count(&spinning) > 3 * slow);
    assert!(count(&each_wheel(spinning, |w| w.ground_ms = 0.0)) > 0, "spinning on the spot");
    let sliding = each_wheel(gravel(6.0), |w| (w.side_ms, w.slip_use) = (6.0, 1.5));
    assert!(count(&sliding) > count(&gravel(6.0)) * 5 / 4);
}

#[test]
fn nothing_is_thrown_without_loose_ground_under_a_moving_wheel() {
    let cases = [
        ("parked", gravel(0.0)),
        ("barely creeping", gravel(0.1)),
        ("airborne", each_wheel(gravel(30.0), |w| w.live = false)),
        ("tarmac", each_wheel(gravel(30.0), |w| w.tarmac = 1.0)),
        ("grass", each_wheel(gravel(30.0), |w| w.road = 0.0)),
        ("snow", DrivingIn { snowy: true, ..gravel(30.0) }),
        ("broken numbers", each_wheel(gravel(30.0), |w| w.road = f64::NAN)),
        ("broken speed", each_wheel(gravel(30.0), |w| (w.ground_ms, w.tread_ms) = (f64::NAN, f64::INFINITY))),
    ];
    for (name, input) in cases {
        assert_eq!(count(&input), 0, "{name}");
    }
}

#[test]
fn how_often_they_hit_does_not_depend_on_the_frame_rate() {
    let per_second = |dt: f64| thrown(&gravel(40.0), 3, dt, 1200.0).len() as f64 / 1200.0;
    let at_60 = per_second(FPS_60);
    for dt in [1.0 / 10.0, 1.0 / 20.0, 1.0 / 30.0, 1.0 / 144.0] {
        assert!((per_second(dt) / at_60 - 1.0).abs() < 0.06, "{dt}: {} against {at_60}", per_second(dt));
    }
}

#[test]
fn a_long_wait_between_calls_is_not_caught_up() {
    let (mut stones, cfg, input) = (Stones::new(1), config(), gravel(40.0));
    for _ in 0..1000 {
        assert_eq!(stones.step(&input, 5.0, &cfg), None);
        assert_eq!(stones.step(&input, 0.0, &cfg), None);
        assert_eq!(stones.step(&input, -1.0, &cfg), None);
    }
}

#[test]
fn stones_that_found_no_room_in_a_burst_are_not_thrown_after_it() {
    let (mut stones, mut cfg) = (Stones::new(1), config());
    cfg.set_num("sfx_stone_rate_hz", 30.0).unwrap();
    cfg.set_num("sfx_stone_gap_s", 0.015).unwrap();
    let burst = each_wheel(gravel(40.0), |w| (w.tread_ms, w.slip_use) = (60.0, 4.0));
    let mut hits = |input: &DrivingIn, seconds: usize| (0..seconds * 20).filter(|_| stones.step(input, 1.0 / 20.0, &cfg).is_some()).count();
    assert!(hits(&burst, 10) > 150);
    let after = hits(&gravel(1.0), 5);
    assert!(after <= 15, "{after} stones in 5 s of crawling");
}

#[test]
fn the_same_seed_throws_the_same_stones() {
    let run = |seed| thrown(&gravel(40.0), seed, FPS_60, 20.0);
    assert_eq!(run(7), run(7));
    assert_ne!(run(7), run(8));
}

fn game() -> Game {
    let setup = synthetic_setup(&baseline_car(), &physics::testing::template());
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    g.audio = Audio::new(&g.config, 0, false, false);
    g.fitted = config();
    g.car.drivetrain.cfg.deep_snow_depth_m = 0.0;
    for c in &mut g.car.drivetrain.contacts {
        (c.live, c.v_long, c.road_weight, c.tarmac_weight) = (true, 40.0, 1.0, 0.0);
    }
    g.audio.take_commands();
    g
}

fn drive(g: &mut Game, ticks: usize, advance: i64, camera: Option<[f32; 3]>) -> Vec<Shot> {
    let mut shots = Vec::new();
    for _ in 0..ticks {
        g.tick_no += advance;
        g.update_engine_audio(camera);
        shots.extend(g.audio.take_commands().into_iter().filter_map(|c| match c {
            Command::Shot(s) => Some(s),
            _ => None,
        }));
    }
    shots
}

#[test]
fn a_car_on_gravel_queues_stones_while_the_game_runs() {
    let shots = drive(&mut game(), 600, 1, None);
    assert!(shots.len() > 10, "{}", shots.len());
    assert!(shots.iter().any(|s| s.pan > 0.0) && shots.iter().any(|s| s.pan < 0.0));
    assert!(shots.iter().all(|s| s.outside));
}

#[test]
fn a_menu_or_a_paused_game_starts_no_stones() {
    let mut g = game();
    g.menu_up = true;
    assert!(drive(&mut g, 600, 1, None).is_empty(), "menu over a running world");
    g.menu_up = false;
    assert!(drive(&mut g, 600, 0, None).is_empty(), "paused");
}

#[test]
fn stones_fade_with_distance_and_are_gone_at_the_farthest() {
    let loudest = |camera| drive(&mut game(), 600, 1, camera).iter().map(|s| s.gain).fold(0.0, f32::max);
    let near = loudest(Some([0.0, 2.0, 0.0]));
    let away = loudest(Some([40.0, 2.0, 0.0]));
    assert!(away > 0.0 && away < near, "{away} {near}");
    assert_eq!(loudest(Some([1.0e6, 0.0, 0.0])), 0.0);
}

#[test]
fn a_headless_game_and_switched_off_effects_throw_nothing() {
    let mut g = game();
    g.audio = Audio::new(&g.config, 0, true, false);
    assert!(drive(&mut g, 600, 1, None).is_empty());
    let mut off = Config::defaults();
    off.set("sfx_enabled", config::Value::Bool(false)).unwrap();
    g.audio = Audio::new(&off, 0, false, false);
    g.audio.take_commands();
    assert!(drive(&mut g, 600, 1, None).is_empty());
}
