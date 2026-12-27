//! The orbit camera that circles the car while a run page is open, the flight from it to the driving camera, and the idle orbit after the player stops touching the controls, as pure state. Time is passed in.

use crate::camera::manager::View;
use config::Config;
use gdcompat::{lerpf, smoothstep, wrapf, Basis, Transform3D, Vec3};
use std::f64::consts::PI;

const HEIGHT_RATIO: f32 = 0.4;

pub struct Orbit {
    pub centre: Vec3,
    radius_m: f64,
    rad_s: f64,
    a0: f64,
    t0_s: f64,
}

impl Orbit {
    pub fn start(c: &Config, centre: Vec3, from: Vec3, now_s: f64) -> Orbit {
        Orbit::start_at(c, centre, from, now_s, c.f64("level_shop_orbit_m"))
    }

    pub fn start_at(c: &Config, centre: Vec3, from: Vec3, now_s: f64, radius_m: f64) -> Orbit {
        let d = from - centre;
        Orbit {
            centre,
            radius_m,
            rad_s: c.f64("level_shop_orbit_rad_s"),
            a0: (d.x as f64).atan2(d.z as f64),
            t0_s: now_s,
        }
    }

    pub fn round_wreck(c: &Config, centre: Vec3, from_rad: f64) -> Orbit {
        Orbit { centre, radius_m: c.f64("wreck_orbit_m"), rad_s: c.f64("wreck_orbit_rad_s"), a0: from_rad, t0_s: 0.0 }
    }

    pub fn transform_moved(&self, now_s: f64, moved: impl Fn(Vec3) -> Vec3) -> Transform3D {
        let eye = moved(self.transform(now_s).origin);
        let z = (eye - self.centre).normalized();
        let x = Vec3::UP.cross(z).normalized();
        Transform3D::new(Basis::from_columns(x, z.cross(x), z), eye)
    }

    pub fn radius_m(&self) -> f64 {
        self.radius_m
    }

    pub fn is_for(&self, centre: Vec3) -> bool {
        (self.centre - centre).length_squared() < 1e-8
    }

    pub fn transform(&self, now_s: f64) -> Transform3D {
        self.at_angle(self.angle(now_s))
    }

    fn angle(&self, now_s: f64) -> f64 {
        self.a0 + (now_s - self.t0_s) * self.rad_s
    }

    fn at_angle(&self, a: f64) -> Transform3D {
        let pos = self.centre + Vec3::new(a.sin() as f32, HEIGHT_RATIO, a.cos() as f32) * self.radius_m as f32;
        let z = (pos - self.centre).normalized();
        let x = Vec3::UP.cross(z).normalized();
        Transform3D::new(Basis::from_columns(x, z.cross(x), z), pos)
    }
}

pub struct FlyIn {
    orbit: Orbit,
    fov: f32,
    t0_s: f64,
    length_s: f64,
    turn: f64,
}

impl FlyIn {
    pub fn length_s(c: &Config) -> f64 {
        c.f64("run_fly_in_s").min(c.f64("run_countdown_s"))
    }

    pub fn new(c: &Config, orbit: Orbit, fov: f32, now_s: f64) -> FlyIn {
        FlyIn { orbit, fov, t0_s: now_s, length_s: FlyIn::length_s(c), turn: 0.0 }
    }

    pub fn step(&mut self, view: &View, now_s: f64) -> Option<View> {
        let t = now_s - self.t0_s;
        if t >= self.length_s {
            return None;
        }
        let to = view.transform;
        let back = to.basis.column(2);
        let angle = self.orbit.angle(now_s);
        let left = (back.x as f64).atan2(back.z as f64) - angle;
        self.turn += wrapf(left - self.turn, -PI, PI);
        let w = smoothstep(0.0, self.length_s, t);
        let from = self.orbit.at_angle(angle + self.turn * w);
        let mut origin = from.origin.lerp(to.origin, w as f32);
        origin.y = lerpf(from.origin.y as f64, to.origin.y as f64, w * w * w) as f32;
        let w = w as f32;
        let z = from.basis.column(2).lerp(back, w).normalized();
        let x = Vec3::UP.lerp(to.basis.column(1), w).cross(z).normalized();
        Some(View { transform: Transform3D::new(Basis::from_columns(x, z.cross(x), z), origin), fov: self.fov + (view.fov - self.fov) * w })
    }
}

#[derive(Default)]
pub struct IdleOrbit {
    since_s: Option<f64>,
    orbit: Option<Orbit>,
    away: bool,
}

impl IdleOrbit {
    pub fn reset(&mut self) {
        *self = IdleOrbit { away: self.away, ..Default::default() };
    }

    pub fn set_away(&mut self, away: bool) {
        if self.away != away {
            self.away = away;
            self.reset();
        }
    }

    pub fn step(&mut self, c: &Config, car: Vec3, view: &View, now_s: f64) -> Option<Transform3D> {
        let since = *self.since_s.get_or_insert(now_s);
        let wait = if self.away { 0.0 } else { c.f64("level_idle_orbit_after_s") };
        let t = now_s - since - wait;
        if t < 0.0 {
            return None;
        }
        let from = view.transform;
        let orbit = self.orbit.get_or_insert_with(|| Orbit { radius_m: c.f64("level_idle_orbit_m"), rad_s: c.f64("level_idle_orbit_rad_s"), ..Orbit::start(c, car, car + from.basis.column(2), now_s) });
        let to = orbit.transform(now_s);
        let w = smoothstep(0.0, c.f64("level_idle_orbit_blend_s"), t) as f32;
        let z = from.basis.column(2).lerp(to.basis.column(2), w).normalized();
        let x = Vec3::UP.cross(z).normalized();
        Some(Transform3D::new(Basis::from_columns(x, z.cross(x), z), from.origin.lerp(to.origin, w)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wreck_orbit_moved_out_of_the_way_still_looks_at_the_car() {
        let c = Config::defaults();
        let centre = Vec3::new(5.0, 2.0, -3.0);
        let orbit = Orbit::round_wreck(&c, centre, 0.0);
        let free = orbit.transform_moved(1.0, |eye| eye);
        assert_eq!(free.origin, orbit.transform(1.0).origin);
        let high = orbit.transform_moved(1.0, |eye| Vec3::new(eye.x, 40.0, eye.z));
        assert_eq!(high.origin.y, 40.0);
        let ahead = -high.basis.column(2);
        assert!(ahead.dot((centre - high.origin).normalized()) > 0.9999);
    }
}
