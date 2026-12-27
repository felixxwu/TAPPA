//! Suspension geometry: where a wheel points and sits for a given suspension travel and rack angle.

use crate::config::num;
use crate::linkage::{Mounts, TravelTable, Turn, Upright};
use gdcompat::Vec3;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AxleGeometry {
    pub caster_deg: f64,
    pub kingpin_deg: f64,
    pub scrub_radius_m: f64,
    pub mech_trail_m: f64,
    pub static_camber_deg: f64,
    pub static_toe_deg: f64,
    pub bump_steer_deg: [f64; 2],
    pub camber_gain_deg: [f64; 2],
    pub caster_gain_deg: [f64; 2],
    pub solved: Option<TravelTable>,
    pub solid_axle: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CamberTyre {
    pub grip_loss: f64,
    pub thrust: f64,
    pub pneumatic_trail_m: f64,
}

impl CamberTyre {
    pub fn from_json(config: &Value) -> Self {
        let f = |k: &str| num(config, k);
        CamberTyre { grip_loss: f("tire_camber_grip_loss"), thrust: f("tire_camber_thrust"), pneumatic_trail_m: f("tire_pneumatic_trail_m") }
    }

    pub fn uses_camber(&self) -> bool {
        self.grip_loss != 0.0 || self.thrust != 0.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelFrame {
    pub yaw: f32,
    pub camber: f32,
    pub hub_offset: Vec3,
    pub axis_ground: Vec3,
    pub axis_dir: Vec3,
    pub trail_m: f32,
}

impl AxleGeometry {
    pub fn from_json(config: &Value, front: bool) -> Self {
        let suffix = if front { "front" } else { "rear" };
        let f = |k: &str| num(config, &format!("{k}_{suffix}"));
        AxleGeometry {
            caster_deg: f("caster_deg"),
            kingpin_deg: f("kingpin_deg"),
            scrub_radius_m: f("scrub_radius_m"),
            mech_trail_m: f("mech_trail_m"),
            static_camber_deg: f("static_camber_deg"),
            static_toe_deg: f("static_toe_deg"),
            bump_steer_deg: [f("bump_steer_deg_per_m"), f("bump_steer_deg_per_m2")],
            camber_gain_deg: [f("camber_gain_deg_per_m"), f("camber_gain_deg_per_m2")],
            caster_gain_deg: [f("caster_gain_deg_per_m"), f("caster_gain_deg_per_m2")],
            ..AxleGeometry::default()
        }
    }

    pub fn mounted(mut self, mounts: Option<Mounts>, half_track: f64, wheel_radius: f64, bump_stop: f64, steered: bool) -> Self {
        let Some(mounts) = mounts else { return self };
        let upright = if steered {
            Upright::steered(wheel_radius, self.caster_deg.to_radians(), self.kingpin_deg.to_radians(), self.scrub_radius_m, self.mech_trail_m)
        } else {
            Upright::unsteered(wheel_radius)
        };
        self.solved = Some(TravelTable::solve(upright, mounts, half_track, bump_stop));
        self
    }

    pub fn on_solid_axle(mut self, half_track: f64) -> Self {
        self.solid_axle = true;
        self.camber_gain_deg = [-(1.0 / half_track).to_degrees(), 0.0];
        self
    }

    fn turned_by(&self, travel: f64) -> Turn {
        self.solved.map_or_else(
            || Turn { toe: curve(self.bump_steer_deg, travel).to_radians(), camber: curve(self.camber_gain_deg, travel).to_radians(), caster: curve(self.caster_gain_deg, travel).to_radians() },
            |table| table.at(travel),
        )
    }

    pub fn set(&mut self, key: &str, v: f64) -> bool {
        match key {
            "caster_deg" => self.caster_deg = v,
            "kingpin_deg" => self.kingpin_deg = v,
            "scrub_radius_m" => self.scrub_radius_m = v,
            "mech_trail_m" => self.mech_trail_m = v,
            "static_camber_deg" => self.static_camber_deg = v,
            "static_toe_deg" => self.static_toe_deg = v,
            "bump_steer_deg_per_m" => self.bump_steer_deg[0] = v,
            "bump_steer_deg_per_m2" => self.bump_steer_deg[1] = v,
            "camber_gain_deg_per_m" => self.camber_gain_deg[0] = v,
            "camber_gain_deg_per_m2" => self.camber_gain_deg[1] = v,
            "caster_gain_deg_per_m" => self.caster_gain_deg[0] = v,
            "caster_gain_deg_per_m2" => self.caster_gain_deg[1] = v,
            _ => return false,
        }
        if key.contains("_per_m") {
            self.solved = None;
        }
        true
    }

    pub fn is_neutral(&self) -> bool {
        *self == AxleGeometry::default()
    }
}

fn curve(c: [f64; 2], x: f64) -> f64 {
    c[0] * x + c[1] * x * x
}

pub fn wheel_frame(g: &AxleGeometry, side: f32, compression: f64, rack: f32, wheel_radius: f64, steered: bool) -> WheelFrame {
    if g.is_neutral() {
        return WheelFrame { yaw: rack, axis_dir: Vec3::new(0.0, 1.0, 0.0), ..WheelFrame::default() };
    }
    let s = side as f64;
    let rad = |deg: f64| deg.to_radians();
    let moved = g.turned_by(compression);
    let toe = rad(g.static_toe_deg) + moved.toe;
    let yaw = rack as f64 + s * toe;
    let caster = rad(g.caster_deg) + moved.caster;
    let kingpin = rad(g.kingpin_deg);
    let steer_camber = if steered { -s * rack as f64 * libm::sin(caster) } else { 0.0 };
    let camber = rad(g.static_camber_deg) + moved.camber + steer_camber;
    let (sc, ck) = (libm::sin(caster), libm::cos(caster));
    let (sk, ckp) = (libm::sin(kingpin), libm::cos(kingpin));
    let axis_dir = Vec3::new((-s * sk * ck) as f32, (ck * ckp) as f32, (sc * ckp) as f32).normalized();
    let c0 = rad(g.caster_deg);
    let trail = g.mech_trail_m + wheel_radius * (libm::tan(caster) - libm::tan(c0));
    let rel = Vec3::new((s * g.scrub_radius_m) as f32, 0.0, trail as f32);
    let hub_offset = if steered && rack != 0.0 {
        let (sn, cs) = (libm::sinf(rack), libm::cosf(rack));
        Vec3::new(rel.x * cs + rel.z * sn - rel.x, 0.0, -rel.x * sn + rel.z * cs - rel.z)
    } else {
        Vec3::ZERO
    };
    WheelFrame {
        yaw: yaw as f32,
        camber: camber as f32,
        hub_offset,
        axis_ground: Vec3::new((-s * g.scrub_radius_m) as f32, 0.0, (-trail) as f32),
        axis_dir,
        trail_m: trail as f32,
    }
}

pub const MAX_LEAN: f32 = 0.6;

pub fn ground_camber(camber_on_car: f32, side: f32, normal_local: Vec3) -> f32 {
    let tilt = libm::atan2f(normal_local.x, normal_local.y.abs());
    (camber_on_car - side * tilt).clamp(-MAX_LEAN, MAX_LEAN)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo() -> AxleGeometry {
        AxleGeometry {
            caster_deg: 5.0,
            kingpin_deg: 8.0,
            scrub_radius_m: 0.03,
            mech_trail_m: 0.02,
            static_camber_deg: -1.5,
            static_toe_deg: 0.1,
            bump_steer_deg: [0.5, 0.0],
            camber_gain_deg: [-8.0, 0.0],
            caster_gain_deg: [0.0, 0.0],
            ..AxleGeometry::default()
        }
    }

    #[test]
    fn a_neutral_axle_is_exactly_the_rack_angle() {
        let g = AxleGeometry::default();
        for rack in [-0.4f32, 0.0, 0.123, 0.5] {
            for x in [-0.1, 0.0, 0.2] {
                let f = wheel_frame(&g, 1.0, x, rack, 0.3, true);
                assert_eq!(f.yaw, rack);
                assert_eq!(f.camber, 0.0);
                assert_eq!(f.hub_offset, Vec3::ZERO);
            }
        }
    }

    #[test]
    fn zero_compression_and_rack_gives_the_static_angles() {
        let f = wheel_frame(&geo(), 1.0, 0.0, 0.0, 0.3, true);
        assert!((f.camber as f64 - (-1.5f64).to_radians()).abs() < 1e-6);
        assert!((f.yaw as f64 - 0.1f64.to_radians()).abs() < 1e-6);
        assert_eq!(f.hub_offset, Vec3::ZERO);
    }

    #[test]
    fn toe_and_camber_mirror_between_left_and_right() {
        let r = wheel_frame(&geo(), 1.0, 0.05, 0.0, 0.3, true);
        let l = wheel_frame(&geo(), -1.0, 0.05, 0.0, 0.3, true);
        assert!((r.camber - l.camber).abs() < 1e-6, "both lean the same way relative to the car's centreline");
        assert!((r.yaw + l.yaw).abs() < 1e-6, "toe turns the two noses opposite ways");
    }

    #[test]
    fn camber_gain_runs_with_compression_and_bump_steer_is_zero_without_a_curve() {
        let g = geo();
        let (down, rest, up) = (wheel_frame(&g, 1.0, -0.05, 0.0, 0.3, true), wheel_frame(&g, 1.0, 0.0, 0.0, 0.3, true), wheel_frame(&g, 1.0, 0.05, 0.0, 0.3, true));
        assert!(down.camber > rest.camber && rest.camber > up.camber, "bumping adds negative camber with a negative gain");
        let flat = AxleGeometry { bump_steer_deg: [0.0; 2], ..g };
        let a = wheel_frame(&flat, 1.0, -0.05, 0.0, 0.3, true).yaw;
        let b = wheel_frame(&flat, 1.0, 0.1, 0.0, 0.3, true).yaw;
        assert_eq!(a, b, "no bump-steer curve: heading is independent of travel");
    }

    #[test]
    fn a_vertical_axis_through_the_patch_does_not_move_the_hub() {
        let g = AxleGeometry { static_camber_deg: -1.0, ..AxleGeometry::default() };
        let f = wheel_frame(&g, 1.0, 0.0, 0.4, 0.3, true);
        assert_eq!(f.hub_offset, Vec3::ZERO);
    }

    #[test]
    fn scrub_and_trail_swing_the_hub_when_steered_but_not_when_straight_or_unsteered() {
        let g = AxleGeometry { scrub_radius_m: 0.05, mech_trail_m: 0.03, ..AxleGeometry::default() };
        assert!(wheel_frame(&g, 1.0, 0.0, 0.3, 0.3, true).hub_offset.length() > 0.0);
        assert_eq!(wheel_frame(&g, 1.0, 0.0, 0.0, 0.3, true).hub_offset, Vec3::ZERO);
        assert_eq!(wheel_frame(&g, 1.0, 0.0, 0.3, 0.3, false).hub_offset, Vec3::ZERO);
    }

    #[test]
    fn positive_caster_leans_the_outside_wheel_in_when_turning() {
        let g = AxleGeometry { caster_deg: 6.0, ..AxleGeometry::default() };
        let outside = wheel_frame(&g, 1.0, 0.0, 0.3, 0.3, true);
        let inside = wheel_frame(&g, -1.0, 0.0, 0.3, 0.3, true);
        assert!(outside.camber < 0.0 && inside.camber > 0.0, "turning left: right wheel top in, left wheel top out");
    }

    #[test]
    fn a_level_car_on_level_ground_adds_no_camber_and_a_rolled_one_does() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        assert_eq!(ground_camber(0.02, 1.0, up), 0.02);
        let tilted = Vec3::new(0.1, 0.995, 0.0);
        assert!(ground_camber(0.0, 1.0, tilted) < 0.0, "the car leaning left puts a right tyre's top inward");
        assert!(ground_camber(0.0, -1.0, tilted) > 0.0);
    }

    #[test]
    fn the_lean_off_the_ground_is_bounded_even_for_a_car_on_its_roof_or_side() {
        for n in [Vec3::new(0.0, -1.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(-1.0, -0.01, 0.0), Vec3::new(0.3, -0.95, 0.1)] {
            for side in [-1.0, 1.0] {
                let lean = ground_camber(0.02, side, n);
                assert!(lean.is_finite() && lean.abs() <= MAX_LEAN, "{n:?} side {side}: {lean}");
            }
        }
        assert_eq!(ground_camber(0.0, 1.0, Vec3::new(0.0, -1.0, 0.0)), 0.0, "a flat roof-down contact is not a tilt");
    }

    fn close(a: f32, b: f64) {
        assert!((a as f64 - b).abs() < 1e-6, "{a} is not {b}");
    }

    #[test]
    fn a_quarter_turn_of_the_rack_swings_the_hub_a_quarter_turn_round_the_steering_axis() {
        let g = AxleGeometry { scrub_radius_m: 0.05, mech_trail_m: 0.03, ..AxleGeometry::default() };
        for side in [-1.0f32, 1.0] {
            let f = wheel_frame(&g, side, 0.0, std::f32::consts::FRAC_PI_2, 0.3, true);
            let (x, z) = (side as f64 * 0.05, 0.03);
            close(f.axis_ground.x, -x);
            close(f.axis_ground.z, -z);
            close(f.hub_offset.x - f.axis_ground.x, z);
            close(f.hub_offset.z - f.axis_ground.z, -x);
        }
    }

    #[test]
    fn steering_never_changes_how_far_the_hub_is_from_the_steering_axis() {
        let g = AxleGeometry { scrub_radius_m: 0.05, mech_trail_m: 0.03, ..AxleGeometry::default() };
        for rack in [-0.6f32, -0.2, 0.3, 0.7] {
            let f = wheel_frame(&g, 1.0, 0.0, rack, 0.3, true);
            close((f.hub_offset - f.axis_ground).length(), 0.05f64.hypot(0.03));
        }
    }

    #[test]
    fn the_steering_axis_leans_back_by_the_caster_and_inward_by_the_kingpin_angle() {
        let g = AxleGeometry { caster_deg: 20.0, kingpin_deg: 10.0, ..AxleGeometry::default() };
        for side in [-1.0f32, 1.0] {
            let a = wheel_frame(&g, side, 0.0, 0.0, 0.3, true).axis_dir;
            close(a.length(), 1.0);
            close(a.z / a.y, 20f64.to_radians().tan());
            close(a.x / a.y, -side as f64 * 10f64.to_radians().tan());
        }
        assert_eq!(wheel_frame(&AxleGeometry::default(), 1.0, 0.0, 0.2, 0.3, true).axis_dir, Vec3::new(0.0, 1.0, 0.0));
    }

    #[test]
    fn travel_adds_its_curve_to_the_static_toe_camber_and_caster() {
        let g = AxleGeometry {
            caster_deg: 4.0,
            mech_trail_m: 0.02,
            static_camber_deg: 1.0,
            static_toe_deg: 0.5,
            bump_steer_deg: [2.0, 10.0],
            camber_gain_deg: [3.0, 20.0],
            caster_gain_deg: [10.0, 0.0],
            ..AxleGeometry::default()
        };
        let f = wheel_frame(&g, 1.0, 0.1, 0.0, 0.3, true);
        close(f.yaw, (0.5f64 + 0.2 + 0.1).to_radians());
        close(f.camber, (1.0f64 + 0.3 + 0.2).to_radians());
        close(f.trail_m, 0.02 + 0.3 * (5f64.to_radians().tan() - 4f64.to_radians().tan()));
        let steered = wheel_frame(&g, 1.0, 0.1, 0.3, 0.3, true);
        close(steered.camber - f.camber, -0.3 * 5f64.to_radians().sin());
    }

    #[test]
    fn every_authored_number_reaches_its_own_field_on_its_own_axle() {
        let keys = [
            "caster_deg", "kingpin_deg", "scrub_radius_m", "mech_trail_m", "static_camber_deg", "static_toe_deg", "bump_steer_deg_per_m",
            "bump_steer_deg_per_m2", "camber_gain_deg_per_m", "camber_gain_deg_per_m2", "caster_gain_deg_per_m", "caster_gain_deg_per_m2",
        ];
        let mut seen = vec![AxleGeometry::default()];
        for key in keys {
            let mut set = AxleGeometry::default();
            assert!(set.set(key, 1.5), "{key}");
            let mut config: Value = keys.iter().flat_map(|k| [format!("{k}_front"), format!("{k}_rear")]).map(|k| (k, 0.0.into())).collect::<serde_json::Map<_, _>>().into();
            config[format!("{key}_front")] = 1.5.into();
            assert_eq!(AxleGeometry::from_json(&config, true), set, "{key}");
            assert!(AxleGeometry::from_json(&config, false).is_neutral(), "{key} leaked to the rear axle");
            assert!(!seen.contains(&set), "{key} shares a field");
            seen.push(set);
        }
        assert!(!AxleGeometry::default().set("no_such_key", 1.0));
    }

    #[test]
    fn mounting_points_replace_the_curves_and_keep_the_static_angles() {
        let mounts = Mounts::Swing { pivots: [[0.6, 0.0, -0.45], [0.2, 0.0, -0.35]] };
        let g = geo().mounted(Some(mounts), 0.75, 0.3, 0.2, false);
        let (rest, up, plain) = (wheel_frame(&g, 1.0, 0.0, 0.0, 0.3, false), wheel_frame(&g, 1.0, 0.1, 0.0, 0.3, false), wheel_frame(&geo(), 1.0, 0.1, 0.0, 0.3, false));
        close(rest.camber, (-1.5f64).to_radians());
        assert!((up.camber - plain.camber).abs() > 0.005 && up.camber < rest.camber);
        assert_eq!(geo().mounted(None, 0.75, 0.3, 0.2, false), geo());
        let mut tried = g;
        assert!(tried.set("camber_gain_deg_per_m", 0.0) && tried.solved.is_none(), "a curve typed in by hand takes over");
    }

    #[test]
    fn a_solid_axle_leans_both_wheels_by_its_own_tilt() {
        let g = AxleGeometry::default().on_solid_axle(0.8);
        let half_gap = 0.08;
        let (r, l) = (wheel_frame(&g, 1.0, half_gap, 0.0, 0.3, false), wheel_frame(&g, -1.0, -half_gap, 0.0, 0.3, false));
        let tilt = (half_gap / 0.8).atan();
        assert!((r.camber as f64 + tilt).abs() < 1e-3 && (l.camber as f64 - tilt).abs() < 1e-3, "{} {}", r.camber, l.camber);
    }

    #[test]
    fn either_camber_effect_turns_camber_on_in_the_tyre() {
        let with = |key: &str, value: f64| {
            let mut config = serde_json::json!({ "tire_camber_grip_loss": 0.0, "tire_camber_thrust": 0.0, "tire_pneumatic_trail_m": 0.0 });
            config[key] = value.into();
            CamberTyre::from_json(&config)
        };
        for key in ["tire_camber_grip_loss", "tire_camber_thrust"] {
            assert!(with(key, 0.2).uses_camber(), "{key}");
        }
        let trail_only = with("tire_pneumatic_trail_m", 0.03);
        assert_eq!((trail_only.pneumatic_trail_m, trail_only.uses_camber()), (0.03, false));
    }

    #[test]
    fn camber_in_the_tyre_is_off_by_default() {
        assert!(!CamberTyre::default().uses_camber());
    }
}
