//! Port of Godot's `VehicleBody3D` suspension (ray casts, springs, dampers, impulses) onto the Jolt shim; R3 result: the sync reads nothing from last tick except each wheel's old suspension length, so a restore re-runs it once.
//! The friction and wheel-rotation half is a no-op for this game (friction slip, brake and engine force are all 0; the drivetrain applies the tyre forces) and is not ported.

use crate::world::GodotWorld;
use gdcompat::{Basis, Transform3D, Vec3};

pub const STEP: f32 = 1.0 / 60.0;

#[derive(Clone, Debug)]
pub struct WheelParams {
    pub name: String,
    pub hardpoint: Vec3,
    pub radius: f32,
    pub rest_length: f32,
    pub travel: f32,
    pub stiffness: f32,
    pub damping_compression: f32,
    pub damping_relaxation: f32,
    pub max_force: f32,
    /// Compression, as a share of rest length, where the bump stop starts, and how many spring rates it adds at full compression (0 = none).
    pub bump_start: f32,
    pub bump_rate: f32,
    pub roll_influence: f32,
    pub steers: bool,
    pub traction: bool,
    /// This axle's suspension geometry (all 0 = neutral) and which side the wheel is on (+1 right, -1 left).
    pub geometry: engine_sim::geometry::AxleGeometry,
    pub side: f32,
    /// How far the spring is compressed with the car standing still (`g / (4 × spring rate)`): authored geometry holds at this ride height.
    pub ride_compression: f32,
}

impl WheelParams {
    /// Suspension travel from ride height in metres, positive = bumped: what the geometry curves are a function of.
    pub fn travel_from_ride(&self, suspension_length: f32) -> f64 {
        (self.rest_length - suspension_length - self.ride_compression) as f64
    }

    /// The progressive extra push near the end of travel, growing with the square of how far into the stop it is.
    fn bump_force(&self, compression: f32) -> f32 {
        let start = self.rest_length * self.bump_start;
        let zone = (self.rest_length - start).max(0.001);
        let into = (compression - start).max(0.0);
        self.bump_rate * self.stiffness * into * into / zone
    }
}

#[derive(Clone, Debug, Default)]
pub struct WheelState {
    /// Share of the damper's strength lost to crashes.
    pub damper_wear: f32,
    pub in_contact: bool,
    pub contact_point: Vec3,
    pub contact_normal: Vec3,
    pub steering: f32,
    pub position: Vec3,
    pub suspension_length: f32,
    relative_velocity: f32,
    clipped_inv: f32,
    suspension_force: f32,
    direction_ws: Vec3,
}

pub struct Vehicle {
    pub id: u32,
    pub mass: f32,
    pub params: Vec<WheelParams>,
    pub wheels: Vec<WheelState>,
    pub transform: Transform3D,
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
}

fn v3(a: [f32; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

pub fn arr(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

pub fn basis_from_quat(q: [f32; 4]) -> Basis {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let d = x * x + y * y + z * z + w * w;
    let s = 2.0 / d;
    let (xs, ys, zs) = (x * s, y * s, z * s);
    let (wx, wy, wz) = (w * xs, w * ys, w * zs);
    let (xx, xy, xz) = (x * xs, x * ys, x * zs);
    let (yy, yz, zz) = (y * ys, y * zs, z * zs);
    Basis { rows: [[1.0 - (yy + zz), xy - wz, xz + wy], [xy + wz, 1.0 - (xx + zz), yz - wx], [xz - wy, yz + wx, 1.0 - (xx + yy)]] }
}

pub fn quat_from_basis(b: &Basis) -> [f32; 4] {
    let m = &b.rows;
    let trace = m[0][0] + m[1][1] + m[2][2];
    let mut t = [0.0f32; 4];
    if trace > 0.0 {
        let s = (trace + 1.0).sqrt();
        t[3] = s * 0.5;
        let s = 0.5 / s;
        t[0] = (m[2][1] - m[1][2]) * s;
        t[1] = (m[0][2] - m[2][0]) * s;
        t[2] = (m[1][0] - m[0][1]) * s;
    } else {
        let i = if m[0][0] < m[1][1] {
            if m[1][1] < m[2][2] { 2 } else { 1 }
        } else if m[0][0] < m[2][2] {
            2
        } else {
            0
        };
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        let mut s = (m[i][i] - m[j][j] - m[k][k] + 1.0).sqrt();
        t[i] = s * 0.5;
        s = 0.5 / s;
        t[3] = (m[k][j] - m[j][k]) * s;
        t[j] = (m[j][i] + m[i][j]) * s;
        t[k] = (m[k][i] + m[i][k]) * s;
    }
    t
}

impl Vehicle {
    pub fn new(id: u32, mass: f32, params: Vec<WheelParams>) -> Vehicle {
        let n = params.len();
        let wheels = params.iter().map(|p| WheelState { suspension_length: p.rest_length, ..WheelState::default() }).collect::<Vec<_>>();
        debug_assert_eq!(wheels.len(), n);
        Vehicle { id, mass, params, wheels, transform: Transform3D::IDENTITY, linear_velocity: Vec3::ZERO, angular_velocity: Vec3::ZERO }
    }

    pub fn wheels_in_contact(&self) -> usize {
        self.wheels.iter().filter(|w| w.in_contact).count()
    }

    /// `VehicleBody3D::_body_state_changed` after the rigid-body sync: caches the body's state, ray-casts every wheel and pushes the suspension impulses into the body.
    pub fn sync(&mut self, gw: &mut GodotWorld) {
        let s = gw.world.body_state(self.id);
        let chassis = Transform3D::new(basis_from_quat([s[3], s[4], s[5], s[6]]), v3([s[0], s[1], s[2]]));
        let lv = v3([s[7], s[8], s[9]]);
        let av = v3([s[10], s[11], s[12]]);
        self.transform = chassis;
        self.linear_velocity = lv;
        self.angular_velocity = av;
        let inverse = chassis.inverse();
        let dir_cs = Vec3::new(0.0, -1.0, 0.0);

        for (p, w) in self.params.iter().zip(self.wheels.iter_mut()) {
            let hard_point = chassis.xform(p.hardpoint);
            let dir = chassis.basis.xform(dir_cs).normalized();
            w.direction_ws = dir;
            let old_origin = hard_point + dir * w.suspension_length;
            w.position = (inverse * Transform3D::new(Basis::IDENTITY, old_origin)).origin;

            let raylen = p.rest_length + p.radius;
            let target = hard_point + dir * raylen;
            let source = hard_point - dir * p.radius;
            match gw.world.cast_ray(arr(source), arr(target), 1, Some(self.id)) {
                Some(hit) => {
                    let point = v3(hit.point);
                    let normal = v3(hit.normal);
                    let param = source.distance_to(point) / source.distance_to(target);
                    let hit_distance = param * raylen;
                    let mut length = hit_distance - p.radius;
                    length = length.max(p.rest_length - p.travel).min(p.rest_length + p.travel);
                    let denominator = normal.dot(dir);
                    let at_contact = lv + av.cross(point - chassis.origin);
                    let proj_vel = normal.dot(at_contact);
                    if denominator >= -0.1 {
                        w.relative_velocity = 0.0;
                        w.clipped_inv = 1.0 / 0.1;
                    } else {
                        let inv = -1.0 / denominator;
                        w.relative_velocity = proj_vel * inv;
                        w.clipped_inv = inv;
                    }
                    w.in_contact = true;
                    w.contact_point = point;
                    w.contact_normal = normal;
                    w.suspension_length = length;
                }
                None => {
                    w.in_contact = false;
                    w.contact_point = target;
                    w.suspension_length = p.rest_length;
                    w.relative_velocity = 0.0;
                    w.contact_normal = -dir;
                    w.clipped_inv = 1.0;
                }
            }
        }

        for (p, w) in self.params.iter().zip(self.wheels.iter_mut()) {
            w.suspension_force = 0.0;
            if !w.in_contact {
                continue;
            }
            let length_diff = p.rest_length - w.suspension_length;
            let mut force = (p.stiffness * length_diff + p.bump_force(length_diff)) * w.clipped_inv;
            let damping = if w.relative_velocity < 0.0 { p.damping_compression } else { p.damping_relaxation };
            force -= damping * (1.0 - w.damper_wear) * w.relative_velocity;
            w.suspension_force = (force * self.mass).max(0.0);
        }

        for (p, w) in self.params.iter().zip(self.wheels.iter()) {
            let force = w.suspension_force.min(p.max_force);
            let impulse = w.contact_normal * force * STEP;
            gw.world.add_impulse_at(self.id, arr(impulse), arr(w.contact_point - chassis.origin));
        }
    }
}

#[cfg(test)]
mod bump_tests {
    use super::*;

    #[test]
    fn the_bump_stop_pushes_only_near_full_compression_and_progressively() {
        let p = WheelParams { name: String::new(), hardpoint: Vec3::ZERO, radius: 0.3, rest_length: 1.0, travel: 1.0, stiffness: 10.0, damping_compression: 0.0, damping_relaxation: 0.0, max_force: 1.0, bump_start: 0.5, bump_rate: 2.0, roll_influence: 0.0, steers: false, traction: false, geometry: Default::default(), side: 1.0, ride_compression: 0.0 };
        assert_eq!(p.bump_force(0.5), 0.0);
        let (half, full) = (p.bump_force(0.75), p.bump_force(1.0));
        assert!(half > 0.0 && full > 2.0 * half);
    }
}
