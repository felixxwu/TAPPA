//! The rasp of the body sliding along something: how loud, which sound, which side, and how it dies away.

use config::Config;
use game::audio::impacts::Material;
use game::audio::scrape::{ScrapeIn, Scraping};
use game::audio::sounds;
use synth::layer::LayerFrame;

const DT: f64 = 1.0 / 60.0;
const FULL_MS: f64 = 10.0;
const HOLD_S: f64 = 0.12;
const SIDE_PAN: f64 = 0.5;

fn config() -> Config {
    let mut cfg = Config::defaults();
    for (key, value) in [("sfx_scrape_full_ms", FULL_MS), ("sfx_scrape_hold_s", HOLD_S), ("sfx_side_pan", SIDE_PAN), ("sfx_layer_floor_db", -200.0)] {
        cfg.set_num(key, value).unwrap();
    }
    cfg
}

fn wall(speed_ms: f64) -> Option<ScrapeIn> {
    Some(ScrapeIn { speed_ms, side: 1.0, material: Material::Stone })
}

fn on(material: Material) -> Option<ScrapeIn> {
    Some(ScrapeIn { speed_ms: FULL_MS, side: 0.0, material })
}

fn run(scraping: &mut Scraping, touch: Option<ScrapeIn>, ticks: usize) -> LayerFrame {
    for _ in 0..ticks {
        scraping.step(touch, DT, &config());
    }
    heard(scraping)
}

fn heard(scraping: &Scraping) -> LayerFrame {
    scraping.layer(0.0, &config())
}

fn fresh(touch: Option<ScrapeIn>) -> LayerFrame {
    run(&mut Scraping::default(), touch, 1)
}

fn row(id: &str) -> LayerFrame {
    sounds::layer(id).unwrap()
}

#[test]
fn a_faster_slide_is_louder_up_to_a_limit() {
    assert!(fresh(wall(2.0)).amp < fresh(wall(6.0)).amp);
    assert!(fresh(wall(6.0)).amp < fresh(wall(FULL_MS)).amp);
    assert_eq!(fresh(wall(FULL_MS)), fresh(wall(40.0)));
}

#[test]
fn standing_still_against_something_is_silent() {
    for speed in [0.0, 0.4, f64::NAN, f64::INFINITY] {
        assert_eq!(fresh(wall(speed)), LayerFrame::default(), "{speed}");
    }
    assert_eq!(fresh(None), LayerFrame::default());
}

#[test]
fn stone_and_metal_rasp_hard_and_everything_else_soft() {
    for (materials, id) in [(&[Material::Stone, Material::Metal][..], "scrape_hard"), (&[Material::Ground, Material::Wood, Material::Tree, Material::Fence][..], "scrape_soft")] {
        for &material in materials {
            let (layer, row) = (fresh(on(material)), row(id));
            assert_eq!((layer.amp, layer.hz, layer.grain_hz), (row.amp, row.hz, row.grain_hz), "{material:?}");
        }
    }
}

#[test]
fn it_is_heard_on_the_side_that_touches() {
    let at = |side: f32| fresh(Some(ScrapeIn { speed_ms: FULL_MS, side, material: Material::Stone })).pan;
    assert_eq!([at(-1.0), at(0.0), at(1.0)], [-SIDE_PAN as f32, 0.0, SIDE_PAN as f32]);
}

#[test]
fn contact_that_comes_and_goes_sounds_continuous() {
    for gap in 1..=2 {
        let mut scraping = Scraping::default();
        let steady = run(&mut scraping, wall(6.0), 10);
        for tick in 0..120 {
            let touch = if tick % (gap + 1) == 0 { wall(6.0) } else { None };
            let layer = run(&mut scraping, touch, 1);
            assert!(layer.amp > steady.amp * 0.9 && layer.amp <= steady.amp, "{gap} {tick}: {layer:?}");
            assert_eq!((layer.hz, layer.pan), (steady.hz, steady.pan));
        }
    }
}

#[test]
fn it_fades_without_a_jump_to_silence_over_the_hold_after_leaving() {
    let mut scraping = Scraping::default();
    let steady = run(&mut scraping, wall(FULL_MS), 10).amp;
    let fading: Vec<f32> = (0..12).map(|_| run(&mut scraping, None, 1).amp).collect();
    assert!(fading.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < steady * 0.35), "{fading:?}");
    let hold_ticks = (HOLD_S / DT) as usize;
    assert!(fading[hold_ticks - 2] > 0.0, "{fading:?}");
    assert_eq!(fading[hold_ticks + 1], 0.0, "{fading:?}");
}

#[test]
fn stopping_against_the_wall_fades_it_out_too() {
    let mut scraping = Scraping::default();
    run(&mut scraping, wall(FULL_MS), 10);
    assert!(run(&mut scraping, wall(0.0), 1).amp > 0.0);
    assert_eq!(run(&mut scraping, wall(0.0), 20), LayerFrame::default());
}

#[test]
fn slowing_down_along_a_wall_quietens_it_gradually() {
    let mut scraping = Scraping::default();
    let fast = run(&mut scraping, wall(FULL_MS), 10).amp;
    let slowing = run(&mut scraping, wall(2.0), 1).amp;
    assert!(slowing < fast && slowing > fast * 0.8, "{slowing} {fast}");
    assert_eq!(run(&mut scraping, wall(2.0), 30).amp, fresh(wall(2.0)).amp);
}

#[test]
fn turning_from_wall_to_grass_crosses_over_instead_of_switching() {
    let mut scraping = Scraping::default();
    let hard = run(&mut scraping, on(Material::Stone), 10);
    let first = run(&mut scraping, on(Material::Ground), 1);
    let soft = fresh(on(Material::Ground));
    assert!((first.hz - hard.hz).abs() < (soft.hz - hard.hz).abs() * 0.25, "{first:?}");
    assert_eq!(run(&mut scraping, on(Material::Ground), 30), soft);
}

#[test]
fn distance_and_clear_silence_it() {
    let mut scraping = Scraping::default();
    let near = run(&mut scraping, wall(FULL_MS), 1);
    assert!((scraping.layer(-20.0, &config()).amp / near.amp - 0.1).abs() < 1e-5);
    assert_eq!(scraping.layer(-1000.0, &config()), LayerFrame::default());
    scraping.clear();
    assert_eq!(heard(&scraping), LayerFrame::default());
}

#[test]
fn with_no_hold_it_still_sounds_while_touching_and_stops_at_once() {
    let mut cfg = config();
    cfg.set_num("sfx_scrape_hold_s", 0.0).unwrap();
    let mut scraping = Scraping::default();
    scraping.step(wall(FULL_MS), DT, &cfg);
    assert!(scraping.layer(0.0, &cfg).amp > 0.0);
    scraping.step(None, DT, &cfg);
    assert_eq!(scraping.layer(0.0, &cfg), LayerFrame::default());
}

fn roof(side: f32) -> Option<ScrapeIn> {
    Some(ScrapeIn { speed_ms: FULL_MS, side, material: Material::Stone })
}

#[test]
fn a_side_that_flips_for_one_tick_barely_moves_the_pan() {
    let mut scraping = Scraping::default();
    let steady = run(&mut scraping, roof(1.0), 10).pan;
    let flipped = run(&mut scraping, roof(-1.0), 1).pan;
    assert!(flipped < steady && flipped > steady * 0.6, "{flipped} {steady}");
    assert_eq!(run(&mut scraping, roof(-1.0), 30).pan, -steady);
}

#[test]
fn the_pan_eases_at_the_same_pace_whatever_the_frame_rate() {
    let pan_after = |dt: f64| {
        let mut scraping = Scraping::default();
        scraping.step(roof(1.0), dt, &config());
        for _ in 0..(0.05 / dt).round() as usize {
            scraping.step(roof(-1.0), dt, &config());
        }
        heard(&scraping).pan
    };
    assert!((pan_after(1.0 / 60.0) - pan_after(1.0 / 240.0)).abs() < 1e-5);
}

#[test]
fn a_new_scrape_after_silence_starts_on_its_own_side() {
    let mut scraping = Scraping::default();
    run(&mut scraping, roof(1.0), 10);
    run(&mut scraping, None, 30);
    assert_eq!(run(&mut scraping, roof(-1.0), 1).pan, -SIDE_PAN as f32);
}
