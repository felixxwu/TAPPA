//! Sounds that go on, such as tyres and wind: a band of noise whose level, pitch, width and graininess follow the game.

use crate::mix::Fader;
use crate::noise::{level_at_rate, Filter, Noise};
use crate::shot::sides;

const SHORT_RELEASE_MS: f32 = 9.2;
const SWELLS_PER_ATTACK: f64 = 3.0;
const FALLS_PER_RELEASE: f64 = std::f64::consts::LN_10;
const GLIDE_S: f64 = 0.02;
const QUIETEST_GRAINS: f64 = 0.25;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayerFrame {
    pub amp: f32,
    pub hz: f32,
    pub q: f32,
    pub grain_hz: f32,
    pub grain_attack_ms: f32,
    pub grain_release_ms: f32,
    pub pan: f32,
}

impl LayerFrame {
    pub fn read(field: impl Fn(&str) -> f32) -> LayerFrame {
        let release = field("grain_release_ms");
        LayerFrame {
            amp: field("amp"),
            hz: field("hz"),
            q: field("q"),
            grain_hz: field("grain_hz"),
            grain_attack_ms: field("grain_attack_ms"),
            grain_release_ms: if release > 0.0 { release } else { SHORT_RELEASE_MS },
            pan: field("pan"),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Grains {
    fall: f32,
    swell: f32,
    impulse: f32,
    first: f32,
    second: f32,
    level: f32,
}

impl Grains {
    fn aim(&mut self, frame: &LayerFrame, rate: f64) {
        let keep = |s: f64| if s > 0.0 { libm::exp(-1.0 / (s * rate)) as f32 } else { 0.0 };
        let swell_s = (frame.grain_attack_ms as f64 / 1000.0 / SWELLS_PER_ATTACK).max(0.0);
        let fall_s = (frame.grain_release_ms as f64 / 1000.0 / FALLS_PER_RELEASE).max(1.0 / rate);
        (self.swell, self.fall) = (keep(swell_s), keep(fall_s));
        let overlap = frame.grain_hz as f64 * fall_s / 2.0;
        let roundness = fall_s * (2.0 * fall_s + swell_s) / (2.0 * (swell_s + fall_s) * (swell_s + fall_s));
        self.level = (1.0 / (overlap * overlap + overlap / 3.0 * roundness).sqrt().max(QUIETEST_GRAINS)) as f32;
    }

    fn start(&mut self, size: f32) {
        self.impulse += size;
    }

    fn next(&mut self) -> f32 {
        self.second = self.first + (self.second - self.first) * self.swell;
        self.first = self.impulse + (self.first - self.impulse) * self.swell;
        self.impulse *= self.fall;
        self.second
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct LayerVoice {
    faders: [Fader; 2],
    hz: f64,
    q: f64,
    grains: Grains,
    chance: f32,
    noise: Noise,
    filter: Filter,
}

impl LayerVoice {
    pub fn new(seed: u32) -> LayerVoice {
        LayerVoice { noise: Noise::new(seed), ..Default::default() }
    }

    pub fn add_to(&mut self, frame: &LayerFrame, out: &mut [[f32; 2]], bus: f32, rate: f64) {
        let LayerFrame { amp, hz, q, grain_hz, grain_attack_ms, grain_release_ms, pan } = *frame;
        let sounds = amp > 0.0 && [amp, hz, q, grain_hz, grain_attack_ms, grain_release_ms].iter().all(|x| x.is_finite());
        let asleep = self.faders.iter().all(Fader::is_silent);
        if !sounds && asleep {
            return;
        }
        let level = if sounds { amp * level_at_rate(rate) } else { 0.0 };
        for (fader, side) in self.faders.iter_mut().zip(sides(pan)) {
            fader.aim(level * side);
        }
        if asleep {
            (self.hz, self.q, self.grains, self.filter) = (hz as f64, q as f64, Grains::default(), Filter::default());
        } else if sounds {
            let glide = 1.0 - libm::exp(-(out.len() as f64) / (GLIDE_S * rate));
            self.hz += (hz as f64 - self.hz) * glide;
            self.q += (q as f64 - self.q) * glide;
        }
        if sounds {
            self.chance = (grain_hz as f64 / rate) as f32;
            self.grains.aim(frame, rate);
        }
        self.filter.tune(self.hz, self.q, rate);
        let [left, right] = &mut self.faders;
        let mut grains = self.grains;
        for o in out.iter_mut() {
            let mut x = self.noise.next();
            if self.chance > 0.0 {
                let roll = self.noise.unit();
                if roll < self.chance {
                    grains.start(roll / self.chance);
                }
                x *= grains.next() * grains.level;
            }
            let s = self.filter.band_and_high(x).0 * bus;
            o[0] += s * left.next();
            o[1] += s * right.next();
        }
        self.grains = grains;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    const HISS: LayerFrame = LayerFrame { amp: 0.5, hz: 1500.0, q: 1.0, grain_hz: 0.0, grain_attack_ms: 0.0, grain_release_ms: SHORT_RELEASE_MS, pan: 0.0 };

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

    fn one_grain(frame: &LayerFrame, rate: f64) -> Vec<f64> {
        let mut grains = Grains::default();
        grains.aim(frame, rate);
        grains.start(1.0);
        (0..(rate * 0.8) as usize).map(|_| grains.next() as f64).collect()
    }

    fn largest(values: impl Iterator<Item = f64>) -> f64 {
        values.fold(0.0, |a, x| a.max(x.abs()))
    }

    #[test]
    fn a_grain_swells_and_dies_away_without_a_step_or_a_corner_in_the_times_it_is_given() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            for (attack, release) in [(5.0, 20.0), (15.0, 60.0), (30.0, 150.0)] {
                let grain = one_grain(&LayerFrame { grain_attack_ms: attack, grain_release_ms: release, ..HISS }, rate);
                let top = largest(grain.iter().copied());
                let steps: Vec<f64> = grain.windows(2).map(|w| w[1] - w[0]).collect();
                let steepest = largest(steps.iter().copied());
                let bend = largest(steps.windows(2).map(|w| w[1] - w[0]));
                assert!(grain[0] < top * 0.01 && *grain.last().unwrap() < top * 0.01, "{rate} {attack} {release}");
                assert!(steepest < top * 0.03 && bend < steepest * 0.1, "{rate} {attack} {release}: {steepest} {bend} of {top}");
                let peak = grain.iter().position(|&x| x == top).unwrap();
                let gone = grain[peak..].iter().position(|&x| x < top * 0.1).unwrap();
                let share = |frames: usize, ms: f32| frames as f64 / rate * 1000.0 / ms as f64;
                assert!((0.6..1.5).contains(&share(peak, attack)) && (0.9..1.4).contains(&share(gone, release)), "{rate} {attack} {release}: {peak} {gone}");
            }
        }
    }

    #[test]
    fn longer_grains_are_smoother_but_no_louder() {
        let heard = |grain_attack_ms: f32, grain_release_ms: f32| {
            let out = render(&mut LayerVoice::new(5), &LayerFrame { grain_hz: 200.0, grain_attack_ms, grain_release_ms, ..HISS }, 20 * 48_000);
            (rms(&out, 0), out.iter().fold(0.0f32, |a, f| a.max(f[0].abs())) / rms(&out, 0))
        };
        let (short, long) = (heard(0.0, SHORT_RELEASE_MS), heard(15.0, 60.0));
        assert!((long.0 / short.0 - 1.0).abs() < 0.1 && long.1 < short.1 * 0.85, "{short:?} {long:?}");
    }

    #[test]
    fn sparse_slow_grains_are_as_loud_as_a_steady_hiss() {
        let loudness = |grain_hz: f32| rms(&render(&mut LayerVoice::new(5), &LayerFrame { grain_hz, grain_attack_ms: 60.0, grain_release_ms: 20.0, ..HISS }, 60 * 48_000), 0);
        let (grains, hiss) = (loudness(80.0), loudness(0.0));
        assert!((grains / hiss - 1.0).abs() < 0.1, "{grains} {hiss}");
    }

    #[test]
    fn a_layer_that_starts_again_has_forgotten_its_old_grains() {
        let mut voice = LayerVoice::new(1);
        let dense = LayerFrame { grain_hz: 500.0, grain_attack_ms: 20.0, grain_release_ms: 300.0, ..HISS };
        assert!(rms(&render(&mut voice, &dense, 48_000), 0) > 0.0);
        render(&mut voice, &LayerFrame::default(), 4800);
        let nearly_none = LayerFrame { grain_hz: 0.001, ..dense };
        assert!(render(&mut voice, &nearly_none, 4800).iter().all(|f| *f == [0.0; 2]));
    }

    #[test]
    fn two_layers_never_play_the_same_noise() {
        let (a, b) = (render(&mut LayerVoice::new(1), &HISS, 48_000), render(&mut LayerVoice::new(2), &HISS, 48_000));
        let alike = a.iter().zip(&b).map(|(x, y)| x[0] * y[0]).sum::<f32>() / a.len() as f32;
        assert!(alike.abs() < rms(&a, 0) * rms(&b, 0) * 0.1);
    }

    #[test]
    fn a_layer_reads_its_fields_by_name_and_keeps_the_short_grain_when_none_is_given() {
        let names = ["amp", "hz", "q", "grain_hz", "pan", "grain_attack_ms", "grain_release_ms"];
        let frame = LayerFrame::read(|name| names.iter().position(|n| *n == name).unwrap() as f32);
        assert_eq!(frame, LayerFrame { amp: 0.0, hz: 1.0, q: 2.0, grain_hz: 3.0, pan: 4.0, grain_attack_ms: 5.0, grain_release_ms: 6.0 });
        let bare = LayerFrame::read(|_| 0.0);
        assert_eq!((bare.grain_attack_ms, bare.grain_release_ms), (0.0, SHORT_RELEASE_MS));
    }
}
