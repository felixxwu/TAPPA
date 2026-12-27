//! Which camera is in use: the cycle order, the saved choice, and the bonnet camera's pose on the car.

use config::Config;
use gdcompat::{Basis, Transform3D, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Chase = 0,
    Bonnet = 1,
    Cockpit = 2,
}

pub const SETTING_KEY: &str = "camera_mode";

pub const MODES: [(Mode, &str, &str); 3] = [
    (Mode::Chase, "Chase", "Third-person camera that follows behind the car."),
    (Mode::Bonnet, "Bonnet", "Hood-mounted view looking straight ahead."),
    (Mode::Cockpit, "Cockpit", "From the driver's seat, with dash and steering wheel."),
];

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
    look_seat: f32,
    look_clearance: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub yaw: f32,
    pub half_width: f32,
    pub half_length: f32,
}

fn vec3(c: &Config, name: &str) -> Vec3 {
    let l = c.get(name).and_then(|v| v.as_list()).unwrap_or_else(|| panic!("config field {name} is missing or not a list"));
    let n = |i: usize| l[i].as_f64().unwrap_or_else(|| panic!("config field {name}[{i}] is not a number")) as f32;
    Vec3::new(n(0), n(1), n(2))
}

fn index_of(mode: i64) -> Option<usize> {
    MODES.iter().position(|m| m.0 as i64 == mode)
}

pub fn per_car_offset(row: Option<&config::Value>) -> Vec3 {
    let Some(l) = row.and_then(|r| r.get("bonnet_cam_offset")).and_then(|v| v.as_list()) else { return Vec3::ZERO };
    let n = |i: usize| l.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    Vec3::new(n(0), n(1), n(2))
}

impl CameraManager {
    pub fn new(cfg: &Config, saved: Option<i64>) -> CameraManager {
        let mut m = CameraManager { index: 0, bonnet_offset: Vec3::ZERO, bonnet_fov: 0.0, cockpit_offset: Vec3::ZERO, cockpit_fov: 0.0, look_seat: 0.0, look_clearance: 0.0 };
        m.refresh_bonnet(cfg);
        m.activate_current(saved);
        m
    }

    pub fn mode(&self) -> Mode {
        MODES[self.index].0
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn cycle(&mut self) -> Mode {
        self.index = (self.index + 1) % MODES.len();
        self.mode()
    }

    pub fn set_mode(&mut self, mode: i64) -> bool {
        match index_of(mode) {
            Some(i) => {
                self.index = i;
                true
            }
            None => false,
        }
    }

    pub fn activate_current(&mut self, saved: Option<i64>) {
        self.index = saved.and_then(index_of).unwrap_or(0);
    }

    pub fn refresh_bonnet(&mut self, cfg: &Config) {
        self.bonnet_offset = vec3(cfg, "bonnet_offset");
        self.bonnet_fov = cfg.f64("bonnet_fov") as f32;
        self.cockpit_offset = vec3(cfg, "cockpit_offset");
        self.cockpit_fov = cfg.f64("cockpit_fov") as f32;
        self.look_seat = cfg.f64("look_seat_deg").to_radians() as f32;
        self.look_clearance = cfg.f64("look_clearance_m") as f32;
    }

    pub fn cockpit_view(&self, car: &Transform3D) -> View {
        View { transform: *car * Transform3D::new(Basis::IDENTITY, self.cockpit_offset), fov: self.cockpit_fov }
    }

    pub fn look_round(&self, car: &Transform3D, view: View, look: Look) -> View {
        let way = Vec3::new(-look.yaw.sin(), 0.0, -look.yaw.cos());
        let mut local = car.inverse() * view.transform;
        if look.yaw.abs() > self.look_seat {
            let to_edge = |from: f32, way: f32, half: f32| if way == 0.0 { f32::INFINITY } else { ((half + self.look_clearance) * way.signum() - from) / way };
            let out = to_edge(local.origin.x, way.x, look.half_width).min(to_edge(local.origin.z, way.z, look.half_length));
            local.origin = local.origin + way * out.max(0.0);
        }
        local.basis = Basis::axis_angle(Vec3::UP, look.yaw) * local.basis;
        View { transform: *car * local, fov: view.fov }
    }

    pub fn bonnet_view(&self, car: &Transform3D, per_car_offset: Vec3) -> View {
        let local = Transform3D::new(Basis::IDENTITY, self.bonnet_offset + per_car_offset);
        View { transform: *car * local, fov: self.bonnet_fov }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_visits_every_mode_and_wraps() {
        let mut m = CameraManager::new(&Config::defaults(), None);
        assert_eq!(m.mode(), MODES[0].0);
        let seen: Vec<Mode> = (0..MODES.len()).map(|_| m.cycle()).collect();
        assert_eq!(seen.last(), Some(&MODES[0].0));
        for (mode, ..) in MODES {
            assert!(seen.contains(&mode));
        }
    }

    #[test]
    fn looking_round_from_the_car_leaves_none_of_the_body_in_the_picture() {
        const WIDE_SCREEN: f32 = 16.0 / 9.0;
        let mut cfg = Config::defaults();
        cfg.set_num("look_seat_deg", 15.0).unwrap();
        cfg.set_num("look_clearance_m", 0.5).unwrap();
        let m = CameraManager::new(&cfg, None);
        let car = Transform3D::new(Basis::axis_angle(Vec3::UP, 0.7), Vec3::new(100.0, 5.0, -40.0));
        for (half_width, half_length) in [(0.75, 1.7), (1.0, 2.6)] {
            for seat in [m.cockpit_view(&car), m.bonnet_view(&car, Vec3::ZERO)] {
                let half_picture = ((seat.fov.to_radians() * 0.5).tan() * WIDE_SCREEN).atan().to_degrees();
                let ahead = m.look_round(&car, seat, Look { yaw: 0.0, half_width, half_length });
                assert!((ahead.transform.origin - seat.transform.origin).length() < 1e-4);
                for deg in (-180..=180).step_by(5).filter(|d: &i32| d.abs() > 15) {
                    let yaw = (deg as f32).to_radians();
                    let v = m.look_round(&car, seat, Look { yaw, half_width, half_length });
                    assert_eq!(v.fov, seat.fov);
                    let want = (-seat.transform.basis.column(2)).rotated(Vec3::UP, yaw);
                    assert!((want + v.transform.basis.column(2)).length() < 1e-4, "{deg}: looks the wrong way");
                    for (x, z) in (0..=20).flat_map(|i| {
                        let t = i as f32 / 10.0 - 1.0;
                        [(half_width, t * half_length), (-half_width, t * half_length), (t * half_width, half_length), (t * half_width, -half_length)]
                    }) {
                        let to = car.xform(Vec3::new(x, v.transform.origin.y - car.origin.y, z)) - v.transform.origin;
                        let off = want.dot(to.normalized()).clamp(-1.0, 1.0).acos().to_degrees();
                        assert!(off > half_picture, "{deg}: the body at {x}, {z} is {off} degrees from the middle of the picture");
                    }
                }
            }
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
        assert_eq!(m.mode(), MODES[0].0);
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
