//! The hiss of a broken cooling system.

mod audio_surroundings;

use audio_surroundings::{layers, parked};
use config::Config;
use game::audio::sounds;
use game::audio::steam::{steam, STEAM};
use synth::layer::LayerFrame;

fn config() -> Config {
    let mut cfg = Config::defaults();
    cfg.set_num("sfx_layer_floor_db", -200.0).unwrap();
    cfg
}

fn hiss(broken: bool, heat: f64) -> LayerFrame {
    steam(broken, heat, 0.0, &config())
}

#[test]
fn only_a_broken_cooling_system_hisses_and_louder_the_hotter() {
    assert_eq!(hiss(false, 1.0), LayerFrame::default());
    assert!(hiss(true, 0.0).amp > 0.0);
    assert!(hiss(true, 0.0).amp < hiss(true, 0.5).amp && hiss(true, 0.5).amp < hiss(true, 1.0).amp);
    assert_eq!(hiss(true, 1.0), sounds::layer("steam").unwrap());
    assert_eq!(hiss(true, 7.0), hiss(true, 1.0));
}

#[test]
fn input_that_is_not_a_number_is_silent() {
    for bad in [f64::NAN, f64::INFINITY] {
        assert_eq!(steam(true, f64::NAN, 0.0, &config()), LayerFrame::default());
        assert_eq!(steam(true, 0.5, bad, &config()), LayerFrame::default(), "{bad}");
    }
}

#[test]
fn every_car_hisses_for_itself_until_it_is_wrecked() {
    for seat in [false, true] {
        let mut g = parked();
        g.audio.seat = seat;
        assert_eq!(layers(&mut g, None, 2)[STEAM], LayerFrame::default());
        g.car.damage.cooling_broken = true;
        assert!(layers(&mut g, None, 2)[STEAM].amp > 0.0, "{seat}");
        g.systems.attempt.wreck_s = Some(0.0);
        assert_eq!(layers(&mut g, None, 2)[STEAM], LayerFrame::default(), "{seat}");
    }
}
