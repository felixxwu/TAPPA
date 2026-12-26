//! The rustle of leaves around the car.

mod audio_surroundings;

use audio_surroundings::{layers, parked};
use config::Config;
use game::audio::forest::{Forest, FOREST};
use game::audio::sounds;
use physics::static_world::{TreeParams, Trees};
use synth::layer::LayerFrame;

const DT: f64 = 1.0 / 60.0;
const FULL_TREES: usize = 20;
const EASE_S: f64 = 1.0;
const LOOK_S: f64 = 0.5;
const TICKS: usize = 180;

fn config() -> Config {
    let mut cfg = Config::defaults();
    for (key, value) in [("sfx_forest_full_trees", FULL_TREES as f64), ("sfx_forest_half_ms", 10.0), ("sfx_forest_ease_s", EASE_S), ("sfx_forest_look_s", LOOK_S), ("sfx_layer_floor_db", -200.0)] {
        cfg.set_num(key, value).unwrap();
    }
    cfg
}

fn run(forest: &mut Forest, trees: usize, speed_ms: f64, ticks: usize) -> Vec<LayerFrame> {
    (0..ticks).map(|_| forest.step(|| trees, speed_ms, DT, &config())).collect()
}

fn settled(trees: usize, speed_ms: f64) -> f32 {
    run(&mut Forest::default(), trees, speed_ms, TICKS).last().unwrap().amp
}

#[test]
fn more_trees_are_louder_up_to_a_full_wood() {
    assert_eq!(settled(0, 0.0), 0.0);
    assert!(settled(5, 0.0) > 0.0 && settled(5, 0.0) < settled(15, 0.0));
    assert!(settled(15, 0.0) < settled(FULL_TREES, 0.0));
    assert_eq!(settled(FULL_TREES, 0.0), settled(500, 0.0));
    assert_eq!(settled(FULL_TREES, 0.0), sounds::layer("forest").unwrap().amp);
}

#[test]
fn a_faster_car_hears_less_of_it() {
    assert!(settled(FULL_TREES, 0.0) > settled(FULL_TREES, 10.0));
    assert!(settled(FULL_TREES, 10.0) > settled(FULL_TREES, 30.0));
}

#[test]
fn it_eases_in_and_out_instead_of_stepping() {
    let mut forest = Forest::default();
    let mut heard = vec![0.0];
    for (trees, speed) in [(FULL_TREES, 0.0), (0, 0.0), (FULL_TREES, 40.0), (FULL_TREES, 0.0)] {
        heard.extend(run(&mut forest, trees, speed, TICKS).iter().map(|l| l.amp));
    }
    let most = sounds::layer("forest").unwrap().amp * (DT / EASE_S) as f32 * 1.001;
    assert!(heard.windows(2).all(|w| (w[1] - w[0]).abs() <= most), "{most}");
}

#[test]
fn the_trees_are_not_searched_for_every_frame() {
    let (mut forest, mut searches) = (Forest::default(), 0);
    for _ in 0..(LOOK_S / DT) as usize * 4 {
        forest.step(|| {
            searches += 1;
            FULL_TREES
        }, 0.0, DT, &config());
    }
    assert!((4..=5).contains(&searches), "{searches}");
}

#[test]
fn input_that_is_not_a_number_is_silent() {
    for speed in [f64::NAN, f64::INFINITY] {
        assert!(run(&mut Forest::default(), FULL_TREES, speed, 30).iter().all(|l| *l == LayerFrame::default()), "{speed}");
    }
    assert_eq!(Forest::default().step(|| FULL_TREES, 0.0, f64::NAN, &config()), LayerFrame::default());
}

#[test]
fn only_the_host_hears_the_trees_standing_near_its_car() {
    let heard = |seat: bool, ahead_m: f32| {
        let mut g = parked();
        g.audio.seat = seat;
        let standing: Vec<f32> = (0..40).flat_map(|i| [1.0, 0.0, 0.0, (i % 8) as f32, 0.0, 8.0, 0.0, 0.0, 0.0, 0.0, 1.0, ahead_m + (i / 8) as f32]).collect();
        g.trees = Some(Trees::new(standing, vec![0, 40], 1, 100.0, TreeParams::from_config(&g.config.to_json())));
        layers(&mut g, None, TICKS)[FOREST]
    };
    assert!(heard(false, 3.0).amp > 0.0);
    assert_eq!(heard(true, 3.0), LayerFrame::default());
    assert_eq!(heard(false, 4000.0), LayerFrame::default());
}
