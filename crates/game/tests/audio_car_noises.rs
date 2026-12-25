//! The car's own noises: when a landing, a bottoming out, a gear change and a handbrake pull are heard.

use config::{Config, Value};
use game::audio::car_noises::{CarNoises, CarNow};
use game::audio::noise::Noise;
use game::audio::{sounds, Audio};
use game::world_systems::run::game::Screen;
use game::{Game, TickInput};
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use synth::mix::Command;

const DT: f64 = 1.0 / 60.0;

fn cfg() -> Config {
    let mut c = Config::defaults();
    for (key, value) in [("sfx_land_air_s", 0.2), ("sfx_land_full_ms", 6.0), ("sfx_bottom_gap_s", 0.25), ("sfx_side_pan", 0.5), ("bump_stop_start", 0.5)] {
        c.set(key, Value::Float(value)).unwrap();
    }
    c
}

fn rolling() -> CarNow {
    CarNow { wheels_down: 4, fall_ms: 0.0, into_stop: [-1.0; 4], right: [false, true, false, true], gear: 1, handbrake: false }
}

fn air() -> CarNow {
    CarNow { wheels_down: 0, ..rolling() }
}

fn down(fall_ms: f64) -> CarNow {
    CarNow { fall_ms, ..rolling() }
}

fn deep(wheel: usize, share: f64) -> CarNow {
    let mut now = rolling();
    now.into_stop[wheel] = share;
    now
}

fn settled(now: CarNow) -> CarNoises {
    let mut car = CarNoises::default();
    car.settle(&now);
    car
}

fn run(car: &mut CarNoises, now: CarNow, ticks: usize) -> Vec<Noise> {
    (0..ticks).flat_map(|_| car.step(&now, DT, &cfg())).collect()
}

fn ids(noises: &[Noise]) -> Vec<&'static str> {
    noises.iter().map(|n| n.id).collect()
}

fn jump(car: &mut CarNoises, air_ticks: usize, fall_ms: f64) -> Vec<Noise> {
    let mut heard = run(car, air(), air_ticks);
    heard.extend(run(car, down(fall_ms), 5));
    heard
}

fn driving() -> CarNoises {
    let mut car = settled(rolling());
    run(&mut car, rolling(), 1);
    car
}

#[test]
fn one_landing_per_jump_and_louder_from_higher() {
    let mut car = driving();
    let low = jump(&mut car, 30, 2.0);
    let high = jump(&mut car, 30, 4.0);
    let highest = jump(&mut car, 30, 60.0);
    assert_eq!([ids(&low), ids(&high)], [["land"], ["land"]]);
    assert!(low[0].gain_db < high[0].gain_db && high[0].gain_db < 0.0, "{low:?} {high:?}");
    assert_eq!(highest[0].gain_db, 0.0);
}

#[test]
fn a_hop_shorter_than_the_limit_and_a_soft_touchdown_are_silent() {
    let mut car = driving();
    assert!(jump(&mut car, 11, 3.0).is_empty());
    assert_eq!(ids(&jump(&mut car, 12, 3.0)), ["land"]);
    assert!(jump(&mut car, 30, 0.5).is_empty());
    assert!(jump(&mut car, 30, f64::NAN).is_empty());
}

#[test]
fn wheels_touching_one_after_another_land_once() {
    let mut car = driving();
    run(&mut car, air(), 30);
    let heard: Vec<Noise> = (1..=4).flat_map(|wheels_down| run(&mut car, CarNow { wheels_down, ..down(3.0) }, 2)).collect();
    assert_eq!(ids(&heard), ["land"]);
}

#[test]
fn the_drop_after_being_placed_does_not_thud_but_the_next_jump_does() {
    let mut car = settled(air());
    let mut drop = jump(&mut car, 30, 4.0);
    drop.extend(run(&mut car, deep(0, 0.8), 3));
    assert!(drop.is_empty(), "{drop:?}");
    run(&mut car, rolling(), 30);
    assert_eq!(ids(&jump(&mut car, 30, 4.0)), ["land"]);
}

#[test]
fn one_thud_per_trip_into_the_stop() {
    let mut car = driving();
    assert_eq!(ids(&run(&mut car, deep(1, 0.4), 60)), ["bottom_out"]);
    assert!(run(&mut car, deep(1, -0.05), 30).is_empty());
    assert!(run(&mut car, deep(1, 0.4), 30).is_empty(), "not far enough back out");
    run(&mut car, deep(1, -0.2), 30);
    assert_eq!(ids(&run(&mut car, deep(1, 0.4), 1)), ["bottom_out"]);
}

#[test]
fn a_deeper_bottoming_is_louder_and_comes_from_its_side() {
    let hit = |wheel, share| run(&mut driving(), deep(wheel, share), 1)[0];
    let (shallow, full) = (hit(1, 0.2), hit(1, 1.0));
    assert!(shallow.gain_db < full.gain_db, "{shallow:?} {full:?}");
    assert_eq!(full.gain_db, 0.0);
    assert_eq!((full.pan, hit(0, 1.0).pan), (0.5, -0.5));
    let mut both = deep(0, 1.0);
    both.into_stop[1] = 1.0;
    let heard = run(&mut driving(), both, 1);
    assert_eq!((heard.len(), heard[0].pan), (1, 0.0));
}

#[test]
fn a_second_wheel_within_the_gap_is_silent() {
    let mut car = driving();
    run(&mut car, deep(0, 0.5), 2);
    let mut both = deep(0, 0.5);
    both.into_stop[1] = 0.5;
    assert!(run(&mut car, both, 60).is_empty());
}

#[test]
fn a_spring_resting_in_its_stop_is_silent() {
    let mut car = settled(deep(2, 0.3));
    assert!(run(&mut car, deep(2, 0.3), 60).is_empty());
}

#[test]
fn one_click_per_gear_change_at_most_one_inside_the_gap() {
    let mut car = driving();
    let gear = |gear| CarNow { gear, ..rolling() };
    let first = run(&mut car, gear(2), 30);
    assert_eq!((ids(&first), first[0].gain_db, first[0].pan), (vec!["gear_shift"], 0.0, 0.0));
    assert_eq!(ids(&run(&mut car, gear(-1), 2)), ["gear_shift"]);
    assert!(run(&mut car, gear(0), 2).is_empty());
    assert!(run(&mut car, gear(1), 30).is_empty());
    assert_eq!(ids(&run(&mut car, gear(2), 1)), ["gear_shift"]);
}

#[test]
fn the_handbrake_sounds_on_the_pull_and_not_while_held() {
    let mut car = driving();
    let pulled = CarNow { handbrake: true, ..rolling() };
    assert_eq!(ids(&run(&mut car, pulled, 60)), ["handbrake"]);
    assert!(run(&mut car, rolling(), 2).is_empty());
    assert_eq!(ids(&run(&mut car, pulled, 1)), ["handbrake"]);
}

#[test]
fn being_placed_in_a_new_state_is_silent() {
    let mut car = driving();
    run(&mut car, air(), 30);
    let placed = CarNow { gear: 3, handbrake: true, ..deep(0, 0.5) };
    car.settle(&placed);
    assert!(run(&mut car, placed, 30).is_empty());
}

fn game() -> Game {
    let setup = synthetic_setup(&baseline_car(), &physics::testing::template());
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    g.audio = Audio::new(&g.config, 0, false, false);
    drive(&mut g, TickInput::default(), 180);
    g
}

fn drive(g: &mut Game, input: TickInput, ticks: usize) -> Vec<&'static str> {
    let mut heard = Vec::new();
    for _ in 0..ticks {
        g.tick(&input);
        g.update_engine_audio(None);
        for command in g.audio.take_commands() {
            let Command::Shot(shot) = command else { continue };
            heard.extend(["land", "bottom_out", "handbrake"].into_iter().filter(|id| shot.parts == sounds::shot(id).unwrap().parts));
        }
    }
    heard
}

fn lift(g: &mut Game, height: f32) {
    let s = g.world.world.body_state(g.car.id);
    g.world.world.set_body_state(g.car.id, [s[0], height, s[2]], [s[3], s[4], s[5], s[6]], [0.0; 3], [0.0; 3]);
    g.car.vehicle.sync(&mut g.world);
}

fn pull() -> TickInput {
    TickInput::pack(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[])
}

#[test]
fn the_players_handbrake_clicks_but_the_one_held_for_them_at_the_finish_does_not() {
    let mut g = game();
    assert_eq!(drive(&mut g, pull(), 30), ["handbrake"]);
    drive(&mut g, TickInput::default(), 30);
    g.systems.run_screen = Screen::Finish;
    assert!(drive(&mut g, TickInput::default(), 30).is_empty());
}

#[test]
fn a_reset_drops_the_car_without_a_thud_and_a_later_fall_has_one() {
    let mut g = game();
    let mut place = g.car.vehicle.transform;
    place.origin.y += 1.0;
    g.car.reset_to(&mut g.world, place);
    assert!(drive(&mut g, TickInput::default(), 180).is_empty());
    lift(&mut g, 4.0);
    assert!(drive(&mut g, TickInput::default(), 180).contains(&"land"));
}
