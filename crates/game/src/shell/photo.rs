//! Photo mode's free-fly camera as pure state (`photo_mode.gd`): yaw/pitch look, lens zoom, flight along an input axis, and the flight-range clamp. Input and the screenshot stay with the shell.

use config::Config;
use gdcompat::{Basis, Transform3D, Vec3};

pub const PITCH_LIMIT_DEG: f64 = 89.0;
pub const STICK_DEADZONE: f32 = 0.2;

#[derive(Clone, Debug)]
pub struct PhotoParams {
    pub move_speed: f64,
    pub boost_multiplier: f64,
    pub fov_min: f64,
    pub fov_max: f64,
    pub wheel_zoom_step: f64,
    pub look_stick_speed_deg: f64,
}

impl PhotoParams {
    pub fn from_config(c: &Config) -> PhotoParams {
        PhotoParams {
            move_speed: c.f64("photo_move_speed"),
            boost_multiplier: c.f64("photo_boost_multiplier"),
            fov_min: c.f64("photo_fov_min"),
            fov_max: c.f64("photo_fov_max"),
            wheel_zoom_step: c.f64("photo_wheel_zoom_step"),
            look_stick_speed_deg: c.f64("chase_look_stick_speed"),
        }
    }
}

pub struct PhotoCamera {
    pub params: PhotoParams,
    pub position: Vec3,
    pub fov: f64,
    /// How far the camera may fly from where it entered, in metres; 0 means no limit.
    pub max_range_m: f64,
    pub boost: bool,
    yaw: f64,
    pitch: f64,
    origin: Vec3,
    entry_fov: f64,
}

/// Gamepad axes as the camera-local axis triple (x right, y up, z forward); a stick's up reads negative.
pub fn pad_move(stick_x: f32, stick_y: f32, trigger_left: f32, trigger_right: f32) -> Vec3 {
    Vec3::new(stick_x, trigger_right.max(0.0) - trigger_left.max(0.0), -stick_y)
}

/// Look speed scale at lens `fov` against `base_fov`: the ratio of view widths, never above 1.
pub fn zoom_look_scale(fov_deg: f64, base_fov_deg: f64) -> f64 {
    if base_fov_deg <= 0.0 || fov_deg <= 0.0 {
        return 1.0;
    }
    ((fov_deg.to_radians() * 0.5).tan() / (base_fov_deg.to_radians() * 0.5).tan()).min(1.0)
}

impl PhotoCamera {
    /// Seats the camera on the gameplay camera's transform and lens; roll is dropped.
    pub fn enter(params: PhotoParams, from: &Transform3D, fov: f64) -> PhotoCamera {
        let z = from.basis.column(2);
        let limit = PITCH_LIMIT_DEG.to_radians();
        PhotoCamera {
            params,
            position: from.origin,
            fov,
            max_range_m: 0.0,
            boost: false,
            yaw: (z.x as f64).atan2(z.z as f64),
            pitch: (z.y.clamp(-1.0, 1.0) as f64).asin().clamp(-limit, limit),
            origin: from.origin,
            entry_fov: fov,
        }
    }

    pub fn yaw(&self) -> f64 {
        self.yaw
    }

    pub fn pitch(&self) -> f64 {
        self.pitch
    }

    /// Yaw about world up, then pitch about the new right, so the horizon stays level.
    pub fn basis(&self) -> Basis {
        let b = Basis::axis_angle(Vec3::UP, self.yaw as f32) * Basis::IDENTITY;
        Basis::axis_angle(b.column(0), self.pitch as f32) * b
    }

    pub fn transform(&self) -> Transform3D {
        Transform3D::new(self.basis(), self.position)
    }

    /// Turns by a yaw/pitch delta in radians, slowed as the lens zooms in.
    pub fn look_by(&mut self, yaw_delta: f64, pitch_delta: f64) {
        let k = zoom_look_scale(self.fov, self.entry_fov);
        self.yaw = gdcompat::wrapf(self.yaw + yaw_delta * k, -std::f64::consts::PI, std::f64::consts::PI);
        let limit = PITCH_LIMIT_DEG.to_radians();
        self.pitch = (self.pitch + pitch_delta * k).clamp(-limit, limit);
    }

    /// A right stick's look for one frame of `dt` seconds.
    pub fn look_stick(&mut self, x: f32, y: f32, dt: f64) {
        let look = self.params.look_stick_speed_deg.to_radians() * dt;
        self.look_by(-(x as f64) * look, -(y as f64) * look);
    }

    /// Pinching apart (factor above 1) narrows the lens; the result stays inside the configured range.
    pub fn zoom_by(&mut self, factor: f64) {
        if factor > 0.0 {
            self.fov = (self.fov / factor).clamp(self.params.fov_min, self.params.fov_max);
        }
    }

    /// One mouse wheel click: up zooms in.
    pub fn wheel(&mut self, up: bool) {
        let step = self.params.wheel_zoom_step;
        self.zoom_by(if up { step } else { 1.0 / step });
    }

    /// Flies for `dt` seconds along a camera-local axis; forward and right are flattened to horizontal and up is world up.
    pub fn apply_move(&mut self, axis: Vec3, dt: f64) {
        if axis.length_squared() == 0.0 {
            return;
        }
        let b = self.basis();
        let f = -b.column(2);
        let mut forward = Vec3::new(f.x, 0.0, f.z);
        if forward.length_squared() < 0.0001 {
            let up = b.column(1);
            forward = Vec3::new(up.x, 0.0, up.z) * if b.column(2).y < 0.0 { -1.0 } else { 1.0 };
        }
        let forward = forward.normalized();
        let right = Vec3::new(-forward.z, 0.0, forward.x);
        let dir = (forward * axis.z + right * axis.x + Vec3::UP * axis.y).limit_length(1.0);
        let speed = self.params.move_speed * if self.boost { self.params.boost_multiplier } else { 1.0 };
        self.position = self.position + dir * (speed * dt) as f32;
        if self.max_range_m > 0.0 {
            self.position = self.origin + (self.position - self.origin).limit_length(self.max_range_m as f32);
        }
    }
}
