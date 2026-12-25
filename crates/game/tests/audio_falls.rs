//! A felled tree cracks at once and lands once, later, where it stood.

use config::Config;
use game::audio::falls::{Falling, Falls};
use game::audio::noise::Noise;

const TICK: f64 = 0.25;

fn config() -> Config {
    let mut cfg = Config::defaults();
    for (key, value) in [("sfx_tree_quietest_db", -10.0), ("sfx_tree_full_ms", 16.0)] {
        cfg.set(key, config::Value::Float(value)).unwrap();
    }
    cfg
}

fn tree() -> Falling {
    Falling { size: 0.5, speed_ms: 10.0, at: [3.0, 0.0, -4.0], lands_in_s: 1.0 }
}

fn steps(falls: &mut Falls, ticks: usize) -> Vec<Noise> {
    let cfg = config();
    (0..ticks).flat_map(|_| falls.step(TICK, &cfg)).collect()
}

fn crack(tree: Falling) -> Noise {
    Falls::default().start(tree, &config())
}

fn land(tree: Falling) -> Noise {
    let mut falls = Falls::default();
    falls.start(tree, &config());
    steps(&mut falls, 100)[0]
}

#[test]
fn it_cracks_at_the_car_at_once() {
    let n = crack(tree());
    assert_eq!((n.id, n.at, n.pan), ("tree_crack", None, 0.0));
    assert!(n.gain_db <= 0.0 && n.gain_db.is_finite(), "{n:?}");
}

#[test]
fn it_lands_once_after_its_time_and_not_before() {
    let mut falls = Falls::default();
    falls.start(tree(), &config());
    assert!(steps(&mut falls, 3).is_empty());
    let landed = steps(&mut falls, 1);
    assert_eq!(landed.len(), 1);
    assert_eq!((landed[0].id, landed[0].at), ("tree_land", Some(tree().at)));
    assert!(landed[0].gain_db <= 0.0 && landed[0].gain_db.is_finite(), "{landed:?}");
    assert!(steps(&mut falls, 100).is_empty());
}

#[test]
fn a_faster_hit_and_a_larger_tree_are_louder() {
    let slow = Falling { speed_ms: 3.0, ..tree() };
    let large = Falling { size: 0.9, ..tree() };
    assert!(crack(tree()).gain_db > crack(slow).gain_db);
    assert!(crack(large).gain_db > crack(tree()).gain_db);
    assert!(land(large).gain_db > land(tree()).gain_db);
}

#[test]
fn the_config_sets_the_quietest_level_and_the_speed_that_is_loudest() {
    let still = Falling { speed_ms: 0.0, size: 0.0, ..tree() };
    let flat_out = Falling { speed_ms: 16.0, size: 1.0, ..tree() };
    assert_eq!([crack(still).gain_db, land(still).gain_db], [-10.0, -10.0]);
    assert_eq!([crack(flat_out).gain_db, land(flat_out).gain_db], [0.0, 0.0]);
}

#[test]
fn a_second_tree_felled_while_the_first_falls_lands_too_each_in_its_own_time() {
    let mut falls = Falls::default();
    falls.start(tree(), &config());
    assert!(steps(&mut falls, 2).is_empty());
    let second = [9.0, 0.0, 9.0];
    falls.start(Falling { at: second, ..tree() }, &config());
    let at = |noises: Vec<Noise>| noises.into_iter().map(|n| n.at).collect::<Vec<_>>();
    assert_eq!(at(steps(&mut falls, 2)), [Some(tree().at)]);
    assert_eq!(at(steps(&mut falls, 2)), [Some(second)]);
}

#[test]
fn clear_forgets_trees_on_the_way_down() {
    let mut falls = Falls::default();
    falls.start(tree(), &config());
    falls.clear();
    assert!(steps(&mut falls, 100).is_empty());
}

#[test]
fn no_time_passing_lands_nothing() {
    let mut falls = Falls::default();
    falls.start(Falling { lands_in_s: 0.0, ..tree() }, &config());
    assert!(falls.step(0.0, &config()).is_empty());
    assert_eq!(steps(&mut falls, 1).len(), 1);
}
