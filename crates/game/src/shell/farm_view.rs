//! A farm's fixed top-down camera and the smooth flight to it and back, as pure state; time is passed in.

use gdcompat::{Basis, Transform3D, Vec3};
use serde_json::Value;

const FLIGHT_S: f64 = 1.4;

/// One `farmCameras` entry of the level save.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FarmCamera {
    pub x: f64,
    pub z: f64,
    pub h: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub fov: f64,
}

pub type Pose = (Transform3D, f32);

impl FarmCamera {
    pub fn from_json(j: &Value) -> Option<Self> {
        Some(FarmCamera { x: j["x"].as_f64()?, z: j["z"].as_f64()?, h: j["h"].as_f64()?, yaw: j["yaw"].as_f64()?, pitch: j["pitch"].as_f64()?, fov: j["fov"].as_f64()? })
    }

    /// The camera on the ground at (x, z) `h` metres up, looking along compass `yaw` and `pitch` degrees below the horizon.
    pub fn pose(&self, ground: f64) -> Pose {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        let forward = Vec3::new((y.sin() * p.cos()) as f32, -p.sin() as f32, (-y.cos() * p.cos()) as f32);
        (look(forward, Vec3::new(self.x as f32, (ground + self.h) as f32, self.z as f32)), self.fov as f32)
    }
}

fn look(forward: Vec3, at: Vec3) -> Transform3D {
    let z = -forward;
    let x = Vec3::UP.cross(z).normalized();
    Transform3D::new(Basis::from_columns(x, z.cross(x), z), at)
}

fn blend(a: &Pose, b: &Pose, w: f32) -> Pose {
    let w = w * w * (3.0 - 2.0 * w);
    let z = a.0.basis.column(2).lerp(b.0.basis.column(2), w).normalized();
    (look(-z, a.0.origin.lerp(b.0.origin, w)), a.1 + (b.1 - a.1) * w)
}

/// The camera gliding from where it is to a farm's view, and back to the driving camera.
pub struct Flight {
    from: Pose,
    to: Pose,
    t0_s: f64,
    leaving: bool,
}

impl Flight {
    pub fn start(from: Pose, to: Pose, now_s: f64) -> Flight {
        Flight { from, to, t0_s: now_s, leaving: false }
    }

    fn progress(&self, now_s: f64) -> f32 {
        ((now_s - self.t0_s) / FLIGHT_S).clamp(0.0, 1.0) as f32
    }

    /// The flight home has finished, so the driving camera is back.
    pub fn landed(&self, now_s: f64) -> bool {
        self.leaving && self.progress(now_s) >= 1.0
    }

    /// The camera now; while leaving it heads for `live`, the driving camera. `true` once the flight home has landed.
    pub fn eye(&self, live: &Pose, now_s: f64) -> (Pose, bool) {
        let w = self.progress(now_s);
        if self.leaving {
            (blend(&self.from, live, w), w >= 1.0)
        } else {
            (blend(&self.from, &self.to, w), false)
        }
    }

    /// Turns back from wherever the flight has got to.
    pub fn leave(&mut self, live: &Pose, now_s: f64) {
        if !self.leaving {
            self.from = self.eye(live, now_s).0;
            self.t0_s = now_s;
            self.leaving = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> FarmCamera {
        FarmCamera { x: 10.0, z: 20.0, h: 30.0, yaw: 90.0, pitch: 45.0, fov: 55.0 }
    }

    #[test]
    fn the_pose_sits_above_the_ground_and_looks_down_along_the_yaw() {
        let (t, fov) = cam().pose(5.0);
        assert_eq!(fov, 55.0);
        assert!((t.origin.y - 35.0).abs() < 1e-4 && (t.origin.x - 10.0).abs() < 1e-4 && (t.origin.z - 20.0).abs() < 1e-4);
        let forward = -t.basis.column(2);
        assert!(forward.x > 0.5 && forward.y < -0.5 && forward.z.abs() < 1e-4, "east and down: {forward:?}");
    }

    #[test]
    fn the_flight_goes_from_the_start_to_the_farm_and_back_to_the_live_camera() {
        let live = (Transform3D::new(Basis::IDENTITY, Vec3::new(0.0, 2.0, 0.0)), 70.0);
        let to = cam().pose(0.0);
        let mut f = Flight::start(live, to, 0.0);
        assert_eq!(f.eye(&live, 0.0).0 .0.origin, live.0.origin);
        let mid = f.eye(&live, FLIGHT_S / 2.0).0 .0.origin;
        assert!(mid.y > 2.0 && mid.y < to.0.origin.y, "partway up");
        assert!((f.eye(&live, FLIGHT_S + 1.0).0 .0.origin - to.0.origin).length() < 1e-3);
        f.leave(&live, 10.0);
        assert!(!f.eye(&live, 10.0).1);
        let (end, done) = f.eye(&live, 10.0 + FLIGHT_S);
        assert!(done && (end.0.origin - live.0.origin).length() < 1e-3 && (end.1 - 70.0).abs() < 1e-3);
    }
}
