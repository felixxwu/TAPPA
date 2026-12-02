//! `bush_field.gd`: bushes the car drives through. Entering one above a minimum speed sheds a slice of the car's horizontal speed and tugs its nose toward the bush.

use crate::car::Car;
use crate::world::GodotWorld;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub struct BushParams {
    pub hit_radius_frac: f64,
    pub drag_strength: f64,
    pub drag_torque: f64,
    pub min_speed_mps: f64,
}

impl BushParams {
    pub fn from_config(c: &Value) -> BushParams {
        let n = |k: &str| c[k].as_f64().unwrap_or_else(|| panic!("config has no {k}"));
        BushParams { hit_radius_frac: n("bush_hit_radius_frac"), drag_strength: n("bush_drag_strength"), drag_torque: n("bush_drag_torque"), min_speed_mps: n("bush_min_speed_kmh") / 3.6 }
    }
}

/// One bush layer of one cover tile, with the bushes the car was inside last tick (a bush fires once per entry).
pub struct BushField {
    points: Vec<[f32; 2]>,
    hit_radius: f64,
    inside: HashSet<usize>,
}

/// Signed yaw torque for a bush at `to_bush` from a car facing `forward`, turning the nose toward the bush.
pub fn drag_torque(forward: [f32; 2], to_bush: [f32; 2], magnitude: f64) -> f64 {
    let len = |v: [f32; 2]| (v[0] * v[0] + v[1] * v[1]).sqrt();
    let (lf, lb) = (len(forward), len(to_bush));
    if lf < 1e-6 || lb < 1e-6 {
        return 0.0;
    }
    let (f, b) = ([forward[0] / lf, forward[1] / lf], [to_bush[0] / lb, to_bush[1] / lb]);
    -magnitude * (f[0] * b[1] - f[1] * b[0]) as f64
}

impl BushField {
    pub fn new(points: Vec<[f32; 2]>, bush_radius: f64, p: &BushParams) -> BushField {
        BushField { points, hit_radius: (bush_radius * p.hit_radius_frac).max(0.01), inside: HashSet::new() }
    }

    /// `BushField._timed_physics_process`: runs after the car's own physics process, before the step.
    pub fn step(&mut self, car: &Car, gw: &mut GodotWorld, p: &BushParams) {
        let xf = &car.vehicle.transform;
        let car_xz = [xf.origin.x, xf.origin.z];
        let z = xf.basis.column(2);
        let forward = [-z.x, -z.z];
        let lv = car.vehicle.linear_velocity;
        let speed = lv.length() as f64;
        let mut now = HashSet::new();
        for (idx, b) in self.points.iter().enumerate() {
            let d = [b[0] - car_xz[0], b[1] - car_xz[1]];
            if ((d[0] * d[0] + d[1] * d[1]).sqrt() as f64) >= self.hit_radius {
                continue;
            }
            now.insert(idx);
            if self.inside.contains(&idx) || speed < p.min_speed_mps {
                continue;
            }
            soft_drag(car, gw, p.drag_strength);
            let tq = drag_torque(forward, d, p.drag_torque) * speed;
            gw.world.add_torque_impulse(car.vehicle.id, [0.0, tq as f32, 0.0]);
        }
        self.inside = now;
    }
}

/// `car.gd apply_soft_drag`: a central impulse shedding `strength` of the horizontal velocity Godot last synced.
pub fn soft_drag(car: &Car, gw: &mut GodotWorld, strength: f64) {
    if strength <= 0.0 {
        return;
    }
    let lv = car.vehicle.linear_velocity;
    if lv.x * lv.x + lv.z * lv.z < 1e-4 {
        return;
    }
    let s = strength.clamp(0.0, 1.0) as f32;
    let m = car.mass() as f32;
    gw.world.add_impulse(car.vehicle.id, [-lv.x * s * m, 0.0, -lv.z * s * m]);
}

/// The bush fields of the cover tiles built so far, keyed by tile.
pub struct Bushes {
    pub params: BushParams,
    pub tiles: BTreeMap<[i64; 2], Vec<BushField>>,
}

impl Bushes {
    pub fn new(params: BushParams) -> Bushes {
        Bushes { params, tiles: BTreeMap::new() }
    }

    pub fn step(&mut self, car: &Car, gw: &mut GodotWorld) {
        for fields in self.tiles.values_mut() {
            for f in fields {
                f.step(car, gw, &self.params);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::drag_torque;

    #[test]
    fn drag_torque_turns_the_nose_toward_the_side_the_bush_is_on() {
        let fwd = [0.0, -1.0];
        let right = drag_torque(fwd, [1.0, 0.0], 100.0);
        let left = drag_torque(fwd, [-1.0, 0.0], 100.0);
        assert!(right < 0.0 && left > 0.0, "{right} {left}");
        assert_eq!(drag_torque(fwd, [0.0, -1.0], 100.0), 0.0);
        assert_eq!(drag_torque(fwd, [0.0, 0.0], 100.0), 0.0);
    }
}
