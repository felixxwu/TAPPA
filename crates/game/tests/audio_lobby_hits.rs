//! Another player's crashes, heard from the health their pose messages carry.

use config::Config;
use game::audio::lobby_hits::LobbyHits;
use game::audio::noise::Noise;

const FRAME_S: f64 = 1.0 / 60.0;

fn synthetic() -> Config {
    let mut cfg = Config::defaults();
    let values = [("sfx_lobby_compare_s", 0.4), ("sfx_lobby_min_fall", 0.04), ("sfx_lobby_medium_fall", 0.12), ("sfx_lobby_big_fall", 0.3), ("sfx_impact_gap_s", 0.2)];
    for (key, value) in values {
        cfg.set_num(key, value).unwrap();
    }
    cfg
}

fn heard(healths: impl IntoIterator<Item = f64>) -> Vec<Noise> {
    let cfg = synthetic();
    let mut hits = LobbyHits::default();
    healths.into_iter().enumerate().filter_map(|(i, hp)| hits.step(hp, 10.0 + i as f64 * FRAME_S, &cfg)).collect()
}

fn hold(hp: f64) -> impl Iterator<Item = f64> {
    std::iter::repeat_n(hp, 30)
}

fn ids(noises: &[Noise]) -> Vec<&str> {
    noises.iter().map(|n| n.id).collect()
}

fn drop_of(fall: f64) -> Noise {
    let noises = heard(hold(1.0).chain(hold(1.0 - fall)));
    assert_eq!(noises.len(), 1, "a fall of {fall}");
    noises[0]
}

#[test]
fn a_sudden_drop_sounds_once_on_the_update_that_shows_it() {
    let cfg = synthetic();
    let mut hits = LobbyHits::default();
    let at: Vec<usize> = hold(1.0).chain(hold(0.9)).enumerate().filter_map(|(i, hp)| hits.step(hp, i as f64 * FRAME_S, &cfg).map(|_| i)).collect();
    assert_eq!(at, [30]);
}

#[test]
fn a_drop_spread_over_several_updates_sounds_once() {
    let steps = [0.95, 0.95, 0.9, 0.9, 0.85, 0.85];
    assert_eq!(ids(&heard(hold(1.0).chain(steps).chain(hold(0.85)))), ["hit_small"]);
}

#[test]
fn inside_the_gap_only_a_drop_twice_as_big_sounds() {
    assert_eq!(ids(&heard(hold(1.0).chain([0.95, 0.95, 0.8]).chain(hold(0.8)))), ["hit_small", "hit_medium"]);
    assert_eq!(ids(&heard(hold(1.0).chain([0.8, 0.8, 0.65]).chain(hold(0.65)))), ["hit_medium"]);
}

#[test]
fn a_bigger_drop_picks_a_bigger_row_and_is_louder() {
    let (small, medium, big) = (drop_of(0.05), drop_of(0.2), drop_of(0.5));
    assert_eq!([small.id, medium.id, big.id], ["hit_small", "hit_medium", "hit_big"]);
    assert!(small.gain_db < medium.gain_db && medium.gain_db < big.gain_db && big.gain_db <= 0.0);
}

#[test]
fn a_slow_loss_and_a_rise_are_silent() {
    let overheating = (0..600).map(|i| 1.0 - i as f64 * 0.0005);
    assert_eq!(heard(overheating), []);
    assert_eq!(heard(hold(0.3).chain(hold(1.0))), [], "a repair");
    assert_eq!(heard(hold(1.0).chain(hold(0.99))), [], "a scratch");
}

#[test]
fn the_first_value_is_silent_however_damaged() {
    assert_eq!(heard(hold(0.4)), []);
    assert_eq!(heard(hold(0.0)), [], "already wrecked");
}

#[test]
fn an_update_after_a_long_silence_is_not_compared_with_the_old_health() {
    let cfg = synthetic();
    let mut hits = LobbyHits::default();
    assert_eq!(hits.step(1.0, 1.0, &cfg), None);
    for i in 0..30 {
        assert_eq!(hits.step(0.5, 3.0 + i as f64 * FRAME_S, &cfg), None);
    }
}

#[test]
fn reaching_nothing_is_a_wreck_once_however_it_got_there() {
    assert_eq!(ids(&heard(hold(0.5).chain(hold(0.0)))), ["wreck"]);
    assert_eq!(ids(&heard(hold(0.01).chain(hold(0.0)))), ["wreck"], "the last of an overheated engine");
    assert_eq!(ids(&heard(hold(1.0).chain([0.6, 0.6, 0.0]).chain(hold(0.0)))), ["hit_big", "wreck"], "a wreck is heard even inside the gap");
}

#[test]
fn a_second_crash_is_heard_again() {
    assert_eq!(heard(hold(1.0).chain(hold(0.8)).chain(hold(0.6))).len(), 2);
}

#[test]
fn health_that_is_not_a_number_is_ignored() {
    assert_eq!(heard(hold(1.0).chain([f64::NAN]).chain(hold(1.0))), []);
}

#[test]
fn a_smallest_fall_of_nothing_or_not_a_number_never_sounds_without_a_fall() {
    for min_fall in [0.0, f64::NAN] {
        let mut cfg = synthetic();
        cfg.set_num("sfx_lobby_min_fall", min_fall).unwrap();
        let mut hits = LobbyHits::default();
        let steady_then_rising = hold(0.5).chain(hold(0.9));
        assert!(steady_then_rising.enumerate().all(|(i, hp)| hits.step(hp, i as f64 * FRAME_S, &cfg).is_none()), "{min_fall}");
    }
}
