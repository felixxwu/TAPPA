//! The tyre curves and multipliers the drivetrain's contact model is built from (the pure parts of `drivetrain.gd` and `GameConfig`).

use gdcompat::{clampf, lerpf};

pub fn grip_fraction(slip: f64, slip_peak: f64) -> f64 {
    if slip_peak <= 0.0 {
        return 0.0;
    }
    slip / slip_peak
}

pub fn grip_curve(slip_peak: f64, slide_ratio: f64, s: f64) -> f64 {
    if s <= slip_peak {
        return s / slip_peak;
    }
    let t = clampf((s - slip_peak) / (3.0 * slip_peak), 0.0, 1.0);
    lerpf(1.0, slide_ratio, t)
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
    let road = lerpf(gravel, tarmac, s.tarmac as f64);
    lerpf(grass, road, s.road as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_rises_to_peak_then_falls_to_the_plateau() {
        assert_eq!(grip_curve(0.1, 0.8, 0.05), 0.5);
        assert_eq!(grip_curve(0.1, 0.8, 0.1), 1.0);
        assert_eq!(grip_curve(0.1, 0.8, 10.0), 0.8);
    }

    #[test]
    fn grip_fraction_is_safe_without_a_curve() {
        assert_eq!(grip_fraction(1.0, 0.0), 0.0);
        assert_eq!(grip_fraction(1.5, 1.0), 1.5);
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
}
