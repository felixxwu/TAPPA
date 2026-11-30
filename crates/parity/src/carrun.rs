//! The recorded Hafren drive loaded into Rust (level, terrain, setup, golden rows) with a car that can be restored to any row and ticked: shared by `car_step` and the `drift` bin.

use assets::bake::LevelBake;
use level::Bake;
use physics::bushes::{BushField, BushParams, Bushes};
use physics::car::{Car, CarInput};
use physics::restore::restore_car;
use physics::static_world::{Fences, TreeParams, Trees};
use physics::world::GodotWorld;
use physics::Shape;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use terrain::cover::{bush_spots, decode_cover, COVER_TILE};
use terrain::{Level, Settings, Terrain, Tuning};

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn tile_of(x: f64) -> i64 {
    (x / 24.0).floor() as i64
}

pub struct CarRun {
    pub rows: Vec<Value>,
    pub gw: GodotWorld,
    pub car: Car,
    pub terrain: Terrain,
    level: Value,
    trees: Trees,
    fences: Fences,
    tiles: HashMap<[i64; 2], u32>,
    bushes: Bushes,
    cover: Vec<u8>,
}

impl CarRun {
    /// Loads the golden and everything it was driven on; `None` when a file is missing and the parity run is not required.
    pub fn load() -> Option<CarRun> {
        let golden_file = root().join("goldens/car_step.jsonl.gz");
        let bake_file = root().join("tools/levels/hafren_5km.bake.bin");
        let json_file = root().join("tools/levels/hafren_5km.json");
        let setup_p = crate::reference("car_setup.json")?;
        for f in [&golden_file, &bake_file, &json_file] {
            if !f.is_file() {
                assert!(!crate::required(), "{} is missing", f.display());
                return None;
            }
        }
        let setup: Value = serde_json::from_slice(&std::fs::read(setup_p).unwrap()).unwrap();
        let text = String::from_utf8(std::process::Command::new("gzip").arg("-dc").arg(&golden_file).output().unwrap().stdout).unwrap();
        let rows: Vec<Value> = text.lines().skip(1).map(|l| serde_json::from_str(l).unwrap()).collect();
        let bake = Bake::new(LevelBake::load(&std::fs::read(bake_file).unwrap()).unwrap());
        let level: Value = serde_json::from_slice(&std::fs::read(json_file).unwrap()).unwrap();
        let terrain = Terrain::new(bake, &level, Settings::default(), Tuning::default());
        let mut gw = GodotWorld::new();
        let o = &rows[0]["snap"]["origin"];
        let pos = [o[0].as_f64().unwrap() as f32, o[1].as_f64().unwrap() as f32, o[2].as_f64().unwrap() as f32];
        let mut car = Car::spawn(&mut gw, &setup, pos, [0.0, 0.0, 0.0, 1.0], 90210);
        car.record_contacts = true;
        let b = &terrain.bake.raw;
        let trees = Trees::new(b.tree_xf.clone(), b.tree_tile_first.clone(), b.tree_tile_n, b.size, TreeParams::from_config(&setup["config"]));
        let fences = Fences::new(level["fences"].as_array().map(|v| v.as_slice()).unwrap_or(&[]), &|x, z| terrain.bake.height(x, z), &|x, z| {
            let n = terrain.bake.road_nearest(x, z);
            (n[0], n[2])
        });
        let cover = decode_cover(&level);
        let bushes = Bushes::new(BushParams::from_config(&setup["config"]));
        Some(CarRun { rows, gw, car, terrain, level, trees, fences, tiles: HashMap::new(), bushes, cover })
    }

    /// Collision tiles are always the near level: the golden does not record which level Godot had loaded.
    fn ensure_tile(&mut self, t: [i64; 2]) {
        if self.tiles.contains_key(&t) {
            return;
        }
        let c = self.terrain.collision_tile(t, Level::Near);
        let shape = Shape::height_map_godot(&c.samples, c.n as u32, c.n as u32).scaled([c.stride as f32, 1.0, c.stride as f32]);
        let id = self.gw.add_static(&shape, c.position, 1, 1);
        self.tiles.insert(t, id);
    }

    /// Streams in the tiles, trees, fences and bushes around the car's current position.
    fn stream(&mut self) {
        let o = self.car.vehicle.transform.origin;
        let (x, z) = (o.x as f64, o.z as f64);
        let (cx, cz) = (tile_of(x), tile_of(z));
        for dx in -1..=1 {
            for dz in -1..=1 {
                self.ensure_tile([cx + dx, cz + dz]);
            }
        }
        self.trees.update(&mut self.gw, o.x, o.z);
        self.fences.update(&mut self.gw, o.x, o.z);
        let size = self.terrain.bake.raw.size as i64;
        for dx in -1..=1 {
            for dz in -1..=1 {
                let t = [(x / COVER_TILE).floor() as i64 + dx, (z / COVER_TILE).floor() as i64 + dz];
                let (cover, level, params) = (&self.cover, &self.level, &self.bushes.params);
                let spots = || bush_spots(cover, size, &level["coverKinds"], t).into_iter().map(|(pts, r)| BushField::new(pts, r, params)).collect::<Vec<_>>();
                if !self.bushes.tiles.contains_key(&t) {
                    let v = spots();
                    self.bushes.tiles.insert(t, v);
                }
            }
        }
    }

    pub fn restore(&mut self, row: usize) {
        let org = &self.rows[row]["snap"]["origin"];
        let o = [org[0].as_f64().unwrap() as f32, org[1].as_f64().unwrap() as f32, org[2].as_f64().unwrap() as f32];
        self.gw.world.set_body_state(self.car.id, o, [0.0, 0.0, 0.0, 1.0], [0.0; 3], [0.0; 3]);
        self.car.vehicle.transform.origin = gdcompat::Vec3::new(o[0], o[1], o[2]);
        self.stream();
        let snap = self.rows[row]["snap"].clone();
        restore_car(&mut self.car, &mut self.gw, &snap);
    }

    /// Takes the trees Godot had already felled by `row` out of the world, so a restored car meets what it met.
    pub fn pre_fell(&mut self, row: usize) {
        for id in self.fallen_at(row) {
            self.trees.fell(&mut self.gw, id);
        }
    }

    pub fn fallen_at(&self, row: usize) -> Vec<u32> {
        self.rows[row]["world"]["fallen_trees"].as_array().into_iter().flatten().map(|v| v.as_u64().unwrap() as u32).collect()
    }

    pub fn input(&self, row: usize) -> CarInput {
        let mut a = [0.0f32; 11];
        for (k, v) in self.rows[row]["input"].as_array().unwrap().iter().enumerate() {
            a[k] = v.as_f64().unwrap() as f32;
        }
        CarInput(a)
    }

    /// One tick on `input`, streaming in whatever the car's pose at the start of the tick needs.
    pub fn tick(&mut self, input: &CarInput) {
        self.stream();
        self.car.tick(&mut self.gw, input, Some(&self.terrain.bake), Some(&mut self.trees), Some(&mut self.bushes));
    }
}
