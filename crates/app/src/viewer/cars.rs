//! Poses, dents and lights every drawn car: the player's own, the stage's pace ghost and other players'.

use super::effects::ghost_wheel_inputs;
use super::{ground, Chunks, World, TUNED};
use assets::bake::LevelBake;
use game::car_visual::{LampBreaking, LampWear};
use game::stage_replay::Other;
use game::world_systems::run::lobby::Pose;
use game::Game;
use glam::{Mat3, Quat, Vec3, Vec4};
use render::car::{CarSource, Shadow, WheelMount};

const GHOST_ALPHA: f32 = 0.35;
const CAR_REACH_M: f64 = 8.0;
const DENT_SEEN_M: f32 = 0.005;

#[derive(Clone)]
pub(super) struct CarVisual {
    head: Vec<[f32; 3]>,
    tail: Vec<[f32; 3]>,
    pipes: Vec<[f32; 4]>,
    smoke_local: [f32; 3],
    ratios: Vec<f64>,
    final_drive: f64,
    wheel_radius: f64,
    redline_rpm: f64,
}

fn car_visual(game: &Game, model: &str) -> CarVisual {
    let base = game::fitting::car_in_model_key(model);
    let row = config::Catalogue::by_id(&game.catalogue.cars, base);
    let f = |key: &str| row.and_then(|r| r.get(key)).and_then(config::Value::as_f64);
    let wheelbase = f("wheelbase").unwrap_or(2.5);
    let engine_pos = f("engine_pos").or_else(|| f("weight_front")).unwrap_or(0.5);
    let (head, tail) = game::car_visual::lamp_locals(&game.config, base);
    let pipes = game::car_visual::exhaust_locals(&game.config, base, wheelbase);
    let smoke_local = game::car_visual::smoke_local(&game.config, wheelbase, engine_pos);
    let engine = game.engine_config_for_model(base);
    let engine_f = |key: &str| engine.as_ref().map_or(0.0, |c| c.f64(key));
    let ratios = engine.as_ref().and_then(|c| c.get("gear_ratios")).and_then(config::Value::as_list).map(|l| l.iter().filter_map(config::Value::as_f64).collect()).unwrap_or_default();
    CarVisual { head, tail, pipes, smoke_local, ratios, final_drive: engine_f("final_drive"), wheel_radius: engine_f("wheel_radius"), redline_rpm: engine_f("redline_rpm") }
}

fn ghost_lamps(game: &Game, vis: &CarVisual, brake: f32, dents: &physics::dents::Dents, wheels: &[(WheelMount, Vec3)], wear: &mut LampWear, now_s: f64) -> render::Lamps {
    let shown = wear.show((&vis.head, &vis.tail), dents, &LampBreaking::from_config(&game.config), now_s);
    let levels = game::car_visual::lamp_levels(game.headlight_amount(), brake, game.config.f64("lamp_tail_running") as f32);
    render::Lamps { head: on_body(&shown.head, dents, wheels), tail: on_body(&shown.tail, dents, wheels), head_level: levels.head, tail_level: levels.tail, brake, look: render::LampLook::from_config(&game.config) }
}

fn chunks_near(chunks: &Chunks, at: [f64; 2], reach: f64) -> Vec<&terrain::Chunk> {
    let overlaps = |c: &terrain::Chunk| (0..2).all(|k| at[k] + reach >= c.job.origin[k] as f64 && at[k] - reach < c.job.origin[k] as f64 + c.job.size_m);
    let mut near: Vec<_> = chunks.values().filter(|c| c.job.level as u8 <= 2 && overlaps(c)).collect();
    near.sort_by_key(|c| c.job.level as u8);
    near
}

fn drawn_height(near: Option<&[&terrain::Chunk]>, bake: &LevelBake, x: f32, z: f32) -> f32 {
    let at = [x as f64, z as f64];
    let under = |c: &&&terrain::Chunk| (0..2).all(|k| (0.0..c.job.size_m).contains(&(at[k] - c.job.origin[k] as f64)));
    match near.and_then(|n| n.iter().find(under)) {
        Some(c) => c.drawn_height(TUNED.snow_depth_m, at[0], at[1]) as f32,
        None => ground(bake, x, z),
    }
}

pub(super) fn car_footprint(car: &CarSource) -> [f32; 2] {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for v in car.parts.iter().flat_map(|p| p.vertices.iter()) {
        lo = [lo[0].min(v.pos[0]), lo[1].min(v.pos[2])];
        hi = [hi[0].max(v.pos[0]), hi[1].max(v.pos[2])];
    }
    [(hi[0] - lo[0]).max(0.0), (hi[1] - lo[1]).max(0.0)]
}

fn dent_at(dents: &physics::dents::Dents, p: Vec3) -> Vec3 {
    physics::vehicle::arr(dents.sample(gdcompat::Vec3::new(p.x, p.y, p.z))).into()
}

pub(super) fn on_body(spots: &[[f32; 4]], dents: &physics::dents::Dents, wheels: &[(WheelMount, Vec3)]) -> Vec<[f32; 4]> {
    spots.iter().map(|&[x, y, z, w]| render::crumple::bent(Vec3::new(x, y, z), wheels, &|p| dent_at(dents, p)).extend(w).to_array()).collect()
}

fn needs_bending(shown: Option<&physics::dents::Dents>, now: &physics::dents::Dents) -> bool {
    shown.map_or(now.any(), |shown| shown.any() != now.any() || shown.gap(now) >= DENT_SEEN_M)
}

fn bend_wheel(dents: &physics::dents::Dents, m: &render::car::WheelMount, cfg: &physics::damage::DamageConfig) -> (f64, physics::dents::Mount) {
    let hub = physics::dents::Hub { at: gdcompat::Vec3::new(m.hub[0], m.hub[1], m.hub[2]), radius: m.radius };
    dents.bend(hub, cfg.damage_wheel_toe_max as f32, cfg.damage_wheel_move_max_m as f32)
}

fn match_wheels(mounts: &[[f32; 3]], hardpoints: &[[f32; 3]]) -> Vec<Option<usize>> {
    let mut taken = vec![false; hardpoints.len()];
    mounts
        .iter()
        .map(|m| {
            let dist = |h: &[f32; 3]| (h[0] - m[0]).powi(2) + (h[2] - m[2]).powi(2);
            let best = (0..hardpoints.len()).filter(|&i| !taken[i]).min_by(|&a, &b| dist(&hardpoints[a]).total_cmp(&dist(&hardpoints[b])))?;
            taken[best] = true;
            Some(best)
        })
        .collect()
}

impl World {
    pub fn set_car_source(&mut self, car: CarSource) -> Result<(), String> {
        self.renderer.set_car(&car)?;
        self.shown_dents = None;
        self.footprint = car_footprint(&car);
        self.wheels = render::effects::wheel_layout(&car);
        self.inp.car = car;
        Ok(())
    }

    pub(super) fn set_lamps(&mut self, game: &Game) {
        let levels = game.lamp_levels();
        let width = self.footprint[0];
        let dents = &game.car.damage.dents;
        if std::mem::replace(&mut self.lamp_swaps, game.car_swaps) != game.car_swaps {
            self.lamp_wear = Default::default();
        }
        let wheels = self.own_wheels_moved(game);
        let shown = self.lamp_wear.show((&game.lamps.0, &game.lamps.1), dents, &LampBreaking::from_config(&game.config), game.tick_no as f64 / 60.0);
        let Some(car) = self.renderer.car_mut() else { return };
        car.lamps = render::Lamps {
            head: on_body(&shown.head, dents, &wheels),
            tail: on_body(&shown.tail, dents, &wheels),
            head_level: levels.head,
            tail_level: levels.tail,
            brake: game.car.brake_lamp as f32,
            look: render::LampLook::from_config(&game.config),
        };
        car.width = width;
        car.cone = render::Cone::new(&game.config, &car.pose, width, game.headlight_amount()).map(|c| render::Cone { sides: shown.beam_sides, ..c });
    }

    pub(super) fn own_wheels_moved(&self, game: &Game) -> Vec<(WheelMount, Vec3)> {
        let hardpoints: Vec<[f32; 3]> = game.car.vehicle.params.iter().map(|p| physics::vehicle::arr(p.hardpoint)).collect();
        let hubs: Vec<[f32; 3]> = self.inp.car.wheels.iter().map(|m| m.hub).collect();
        let moved = |w: Option<usize>| w.and_then(|w| physics::damage::WHEEL_NAMES.iter().position(|n| *n == game.car.vehicle.params[w].name)).map_or(Vec3::ZERO, |i| physics::vehicle::arr(game.car.damage.mounts[i].moved).into());
        self.inp.car.wheels.iter().copied().zip(match_wheels(&hubs, &hardpoints).into_iter().map(moved)).collect()
    }

    pub(super) fn show_dents(&mut self, game: &Game) {
        let dents = &game.car.damage.dents;
        if !needs_bending(self.shown_dents.as_ref(), dents) {
            return;
        }
        let wheels = self.own_wheels_moved(game);
        let push = |p: Vec3| dent_at(dents, p);
        self.renderer.set_car_dents(&wheels, dents.any().then_some(&push as &dyn Fn(Vec3) -> Vec3));
        self.shown_dents = Some(dents.clone());
    }

    pub(super) fn pose_wheels(&mut self, game: &Game) {
        let poses = game::car_visual::wheel_poses(&game.car, game.config.f64("hidden_bump_travel"));
        let hardpoints: Vec<[f32; 3]> = game.car.vehicle.params.iter().map(|p| [p.hardpoint.x, p.hardpoint.y, p.hardpoint.z]).collect();
        let frozen = self.frozen.as_ref();
        let Some(car) = self.renderer.car_mut() else { return };
        if let Some(frozen) = frozen {
            for (pose, w) in car.wheels.iter_mut().zip(&frozen.wheels) {
                (pose.hub, pose.steer, pose.spin, pose.lean) = *w;
            }
            return;
        }
        let mounts = &self.inp.car.wheels;
        let hubs: Vec<[f32; 3]> = mounts.iter().map(|m| m.hub).collect();
        for ((pose, mount), w) in car.wheels.iter_mut().zip(mounts).zip(match_wheels(&hubs, &hardpoints)) {
            if let Some((p, state)) = w.and_then(|w| poses.get(w).zip(game.car.vehicle.wheels.get(w))) {
                (pose.hub, pose.steer, pose.spin, pose.lean) = (p.hub, p.steer, p.spin, p.lean);
                pose.hub[1] = mount.held_in_arch(p.hub[1], state.mount.moved.y);
            }
        }
    }

    pub(super) fn pose_cockpit(&mut self, game: &Game, seat: [f32; 12], steering: f32, shown: bool) {
        let light = self.renderer.car().map(|c| c.light).unwrap_or_default();
        let Some(c) = self.renderer.cockpit_mut() else { return };
        c.visible = shown;
        if !shown {
            return;
        }
        c.pose = seat;
        c.light = light;
        c.wheels[0] = render::cockpit::wheel_pose(steering, game.config.f64("cockpit_steer_ratio") as f32);
    }

    fn pace_visual_for(&mut self, game: &Game, model: &str) -> CarVisual {
        match &self.pace_visual {
            Some((m, v)) if m == model => v.clone(),
            _ => {
                let v = car_visual(game, model);
                self.pace_visual = Some((model.to_string(), v.clone()));
                v
            }
        }
    }

    fn player_visual_for(&mut self, game: &Game, id: &str, model: &str) -> CarVisual {
        match self.player_visuals.get(id) {
            Some((m, v)) if m == model => v.clone(),
            _ => {
                let v = car_visual(game, model);
                self.player_visuals.insert(id.to_string(), (model.to_string(), v.clone()));
                v
            }
        }
    }

    pub(super) fn pose_ghost(&mut self, game: &Game) {
        use game::world_systems::run::game::{ghost_alpha, ghost_car, ghost_motion, ghost_tune};
        let light = self.renderer.car().map(|c| c.light).unwrap_or_default();
        let now = ghost_motion(game);
        let Some((clock, motion)) = now else {
            if let Some(ghost) = self.renderer.ghost_mut() {
                ghost.visible = false;
            }
            self.pace_fx = None;
            return;
        };
        let mut dt = clock - self.ghost_clock;
        if !(0.0..0.5).contains(&dt) {
            (self.ghost_body, dt) = (Default::default(), 0.0);
        }
        self.ghost_clock = clock;
        let (min_y, radius) = (self.renderer.ghost_mut().map_or(0.0, |g| g.min_y), self.ghost_mounts.first().map_or(0.3, |m| m.radius));
        let hubs: Vec<[f32; 3]> = self.ghost_mounts.iter().map(|m| m.hub).collect();
        let drawn = self.ghost_body.step(dt as f32, motion, &hubs, radius, |x, z| game.ground_height(x as f64, z as f64) as f32, ghost_tune(game));
        let model = ghost_car(game).unwrap_or("");
        let vis = self.pace_visual_for(game, model);
        let brake = (-motion.accel * 0.2).clamp(0.0, 1.0);
        let lamps = ghost_lamps(game, &vis, brake, &Default::default(), &[], &mut Default::default(), clock);
        let mut pose = drawn.pose;
        pose[10] -= min_y;
        let mine = game.car.vehicle.transform.origin;
        let apart = ((motion.at[0] - mine.x).hypot(motion.at[1] - mine.z)) as f64;
        let alpha = if game.run_launching() { 1.0 } else { ghost_alpha(apart, game.config.f64("run_ghost_near_m"), game.config.f64("run_ghost_far_m"), game.config.f64("run_ghost_near_alpha")) };
        if let Some(ghost) = self.renderer.ghost_mut() {
            ghost.set_alpha(alpha);
            ghost.visible = true;
            ghost.pose = pose;
            ghost.light = light;
            ghost.lamps = lamps;
            for ((w, m), lift) in ghost.wheels.iter_mut().zip(&self.ghost_mounts).zip(drawn.lift) {
                w.hub = [m.hub[0], m.held_in_arch(m.hub[1] + lift, 0.0), m.hub[2]];
                w.steer = if m.front { drawn.steer } else { 0.0 };
                w.spin = drawn.spin;
            }
        }
        let basis = Mat3::from_cols(Vec3::new(pose[0], pose[1], pose[2]), Vec3::new(pose[3], pose[4], pose[5]), Vec3::new(pose[6], pose[7], pose[8]));
        let origin = Vec3::new(pose[9], pose[10], pose[11]);
        let mut limiter = self.pace_limiter;
        if !vis.ratios.is_empty() && vis.redline_rpm > 0.0 {
            let (gear, rpm) = render::emitters::gear_rpm(motion.speed as f64, &vis.ratios, vis.final_drive, vis.wheel_radius.max(1e-4), vis.redline_rpm);
            if gear + 1 == vis.ratios.len() && rpm >= vis.redline_rpm * 0.995 {
                limiter += 1;
            }
        }
        self.pace_limiter = limiter;
        let wheels = ghost_wheel_inputs(game, basis, origin, &self.ghost_mounts, motion.speed);
        let car = render::emitters::CarIn { basis, origin, vel: -basis.z_axis * motion.speed, misfires: 0, limiter_cuts: limiter, nitrous: false };
        self.pace_fx = Some(render::effects::OtherCar {
            id: "pace".into(),
            wheels,
            car,
            pipes: vis.pipes.iter().map(|p| Vec4::from(*p)).collect(),
            smoke_local: Vec3::from(vis.smoke_local),
        });
    }

    pub fn pose_players(&mut self, game: &Game) {
        let now = platform::now_ms() / 1000.0;
        let light = self.renderer.car().map(|c| c.light).unwrap_or_default();
        let ids = self.renderer.player_ids();
        self.player_fx.clear();
        self.player_visuals.retain(|id, _| ids.iter().any(|i| i == id));
        let others = game.other_cars(now);
        for id in ids {
            let other = others.iter().find(|o| o.pose.id == id).zip(game.systems.remote().get(&id));
            let Some((Other { pose, rolling }, track)) = other.map(|(o, t)| (o.clone(), t)) else {
                if let Some(car) = self.renderer.player_ghost_mut(&id) {
                    car.visible = false;
                }
                self.player_spin.remove(&id);
                continue;
            };
            let Pose { id: _, car: model, stage: _, t: _, pos, rot, speed: _, steer, rpm: _, redline: _, throttle: _, gear: _, hp: _, brake, misfires, limiter_cuts, nitrous, engine_from: _, along_m: _ } = pose;
            let model = game::fitting::car_in_model_key(&model).to_string();
            let vis = self.player_visual_for(game, &id, &model);
            let dents = &track.dents;
            let mounts = self.player_mounts.get(&id).cloned().unwrap_or_default();
            let bent: Vec<_> = mounts.iter().map(|m| bend_wheel(dents, m, &game.car.dcfg)).collect();
            let moved: Vec<(WheelMount, Vec3)> = mounts.iter().copied().zip(bent.iter().map(|(_, m)| physics::vehicle::arr(m.moved).into())).collect();
            let lamps = ghost_lamps(game, &vis, brake, dents, &moved, self.player_lamp_wear.entry(id.clone()).or_default(), now);
            if needs_bending(self.shown_player_dents.get(&id), dents) {
                let push = |p: Vec3| dent_at(dents, p);
                self.renderer.set_player_dents(&id, &moved, dents.any().then_some(&push as &dyn Fn(Vec3) -> Vec3));
                self.shown_player_dents.insert(id.clone(), dents.clone());
            }
            let r = Mat3::from_quat(Quat::from_array(rot).normalize());
            let (x, y, z) = (r.x_axis, r.y_axis, r.z_axis);
            if let Some(car) = self.renderer.player_ghost_mut(&id) {
                car.visible = true;
                car.pose = [x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z, pos[0], pos[1], pos[2]];
                car.light = light;
                car.lamps = lamps;
                let spin = self.player_spin.entry(id.clone()).or_insert((now, 0.0));
                let radius = mounts.first().map_or(0.3, |m| m.radius).max(0.1);
                let dt = (now - spin.0).clamp(0.0, 0.5) as f32;
                *spin = (now, (spin.1 - rolling * dt / radius) % std::f32::consts::TAU);
                for ((w, m), (toe, mount)) in car.wheels.iter_mut().zip(&mounts).zip(&bent) {
                    w.hub = (Vec3::from(m.hub) + Vec3::from(physics::vehicle::arr(mount.moved))).to_array();
                    w.steer = if m.front { steer } else { 0.0 } + *toe as f32;
                    w.lean = -mount.lean();
                    w.spin = spin.1;
                }
            }
            let basis = Mat3::from_cols(x, y, z);
            let origin = Vec3::from(pos);
            let wheels = ghost_wheel_inputs(game, basis, origin, &mounts, rolling);
            let car = render::emitters::CarIn { basis, origin, vel: -basis.z_axis * rolling, misfires, limiter_cuts, nitrous };
            self.player_fx.push(render::effects::OtherCar {
                id: id.clone(),
                wheels,
                car,
                pipes: on_body(&vis.pipes, dents, &moved).into_iter().map(Vec4::from).collect(),
                smoke_local: Vec3::from(vis.smoke_local),
            });
        }
    }

    pub fn set_player_ghost_source(&mut self, id: &str, car: Option<&CarSource>) -> Result<(), String> {
        self.shown_player_dents.remove(id);
        self.player_lamp_wear.remove(id);
        match car {
            Some(c) => {
                self.player_mounts.insert(id.to_string(), c.wheels.clone());
            }
            None => {
                self.player_mounts.remove(id);
                self.player_visuals.remove(id);
            }
        }
        self.renderer.set_player_ghost(id, car, GHOST_ALPHA)
    }

    pub fn show_own_car_as_player(&mut self, id: &str) -> Result<(), String> {
        self.player_mounts.insert(id.to_string(), self.inp.car.wheels.clone());
        self.renderer.set_player_ghost(id, Some(&self.inp.car), GHOST_ALPHA)
    }

    pub fn player_ghost_ids(&self) -> Vec<String> {
        self.renderer.player_ids()
    }

    pub fn set_ghost_source(&mut self, car: Option<&CarSource>) -> Result<(), String> {
        self.ghost_mounts = car.map(|c| c.wheels.clone()).unwrap_or_default();
        self.ghost_body = Default::default();
        self.pace_fx = None;
        self.renderer.set_ghost(car, GHOST_ALPHA)
    }

    pub(super) fn set_car_pose(&mut self, pose: [f32; 12], chunks: Option<&Chunks>) {
        let near = chunks.map(|c| chunks_near(c, [pose[9] as f64, pose[11] as f64], CAR_REACH_M));
        let shadow = Shadow::drape(&pose, self.footprint, TUNED.shadow_soft_m, TUNED.shadow_alpha, TUNED.shadow_fade_m, |x, z| drawn_height(near.as_deref(), &self.inp.bake.raw, x, z));
        if let Some(car) = self.renderer.car_mut() {
            car.pose = pose;
            car.shadow = shadow;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_drawn_wheel_gets_its_own_physics_wheel_in_any_order() {
        let mounts = [[-0.8, 0.3, -1.3], [0.8, 0.3, -1.3], [-0.8, 0.3, 1.3], [0.8, 0.3, 1.3]];
        let hardpoints = [[0.85, 0.0, 1.25], [-0.85, 0.0, -1.25], [0.85, 0.0, -1.25], [-0.85, 0.0, 1.25]];
        assert_eq!(match_wheels(&mounts, &hardpoints), vec![Some(1), Some(2), Some(3), Some(0)]);
    }

    #[test]
    fn centred_or_duplicate_mounts_never_share_a_physics_wheel() {
        let hardpoints = [[-1.0, 0.0, -1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, 1.0]];
        let mounts = [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]];
        let mut got: Vec<usize> = match_wheels(&mounts, &hardpoints).into_iter().flatten().collect();
        got.sort();
        assert_eq!(got, vec![0, 1, 2, 3]);
        assert_eq!(match_wheels(&mounts, &hardpoints[..2]).iter().filter(|w| w.is_none()).count(), 2);
    }

    #[test]
    fn lamps_and_exhaust_pipes_stay_on_the_spot_of_the_drawn_body_they_sit_on() {
        let v = gdcompat::Vec3::new;
        let mut dents = physics::dents::Dents::new(v(-0.8, -0.4, -2.0), v(0.8, 0.4, 2.0));
        let spots = [[-0.7, -0.2, 2.0, 30.0], [-0.8, -0.2, 1.0, 0.5], [0.7, -0.2, 2.0, 1.0]];
        let wheels = [(WheelMount { hub: [-0.7, -0.1, 1.2], radius: 0.3, width: 0.2, front: false, room: f32::INFINITY }, Vec3::new(0.05, 0.0, -0.05))];
        assert_eq!(on_body(&spots, &dents, &[]), spots);
        dents.push(physics::dents::Hit { at: v(-0.8, -0.2, 2.0), push: v(0.0, 0.0, -1.0) }, 0.5, 0.9, 1.0);
        let moved = on_body(&spots, &dents, &wheels);
        for (spot, moved) in spots.iter().zip(&moved) {
            let corner = render::batches::Vertex { pos: [spot[0], spot[1], spot[2]], ..Default::default() };
            let drawn = render::crumple::Body::new(vec![corner; 3]).dent(&wheels, &|p| dent_at(&dents, p));
            assert_eq!((drawn[0].pos, spot[3]), ([moved[0], moved[1], moved[2]], moved[3]));
        }
        assert!(moved[0][2] < spots[0][2] - 0.2, "{moved:?}");
        assert_eq!(moved[2], spots[2]);
    }

    #[test]
    fn a_mending_car_is_rebent_only_when_it_looks_different_and_ends_up_straight() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let paths = crate::viewer::Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
        let files = crate::game_loop::GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
        let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
        let Some(mut game) = assets::testing::or_skip(pollster::block_on(crate::game_loop::load_game(&files))) else { return };
        let car = game::fitting::car_id(&game);
        let Some(inputs) = assets::testing::or_skip(pollster::block_on(crate::viewer::load_car_as(&paths, Some(&car)))) else { return };
        let mut world = World::new(&gpu, inputs, 64, 64).unwrap();
        let hit = physics::dents::Hit { at: gdcompat::Vec3::new(0.0, 0.5, -2.0), push: gdcompat::Vec3::new(0.0, 0.0, 1.0) };
        let damage = &mut game.car.damage;
        damage.hp = damage.max_hp * 0.5;
        damage.dents.push(hit, 0.4, 1.1, 0.6);
        let step = damage.max_hp / 2000.0;
        let (mut frames, mut rebent) = (0, 0);
        while frames == 0 || game.car.damage.dents.any() {
            let before = world.shown_dents.clone();
            world.show_dents(&game);
            frames += 1;
            rebent += usize::from(world.shown_dents != before);
            game.car.damage.heal(step, &game.car.dcfg);
        }
        world.show_dents(&game);
        assert!(rebent > 10 && rebent * 4 < frames, "{rebent} of {frames} frames");
        assert_eq!(world.shown_dents.as_ref(), Some(&game.car.damage.dents));
    }
}
