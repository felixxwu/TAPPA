//! Motion blur's view of time: how the camera moved since the last frame, and how much of that move the shutter was open for.

use crate::cull::Camera;
use glam::{Mat4, Vec3};

const LONGEST_FRAME_S: f32 = 0.25;
const FASTEST_CAMERA_MPS: f32 = 150.0;
const FASTEST_TURN_RADPS: f32 = 15.0;

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub to_last: [[f32; 4]; 4],
    pub share: f32,
}

impl Motion {
    pub const STILL: Motion = Motion { to_last: Mat4::IDENTITY.to_cols_array_2d(), share: 0.0 };

    pub fn between(last: &Camera, now: &Camera, share: f32) -> Motion {
        let exact = |c: &Camera| Mat4::from_cols_array_2d(&c.view_proj).as_dmat4();
        Motion { to_last: (exact(last) * exact(now).inverse()).as_mat4().to_cols_array_2d(), share }
    }
}

#[derive(Default)]
pub struct Shutter {
    last: Option<(Camera, f64)>,
}

impl Shutter {
    pub fn frame(&mut self, now: &Camera, seconds: f64, open_s: f32) -> Option<Motion> {
        let (last, then) = self.last.replace((*now, seconds))?;
        let dt = (seconds - then) as f32;
        if open_s <= 0.0 || dt <= 0.0 || dt > LONGEST_FRAME_S {
            return None;
        }
        let eye = |c: &Camera| Vec3::from_slice(&c.pos_radius[..3]);
        let forward = |c: &Camera| Mat4::from_cols_array_2d(&c.view_proj).row(3).truncate();
        let cut = eye(&last).distance(eye(now)) > FASTEST_CAMERA_MPS * dt || forward(&last).angle_between(forward(now)) > FASTEST_TURN_RADPS * dt;
        (!cut).then(|| Motion::between(&last, now, open_s / dt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(eye: Vec3, yaw: f32) -> Camera {
        let forward = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
        let vp = Mat4::perspective_rh(1.0, 1.5, 4000.0, 0.1) * Mat4::look_at_rh(eye, eye + forward, Vec3::Y);
        Camera { planes: [[0.0; 4]; 6], pos_radius: eye.extend(0.0).to_array(), view_proj: vp.to_cols_array_2d(), info: [0; 4] }
    }

    #[test]
    fn a_point_is_found_where_the_last_frame_drew_it_far_from_the_origin() {
        let home = Vec3::new(2400.0, 180.0, -2100.0);
        let (last, now) = (at(home, 0.0), at(home + Vec3::new(0.1, 0.0, -0.6), 0.02));
        let point = home + Vec3::new(3.0, -1.0, -12.0);
        let seen = |c: &Camera| Mat4::from_cols_array_2d(&c.view_proj).project_point3(point);
        let m = Motion::between(&last, &now, 1.0);
        let got = Mat4::from_cols_array_2d(&m.to_last).project_point3(seen(&now));
        assert!((got - seen(&last)).truncate().length() < 1e-3, "{got} {}", seen(&last));
    }

    #[test]
    fn a_slower_frame_rate_blurs_a_smaller_share_of_each_frames_move() {
        let share = |dt: f32| {
            let mut s = Shutter::default();
            assert!(s.frame(&at(Vec3::ZERO, 0.0), 0.0, 0.01).is_none(), "the first frame has nothing to compare with");
            s.frame(&at(Vec3::Z * -30.0 * dt, 0.0), dt as f64, 0.01).unwrap().share
        };
        assert!((share(0.02) - 0.5).abs() < 1e-4);
        assert!((share(0.01) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn a_cut_a_pause_and_a_closed_shutter_do_not_blur() {
        let step = |eye: Vec3, yaw: f32, dt: f32, open_s: f32| {
            let mut s = Shutter::default();
            s.frame(&at(Vec3::ZERO, 0.0), 1.0, open_s);
            s.frame(&at(eye, yaw), 1.0 + dt as f64, open_s).is_some()
        };
        assert!(step(Vec3::X * 0.5, 0.02, 0.016, 0.01));
        assert!(!step(Vec3::X * 50.0, 0.0, 0.016, 0.01), "a reset");
        assert!(!step(Vec3::ZERO, 3.0, 0.016, 0.01), "looking back");
        assert!(!step(Vec3::X * 0.5, 0.0, 2.0, 0.01), "a stall");
        assert!(!step(Vec3::X * 0.5, 0.0, 0.0, 0.01), "no time passed");
        assert!(!step(Vec3::X * 0.5, 0.0, 0.016, 0.0), "turned off");
    }
}
