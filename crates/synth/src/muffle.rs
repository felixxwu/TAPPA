//! What a closed car does to the sound of the world outside it: a gentle low-pass that eases in and out as the camera changes.

use crate::mix::Fader;
use crate::noise::Filter;

const SMOOTH_Q: f64 = std::f64::consts::FRAC_1_SQRT_2;
const LOUDEST: f32 = 1000.0;

#[derive(Clone, Copy, Default)]
pub(crate) struct Muffle {
    hz: f32,
    share: Fader,
    sides: [Filter; 2],
}

impl Muffle {
    pub fn aim(&mut self, hz: f32, rate: f64) {
        let wanted = hz.is_finite() && hz > 0.0;
        if !wanted && self.share.is_silent() {
            *self = Muffle::default();
            return;
        }
        if wanted && hz != self.hz {
            self.hz = hz;
            self.sides.iter_mut().for_each(|side| side.tune(hz as f64, SMOOTH_Q, rate));
        }
        self.share.aim(if wanted { 1.0 } else { 0.0 });
    }

    pub fn is_on(&self) -> bool {
        !self.share.is_silent()
    }

    pub fn apply(&mut self, out: &mut [[f32; 2]]) {
        for frame in out {
            let share = self.share.next();
            for (x, side) in frame.iter_mut().zip(&mut self.sides) {
                let clear = if x.is_nan() { 0.0 } else { x.clamp(-LOUDEST, LOUDEST) };
                *x = clear + (side.band_and_low(clear).1 - clear) * share;
            }
        }
        self.sides.iter_mut().for_each(Filter::settle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    const CUTOFF_HZ: f32 = 1000.0;

    fn tone(hz: f64, frames: usize) -> Vec<[f32; 2]> {
        (0..frames).map(|i| (std::f64::consts::TAU * hz * i as f64 / RATE).sin() as f32).map(|s| [s, -0.5 * s]).collect()
    }

    fn muffled(muffle: &mut Muffle, hz: f32, input: &[[f32; 2]]) -> Vec<[f32; 2]> {
        let mut out = input.to_vec();
        for block in out.chunks_mut(128) {
            muffle.aim(hz, RATE);
            if muffle.is_on() {
                muffle.apply(block);
            }
        }
        out
    }

    fn peak(out: &[[f32; 2]]) -> f32 {
        out.iter().map(|f| f[0].abs()).fold(0.0, f32::max)
    }

    #[test]
    fn high_sounds_are_turned_down_and_low_ones_keep_their_level_and_side() {
        let level = |hz: f64| muffled(&mut Muffle::default(), CUTOFF_HZ, &tone(hz, 9600)).split_off(4800);
        assert!(peak(&level(8000.0)) < 0.1);
        let low = level(100.0);
        assert!((peak(&low) - 1.0).abs() < 0.01);
        assert!(low.iter().all(|f| (f[1] + 0.5 * f[0]).abs() < 1e-4));
    }

    #[test]
    fn a_missing_or_broken_cutoff_changes_nothing() {
        let dry = tone(3000.0, 2048);
        assert_ne!(muffled(&mut Muffle::default(), CUTOFF_HZ, &dry), dry);
        for hz in [0.0, -500.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(muffled(&mut Muffle::default(), hz, &dry), dry, "{hz}");
        }
    }

    #[test]
    fn a_broken_cutoff_or_sample_is_forgotten_as_soon_as_it_is_over() {
        let steady = tone(300.0, 9600);
        let healthy = muffled(&mut Muffle::default(), CUTOFF_HZ, &steady);
        assert_ne!(healthy, steady);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX] {
            let mut muffle = Muffle::default();
            muffled(&mut muffle, CUTOFF_HZ, &steady);
            muffled(&mut muffle, CUTOFF_HZ, &[[bad; 2]; 128]);
            let after = muffled(&mut muffle, CUTOFF_HZ, &steady);
            assert!(after[4800..].iter().zip(&healthy[4800..]).all(|(a, h)| (a[0] - h[0]).abs() < 1e-3), "sample {bad}");
            muffled(&mut muffle, bad, &steady);
            let after = muffled(&mut muffle, CUTOFF_HZ, &steady);
            assert!(after[4800..].iter().zip(&healthy[4800..]).all(|(a, h)| (a[0] - h[0]).abs() < 1e-3), "cutoff {bad}");
        }
    }

    #[test]
    fn silence_brings_the_filter_to_a_complete_rest() {
        let mut muffle = Muffle::default();
        assert_ne!(peak(&muffled(&mut muffle, CUTOFF_HZ, &tone(300.0, 4800))), 1.0);
        let quiet = muffled(&mut muffle, CUTOFF_HZ, &[[0.0; 2]; 48_000]);
        assert_eq!(quiet[24_000..], [[0.0; 2]; 24_000]);
    }
}
