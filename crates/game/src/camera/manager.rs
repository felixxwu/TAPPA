//! Which camera is in use (port of `camera_manager.gd`): the cycle order, the saved choice, and the bonnet camera's pose on the car.

use config::Config;
use gdcompat::{Transform3D, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Chase = 0,
    Bonnet = 1,
    Cockpit = 2,
}

/// Cycle order; the first entry is the default for a fresh profile.
pub const ORDER: [Mode; 3] = [Mode::Chase, Mode::Bonnet, Mode::Cockpit];

/// The `Save` setting key the chosen mode is stored under (the mode's integer).
pub const SETTING_KEY: &str = "camera_mode";

/// Settings-page rows, in cycle order.
pub const MODES: [(Mode, &str, &str); 3] = [
    (Mode::Chase, "Chase", "Third-person camera that follows behind the car."),
    (Mode::Bonnet, "Bonnet", "Hood-mounted view looking straight ahead."),
    (Mode::Cockpit, "Cockpit", "From the driver's seat, with dash and steering wheel."),
];

/// A camera's pose and field of view for the renderer.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub transform: Transform3D,
    pub fov: f32,
}

#[derive(Clone, Debug)]
pub struct CameraManager {
    index: usize,
    bonnet_offset: Vec3,
    bonnet_fov: f32,
    cockpit_offset: Vec3,
    cockpit_fov: f32,
}

fn vec3(c: &Config, name: &str) -> Vec3 {
    let l = c.get(name).and_then(|v| v.as_list()).unwrap_or_else(|| panic!("config field {name} is missing or not a list"));
    let n = |i: usize| l[i].as_f64().unwrap_or_else(|| panic!("config field {name}[{i}] is not a number")) as f32;
    Vec3::new(n(0), n(1), n(2))
}

/// A car's own `bonnet_cam_offset` (car-local metres) from its catalogue row; zero when it has none.
pub fn per_car_offset(row: Option<&config::Value>) -> Vec3 {
    let Some(l) = row.and_then(|r| r.get("bonnet_cam_offset")).and_then(|v| v.as_list()) else { return Vec3::ZERO };
    let n = |i: usize| l.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    Vec3::new(n(0), n(1), n(2))
}

impl CameraManager {
    /// `saved` is the profile's `camera_mode`, or `None` when unset; an unknown value falls back to the default.
    pub fn new(cfg: &Config, saved: Option<i64>) -> CameraManager {
        let mut m = CameraManager { index: 0, bonnet_offset: Vec3::ZERO, bonnet_fov: 0.0, cockpit_offset: Vec3::ZERO, cockpit_fov: 0.0 };
        m.refresh_bonnet(cfg);
        m.activate_current(saved);
        m
    }

    pub fn mode(&self) -> Mode {
        ORDER[self.index]
    }

    pub fn index(&self) -> usize {
        self.index
    }

    /// Advance to the next mode, wrapping. The caller persists `mode() as i64` under `SETTING_KEY`.
    pub fn cycle(&mut self) -> Mode {
        self.index = (self.index + 1) % ORDER.len();
        self.mode()
    }

    /// Jump to `mode` (the settings page). An integer that is not a mode changes nothing and returns `false`.
    pub fn set_mode(&mut self, mode: i64) -> bool {
        match ORDER.iter().position(|m| *m as i64 == mode) {
            Some(i) => {
                self.index = i;
                true
            }
            None => false,
        }
    }

    /// Hand control back to the player's chosen mode after another system borrowed the view; re-reads the saved choice.
    pub fn activate_current(&mut self, saved: Option<i64>) {
        self.index = saved.and_then(|s| ORDER.iter().position(|m| *m as i64 == s)).unwrap_or(0);
    }

    /// Re-read the bonnet offset and fov from the config.
    pub fn refresh_bonnet(&mut self, cfg: &Config) {
        self.bonnet_offset = vec3(cfg, "bonnet_offset");
        self.bonnet_fov = cfg.f64("bonnet_fov") as f32;
        self.cockpit_offset = vec3(cfg, "cockpit_offset");
        self.cockpit_fov = cfg.f64("cockpit_fov") as f32;
    }

    /// The cockpit camera: the driver's eye at the same place in every car (`cockpit_offset`, car-local).
    pub fn cockpit_view(&self, car: &Transform3D) -> View {
        View { transform: *car * Transform3D::new(gdcompat::Basis::IDENTITY, self.cockpit_offset), fov: self.cockpit_fov }
    }

    /// The bonnet camera: the car's transform times the shared offset plus the car's own `bonnet_cam_offset` (car-local).
    pub fn bonnet_view(&self, car: &Transform3D, per_car_offset: Vec3) -> View {
        let local = Transform3D::new(gdcompat::Basis::IDENTITY, self.bonnet_offset + per_car_offset);
        View { transform: *car * local, fov: self.bonnet_fov }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_visits_every_mode_and_wraps() {
        let mut m = CameraManager::new(&Config::defaults(), None);
        assert_eq!(m.mode(), ORDER[0]);
        let seen: Vec<Mode> = (0..ORDER.len()).map(|_| m.cycle()).collect();
        assert_eq!(seen.last(), Some(&ORDER[0]));
        for mode in ORDER {
            assert!(seen.contains(&mode));
        }
    }

    #[test]
    fn set_mode_and_saved_choice_ignore_unknown_values() {
        let mut m = CameraManager::new(&Config::defaults(), Some(Mode::Bonnet as i64));
        assert_eq!(m.mode(), Mode::Bonnet);
        assert!(!m.set_mode(99));
        assert_eq!(m.mode(), Mode::Bonnet);
        assert!(m.set_mode(Mode::Chase as i64));
        assert_eq!(m.mode(), Mode::Chase);
        m.activate_current(Some(99));
        assert_eq!(m.mode(), ORDER[0]);
    }

    #[test]
    fn per_car_offset_is_read_from_the_cars_catalogue_row() {
        use config::Value::{Float, List, Map};
        let row = Map(vec![("bonnet_cam_offset".to_string(), List(vec![Float(0.0), Float(0.4), Float(-1.0)]))]);
        assert_eq!(per_car_offset(Some(&row)), Vec3::new(0.0, 0.4, -1.0));
        assert_eq!(per_car_offset(None), Vec3::ZERO);
    }

    #[test]
    fn bonnet_sits_above_and_ahead_of_a_synthetic_car() {
        let m = CameraManager::new(&Config::defaults(), None);
        let v = m.bonnet_view(&Transform3D::new(gdcompat::Basis::IDENTITY, Vec3::ZERO), Vec3::ZERO).transform.origin;
        assert!(v.y > 0.2 && v.z < 0.0, "above the car's centre and toward the nose (-Z): {v:?}");
    }

    #[test]
    fn bonnet_view_sits_in_the_cars_frame() {
        let m = CameraManager::new(&Config::defaults(), None);
        let car = Transform3D::new(gdcompat::Basis::IDENTITY, Vec3::new(10.0, 0.0, 0.0));
        let a = m.bonnet_view(&car, Vec3::ZERO).transform.origin;
        let b = m.bonnet_view(&car, Vec3::new(0.0, 1.0, 0.0)).transform.origin;
        assert!((b.y - a.y - 1.0).abs() < 1e-6 && (a.x - 10.0).abs() < 2.0);
    }
}
