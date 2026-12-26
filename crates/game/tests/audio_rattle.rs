//! The rattle of a damaged car when a wheel's load jumps.

mod audio_surroundings;

use audio_surroundings::parked;
use config::Config;
use game::audio::rattle::{Rattle, RattleIn};
use game::audio::noise::Noise;
use game::audio::sounds;
use game::{Game, TickInput};
use synth::mix::Command;

const DT: f64 = 1.0 / 60.0;
const JOLT: f64 = 0.4;
const GAP_S: f64 = 0.2;

fn config() -> Config {
    let mut cfg = Config::defaults();
    for (key, value) in [("sfx_rattle_jolt", JOLT), ("sfx_rattle_full", 2.0), ("sfx_rattle_gap_s", GAP_S), ("sfx_rattle_from_damage", 0.1), ("sfx_side_pan", 0.6)] {
        cfg.set_num(key, value).unwrap();
    }
    cfg
}

fn car(loads: [f64; 4], damage: f64) -> RattleIn {
    RattleIn { loads, right: [false, true, false, true], damage, speed_ms: 15.0 }
}

fn jolted(damage: f64, rise: f64) -> Option<Noise> {
    let mut rattle = Rattle::default();
    rattle.step(&car([1.0; 4], damage), DT, &config());
    rattle.step(&car([1.0, 1.0 + rise, 1.0, 1.0], damage), DT, &config())
}

fn count(damage: f64, speed_ms: f64, loads: impl Fn(usize) -> [f64; 4], ticks: usize) -> usize {
    let mut rattle = Rattle::default();
    (0..ticks).filter(|&i| rattle.step(&RattleIn { speed_ms, ..car(loads(i), damage) }, DT, &config()).is_some()).count()
}

fn rough(i: usize) -> [f64; 4] {
    [if i.is_multiple_of(2) { 0.2 } else { 1.8 }; 4]
}

#[test]
fn it_needs_damage_and_a_jolt() {
    assert!(jolted(0.6, 1.0).is_some());
    assert_eq!(jolted(0.0, 1.0), None);
    assert_eq!(jolted(0.05, 1.0), None);
    assert_eq!(jolted(0.6, JOLT / 2.0), None);
    assert_eq!(jolted(0.6, -1.0), None);
    assert_eq!(count(0.6, 15.0, |_| [1.0; 4], 120), 0);
    assert_eq!(count(0.6, 0.0, rough, 120), 0);
    assert_eq!(count(0.6, 0.5, rough, 120), 0);
}

#[test]
fn a_worse_car_and_a_bigger_jolt_are_louder_and_come_from_that_side() {
    let gain = |damage, rise| jolted(damage, rise).unwrap().gain_db;
    assert!(gain(0.3, 1.0) < gain(0.9, 1.0));
    assert!(gain(0.6, 0.5) < gain(0.6, 1.5));
    assert!(gain(1.0, 2.0) == 0.0 && gain(1.0, 9.0) == 0.0);
    assert!(jolted(0.6, 1.0).unwrap().pan > 0.0);
}

#[test]
fn rough_ground_rattles_no_faster_than_the_gap() {
    let heard = count(0.6, 15.0, rough, 120);
    assert!((5..=10).contains(&heard), "{heard}");
}

#[test]
fn a_car_that_was_just_placed_has_no_jolt() {
    let mut rattle = Rattle::default();
    rattle.step(&car([0.0; 4], 0.6), DT, &config());
    rattle.settle();
    assert_eq!(rattle.step(&car([1.0; 4], 0.6), DT, &config()), None);
}

#[test]
fn input_that_is_not_a_number_is_silent() {
    for bad in [f64::NAN, f64::INFINITY] {
        assert_eq!(count(bad, 15.0, rough, 60), 0, "damage {bad}");
        assert_eq!(count(0.6, bad, rough, 60), 0, "speed {bad}");
        assert_eq!(count(0.6, 15.0, |i| if i.is_multiple_of(2) { [1.0; 4] } else { [bad; 4] }, 60), 0, "load {bad}");
    }
}

fn dropped(damage: f64, seat: bool) -> usize {
    let mut g: Game = parked();
    g.audio.seat = seat;
    for (key, value) in [("sfx_rattle_jolt", JOLT), ("sfx_rattle_from_damage", 0.1)] {
        g.fitted.set_num(key, value).unwrap();
    }
    for _ in 0..60 {
        g.tick(&TickInput::default());
    }
    g.car.damage.hp = g.car.damage.max_hp * (1.0 - damage);
    g.world.world.set_body_state(g.car.id, [0.0, 2.5, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, -12.0], [0.0; 3]);
    g.car.vehicle.sync(&mut g.world);
    let row = sounds::shot("rattle").unwrap();
    let mut heard = 0;
    for _ in 0..90 {
        g.tick(&TickInput::default());
        g.update_engine_audio(None);
        heard += g.audio.take_commands().into_iter().filter(|c| matches!(c, Command::Shot(s) if s.parts == row.parts)).count();
    }
    heard
}

#[test]
fn a_damaged_car_landing_rattles_and_a_sound_one_does_not() {
    assert!(dropped(0.6, false) > 0);
    assert!(dropped(0.6, true) > 0);
    assert_eq!(dropped(0.0, false), 0);
}
