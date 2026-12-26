//! Rain and blowing sand: which weather is heard, how it fades, and whose game plays it.

mod audio_surroundings;

use audio_surroundings::{layers, parked};
use config::Config;
use game::audio::sounds;
use game::audio::weather::{Weather, WEATHER};
use synth::layer::LayerFrame;

const DT: f64 = 1.0 / 60.0;
const FADE_S: f64 = 2.0;
const TICKS: usize = 120;

fn config() -> Config {
    let mut cfg = Config::defaults();
    for (key, value) in [("level_weather_fade_s", FADE_S), ("sfx_layer_floor_db", -200.0)] {
        cfg.set_num(key, value).unwrap();
    }
    cfg
}

fn run(weather: &mut Weather, shown: &str, fade: f64, ticks: usize) -> Vec<LayerFrame> {
    (0..ticks).map(|_| weather.step(shown, fade, DT, &config())).collect()
}

fn settled(shown: &str) -> LayerFrame {
    *run(&mut Weather::default(), shown, 1.0, TICKS * 2).last().unwrap()
}

fn row(id: &str) -> LayerFrame {
    sounds::layer(id).unwrap()
}

#[test]
fn a_storm_is_rain_a_sandstorm_is_sand_and_other_weathers_are_silent() {
    for (shown, id) in [("storm", "weather_rain"), ("sandstorm", "weather_sand")] {
        let heard = settled(shown);
        assert_eq!((heard.amp, heard.hz, heard.q), (row(id).amp, row(id).hz, row(id).q), "{shown}");
    }
    assert!(row("weather_sand").hz > row("weather_rain").hz);
    for shown in ["dry", "fog", "snow", "night", ""] {
        assert!(run(&mut Weather::default(), shown, 1.0, TICKS).iter().all(|l| *l == LayerFrame::default()), "{shown}");
    }
}

#[test]
fn it_is_no_louder_than_the_weather_has_faded_in() {
    let half = *run(&mut Weather::default(), "storm", 0.5, TICKS).last().unwrap();
    assert!((half.amp - row("weather_rain").amp * 0.5).abs() < 1e-6, "{half:?}");
}

#[test]
fn every_change_of_weather_fades_instead_of_jumping() {
    let loudest = row("weather_rain").amp.max(row("weather_sand").amp);
    let step = loudest * (DT / FADE_S) as f32 * 2.0;
    let mut weather = Weather::default();
    let mut heard = vec![LayerFrame::default()];
    for shown in ["storm", "sandstorm", "dry", "sandstorm", "storm", "fog"] {
        heard.extend(run(&mut weather, shown, 1.0, TICKS / 2));
        heard.extend(run(&mut weather, shown, 1.0, TICKS));
    }
    assert!(heard.windows(2).all(|w| (w[1].amp - w[0].amp).abs() <= step), "{step}");
    assert_eq!(heard.last(), Some(&LayerFrame::default()));
}

#[test]
fn input_that_is_not_a_number_is_silent() {
    for fade in [f64::NAN, f64::INFINITY] {
        assert!(run(&mut Weather::default(), "storm", fade, 30).iter().all(|l| *l == LayerFrame::default()), "{fade}");
    }
    let mut weather = Weather::default();
    assert_eq!(weather.step("storm", 1.0, f64::NAN, &config()), LayerFrame::default());
}

#[test]
fn only_the_host_hears_the_weather_and_it_does_not_depend_on_the_camera() {
    let heard = |seat: bool, camera| {
        let mut g = parked();
        g.audio.seat = seat;
        g.show_weather("storm");
        layers(&mut g, camera, TICKS * 3)[WEATHER]
    };
    let near = heard(false, None);
    assert!(near.amp > 0.0);
    assert_eq!(near, heard(false, Some([0.0, 0.0, 400.0])));
    assert_eq!(heard(true, None), LayerFrame::default());
}
