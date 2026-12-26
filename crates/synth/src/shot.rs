//! One-shot sounds: what a click, a hit or a beep is made of, and the voice that plays one.

use crate::noise::{level_at_rate, Filter, Noise};
use std::f64::consts::TAU;

pub const PARTS: usize = 6;
const SHORTEST_RELEASE_S: f32 = 0.002;
const TAIL_S: f64 = 0.002;
const MOST_VARY: f64 = 0.5;
const RETUNE_FRAMES: usize = 16;
const LATEST_START_S: f64 = 0.3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Part {
    pub delay_s: f32,
    pub length_s: f32,
    pub attack_s: f32,
    pub decay: f32,
    pub release_s: f32,
    pub slide_s: f32,
    pub tone_hz: f32,
    pub tone_end_hz: f32,
    pub tone_amp: f32,
    pub triangle: f32,
    pub noise_hz: f32,
    pub noise_end_hz: f32,
    pub noise_q: f32,
    pub noise_amp: f32,
    pub high_pass: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shot {
    pub gain: f32,
    pub vary: f32,
    pub pan: f32,
    pub priority: u8,
    pub outside: bool,
    pub parts: [Part; PARTS],
}

impl Shot {
    pub fn read(field: impl Fn(&str) -> f32) -> Shot {
        let part = |i: usize| {
            let f = |name: &str| field(&format!("parts/{i}/{name}"));
            Part {
                delay_s: f("delay_s"),
                length_s: f("length_s"),
                attack_s: f("attack_s"),
                decay: f("decay"),
                release_s: f("release_s"),
                slide_s: f("slide_s"),
                tone_hz: f("tone_hz"),
                tone_end_hz: f("tone_end_hz"),
                tone_amp: f("tone_amp"),
                triangle: f("triangle"),
                noise_hz: f("noise_hz"),
                noise_end_hz: f("noise_end_hz"),
                noise_q: f("noise_q"),
                noise_amp: f("noise_amp"),
                high_pass: f("high_pass"),
            }
        };
        Shot { gain: field("gain"), vary: field("vary"), pan: field("pan"), priority: field("priority") as u8, outside: false, parts: std::array::from_fn(part) }
    }
}

pub(crate) fn sides(pan: f32) -> [f32; 2] {
    let pan = if pan.is_nan() { 0.0 } else { pan.clamp(-1.0, 1.0) };
    [1.0 - pan.max(0.0), 1.0 + pan.min(0.0)]
}

fn finite(x: f32) -> f64 {
    if x.is_finite() {
        x as f64
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Default)]
struct Slide {
    hz: f64,
    ratio: f64,
    left: usize,
}

impl Slide {
    fn new(from: f32, to: f32, frames: usize) -> Slide {
        let (from, to) = (finite(from).max(0.0), finite(to).max(0.0));
        let slides = from > 0.0 && to > 0.0 && frames > 0;
        Slide { hz: from, ratio: if slides { libm::pow(to / from, 1.0 / frames as f64) } else { 1.0 }, left: if slides { frames } else { 0 } }
    }

    fn advance(&mut self) {
        if self.left > 0 {
            self.hz *= self.ratio;
            self.left -= 1;
        }
    }
}

#[derive(Clone, Copy, Default)]
struct PartVoice {
    rate: f64,
    wait: usize,
    at: usize,
    length: usize,
    attack: f64,
    release: f64,
    envelope: f64,
    decay: f64,
    tone: Slide,
    tone_amp: f64,
    triangle: f64,
    phase: f64,
    band: Slide,
    q: f64,
    noise_amp: f32,
    high_pass: f32,
    noise: Noise,
    filter: Filter,
}

impl PartVoice {
    fn new(p: &Part, gain: f64, rate: f64, noise: Noise) -> PartVoice {
        let frames = |s: f32| (finite(s).max(0.0) * rate).round();
        let length = frames(p.length_s) as usize;
        let slide = if p.slide_s > 0.0 { frames(p.slide_s) as usize } else { length };
        PartVoice {
            rate,
            wait: frames(p.delay_s) as usize,
            at: 0,
            length,
            attack: frames(p.attack_s),
            release: frames(if p.release_s > 0.0 { p.release_s } else { SHORTEST_RELEASE_S }),
            envelope: 1.0,
            decay: libm::exp(-finite(p.decay).max(0.0) / rate),
            tone: Slide::new(p.tone_hz, p.tone_end_hz, slide),
            tone_amp: finite(p.tone_amp) * gain,
            triangle: finite(p.triangle).clamp(0.0, 1.0),
            phase: 0.0,
            band: Slide::new(p.noise_hz, p.noise_end_hz, slide),
            q: finite(p.noise_q),
            noise_amp: (finite(p.noise_amp) * gain) as f32 * level_at_rate(rate),
            high_pass: finite(p.high_pass).clamp(0.0, 1.0) as f32,
            noise,
            filter: Filter::default(),
        }
    }

    fn is_done(&self) -> bool {
        self.at >= self.length
    }

    fn loudness(&self) -> f64 {
        if self.is_done() {
            0.0
        } else {
            self.envelope * (self.tone_amp.abs() + self.noise_amp.abs() as f64)
        }
    }

    fn tone(&mut self) -> f64 {
        let mut s = if self.triangle < 1.0 { libm::sin(TAU * self.phase) } else { 0.0 };
        if self.triangle > 0.0 {
            let shifted = if self.phase < 0.75 { self.phase + 0.25 } else { self.phase - 0.75 };
            s += (1.0 - 4.0 * (shifted - 0.5).abs() - s) * self.triangle;
        }
        self.phase += (self.tone.hz / self.rate).min(0.5);
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        self.tone.advance();
        s * self.tone_amp
    }

    fn noise(&mut self) -> f32 {
        let slides = self.band.left > 0;
        if self.at == 0 || (slides && self.at.is_multiple_of(RETUNE_FRAMES)) {
            self.filter.tune(self.band.hz, self.q, self.rate);
        }
        self.band.advance();
        if slides && self.band.left == 0 {
            self.filter.tune(self.band.hz, self.q, self.rate);
        }
        let (band, high) = self.filter.band_and_high(self.noise.next());
        (band + (high - band) * self.high_pass) * self.noise_amp
    }

    fn add_to(&mut self, out: &mut [f32]) {
        let skip = self.wait.min(out.len());
        self.wait -= skip;
        let left = self.length.saturating_sub(self.at);
        for o in out[skip..].iter_mut().take(left) {
            let mut s = 0.0;
            if self.tone_amp != 0.0 {
                s += self.tone();
            }
            if self.noise_amp != 0.0 {
                s += self.noise() as f64;
            }
            let attack = if self.attack > 0.0 { (self.at as f64 / self.attack).min(1.0) } else { 1.0 };
            let release = ((self.length - self.at) as f64 / self.release).min(1.0);
            *o += (s * self.envelope * attack * release) as f32;
            self.envelope *= self.decay;
            self.at += 1;
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ShotVoice {
    parts: [PartVoice; PARTS],
    sides: [f32; 2],
    priority: u8,
    pub outside: bool,
    started: u64,
    last: [f32; 2],
    tail: [f32; 2],
    tail_left: usize,
    tail_frames: usize,
    heard: bool,
    waited_s: f64,
}

impl ShotVoice {
    fn play(&mut self, shot: &Shot, started: u64, rate: f64, noise: &mut Noise) {
        let speed = 1.0 + finite(shot.vary).clamp(0.0, MOST_VARY) * noise.next() as f64;
        let gain = finite(shot.gain);
        let tail_frames = (TAIL_S * rate) as usize;
        *self = ShotVoice {
            parts: std::array::from_fn(|i| PartVoice::new(&shot.parts[i], gain, rate / speed, noise.split())),
            sides: sides(shot.pan),
            priority: shot.priority,
            outside: shot.outside,
            started,
            last: self.last,
            tail: self.last,
            tail_left: if self.last == [0.0; 2] { 0 } else { tail_frames },
            tail_frames,
            heard: false,
            waited_s: 0.0,
        };
    }

    fn is_free(&self) -> bool {
        self.tail_left == 0 && self.parts.iter().all(PartVoice::is_done)
    }

    fn loudness(&self) -> f64 {
        self.parts.iter().map(PartVoice::loudness).sum::<f64>() * self.sides[0].max(self.sides[1]) as f64
    }

    pub fn wait(&mut self, seconds: f64) {
        self.waited_s += seconds;
        if !self.heard && self.waited_s > LATEST_START_S {
            self.parts = Default::default();
        }
    }

    pub fn add_to(&mut self, out: &mut [[f32; 2]], mono: &mut [f32], bus: f32) {
        if self.is_free() {
            return;
        }
        self.heard = true;
        let mono = &mut mono[..out.len()];
        mono.fill(0.0);
        for p in self.parts.iter_mut().filter(|p| !p.is_done()) {
            p.add_to(mono);
        }
        for (o, s) in out.iter_mut().zip(mono) {
            let fade = if self.tail_left > 0 { self.tail_left as f32 / (self.tail_frames + 1) as f32 } else { 0.0 };
            self.tail_left = self.tail_left.saturating_sub(1);
            self.last = std::array::from_fn(|c| *s * self.sides[c] + self.tail[c] * fade);
            o[0] += self.last[0] * bus;
            o[1] += self.last[1] * bus;
        }
        if self.is_free() {
            self.last = [0.0; 2];
        }
    }
}

pub(crate) fn start(voices: &mut [ShotVoice], shot: &Shot, started: u64, rate: f64, noise: &mut Noise) {
    let free = voices.iter().position(ShotVoice::is_free);
    let slot = free.or_else(|| {
        let least = |a: &ShotVoice, b: &ShotVoice| a.priority.cmp(&b.priority).then(a.loudness().total_cmp(&b.loudness())).then(a.started.cmp(&b.started));
        (0..voices.len()).min_by(|&a, &b| least(&voices[a], &voices[b])).filter(|&i| voices[i].priority <= shot.priority)
    });
    if let Some(i) = slot {
        voices[i].play(shot, started, rate, noise);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    fn tone(hz: f32, amp: f32, length_s: f32) -> Part {
        Part { tone_hz: hz, tone_amp: amp, length_s, ..Default::default() }
    }

    fn shot(parts: &[Part]) -> Shot {
        let mut s = Shot { gain: 1.0, ..Default::default() };
        s.parts[..parts.len()].copy_from_slice(parts);
        s
    }

    fn play_with(shot: &Shot, rate: f64, seed: u32, frames: usize) -> Vec<[f32; 2]> {
        let mut voices = [ShotVoice::default()];
        start(&mut voices, shot, 0, rate, &mut Noise::new(seed));
        let mut out = vec![[0.0; 2]; frames];
        let mut mono = [0.0; 128];
        for block in out.chunks_mut(128) {
            voices[0].add_to(block, &mut mono, 1.0);
        }
        out
    }

    fn play(shot: &Shot) -> Vec<[f32; 2]> {
        play_with(shot, RATE, 1, 9600)
    }

    fn cycles(out: &[[f32; 2]]) -> usize {
        out.windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count()
    }

    fn rms(out: &[[f32; 2]]) -> f32 {
        (out.iter().map(|f| f[0] * f[0]).sum::<f32>() / out.len() as f32).sqrt()
    }

    #[test]
    fn a_shot_ends_when_its_length_says_without_a_jump() {
        let out = play(&shot(&[tone(1010.0, 1.0, 0.05)]));
        assert!(rms(&out[..2000]) > 0.5);
        let end = out.iter().rposition(|f| f[0] != 0.0).unwrap();
        assert!((2350..2400).contains(&end), "{end}");
        assert!(out[end][0].abs() < 0.02);
        let jump = |v: &[[f32; 2]]| v.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        assert!(jump(&out[2200..]) <= jump(&out[..2200]) * 1.01);
    }

    #[test]
    fn a_shot_in_the_centre_is_equal_on_both_sides_and_a_full_pan_leaves_one_silent() {
        let beep = shot(&[tone(500.0, 1.0, 0.1)]);
        let centre = play(&beep);
        assert!(centre.iter().all(|f| f[0] == f[1]));
        let right = play(&Shot { pan: 1.0, ..beep });
        assert!(right.iter().zip(&centre).all(|(p, c)| p[0] == 0.0 && p[1] == c[1]));
        let left = play(&Shot { pan: -1.0, ..beep });
        assert!(left.iter().zip(&centre).all(|(p, c)| p[1] == 0.0 && p[0] == c[0]));
    }

    #[test]
    fn a_delayed_part_makes_a_second_hit_after_a_gap() {
        let out = play(&shot(&[tone(900.0, 1.0, 0.02), Part { delay_s: 0.06, ..tone(300.0, 1.0, 0.03) }]));
        assert!(rms(&out[..900]) > 0.3);
        assert!(out[970..2870].iter().all(|f| f[0] == 0.0));
        assert!(rms(&out[2900..4200]) > 0.3);
    }

    #[test]
    fn a_tone_slides_to_its_end_pitch_and_stays_there() {
        let out = play(&shot(&[Part { tone_end_hz: 2000.0, slide_s: 0.05, ..tone(500.0, 1.0, 0.2) }]));
        assert!((8..=10).contains(&cycles(&out[..720])), "{}", cycles(&out[..720]));
        assert!((198..=202).contains(&cycles(&out[2880..7680])), "{}", cycles(&out[2880..7680]));
    }

    #[test]
    fn filtered_noise_sits_around_its_pitch_and_slides() {
        let hiss = |hz: f32, end: f32| Part { noise_hz: hz, noise_end_hz: end, noise_q: 20.0, noise_amp: 1.0, length_s: 0.2, ..Default::default() };
        let near = |n: usize, hz: f64, frames: usize| (n as f64 - hz * frames as f64 / RATE).abs() < hz * frames as f64 / RATE * 0.2;
        let steady = play(&shot(&[hiss(2000.0, 0.0)]));
        assert!(near(cycles(&steady[..9500]), 2000.0, 9500), "{}", cycles(&steady));
        let sliding = play(&shot(&[hiss(500.0, 4000.0)]));
        assert!(cycles(&sliding[7000..9000]) > 3 * cycles(&sliding[..2000]));
    }

    #[test]
    fn noise_reaches_the_end_of_a_slide_however_short() {
        let hiss = |hz: f32, end: f32, slide_s: f32| Part { noise_hz: hz, noise_end_hz: end, slide_s, noise_q: 2.0, noise_amp: 1.0, length_s: 0.2, ..Default::default() };
        let steady = play(&shot(&[hiss(4000.0, 0.0, 0.0)]));
        for slide_s in [0.0002, 0.004, 0.0101] {
            let slid = play(&shot(&[hiss(500.0, 4000.0, slide_s)]));
            assert!(steady[4800..].iter().zip(&slid[4800..]).all(|(a, b)| (a[0] - b[0]).abs() < 1e-4), "{slide_s}");
        }
    }

    #[test]
    fn high_passed_noise_is_brighter_than_its_band() {
        let part = Part { noise_hz: 3000.0, noise_q: 0.7, noise_amp: 1.0, length_s: 0.2, ..Default::default() };
        let high = play(&shot(&[Part { high_pass: 1.0, ..part }]));
        assert!(cycles(&high) > cycles(&play(&shot(&[part]))) * 5 / 4);
    }

    #[test]
    fn noise_is_as_loud_on_a_faster_device() {
        let hiss = shot(&[Part { noise_hz: 1000.0, noise_q: 1.0, noise_amp: 1.0, length_s: 1.0, ..Default::default() }]);
        let level = |rate: f64| rms(&play_with(&hiss, rate, 3, (rate * 0.9) as usize));
        assert!((level(96_000.0) / level(48_000.0) - 1.0).abs() < 0.1);
    }

    #[test]
    fn a_varied_shot_changes_pitch_from_hit_to_hit_within_its_share() {
        let click = Shot { vary: 0.1, ..shot(&[tone(1000.0, 1.0, 0.18)]) };
        let heard: Vec<usize> = (1..20).map(|seed| cycles(&play_with(&click, RATE, seed, 7200))).collect();
        assert!(heard.iter().all(|n| (134..=166).contains(n)), "{heard:?}");
        assert!(heard.iter().max().unwrap() - heard.iter().min().unwrap() > 10, "{heard:?}");
    }

    fn full(level: impl Fn(usize) -> (u8, f32)) -> Vec<ShotVoice> {
        let mut voices = vec![ShotVoice::default(); 4];
        let mut noise = Noise::new(1);
        for i in 0..4 {
            let (priority, amp) = level(i);
            start(&mut voices, &Shot { priority, ..shot(&[tone(700.0 + 130.0 * i as f32, amp, 1.0)]) }, i as u64, RATE, &mut noise);
        }
        voices
    }

    fn replaced(voices: &mut [ShotVoice], priority: u8) -> Option<usize> {
        start(voices, &Shot { priority, ..shot(&[tone(300.0, 1.0, 1.0)]) }, 99, RATE, &mut Noise::new(1));
        voices.iter().position(|v| v.started == 99)
    }

    #[test]
    fn a_new_shot_replaces_the_quietest_of_the_least_important() {
        let mut voices = full(|i| [(2, 0.1), (1, 0.5), (1, 0.3), (1, 0.9)][i]);
        assert_eq!(replaced(&mut voices, 1), Some(2));
    }

    #[test]
    fn equally_loud_shots_give_way_oldest_first() {
        let mut voices = full(|_| (1, 0.5));
        voices.rotate_left(2);
        assert_eq!(replaced(&mut voices, 1), Some(2));
    }

    #[test]
    fn a_shot_every_voice_outranks_is_dropped() {
        assert_eq!(replaced(&mut full(|_| (2, 0.01)), 1), None);
    }

    #[test]
    fn a_replaced_shot_fades_instead_of_clicking() {
        let mut voices = [ShotVoice::default()];
        let mut noise = Noise::new(1);
        start(&mut voices, &shot(&[tone(200.0, 1.0, 1.0)]), 0, RATE, &mut noise);
        let (mut out, mut mono) = ([[0.0; 2]; 300], [0.0; 300]);
        voices[0].add_to(&mut out, &mut mono, 1.0);
        let before = out[299][0];
        assert!(before.abs() > 0.9);
        start(&mut voices, &shot(&[tone(200.0, 0.0, 1.0)]), 1, RATE, &mut noise);
        let mut out = [[0.0; 2]; 300];
        voices[0].add_to(&mut out, &mut mono, 1.0);
        assert!((out[0][0] - before).abs() < 0.03);
        assert!(out.windows(2).all(|w| (w[1][0] - w[0][0]).abs() < 0.03));
        assert_eq!(out[200][0], 0.0);
    }

    #[test]
    fn a_shot_with_bad_numbers_never_makes_a_bad_sample() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 1e30] {
            let ok = Part { noise_hz: 900.0, noise_q: 1.0, noise_amp: 1.0, ..tone(500.0, 1.0, 0.05) };
            let mut shots = vec![Shot { gain: bad, ..shot(&[ok]) }, Shot { pan: bad, vary: bad, ..shot(&[ok]) }];
            shots.push(shot(&[Part { tone_hz: bad, tone_end_hz: bad, noise_hz: bad, noise_end_hz: bad, noise_q: bad, ..ok }]));
            shots.push(shot(&[Part { delay_s: bad, attack_s: bad, decay: bad, release_s: bad, slide_s: bad, ..ok }]));
            for s in shots {
                assert!(play(&s).iter().flatten().all(|x| x.is_finite()), "{s:?}");
            }
        }
    }

    #[test]
    fn a_shot_reads_its_own_fields_and_each_part_by_number() {
        let read = Shot::read(|name| match name {
            "gain" => 0.5,
            "priority" => 2.0,
            "parts/0/tone_hz" => 440.0,
            "parts/5/noise_q" => 1.5,
            _ => 0.0,
        });
        let mut want = Shot { gain: 0.5, priority: 2, ..Default::default() };
        want.parts[0].tone_hz = 440.0;
        want.parts[5].noise_q = 1.5;
        assert_eq!(read, want);
    }
}
