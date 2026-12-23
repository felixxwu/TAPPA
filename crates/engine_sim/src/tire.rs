//! The tyre curves and multipliers the drivetrain's contact model is built from.

use gdcompat::{clampf, lerpf};

pub fn grip_fraction(slip: f64, slip_peak: f64) -> f64 {
    if slip_peak <= 0.0 {
        return 0.0;
    }
    slip / slip_peak
}

pub fn grip_curve(slip_peak: f64, slide_ratio: f64, fall_span: f64, s: f64) -> f64 {
    if s <= slip_peak {
        let x = s / slip_peak;
        return x * (1.5 - 0.5 * x * x);
    }
    let t = clampf((s - slip_peak) / (fall_span.max(1e-6) * slip_peak), 0.0, 1.0);
    lerpf(1.0, slide_ratio, t * t * (3.0 - 2.0 * t))
}

pub fn low_speed_grip_boost(boost_kmh: f64, boost_max: f64, speed_mps: f64, rev: f64, rev_start: f64) -> f64 {
    let limit_mps = boost_kmh / 3.6;
    if limit_mps <= 0.0 || speed_mps >= limit_mps {
        return 1.0;
    }
    let full = lerpf(1.0, boost_max, clampf((rev - rev_start) / (1.0 - rev_start).max(1e-6), 0.0, 1.0));
    lerpf(full, 1.0, clampf(speed_mps / limit_mps, 0.0, 1.0))
}

pub fn load_factor(ref_pressure: f64, sensitivity: f64, normal_force: f64, width: f64) -> f64 {
    if normal_force <= 0.0 || width <= 0.0 {
        return 1.0;
    }
    (ref_pressure / (normal_force / width)).powf(sensitivity)
}

pub const STIFFNESS_SCALE_MIN: f64 = 0.5;
pub const STIFFNESS_SCALE_MAX: f64 = 2.0;

pub fn peak_slip_scale(ref_pressure: f64, exponent: f64, normal_force: f64, width: f64) -> f64 {
    if exponent == 0.0 || normal_force <= 0.0 || width <= 0.0 || ref_pressure <= 0.0 {
        return 1.0;
    }
    ((normal_force / width) / ref_pressure).powf(exponent).clamp(STIFFNESS_SCALE_MIN, STIFFNESS_SCALE_MAX)
}

pub fn surface_mult(snow_mult: f64, tarmac_mult: f64, tarmac_weight: f64, snowy: bool) -> f64 {
    let mut out = 1.0;
    let snow_w = if snowy { 1.0 } else { 0.0 };
    let tarmac_w = if snowy { 0.0 } else { clampf(tarmac_weight, 0.0, 1.0) };
    for (w, value) in [(snow_w, snow_mult), (tarmac_w, tarmac_mult)] {
        if w > 0.0 {
            out *= lerpf(1.0, value, w);
        }
    }
    out
}

pub fn surface_blend(grass: f64, gravel: f64, tarmac: f64, s: level::SurfaceMix) -> f64 {
    grass * (1.0 - s.road as f64) + gravel * s.gravel() as f64 + tarmac * s.tarmac as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_rises_to_peak_then_falls_to_the_plateau() {
        assert!(grip_curve(0.1, 0.8, 3.0, 0.05) > 0.5, "the rise is rounded, above the straight line");
        assert_eq!(grip_curve(0.1, 0.8, 3.0, 0.1), 1.0);
        assert_eq!(grip_curve(0.1, 0.8, 3.0, 10.0), 0.8);
    }

    #[test]
    fn the_curve_is_round_at_the_peak_with_no_corner() {
        let g = |s| grip_curve(0.1, 0.7, 1.5, s);
        let step = 1e-4;
        assert!((g(0.1) - g(0.1 - step)) / step < 0.1);
        assert!((g(0.1) - g(0.1 + step)) / step < 0.1);
    }

    #[test]
    fn a_shorter_fall_span_drops_grip_sooner_but_never_moves_the_peak_or_the_plateau() {
        let (peak, plateau) = (0.1, 0.7);
        for span in [0.5, 1.5, 3.0] {
            assert_eq!(grip_curve(peak, plateau, span, peak), 1.0);
            assert_eq!(grip_curve(peak, plateau, span, 10.0), plateau);
            let mut last = 1.0;
            for i in 1..=40 {
                let g = grip_curve(peak, plateau, span, peak + i as f64 * 0.01);
                assert!(g <= last + 1e-12, "grip never rises again past the peak (span {span})");
                last = g;
            }
        }
        let past_peak = peak * 1.5;
        assert!(grip_curve(peak, plateau, 1.0, past_peak) < grip_curve(peak, plateau, 3.0, past_peak));
    }

    #[test]
    fn a_heavier_loaded_tyre_peaks_at_a_larger_slip_and_zero_exponent_changes_nothing() {
        let scale = |exp, n| peak_slip_scale(14000.0, exp, n, 0.2);
        assert_eq!(scale(0.0, 5000.0), 1.0);
        assert_eq!(scale(0.2, 0.0), 1.0);
        assert!(scale(0.2, 6000.0) > scale(0.2, 3000.0));
        assert!(scale(0.2, 1e-9) >= STIFFNESS_SCALE_MIN && scale(0.2, 1e12) <= STIFFNESS_SCALE_MAX);
    }

    #[test]
    fn the_peak_force_does_not_move_when_the_peak_slip_does() {
        for scale in [0.7, 1.0, 1.4] {
            assert_eq!(grip_curve(0.14 * scale, 0.72, 1.5, 0.14 * scale), 1.0);
        }
    }

    #[test]
    fn grip_fraction_is_safe_without_a_curve() {
        assert_eq!(grip_fraction(1.0, 0.0), 0.0);
        assert_eq!(grip_fraction(1.5, 1.0), 1.5);
    }

    #[test]
    fn the_fall_past_the_peak_is_spread_over_the_fall_span() {
        let (peak, plateau, span) = (0.1, 0.6, 2.0);
        let quarter_way = grip_curve(peak, plateau, span, peak + 0.25 * span * peak);
        assert!((quarter_way - (1.0 - 0.4 * 0.15625)).abs() < 1e-9, "{quarter_way}");
    }

    #[test]
    fn a_tyre_loses_grip_per_newton_as_the_pressure_on_it_rises() {
        assert_eq!(load_factor(10_000.0, 0.5, 8_000.0, 0.2), 0.5);
        assert_eq!(load_factor(10_000.0, 0.5, 2_000.0, 0.2), 1.0);
        assert_eq!(load_factor(10_000.0, 0.5, 0.0, 0.2), 1.0);
        assert_eq!(load_factor(10_000.0, 0.5, 8_000.0, 0.0), 1.0);
    }

    #[test]
    fn the_peak_slip_follows_the_pressure_against_the_reference() {
        assert!((peak_slip_scale(10_000.0, 0.5, 2_880.0, 0.2) - 1.2).abs() < 1e-9);
        assert_eq!(peak_slip_scale(0.0, 0.5, 2_880.0, 0.2), 1.0);
    }

    #[test]
    fn low_speed_boost_fades_out_at_the_limit() {
        assert_eq!(low_speed_grip_boost(36.0, 2.0, 0.0, 1.0, 0.0), 2.0);
        assert_eq!(low_speed_grip_boost(36.0, 2.0, 0.0, 0.4, 0.5), 1.0);
        assert_eq!(low_speed_grip_boost(36.0, 2.0, 0.0, 0.75, 0.5), 1.5);
        assert_eq!(low_speed_grip_boost(36.0, 2.0, 0.0, 0.0, 0.0), 1.0);
        assert_eq!(low_speed_grip_boost(36.0, 2.0, 0.0, 0.5, 0.0), 1.5);
        assert_eq!(low_speed_grip_boost(36.0, 2.0, 5.0, 0.5, 0.0), 1.25);
        assert_eq!(low_speed_grip_boost(36.0, 2.0, 0.0, 1.5, 0.0), 2.0);
        assert_eq!(low_speed_grip_boost(36.0, 2.0, 10.0, 1.0, 0.0), 1.0);
        assert_eq!(low_speed_grip_boost(0.0, 2.0, 0.0, 1.0, 0.0), 1.0);
    }

    #[test]
    fn snow_and_tarmac_are_exclusive() {
        assert_eq!(surface_mult(1.5, 0.5, 1.0, true), 1.5);
        assert_eq!(surface_mult(1.5, 0.5, 1.0, false), 0.5);
        assert_eq!(surface_mult(1.5, 0.5, 0.0, false), 1.0);
    }

    #[test]
    fn blend_picks_each_corner() {
        let mix = |road, tarmac| level::SurfaceMix { road, tarmac };
        assert_eq!(surface_blend(1.0, 2.0, 3.0, mix(0.0, 0.0)), 1.0);
        assert_eq!(surface_blend(1.0, 2.0, 3.0, mix(1.0, 0.0)), 2.0);
        assert_eq!(surface_blend(1.0, 2.0, 3.0, mix(1.0, 1.0)), 3.0);
    }

    #[test]
    fn a_tyre_half_off_a_tarmac_road_is_half_on_grass_and_never_on_gravel() {
        let edge = level::SurfaceMix { road: 0.5, tarmac: 0.5 };
        assert_eq!(surface_blend(1.0, 100.0, 3.0, edge), 2.0);
    }
}
