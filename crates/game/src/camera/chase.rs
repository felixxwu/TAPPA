//! The chase camera: a pure function of the car's pose, velocity and the previous camera state, stepped once per physics tick.

use config::Config;
use gdcompat::{wrapf, Basis, Transform3D, Vec3};

const MIN_TRAVEL_SPEED: f64 = 1.0;
const SNAP_M: f64 = 30.0;
const FORWARD: Vec3 = Vec3::new(0.0, 0.0, -1.0);

#[derive(Clone, Debug)]
pub struct ChaseParams {
    pub distance: f64,
    pub height_ratio: f64,
    pub smoothing: f64,
    pub height_smoothing: f64,
    pub look_mouse_sens: f64,
    pub look_touch_sens: f64,
    pub look_hold: f64,
    pub look_return: f64,
    pub base_fov: f64,
    pub fov_speed_boost: f64,
    pub fov_speed: f64,
    pub fov_nitrous_boost: f64,
    pub fov_smoothing: f64,
    pub dolly_mix: f64,
    pub look_ahead_ratio: f64,
    pub look_height: f64,
    pub tilt_roll_gain: f64,
    pub tilt_pitch_gain: f64,
    pub tilt_max: f64,
    pub tilt_smoothing: f64,
    pub shake_max: f64,
    pub shake_frequency: f64,
    pub shake_decay: f64,
    pub shake_g_threshold: f64,
    pub shake_g_gain: f64,
    pub shake_speed_gain: f64,
    pub shake_wheelspin_gain: f64,
    pub shake_nitrous_gain: f64,
    pub gravity: f64,
}

impl ChaseParams {
    pub fn from_config(c: &Config, gravity: f64) -> ChaseParams {
        ChaseParams {
            distance: c.f64("follow_distance"),
            height_ratio: c.f64("follow_height_ratio"),
            smoothing: c.f64("smoothing"),
            height_smoothing: c.f64("chase_height_smoothing"),
            look_mouse_sens: c.f64("chase_look_mouse_sensitivity"),
            look_touch_sens: c.f64("chase_look_touch_sensitivity"),
            look_hold: c.f64("chase_look_hold_s"),
            look_return: c.f64("chase_look_return_rate"),
            base_fov: c.f64("chase_fov"),
            fov_speed_boost: c.f64("chase_fov_speed_boost"),
            fov_speed: c.f64("chase_fov_speed"),
            fov_nitrous_boost: c.f64("chase_fov_nitrous_boost"),
            fov_smoothing: c.f64("chase_fov_smoothing"),
            dolly_mix: c.f64("chase_dolly_mix"),
            look_ahead_ratio: c.f64("chase_look_ahead_ratio"),
            look_height: c.f64("chase_look_height"),
            tilt_roll_gain: c.f64("chase_tilt_roll_gain"),
            tilt_pitch_gain: c.f64("chase_tilt_pitch_gain"),
            tilt_max: c.f64("chase_tilt_max_deg").to_radians(),
            tilt_smoothing: c.f64("chase_tilt_smoothing"),
            shake_max: c.f64("shake_max_deg").to_radians(),
            shake_frequency: c.f64("shake_frequency"),
            shake_decay: c.f64("shake_decay"),
            shake_g_threshold: c.f64("shake_g_threshold"),
            shake_g_gain: c.f64("shake_g_gain"),
            shake_speed_gain: c.f64("shake_speed_gain"),
            shake_wheelspin_gain: c.f64("shake_wheelspin_gain"),
            shake_nitrous_gain: c.f64("shake_nitrous_gain"),
            gravity,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub transform: Transform3D,
    pub velocity: Vec3,
    pub half_length: f32,
    pub nitrous_delivering: bool,
    pub wheelspin_excess: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LookInput {
    pub stick: Option<f64>,
    pub current: bool,
}

#[derive(Clone, Debug)]
pub struct ChaseCamera {
    pub params: ChaseParams,
    pub transform: Transform3D,
    pub fov: f32,
    subject: Option<(String, u32)>,
    travel_dir: Option<Vec3>,
    seated_base: f64,
    look_yaw: f64,
    look_idle: f64,
    look_held: bool,
    look_pointer: Option<i32>,
    roll: f64,
    pitch: f64,
    shake_impulse: f64,
    shake_phase: f64,
    prev_vel: Vec3,
    have_prev_vel: bool,
}

fn slerp(a: Vec3, to: Vec3, weight: f32) -> Vec3 {
    let (sl, el) = (a.length_squared(), to.length_squared());
    if sl == 0.0 || el == 0.0 {
        return a.lerp(to, weight);
    }
    let axis = a.cross(to);
    let axis_sq = axis.length_squared();
    if axis_sq == 0.0 {
        return a.lerp(to, weight);
    }
    let axis = axis / axis_sq.sqrt();
    let start = sl.sqrt();
    let result = start + (el.sqrt() - start) * weight;
    let angle = a.cross(to).length().atan2(a.dot(to));
    a.rotated(axis, angle * weight) * (result / start)
}

fn looking_at(dir: Vec3, up: Vec3) -> Basis {
    let z = -dir.normalized();
    let x = up.cross(z).normalized();
    Basis::from_columns(x, z.cross(x), z)
}

impl ChaseCamera {
    pub fn new(params: ChaseParams) -> ChaseCamera {
        let fov = params.base_fov as f32;
        ChaseCamera {
            params,
            transform: Transform3D::IDENTITY,
            fov,
            subject: None,
            travel_dir: None,
            seated_base: f64::NAN,
            look_yaw: 0.0,
            look_idle: f64::INFINITY,
            look_held: false,
            look_pointer: None,
            roll: 0.0,
            pitch: 0.0,
            shake_impulse: 0.0,
            shake_phase: 0.0,
            prev_vel: Vec3::ZERO,
            have_prev_vel: false,
        }
    }

    pub fn follow(&mut self, subject: Option<(&str, u32)>) {
        if self.subject.as_ref().map(|(id, moved)| (id.as_str(), *moved)) != subject {
            self.subject = subject.map(|(id, moved)| (id.to_string(), moved));
            self.retarget();
        }
    }

    pub fn look_yaw(&self) -> f64 {
        self.look_yaw
    }

    pub fn look_by(&mut self, yaw: f64) {
        self.look_yaw = wrapf(self.look_yaw + yaw, -std::f64::consts::PI, std::f64::consts::PI);
        self.look_idle = 0.0;
    }

    pub fn mouse_motion(&mut self, relative_x: f64, may_look: bool, current: bool) {
        if current && may_look {
            self.look_by(-relative_x * self.params.look_mouse_sens);
        }
    }

    pub fn touch_pressed(&mut self, index: i32, on_controls: bool, current: bool) {
        if current && (self.look_pointer == Some(index) || self.look_pointer.is_none()) {
            self.look_pointer = if on_controls { None } else { Some(index) };
        }
    }

    pub fn touch_released(&mut self, index: i32, current: bool) {
        if current && self.look_pointer == Some(index) {
            self.look_pointer = None;
        }
    }

    pub fn touch_drag(&mut self, index: i32, relative_x: f64, current: bool) {
        if current && self.look_pointer == Some(index) {
            self.look_by(-relative_x * self.params.look_touch_sens);
        }
    }

    pub fn paused(&mut self) {
        self.look_pointer = None;
    }

    pub fn retarget(&mut self) {
        let ChaseCamera {
            params,
            fov,
            travel_dir,
            seated_base,
            roll,
            pitch,
            shake_impulse,
            shake_phase,
            have_prev_vel,
            prev_vel: _,
            transform: _,
            subject: _,
            look_yaw: _,
            look_idle: _,
            look_held: _,
            look_pointer: _,
        } = self;
        *fov = params.base_fov as f32;
        *travel_dir = None;
        *seated_base = f64::NAN;
        (*roll, *pitch) = (0.0, 0.0);
        (*shake_impulse, *shake_phase) = (0.0, 0.0);
        *have_prev_vel = false;
    }

    fn update_look(&mut self, look: LookInput, moving: bool, dt: f64) {
        let stick = look.stick.filter(|_| look.current);
        let let_go = std::mem::replace(&mut self.look_held, stick.is_some()) && stick.is_none();
        if let Some(yaw) = stick {
            self.look_yaw = yaw;
            return;
        }
        if let_go || !look.current {
            self.look_yaw = 0.0;
            self.look_idle = f64::INFINITY;
        }
        if !look.current {
            self.look_pointer = None;
            return;
        }
        if self.look_pointer.is_some() {
            self.look_idle = 0.0;
        } else {
            self.look_idle += dt;
        }
        if moving && self.look_idle > self.params.look_hold {
            let w = 1.0 - (-self.params.look_return * dt).exp();
            self.look_yaw += (0.0 - self.look_yaw) * w;
        }
    }

    fn eased_base(&mut self, base: f64, dt: f64) -> f64 {
        if self.seated_base.is_nan() || (base - self.seated_base).abs() > SNAP_M {
            self.seated_base = base;
        } else {
            let w = 1.0 - (-self.params.height_smoothing * dt).exp();
            self.seated_base += (base - self.seated_base) * w;
        }
        self.seated_base
    }

    fn aim_point(&self, t: &Target) -> Vec3 {
        let origin = t.transform.origin + Vec3::UP * (self.params.look_height as f32);
        if self.params.look_ahead_ratio == 0.0 {
            return origin;
        }
        let forward = -t.transform.basis.column(2);
        origin + forward * ((t.half_length as f64 * self.params.look_ahead_ratio) as f32)
    }

    fn rotate_local(&mut self, axis: Vec3, angle: f64) {
        self.transform.basis = self.transform.basis * Basis::axis_angle(axis, angle as f32);
    }

    pub fn tick(&mut self, t: &Target, look: LookInput, dt: f64) {
        let p = self.params.clone();
        let mut vel = t.velocity;
        vel.y = 0.0;
        let mut target_dir = self.travel_dir.unwrap_or(FORWARD);
        if vel.length() as f64 >= MIN_TRAVEL_SPEED {
            target_dir = vel.normalized();
        } else {
            let mut facing = -t.transform.basis.column(2);
            facing.y = 0.0;
            if facing.length() > 0.0 {
                target_dir = facing.normalized();
            }
        }

        let weight = 1.0 - (-p.smoothing * dt).exp();
        let travel_dir = self.travel_dir.map_or(target_dir, |from| slerp(from, target_dir, weight as f32).normalized());
        self.travel_dir = Some(travel_dir);
        self.update_look(look, vel.length() as f64 >= MIN_TRAVEL_SPEED, dt);
        let orbit_dir = travel_dir.rotated(Vec3::UP, self.look_yaw as f32);

        let speed = vel.length() as f64;
        let speed_frac = (speed / p.fov_speed.max(0.001)).clamp(0.0, 1.0);
        let mut target_fov = p.base_fov + p.fov_speed_boost * speed_frac;
        if p.fov_nitrous_boost != 0.0 && t.nitrous_delivering {
            target_fov += p.fov_nitrous_boost;
        }
        let fov_weight = 1.0 - (-p.fov_smoothing * dt).exp();
        let fov_now = self.fov as f64;
        self.fov = (fov_now + (target_fov - fov_now) * fov_weight) as f32;

        let half_base = p.base_fov.to_radians() * 0.5;
        let half_now = (self.fov as f64).to_radians() * 0.5;
        let full_ratio = half_base.tan() / half_now.tan().max(0.0001);
        let ratio = 1.0 + (full_ratio - 1.0) * p.dolly_mix;
        let distance = (p.distance + t.half_length as f64) * ratio;

        let origin = t.transform.origin;
        let height = distance * p.height_ratio;
        let horizontal = (distance * distance - height * height).max(0.0).sqrt();
        let mut pos = origin - orbit_dir * (horizontal as f32);
        pos.y = (self.eased_base(origin.y as f64, dt) + height) as f32;
        self.transform.origin = pos;

        let aim = self.aim_point(t);
        let to_target = aim - pos;
        if to_target.length() > 0.001 && to_target.normalized().dot(Vec3::UP).abs() < 0.999 {
            self.transform.basis = looking_at(to_target, Vec3::UP);
        }

        let accel_g = self.apply_gforce_tilt(t, dt);
        self.update_shake(t, vel, accel_g, dt);
    }

    fn apply_gforce_tilt(&mut self, t: &Target, dt: f64) -> f64 {
        let p = self.params.clone();
        let (mut target_roll, mut target_pitch, mut accel_g) = (0.0, 0.0, 0.0);
        if dt > 0.0 {
            let cur = t.velocity;
            if self.have_prev_vel {
                let accel = (cur - self.prev_vel) / (dt as f32);
                accel_g = accel.length() as f64 / p.gravity;
                let b = t.transform.basis;
                let lateral = accel.dot(b.column(0)) as f64;
                let longitudinal = accel.dot(-b.column(2)) as f64;
                target_roll = (lateral * p.tilt_roll_gain).to_radians().clamp(-p.tilt_max, p.tilt_max);
                target_pitch = (longitudinal * p.tilt_pitch_gain).to_radians().clamp(-p.tilt_max, p.tilt_max);
            }
            self.prev_vel = cur;
            self.have_prev_vel = true;
        }
        let w = 1.0 - (-p.tilt_smoothing * dt).exp();
        self.roll += (target_roll - self.roll) * w;
        self.pitch += (target_pitch - self.pitch) * w;
        self.rotate_local(Vec3::RIGHT, self.pitch);
        self.rotate_local(FORWARD, self.roll);
        accel_g
    }

    fn update_shake(&mut self, t: &Target, flat_vel: Vec3, accel_g: f64, dt: f64) {
        let p = self.params.clone();
        if p.shake_max <= 0.0 {
            return;
        }
        let spike = (accel_g - p.shake_g_threshold).max(0.0) * p.shake_g_gain;
        self.shake_impulse = (self.shake_impulse * (-p.shake_decay * dt).exp()).max(spike).clamp(0.0, 1.0);
        let mut intensity = self.shake_impulse;
        intensity += p.shake_speed_gain * (flat_vel.length() as f64 / p.fov_speed.max(0.001)).clamp(0.0, 1.0);
        if let Some(excess) = t.wheelspin_excess {
            intensity += p.shake_wheelspin_gain * excess;
        }
        if t.nitrous_delivering {
            intensity += p.shake_nitrous_gain;
        }
        let intensity = intensity.clamp(0.0, 1.0);
        if intensity <= 0.0 {
            return;
        }
        self.shake_phase += dt;
        let amplitude = p.shake_max * intensity;
        let w = std::f64::consts::TAU * p.shake_frequency * self.shake_phase;
        self.rotate_local(Vec3::RIGHT, amplitude * (w * 1.00).sin());
        self.rotate_local(Vec3::UP, amplitude * (w * 1.37 + 1.7).sin());
        self.rotate_local(FORWARD, amplitude * (w * 0.83 + 3.1).sin());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> ChaseCamera {
        let mut c = Config::defaults();
        c.set_num("shake_max_deg", 0.0).unwrap();
        ChaseCamera::new(ChaseParams::from_config(&c, 9.8))
    }

    fn car(velocity: Vec3) -> Target {
        Target { transform: Transform3D::IDENTITY, velocity, half_length: 2.0, nitrous_delivering: false, wheelspin_excess: None }
    }

    #[test]
    fn a_parked_car_is_followed_from_behind() {
        let mut c = cam();
        c.tick(&car(Vec3::ZERO), LookInput { stick: None, current: true }, 1.0 / 60.0);
        assert!(c.transform.origin.z > 0.0 && c.transform.origin.x.abs() < 1e-4);
    }

    #[test]
    fn the_swivel_returns_to_centre_and_is_dropped_off_the_chase_camera() {
        let mut c = cam();
        let look = LookInput { stick: None, current: true };
        c.look_by(1.0);
        for _ in 0..600 {
            c.tick(&car(Vec3::ZERO), look, 1.0 / 60.0);
        }
        assert_eq!(c.look_yaw(), 1.0);
        for _ in 0..600 {
            c.tick(&car(Vec3::new(0.0, 0.0, -10.0)), look, 1.0 / 60.0);
        }
        assert!(c.look_yaw().abs() < 1e-3);
        c.look_by(1.0);
        c.tick(&car(Vec3::ZERO), LookInput { stick: None, current: false }, 1.0 / 60.0);
        assert_eq!(c.look_yaw(), 0.0);
    }

    #[test]
    fn the_stick_turns_the_view_at_once_holds_it_and_lets_it_go_straight_back() {
        for deg in [90.0f64, -90.0, 180.0, 35.0, -140.0] {
            for velocity in [Vec3::ZERO, Vec3::new(0.0, 0.0, -10.0)] {
                let mut c = cam();
                let look = |stick| LookInput { stick, current: true };
                c.tick(&car(velocity), look(None), 1.0 / 60.0);
                let ahead = -c.transform.basis.column(2);
                for _ in 0..300 {
                    c.tick(&car(velocity), look(Some(deg.to_radians())), 1.0 / 60.0);
                    assert_eq!(c.look_yaw(), deg.to_radians());
                }
                let (want, got) = (ahead.rotated(Vec3::UP, deg.to_radians() as f32), -c.transform.basis.column(2));
                let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalized();
                let off = flat(want).dot(flat(got)).clamp(-1.0, 1.0).acos().to_degrees();
                assert!(off < 20.0, "{deg}: looks {off} degrees away from it, though it only leans towards the nose of the car");
                c.tick(&car(velocity), look(None), 1.0 / 60.0);
                assert_eq!(c.look_yaw(), 0.0, "{deg}: the view is forward the moment the stick is let go");
            }
        }
    }

    #[test]
    fn the_mouse_looks_only_when_allowed() {
        let mut c = cam();
        c.mouse_motion(10.0, false, true);
        c.mouse_motion(10.0, true, false);
        assert_eq!(c.look_yaw(), 0.0);
        c.mouse_motion(10.0, true, true);
        assert!(c.look_yaw() < 0.0);
    }

    #[test]
    fn only_a_finger_that_landed_off_the_controls_looks() {
        let mut c = cam();
        c.touch_pressed(1, true, true);
        c.touch_drag(1, 10.0, true);
        assert_eq!(c.look_yaw(), 0.0);
        c.touch_pressed(2, false, true);
        c.touch_drag(1, 10.0, true);
        assert_eq!(c.look_yaw(), 0.0);
        c.touch_drag(2, 10.0, true);
        assert!(c.look_yaw() < 0.0);
        c.touch_released(2, true);
        let yaw = c.look_yaw();
        c.touch_drag(2, 10.0, true);
        assert_eq!(c.look_yaw(), yaw);
    }

    #[test]
    fn a_view_held_still_by_a_finger_stays_a_moment_after_the_finger_lifts() {
        let mut c = cam();
        let look = LookInput { stick: None, current: true };
        let moving = car(Vec3::new(0.0, 0.0, -10.0));
        let dt = c.params.look_hold / 10.0;
        c.touch_pressed(1, false, true);
        c.touch_drag(1, 100.0, true);
        let held = c.look_yaw();
        for _ in 0..30 {
            c.tick(&moving, look, dt);
        }
        c.touch_released(1, true);
        for _ in 0..9 {
            c.tick(&moving, look, dt);
        }
        assert_eq!(c.look_yaw(), held, "the wait counts from the finger lifting");
        for _ in 0..3 {
            c.tick(&moving, look, dt);
        }
        assert!(c.look_yaw().abs() < held.abs());
    }

    #[test]
    fn retarget_drops_the_velocity_history() {
        let mut c = cam();
        let look = LookInput { stick: None, current: true };
        c.tick(&car(Vec3::new(40.0, 0.0, 0.0)), look, 1.0 / 60.0);
        c.retarget();
        c.tick(&car(Vec3::ZERO), look, 1.0 / 60.0);
        assert!(c.transform.basis.column(0).y.abs() < 1e-3, "no tilt spike from the old car's speed");
    }
}
