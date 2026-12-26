//! Race messages and car warnings: each is heard once, when it happens.

use config::Value;
use game::audio::alerts::Once;
use game::audio::{sounds, Audio};
use game::world_systems::run::game::Screen;
use game::world_systems::run::{stage::Stage, Params, Phase, Run};
use game::{Game, TickInput};
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use synth::mix::Command;

const IDS: [&str; 8] = ["wrong_way", "penalty", "reset", "finish", "won", "lost", "low_hp", "overheat"];

fn steps(once: &mut Once, on: bool, ticks: usize) -> usize {
    (0..ticks).filter(|_| once.step(on, 0.1, 0.45)).count()
}

fn heard(g: &mut Game) -> Vec<&'static str> {
    let id = |c| match c {
        Command::Shot(s) => IDS.into_iter().find(|id| sounds::shot(id).is_some_and(|row| row.parts == s.parts)),
        _ => None,
    };
    g.audio.take_commands().into_iter().filter_map(id).collect()
}

fn tick(g: &mut Game, ticks: usize) -> Vec<&'static str> {
    (0..ticks)
        .flat_map(|_| {
            g.tick(&TickInput::default());
            heard(g)
        })
        .collect()
}

fn listening() -> Option<Game> {
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    g.audio = Audio::new(&g.config, 0, false, false);
    for (key, value) in [("hud_low_hp_warn_frac", 0.5), ("sfx_alert_rearm_s", 0.5)] {
        g.config.set(key, Value::Float(value)).unwrap();
    }
    Some(g)
}

fn settled() -> Option<Game> {
    let mut g = listening()?;
    tick(&mut g, 5);
    Some(g)
}

fn straight() -> Stage {
    let line: Vec<[f32; 2]> = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
    Stage { ids: (0..11).collect(), length_m: 100.0, line, exits: vec![] }
}

fn run(g: &Game) -> Run {
    let mut params = Params::from_config(&g.config);
    (params.window, params.cut_mult, params.cut_grace_s, params.retries) = (10, 1.0, 0.0, 1);
    let mut run = Run::new(&g.catalogue_ids()[0], "o", 1.0, 3, params);
    run.begin_stage(straight(), (0..12).map(|i| i as f64 * 10.0).collect());
    run.ghost_line = straight().line;
    run
}

fn go(g: &mut Game) {
    g.systems.run_mut().unwrap().countdown_s = 0.0;
    tick(g, 5);
}

fn racing() -> Option<Game> {
    let mut g = settled()?;
    g.systems.start_run(run(&g));
    g.systems.run_screen = Screen::Stage;
    go(&mut g);
    assert_eq!(g.systems.run().unwrap().phase, Phase::Driving);
    Some(g)
}

fn drive_to(g: &mut Game, x: f32, z: f32, ticks: usize) -> Vec<&'static str> {
    g.world.world.set_body_state(g.car.id, [x, 0.8, z], [0.0, 0.0, 0.0, 1.0], [0.0; 3], [0.0; 3]);
    g.car.vehicle.sync(&mut g.world);
    tick(g, ticks)
}

fn finish(g: &mut Game) -> Vec<&'static str> {
    g.dev_finish_stage();
    tick(g, 10)
}

fn health(g: &mut Game, share: f64) {
    g.car.damage.hp = g.car.damage.max_hp * share;
}

fn hot(g: &mut Game, over: bool, ticks: usize) -> Vec<&'static str> {
    (0..ticks)
        .flat_map(|_| {
            g.car.damage.thermal = true;
            g.car.damage.engine_temp = if over { g.car.dcfg.overheat_temp_threshold_c + 20.0 } else { 0.0 };
            tick(g, 1)
        })
        .collect()
}

fn count(heard: &[&str], id: &str) -> usize {
    heard.iter().filter(|h| **h == id).count()
}

#[test]
fn a_condition_sounds_once_each_time_it_starts() {
    let mut once = Once::default();
    assert_eq!(steps(&mut once, false, 1), 0);
    assert_eq!(steps(&mut once, true, 20), 1);
    assert_eq!(steps(&mut once, false, 10), 0);
    assert_eq!(steps(&mut once, true, 20), 1);
}

#[test]
fn a_flickering_condition_is_one_sound() {
    let mut once = Once::default();
    steps(&mut once, false, 1);
    let heard: usize = (0..10).map(|_| steps(&mut once, true, 2) + steps(&mut once, false, 3)).sum();
    assert_eq!(heard, 1);
}

#[test]
fn a_condition_already_true_when_first_seen_is_silent_until_it_has_cleared() {
    let mut once = Once::default();
    assert_eq!(steps(&mut once, true, 20), 0);
    assert_eq!(steps(&mut once, false, 2), 0);
    assert_eq!(steps(&mut once, true, 20), 0);
    assert_eq!(steps(&mut once, false, 10), 0);
    assert_eq!(steps(&mut once, true, 20), 1);
}

#[test]
fn health_falling_low_warns_once_until_it_has_recovered() {
    let Some(mut g) = settled() else { return };
    health(&mut g, 0.3);
    assert_eq!(tick(&mut g, 60), ["low_hp"]);
    health(&mut g, 0.9);
    tick(&mut g, 2);
    health(&mut g, 0.3);
    assert!(tick(&mut g, 10).is_empty());
    health(&mut g, 0.9);
    tick(&mut g, 60);
    health(&mut g, 0.3);
    assert_eq!(tick(&mut g, 10), ["low_hp"]);
}

#[test]
fn a_car_placed_with_low_health_does_not_warn() {
    let Some(mut g) = listening() else { return };
    health(&mut g, 0.3);
    assert!(tick(&mut g, 60).is_empty());
    health(&mut g, 0.9);
    tick(&mut g, 60);
    g.place_car_facing([20.0, 20.0], [1.0, 0.0]);
    health(&mut g, 0.3);
    assert!(tick(&mut g, 60).is_empty());
}

#[test]
fn starting_to_overheat_warns_once() {
    let Some(mut g) = settled() else { return };
    assert!(hot(&mut g, false, 5).is_empty());
    assert_eq!(hot(&mut g, true, 30), ["overheat"]);
    assert!(hot(&mut g, false, 2).is_empty());
    assert!(hot(&mut g, true, 10).is_empty());
    assert!(hot(&mut g, false, 60).is_empty());
    assert_eq!(hot(&mut g, true, 10), ["overheat"]);
}

#[test]
fn a_wrecked_finished_or_watching_car_and_one_under_a_menu_do_not_warn() {
    let stops: [fn(&mut Game); 4] = [
        |g| g.systems.attempt.wreck_s = Some(0.0),
        |g| {
            let mut run = run(g);
            run.phase = Phase::Cleared;
            g.systems.start_run(run);
        },
        |g| {
            let run = run(g);
            g.systems.start_run(run);
            g.systems.watch("x");
        },
        |g| g.menu_up = true,
    ];
    for (i, stop) in stops.into_iter().enumerate() {
        let Some(mut g) = settled() else { return };
        stop(&mut g);
        health(&mut g, 0.3);
        assert_eq!(hot(&mut g, true, 20), [""; 0], "case {i}");
    }
}

#[test]
fn going_the_wrong_way_sounds_once_until_the_route_is_found_again() {
    let Some(mut g) = racing() else { return };
    drive_to(&mut g, 30.0, 0.0, 5);
    assert_eq!(drive_to(&mut g, 30.0, 60.0, 30), ["wrong_way"]);
    assert!(g.wrong_way().is_some());
    drive_to(&mut g, 30.0, 0.0, 1);
    assert_eq!(count(&drive_to(&mut g, 30.0, 60.0, 5), "wrong_way"), 0);
    drive_to(&mut g, 30.0, 0.0, 60);
    assert_eq!(count(&drive_to(&mut g, 30.0, 60.0, 5), "wrong_way"), 1);
}

#[test]
fn a_cut_penalty_sounds_once_as_it_is_charged() {
    let Some(mut g) = racing() else { return };
    drive_to(&mut g, 10.0, 0.0, 5);
    assert_eq!(count(&drive_to(&mut g, 10.0, 60.0, 5), "penalty"), 0);
    assert_eq!(count(&drive_to(&mut g, 80.0, 0.0, 30), "penalty"), 1);
    assert!(g.systems.run().unwrap().penalty_s > 0.0);
}

#[test]
fn a_reset_in_a_stage_sounds_unless_the_car_is_wrecked_or_under_a_menu() {
    let Some(mut g) = racing() else { return };
    g.reset_to_road();
    assert_eq!(heard(&mut g), ["reset"]);
    g.menu_up = true;
    g.reset_to_road();
    assert!(heard(&mut g).is_empty());
    (g.menu_up, g.systems.attempt.wreck_s) = (false, Some(0.0));
    g.reset_to_road();
    assert!(heard(&mut g).is_empty());
}

#[test]
fn a_finish_sounds_once_and_again_after_a_retry() {
    let Some(mut g) = racing() else { return };
    g.systems.run_mut().unwrap().penalty_s = 10_000.0;
    assert_eq!(finish(&mut g), ["lost"]);
    assert_eq!(g.systems.run_screen, Screen::Failed);
    g.run_key("retry");
    go(&mut g);
    assert_eq!(finish(&mut g), ["finish"]);
    assert_eq!(g.systems.run_screen, Screen::Finish);
    for _ in 0..3 {
        g.run_key("continue");
        assert_eq!(count(&tick(&mut g, 5), "finish"), 0);
    }
}

#[test]
fn a_wreck_adds_no_race_message_or_warning() {
    let Some(mut g) = racing() else { return };
    health(&mut g, 0.0);
    g.systems.attempt.wreck_s = Some(g.config.f64("wreck_page_delay_s"));
    assert_eq!(tick(&mut g, 30), [""; 0]);
    assert!(matches!(g.systems.run().unwrap().phase, Phase::Over(_)));
}

#[test]
fn winning_the_last_stage_sounds_once_from_the_host_alone() {
    for seat in [false, true] {
        let Some(mut g) = settled() else { return };
        g.audio.seat = seat;
        let mut last = run(&g);
        last.k = last.params.stages - 1;
        last.phase = Phase::Cleared;
        g.systems.start_run(last);
        g.systems.run_screen = Screen::Cleared;
        g.run_key("continue");
        assert_eq!(g.systems.run_screen, Screen::Victory);
        assert_eq!(heard(&mut g), if seat { vec![] } else { vec!["won"] });
    }
}
