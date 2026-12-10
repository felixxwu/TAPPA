//! Suspension geometry: where a wheel points and sits for a given suspension travel and rack angle.
//!
//! One pure function, [`wheel_frame`], is used by BOTH the physics (the tyre's heading) and the renderer (the drawn wheel pose),
//! so what is drawn can never disagree with what the tyre does. Every number defaults to 0; an all-zero [`AxleGeometry`]
//! is *neutral* and gives back exactly the rack angle with no camber and no hub offset, so a car without authored geometry
//! drives and draws as it did before this module existed.
//!
//! Conventions (the car's own frame, as Godot/the renderer use it): +X right, +Y up, -Z forward. `side` is +1 for a right
//! wheel and -1 for a left one. A positive rack angle turns the nose to the left (rotation about +Y). Toe is positive when
//! toed *in*; camber is positive when the top of the tyre leans *out*; caster is positive when the steering axis leans back
//! at the top; kingpin is positive when it leans in at the top; scrub radius is positive when the axis meets the ground
//! inboard of the tyre centre. Compression `x` is `rest_length - suspension_length` in metres (positive = bumped).

use gdcompat::Vec3;
use serde_json::Value;

/// The per-car config keys read for each axle, as `<name>_front` / `<name>_rear` (all optional, all 0 when absent).
pub const AXLE_KEYS: [&str; 12] = [
    "caster_deg",
    "kingpin_deg",
    "scrub_radius_m",
    "mech_trail_m",
    "static_camber_deg",
    "static_toe_deg",
    "bump_steer_deg_per_m",
    "bump_steer_deg_per_m2",
    "camber_gain_deg_per_m",
    "camber_gain_deg_per_m2",
    "caster_gain_deg_per_m",
    "caster_gain_deg_per_m2",
];

/// One axle's authored geometry. Angles in degrees as authored; the curves are `a·x + b·x²` of compression `x` in metres.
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
}

/// Tyre-side numbers that read the camber (global, not per axle).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CamberTyre {
    /// Grip lost per radian² of camber off the ground.
    pub grip_loss: f64,
    /// Sideways slip added per radian of camber (towards the lean), as a share of the normalised lateral slip.
    pub thrust: f64,
    /// How far behind the mechanical trail the tyre's own pull sits at zero slip, in metres.
    pub pneumatic_trail_m: f64,
}

impl CamberTyre {
    pub fn from_json(config: &Value) -> Self {
        let f = |k: &str| config[k].as_f64().unwrap_or(0.0);
        CamberTyre { grip_loss: f("tire_camber_grip_loss"), thrust: f("tire_camber_thrust"), pneumatic_trail_m: f("tire_pneumatic_trail_m") }
    }

    pub fn uses_camber(&self) -> bool {
        self.grip_loss != 0.0 || self.thrust != 0.0
    }
}

/// Where one wheel is, relative to its rest pose, and which way it points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelFrame {
    /// The heading of the wheel about the car's up axis (rack angle, toe and bump steer together), radians, positive left.
    pub yaw: f32,
    /// Lean of the tyre relative to the car, radians, positive = top out.
    pub camber: f32,
    /// How far the hub moves from its rest mount because the wheel pivots about an axis that is not through its centre (car space).
    pub hub_offset: Vec3,
    /// Where the steering axis meets the ground, relative to the tyre's contact patch, in the car's frame (x right, z back).
    pub axis_ground: Vec3,
    /// The steering axis direction (unit, pointing up the axis) in the car's frame.
    pub axis_dir: Vec3,
    /// Mechanical trail at this travel, metres (positive: the axis meets the ground ahead of the patch).
    pub trail_m: f32,
}

impl AxleGeometry {
    /// The geometry of one axle read from the merged config (`<key>_front` or `<key>_rear`); missing keys are 0.
    pub fn from_json(config: &Value, front: bool) -> Self {
        let suffix = if front { "front" } else { "rear" };
        let f = |k: &str| config[format!("{k}_{suffix}").as_str()].as_f64().unwrap_or(0.0);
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
        }
    }

    /// Sets one authored number by its config key name (without the axle suffix); false when the name is unknown. Lets a test rig or lab try values.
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
        true
    }

    /// True when every number is 0: the frame is then exactly the rack angle, so nothing changes against the old behaviour.
    pub fn is_neutral(&self) -> bool {
        *self == AxleGeometry::default()
    }
}

fn curve(c: [f64; 2], x: f64) -> f64 {
    c[0] * x + c[1] * x * x
}

/// The wheel's frame for suspension compression `x` (metres, positive = bumped) and rack angle `rack` (radians, positive left).
/// `side` is +1 right, -1 left; `wheel_radius` turns a caster change into a trail change; `steered` is whether this wheel turns with the rack.
pub fn wheel_frame(g: &AxleGeometry, side: f32, compression: f64, rack: f32, wheel_radius: f64, steered: bool) -> WheelFrame {
    if g.is_neutral() {
        return WheelFrame { yaw: rack, axis_dir: Vec3::new(0.0, 1.0, 0.0), ..WheelFrame::default() };
    }
    let s = side as f64;
    let rad = |deg: f64| deg.to_radians();
    // Toe in turns a right wheel's nose left (positive yaw) and a left wheel's nose right; bump steer adds to it.
    let toe = rad(g.static_toe_deg + curve(g.bump_steer_deg, compression));
    let yaw = rack as f64 + s * toe;
    let caster = rad(g.caster_deg + curve(g.caster_gain_deg, compression));
    let kingpin = rad(g.kingpin_deg);
    // Positive caster: the outside wheel of a left turn (right wheel) leans in; the inside wheel leans out.
    let steer_camber = if steered { -s * rack as f64 * libm::sin(caster) } else { 0.0 };
    let camber = rad(g.static_camber_deg + curve(g.camber_gain_deg, compression)) + steer_camber;
    // The axis leans back by caster and in by kingpin at the top.
    let (sc, ck) = (libm::sin(caster), libm::cos(caster));
    let (sk, ckp) = (libm::sin(kingpin), libm::cos(kingpin));
    let axis_dir = Vec3::new((-s * sk * ck) as f32, (ck * ckp) as f32, (sc * ckp) as f32).normalized();
    // Mechanical trail grows with the caster change: the axis foot slides forward by radius·(tan c − tan c0).
    let c0 = rad(g.caster_deg);
    let trail = g.mech_trail_m + wheel_radius * (libm::tan(caster) - libm::tan(c0));
    // The axis meets the ground `scrub` inboard and `trail` ahead of the patch. The hub, relative to that point, swings
    // round it by the rack angle.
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

/// The most a tyre is ever treated as leaning off the ground, radians (about 34 degrees). A tyre on its side wall or a car on its roof
/// is no longer a cambered tyre, and an unbounded angle would let `tire_camber_grip_loss` take all of its grip.
pub const MAX_LEAN: f32 = 0.6;

/// The lean of a tyre off the ground, radians, positive = top out: its lean on the car, minus how far the ground tilts under the car.
/// `normal_local` is the contact normal in the car's frame. Always within `±MAX_LEAN`, and finite for a car upside down.
pub fn ground_camber(camber_on_car: f32, side: f32, normal_local: Vec3) -> f32 {
    // The tilt is measured against the car's up axis whichever way up it is, so a roof-down car reads as a steep tilt, not as ±180 degrees.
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

    #[test]
    fn camber_in_the_tyre_is_off_by_default() {
        assert!(!CamberTyre::default().uses_camber());
    }
}
