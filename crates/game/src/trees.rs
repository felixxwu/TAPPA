//! Felled-tree animation: which trees are down and how far each has tipped over. Collision removal is `physics::Trees::fell`.
use gdcompat::{Basis, Transform3D, Vec3};
use std::collections::HashMap;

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

pub fn topple_axis(dir: Vec3) -> Vec3 {
    let axis = Vec3::UP.cross(dir);
    if axis.length() < 0.0001 {
        return Vec3::RIGHT;
    }
    axis.normalized()
}

#[derive(Clone)]
struct Falling {
    id: u32,
    up: Transform3D,
    axis: Vec3,
    t: f64,
    dur: f64,
}

#[derive(Clone, Default)]
pub struct Felled {
    falling: Vec<Falling>,
    pose: HashMap<u32, Transform3D>,
    rev: u32,
}

impl Felled {
    pub fn is_fallen(&self, id: u32) -> bool {
        self.pose.contains_key(&id)
    }

    pub fn rev(&self) -> u32 {
        self.rev
    }

    pub fn count(&self) -> usize {
        self.pose.len()
    }

    pub fn knock_down(&mut self, id: u32, standing: Transform3D, dir: Vec3, duration: f64) -> bool {
        if self.pose.contains_key(&id) {
            return false;
        }
        self.pose.insert(id, standing);
        self.rev += 1;
        self.falling.push(Falling { id, up: standing, axis: topple_axis(dir), t: 0.0, dur: duration.max(0.0) });
        true
    }

    pub fn step(&mut self, dt: f64) {
        if !self.falling.is_empty() {
            self.rev += 1;
        }
        for r in &mut self.falling {
            r.t += dt;
            let b = Basis::axis_angle(r.axis, fall_angle(r.t, r.dur)) * r.up.basis;
            self.pose.insert(r.id, Transform3D::new(b, r.up.origin));
        }
        self.falling.retain(|r| r.t < r.dur);
    }

    pub fn poses(&self) -> impl Iterator<Item = (u32, &Transform3D)> {
        self.pose.iter().map(|(id, t)| (*id, t))
    }

    pub fn restore(&mut self, poses: Vec<(u32, Transform3D)>) {
        self.pose = poses.into_iter().collect();
        self.falling.clear();
        self.rev += 1;
    }

    pub fn put_back(&mut self, earlier: Felled) {
        *self = Felled { rev: self.rev + 1, ..earlier };
    }

    pub fn stand_all(&mut self) {
        self.restore(Vec::new());
    }

    pub fn pose(&self, id: u32) -> Option<&Transform3D> {
        self.pose.get(&id)
    }

    pub fn is_falling(&self) -> bool {
        !self.falling.is_empty()
    }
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

    #[test]
    fn the_axis_is_level_unit_and_falls_back_when_the_direction_is_vertical() {
        let a = topple_axis(Vec3::new(0.0, 0.0, -1.0));
        assert!(a.y.abs() < 1e-6 && (a.length() - 1.0).abs() < 1e-5);
        assert_eq!(topple_axis(Vec3::UP), Vec3::RIGHT);
        assert_eq!(topple_axis(Vec3::ZERO), Vec3::RIGHT);
    }

    #[test]
    fn the_revision_moves_while_trees_fall_and_settles_after() {
        let mut f = Felled::default();
        let r0 = f.rev();
        f.knock_down(1, Transform3D::IDENTITY, Vec3::new(1.0, 0.0, 0.0), 0.2);
        let r1 = f.rev();
        f.step(0.1);
        f.step(0.2);
        let r2 = f.rev();
        assert!(r0 != r1 && r1 != r2);
        f.step(0.1);
        assert_eq!(f.rev(), r2);
    }

    #[test]
    fn a_tree_falls_once_ends_flat_and_stops_animating() {
        let mut f = Felled::default();
        let up = Transform3D::IDENTITY;
        assert!(f.knock_down(3, up, Vec3::new(1.0, 0.0, 0.0), 0.5));
        assert!(!f.knock_down(3, up, Vec3::new(1.0, 0.0, 0.0), 0.5));
        assert!(f.is_fallen(3) && !f.is_fallen(4));
        f.step(0.25);
        assert!(f.is_falling());
        let mid = f.pose(3).unwrap().basis.column(1);
        f.step(0.5);
        assert!(!f.is_falling());
        let end = f.pose(3).unwrap().basis.column(1);
        assert!(end.y < mid.y && end.y < 0.0, "tipped past flat: {end:?}");
        f.step(1.0);
        assert_eq!(f.pose(3).unwrap().basis.column(1), end);
    }
}

pub const SNOW_TREES: [(&str, &str); 6] = [
    ("sitka_spruce", "snow_laden_spruce"),
    ("young_spruce", "snowy_young_spruce"),
    ("birch", "snow_bowed_birch"),
    ("alder", "alder_snowy"),
    ("rowan", "rowan_snowy"),
    ("scrub", "scrub_snowy"),
];
const SNOW_ONLY: [(&str, &str); 1] = [("dusted_spruce", "sitka_spruce")];

pub fn snow_kind(kind: &str, snow: bool) -> String {
    let (dir, file) = kind.rsplit_once('/').map_or(("", kind), |(d, f)| (d, f));
    let (name, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    let swapped = if snow {
        SNOW_TREES.iter().find(|p| p.0 == name).map(|p| p.1)
    } else {
        SNOW_TREES.iter().find(|p| p.1 == name).map(|p| p.0).or_else(|| SNOW_ONLY.iter().find(|p| p.0 == name).map(|p| p.1))
    };
    match swapped {
        Some(n) if dir.is_empty() => format!("{n}.{ext}"),
        Some(n) => format!("{dir}/{n}.{ext}"),
        None => kind.to_string(),
    }
}

#[cfg(test)]
mod snow_tests {
    use super::*;

    #[test]
    fn every_species_swaps_to_its_snowy_version_and_back() {
        for (plain, snowy) in SNOW_TREES {
            let p = format!("levels/trees/{plain}.png");
            let s = format!("levels/trees/{snowy}.png");
            assert_eq!(snow_kind(&p, true), s);
            assert_eq!(snow_kind(&s, false), p);
            assert_eq!(snow_kind(&s, true), s, "already snowy");
            assert_eq!(snow_kind(&p, false), p, "already plain");
        }
        assert_eq!(snow_kind("levels/trees/dusted_spruce.png", false), "levels/trees/sitka_spruce.png");
        assert_eq!(snow_kind("tree.png", true), "tree.png", "no other version");
    }
}
