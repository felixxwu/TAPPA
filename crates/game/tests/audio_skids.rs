//! When the tyres squeal or scrabble: sliding, spinning and locked wheels, on each surface.

use config::Config;
use game::audio::driving::{layers, DrivingIn, WheelIn, SKID};
use game::audio::sounds;
use game::audio::skids::{blend, skids};
use synth::layer::{LayerFrame, Peak};

const FULL_MS: f64 = 8.0;
const SIDE_PAN: f64 = 0.5;

fn config() -> Config {
    let mut cfg = Config::defaults();
    for (key, value) in [("sfx_skid_start_use", 1.0), ("sfx_skid_full_use", 2.0), ("sfx_skid_full_ms", FULL_MS), ("sfx_side_pan", SIDE_PAN), ("sfx_skid_fade_from_ms", 1.0), ("sfx_skid_fade_to_ms", 2.0), ("sfx_layer_floor_db", -200.0)] {
        cfg.set_num(key, value).unwrap();
    }
    cfg
}

fn wheel(ground_ms: f64, tread_ms: f64, side_ms: f64, slip_use: f64) -> WheelIn {
    WheelIn { live: true, ground_ms, tread_ms, side_ms, slip_use, load: 1.0, road: 1.0, tarmac: 1.0, ..Default::default() }
}

fn sliding() -> WheelIn {
    wheel(20.0, 0.0, 0.0, 5.0)
}

fn on_all(wheel: WheelIn, snowy: bool) -> [LayerFrame; 4] {
    skids(&DrivingIn { snowy, wheels: [wheel; 4], ..Default::default() }, &config())
}

fn skid(wheel: WheelIn) -> LayerFrame {
    on_all(wheel, false)[0]
}

fn row(id: &str) -> LayerFrame {
    sounds::layer(id).unwrap()
}

fn assert_peaks_like(heard: LayerFrame, expected: [Peak; 2]) {
    for (heard, expected) in heard.peaks.iter().zip(expected) {
        let close = (heard.hz - expected.hz).abs() < 0.01 && (heard.q - expected.q).abs() < 1e-4;
        assert!((heard.db - expected.db).abs() < 1e-4 && (close || expected.db == 0.0), "{heard:?} {expected:?}");
    }
}

fn assert_sounds_like(heard: LayerFrame, expected: LayerFrame, level: f32) {
    assert!((heard.amp / (expected.amp * level) - 1.0).abs() < 1e-5, "{heard:?} {expected:?}");
    assert_eq!((heard.hz, heard.q), (expected.hz, expected.q));
    assert_peaks_like(heard, expected.peaks);
    if expected.grain_hz > 0.0 {
        assert_eq!((heard.grain_hz, heard.grain_attack_ms, heard.grain_release_ms), (expected.grain_hz, expected.grain_attack_ms, expected.grain_release_ms));
    }
}

#[test]
fn peaks_blend_by_how_much_of_each_surface_is_under_the_wheel() {
    let edge = skid(WheelIn { tarmac: 0.25, ..sliding() });
    assert_peaks_like(edge, LayerFrame::blend_peaks([(row("skid_tarmac"), 0.25), (row("skid_loose"), 0.75)].into_iter()));
}

#[test]
fn a_rolling_wheel_is_silent_at_any_speed() {
    for speed in [0.0, 0.3, 5.0, 50.0, -10.0] {
        for slip_use in [0.0, 0.4, 5.0] {
            assert_eq!(skid(wheel(speed, speed, 0.0, slip_use)), LayerFrame::default(), "{speed} {slip_use}");
        }
    }
}

#[test]
fn a_locked_wheel_and_a_wheel_spinning_from_standstill_both_sound() {
    assert!(skid(sliding()).amp > 0.0);
    assert!(skid(wheel(0.0, 15.0, 0.0, 5.0)).amp > 0.0);
    assert!(skid(wheel(-3.0, 15.0, 0.0, 5.0)).amp > 0.0);
}

#[test]
fn a_fast_corner_under_the_grip_limit_is_silent() {
    assert_eq!(skid(wheel(30.0, 30.0, 6.0, 0.95)), LayerFrame::default());
    assert!(skid(wheel(30.0, 30.0, 6.0, 1.5)).amp > 0.0);
}

#[test]
fn walking_pace_is_silent_however_far_past_the_limit_the_tyre_says_it_is() {
    assert_eq!(skid(wheel(0.0, 0.9, 0.0, 10.0)), LayerFrame::default());
    assert_eq!(skid(wheel(0.5, 0.0, 0.5, 10.0)), LayerFrame::default());
}

#[test]
fn a_skid_fades_in_without_a_step_as_it_passes_either_threshold() {
    let by_use = (0..=200).map(|i| skid(wheel(20.0, 0.0, 0.0, 0.8 + i as f64 * 0.007)).amp);
    let by_slip = (0..=200).map(|i| skid(wheel(0.0, i as f64 * 0.05, 0.0, 5.0)).amp);
    for amps in [by_use.collect::<Vec<_>>(), by_slip.collect()] {
        let loudest = amps.last().copied().unwrap();
        assert_eq!(amps[0], 0.0);
        assert!(amps.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < loudest * 0.05), "{amps:?}");
    }
}

#[test]
fn a_wheel_in_the_air_is_silent() {
    assert_eq!(skid(WheelIn { live: false, ..wheel(0.0, 30.0, 0.0, 5.0) }), LayerFrame::default());
}

#[test]
fn a_faster_slide_and_a_heavier_wheel_are_louder_up_to_a_limit() {
    let at = |slip: f64, load: f64| skid(WheelIn { load, ..wheel(slip, 0.0, 0.0, 5.0) }).amp;
    assert!(at(3.0, 1.0) < at(FULL_MS, 1.0));
    assert_eq!(at(FULL_MS, 1.0), at(40.0, 1.0));
    assert!(at(FULL_MS, 0.5) < at(FULL_MS, 1.0) && at(FULL_MS, 1.0) < at(FULL_MS, 2.0));
    assert_eq!(at(FULL_MS, 2.25), at(FULL_MS, 9.0));
    assert_eq!(at(FULL_MS, 0.0), 0.0);
}

#[test]
fn each_surface_has_its_own_sound() {
    let ground = |road: f64, tarmac: f64| skid(WheelIn { road, tarmac, ..sliding() });
    assert_sounds_like(ground(1.0, 1.0), row("skid_tarmac"), 0.5);
    assert_sounds_like(ground(1.0, 0.0), row("skid_loose"), 0.5);
    assert_sounds_like(ground(0.0, 0.0), row("skid_loose"), 0.5);
    let half = ground(1.0, 0.5);
    let (tarmac, loose) = (row("skid_tarmac"), row("skid_loose"));
    assert!((half.amp / (tarmac.amp + loose.amp) - 0.25).abs() < 1e-5);
    assert!((half.hz - (tarmac.hz + loose.hz) / 2.0).abs() < 1e-3);
}

#[test]
fn snow_covers_roads_and_ice_is_quieter_and_only_found_in_snow() {
    let icy = |ice: f64| WheelIn { ice, ..sliding() };
    assert_sounds_like(on_all(icy(0.0), true)[0], row("skid_snow"), 0.5);
    assert_sounds_like(on_all(icy(1.0), true)[0], row("skid_snow"), 0.5 / 3.0);
    assert_sounds_like(on_all(icy(1.0), false)[0], row("skid_tarmac"), 0.5);
}

#[test]
fn each_wheel_has_its_own_layer_on_its_own_side() {
    let mut input = DrivingIn { wheels: [sliding(); 4], ..Default::default() };
    for (i, w) in input.wheels.iter_mut().enumerate() {
        w.right = i % 2 == 1;
    }
    input.wheels[2].live = false;
    let out = layers(&input, &config());
    let side = SIDE_PAN as f32;
    assert_eq!([0, 1, 3].map(|i| out[SKID + i].pan), [-side, side, side]);
    assert_eq!(out[SKID + 2], LayerFrame::default());
}

#[test]
fn distance_and_broken_numbers_reach_the_skids() {
    let input = |volume_db: f64, wheel: WheelIn| skids(&DrivingIn { volume_db, wheels: [wheel; 4], ..Default::default() }, &config())[0];
    assert!((input(-20.0, sliding()).amp / input(0.0, sliding()).amp - 0.1).abs() < 1e-5);
    let nan = f64::NAN;
    for broken in [WheelIn { load: nan, ..sliding() }, WheelIn { slip_use: nan, ..sliding() }, WheelIn { side_ms: nan, ..sliding() }, WheelIn { tread_ms: nan, ..sliding() }, WheelIn { tarmac: nan, ..sliding() }] {
        assert_eq!(input(0.0, broken), LayerFrame::default(), "{broken:?}");
    }
}

#[test]
fn a_touch_of_loose_ground_under_a_tarmac_skid_does_not_break_it_into_clicks() {
    let hiss = LayerFrame { hz: 950.0, q: 1.0, ..Default::default() };
    let crackle = LayerFrame { grain_hz: 300.0, ..hiss };
    let grains = |tarmac: f32| blend(&[(hiss, tarmac), (crackle, 1.0 - tarmac)]).grain_hz;
    assert!((grains(0.999) - grains(1.0)).abs() <= grains(1.0) * 0.01, "{} {}", grains(0.999), grains(1.0));
}

#[test]
fn a_skid_across_an_edge_takes_on_each_grounds_grain_attack_and_release_by_its_share() {
    let half = skid(WheelIn { tarmac: 0.5, ..sliding() });
    let (tarmac, loose) = (row("skid_tarmac"), row("skid_loose"));
    assert!((half.grain_attack_ms - (tarmac.grain_attack_ms + loose.grain_attack_ms) / 2.0).abs() < 1e-3);
    assert!((half.grain_release_ms - (tarmac.grain_release_ms + loose.grain_release_ms) / 2.0).abs() < 1e-3);
}

#[test]
fn a_skid_is_at_half_level_a_quarter_of_the_way_to_full_slip() {
    let at = |slip: f64| skid(wheel(slip, 0.0, 0.0, 5.0)).amp;
    assert!((at(FULL_MS / 4.0) / at(FULL_MS) - 0.5).abs() < 1e-5);
}

#[test]
fn the_slip_fade_is_where_the_config_puts_it() {
    let mut cfg = config();
    cfg.set_num("sfx_skid_fade_from_ms", 3.0).unwrap();
    cfg.set_num("sfx_skid_fade_to_ms", 4.0).unwrap();
    let amp = |slip: f64| skids(&DrivingIn { wheels: [wheel(slip, 0.0, 0.0, 5.0); 4], ..Default::default() }, &cfg)[0].amp;
    assert_eq!(amp(3.0), 0.0);
    assert!(amp(4.0) > 0.0);
}
