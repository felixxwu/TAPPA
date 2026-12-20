//! The cars parked on each shop's yard for sale (`park_stock`): where they stand, what stops the player driving through them, and which vanish once bought.
use crate::Game;
use assets::buildings::Building;
use physics::statics::{self, StaticBody};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarSize {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl CarSize {
    fn width(&self) -> f32 {
        self.hi[0] - self.lo[0]
    }
    fn length(&self) -> f32 {
        self.hi[2] - self.lo[2]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct YardCar {
    pub shop: usize,
    pub car: String,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub size: CarSize,
}

pub const ROW_MAX: usize = 4;
const CAR_GAP_M: f32 = 1.5;
const ROW_GAP_M: f32 = 1.8;
const FRONT_GAP_M: f32 = 3.0;

pub fn yard_layout(sizes: &[[f32; 2]], bx: Option<[f32; 5]>) -> Vec<[f32; 2]> {
    let (cx, mut z) = bx.map_or((0.0, FRONT_GAP_M), |b| ((b[0] + b[1]) * 0.5, b[3] + FRONT_GAP_M));
    let mut out = Vec::new();
    for row in sizes.chunks(ROW_MAX) {
        let width: f32 = row.iter().map(|s| s[0]).sum::<f32>() + CAR_GAP_M * (row.len() - 1) as f32;
        let depth = row.iter().fold(0.0f32, |d, s| d.max(s[1]));
        let mut x = cx - width * 0.5;
        for s in row {
            out.push([x + s[0] * 0.5, z + depth * 0.5]);
            x += s[0] + CAR_GAP_M;
        }
        z += depth + ROW_GAP_M;
    }
    out
}

pub fn park_stock(level: &Value, buildings: &[Building], sizes: &BTreeMap<String, CarSize>, ground: &dyn Fn(f64, f64) -> f64) -> Vec<YardCar> {
    let mut out = Vec::new();
    for b in buildings.iter().filter(|b| b.head["kind"] == "shop") {
        let h = &b.head;
        let (Some(i), Some(sx), Some(sz)) = (h["shop"].as_u64().map(|i| i as usize), h["x"].as_f64(), h["z"].as_f64()) else { continue };
        let yaw = h["yaw"].as_f64().unwrap_or(0.0) as f32;
        let bx = h["box"].as_array().filter(|a| a.len() == 5).map(|a| std::array::from_fn(|k| a[k].as_f64().unwrap_or(0.0) as f32));
        let ids: Vec<&str> = level["shops"][i]["stock"].as_array().into_iter().flatten().filter_map(|s| s["car"].as_str()).filter(|id| sizes.contains_key(*id)).collect();
        let spots = yard_layout(&ids.iter().map(|id| [sizes[*id].width(), sizes[*id].length()]).collect::<Vec<_>>(), bx);
        let (s, c) = yaw.sin_cos();
        for (id, at) in ids.iter().zip(spots) {
            let size = sizes[*id];
            let (x, z) = (sx as f32 + c * at[0] + s * at[1], sz as f32 - s * at[0] + c * at[1]);
            let y0 = ground(x as f64, z as f64) as f32;
            let pos = [x, y0 - size.lo[1], z];
            out.push(YardCar { shop: i, car: id.to_string(), pos, yaw: yaw + std::f32::consts::PI, size });
        }
    }
    out
}

impl YardCar {
    pub fn to_world(&self, p: [f32; 3]) -> [f32; 3] {
        let (s, c) = self.yaw.sin_cos();
        [self.pos[0] + c * p[0] + s * p[2], self.pos[1] + p[1], self.pos[2] - s * p[0] + c * p[2]]
    }

    pub fn body(&self) -> StaticBody {
        let (lo, hi) = (self.size.lo, self.size.hi);
        let mid = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
        statics::parked_car(self.to_world(mid), [(hi[0] - lo[0]) * 0.5, (hi[1] - lo[1]) * 0.5, (hi[2] - lo[2]) * 0.5], self.yaw)
    }
}

#[derive(Default)]
pub struct Yard {
    pub cars: Vec<YardCar>,
    bodies: Vec<Option<u32>>,
}

impl Yard {
    pub fn hidden(&self) -> Vec<bool> {
        self.bodies.iter().map(Option::is_none).collect()
    }
}

impl Game {
    fn owns_car(&self, id: &str) -> bool {
        self.profile.cars.iter().any(|c| c.as_str().or_else(|| c.get("model_id").and_then(Value::as_str)) == Some(id))
    }

    fn add_static_body(&mut self, body: &StaticBody) -> u32 {
        let id = self.world.add_static(&physics::Shape::compound_boxes(&body.boxes), [0.0; 3], 1, 1);
        self.world.set_name(id, &body.name);
        id
    }

    pub fn set_yard(&mut self, cars: Vec<YardCar>) {
        for id in self.systems.yard.bodies.drain(..).flatten() {
            self.world.remove(id);
        }
        let bodies = cars
            .iter()
            .map(|c| {
                if self.owns_car(&c.car) {
                    return None;
                }
                Some(self.add_static_body(&c.body()))
            })
            .collect();
        self.systems.yard = Yard { cars, bodies };
    }

    pub fn sync_yard(&mut self) {
        for i in 0..self.systems.yard.cars.len() {
            let owned = self.owns_car(&self.systems.yard.cars[i].car);
            match (owned, self.systems.yard.bodies[i]) {
                (true, Some(id)) => {
                    self.world.remove(id);
                    self.systems.yard.bodies[i] = None;
                }
                (false, None) => {
                    let body = self.systems.yard.cars[i].body();
                    let id = self.add_static_body(&body);
                    self.systems.yard.bodies[i] = Some(id);
                }
                _ => {}
            }
        }
    }
}
