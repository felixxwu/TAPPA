//! The orbit camera that circles a shop or teleport point while its menu is open (`level_view.gd` `_start_orbit` / `_orbit_step`), as pure state. Time is passed in.

use crate::camera::manager::View;
use config::Config;
use gdcompat::{Basis, Transform3D, Vec3};

const HEIGHT_RATIO: f32 = 0.4;

pub struct Orbit {
    pub centre: Vec3,
    radius_m: f64,
    rad_s: f64,
    a0: f64,
    t0_s: f64,
}

impl Orbit {
    /// Starts circling `centre` from wherever the camera `from` is now.
    pub fn start(c: &Config, centre: Vec3, from: Vec3, now_s: f64) -> Orbit {
        let d = from - centre;
        Orbit {
            centre,
            radius_m: c.f64("level_shop_orbit_m"),
            rad_s: c.f64("level_shop_orbit_rad_s"),
            a0: (d.x as f64).atan2(d.z as f64),
            t0_s: now_s,
        }
    }

    /// Whether a request for `centre` is the orbit already running, so it should carry on rather than restart.
    pub fn is_for(&self, centre: Vec3) -> bool {
        (self.centre - centre).length_squared() < 1e-8
    }

    pub fn transform(&self, now_s: f64) -> Transform3D {
        let a = self.a0 + (now_s - self.t0_s) * self.rad_s;
        let pos = self.centre + Vec3::new(a.sin() as f32, HEIGHT_RATIO, a.cos() as f32) * self.radius_m as f32;
        let z = (pos - self.centre).normalized();
        let x = Vec3::UP.cross(z).normalized();
        Transform3D::new(Basis::from_columns(x, z.cross(x), z), pos)
    }
}

/// The slow circle round a car left standing: fades in from the driving camera, and any press drops it at once.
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

    /// While the window is unfocused there is no wait.
    pub fn set_away(&mut self, away: bool) {
        if self.away != away {
            self.away = away;
            self.reset();
        }
    }

    /// The camera to use instead of `view`, once the car at `car` has been left alone long enough, or at once if the player is away.
    pub fn step(&mut self, c: &Config, car: Vec3, view: &View, now_s: f64) -> Option<Transform3D> {
        let since = *self.since_s.get_or_insert(now_s);
        let wait = if self.away { 0.0 } else { c.f64("level_idle_orbit_after_s") };
        let t = now_s - since - wait;
        if t < 0.0 {
            return None;
        }
        let from = view.transform;
        let orbit = self.orbit.get_or_insert_with(|| Orbit { radius_m: c.f64("level_idle_orbit_m"), rad_s: c.f64("level_idle_orbit_rad_s"), ..Orbit::start(c, car, from.origin, now_s) });
        let to = orbit.transform(now_s);
        let w = (t / c.f64("level_idle_orbit_blend_s")).clamp(0.0, 1.0) as f32;
        let w = w * w * (3.0 - 2.0 * w);
        let z = from.basis.column(2).lerp(to.basis.column(2), w).normalized();
        let x = Vec3::UP.cross(z).normalized();
        Some(Transform3D::new(Basis::from_columns(x, z.cross(x), z), from.origin.lerp(to.origin, w)))
    }
}
