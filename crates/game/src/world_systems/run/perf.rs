//! The performance score: a car's time over a benchmark route (a long real stage on the level, or a built-in one without a level), mapped onto 100 to 999.

use super::target::{self, Car};
use std::sync::OnceLock;

type V = [f32; 2];

pub const MIN_SCORE: i64 = 100;
pub const MAX_SCORE: i64 = 999;
const STEP_M: f32 = 2.0;
const SEGMENTS: [(f32, f32); 10] = [(250.0, 0.0), (90.0, 25.0), (200.0, 0.0), (60.0, -15.0), (120.0, 60.0), (300.0, 0.0), (45.0, 80.0), (150.0, -45.0), (250.0, 0.0), (80.0, 120.0)];

#[derive(Clone, Debug)]
pub struct Benchmark {
    pub line: Vec<V>,
    pub height: Vec<f32>,
    pub local: Vec<f32>,
}

pub const STAGE_M: f32 = 5000.0;
pub const CANDIDATES: usize = 4;
pub const SEED: u64 = 0x5045_5246_4245_4e43;
const SPAN: usize = 4;
const RADIUS_EDGES_M: [f64; 3] = [25.0, 60.0, 150.0];

fn bend_radius(a: V, b: V, c: V) -> f64 {
    let (ab, bc, ca) = (((a[0] - b[0]) as f64).hypot((a[1] - b[1]) as f64), ((b[0] - c[0]) as f64).hypot((b[1] - c[1]) as f64), ((c[0] - a[0]) as f64).hypot((c[1] - a[1]) as f64));
    let cross = ((b[0] - a[0]) as f64 * (c[1] - a[1]) as f64 - (b[1] - a[1]) as f64 * (c[0] - a[0]) as f64).abs();
    if cross < 1e-9 { f64::INFINITY } else { ab * bc * ca / (2.0 * cross) }
}

pub fn variety(line: &[V]) -> usize {
    let mut counts = [0usize; RADIUS_EDGES_M.len() + 1];
    for i in SPAN..line.len().saturating_sub(SPAN) {
        let r = bend_radius(line[i - SPAN], line[i], line[i + SPAN]);
        counts[RADIUS_EDGES_M.iter().position(|&e| r < e).unwrap_or(RADIUS_EDGES_M.len())] += 1;
    }
    counts.into_iter().min().unwrap_or(0)
}

pub fn fallback() -> &'static Benchmark {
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

pub fn time_s(car: &Car, b: &Benchmark) -> f64 {
    target::times(&b.line, &b.height, &b.local, car).last().copied().unwrap_or(f64::INFINITY)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub ref_time_s: f64,
    pub scale: f64,
    pub offset: f64,
}

impl Scale {
    pub fn from_config(c: &config::Config) -> Scale {
        Scale { ref_time_s: c.f64("perf_ref_time_s"), scale: c.f64("perf_scale"), offset: c.f64("perf_offset") }
    }
}

pub fn score_for_time(time_s: f64, scale: Scale) -> i64 {
    if !time_s.is_finite() || time_s <= 0.0 {
        return MIN_SCORE;
    }
    ((scale.offset + scale.scale * 1000.0 * scale.ref_time_s / time_s).round() as i64).clamp(MIN_SCORE, MAX_SCORE)
}

pub fn score(car: &Car, b: &Benchmark, scale: Scale) -> i64 {
    score_for_time(time_s(car, b), scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALE: Scale = Scale { ref_time_s: 100.0, scale: 1.0, offset: 0.0 };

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
        let base = score(&car(80_000.0, 1.0), fallback(), SCALE);
        assert!(score(&car(120_000.0, 1.0), fallback(), SCALE) >= base);
        assert!(score(&car(80_000.0, 1.3), fallback(), SCALE) >= base);
    }

    #[test]
    fn scores_stay_in_range() {
        assert_eq!(score_for_time(1e-3, SCALE), MAX_SCORE);
        assert_eq!(score_for_time(1e9, SCALE), MIN_SCORE);
        assert_eq!(score_for_time(f64::INFINITY, SCALE), MIN_SCORE);
    }

    #[test]
    fn the_offset_and_scale_map_a_speed_ratio_to_a_score() {
        let s = Scale { ref_time_s: 100.0, scale: 0.5, offset: 100.0 };
        assert_eq!(score_for_time(100.0, s), 600);
        assert_eq!(score_for_time(50.0, s), 1000_i64.min(MAX_SCORE));
    }

    #[test]
    fn the_benchmark_route_is_long_enough_to_time() {
        assert!(fallback().line.len() > 100);
    }

    #[test]
    fn variety_counts_the_scarcest_radius_class() {
        let straight: Vec<V> = (0..200).map(|i| [i as f32 * 2.0, 0.0]).collect();
        assert_eq!(variety(&straight), 0);
        let mixed = fallback();
        assert!(variety(&mixed.line) > 0);
    }
}
