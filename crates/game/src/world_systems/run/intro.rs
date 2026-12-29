//! The camera flight that introduces a run's first speed trap stage: one unbroken move along the road past three neighbouring cameras.

use gdcompat::Vec3;

const SHOWN: usize = 3;
const LEAD_M: f32 = 45.0;
const SHORT_M: f32 = 9.0;
const AIM_M: f32 = 26.0;
const BLUR_M: f32 = 8.0;
const BLUR_TAPS: i32 = 4;

#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub height_m: f32,
    pub slow_mps: f32,
    pub lead_s: f32,
    pub leg_s: f32,
    pub hold_s: f32,
}

#[derive(Clone, Copy, Debug)]
struct Key {
    t: f32,
    s: f32,
    v: f32,
}

#[derive(Clone, Debug)]
pub struct Flight {
    line: Vec<Vec3>,
    cum: Vec<f32>,
    keys: Vec<Key>,
    stops: Vec<usize>,
    height_m: f32,
    hold_s: f32,
    pub t: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Showing {
    pub trap: usize,
    pub deal: bool,
}

impl Flight {
    pub fn new(line: Vec<Vec3>, traps: &[usize], pace: Pace) -> Option<Flight> {
        if line.len() < 2 || traps.is_empty() {
            return None;
        }
        let mut cum = vec![0.0];
        for w in line.windows(2) {
            cum.push(cum[cum.len() - 1] + (w[1] - w[0]).length());
        }
        let at = |i: usize| cum[traps[i].min(cum.len() - 1)];
        let shown = SHOWN.min(traps.len());
        let first = (0..=traps.len() - shown).min_by(|&a, &b| (at(a + shown - 1) - at(a)).total_cmp(&(at(b + shown - 1) - at(b))))?;
        let mut keys = vec![Key { t: 0.0, s: at(first) - SHORT_M - LEAD_M, v: pace.slow_mps }];
        for n in 0..shown {
            let last = keys[n];
            let s = (at(first + n) - SHORT_M).max(last.s + 1.0);
            let t = last.t + if n == 0 { pace.lead_s } else { pace.leg_s };
            keys.push(Key { t, s, v: if n + 1 == shown { 0.0 } else { pace.slow_mps } });
        }
        for i in 1..keys.len() {
            let mean = (keys[i].s - keys[i - 1].s) / (keys[i].t - keys[i - 1].t);
            keys[i - 1].v = keys[i - 1].v.min(2.0 * mean);
            keys[i].v = keys[i].v.min(2.0 * mean);
        }
        Some(Flight { line, cum, keys, stops: (first..first + shown).collect(), height_m: pace.height_m, hold_s: pace.hold_s, t: 0.0 })
    }

    fn along(&self) -> f32 {
        let i = self.keys.partition_point(|k| k.t <= self.t).clamp(1, self.keys.len() - 1);
        let (a, b) = (self.keys[i - 1], self.keys[i]);
        let span = b.t - a.t;
        let u = ((self.t - a.t) / span).clamp(0.0, 1.0);
        let (u2, u3) = (u * u, u * u * u);
        (2.0 * u3 - 3.0 * u2 + 1.0) * a.s + (u3 - 2.0 * u2 + u) * span * a.v + (-2.0 * u3 + 3.0 * u2) * b.s + (u3 - u2) * span * b.v
    }

    fn at(&self, d: f32) -> Vec3 {
        let k = self.cum.partition_point(|&c| c <= d).clamp(1, self.line.len() - 1);
        let (a, b) = (self.cum[k - 1], self.cum[k]);
        self.line[k - 1].lerp(self.line[k], (d - a) / (b - a).max(1e-4))
    }

    fn around(&self, d: f32) -> Vec3 {
        (-BLUR_TAPS..=BLUR_TAPS).map(|i| self.at(d + BLUR_M * i as f32 / BLUR_TAPS as f32)).fold(Vec3::ZERO, |a, b| a + b) / (2 * BLUR_TAPS + 1) as f32
    }

    pub fn eye_and_target(&self) -> (Vec3, Vec3) {
        let s = self.along();
        let up = Vec3::new(0.0, self.height_m, 0.0);
        (self.around(s) + up, self.around(s + AIM_M) + up * 0.6)
    }

    pub fn showing(&self) -> Showing {
        let n = (1..self.keys.len() - 1).take_while(|&i| self.t > (self.keys[i].t + self.keys[i + 1].t) * 0.5).count();
        Showing { trap: self.stops[n], deal: self.t >= self.keys[self.keys.len() - 1].t }
    }

    pub fn over(&self) -> bool {
        self.t >= self.keys[self.keys.len() - 1].t + self.hold_s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flight(traps: &[usize]) -> Flight {
        let line = (0..2000).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
        Flight::new(line, traps, Pace { height_m: 3.0, slow_mps: 8.0, lead_s: 2.0, leg_s: 2.0, hold_s: 1.0 }).unwrap()
    }

    #[test]
    fn the_flight_visits_the_closest_packed_cameras_without_ever_going_back() {
        let mut f = flight(&[100, 700, 760, 830, 1900]);
        let (mut last, mut shown) = (f.eye_and_target().0.x, vec![]);
        while !f.over() {
            f.t += 1.0 / 60.0;
            let x = f.eye_and_target().0.x;
            assert!(x >= last - 1e-3, "{x} after {last}");
            last = x;
            if shown.last() != Some(&f.showing().trap) {
                shown.push(f.showing().trap);
            }
        }
        assert_eq!(shown, [1, 2, 3]);
        assert!((last - (830.0 - SHORT_M)).abs() < 1.0 && f.showing().deal, "{last}");
    }
}
