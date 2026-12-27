//! Draws the car, camera, wheels and steering part-way between the last two drawn physics steps so motion stays smooth when frames and 60 Hz steps drift apart.

use crate::game_loop::{MAX_TICKS_PER_FRAME, TICK_S};
use glam::{Mat3, Mat4, Quat, Vec3};
use std::f32::consts::{PI, TAU};

pub const SNAP_JUMP_M: f32 = 4.0;
pub const SNAP_TURN_RAD: f32 = 0.5;

#[derive(Default)]
pub struct Smooth {
    tick: Option<u64>,
    steps: u64,
    prev: Snap,
    cur: Snap,
}

#[derive(Default, Clone, PartialEq, Debug)]
struct Snap {
    car: [f32; 12],
    view: [f32; 12],
    steering: f32,
    wheels: Vec<[f32; 6]>,
}

pub fn blend_pose(a: &[f32; 12], b: &[f32; 12], t: f32) -> [f32; 12] {
    let (pa, pb) = (Vec3::from_slice(&a[9..]), Vec3::from_slice(&b[9..]));
    if pa.distance(pb) > SNAP_JUMP_M {
        return *b;
    }
    let basis = |p: &[f32; 12]| Quat::from_mat3(&Mat3::from_cols_slice(&p[..9])).normalize();
    let (from, to) = (basis(a), basis(b));
    if from.angle_between(to) > SNAP_TURN_RAD {
        return *b;
    }
    let rot = Mat3::from_quat(from.slerp(to, t));
    let at = pa.lerp(pb, t);
    let mut out = [0.0; 12];
    out[..9].copy_from_slice(&rot.to_cols_array());
    out[9..].copy_from_slice(&at.to_array());
    out
}

pub fn carry(vertices: &mut [render::debug::DebugVertex], from: &[f32; 12], to: &[f32; 12]) {
    let pose = |p: &[f32; 12]| Mat4::from_mat3_translation(Mat3::from_cols_slice(&p[..9]), Vec3::from_slice(&p[9..]));
    let moved = pose(to) * pose(from).inverse();
    for v in vertices {
        let at = moved.transform_point3(Vec3::from_slice(&v[..3]));
        v[..3].copy_from_slice(&at.to_array());
    }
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
    pub fn push(&mut self, tick: u64, car: [f32; 12], view: [f32; 12], steering: f32) {
        if self.tick == Some(tick) {
            return;
        }
        let next = Snap { car, view, steering, wheels: Vec::new() };
        let steps = self.tick.and_then(|t| tick.checked_sub(t)).filter(|n| *n <= MAX_TICKS_PER_FRAME as u64);
        if let Some(steps) = steps {
            self.prev = std::mem::replace(&mut self.cur, next);
            self.steps = steps;
        } else {
            self.prev = next.clone();
            self.cur = next;
            self.steps = 1;
        }
        self.tick = Some(tick);
    }

    pub fn set_wheels(&mut self, wheels: Vec<[f32; 6]>) {
        self.cur.wheels = wheels;
        if self.prev.wheels.is_empty() {
            self.prev.wheels = self.cur.wheels.clone();
        }
    }

    fn share(&self, alpha: f32) -> f32 {
        let steps = self.steps.max(1) as f32;
        (steps - 1.0 + alpha) / steps
    }

    pub fn car(&self, alpha: f32) -> [f32; 12] {
        blend_pose(&self.prev.car, &self.cur.car, self.share(alpha))
    }

    pub fn view(&self, alpha: f32) -> [f32; 12] {
        blend_pose(&self.prev.view, &self.cur.view, self.share(alpha))
    }

    pub fn drawn_s(&self, alpha: f32) -> f64 {
        (self.tick.unwrap_or(0) as f64 - 1.0 + alpha as f64) * TICK_S
    }

    pub fn steering(&self, alpha: f32) -> f32 {
        self.prev.steering + (self.cur.steering - self.prev.steering) * self.share(alpha)
    }

    pub fn wheels(&self, alpha: f32) -> Vec<[f32; 6]> {
        blend_wheels(&self.prev.wheels, &self.cur.wheels, self.share(alpha))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_loop::Clock;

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
    fn a_view_snapped_to_the_side_or_back_is_not_swept_through_the_angles_between() {
        for rad in [1.0, -1.5, PI] {
            assert_eq!(blend_pose(&turned(0.0), &turned(rad), 0.5), turned(rad));
        }
    }

    #[test]
    fn a_shape_on_the_car_is_carried_from_the_step_pose_to_the_drawn_pose() {
        let (mut step, mut drawn) = (turned(0.4), turned(0.2));
        (step[9], drawn[9]) = (1200.5, 1200.0);
        let on_car = Vec3::new(0.8, 0.5, -2.0);
        let placed = |p: &[f32; 12]| Mat3::from_cols_slice(&p[..9]) * on_car + Vec3::from_slice(&p[9..]);
        let at = placed(&step);
        let mut shape = [[at.x, at.y, at.z, 0.1, 0.2, 0.3, 0.4]];
        carry(&mut shape, &step, &drawn);
        assert!(Vec3::from_slice(&shape[0][..3]).distance(placed(&drawn)) < 1e-3);
        assert_eq!(shape[0][3..], [0.1, 0.2, 0.3, 0.4]);
    }

    #[test]
    fn a_teleport_is_not_smeared_across_the_map() {
        assert_eq!(blend_pose(&at(0.0), &at(500.0), 0.5), at(500.0));
    }

    #[test]
    fn the_first_tick_and_a_long_gap_draw_the_new_state_without_blending() {
        let mut s = Smooth::default();
        s.push(10, at(0.0), at(0.0), 0.0);
        s.set_wheels(vec![[0.0; 6]]);
        assert!((s.car(0.5)[9]).abs() < 1e-5);
        s.push(11, at(1.0), at(1.0), 0.0);
        s.set_wheels(vec![[1.0; 6]]);
        assert!((s.car(0.5)[9] - 0.5).abs() < 1e-5);
        assert!((s.wheels(0.5)[0][0] - 0.5).abs() < 1e-5);
        s.push(20, at(3.0), at(3.0), 0.0);
        s.set_wheels(vec![[3.0; 6]]);
        assert!((s.car(0.5)[9] - 3.0).abs() < 1e-5);
    }

    #[test]
    fn a_steady_car_is_drawn_one_step_behind_the_clock_however_many_steps_each_frame_ran() {
        let mut s = Smooth::default();
        s.push(10, at(10.0), at(10.0), 0.0);
        s.set_wheels(vec![[10.0, 0.0, 0.0, 0.0, 0.0, 0.0]]);
        for (tick, alpha) in [(11u64, 0.2f32), (13, 0.4), (14, 0.6), (17, 0.0), (19, 1.0)] {
            let x = tick as f32;
            s.push(tick, at(x), at(x), 0.0);
            s.set_wheels(vec![[x, 0.0, 0.0, 0.0, 0.0, 0.0]]);
            let want = x - 1.0 + alpha;
            for got in [s.car(alpha)[9], s.view(alpha)[9], s.wheels(alpha)[0][0]] {
                assert!((got - want).abs() < 1e-4, "tick {tick}: drew {got}, want {want}");
            }
        }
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
        s.push(1, at(0.0), at(0.0), 0.0);
        s.push(2, at(1.0), at(1.0), 0.0);
        s.push(2, at(1.0), at(1.0), 0.0);
        assert!((s.car(0.5)[9] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn frames_that_arrive_unevenly_all_blur_by_the_same_length() {
        const SPEED_MPS: f64 = 40.0;
        const OPEN_S: f32 = 0.007;
        let (mut clock, mut smooth, mut shutter) = (Clock::default(), Smooth::default(), render::motion::Shutter::default());
        let (mut tick, mut last_x) = (100u64, 0.0);
        for i in 0..200 {
            let dt = [0.0149, 0.0167, 0.0013, 0.0153, 0.0167][i % 5];
            tick += clock.advance(dt) as u64;
            let alpha = clock.alpha() as f32;
            let pose = at((tick as f64 * TICK_S * SPEED_MPS) as f32);
            smooth.push(tick, pose, pose, 0.0);
            let view = smooth.view(alpha);
            let x = view[9];
            let (cam, _) = crate::viewer::camera_at(&[&view[..], &[60.0, 0.1, 4000.0]].concat(), 1.5, 0);
            let motion = shutter.frame(&cam, smooth.drawn_s(alpha), OPEN_S);
            if i > 10 {
                let blurred_m = motion.unwrap_or_else(|| panic!("frame {i} is sharp")).share * (x - last_x);
                assert!((blurred_m - SPEED_MPS as f32 * OPEN_S).abs() < 0.01, "frame {i} blurs {blurred_m} m");
            }
            last_x = x;
        }
    }
}
