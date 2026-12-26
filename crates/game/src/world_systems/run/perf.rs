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

pub fn raw_for_time(time_s: f64, scale: Scale) -> f64 {
    if !time_s.is_finite() || time_s <= 0.0 {
        return scale.offset;
    }
    scale.offset + scale.scale * 1000.0 * scale.ref_time_s / time_s
}

pub fn shown(raw: f64) -> i64 {
    (raw.round() as i64).clamp(MIN_SCORE, MAX_SCORE)
}

pub fn score_for_time(time_s: f64, scale: Scale) -> i64 {
    shown(raw_for_time(time_s, scale))
}

pub fn raw(car: &Car, b: &Benchmark, scale: Scale) -> f64 {
    raw_for_time(time_s(car, b), scale)
}

pub fn score(car: &Car, b: &Benchmark, scale: Scale) -> i64 {
    shown(raw(car, b, scale))
}

pub fn eased(car: &Car, effort: f64) -> Car {
    let mut car = car.clone();
    car.ease(effort);
    car
}

const EFFORT_RANGE: (f64, f64) = (0.05, 3.0);
const EFFORT_HALVINGS: usize = 24;

pub fn effort_for(car: &Car, b: &Benchmark, scale: Scale, target: f64) -> f64 {
    let (mut lo, mut hi) = EFFORT_RANGE;
    for _ in 0..EFFORT_HALVINGS {
        let mid = (lo + hi) * 0.5;
        if raw(&eased(car, mid), b, scale) < target { lo = mid } else { hi = mid }
    }
    (lo + hi) * 0.5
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
    fn a_car_too_slow_for_the_shown_range_still_has_its_own_raw_score() {
        let scale = Scale { offset: -500.0, ..SCALE };
        let (slow, slower) = (raw_for_time(300.0, scale), raw_for_time(400.0, scale));
        assert!(slower < slow && slow < MIN_SCORE as f64);
        assert_eq!((shown(slow), shown(slower)), (MIN_SCORE, MIN_SCORE));
    }

    #[test]
    fn the_effort_found_for_a_score_drives_the_car_to_that_score() {
        let (stock, b) = (car(100_000.0, 1.0), fallback());
        for effort in [0.4, 0.6, 1.0, 1.3] {
            let target = raw(&eased(&stock, effort), b, SCALE);
            let found = effort_for(&stock, b, SCALE, target);
            assert!((raw(&eased(&stock, found), b, SCALE) - target).abs() < 0.05, "effort {effort} came back as {found}");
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
