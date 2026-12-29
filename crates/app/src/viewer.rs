//! The viewer: the drawn world, updated from the game and rendered once a frame.

mod cars;
mod effects;
mod instances;
mod layout;
mod load;
mod tree_sheets;

pub use load::{load, load_car_as, load_car_on, load_car_source, Inputs, Paths};

use crate::stream::Live;
use assets::bake::LevelBake;
use assets::camera::CameraPath;
use cars::{car_footprint, CarVisual};
use game::car_visual::LampWear;
use game::Game;
use glam::{Mat4, Vec3};
use instances::{camera_cell, cover_changes, wanted_but_cover, CoverShown, GroundShown, RoadTrees, Wanted, ALL_BUT_COVER, COVER_PART, LINE, TRAPS};
use layout::{assemble, Layout};
use load::Kept;
use render::params;
use render::post::Grade;
use render::{Camera, Config, Gpu, Renderer};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use tree_sheets::{padded_sheets, tree_looks};

const CULL_SLACK_M: f32 = 120.0;
const RENDER_HEIGHT: f64 = 720.0;
const LIVE_PER_FRAME: usize = 4000;
const SEAT_REACH_M: f32 = 0.6;

struct Tuned {
    tree_draw_m: f32,
    tree_fade_m: f32,
    fog_end_m: f32,
    fog_curve: f32,
    building_base_dark: f32,
    building_base_height_m: f32,
    shadow_alpha: f32,
    shadow_soft_m: f32,
    snow_depth_m: f64,
    shadow_fade_m: f32,
    cover_reach_m: [f32; 2],
    ao_tree_radius_scale: f32,
    ao_building_reach_m: f64,
    ao_building_ground: f64,
    ao_log_reach_m: f64,
    ao_log_ground: f64,
    ao_spectator_base: f32,
    ao_spectator_base_height_m: f32,
}

static TUNED: std::sync::LazyLock<Tuned> = std::sync::LazyLock::new(|| {
    let c = config::Config::defaults();
    let f = |k: &str| c.f64(k) as f32;
    Tuned {
    tree_draw_m: f("level_tree_draw_m"),
    tree_fade_m: f("level_tree_fade_m"),
    fog_end_m: f("level_fog_end_m"),
    fog_curve: f("level_fog_curve"),
    building_base_dark: f("level_ao_building_base"),
    building_base_height_m: f("level_ao_building_base_height_m"),
    shadow_alpha: f("car_shadow_alpha"),
    shadow_soft_m: f("car_shadow_soft_m"),
    snow_depth_m: f("snow_visual_depth_m") as f64,
    shadow_fade_m: f("car_shadow_fade_height_m"),
        cover_reach_m: [f("ground_cover_reach"), f("ground_cover_far_reach")],
        ao_tree_radius_scale: f("level_ao_tree_radius_scale"),
        ao_building_reach_m: c.f64("level_ao_building_reach_m"),
        ao_building_ground: c.f64("level_ao_building_ground"),
        ao_log_reach_m: c.f64("level_ao_log_reach_m"),
        ao_log_ground: c.f64("level_ao_log_ground"),
        ao_spectator_base: f("level_ao_spectator_base"),
        ao_spectator_base_height_m: f("level_ao_spectator_base_height_m"),
    }
});

fn crowd_rows(spectators: &game::spectators::Spectators, ground: &dyn Fn(f64, f64) -> f64, gw: &physics::world::GameWorld) -> Vec<Vec<f32>> {
    let mut rows = vec![Vec::new(); spectators.models.foot.len()];
    for f in spectators.figures(ground) {
        let (s, c) = f.yaw.sin_cos();
        rows[f.model].extend([c, 0.0, s, f.pos[0], 0.0, 1.0, 0.0, f.pos[1], -s, 0.0, c, f.pos[2]]);
    }
    let m = &spectators.models;
    for (model, p) in spectators.fallen(gw) {
        let r = glam::Mat3::from_quat(glam::Quat::from_xyzw(p.rot[0], p.rot[1], p.rot[2], p.rot[3]));
        let lift = m.foot[model] - m.height * 0.5;
        let at = glam::Vec3::from(p.pos) + r * glam::Vec3::new(0.0, lift, 0.0);
        rows[model].extend([r.x_axis.x, r.y_axis.x, r.z_axis.x, at.x, r.x_axis.y, r.y_axis.y, r.z_axis.y, at.y, r.x_axis.z, r.y_axis.z, r.z_axis.z, at.z]);
    }
    rows
}

fn live_crowd(game: &Game) -> Option<Vec<Vec<f32>>> {
    let (sp, streamer) = (game.spectators.as_ref()?, game.streamer.as_ref()?);
    Some(crowd_rows(sp, &|x, z| streamer.terrain.bake.height(x, z) as f64, &game.world))
}

fn ground(b: &LevelBake, x: f32, z: f32) -> f32 {
    b.height(x as f64, z as f64) as f32
}

type Chunks = HashMap<(u8, [i64; 2]), terrain::Chunk>;

fn upright_fov(fov: f32, aspect: f32) -> f32 {
    if aspect >= 1.0 {
        return fov;
    }
    2.0 * ((fov / 2.0).tan() / aspect.sqrt()).atan()
}

pub(crate) fn camera_at(f: &[f32], aspect: f32, batches: u32) -> (Camera, [f32; 3]) {
    let col = |i: usize, w: f32| Vec3::new(f[i], f[i + 1], f[i + 2]).extend(w);
    let eye = Vec3::new(f[9], f[10], f[11]);
    let view = Mat4::from_cols(col(0, 0.0), col(3, 0.0), col(6, 0.0), col(9, 1.0)).inverse();
    let vp = Mat4::perspective_rh(upright_fov(f[12].to_radians(), aspect), aspect, f[14], f[13]) * view;
    let (r0, r1, r2, r3) = (vp.row(0), vp.row(1), vp.row(2), vp.row(3));
    let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2].map(|p| (p / p.truncate().length()).to_array());
    let cam = Camera { planes, pos_radius: [eye.x, eye.y, eye.z, CULL_SLACK_M], view_proj: vp.to_cols_array_2d(), info: [0, batches, 0, 0] };
    (cam, eye.to_array())
}

fn rear_camera(pose: &[f32; 12], half_length: f32, cfg: &render::mirror::Config, clip: [f32; 2], batches: u32) -> Camera {
    let (up, rear) = (Vec3::new(pose[3], pose[4], pose[5]), Vec3::new(pose[6], pose[7], pose[8]));
    let origin = Vec3::new(pose[9], pose[10], pose[11]);
    let (up, rear) = (up.normalize_or_zero(), rear.normalize_or_zero());
    let eye = origin + up * cfg.eye_height_m + rear * (half_length + cfg.eye_back_m);
    let pitch = cfg.pitch_down_deg.to_radians();
    let dir = (rear * pitch.cos() - up * pitch.sin()).normalize();
    let view = Mat4::look_at_rh(eye, eye + dir, up);
    let vp = Mat4::perspective_rh(cfg.fov_deg.to_radians(), cfg.aspect, clip[1], clip[0]) * view;
    let (r0, r1, r2, r3) = (vp.row(0), vp.row(1), vp.row(2), vp.row(3));
    let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2].map(|p| (p / p.truncate().length()).to_array());
    Camera { planes, pos_radius: [eye.x, eye.y, eye.z, CULL_SLACK_M], view_proj: vp.to_cols_array_2d(), info: [0, batches, 0, 0] }
}

fn looking(eye: Vec3, target: Vec3, fov: f32, clip: [f32; 2]) -> [f32; 15] {
    let z = (eye - target).normalize();
    let x = Vec3::Y.cross(z).normalize();
    let mut f = [0.0; 15];
    f[..9].copy_from_slice(&[x, z.cross(x), z].map(|c| c.to_array()).concat());
    f[9..12].copy_from_slice(&eye.to_array());
    (f[12], f[13], f[14]) = (fov, clip[0], clip[1]);
    f
}

pub struct World {
    pub renderer: Renderer,
    pub photos: game::trap_scene::Photos,
    pub alpha: f32,
    pub mirror_away: f32,
    smooth: crate::smooth::Smooth,
    shutter: render::motion::Shutter,
    pub size: (u32, u32),
    inp: Kept,
    layout: Layout,
    live: Live,
    params: Vec<[f32; 4]>,
    footprint: [f32; 2],
    pub cam: Option<String>,
    pub eye: Option<[f32; 15]>,
    pub frozen: Option<crate::state::Frozen>,
    last_camera: [f32; 15],
    wheels: Vec<([f32; 3], f32, f32)>,
    game_fx: Option<(i64, [f32; 12])>,
    fx_swaps: u32,
    ghost_body: game::world_systems::run::ghost::GhostBody,
    ghost_clock: f64,
    ghost_mounts: Vec<render::car::WheelMount>,
    pace_visual: Option<(String, CarVisual)>,
    player_visuals: HashMap<String, (String, CarVisual)>,
    player_mounts: HashMap<String, Vec<render::car::WheelMount>>,
    pace_limiter: i64,
    pace_fx: Option<render::effects::OtherCar>,
    player_fx: Vec<render::effects::OtherCar>,
    player_spin: std::collections::HashMap<String, (f64, f32)>,
    shown_dents: Option<physics::dents::Dents>,
    lamp_wear: LampWear,
    lamp_swaps: u32,
    player_lamp_wear: HashMap<String, LampWear>,
    shown_player_dents: std::collections::HashMap<String, physics::dents::Dents>,
    felled_rev: u32,
    snow: bool,
    tree_cell: [i64; 2],
    cover_shown: CoverShown,
    ground: GroundShown,
    pub clip: [f32; 2],
    row: i64,
    road_trees: RoadTrees,
    trees: usize,
}

fn render_size(path: &CameraPath) -> (u32, u32) {
    let height = path.config["render_height"].as_f64().unwrap_or(RENDER_HEIGHT);
    ((height * 16.0 / 9.0 / path.horizontal_stretch.max(0.01)).round() as u32, height as u32)
}

fn start_rally(game: &mut Game) -> Result<(), String> {
    game.replay = None;
    game.pose_feed = false;
    let car = game::fitting::car_id(game);
    game.profile.cars = vec![serde_json::json!(car)];
    game.run_menu_boot();
    let _ = game.config.set("run_entry_any_car", config::Value::Bool(true));
    let opponent = game.opponents().into_iter().next().ok_or("no opponents")?;
    if game.run_start(&car, &opponent) { Ok(()) } else { Err("no stage could be built".into()) }
}

pub fn start_intro_film(game: &mut Game, kind: &str) -> Result<(), String> {
    if kind != "traps" {
        let _ = game.config.set("run_boss_every", config::Value::Int(1));
    }
    game.systems.intros = true;
    start_rally(game)?;
    if kind == "start" {
        for _ in 0..3 {
            game.run_key("go");
        }
    }
    Ok(())
}

pub fn drive_first_stage(game: &mut Game, race: bool, nitrous: bool, ticks: usize) -> Result<(), String> {
    use physics::car::CarInput;
    if race {
        let _ = game.config.set("run_boss_every", config::Value::Int(1));
    }
    if nitrous {
        let car = game::fitting::car_id(game);
        game.profile.set_setting("garage", serde_json::json!({ car: { "bought": ["nitrous"], "fitted": ["nitrous"] } }), 0.0);
    }
    start_rally(game)?;
    game.run_key("go");
    game.run_key("go");
    game.systems.run_mut().ok_or("no run")?.countdown_s = 0.0;
    let mut held = [0.0; 10];
    held[CarInput::ACCELERATE] = 1.0;
    held[CarInput::NITROUS] = if nitrous { 1.0 } else { 0.0 };
    for _ in 0..ticks {
        game.tick(&game::TickInput::pack(&held, &[]));
    }
    Ok(())
}

impl World {
    fn show_season(&mut self, snow: bool) {
        let picked = &self.inp.season_layers[snow as usize];
        let (sheets, scales) = padded_sheets(&self.inp.sheets, picked);
        for (layer, sheet) in sheets.iter().enumerate() {
            self.renderer.set_tree_sheet(layer as u32, sheet);
        }
        for (dst, (tint, scale)) in self.params.iter_mut().skip(params::TREE_TINTS).zip(tree_looks(&self.inp.tree_layers, picked, &scales)) {
            *dst = [tint[0], tint[1], tint[2], scale];
        }
    }

    pub fn new(gpu: &Gpu, inputs: Inputs, width: u32, height: u32) -> Result<World, String> {
        let Inputs { kept: inp, upload } = inputs;
        let (width, height) = if width == 0 || height == 0 { render_size(&inp.path) } else { (width, height) };
        let (assets, mut layout) = assemble(&inp, upload.level)?;
        let renderer = Renderer::with_config(&gpu.device, &gpu.queue, &assets, Config { width, height, gl: gpu.gl, ..Config::default() })?;
        layout.terrain_ids = (0..assets.terrain.len()).map(|l| renderer.batches.terrain_id(l)).collect();
        layout.mesh_ids = (0..assets.meshes.len()).map(|m| renderer.batches.mesh_id(m)).collect();
        let params = assets.material.params;
        drop((assets.meshes, assets.textures, assets.material.layers));
        let mut renderer = renderer;
        renderer.set_sky(&upload.sky)?;
        drop(upload.sky);
        renderer.set_night_sky(&upload.night_sky)?;
        drop(upload.night_sky);
        renderer.set_props(&upload.props)?;
        drop(upload.props);
        renderer.set_places(layout.places());
        renderer.set_car(&inp.car)?;
        renderer.set_cockpit()?;
        let vr = &inp.path.config["virtual_resolution"];
        let virtual_resolution = [vr[0].as_f64().unwrap_or(480.0) as f32, vr[1].as_f64().unwrap_or(360.0) as f32];
        renderer.set_post(virtual_resolution, &Grade::default());
        let footprint = car_footprint(&inp.car);
        let wheels = render::effects::wheel_layout(&inp.car);
        renderer.set_effects();
        let live = Live::new(renderer.instance_capacity());
        let path = &inp.path.camera;
        let clip = [path.get(13).copied().unwrap_or(0.1), path.get(14).copied().unwrap_or(4000.0)];
        Ok(World { renderer, photos: Default::default(), alpha: 1.0, mirror_away: 0.0, smooth: Default::default(), shutter: Default::default(), size: (width, height), inp, layout, live, params, footprint, cam: None, eye: None, frozen: None, last_camera: [0.0; 15], wheels, game_fx: None, fx_swaps: 0, ghost_body: Default::default(), ghost_clock: 0.0, ghost_mounts: Vec::new(), pace_visual: None, player_visuals: Default::default(), player_mounts: Default::default(), pace_limiter: 0, pace_fx: None, player_fx: Vec::new(), player_spin: Default::default(), shown_dents: None, lamp_wear: Default::default(), lamp_swaps: 0, player_lamp_wear: Default::default(), shown_player_dents: Default::default(), felled_rev: 0, snow: false, tree_cell: [i64::MIN; 2], cover_shown: CoverShown::new(), ground: GroundShown::default(), clip, row: -2, road_trees: RoadTrees::default(), trees: 0 })
    }

    pub fn bake(&self) -> std::sync::Arc<level::Bake> {
        self.inp.bake.clone()
    }

    pub fn ticks(&self) -> usize {
        self.inp.path.ticks as usize
    }

    pub fn hz(&self) -> f64 {
        self.inp.path.hz as f64
    }

    pub fn size_at_height(inputs: &Inputs, height: u32) -> (u32, u32) {
        let (w, h) = render_size(&inputs.kept.path);
        ((w as f64 * height as f64 / h as f64).round() as u32, height)
    }

    pub fn logical_size(&self) -> (u32, u32) {
        render_size(&self.inp.path)
    }

    pub fn fit_window(&mut self, window: (u32, u32)) {
        let path = &self.inp.path;
        let height = path.config["render_height"].as_f64().unwrap_or(RENDER_HEIGHT);
        let size = render::post::logical_size(window, path.horizontal_stretch as f32, height as f32);
        self.size = size;
        self.renderer.resize(size);
    }

    pub fn dropped(&self) -> u32 {
        self.live.dropped
    }

    pub fn scenery_counts(&self) -> (usize, usize) {
        (self.trees, self.cover_shown.len())
    }

    fn tree_row(&self, at: [f32; 3], indexed: Option<&level::Bake>) -> i64 {
        let b = &self.inp.bake.raw;
        if b.vis_row_count() == 0 {
            return -1;
        }
        if let Some(lb) = indexed {
            return b.row_for_sample(lb.nearest_sample(at[0] as f64, at[2] as f64));
        }
        let d = |i: usize| (b.sx[i] - at[0]).powi(2) + (b.sz[i] - at[2]).powi(2);
        let nearest = (0..b.sx.len()).min_by(|&x, &y| d(x).total_cmp(&d(y))).unwrap_or(0);
        b.row_for_sample(nearest)
    }
}

fn car_cam(pose: &[f32; 12], mode: &str) -> [f32; 12] {
    let (x, z) = (Vec3::new(pose[0], pose[1], pose[2]), Vec3::new(pose[6], pose[7], pose[8]));
    let target = Vec3::new(pose[9], pose[10], pose[11]) + Vec3::Y * 0.5;
    let dir = match mode {
        "side" => x,
        "front" => -z,
        "rear" => z,
        _ => (x - z).normalize(),
    };
    let eye = target + dir * 5.5 + Vec3::Y * 1.0;
    let back = (eye - target).normalize();
    let right = Vec3::Y.cross(back).normalize();
    let up = back.cross(right);
    [right.x, right.y, right.z, up.x, up.y, up.z, back.x, back.y, back.z, eye.x, eye.y, eye.z]
}

fn game_pose(t: &gdcompat::Transform3D) -> [f32; 12] {
    let (x, y, z) = (t.basis.column(0), t.basis.column(1), t.basis.column(2));
    [x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z, t.origin.x, t.origin.y, t.origin.z]
}

impl World {
    pub fn set_signs(&mut self, font: &ui::FontMetrics, signs: &[render::Sign]) {
        self.renderer.set_signs(font, signs);
    }

    pub fn set_beam(&mut self, foot: Option<[f32; 3]>) {
        self.renderer.set_beam(foot);
    }

    pub fn set_racing_line(&mut self, chevrons: &[render::props::Chevron]) {
        self.renderer.set_racing_line(chevrons);
    }

    pub fn set_tape(&mut self, tapes: &[[[f32; 3]; 2]], coins: &[[f32; 3]], seconds: f32) {
        self.renderer.set_tape(tapes, coins, seconds);
    }

    pub fn set_arrow(&mut self, rows: Option<[f32; 12]>) {
        self.renderer.set_arrow(rows);
    }

    pub fn draw_game(&mut self, game: &Game, seconds: f32, enc: &mut wgpu::CommandEncoder) {
        let Some(view) = game.view() else { return };
        let (b, o) = (&view.transform.basis, view.transform.origin);
        let mut f = [b.column(0).x, b.column(0).y, b.column(0).z, b.column(1).x, b.column(1).y, b.column(1).z, b.column(2).x, b.column(2).y, b.column(2).z, o.x, o.y, o.z, view.fov, self.clip[0], self.clip[1]];
        if let Some(eye) = self.eye {
            f = eye;
        } else if let Some(mode) = &self.cam {
            f[..12].copy_from_slice(&car_cam(&game_pose(&game.car.vehicle.transform), mode));
        }
        let car_raw = game_pose(&game.car.vehicle.transform);
        self.smooth.push(game.tick_no as u64, car_raw, std::array::from_fn(|i| f[i]), game.car.steering as f32);
        let blend = self.alpha < 1.0 && self.eye.is_none() && self.cam.is_none();
        let view12 = if blend { self.smooth.view(self.alpha) } else { std::array::from_fn(|i| f[i]) };
        f[..12].copy_from_slice(&view12);
        self.last_camera = f;
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        let (cam, eye) = camera_at(&f, aspect, self.renderer.batch_count());
        let row = self.tree_row(eye, game.streamer.as_ref().map(|s| &*s.terrain.bake));
        let cell = camera_cell([eye[0], eye[2]]);
        let ground_changed = self.ground.follow(game.streamer.as_ref(), &self.layout);
        let mut changes = Vec::new();
        let snow = game.world_snow();
        if snow != self.snow {
            self.snow = snow;
            self.show_season(snow);
            changes = self.live.restock();
        }
        let lines_changed = self.layout.sync_lines(&mut self.renderer, &self.inp.bake.raw, game.level.as_ref().map_or(&[], |l| &l.active[..]));
        let sites = game.level.as_ref().map_or(&[][..], |l| &l.traps[..]);
        let lines_changed = self.layout.sync_traps(&mut self.renderer, &self.inp.bake.raw, sites, game.traps_shown()) || lines_changed;
        if lines_changed {
            self.renderer.set_places(self.layout.places());
        }
        let cover = cover_changes(&self.layout.tufts, &game.cover, [eye[0], eye[2]], &mut self.cover_shown);
        if !cover.is_empty() {
            changes.extend(self.live.swap(COVER_PART, cover));
        }
        if cell != self.tree_cell || lines_changed || row != self.row || ground_changed || game.felled.rev() != self.felled_rev {
            let mut keys;
            let from_road = self.road_trees.seen_from(&self.inp.bake.raw, row);
            (keys, self.trees) = wanted_but_cover(&self.inp, &self.layout, from_road, &self.ground.keys, game, [eye[0], eye[2]]);
            keys.extend((0..self.layout.active.len() as u64).map(|i| LINE | self.layout.line_rev << 16 | i));
            keys.extend(self.layout.traps.map(|_| TRAPS | self.layout.trap_rev));
            changes.extend(self.live.retarget(ALL_BUT_COVER, &keys));
            (self.row, self.tree_cell, self.felled_rev) = (row, cell, game.felled.rev());
        }
        let mut wanted = Wanted::new(&self.inp, &self.layout, game, &self.ground.cuts);
        changes.extend(self.live.fill(&mut self.renderer, &mut |k| wanted.instance(k), LIVE_PER_FRAME));
        let pose = if blend { self.smooth.car(self.alpha) } else { car_raw };
        let chunks = game.streamer.as_ref().map(|s| &s.chunks);
        self.set_car_pose(pose, chunks);
        self.pose_wheels(game);
        self.show_dents(game);
        if let Some(car) = self.renderer.car_mut() {
            self.smooth.set_wheels(car.wheels.iter().map(|w| [w.hub[0], w.hub[1], w.hub[2], w.steer, w.lean, w.spin]).collect());
            if blend {
                for (w, b) in car.wheels.iter_mut().zip(self.smooth.wheels(self.alpha)) {
                    (w.hub, w.steer, w.lean, w.spin) = ([b[0], b[1], b[2]], b[3], b[4], b[5]);
                }
            }
        }
        self.set_lamps(game);
        self.pose_ghost(game);
        self.pose_players(game);
        self.run_game_effects(game);
        if let Some(rows) = live_crowd(game) {
            self.renderer.set_crowd(&rows);
        }
        if let Some(frozen) = &self.frozen {
            self.renderer.set_crowd(&frozen.crowd);
        }
        let moved = self.eye.is_some() || game.look_stick.is_some();
        let seat = game.cameras.as_ref().filter(|_| moved).map_or(view12, |c| game_pose(&c.cockpit_view(&crate::state::xf_from_list(&pose)).transform));
        let in_seat = Vec3::from_slice(&view12[9..]).distance(Vec3::from_slice(&seat[9..])) < SEAT_REACH_M;
        let cockpit = game.in_cockpit() && in_seat && self.cam.is_none();
        if let Some(car) = self.renderer.car_mut() {
            car.body_hidden = game.debug_overlay != game::DebugOverlay::Off || cockpit;
            car.wheels_hidden = cockpit;
        }
        let shapes = (game.debug_overlay != game::DebugOverlay::Off).then(|| {
            let mut lines = game::debug_draw::arrows(&game.car);
            let mut triangles = game::debug_draw::hull(&game.car);
            for on_car in [&mut lines, &mut triangles] {
                crate::smooth::carry(on_car, &car_raw, &pose);
            }
            if let (game::DebugOverlay::ReadoutsAndTiles, Some(streamer)) = (game.debug_overlay, &game.streamer) {
                triangles.splice(0..0, game::debug_draw::tile_fills(&game.car, streamer));
                lines.extend(game::debug_draw::tile_borders(&game.car, streamer));
            }
            (triangles, lines)
        });
        self.renderer.set_debug(shapes.as_ref().map(|(t, l)| (&t[..], &l[..])));
        self.apply_weather(game);
        let steering = if blend { self.smooth.steering(self.alpha) } else { game.car.steering as f32 };
        self.pose_cockpit(game, seat, steering, cockpit);
        params::set_time(&mut self.params, self.frozen.as_ref().map_or(seconds, |f| f.seconds));
        self.renderer.set_params(&self.params);
        let mirror_cfg = render::mirror::Config { away: self.mirror_away, ..render::mirror::Config::from_config(&game.config) };
        let mirror = (game::hud::live::mirror_shown(game) && self.eye.is_none() && self.cam.is_none())
            .then(|| rear_camera(&pose, game.half_length, &mirror_cfg, self.clip, self.renderer.batch_count()));
        self.renderer.set_mirror(mirror, mirror_cfg);
        self.take_ticket_photo(game, &pose);
        let open_s = if self.eye.is_none() { game.config.f64("motion_blur_shutter_s") as f32 } else { 0.0 };
        let drawn_s = self.smooth.drawn_s(if blend { self.alpha } else { 1.0 });
        self.renderer.set_motion(self.shutter.frame(&cam, drawn_s, open_s));
        self.renderer.change(changes);
        self.renderer.frame(&cam, &[], enc);
    }

    pub fn capture(&self, game: &Game, seconds: f32) -> Value {
        let wheels: Vec<[f32; 6]> = self.renderer.car().map_or_else(Vec::new, |c| c.wheels.iter().map(|w| [w.hub[0], w.hub[1], w.hub[2], w.steer, w.spin, w.lean]).collect());
        let crowd = live_crowd(game).unwrap_or_default();
        let felled: Vec<(u32, [f32; 12])> = game.felled.poses().map(|(id, t)| (id, crate::state::xf_to_list(t))).collect();
        serde_json::json!({
            "car": game::fitting::car_id(game),
            "model": game::fitting::drawn_car(game),
            "dents": game.car.damage.dents.to_flat(),
            "car_pose": crate::state::xf_to_list(&game.car.vehicle.transform),
            "wheels": wheels,
            "camera": self.last_camera,
            "tick": game.tick_no,
            "seconds": seconds,
            "weather": game.systems.shown,
            "brake": game.car.brake_lamp,
            "crowd": crowd,
            "felled": felled,
        })
    }

    fn take_ticket_photo(&mut self, game: &Game, pose: &[f32; 12]) {
        let course = game.systems.run().and_then(|r| r.traps.as_ref());
        let Some(cell) = self.photos.due(course, [pose[9], pose[11]]) else { return };
        let (Some(trap), Some(site)) = (course.and_then(|c| c.traps.get(cell)), game.level.as_ref().and_then(|l| l.traps.get(cell))) else { return };
        let right = (site.width_m / 2.0) as f32 - LENS_INSIDE_EDGE_M;
        let (x, z) = (trap.at[0] + trap.dir[0] * LENS_BEYOND_M - trap.dir[1] * right, trap.at[1] + trap.dir[1] * LENS_BEYOND_M + trap.dir[0] * right);
        let eye = Vec3::new(x, ground(&self.inp.bake.raw, x, z) + LENS_UP_M, z);
        let car = Vec3::new(pose[9], pose[10], pose[11]);
        let view = looking(eye, car, game::trap_scene::photo_fov_deg(eye.distance(car)), self.clip);
        let (camera, _) = camera_at(&view, ui::PHOTO_PX[0] / ui::PHOTO_PX[1], self.renderer.batch_count());
        self.renderer.take_photo(cell, camera);
    }

    fn look_from(&mut self, eye: Vec3, target: Vec3, fov: f32) {
        self.eye = Some(looking(eye, target, fov, self.clip));
    }

    pub fn aim_at_trap(&mut self, game: &mut Game, spec: &str, flash: bool) -> Result<(), String> {
        use game::world_systems::run::{speed_traps::Passed, Phase};
        let v: Vec<f32> = number_list("--trap", spec)?;
        let n = (v[0].max(1.0) as usize) - 1;
        let or = |i: usize, d: f32| v.get(i).copied().unwrap_or(d);
        start_rally(game)?;
        let run = game.systems.run_mut().ok_or("--trap: no run")?;
        run.phase = Phase::Driving;
        let now = run.elapsed_s;
        let traps = &mut run.traps.as_mut().ok_or("--trap: the first stage has no speed traps")?.traps;
        for t in traps.iter_mut().take(n) {
            t.passed = Some(Passed::Skipped);
        }
        let t = traps.get_mut(n).ok_or("--trap: there is no such trap")?;
        if flash {
            (t.passed, t.passed_s) = (Some(Passed::At(t.target_mph)), now);
        }
        let (at, dir) = (t.at, t.dir);
        let spot = |back: f32, right: f32| [at[0] - dir[0] * back - dir[1] * right, at[1] - dir[1] * back + dir[0] * right];
        let ground = |p: [f32; 2]| game.streamer.as_ref().map_or(0.0, |s| s.terrain.bake.height(p[0] as f64, p[1] as f64) as f32);
        let stand = game.level.as_ref().and_then(|l| l.traps.get(n)).ok_or("--trap: nothing stands at the trap")?.camera.at;
        let eye = spot(or(1, 8.0), or(2, 0.0));
        let eye = Vec3::new(eye[0], ground(eye) + or(3, 1.4), eye[1]);
        let parked = spot(or(1, 8.0) + PARKED_BEHIND_M, 0.0);
        let at = gdcompat::Vec3::new(parked[0], ground(parked) + 1.0, parked[1]);
        let look = Vec3::new(stand[0], ground(stand) + or(5, 2.6), stand[1]);
        game.car.reset_to(&mut game.world, gdcompat::Transform3D { origin: at, ..gdcompat::Transform3D::IDENTITY });
        if let Some(s) = game.streamer.as_mut() {
            s.settle([eye.x as f64, eye.z as f64], [0.0; 2], 0);
        }
        self.look_from(eye, look, or(4, 50.0));
        Ok(())
    }

    pub fn photograph_traps(&mut self, gpu: &Gpu, game: &mut Game) -> Result<game::pages::tickets::Tickets, String> {
        use game::world_systems::run::speed_traps::Passed;
        let count = game.systems.run().and_then(|r| r.traps.as_ref()).map_or(0, |c| c.traps.len());
        for i in 0..count {
            let Some(t) = game.systems.run().and_then(|r| r.traps.as_ref()).map(|c| c.traps[i].clone()) else { continue };
            let dir = Vec3::new(t.dir[0], 0.0, t.dir[1]);
            let at = Vec3::new(t.at[0], 0.0, t.at[1]) + dir * PHOTOGRAPHED_BEYOND_M;
            let y = game.streamer.as_ref().map_or(0.0, |s| s.terrain.bake.height(at.x as f64, at.z as f64) as f32) + 0.5;
            let basis = gdcompat::Basis::axis_angle(gdcompat::Vec3::UP, (-dir.x).atan2(-dir.z));
            game.car.reset_to(&mut game.world, gdcompat::Transform3D::new(basis, gdcompat::Vec3::new(at.x, y, at.z)));
            if let Some(s) = game.streamer.as_mut() {
                s.settle([at.x as f64, at.z as f64], [0.0; 2], 0);
            }
            let from = at - dir * 12.0;
            self.look_from(from.with_y(y + 2.0), at.with_y(y), 60.0);
            self.settle_game(gpu, game);
            if let Some(course) = game.systems.run_mut().and_then(|r| r.traps.as_mut()) {
                course.traps[i].passed = Some(Passed::At(t.target_mph + i as i64));
            }
            self.settle_game(gpu, game);
        }
        let course = game.systems.run().and_then(|r| r.traps.as_ref()).ok_or("the stage has no speed traps")?;
        Ok(game::pages::tickets::Tickets { traps: course.traps.clone(), to_spend: course.beaten() })
    }

    pub fn aim_at_crowd(&mut self, game: &mut Game, spec: &str) -> Result<(), String> {
        let v: Vec<f32> = number_list("--eye", spec)?;
        if v.len() < 4 {
            return Err("--eye wants ex,ez,tx,tz[,h,fov[,ty]]".into());
        }
        let ground = |game: &Game, x: f32, z: f32| game.streamer.as_ref().map_or(0.0, |s| s.terrain.bake.height(x as f64, z as f64) as f32);
        let eye = Vec3::new(v[0], ground(game, v[0], v[1]) + v.get(4).copied().unwrap_or(2.0), v[1]);
        let target = Vec3::new(v[2], v.get(6).copied().unwrap_or(eye.y - 1.0), v[3]);
        self.look_from(eye, target, v.get(5).copied().unwrap_or(66.0));
        if v.len() > 6 {
            return Ok(());
        }
        let parked = eye + (eye - target).with_y(0.0).normalize_or_zero() * 30.0;
        let at = gdcompat::Vec3::new(parked.x, ground(game, parked.x, parked.z) + 1.0, parked.z);
        game.replay = None;
        game.pose_feed = false;
        game.car.reset_to(&mut game.world, gdcompat::Transform3D { origin: at, ..gdcompat::Transform3D::IDENTITY });
        for _ in 0..180 {
            game.tick(&game::TickInput::default());
        }
        let pose = game::spectators::CarPose::of(&game.car, game.half_length, game.half_width);
        let streamer = game.streamer.as_ref().ok_or("no streamer")?;
        if let Some(s) = game.spectators.as_mut() {
            s.restart(&pose, &game.config, &streamer.terrain.bake, &mut game.world);
        }
        Ok(())
    }

    pub fn settle_game(&mut self, gpu: &Gpu, game: &Game) {
        for _ in 0..10_000 {
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            self.draw_game(game, 0.0, &mut enc);
            gpu.queue.submit([enc.finish()]);
            if self.renderer.pending() == 0 && self.live.backlog() == 0 {
                break;
            }
        }
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.draw_game(game, 0.0, &mut enc);
        gpu.queue.submit([enc.finish()]);
    }

    pub fn draw_moving(&mut self, gpu: &Gpu, game: &Game) {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.draw_game(game, 1.0 / 60.0, &mut enc);
        gpu.queue.submit([enc.finish()]);
    }

    pub async fn breakdown(&self, t_s: f64) -> Value {
        let counts = self.renderer.read_counts().await;
        draws_by_owner(&self.renderer.batches.list, &counts, t_s)
    }
}

fn draws_by_owner(batches: &[render::batches::Batch], visible: &[u32], t_s: f64) -> Value {
    let mut by_owner = BTreeMap::<String, u64>::new();
    for (batch, _) in batches.iter().zip(visible).filter(|(_, n)| **n > 0) {
        let name = match batch.kind {
            render::batches::Kind::Terrain(l) => format!("Terrain.{l}"),
            render::batches::Kind::Mesh => format!("{:?}", batch.pipe),
        };
        *by_owner.entry(name).or_default() += 1;
    }
    json!({ "draws": by_owner.values().sum::<u64>(), "t_s": t_s, "by_owner": by_owner })
}

#[derive(Default)]
pub struct Options {
    pub fixed: bool,
    pub ticks: usize,
    pub minutes: f64,
    pub fps_cap: i64,
}

pub fn device_info(gpu: &Gpu, web: bool) -> Value {
    json!({ "os": if web { "web" } else { std::env::consts::OS }, "model": gpu.adapter_name, "web": web, "gl": gpu.gl })
}

const PHOTOGRAPHED_BEYOND_M: f32 = 7.5;
const LENS_INSIDE_EDGE_M: f32 = 0.3;
const LENS_BEYOND_M: f32 = 1.5;
const LENS_UP_M: f32 = 2.2;
const PARKED_BEHIND_M: f32 = 30.0;

pub fn number_list<T: std::str::FromStr>(option: &str, list: &str) -> Result<Vec<T>, String> {
    list.split(',').map(|n| n.trim().parse().map_err(|_| format!("{option}: \"{n}\" is not a valid number"))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use render::Pipe;

    #[test]
    fn a_mistyped_number_in_a_list_is_an_error_and_does_not_shift_the_rest() {
        assert_eq!(number_list::<f32>("--eye", "10, 20,-30.5"), Ok(vec![10.0, 20.0, -30.5]));
        let err = number_list::<f32>("--eye", "10,2o,30,40,5").unwrap_err();
        assert!(err.contains("--eye") && err.contains("2o"), "{err}");
        assert!(number_list::<usize>("--game-shot", "").is_err());
    }

    #[test]
    fn the_breakdown_counts_draw_calls_not_the_instances_in_them() {
        use render::batches::{Batch, Kind};
        let batch = |kind, pipe| Batch { kind, pipe, first_index: 0, index_count: 3, base_vertex: 0 };
        let batches = [batch(Kind::Mesh, Pipe::Tree), batch(Kind::Mesh, Pipe::Tree), batch(Kind::Mesh, Pipe::Cover), batch(Kind::Terrain(2), Pipe::Terrain)];
        let got = draws_by_owner(&batches, &[4000, 250, 0, 9], 1.5);
        assert_eq!(got, json!({ "draws": 3, "t_s": 1.5, "by_owner": { "Tree": 2, "Terrain.2": 1 } }));
    }

    #[test]
    fn identity_camera_looks_down_minus_z() {
        let f = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 60.0, 0.1, 100.0];
        let (cam, eye) = camera_at(&f, 1.0, 3);
        assert_eq!(eye, [0.0; 3]);
        let front = cam.planes.iter().map(|p| p[2] * -10.0 + p[3]).fold(f32::MAX, f32::min);
        assert!(front >= 0.0);
    }

}

#[cfg(test)]
mod upright_tests {
    use super::*;

    fn half_tans(aspect: f32) -> [f32; 2] {
        let f = looking(Vec3::ZERO, Vec3::NEG_Z, 65.0, [0.1, 4000.0]);
        let m = camera_at(&f, aspect, 0).0.view_proj;
        [1.0 / m[0][0], 1.0 / m[1][1]]
    }

    #[test]
    fn an_upright_screen_sees_more_of_the_road_than_its_shape_alone_would_give() {
        let level = (65.0f32.to_radians() / 2.0).tan();
        for aspect in [1.0, 16.0 / 9.0] {
            assert!((half_tans(aspect)[1] - level).abs() < 1e-4);
        }
        let [across, down] = half_tans(0.45);
        assert!(across > level * 0.45 * 1.3 && down > level && down < level / 0.45, "{across} {down}");
    }
}
