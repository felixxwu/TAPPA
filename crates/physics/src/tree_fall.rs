//! The pure maths of a car felling and ploughing through trees, which `car.rs` calls.

use gdcompat::{clampf, Vec3};

const MPS_TO_KMH: f64 = 3.6;

#[derive(Clone, Copy, Debug)]
pub struct TreeFallConfig {
    pub tree_fell_speed_kmh: f64,
    pub tree_plough_keep_max: f64,
}

impl Default for TreeFallConfig {
    fn default() -> Self {
        TreeFallConfig { tree_fell_speed_kmh: 30.0, tree_plough_keep_max: 0.8 }
    }
}

fn fell_speed_kmh(size: f64, cfg: &TreeFallConfig) -> f64 {
    cfg.tree_fell_speed_kmh * clampf(size, 0.0, 1.0)
}

pub fn should_fell_sized(speed_mps: f64, size: f64, cfg: &TreeFallConfig) -> bool {
    let thresh = fell_speed_kmh(size, cfg);
    if thresh <= 0.0 {
        return false;
    }
    speed_mps * MPS_TO_KMH >= thresh
}

pub fn plough_keep(size: f64, cfg: &TreeFallConfig) -> f64 {
    clampf(cfg.tree_plough_keep_max * (1.0 - clampf(size, 0.0, 1.0)), 0.0, 1.0)
}

pub fn plough_restore_velocity(approach_vel: Vec3, post_vel: Vec3, keep: f64, approach_speed: f64) -> Vec3 {
    let keep = clampf(keep, 0.0, 1.0);
    if keep <= 0.0 {
        return post_vel;
    }
    let shed = approach_vel - post_vel;
    let restore = Vec3::new(shed.x, 0.0, shed.z) * keep as f32;
    let v = post_vel + restore;
    let v_h = Vec3::new(v.x, 0.0, v.z);
    if v_h.length() as f64 > approach_speed {
        let v_h = v_h.normalized() * approach_speed as f32;
        return Vec3::new(v_h.x, v.y, v_h.z);
    }
    v
}

pub fn stopped_by(v: Vec3, post_vel: Vec3, away: Vec3) -> Vec3 {
    let allowed = post_vel.dot(away).min(0.0);
    v + away * (allowed - v.dot(away)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> TreeFallConfig {
        TreeFallConfig { tree_fell_speed_kmh: 30.0, tree_plough_keep_max: 0.8 }
    }

    #[test]
    fn a_faster_crash_fells_and_a_smaller_tree_fells_sooner() {
        let c = cfg();
        let thresh_mps = c.tree_fell_speed_kmh / MPS_TO_KMH;
        assert!(should_fell_sized(thresh_mps * 1.5, 1.0, &c));
        assert!(!should_fell_sized(thresh_mps * 0.5, 1.0, &c));
        assert!(should_fell_sized(thresh_mps * 0.6, 0.5, &c));
    }

    #[test]
    fn a_zero_threshold_never_fells() {
        let c = TreeFallConfig { tree_fell_speed_kmh: 0.0, ..cfg() };
        assert!(!should_fell_sized(100.0, 1.0, &c));
    }

    #[test]
    fn keep_is_in_range_and_falls_with_size() {
        let c = cfg();
        assert_eq!(plough_keep(1.0, &c), 0.0);
        assert!(plough_keep(0.2, &c) > plough_keep(0.8, &c));
        assert!((0.0..=1.0).contains(&plough_keep(-5.0, &c)));
    }

    #[test]
    fn no_keep_leaves_the_solver_velocity() {
        let post = Vec3::new(0.0, 1.0, 2.0);
        assert_eq!(plough_restore_velocity(Vec3::new(0.0, 0.0, 20.0), post, 0.0, 20.0), post);
    }

    #[test]
    fn an_obstacle_takes_back_only_the_speed_going_into_it() {
        let away = Vec3::new(0.0, 0.0, -1.0);
        let post = Vec3::new(3.0, 0.0, 0.0);
        assert_eq!(stopped_by(Vec3::new(5.0, 0.0, 12.0), post, away), Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(stopped_by(Vec3::new(5.0, 0.0, -2.0), post, away), Vec3::new(5.0, 0.0, -2.0), "leaving it");
        let closing = Vec3::new(0.0, 0.0, 1.0);
        assert_eq!(stopped_by(Vec3::new(0.0, 0.0, 12.0), closing, away), closing, "the solver let it close this gap");
    }

    #[test]
    fn restore_returns_horizontal_speed_only_and_never_exceeds_approach() {
        let approach = Vec3::new(0.0, 0.0, 20.0);
        let post = Vec3::new(0.0, 3.0, 4.0);
        let v = plough_restore_velocity(approach, post, 0.5, 20.0);
        assert_eq!(v.y, 3.0, "vertical is left to gravity and suspension");
        assert!(v.z > post.z && v.z < approach.z);
        let full = plough_restore_velocity(approach, post, 1.0, 10.0);
        assert!(Vec3::new(full.x, 0.0, full.z).length() <= 10.0 + 1e-4);
    }
}
