//! `Game::load`: builds a whole game (level, car, streamer, statics, cameras) from the level files and a car setup, and streams the world around the car each tick.

use crate::camera::{CameraManager, ChaseCamera, ChaseParams};
use crate::streamer::Streamer;
use crate::Game;
use assets::bake::LevelBake;
use config::{CarSetup, Config};
use engine_sim::surface::Surface;
use gdcompat::{Basis, Transform3D, Vec3};
use level::Bake;
use physics::bushes::{BushField, BushParams, Bushes};
use physics::car::Car;
use physics::static_world::{Fences, TreeParams, Trees};
use physics::statics::StaticBodies;
use physics::world::GameWorld;
use physics::Shape;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use terrain::cover::{bush_spots, decode_cover, COVER_TILE};
use terrain::planner::{Coord, PlanSettings};
use terrain::{Settings, Terrain, Tuning};

const GRAVITY: f64 = 9.8;
const JOBS_PER_TICK: usize = 2;
pub(crate) const TICK_US: i64 = 1_000_000 / 60;

pub struct LevelFiles<'a> {
    pub bake: &'a [u8],
    pub level: &'a [u8],
    pub buildings: &'a [u8],
}

pub struct SharedLevel {
    pub bake: Arc<Bake>,
    pub json: Arc<Value>,
    pub cover: Arc<Vec<u8>>,
    pub scenery: Vec<physics::statics::StaticBody>,
    pub shop_labels: Vec<crate::world_systems::rallies::Label>,
    pub footprints: Vec<crate::crowd::V2>,
    pub building_footprints: Vec<level::Footprint>,
    pub spectator_models: crate::spectators::Models,
    pub chunks: Arc<terrain::cache::ChunkCache>,
    pub stale_bake: bool,
    pub bake_key: String,
}

impl SharedLevel {
    pub fn build(files: &LevelFiles) -> Result<SharedLevel, String> {
        let raw = LevelBake::load(files.bake).map_err(|e| format!("bake: {e}"))?;
        SharedLevel::on_bake(Arc::new(Bake::new(raw)), files.level, files.buildings)
    }

    pub fn on_bake(bake: Arc<Bake>, level: &[u8], buildings: &[u8]) -> Result<SharedLevel, String> {
        let stale_bake = bake.raw.neutral_key != level::key::level_key(level)?;
        let bake_key = bake.raw.neutral_key.clone();
        let mut json: Value = serde_json::from_slice(level).map_err(|e| format!("level: {e}"))?;
        let cover = Arc::new(decode_cover(&json).map_err(|e| format!("level ground cover: {e}"))?);
        assets::level_json::drop_packed(&mut json);
        let scenery = crate::world::scenery(&bake, &json, buildings)?;
        let shop_labels = crate::world::shop_labels(&|x, z| bake.height(x, z), buildings)?;
        let building_footprints = crate::world::building_footprints(&assets::buildings::parse_bin(buildings)?);
        let footprints = crate::spectators::footprint_points(&building_footprints);
        let spectator_models = crate::spectators::Models::from_bin(buildings)?;
        Ok(SharedLevel { bake, json: Arc::new(json), cover, scenery, shop_labels, footprints, building_footprints, spectator_models, chunks: Default::default(), stale_bake, bake_key })
    }
}

pub struct Spawn {
    pub pos: [f32; 3],
    pub rot: [f32; 4],
}

pub struct LevelState {
    pub json: Arc<Value>,
    pub cover: Arc<Vec<u8>>,
    pub statics: StaticBodies,
    pub building_footprints: Vec<level::Footprint>,
    pub ground: BTreeMap<Coord, (u32, f64)>,
    pub active: Vec<crate::world::LinePose>,
    pub shop_labels: Vec<crate::world_systems::rallies::Label>,
    pub stale_bake: bool,
    pub bake_key: String,
}

struct TerrainSurface(Arc<Terrain>);

impl Surface for TerrainSurface {
    fn surface_at(&self, x: f64, z: f64) -> level::SurfaceMix {
        self.0.bake.surface_at(x, z)
    }
}

const SAPLING_RADIUS_M: f64 = 1.0;

pub(crate) fn hull_half(body: &Value, k: usize) -> f32 {
    let at: Vec<f64> = body["shapes"].as_array().into_iter().flatten().flat_map(|s| s["points"].as_array().into_iter().flatten()).filter_map(|p| p[k].as_f64()).collect();
    let (lo, hi) = at.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    if at.is_empty() { 0.0 } else { ((hi - lo) * 0.5) as f32 }
}

impl Game {
    pub fn load(files: &LevelFiles, config: Config, setup: &CarSetup, spawn: Spawn, seed: i64) -> Result<Game, String> {
        Game::load_shared(Arc::new(SharedLevel::build(files)?), config, setup, spawn, seed)
    }

    pub fn load_shared(shared: Arc<SharedLevel>, config: Config, setup: &CarSetup, spawn: Spawn, seed: i64) -> Result<Game, String> {
        let json = shared.json.clone();
        let terrain = Arc::new(Terrain::new(shared.bake.clone(), shared.cover.clone(), &json["coverKinds"], Settings::default(), Tuning { ao_bush_ground: config.f64("level_ao_bush_ground"), snow_bank_width_m: config.f64("snow_bank_width_m") }));
        terrain.use_cache(shared.chunks.clone());
        let car_json = setup.to_json();
        let mut gw = GameWorld::new();
        let mut statics = StaticBodies::new(shared.scenery.clone());
        statics.add_to(&mut gw);
        let car = Car::spawn_from(&mut gw, setup, spawn.pos, spawn.rot, seed);
        let b = &terrain.bake.raw;
        let trees = Trees::new(b.tree_xf.clone(), b.tree_tile_first.clone(), b.tree_tile_n, b.size, TreeParams::from_config(&car_json["config"]));
        let fences = Fences::new(json["fences"].as_array().map(|v| v.as_slice()).unwrap_or(&[]), &|x, z| terrain.bake.height(x, z), &|x, z| {
            terrain.bake.road_nearest(x, z).map_or((f32::INFINITY, 0.0), |n| (n.dist_m, n.half_width_m))
        });
        let mut game = Game::new(gw, car);
        let spectators = crate::spectators::defs_from_json(&json);
        game.level = Some(LevelState { cover: shared.cover.clone(), json, statics, building_footprints: shared.building_footprints.clone(), ground: BTreeMap::new(), active: Vec::new(), shop_labels: shared.shop_labels.clone(), stale_bake: shared.stale_bake, bake_key: shared.bake_key.clone() });
        game.surface = Some(Box::new(TerrainSurface(terrain.clone())));
        game.trees = Some(trees);
        game.fences = Some(fences);
        game.bushes = Some(Bushes::new(BushParams::from_config(&car_json["config"])));
        game.chase = Some(ChaseCamera::new(ChaseParams::from_config(&config, GRAVITY)));
        game.cameras = Some(CameraManager::new(&config, None));
        game.spectators = Some(crate::spectators::Spectators::new(spectators, shared.footprints.clone(), shared.spectator_models.clone(), &config));
        game.fitted = config.clone();
        game.body_layout = Some((setup.id.clone(), setup.config.f64("weight_front")));
        game.config = config;
        game.set_car_locals(setup);
        let _ = game.config.set("level_car_id", config::Value::Str(setup.id.clone()));
        let mut streamer = Streamer::new(terrain, PlanSettings { near_lead_s: game.config.f64("terrain_near_lead_s"), ..PlanSettings::default() });
        let (here, vel) = game.focus();
        streamer.settle(here, vel, 0);
        game.streamer = Some(streamer);
        game.stream_world();
        let facing = game.car.vehicle.transform.basis.column(2);
        if let Some(c) = game.chase.as_mut() {
            c.set_travel_dir(Vec3::new(-facing.x, -facing.y, -facing.z));
        }
        game.start_world_systems(seed);
        game.car.damage.thermal = true;
        game.shared = Some(shared);
        Ok(game)
    }

    pub fn swap_car(&mut self, setup: &CarSetup) {
        let t = self.car.vehicle.transform;
        let worn = self.car.damage.clone();
        self.world.remove(self.car.id);
        self.car = Car::spawn_from(&mut self.world, setup, [t.origin.x, t.origin.y, t.origin.z], physics::vehicle::quat_from_basis(&t.basis), self.config.i64("track_seed"));
        self.car.vehicle.sync(&mut self.world);
        self.car.damage.thermal = true;
        self.body_layout = Some((setup.id.clone(), setup.config.f64("weight_front")));
        self.new_car_unwrecked();
        self.world.world.ragdolls_ignore(self.car.id);
        self.set_car_locals(setup);
        let weather = self.systems.shown.clone();
        if !weather.is_empty() {
            self.show_weather(&weather);
        }
        crate::fitting::start(self);
        if worn.hp > 0.0 {
            let Car { damage, dcfg, .. } = &mut self.car;
            damage.take_wear(&worn, dcfg);
            damage.carry_hp(worn.hp);
        }
        if let Some(c) = self.chase.as_mut() {
            c.retarget();
        }
        self.car_swaps += 1;
    }

    fn set_car_locals(&mut self, setup: &CarSetup) {
        self.half_length = hull_half(&setup.body, 2);
        self.half_width = hull_half(&setup.body, 0);
        self.exhaust = crate::car_visual::exhaust_locals(&self.config, &setup.id, setup.wheelbase);
        self.smoke_local = crate::car_visual::smoke_local(&self.config, setup.wheelbase, setup.engine_pos);
        self.lamps = crate::car_visual::lamp_locals(&self.config, &setup.id);
    }

    pub(crate) fn put_car(&mut self, pose: Transform3D) {
        self.car.reset_to(&mut self.world, pose);
        if let Some(c) = self.chase.as_mut() {
            c.retarget();
        }
    }

    pub fn place_car_at(&mut self, x: f64, z: f64, yaw: f32) {
        if let Some(s) = self.streamer.as_mut() {
            s.settle([x, z], [0.0, 0.0], self.tick_no * TICK_US);
        }
        self.stream_world_at([x, z], [0.0, 0.0]);
        let pose = Transform3D::new(Basis::axis_angle(Vec3::new(0.0, 1.0, 0.0), yaw), Vec3::new(x as f32, (self.ground_height(x, z) + 1.0) as f32, z as f32));
        self.put_car(pose);
        let facing = self.car.vehicle.transform.basis.column(2);
        if let Some(c) = self.chase.as_mut() {
            c.set_travel_dir(Vec3::new(-facing.x, -facing.y, -facing.z));
        }
    }

    fn focus(&self) -> ([f64; 2], [f64; 2]) {
        if let Some(v) = self.flyover_view() {
            let o = v.transform.origin;
            return ([o.x as f64, o.z as f64], [0.0, 0.0]);
        }
        let car = self.car.vehicle.transform.origin;
        let o = self.view().map_or(car, |v| v.transform.origin);
        let v = match self.spectate_pose() {
            Some(_) => self.systems.spectate.as_ref().and_then(|id| self.systems.remote.get(id)).map_or([0.0; 3], |t| t.velocity()),
            None => {
                let v = self.car.vehicle.linear_velocity;
                [v.x, v.y, v.z]
            }
        };
        ([o.x as f64, o.z as f64], [v[0] as f64, v[2] as f64])
    }

    pub(crate) fn stream_world(&mut self) {
        let (here, vel) = self.focus();
        self.stream_world_at(here, vel);
    }

    pub(crate) fn stream_world_at(&mut self, here: [f64; 2], vel: [f64; 2]) {
        let (Some(streamer), Some(level)) = (self.streamer.as_mut(), self.level.as_mut()) else { return };
        let now_us = self.tick_no * TICK_US;
        for (id, built) in std::mem::take(&mut self.stream_done) {
            streamer.finish(id, built);
        }
        for work in streamer.tick(here, vel, crate::tick::TICK_DT, now_us, JOBS_PER_TICK) {
            match self.stream_out.as_mut() {
                Some(out) => out.push(work),
                None => {
                    let (id, built) = work.run(&streamer.terrain);
                    streamer.finish(id, built);
                }
            }
        }
        streamer.guard_collision(here, vel);
        let (car, car_vel) = (self.car.vehicle.transform.origin, self.car.vehicle.linear_velocity);
        streamer.guard_collision([car.x as f64, car.z as f64], [car_vel.x as f64, car_vel.z as f64]);
        let gone: Vec<Coord> = level.ground.keys().filter(|t| !streamer.bodies.contains_key(*t)).copied().collect();
        for t in gone {
            self.world.remove(level.ground.remove(&t).unwrap().0);
        }
        let added: BTreeMap<Coord, _> = streamer.bodies.iter().filter(|(t, c)| level.ground.get(*t).map(|g| g.1) != Some(c.stride)).map(|(t, c)| (*t, c)).collect();
        for (t, c) in added {
            if let Some((old, _)) = level.ground.remove(&t) {
                self.world.remove(old);
            }
            let shape = Shape::height_map(&c.samples, c.n as u32, c.n as u32).scaled([c.stride as f32, 1.0, c.stride as f32]);
            level.ground.insert(t, (self.world.add_static(&shape, c.position, 1, 1), c.stride));
        }
        let (x, z) = (here[0] as f32, here[1] as f32);
        if let Some(trees) = self.trees.as_mut() {
            trees.update(&mut self.world, x, z);
        }
        if let Some(fences) = self.fences.as_mut() {
            fences.update(&mut self.world, x, z);
        }
        let far_reach = self.config.f64("ground_cover_far_reach");
        let bake = &streamer.terrain.bake;
        self.cover.stream(here, far_reach, bake.raw.size as i64, &level.cover, &level.json["coverKinds"], &|x, z| bake.height(x, z) as f64);
        if let Some(bushes) = self.bushes.as_mut() {
            let size = streamer.terrain.bake.raw.size as i64;
            bushes.stream([car.x as f64, car.z as f64], COVER_TILE, |t, params| {
                let mut fields: Vec<BushField> = bush_spots(&level.cover, size, &level.json["coverKinds"], t).into_iter().map(|(pts, r)| BushField::new(pts, r, params)).collect();
                if let Some(trees) = &self.trees {
                    let min = [(t[0] as f64 * COVER_TILE) as f32, (t[1] as f64 * COVER_TILE) as f32];
                    fields.push(BushField::new(trees.saplings(min, COVER_TILE as f32), SAPLING_RADIUS_M, params));
                }
                fields
            });
        }
    }
}
