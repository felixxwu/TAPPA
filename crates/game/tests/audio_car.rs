//! What the car and the world do each tick reaches the audio queue, and the queue plays it once at the right level and side.

use config::Config;
use game::audio::noise::Noise;
use game::audio::sounds;
use game::audio::Audio;
use game::world_systems::run::game::Screen;
use game::world_systems::run::{stage::Stage, Params, Phase, Run};
use game::{Game, TickInput};
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use synth::mix::Command;
use synth::shot::Shot;

fn game() -> Game {
    let setup = synthetic_setup(&baseline_car(), &physics::testing::template());
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    g.half_width = baseline_car().body[0] * 0.5;
    g.audio = Audio::new(&g.config, 0, false, false);
    for _ in 0..120 {
        g.tick(&TickInput::default());
    }
    heard(&mut g, None);
    g
}

fn heard(g: &mut Game, camera: Option<[f32; 3]>) -> Vec<Shot> {
    g.update_engine_audio(camera);
    g.audio.take_commands().into_iter().filter_map(|c| if let Command::Shot(s) = c { Some(s) } else { None }).collect()
}

fn thud() -> Noise {
    Noise { id: "knock_person", gain_db: 0.0, pan: 0.3, at: None }
}

fn is(shot: &Shot, id: &str) -> bool {
    shot.parts == sounds::shot(id).unwrap().parts
}

#[test]
fn a_noise_plays_once_in_the_next_frame() {
    let mut g = game();
    g.audio.note(thud());
    let shots = heard(&mut g, None);
    assert_eq!(shots.len(), 1);
    assert!(is(&shots[0], "knock_person"));
    assert_eq!((shots[0].gain, shots[0].pan), (sounds::shot("knock_person").unwrap().gain, 0.3));
    assert!(heard(&mut g, None).is_empty());
}

#[test]
fn what_the_car_does_is_heard_from_outside_it_and_messages_and_menus_are_not() {
    let mut g = game();
    g.audio.note(thud());
    assert!(heard(&mut g, None)[0].outside);
    g.audio.play("knock_person", 0.0, 0.0);
    g.audio.play_message("finish");
    let shots = heard(&mut g, None);
    assert_eq!(shots.len(), 2);
    assert!(shots.iter().all(|s| !s.outside));
}

#[test]
fn a_noise_under_a_menu_is_dropped_and_not_played_when_it_closes() {
    let mut g = game();
    g.menu_up = true;
    g.audio.note(thud());
    assert!(heard(&mut g, None).is_empty());
    g.menu_up = false;
    assert!(heard(&mut g, None).is_empty());
}

#[test]
fn noises_fade_with_distance_and_are_gone_at_the_farthest() {
    let mut g = game();
    let at_the_car = Noise { at: None, ..thud() };
    let far_from_the_car = Noise { at: Some([1.0e6, 0.0, 0.0]), ..thud() };
    let mut gain = |noise, camera| {
        g.audio.note(noise);
        heard(&mut g, camera).first().map_or(0.0, |s| s.gain)
    };
    let (near, away) = (gain(at_the_car, Some([0.0, 2.0, 0.0])), gain(at_the_car, Some([40.0, 2.0, 0.0])));
    assert!(away > 0.0 && away < near, "{away} {near}");
    assert_eq!(gain(at_the_car, Some([1.0e6, 0.0, 0.0])), 0.0);
    assert_eq!(gain(far_from_the_car, None), 0.0, "far from the car, which listens when there is no camera");
    assert!(gain(far_from_the_car, Some([1.0e6, 0.0, 0.0])) > 0.0, "the camera is there");
}

#[test]
fn a_noise_from_a_place_comes_from_its_side_of_the_car() {
    let mut g = game();
    let mut pan = |x: f32| {
        g.audio.note(Noise { at: Some([x, 0.0, 0.0]), ..thud() });
        heard(&mut g, None)[0].pan
    };
    assert!(pan(10.0) > 0.0 && pan(-10.0) < 0.0);
}

#[test]
fn a_noise_with_no_level_is_never_played() {
    let mut g = game();
    for gain_db in [f64::NEG_INFINITY, f64::NAN, f64::INFINITY] {
        g.audio.note(Noise { gain_db, ..thud() });
    }
    assert!(heard(&mut g, None).is_empty());
}

#[test]
fn a_headless_game_and_switched_off_effects_queue_nothing() {
    let mut off = Config::defaults();
    off.set("sfx_enabled", config::Value::Bool(false)).unwrap();
    for (cfg, headless) in [(Config::defaults(), true), (off, false)] {
        let mut audio = Audio::new(&cfg, 0, headless, false);
        audio.note(thud());
        assert_eq!(audio.waiting(), 0);
    }
    let mut audio = Audio::new(&Config::defaults(), 0, false, false);
    audio.note(thud());
    assert_eq!(audio.waiting(), 1);
}

fn driving_into_a_wall(screen: Screen) -> Game {
    let mut g = game();
    let o = g.car.vehicle.transform.origin;
    let wall = g.world.add_static(&Shape::boxed([20.0, 3.0, 0.5]), [o.x, 2.0, o.z - 6.0], 1, 1);
    g.world.set_name(wall, "Building");
    let s = g.world.world.body_state(g.car.id);
    g.world.world.set_body_state(g.car.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], [0.0, 0.0, -20.0], [0.0; 3]);
    g.car.vehicle.sync(&mut g.world);
    (g.car.damage.hp, g.car.damage.thermal) = (1.0, true);
    g.systems.run_screen = screen;
    g
}

fn wrecks_heard(g: &mut Game) -> usize {
    (0..60)
        .map(|_| {
            g.tick(&TickInput::default());
            heard(g, None).iter().filter(|s| is(s, "wreck")).count()
        })
        .sum()
}

#[test]
fn a_wreck_is_heard_once_and_never_after_the_finish() {
    let mut g = driving_into_a_wall(Screen::Stage);
    assert_eq!(wrecks_heard(&mut g), 1);
    assert!(g.systems.wrecked());
    let mut g = driving_into_a_wall(Screen::Finish);
    assert_eq!(wrecks_heard(&mut g), 0);
    assert!(g.car.vehicle.linear_velocity.length() < 5.0, "the wall stopped the car");
}

#[test]
fn every_tick_hands_the_cars_impacts_on_whether_driven_or_replayed() {
    use physics::impact::{Impact, Struck};
    let hit = Impact { at: gdcompat::Vec3::ZERO, dv_ms: 3.0, struck: Struck::Stone };
    let mut g = game();
    g.car.impacts.push(hit);
    g.tick(&TickInput::default());
    assert!(g.car.impacts.is_empty(), "driven");

    let id = g.catalogue_ids()[0].clone();
    let mut run = Run::new(&id, "o", 1.0, 3, Params::from_config(&g.config));
    let line: Vec<[f32; 2]> = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
    run.begin_stage(Stage { ids: (0..11).collect(), length_m: 100.0, line, exits: vec![] }, (0..12).map(f64::from).collect());
    run.phase = Phase::Driving;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Stage;
    for _ in 0..30 {
        g.tick(&TickInput::default());
    }
    assert!(g.start_stage_replay());
    for tick in 0..60 {
        g.car.impacts.push(hit);
        g.tick(&TickInput::default());
        assert!(g.car.impacts.is_empty(), "replayed, tick {tick}");
    }
}
