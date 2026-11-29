//! The orbit camera that circles a shop or teleport point while its menu is open (`level_view.gd` `_start_orbit` / `_orbit_step`), as pure state. Time is passed in.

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
