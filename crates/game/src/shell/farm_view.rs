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

fn inside(poly: &[(f64, f64)], x: f64, z: f64) -> bool {
    let mut inside = false;
    for (i, a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        if (a.1 > z) != (b.1 > z) && x < a.0 + (z - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            inside = !inside;
        }
    }
    inside
}

/// Whether the ground point (x, z) lies in any of the level save's crop plots.
pub fn on_a_plot(json: &Value, x: f64, z: f64) -> bool {
    json["plots"].as_array().into_iter().flatten().any(|p| {
        let pts: Vec<(f64, f64)> = p["pts"].as_array().into_iter().flatten().filter_map(|q| Some((q["x"].as_f64()?, q["z"].as_f64()?))).collect();
        inside(&pts, x, z)
    })
}

/// A farm's crop plots as ground polygons (x, z), and the one the player has picked.
#[derive(Default)]
pub struct Plots {
    pub polys: Vec<Vec<(f64, f64)>>,
    pub sel: Option<usize>,
    /// Each polygon's index in the level save's `plots`.
    pub ids: Vec<usize>,
}

impl Plots {
    /// The plots of farm `farm` in the level save's `plots`, with the first picked.
    pub fn from_json(json: &Value, farm: &Value) -> Plots {
        let (ids, polys): (Vec<usize>, Vec<Vec<(f64, f64)>>) = json["plots"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, p)| p["farm"] == *farm)
            .filter_map(|(i, p)| Some((i, p["pts"].as_array()?.iter().map(|q| Some((q["x"].as_f64()?, q["z"].as_f64()?))).collect::<Option<_>>()?)))
            .unzip();
        Plots { sel: (!polys.is_empty()).then_some(0), polys, ids }
    }

    /// The middle of polygon `i` on the ground.
    pub fn centre(&self, i: usize) -> (f64, f64) {
        let n = self.polys[i].len() as f64;
        (self.polys[i].iter().map(|p| p.0).sum::<f64>() / n, self.polys[i].iter().map(|p| p.1).sum::<f64>() / n)
    }

    /// The plot whose polygon holds the ground point (x, z).
    pub fn at(&self, x: f64, z: f64) -> Option<usize> {
        self.polys.iter().position(|poly| inside(poly, x, z))
    }

    /// Picks the nearest plot lying within 60 degrees of the ground direction (dx, dz) from the picked one; stays put if none does.
    pub fn step(&mut self, dx: f64, dz: f64) {
        let Some(from) = self.sel else {
            self.sel = (!self.polys.is_empty()).then_some(0);
            return;
        };
        let (c, len) = (self.centre(from), dx.hypot(dz).max(1e-9));
        let best = (0..self.polys.len())
            .filter(|&j| j != from)
            .filter_map(|j| {
                let k = self.centre(j);
                let (vx, vz) = (k.0 - c.0, k.1 - c.1);
                let d = vx.hypot(vz).max(1e-9);
                ((vx * dx + vz * dz) / (d * len) > 0.5).then_some((d, j))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, j)) = best {
            self.sel = Some(j);
        }
    }

    /// The picked plot's edge as points `lift` metres over the ground, at most `spacing` apart.
    pub fn outline(&self, ground: &dyn Fn(f64, f64) -> f64, spacing: f64, lift: f64) -> Vec<[f32; 3]> {
        let Some(poly) = self.sel.map(|i| &self.polys[i]) else { return Vec::new() };
        let mut out = Vec::new();
        for (i, a) in poly.iter().enumerate() {
            let b = poly[(i + 1) % poly.len()];
            let n = ((b.0 - a.0).hypot(b.1 - a.1) / spacing).ceil().max(1.0) as usize;
            for k in 0..n {
                let t = k as f64 / n as f64;
                let (x, z) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                out.push([x as f32, (ground(x, z) + lift) as f32, z as f32]);
            }
        }
        out
    }
}

/// Where the camera ray through screen point `ndc` (x right, y up, both -1..1) meets the ground, or `None` if it points skyward.
pub fn ground_hit(eye: &Pose, ndc: (f32, f32), aspect: f32, ground: &dyn Fn(f64, f64) -> f64) -> Option<(f64, f64)> {
    let (t, fov) = eye;
    let h = (fov.to_radians() * 0.5).tan();
    let dir = t.basis.column(0) * (ndc.0 * h * aspect) + t.basis.column(1) * (ndc.1 * h) - t.basis.column(2);
    if dir.y >= -1e-4 {
        return None;
    }
    let mut y = ground(t.origin.x as f64, t.origin.z as f64);
    let mut hit = (0.0, 0.0);
    for _ in 0..3 {
        let k = (y as f32 - t.origin.y) / dir.y;
        hit = ((t.origin.x + dir.x * k) as f64, (t.origin.z + dir.z * k) as f64);
        y = ground(hit.0, hit.1);
    }
    Some(hit)
}

/// Where world point `p` shows on screen as seen by `eye`, in `ground_hit`'s coordinates; `None` behind the camera.
pub fn project(eye: &Pose, p: Vec3, aspect: f32) -> Option<(f32, f32)> {
    let (t, fov) = eye;
    let h = (fov.to_radians() * 0.5).tan();
    let d = p - t.origin;
    let dot = |i: usize| {
        let c = t.basis.column(i);
        c.x * d.x + c.y * d.y + c.z * d.z
    };
    let ahead = -dot(2);
    (ahead > 0.0).then(|| (dot(0) / (ahead * h * aspect), dot(1) / (ahead * h)))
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

    fn two_plots() -> Plots {
        let sq = |x: f64| vec![(x, 0.0), (x + 10.0, 0.0), (x + 10.0, 10.0), (x, 10.0)];
        Plots { polys: vec![sq(0.0), sq(30.0)], sel: Some(0), ids: vec![0, 1] }
    }

    #[test]
    fn points_pick_the_plot_they_are_in() {
        let p = two_plots();
        assert_eq!((p.at(5.0, 5.0), p.at(35.0, 5.0), p.at(20.0, 5.0)), (Some(0), Some(1), None));
    }

    #[test]
    fn only_ground_inside_a_saved_plot_is_on_a_plot() {
        let json = serde_json::json!({ "plots": [{ "pts": [{ "x": 0, "z": 0 }, { "x": 10, "z": 0 }, { "x": 10, "z": 10 }, { "x": 0, "z": 10 }] }] });
        assert!(on_a_plot(&json, 5.0, 5.0) && !on_a_plot(&json, 15.0, 5.0));
    }

    #[test]
    fn stepping_moves_to_the_plot_in_that_direction_and_stays_when_there_is_none() {
        let mut p = two_plots();
        p.step(0.0, -1.0);
        assert_eq!(p.sel, Some(0));
        p.step(1.0, 0.0);
        assert_eq!(p.sel, Some(1));
        p.step(1.0, 0.0);
        assert_eq!(p.sel, Some(1));
        p.step(-1.0, 0.0);
        assert_eq!(p.sel, Some(0));
    }

    #[test]
    fn the_outline_follows_the_ground_and_closes_the_polygon() {
        let o = two_plots().outline(&|x, _| x, 2.0, 0.5);
        assert!(o.len() >= 20 && o.iter().all(|p| (p[1] - (p[0] + 0.5)).abs() < 1e-4));
    }

    #[test]
    fn a_camera_looking_straight_down_hits_the_ground_under_the_screen_centre() {
        let eye = (look(Vec3::new(0.0, -1.0, 0.0), Vec3::new(3.0, 50.0, 4.0)), 60.0);
        let hit = ground_hit(&eye, (0.0, 0.0), 1.5, &|_, _| 0.0).unwrap();
        assert!((hit.0 - 3.0).abs() < 1e-3 && (hit.1 - 4.0).abs() < 1e-3);
        let sky = (look(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 5.0, 0.0)), 60.0);
        assert!(ground_hit(&sky, (0.0, 0.0), 1.5, &|_, _| 0.0).is_none());
    }

    #[test]
    fn a_projected_ground_hit_lands_back_on_its_screen_point() {
        let eye = cam().pose(0.0);
        let (x, z) = ground_hit(&eye, (0.3, -0.2), 1.5, &|_, _| 0.0).unwrap();
        let (u, v) = project(&eye, Vec3::new(x as f32, 0.0, z as f32), 1.5).unwrap();
        assert!((u - 0.3).abs() < 1e-3 && (v + 0.2).abs() < 1e-3);
        assert!(project(&eye, eye.0.origin + eye.0.basis.column(2), 1.5).is_none());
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
