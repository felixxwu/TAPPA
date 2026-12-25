//! A hit is heard by how hard it was, what was struck and which side of the car it was on.

use config::Config;
use game::audio::impacts::{ImpactIn, Impacts, Material};
use game::audio::noise::Noise;

fn cfg() -> Config {
    let mut cfg = Config::defaults();
    let values = [("sfx_impact_min_ms", 1.0), ("sfx_impact_medium_ms", 3.0), ("sfx_impact_big_ms", 7.0), ("sfx_impact_full_ms", 16.0), ("sfx_impact_gap_s", 0.5), ("sfx_side_pan", 0.5)];
    for (key, value) in values {
        cfg.set(key, config::Value::Float(value)).unwrap();
    }
    cfg
}

fn hit(dv_ms: f64) -> ImpactIn {
    ImpactIn { dv_ms, side: 0.0, material: Material::Stone }
}

fn alone(hit: ImpactIn) -> Vec<Noise> {
    Impacts::default().step(&[hit], 0.01, &cfg())
}

fn ids(noises: &[Noise]) -> Vec<&str> {
    noises.iter().map(|n| n.id).collect()
}

#[test]
fn a_harder_hit_is_louder_up_to_the_loudest_and_picks_a_bigger_body_row() {
    let gain = |dv| alone(hit(dv))[0].gain_db;
    assert!(gain(1.5) < gain(4.0) && gain(4.0) < gain(9.0));
    assert_eq!([gain(16.0), gain(40.0)], [0.0, 0.0]);
    assert_eq!(gain(4.0), -10.0);
    for (dv, row) in [(1.0, "hit_small"), (3.0, "hit_medium"), (7.0, "hit_big")] {
        assert_eq!(ids(&alone(hit(dv))), [row, "struck_stone"], "{dv}");
    }
}

#[test]
fn each_material_plays_its_row_as_loud_as_the_body() {
    let rows = [
        (Material::Ground, "struck_ground"),
        (Material::Stone, "struck_stone"),
        (Material::Wood, "struck_wood"),
        (Material::Metal, "struck_metal"),
        (Material::Tree, "struck_tree"),
        (Material::Fence, "struck_fence"),
    ];
    for (material, row) in rows {
        let noises = alone(ImpactIn { material, ..hit(4.0) });
        assert_eq!(ids(&noises), ["hit_medium", row]);
        assert_eq!(noises[0].gain_db, noises[1].gain_db);
    }
}

#[test]
fn a_hit_pans_to_its_side_of_the_car() {
    for side in [-1.0, 0.0, 1.0] {
        for noise in alone(ImpactIn { side, ..hit(4.0) }) {
            assert_eq!((noise.pan, noise.at), (side * 0.5, None));
        }
    }
}

#[test]
fn a_hit_under_the_floor_or_with_no_number_is_silent() {
    for dv in [0.0, 0.9, -5.0, f64::NAN, f64::INFINITY] {
        assert!(alone(hit(dv)).is_empty(), "{dv}");
    }
}

#[test]
fn a_car_resting_on_its_roof_is_silent_and_does_not_mute_the_next_hit() {
    let (mut impacts, cfg) = (Impacts::default(), cfg());
    for _ in 0..300 {
        assert!(impacts.step(&[hit(0.16)], 1.0 / 60.0, &cfg).is_empty());
    }
    assert_eq!(impacts.step(&[hit(1.0)], 1.0 / 60.0, &cfg).len(), 2);
}

#[test]
fn several_hits_in_one_tick_sound_as_the_hardest() {
    let hits = [hit(2.0), ImpactIn { side: -1.0, material: Material::Wood, ..hit(9.0) }, hit(f64::NAN), hit(4.0)];
    let noises = Impacts::default().step(&hits, 0.01, &cfg());
    assert_eq!(ids(&noises), ["hit_big", "struck_wood"]);
    assert_eq!(noises[0].pan, -0.5);
}

#[test]
fn inside_the_gap_only_a_hit_twice_as_hard_sounds() {
    let (mut impacts, cfg) = (Impacts::default(), cfg());
    let mut heard = |dv: f64, after_s| !impacts.step(&[hit(dv)], after_s, &cfg).is_empty();
    assert!(heard(2.0, 0.01));
    assert!(!heard(2.0, 0.1));
    assert!(!heard(3.9, 0.1));
    assert!(heard(4.0, 0.1));
    assert!(!heard(7.9, 0.1), "the harder hit is now the one to beat");
    assert!(heard(2.0, 0.5), "the gap has passed");
}

#[test]
fn the_gap_runs_out_over_ticks_with_no_hits() {
    let (mut impacts, cfg) = (Impacts::default(), cfg());
    assert!(!impacts.step(&[hit(8.0)], 0.1, &cfg).is_empty());
    for _ in 0..5 {
        assert!(impacts.step(&[], 0.1, &cfg).is_empty());
    }
    assert!(!impacts.step(&[hit(2.0)], 0.1, &cfg).is_empty());
}
