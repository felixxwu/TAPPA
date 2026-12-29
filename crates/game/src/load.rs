//! `Game::load`: builds a whole game (level, car, streamer, statics, cameras) from the level files and a car setup, and streams the world around the car each tick.

use crate::build_jobs::{CoverSource, Done, Work};
use crate::camera::{CameraManager, ChaseCamera, ChaseParams};
use crate::streamer::Streamer;
use crate::Game;
use assets::bake::LevelBake;
use config::{CarSetup, Config};
use engine_sim::surface::Surface;
use gdcompat::{Basis, Transform3D, Vec3};
use level::Bake;
use physics::bushes::{BushParams, Bushes};
use physics::car::Car;
use physics::static_world::{Fences, trunk_widths, TreeParams, Trees};
use physics::statics::StaticBodies;
use physics::world::GameWorld;
use physics::Shape;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use terrain::cover::{decode_cover, COVER_TILE};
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
        let buildings = assets::buildings::parse_bin(buildings)?;
        let scenery = crate::world::scenery(&bake, &json, &buildings)?;
        let shop_labels = crate::world::shop_labels(&|x, z| bake.height(x, z), &buildings)?;
        let building_footprints = crate::world::building_footprints(&buildings);
        let footprints = crate::spectators::footprint_points(&building_footprints);
        let spectator_models = crate::spectators::Models::from_buildings(&buildings)?;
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
    pub traps: Vec<crate::trap_scene::Site>,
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
        let trees = Trees::new(b.tree_xf.clone(), b.tree_tile_first.clone(), b.tree_tile_n, b.size, TreeParams::from_config(&car_json["config"]))
            .with_trunks(b.tree_kind.clone(), trunk_widths(&b.tree_kinds, &car_json["config"]));
        let fences = Fences::new(json["fences"].as_array().map(|v| v.as_slice()).unwrap_or(&[]), &|x, z| terrain.bake.height(x, z), &|x, z| {
            terrain.bake.road_nearest(x, z).map_or((f32::INFINITY, 0.0), |n| (n.dist_m, n.half_width_m))
        });
        let mut game = Game::new(gw, car);
        let spectators = crate::spectators::defs_from_json(&json);
        game.level = Some(LevelState { cover: shared.cover.clone(), json, statics, building_footprints: shared.building_footprints.clone(), ground: BTreeMap::new(), active: Vec::new(), traps: Vec::new(), shop_labels: shared.shop_labels.clone(), stale_bake: shared.stale_bake, bake_key: shared.bake_key.clone() });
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
            self.put_car_in_weather(&weather);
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
        self.build_world_round([x, z]);
        let pose = Transform3D::new(Basis::axis_angle(Vec3::new(0.0, 1.0, 0.0), yaw), Vec3::new(x as f32, (self.ground_height(x, z) + 1.0) as f32, z as f32));
        self.put_car(pose);
    }

    pub(crate) fn build_world_round(&mut self, at: [f64; 2]) {
        const STILL: [f64; 2] = [0.0, 0.0];
        if let Some(s) = self.streamer.as_mut() {
            s.settle(at, STILL, self.tick_no * TICK_US);
        }
        let workers = self.stream_out.take();
        self.stream_world_at((at, STILL), (at, STILL));
        self.stream_out = workers;
    }

    fn focus(&self) -> ([f64; 2], [f64; 2]) {
        if let Some(v) = self.flyover_view().or_else(|| self.intro_view()) {
            let o = v.transform.origin;
            return ([o.x as f64, o.z as f64], [0.0, 0.0]);
        }
        let car = self.shown_car().body;
        let o = self.view().map_or(car.transform.origin, |v| v.transform.origin);
        ([o.x as f64, o.z as f64], [car.velocity.x as f64, car.velocity.z as f64])
    }

    pub(crate) fn stream_world(&mut self) {
        let (at, vel) = (self.car.vehicle.transform.origin, self.car.vehicle.linear_velocity);
        self.stream_world_at(self.focus(), ([at.x as f64, at.z as f64], [vel.x as f64, vel.z as f64]));
    }

    fn stream_world_at(&mut self, (here, vel): ([f64; 2], [f64; 2]), (car, car_vel): ([f64; 2], [f64; 2])) {
        let (Some(streamer), Some(level)) = (self.streamer.as_mut(), self.level.as_mut()) else { return };
        let now_us = self.tick_no * TICK_US;
        for done in std::mem::take(&mut self.stream_done) {
            match done {
                Done::Ground(id, built) => streamer.finish(id, *built),
                Done::Trees(built) => {
                    if let Some(trees) = self.trees.as_mut() {
                        trees.attach(&mut self.world, built);
                    }
                }
                Done::Cover(tile, layers) => self.cover.attach(tile, layers),
                Done::Bushes(tile, field) => {
                    if let Some(bushes) = self.bushes.as_mut() {
                        bushes.attach(tile, field);
                    }
                }
            }
        }
        for work in streamer.tick(here, vel, crate::tick::TICK_DT, now_us, JOBS_PER_TICK) {
            match self.stream_out.as_mut() {
                Some(out) => out.push(Work::Ground(work)),
                None => {
                    let (id, built) = work.run(&streamer.terrain);
                    streamer.finish(id, built);
                }
            }
        }
        streamer.guard_collision(here, vel);
        streamer.guard_collision(car, car_vel);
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
        let spots = [here, car].map(|p| p.map(|v| v as f32));
        if let Some(trees) = self.trees.as_mut() {
            match self.stream_out.as_mut() {
                Some(out) => {
                    out.extend(trees.request(&mut self.world, &spots).into_iter().map(Work::Trees));
                    trees.guard(&mut self.world, spots[1]);
                }
                None => trees.update(&mut self.world, &spots),
            }
        }
        if let Some(fences) = self.fences.as_mut() {
            fences.update(&mut self.world, &spots);
        }
        let source = CoverSource { cover: level.cover.clone(), json: level.json.clone(), saplings: self.trees.as_ref().map(|t| t.saplings()) };
        let terrain = &streamer.terrain;
        if !level.cover.is_empty() {
            let (far_reach, grid) = (self.config.f64("ground_cover_far_reach"), terrain.bake.raw.size as i64);
            match self.stream_out.as_mut() {
                Some(out) => out.extend(self.cover.request(here, far_reach, grid).into_iter().map(|t| Work::Cover(source.clone(), t))),
                None => self.cover.stream(here, far_reach, grid, |t| source.layers(terrain, t)),
            }
        }
        if let Some(bushes) = self.bushes.as_mut() {
            let build = |t| source.bushes(terrain, t);
            match self.stream_out.as_mut() {
                Some(out) => {
                    out.extend(bushes.request(car, COVER_TILE).into_iter().map(|t| Work::Bushes(source.clone(), t)));
                    bushes.guard(car, COVER_TILE, build);
                }
                None => bushes.stream(car, COVER_TILE, build),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_jobs::cover_tiles_built_on_this_thread;
    use crate::streamer::tests::flat_terrain;
    use physics::boxes_built_on_this_thread;

    fn wooded_game() -> Game {
        const SIZE: usize = 1000;
        let terrain = flat_terrain(SIZE);
        let tree = |i: usize| [1.0, 0.0, 0.0, (i % 100) as f32 * 10.0 - 495.0, 0.0, 16.0, 0.0, 5.0, 0.0, 0.0, 1.0, (i / 100) as f32 * 10.0 - 495.0];
        let tile_of = |t: &[f32; 12]| [t[11], t[3]].map(|v| ((v + 500.0) / 100.0) as usize);
        let mut standing: Vec<[f32; 12]> = (0..100 * 100).map(tree).collect();
        standing.sort_by_key(tile_of);
        let params = TreeParams { radius: 0.5, height: 6.0, min_hitbox_height: 2.0, full_height: 16.0, collision_m: 60.0 };
        let mut gw = GameWorld::new();
        let setup = physics::testing::synthetic_setup(&physics::testing::baseline_car(), &physics::testing::template());
        let car = Car::spawn(&mut gw, &setup, [-300.0, 6.0, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut game = Game::new(gw, car);
        let json = serde_json::json!({"coverKinds": {"1": [[{"shape": "blades"}, 3.0], [{"shape": "bush", "bushRadius": 0.7}, 1.0]]}});
        game.trees = Some(Trees::new(standing.concat(), (0..=100).map(|t| t * 100).collect(), 10, SIZE as f64, params));
        game.bushes = Some(Bushes::new(BushParams { hit_radius_frac: 1.0, drag_strength: 0.1, drag_torque: 0.0, min_speed_mps: 1.0 }));
        game.level = Some(LevelState { json: Arc::new(json), cover: Arc::new(vec![1; SIZE * SIZE]), statics: StaticBodies::new(Vec::new()), building_footprints: Vec::new(), ground: BTreeMap::new(), active: Vec::new(), traps: Vec::new(), shop_labels: Vec::new(), stale_bake: false, bake_key: String::new() });
        game.streamer = Some(Streamer::new(terrain, PlanSettings::default()));
        game.place_car_at(-300.0, 0.0, 0.0);
        game
    }

    fn built_here(g: &Game) -> [usize; 3] {
        [cover_tiles_built_on_this_thread(), boxes_built_on_this_thread(), g.streamer.as_ref().unwrap().built_on_the_tick]
    }

    #[test]
    fn a_fast_drive_with_late_workers_builds_no_part_of_the_world_on_the_tick() {
        const LATE_TICKS: usize = 10;
        const SPEED: f32 = 70.0;
        let mut g = wooded_game();
        g.stream_out = Some(Vec::new());
        let before = built_here(&g);
        let mut building = std::collections::VecDeque::new();
        let mut handed = [0; 4];
        for tick in 0..480 {
            let x = -300.0 + SPEED * tick as f32 / 60.0;
            let seen = ([x as f64, 0.0], [SPEED as f64, 0.0]);
            g.stream_world_at(seen, seen);
            let work = std::mem::take(g.stream_out.as_mut().unwrap());
            for w in &work {
                handed[match w {
                    Work::Ground(_) => 0,
                    Work::Trees(_) => 1,
                    Work::Cover(..) => 2,
                    Work::Bushes(..) => 3,
                }] += 1;
            }
            let terrain = g.streamer.as_ref().unwrap().terrain.clone();
            building.push_back(std::thread::spawn(move || work.into_iter().map(|w| w.run(&terrain)).collect::<Vec<_>>()));
            if building.len() > LATE_TICKS {
                g.stream_done.extend(building.pop_front().unwrap().join().unwrap());
            }
        }
        assert!(handed.iter().all(|&n| n > 5), "precondition: every kind of work was handed out ({handed:?})");
        assert_eq!(built_here(&g), before, "[cover and bush tiles, tree boxes, ground]");
        let under = [((-300.0 + SPEED as f64 * 479.0 / 60.0) / COVER_TILE).floor() as i64, 0];
        assert!(g.cover.tiles.contains_key(&under) && g.bushes.as_ref().unwrap().tiles.contains_key(&under), "the workers' tiles were kept");
    }

    #[test]
    fn a_car_put_somewhere_new_has_its_surroundings_at_once_without_waiting_for_workers() {
        let mut g = wooded_game();
        g.stream_out = Some(Vec::new());
        g.place_car_at(300.0, 200.0, 0.0);
        let under = [(300.0 / COVER_TILE).floor() as i64, (200.0 / COVER_TILE).floor() as i64];
        assert!(g.cover.tiles.contains_key(&under) && g.bushes.as_ref().unwrap().tiles.contains_key(&under));
        g.world.world.step(1.0 / 60.0);
        let trees = g.trees.as_ref().unwrap();
        let near = trees.standing_near(300.0, 200.0, 50.0);
        assert!(!near.is_empty());
        for (id, _) in near {
            let [x, y, z] = trees.center(id);
            assert!(g.world.world.cast_ray([x, y, z - 1.0], [x, y, z + 1.0], 1, None).is_some(), "tree {id} is not solid");
        }
        assert!(g.stream_out.is_some(), "workers carry on afterwards");
    }
}
