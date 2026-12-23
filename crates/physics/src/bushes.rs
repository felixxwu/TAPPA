//! Bushes the car drives through. Entering one above a minimum speed sheds a slice of the car's horizontal speed and tugs its nose toward the bush.

use crate::car::Car;
use crate::world::GameWorld;
use gdcompat::Vec3;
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

pub struct BushField {
    bushes: Vec<[f32; 3]>,
    hit_radius: f64,
    inside: HashSet<usize>,
}

pub fn drag_torque(forward: [f32; 2], to_bush: [f32; 2], magnitude: f64) -> f64 {
    let len = |v: [f32; 2]| (v[0] * v[0] + v[1] * v[1]).sqrt();
    let (lf, lb) = (len(forward), len(to_bush));
    if lf < 1e-6 || lb < 1e-6 {
        return 0.0;
    }
    let (f, b) = ([forward[0] / lf, forward[1] / lf], [to_bush[0] / lb, to_bush[1] / lb]);
    -magnitude * (f[0] * b[1] - f[1] * b[0]) as f64
}

struct CarSpine {
    nose: Vec3,
    tail: Vec3,
}

impl CarSpine {
    fn of(car: &Car) -> CarSpine {
        let (front, back) = car.hull_points.iter().fold((0.0f32, 0.0f32), |(f, b), p| (f.min(p[2]), b.max(p[2])));
        let at = |z| car.vehicle.transform.xform(Vec3::new(0.0, 0.0, z));
        CarSpine { nose: at(front), tail: at(back) }
    }

    fn nearest(&self, x: f32, z: f32) -> Vec3 {
        let along = self.tail - self.nose;
        let len2 = along.x * along.x + along.z * along.z;
        if len2 < 1e-6 {
            return self.nose;
        }
        let t = ((x - self.nose.x) * along.x + (z - self.nose.z) * along.z) / len2;
        self.nose + along * t.clamp(0.0, 1.0)
    }
}

impl BushField {
    pub fn new(bushes: Vec<[f32; 3]>, bush_radius: f64, p: &BushParams) -> BushField {
        BushField { bushes, hit_radius: (bush_radius * p.hit_radius_frac).max(0.01), inside: HashSet::new() }
    }

    fn step(&mut self, car: &Car, spine: &CarSpine, gw: &mut GameWorld, p: &BushParams) {
        let xf = &car.vehicle.transform;
        let car_xz = [xf.origin.x, xf.origin.z];
        let z = xf.basis.column(2);
        let forward = [-z.x, -z.z];
        let lv = car.vehicle.linear_velocity;
        let speed = lv.length() as f64;
        let mut now = HashSet::new();
        for (idx, &[x, height, z]) in self.bushes.iter().enumerate() {
            let touch = spine.nearest(x, z);
            if (x - touch.x).hypot(z - touch.z) as f64 >= self.hit_radius {
                continue;
            }
            let entered = !self.inside.contains(&idx);
            if entered && flies_over(car, touch, gw, height) {
                continue;
            }
            now.insert(idx);
            if !entered || speed < p.min_speed_mps {
                continue;
            }
            soft_drag(car, gw, p.drag_strength);
            let tq = drag_torque(forward, [x - car_xz[0], z - car_xz[1]], p.drag_torque) * speed;
            gw.world.add_torque_impulse(car.vehicle.id, [0.0, tq as f32, 0.0]);
        }
        self.inside = now;
    }
}

fn flies_over(car: &Car, touch: Vec3, gw: &GameWorld, height: f32) -> bool {
    let v = &car.vehicle;
    let hull = car.hull_points.iter().map(|p| v.transform.xform(Vec3::new(p[0], p[1], p[2])).y);
    let tyres = v.params.iter().zip(&v.wheels).map(|(p, w)| v.transform.xform(w.position).y - p.radius);
    let lowest = hull.chain(tyres).fold(v.transform.origin.y, f32::min);
    gw.world.cast_ray([touch.x, touch.y, touch.z], [touch.x, lowest - height, touch.z], 1, Some(car.id)).is_none()
}

pub fn soft_drag(car: &Car, gw: &mut GameWorld, strength: f64) {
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

const BUILD_RING: i64 = 1;
const KEEP_RING: i64 = 2;

pub struct Bushes {
    pub params: BushParams,
    pub tiles: BTreeMap<[i64; 2], Vec<BushField>>,
}

impl Bushes {
    pub fn new(params: BushParams) -> Bushes {
        Bushes { params, tiles: BTreeMap::new() }
    }

    pub fn stream(&mut self, car: [f64; 2], tile_m: f64, build: impl Fn([i64; 2], &BushParams) -> Vec<BushField>) {
        let under = car.map(|v| (v / tile_m).floor() as i64);
        self.tiles.retain(|t, _| (t[0] - under[0]).abs().max((t[1] - under[1]).abs()) <= KEEP_RING);
        for dx in -BUILD_RING..=BUILD_RING {
            for dz in -BUILD_RING..=BUILD_RING {
                let t = [under[0] + dx, under[1] + dz];
                self.tiles.entry(t).or_insert_with(|| build(t, &self.params));
            }
        }
    }

    pub fn step(&mut self, car: &Car, gw: &mut GameWorld) {
        let spine = CarSpine::of(car);
        for fields in self.tiles.values_mut() {
            for f in fields {
                f.step(car, &spine, gw, &self.params);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{drag_torque, BushParams, Bushes};
    use std::cell::Cell;

    #[test]
    fn a_long_drive_keeps_only_the_bush_tiles_round_the_car() {
        let mut bushes = Bushes::new(BushParams { hit_radius_frac: 1.0, drag_strength: 0.1, drag_torque: 0.0, min_speed_mps: 1.0 });
        let built = Cell::new(0);
        let mut stream = |x: f64| {
            bushes.stream([x, -5.0], 10.0, |_, _| {
                built.set(built.get() + 1);
                Vec::new()
            });
            bushes.tiles.keys().copied().collect::<Vec<_>>()
        };
        for x in 0..1000 {
            let tiles = stream(x as f64);
            assert!(tiles.len() <= 15, "{} tiles at {x} m", tiles.len());
            for near in [[x / 10 - 1, -2], [x / 10, -1], [x / 10 + 1, 0]] {
                assert!(tiles.contains(&near), "{near:?} missing at {x} m");
            }
        }
        let before = built.get();
        for x in [1000.0, 999.0, 1000.0, 999.0] {
            stream(x);
        }
        assert_eq!(built.get(), before + 3, "crossing back and forth over a tile edge rebuilt tiles");
    }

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
