//! How a felled tree tips over with time, shared by the drawing, its thud and the sound page.

pub const FLAT_ANGLE: f32 = (std::f64::consts::PI * 0.55) as f32;

pub fn fall_angle(elapsed: f64, duration: f64) -> f32 {
    if duration <= 0.0 {
        return FLAT_ANGLE;
    }
    let t = (elapsed / duration).clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - t).powf(3.0);
    eased as f32 * FLAT_ANGLE
}

pub fn landing_s(duration: f64) -> f64 {
    let (mut above, mut down) = (0.0, duration.max(0.0));
    for _ in 0..32 {
        let mid = (above + down) * 0.5;
        if fall_angle(mid, duration) < std::f32::consts::FRAC_PI_2 {
            above = mid;
        } else {
            down = mid;
        }
    }
    down
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_angle_starts_upright_rises_and_clamps_without_overshoot() {
        assert_eq!(fall_angle(0.0, 1.0), 0.0);
        let mut last = 0.0;
        for i in 1..=10 {
            let a = fall_angle(i as f64 * 0.1, 1.0);
            assert!(a >= last);
            last = a;
        }
        assert_eq!(fall_angle(5.0, 1.0), FLAT_ANGLE);
        assert_eq!(fall_angle(0.3, 0.0), FLAT_ANGLE);
    }

    #[test]
    fn a_tree_lands_when_its_curve_first_lies_level() {
        for duration in [0.5, 2.0, 7.0] {
            let t = landing_s(duration);
            assert!(t > 0.0 && t < duration, "{t} of {duration}");
            assert!((fall_angle(t, duration) - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
            assert!(fall_angle(t * 0.99, duration) < std::f32::consts::FRAC_PI_2);
        }
        assert_eq!(landing_s(0.0), 0.0);
    }
}
