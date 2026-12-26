//! White noise that never audibly repeats, and the band filter that gives it a pitch, for shots and layers.

use std::f64::consts::PI;

const LEVEL_RATE_HZ: f64 = 48_000.0;
const LOWEST_HZ: f64 = 10.0;
const HIGHEST_SHARE_OF_RATE: f64 = 0.45;
const LOWEST_Q: f64 = 0.1;
const INAUDIBLE: f32 = 1e-15;

#[derive(Clone, Copy)]
pub(crate) struct Noise(u32);

impl Default for Noise {
    fn default() -> Noise {
        Noise::new(0)
    }
}

impl Noise {
    pub fn new(seed: u32) -> Noise {
        Noise(seed.wrapping_mul(0x9e37_79b9).max(1))
    }

    fn bits(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    pub fn next(&mut self) -> f32 {
        self.bits() as i32 as f32 / (1u32 << 31) as f32
    }

    pub fn unit(&mut self) -> f32 {
        (self.next() + 1.0) * 0.5
    }

    pub fn split(&mut self) -> Noise {
        Noise::new(self.bits())
    }
}

pub(crate) fn level_at_rate(rate: f64) -> f32 {
    (rate / LEVEL_RATE_HZ).sqrt() as f32
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Filter {
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
    ic1: f32,
    ic2: f32,
}

impl Filter {
    pub fn tune(&mut self, hz: f64, q: f64, rate: f64) {
        let g = libm::tan(PI * (hz / rate).min(HIGHEST_SHARE_OF_RATE).max(LOWEST_HZ / rate));
        let k = 1.0 / q.max(LOWEST_Q);
        let a1 = 1.0 / (1.0 + g * (g + k));
        (self.a1, self.a2, self.a3, self.k) = (a1 as f32, (g * a1) as f32, (g * g * a1) as f32, k as f32);
    }

    pub fn settle(&mut self) {
        for state in [&mut self.ic1, &mut self.ic2] {
            if state.abs() < INAUDIBLE {
                *state = 0.0;
            }
        }
    }

    pub fn width(&self) -> f32 {
        self.k
    }

    pub fn band_and_high(&mut self, x: f32) -> (f32, f32) {
        let (band, low) = self.band_and_low(x);
        (self.k * band, x - self.k * band - low)
    }

    pub fn band_and_low(&mut self, x: f32) -> (f32, f32) {
        let v3 = x - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v1, v2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_does_not_repeat_within_several_seconds() {
        let mut noise = Noise::new(1);
        let heard: Vec<u32> = (0..10 * 48_000).map(|_| noise.next().to_bits()).collect();
        let start = &heard[..8];
        assert!(heard.windows(8).skip(1).all(|w| w != start));
        let table = crate::NOISE_TABLE_SIZE;
        let same = heard.iter().zip(&heard[table..]).filter(|(a, b)| a == b).count();
        assert!(same < 10, "{same} samples match one engine noise table later");
    }

    #[test]
    fn noise_is_centred_and_within_range() {
        let mut noise = Noise::new(7);
        let v: Vec<f32> = (0..100_000).map(|_| noise.next()).collect();
        assert!(v.iter().all(|x| x.abs() <= 1.0));
        assert!((v.iter().sum::<f32>() / v.len() as f32).abs() < 0.01);
    }

    #[test]
    fn a_band_passes_its_own_pitch_and_turns_others_down() {
        let level = |hz: f64| {
            let mut f = Filter::default();
            f.tune(1000.0, 4.0, 48_000.0);
            let out: Vec<f32> = (0..9600).map(|i| f.band_and_high((std::f64::consts::TAU * hz * i as f64 / 48_000.0).sin() as f32).0).collect();
            out[4800..].iter().fold(0.0f32, |a, x| a.max(x.abs()))
        };
        assert!((level(1000.0) - 1.0).abs() < 0.02);
        assert!(level(250.0) < 0.2 && level(4000.0) < 0.2);
    }
}
