//! Sounds that go on, such as tyres and wind: a band of noise whose level, pitch, width and graininess follow the game.

use crate::mix::Fader;
use crate::noise::{level_at_rate, Filter, Noise};
use crate::shot::sides;

const GRAIN_S: f64 = 0.004;
const GLIDE_S: f64 = 0.02;
const QUIETEST_GRAINS: f64 = 0.25;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayerFrame {
    pub amp: f32,
    pub hz: f32,
    pub q: f32,
    pub grain_hz: f32,
    pub pan: f32,
}

impl LayerFrame {
    pub fn read(field: impl Fn(&str) -> f32) -> LayerFrame {
        LayerFrame { amp: field("amp"), hz: field("hz"), q: field("q"), grain_hz: field("grain_hz"), pan: field("pan") }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct LayerVoice {
    faders: [Fader; 2],
    hz: f64,
    q: f64,
    grain_hz: f64,
    grain: f32,
    noise: Noise,
    filter: Filter,
}

impl LayerVoice {
    pub fn new(seed: u32) -> LayerVoice {
        LayerVoice { noise: Noise::new(seed), ..Default::default() }
    }

    pub fn add_to(&mut self, frame: &LayerFrame, out: &mut [[f32; 2]], bus: f32, rate: f64) {
        let LayerFrame { amp, hz, q, grain_hz, pan } = *frame;
        let sounds = amp > 0.0 && [amp, hz, q, grain_hz].iter().all(|x| x.is_finite());
        let asleep = self.faders.iter().all(Fader::is_silent);
        if !sounds && asleep {
            return;
        }
        let level = if sounds { amp * level_at_rate(rate) } else { 0.0 };
        for (fader, side) in self.faders.iter_mut().zip(sides(pan)) {
            fader.aim(level * side);
        }
        if asleep {
            (self.hz, self.q, self.grain, self.filter) = (hz as f64, q as f64, 0.0, Filter::default());
        } else if sounds {
            let glide = 1.0 - libm::exp(-(out.len() as f64) / (GLIDE_S * rate));
            self.hz += (hz as f64 - self.hz) * glide;
            self.q += (q as f64 - self.q) * glide;
        }
        if sounds {
            self.grain_hz = grain_hz as f64;
        }
        self.filter.tune(self.hz, self.q, rate);
        let grains = self.grain_hz > 0.0;
        let overlap = self.grain_hz * GRAIN_S / 2.0;
        let grain_level = (1.0 / (overlap * overlap + overlap / 3.0).sqrt().max(QUIETEST_GRAINS)) as f32;
        let (chance, fade) = ((self.grain_hz / rate) as f32, libm::exp(-1.0 / (GRAIN_S * rate)) as f32);
        let [left, right] = &mut self.faders;
        for o in out.iter_mut() {
            let mut x = self.noise.next();
            if grains {
                self.grain *= fade;
                let roll = self.noise.unit();
                if roll < chance {
                    self.grain += roll / chance;
                }
                x *= self.grain * grain_level;
            }
            let s = self.filter.band_and_high(x).0 * bus;
            o[0] += s * left.next();
            o[1] += s * right.next();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    const HISS: LayerFrame = LayerFrame { amp: 0.5, hz: 1500.0, q: 1.0, grain_hz: 0.0, pan: 0.0 };

    fn render(voice: &mut LayerVoice, frame: &LayerFrame, frames: usize) -> Vec<[f32; 2]> {
        let mut out = vec![[0.0; 2]; frames];
        for block in out.chunks_mut(128) {
            voice.add_to(frame, block, 1.0, RATE);
        }
        out
    }

    fn rms(out: &[[f32; 2]], side: usize) -> f32 {
        (out.iter().map(|f| f[side] * f[side]).sum::<f32>() / out.len() as f32).sqrt()
    }

    #[test]
    fn a_silent_layer_adds_nothing() {
        for frame in [LayerFrame::default(), LayerFrame { amp: 0.0, ..HISS }, LayerFrame { amp: f32::NAN, ..HISS }, LayerFrame { hz: f32::INFINITY, ..HISS }] {
            assert!(render(&mut LayerVoice::new(1), &frame, 4800).iter().all(|f| *f == [0.0; 2]), "{frame:?}");
        }
    }

    #[test]
    fn a_layer_fades_in_and_out_instead_of_stepping() {
        let mut voice = LayerVoice::new(1);
        let steady = rms(&render(&mut voice, &HISS, 48_000)[4800..], 0);
        let stopping = render(&mut voice, &LayerFrame { amp: 0.0, ..HISS }, 512);
        assert!(rms(&stopping[..32], 0) > steady * 0.4);
        assert!(rms(&stopping[224..256], 0) < steady * 0.3);
        assert!(stopping[256..].iter().all(|f| *f == [0.0; 2]));
        let starting = render(&mut voice, &HISS, 512);
        assert!(rms(&starting[..16], 0) < steady * 0.2);
    }

    #[test]
    fn a_crackling_layer_never_gets_louder_as_it_stops() {
        for grain_hz in [5.0, 20.0] {
            let gravel = LayerFrame { grain_hz, ..HISS };
            let (mut before, mut fading) = (0.0, 0.0);
            for seed in 1..400 {
                let mut voice = LayerVoice::new(seed);
                before += rms(&render(&mut voice, &gravel, 9600)[4800..], 0).powi(2);
                fading += rms(&render(&mut voice, &LayerFrame::default(), 256), 0).powi(2);
            }
            assert!(fading > 0.0 && fading < before, "{grain_hz}: {fading} after {before}");
        }
    }

    #[test]
    fn a_layer_pans_smoothly_from_side_to_side() {
        let mut voice = LayerVoice::new(1);
        let mut balance = Vec::new();
        for step in 0..=20 {
            let out = render(&mut voice, &LayerFrame { pan: step as f32 / 10.0 - 1.0, ..HISS }, 4800);
            balance.push(rms(&out[512..], 1) / (rms(&out[512..], 0) + rms(&out[512..], 1)));
        }
        assert_eq!((balance[0], balance[10], balance[20]), (0.0, 0.5, 1.0));
        assert!(balance.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn grains_crackle_at_about_the_level_of_a_steady_hiss() {
        let spiky = |grain_hz: f32| {
            let out = render(&mut LayerVoice::new(5), &LayerFrame { grain_hz, ..HISS }, 4 * 48_000);
            let peak = out.iter().fold(0.0f32, |a, f| a.max(f[0].abs()));
            (rms(&out, 0), peak / rms(&out, 0))
        };
        let (hiss, crackle) = (spiky(0.0), spiky(80.0));
        assert!((crackle.0 / hiss.0 - 1.0).abs() < 0.3, "{crackle:?} {hiss:?}");
        assert!(crackle.1 > hiss.1 * 1.5, "{crackle:?} {hiss:?}");
    }

    #[test]
    fn two_layers_never_play_the_same_noise() {
        let (a, b) = (render(&mut LayerVoice::new(1), &HISS, 48_000), render(&mut LayerVoice::new(2), &HISS, 48_000));
        let alike = a.iter().zip(&b).map(|(x, y)| x[0] * y[0]).sum::<f32>() / a.len() as f32;
        assert!(alike.abs() < rms(&a, 0) * rms(&b, 0) * 0.1);
    }

    #[test]
    fn a_layer_reads_its_fields_by_name() {
        let frame = LayerFrame::read(|name| ["amp", "hz", "q", "grain_hz", "pan"].iter().position(|n| *n == name).unwrap() as f32);
        assert_eq!(frame, LayerFrame { amp: 0.0, hz: 1.0, q: 2.0, grain_hz: 3.0, pan: 4.0 });
    }
}
