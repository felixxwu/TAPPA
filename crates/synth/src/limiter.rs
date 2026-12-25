//! The last step of the mix: turns the whole mix down smoothly when it would overload, and leaves it alone otherwise.

const CEILING: f64 = 1.0;
const RELEASE_S: f64 = 0.15;
const CLOSE_ENOUGH: f64 = 0.9999;

pub(crate) struct Limiter {
    gain: f64,
    release: f64,
}

impl Limiter {
    pub fn new(rate: f64) -> Limiter {
        Limiter { gain: 1.0, release: 1.0 - libm::exp(-1.0 / (RELEASE_S * rate)) }
    }

    pub fn limit(&mut self, [l, r]: [f32; 2]) -> [f32; 2] {
        let peak = l.abs().max(r.abs()) as f64;
        if self.gain < 1.0 {
            self.gain += (1.0 - self.gain) * self.release;
            if self.gain > CLOSE_ENOUGH {
                self.gain = 1.0;
            }
        }
        if peak * self.gain > CEILING {
            self.gain = CEILING / peak;
        }
        if self.gain == 1.0 {
            return [l, r];
        }
        [l, r].map(|x| (x as f64 * self.gain) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    fn tone(amp: f32, n: usize) -> Vec<[f32; 2]> {
        (0..n).map(|i| [amp * (i as f32 * 0.05).sin(), amp * 0.5 * (i as f32 * 0.031).sin()]).collect()
    }

    fn limited(input: &[[f32; 2]]) -> Vec<[f32; 2]> {
        let mut limiter = Limiter::new(RATE);
        input.iter().map(|f| limiter.limit(*f)).collect()
    }

    #[test]
    fn a_mix_below_the_ceiling_is_left_exactly_as_it_was() {
        let quiet = tone(1.0, 48_000);
        assert_eq!(limited(&quiet), quiet);
    }

    #[test]
    fn a_loud_mix_is_turned_down_instead_of_clipped() {
        let loud = tone(4.0, 48_000);
        let out = limited(&loud);
        assert!(out.iter().flatten().all(|x| x.abs() <= 1.0));
        let flat = out[4800..].windows(2).filter(|w| w[0][0].abs() > 0.999 && w[1][0].abs() > 0.999).count();
        let clipped = loud[4800..].windows(2).filter(|w| w[0][0].abs() > 1.0 && w[1][0].abs() > 1.0).count();
        assert!(flat * 10 < clipped, "{flat} samples stuck at the ceiling, clipping would have {clipped}");
    }

    #[test]
    fn both_sides_are_turned_down_together() {
        for ([l, r], [a, b]) in tone(4.0, 4800).into_iter().zip(limited(&tone(4.0, 4800))) {
            assert!((l * b - r * a).abs() < 1e-5);
        }
    }

    #[test]
    fn after_a_loud_moment_the_mix_comes_all_the_way_back() {
        let mut input = tone(4.0, 100);
        let quiet = tone(0.5, 3 * 48_000);
        input.extend(&quiet);
        let out = limited(&input);
        assert!(out[110][0].abs() < quiet[10][0].abs() * 0.5);
        assert_eq!(out[100 + 2 * 48_000..], quiet[2 * 48_000..]);
    }

    #[test]
    fn an_infinite_or_bad_sample_does_not_silence_what_follows() {
        let mut input = vec![[f32::INFINITY, 0.0], [f32::NAN, f32::NAN]];
        input.extend(tone(0.5, 48_000));
        assert!(limited(&input)[24_000..].iter().any(|f| f[0].abs() > 0.4));
    }
}
