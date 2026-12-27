//! Bushes the car drives through. Entering one above a minimum speed sheds a slice of the car's horizontal speed and tugs its nose toward the bush.

use crate::car::Car;
use crate::world::GameWorld;
use gdcompat::Vec3;
use props::Bush;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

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

struct Soft {
    x: f32,
    z: f32,
    top: f32,
    radius: f32,
}

pub struct BushField {
    bushes: Vec<Soft>,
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
    pub fn new(bushes: &[Bush]) -> BushField {
        let soft = |b: &Bush| Soft { x: b.foot[0] as f32, z: b.foot[2] as f32, top: b.top() as f32, radius: b.radius as f32 };
        BushField { bushes: bushes.iter().map(soft).collect(), inside: HashSet::new() }
    }

    fn step(&mut self, car: &Car, spine: &CarSpine, gw: &mut GameWorld, p: &BushParams) {
        let xf = &car.vehicle.transform;
        let car_xz = [xf.origin.x, xf.origin.z];
        let z = xf.basis.column(2);
        let forward = [-z.x, -z.z];
        let lv = car.vehicle.linear_velocity;
        let speed = lv.length() as f64;
        let mut now = HashSet::new();
        for (idx, &Soft { x, z, top, radius }) in self.bushes.iter().enumerate() {
            let touch = spine.nearest(x, z);
            if (x - touch.x).hypot(z - touch.z) as f64 >= radius as f64 * p.hit_radius_frac {
                continue;
            }
            let entered = !self.inside.contains(&idx);
            if entered && lowest_point(car) > top {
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

fn lowest_point(car: &Car) -> f32 {
    let v = &car.vehicle;
    let hull = car.hull_points.iter().map(|p| v.transform.xform(Vec3::new(p[0], p[1], p[2])).y);
    let tyres = v.params.iter().zip(&v.wheels).map(|(p, w)| v.transform.xform(w.position).y - p.radius);
    hull.chain(tyres).fold(v.transform.origin.y, f32::min)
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
const GUARD_M: f64 = 4.0;

pub struct Bushes {
    pub params: BushParams,
    pub tiles: BTreeMap<[i64; 2], BushField>,
    building: BTreeSet<[i64; 2]>,
}

fn tiles_round(car: [f64; 2], tile_m: f64, reach_m: f64) -> impl Iterator<Item = [i64; 2]> {
    let [xs, zs] = car.map(|v| ((v - reach_m) / tile_m).floor() as i64..=((v + reach_m) / tile_m).floor() as i64);
    xs.flat_map(move |x| zs.clone().map(move |z| [x, z]))
}

impl Bushes {
    pub fn new(params: BushParams) -> Bushes {
        Bushes { params, tiles: BTreeMap::new(), building: BTreeSet::new() }
    }

    fn drop_far(&mut self, car: [f64; 2], tile_m: f64) {
        let under = car.map(|v| (v / tile_m).floor() as i64);
        let is_near = |t: &[i64; 2]| (t[0] - under[0]).abs().max((t[1] - under[1]).abs()) <= KEEP_RING;
        self.tiles.retain(|t, _| is_near(t));
        self.building.retain(is_near);
    }

    fn build_now(&mut self, tiles: impl Iterator<Item = [i64; 2]>, build: impl Fn([i64; 2]) -> BushField) {
        for t in tiles {
            self.tiles.entry(t).or_insert_with(|| build(t));
        }
    }

    pub fn stream(&mut self, car: [f64; 2], tile_m: f64, build: impl Fn([i64; 2]) -> BushField) {
        self.drop_far(car, tile_m);
        self.build_now(tiles_round(car, tile_m, tile_m * BUILD_RING as f64), build);
    }

    pub fn request(&mut self, car: [f64; 2], tile_m: f64) -> Vec<[i64; 2]> {
        self.drop_far(car, tile_m);
        let (tiles, building) = (&self.tiles, &mut self.building);
        tiles_round(car, tile_m, tile_m * BUILD_RING as f64).filter(|t| !tiles.contains_key(t) && building.insert(*t)).collect()
    }

    pub fn attach(&mut self, tile: [i64; 2], field: BushField) {
        if self.building.remove(&tile) {
            self.tiles.entry(tile).or_insert(field);
        }
    }

    pub fn guard(&mut self, car: [f64; 2], tile_m: f64, build: impl Fn([i64; 2]) -> BushField) {
        self.build_now(tiles_round(car, tile_m, GUARD_M), build);
    }

    pub fn step(&mut self, car: &Car, gw: &mut GameWorld) {
        let spine = CarSpine::of(car);
        for field in self.tiles.values_mut() {
            field.step(car, &spine, gw, &self.params);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{drag_torque, BushField, BushParams, Bushes};
    use std::cell::Cell;

    #[test]
    fn a_long_drive_keeps_only_the_bush_tiles_round_the_car() {
        let mut bushes = Bushes::new(BushParams { hit_radius_frac: 1.0, drag_strength: 0.1, drag_torque: 0.0, min_speed_mps: 1.0 });
        let built = Cell::new(0);
        let mut stream = |x: f64| {
            bushes.stream([x, -5.0], 10.0, |_| {
                built.set(built.get() + 1);
                BushField::new(&[])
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
    fn a_bush_tile_is_asked_for_once_and_only_the_ones_touching_the_car_are_built_when_it_is_late() {
        let mut bushes = Bushes::new(BushParams { hit_radius_frac: 1.0, drag_strength: 0.1, drag_torque: 0.0, min_speed_mps: 1.0 });
        let asked = bushes.request([16.0, 16.0], 32.0);
        assert_eq!(asked.len(), 9);
        assert!(bushes.request([16.0, 16.0], 32.0).is_empty());
        let built = Cell::new(0);
        let build = |_| {
            built.set(built.get() + 1);
            BushField::new(&[])
        };
        bushes.guard([16.0, 16.0], 32.0, build);
        assert_eq!((built.get(), bushes.tiles.contains_key(&[0, 0])), (1, true));
        for t in asked {
            bushes.attach(t, BushField::new(&[]));
        }
        bushes.guard([31.0, 31.0], 32.0, build);
        assert_eq!((built.get(), bushes.tiles.len()), (1, 9));
        let left = bushes.request([48.0, 16.0], 32.0);
        bushes.request([4800.0, 16.0], 32.0);
        for t in left {
            bushes.attach(t, BushField::new(&[]));
        }
        assert!(bushes.tiles.is_empty(), "tiles left behind while building were added");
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
