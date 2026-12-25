//! Sounds that go on, such as tyres and wind: a band of noise whose level, pitch, width and graininess follow the game.

use crate::mix::Fader;
use crate::noise::{level_at_rate, Filter, Noise};
use crate::shot::sides;

const SHORT_RELEASE_MS: f32 = 9.2;
const SWELLS_PER_ATTACK: f64 = 3.0;
const FALLS_PER_RELEASE: f64 = std::f64::consts::LN_10;
const GLIDE_S: f64 = 0.02;
const QUIETEST_GRAINS: f64 = 0.25;
const MOST_PEAK_DB: f64 = 24.0;
const PEAK_GONE_DB: f64 = 0.01;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Peak {
    pub hz: f32,
    pub db: f32,
    pub q: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayerFrame {
    pub amp: f32,
    pub hz: f32,
    pub q: f32,
    pub grain_hz: f32,
    pub grain_attack_ms: f32,
    pub grain_release_ms: f32,
    pub pan: f32,
    pub peaks: [Peak; 2],
}

impl Peak {
    fn read(field: &impl Fn(&str) -> f32, [hz, db, q]: [&str; 3]) -> Peak {
        let q = field(q);
        Peak { hz: field(hz), db: field(db), q: if q > 0.0 { q } else { 1.0 } }
    }

    fn blend(parts: impl Iterator<Item = (Peak, f32)>) -> Peak {
        let (mut db, mut pull, mut hz, mut q) = (0.0, 0.0, 0.0, 0.0);
        for (peak, share) in parts {
            let strength = peak.db.abs() * share;
            db += peak.db * share;
            pull += strength;
            hz += peak.hz * strength;
            q += peak.q * strength;
        }
        if pull == 0.0 {
            return Peak::default();
        }
        Peak { hz: hz / pull, db, q: q / pull }
    }
}

impl LayerFrame {
    pub fn blend_peaks(parts: impl Iterator<Item = (LayerFrame, f32)> + Clone) -> [Peak; 2] {
        std::array::from_fn(|i| Peak::blend(parts.clone().map(|(layer, share)| (layer.peaks[i], share))))
    }

    pub fn is_finite(&self) -> bool {
        let LayerFrame { amp, hz, q, grain_hz, grain_attack_ms, grain_release_ms, pan, peaks } = *self;
        let peaks_finite = peaks.iter().all(|p| p.hz.is_finite() && p.db.is_finite() && p.q.is_finite());
        peaks_finite && [amp, hz, q, grain_hz, grain_attack_ms, grain_release_ms, pan].iter().all(|x| x.is_finite())
    }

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
            peaks: [["peak1_hz", "peak1_db", "peak1_q"], ["peak2_hz", "peak2_db", "peak2_q"]].map(|names| Peak::read(&field, names)),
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
struct Bell {
    hz: f64,
    q: f64,
    db: f64,
    gain: f32,
    step: f32,
    filter: Filter,
}

impl Bell {
    fn new(peak: &Peak, rate: f64) -> Bell {
        let db = (peak.db as f64).clamp(-MOST_PEAK_DB, MOST_PEAK_DB);
        let mut bell = Bell { hz: peak.hz as f64, q: peak.q as f64, db, ..Default::default() };
        bell.gain = bell.tune(rate);
        bell
    }

    fn aim(&mut self, peak: &Peak, glide: f64, frames: usize, rate: f64) {
        let target = Bell::new(peak, rate);
        if self.db == 0.0 {
            *self = Bell { db: 0.0, gain: 0.0, ..target };
        } else if target.db != 0.0 {
            self.hz += (target.hz - self.hz) * glide;
            self.q += (target.q - self.q) * glide;
        }
        self.db += (target.db - self.db) * glide;
        if target.db == 0.0 && self.db.abs() < PEAK_GONE_DB {
            self.db = 0.0;
        }
        self.step = (self.tune(rate) - self.gain) / frames.max(1) as f32;
    }

    fn tune(&mut self, rate: f64) -> f32 {
        if self.db == 0.0 {
            return 0.0;
        }
        let half = libm::pow(10.0, self.db / 40.0);
        self.filter.tune(self.hz, self.q * half, rate);
        (half * half - 1.0) as f32 * self.filter.width()
    }

    fn sounds(&self) -> bool {
        self.gain != 0.0 || self.step != 0.0
    }

    fn next(&mut self, x: f32) -> f32 {
        self.gain += self.step;
        x + self.gain * self.filter.band_and_low(x).0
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
    bells: [Bell; 2],
}

impl LayerVoice {
    pub fn new(seed: u32) -> LayerVoice {
        LayerVoice { noise: Noise::new(seed), ..Default::default() }
    }

    pub fn add_to(&mut self, frame: &LayerFrame, out: &mut [[f32; 2]], bus: f32, rate: f64) {
        let LayerFrame { amp, hz, q, grain_hz, pan, .. } = *frame;
        let sounds = amp > 0.0 && frame.is_finite();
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
            self.bells = frame.peaks.map(|peak| Bell::new(&peak, rate));
        } else if sounds {
            let glide = 1.0 - libm::exp(-(out.len() as f64) / (GLIDE_S * rate));
            self.hz += (hz as f64 - self.hz) * glide;
            self.q += (q as f64 - self.q) * glide;
            for (bell, peak) in self.bells.iter_mut().zip(&frame.peaks) {
                bell.aim(peak, glide, out.len(), rate);
            }
        } else {
            self.bells.iter_mut().for_each(|bell| bell.step = 0.0);
        }
        if sounds {
            self.chance = (grain_hz as f64 / rate) as f32;
            self.grains.aim(frame, rate);
        }
        self.filter.tune(self.hz, self.q, rate);
        if self.bells.iter().any(Bell::sounds) {
            self.fill::<true>(out, bus);
        } else {
            self.fill::<false>(out, bus);
        }
    }

    fn fill<const PEAKS: bool>(&mut self, out: &mut [[f32; 2]], bus: f32) {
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
            x = self.filter.band_and_high(x).0;
            if PEAKS {
                for bell in self.bells.iter_mut().filter(|bell| bell.sounds()) {
                    x = bell.next(x);
                }
            }
            let s = x * bus;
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
    const HISS: LayerFrame = LayerFrame { amp: 0.5, hz: 1500.0, q: 1.0, grain_hz: 0.0, grain_attack_ms: 0.0, grain_release_ms: SHORT_RELEASE_MS, pan: 0.0, peaks: [NO_PEAK; 2] };
    const NO_PEAK: Peak = Peak { hz: 0.0, db: 0.0, q: 0.0 };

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

    fn through(bell: &mut Bell, hz: f64, rate: f64, frames: usize, peak: Option<&Peak>) -> Vec<f64> {
        let mut out = Vec::new();
        for start in (0..frames).step_by(128) {
            if let Some(peak) = peak {
                bell.aim(peak, 1.0 - (-128.0 / (GLIDE_S * rate)).exp(), 128, rate);
            }
            out.extend((start..start + 128).map(|i| {
                let x = (std::f64::consts::TAU * hz * i as f64 / rate).sin();
                (if bell.sounds() { bell.next(x as f32) } else { x as f32 }) as f64
            }));
        }
        out
    }

    #[test]
    fn a_peak_boosts_its_centre_by_its_decibels_and_leaves_far_off_pitches_alone() {
        for rate in [44_100.0, 48_000.0] {
            for (hz, db, q) in [(700.0, 12.0, 1.0), (1500.0, 6.0, 0.7), (3000.0, -9.0, 2.0)] {
                let level = |pitch: f64| {
                    let mut bell = Bell::new(&Peak { hz, db, q }, rate);
                    20.0 * largest(through(&mut bell, pitch, rate, 24_000, None).into_iter().skip(12_000)).log10()
                };
                let (centre, far) = (level(hz as f64), level(hz as f64 / 30.0));
                assert!((centre - db as f64).abs() < 0.1 && far.abs() < 0.3, "{rate} {hz} {db}: {centre} {far}");
            }
        }
    }

    #[test]
    fn a_peak_of_nothing_leaves_the_sound_identical() {
        let with = |peaks| render(&mut LayerVoice::new(3), &LayerFrame { peaks, ..HISS }, 9600);
        assert_eq!(with([Peak { hz: 1000.0, db: 0.0, q: 3.0 }, Peak { hz: 90.0, db: 0.0, q: 0.5 }]), with([NO_PEAK; 2]));
        assert_ne!(with([NO_PEAK, Peak { hz: 1000.0, db: 6.0, q: 1.0 }]), with([NO_PEAK; 2]));
    }

    #[test]
    fn extreme_peaks_stay_bounded_and_broken_ones_are_silent() {
        for hz in [-50.0, 0.0, 23_999.0, 1e9] {
            for db in [-1e6, 1e6] {
                for q in [-1.0, 0.0, 1e9] {
                    let wild = LayerFrame { peaks: [Peak { hz, db, q }; 2], ..HISS };
                    let mut voice = LayerVoice::new(1);
                    for frame in [&wild, &HISS, &wild] {
                        assert!(render(&mut voice, frame, 24_000).iter().flatten().all(|x| x.abs() < 300.0), "{hz} {db} {q}");
                    }
                }
            }
        }
        for broken in [Peak { hz: f32::NAN, ..NO_PEAK }, Peak { db: f32::INFINITY, ..NO_PEAK }, Peak { q: f32::NAN, ..NO_PEAK }] {
            assert!(render(&mut LayerVoice::new(1), &LayerFrame { peaks: [NO_PEAK, broken], ..HISS }, 4800).iter().all(|f| *f == [0.0; 2]));
        }
    }

    #[test]
    fn a_peak_comes_moves_and_goes_without_a_click() {
        let sharpest = |sound: &[f64]| largest(sound.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]));
        let (low, high) = (Peak { hz: 500.0, db: 12.0, q: 1.0 }, Peak { hz: 1300.0, db: 12.0, q: 2.0 });
        let mut bell = Bell::default();
        let steps: Vec<_> = [&NO_PEAK, &low, &high, &low, &NO_PEAK].map(|peak| through(&mut bell, 500.0, RATE, 48_000, Some(peak))).concat();
        let settled = sharpest(&steps[86_400..96_000]);
        assert!(settled > 3.9 * sharpest(&steps[..48_000]) && sharpest(&steps) < settled * 1.5, "{settled} {}", sharpest(&steps));
        assert!(!bell.sounds());
    }

    #[test]
    fn a_peak_that_returns_after_going_flat_starts_from_nothing() {
        let peak = Peak { hz: 500.0, db: 12.0, q: 1.0 };
        let mut used = Bell::default();
        through(&mut used, 500.0, RATE, 48_000, Some(&peak));
        through(&mut used, 500.0, RATE, 48_000, Some(&NO_PEAK));
        assert_eq!(through(&mut used, 500.0, RATE, 4800, Some(&peak)), through(&mut Bell::default(), 500.0, RATE, 4800, Some(&peak)));
    }

    #[test]
    fn a_layer_that_starts_again_has_its_new_peak_at_once() {
        let with = |hz| LayerFrame { peaks: [Peak { hz, db: 24.0, q: 1.0 }, NO_PEAK], ..HISS };
        let mut voice = LayerVoice::new(1);
        render(&mut voice, &with(300.0), 4800);
        render(&mut voice, &LayerFrame::default(), 4800);
        let mut fresh = LayerVoice { noise: voice.noise, ..Default::default() };
        assert_eq!(render(&mut voice, &with(3000.0), 4800), render(&mut fresh, &with(3000.0), 4800));
    }

    #[test]
    fn a_layer_stopped_while_a_peak_grows_fades_without_growing_it_further() {
        let mut voice = LayerVoice::new(1);
        render(&mut voice, &HISS, 4800);
        render(&mut voice, &LayerFrame { peaks: [Peak { hz: 1500.0, db: 24.0, q: 1.0 }, NO_PEAK], ..HISS }, 128);
        let stopped_at = voice.bells[0].gain;
        render(&mut voice, &LayerFrame::default(), 128);
        assert!(stopped_at > 0.0 && voice.bells[0].gain == stopped_at, "{stopped_at} {}", voice.bells[0].gain);
    }

    #[test]
    fn peaks_blend_by_share_and_a_layer_without_one_does_not_move_it() {
        let with = |hz: f32, db: f32| LayerFrame { peaks: [Peak { hz, db, q: 1.0 }, NO_PEAK], ..HISS };
        let first = |parts: [(LayerFrame, f32); 2]| LayerFrame::blend_peaks(parts.into_iter())[0];
        assert_eq!(first([(with(800.0, 8.0), 0.25), (HISS, 0.75)]), Peak { hz: 800.0, db: 2.0, q: 1.0 });
        assert_eq!(first([(with(800.0, 8.0), 0.5), (with(400.0, 8.0), 0.5)]), Peak { hz: 600.0, db: 8.0, q: 1.0 });
        assert_eq!(first([(HISS, 0.5), (HISS, 0.5)]), NO_PEAK);
        let across: Vec<Peak> = (0..=1000).map(|i| i as f32 / 1000.0).map(|s| first([(with(800.0, 9.0), 1.0 - s), (with(400.0, 3.0), s)])).collect();
        assert!(across.windows(2).all(|w| (w[1].hz - w[0].hz).abs() < 2.0 && (w[1].db - w[0].db).abs() < 0.01));
    }

    #[test]
    fn two_layers_never_play_the_same_noise() {
        let (a, b) = (render(&mut LayerVoice::new(1), &HISS, 48_000), render(&mut LayerVoice::new(2), &HISS, 48_000));
        let alike = a.iter().zip(&b).map(|(x, y)| x[0] * y[0]).sum::<f32>() / a.len() as f32;
        assert!(alike.abs() < rms(&a, 0) * rms(&b, 0) * 0.1);
    }

    #[test]
    fn a_layer_reads_its_fields_by_name_and_keeps_the_short_grain_when_none_is_given() {
        let names = ["amp", "hz", "q", "grain_hz", "pan", "grain_attack_ms", "grain_release_ms", "peak1_hz", "peak1_db", "peak1_q", "peak2_hz", "peak2_db", "peak2_q"];
        let frame = LayerFrame::read(|name| names.iter().position(|n| *n == name).unwrap() as f32);
        assert_eq!(frame, LayerFrame { amp: 0.0, hz: 1.0, q: 2.0, grain_hz: 3.0, pan: 4.0, grain_attack_ms: 5.0, grain_release_ms: 6.0, peaks: [Peak { hz: 7.0, db: 8.0, q: 9.0 }, Peak { hz: 10.0, db: 11.0, q: 12.0 }] });
        let bare = LayerFrame::read(|_| 0.0);
        assert_eq!((bare.grain_attack_ms, bare.grain_release_ms), (0.0, SHORT_RELEASE_MS));
    }
}
