//! Draws the car, camera and wheels part-way between the last two physics steps so motion stays smooth when frames and 60 Hz steps drift apart.

use glam::{Mat3, Quat, Vec3};
use std::f32::consts::{PI, TAU};

pub const SNAP_JUMP_M: f32 = 4.0;

#[derive(Default)]
pub struct Smooth {
    tick: Option<u64>,
    prev: Snap,
    cur: Snap,
}

#[derive(Default, Clone, PartialEq, Debug)]
struct Snap {
    car: [f32; 12],
    view: [f32; 12],
    wheels: Vec<[f32; 6]>,
}

pub fn blend_pose(a: &[f32; 12], b: &[f32; 12], t: f32) -> [f32; 12] {
    let (pa, pb) = (Vec3::from_slice(&a[9..]), Vec3::from_slice(&b[9..]));
    if pa.distance(pb) > SNAP_JUMP_M {
        return *b;
    }
    let basis = |p: &[f32; 12]| Quat::from_mat3(&Mat3::from_cols_slice(&p[..9])).normalize();
    let rot = Mat3::from_quat(basis(a).slerp(basis(b), t));
    let at = pa.lerp(pb, t);
    let mut out = [0.0; 12];
    out[..9].copy_from_slice(&rot.to_cols_array());
    out[9..].copy_from_slice(&at.to_array());
    out
}

fn blend_wheels(a: &[[f32; 6]], b: &[[f32; 6]], t: f32) -> Vec<[f32; 6]> {
    if a.len() != b.len() {
        return b.to_vec();
    }
    a.iter()
        .zip(b)
        .map(|(x, y)| {
            std::array::from_fn(|i| {
                let d = y[i] - x[i];
                let d = if i == 5 { (d + PI).rem_euclid(TAU) - PI } else { d };
                x[i] + d * t
            })
        })
        .collect()
}

impl Smooth {
    pub fn push(&mut self, tick: u64, car: [f32; 12], view: [f32; 12]) {
        if self.tick == Some(tick) {
            return;
        }
        let next = Snap { car, view, wheels: Vec::new() };
        let consecutive = self.tick.is_some_and(|t| t + 1 == tick);
        if consecutive {
            self.prev = std::mem::replace(&mut self.cur, next);
        } else {
            self.prev = next.clone();
            self.cur = next;
        }
        self.tick = Some(tick);
    }

    pub fn set_wheels(&mut self, wheels: Vec<[f32; 6]>) {
        self.cur.wheels = wheels;
        if self.prev.wheels.is_empty() {
            self.prev.wheels = self.cur.wheels.clone();
        }
    }

    pub fn car(&self, alpha: f32) -> [f32; 12] {
        blend_pose(&self.prev.car, &self.cur.car, alpha)
    }

    pub fn view(&self, alpha: f32) -> [f32; 12] {
        blend_pose(&self.prev.view, &self.cur.view, alpha)
    }

    pub fn wheels(&self, alpha: f32) -> Vec<[f32; 6]> {
        blend_wheels(&self.prev.wheels, &self.cur.wheels, alpha)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32) -> [f32; 12] {
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, 0.0, 0.0]
    }

    fn turned(rad: f32) -> [f32; 12] {
        let mut p = at(0.0);
        p[..9].copy_from_slice(&Mat3::from_rotation_y(rad).to_cols_array());
        p
    }

    #[test]
    fn halfway_between_two_steps_is_halfway_along_the_path() {
        assert!((blend_pose(&at(0.0), &at(1.0), 0.5)[9] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn the_ends_of_the_blend_are_the_two_steps() {
        assert!((blend_pose(&at(0.0), &at(1.0), 0.0)[9]).abs() < 1e-5);
        assert!((blend_pose(&at(0.0), &at(1.0), 1.0)[9] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn turning_blends_through_the_middle_angle() {
        let m = blend_pose(&turned(0.0), &turned(0.4), 0.5);
        let want = turned(0.2);
        assert!(m.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn a_teleport_is_not_smeared_across_the_map() {
        assert_eq!(blend_pose(&at(0.0), &at(500.0), 0.5), at(500.0));
    }

    #[test]
    fn the_first_tick_and_a_skipped_tick_draw_the_new_state_without_blending() {
        let mut s = Smooth::default();
        s.push(10, at(0.0), at(0.0));
        s.set_wheels(vec![[0.0; 6]]);
        assert!((s.car(0.5)[9]).abs() < 1e-5);
        s.push(11, at(1.0), at(1.0));
        s.set_wheels(vec![[1.0; 6]]);
        assert!((s.car(0.5)[9] - 0.5).abs() < 1e-5);
        assert!((s.wheels(0.5)[0][0] - 0.5).abs() < 1e-5);
        s.push(20, at(3.0), at(3.0));
        s.set_wheels(vec![[3.0; 6]]);
        assert!((s.car(0.5)[9] - 3.0).abs() < 1e-5);
    }

    #[test]
    fn a_wheel_spin_that_wraps_past_a_full_turn_blends_the_short_way() {
        let spin = |s: f32| [[0.0, 0.0, 0.0, 0.0, 0.0, s]];
        let m = blend_wheels(&spin(6.2), &spin(0.1), 0.5)[0][5];
        assert!((m - (6.2 + (0.1 + TAU - 6.2) / 2.0)).abs() < 1e-4);
    }

    #[test]
    fn drawing_twice_in_one_tick_keeps_the_same_blend_start() {
        let mut s = Smooth::default();
        s.push(1, at(0.0), at(0.0));
        s.push(2, at(1.0), at(1.0));
        s.push(2, at(1.0), at(1.0));
        assert!((s.car(0.5)[9] - 0.5).abs() < 1e-5);
    }
}
