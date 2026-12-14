//! The performance score: a car's time over a fixed benchmark route, mapped onto 100 to 999.

use super::target::{self, Car};
use std::sync::OnceLock;

type V = [f32; 2];

pub const MIN_SCORE: i64 = 100;
pub const MAX_SCORE: i64 = 999;
const STEP_M: f32 = 2.0;
const SEGMENTS: [(f32, f32); 10] = [(250.0, 0.0), (90.0, 25.0), (200.0, 0.0), (60.0, -15.0), (120.0, 60.0), (300.0, 0.0), (45.0, 80.0), (150.0, -45.0), (250.0, 0.0), (80.0, 120.0)];

pub struct Benchmark {
    pub line: Vec<V>,
    pub height: Vec<f32>,
    pub local: Vec<f32>,
}

pub fn benchmark() -> &'static Benchmark {
    static ROUTE: OnceLock<Benchmark> = OnceLock::new();
    ROUTE.get_or_init(|| {
        let mut line = vec![[0.0, 0.0]];
        let mut heading = 0.0f32;
        for (length_m, radius_m) in SEGMENTS {
            let steps = (length_m / STEP_M).ceil() as usize;
            for _ in 0..steps {
                if radius_m != 0.0 {
                    heading += STEP_M / radius_m;
                }
                let p = line[line.len() - 1];
                line.push([p[0] + heading.sin() * STEP_M, p[1] + heading.cos() * STEP_M]);
            }
        }
        let n = line.len();
        Benchmark { line, height: vec![0.0; n], local: vec![1.0; n] }
    })
}

pub fn time_s(car: &Car) -> f64 {
    let b = benchmark();
    target::times(&b.line, &b.height, &b.local, car).last().copied().unwrap_or(f64::INFINITY)
}

pub fn score_for_time(time_s: f64, ref_time_s: f64) -> i64 {
    if !time_s.is_finite() || time_s <= 0.0 {
        return MIN_SCORE;
    }
    ((1000.0 * ref_time_s / time_s).round() as i64).clamp(MIN_SCORE, MAX_SCORE)
}

pub fn score(car: &Car, ref_time_s: f64) -> i64 {
    score_for_time(time_s(car), ref_time_s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car(power_w: f64, grip: f64) -> Car {
        Car {
            mass_kg: 1000.0,
            power_w,
            drag: 0.4,
            grip,
            driven: 1.0,
            top_mps: 60.0,
            roll: 0.015,
            downforce: 0.0,
            load_sens: 0.1,
            brake_n: 12000.0,
            brake_grip: 1.0,
            pull: Vec::new(),
            shift_s: 0.0,
        }
    }

    #[test]
    fn more_power_and_grip_never_lower_the_score() {
        let base = score(&car(80_000.0, 1.0), 100.0);
        assert!(score(&car(120_000.0, 1.0), 100.0) >= base);
        assert!(score(&car(80_000.0, 1.3), 100.0) >= base);
    }

    #[test]
    fn scores_stay_in_range() {
        assert_eq!(score_for_time(1e-3, 100.0), MAX_SCORE);
        assert_eq!(score_for_time(1e9, 100.0), MIN_SCORE);
        assert_eq!(score_for_time(f64::INFINITY, 100.0), MIN_SCORE);
    }

    #[test]
    fn the_benchmark_route_is_long_enough_to_time() {
        assert!(benchmark().line.len() > 100);
    }
}
