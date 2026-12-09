//! The level's gameplay systems (weather, wrecks, road recovery, stunts, rally runs) as `Game` steps in Godot's node order.

pub mod loot;
pub mod rallies;
pub mod roads;
pub mod run;
pub mod stunts;
pub mod weather;

use crate::Game;
use config::{Catalogue, Value as Cv};
use gdcompat::streams::make_stream;
use gdcompat::{Basis, Transform3D, Vec3};
use physics::car::Wind;
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

/// What the systems remember between ticks; the visible results live in `Game::trace_state` and `Game::profile`.
pub struct WorldSystems {
    pub weather_seed: i64,
    pub forced_weather: String,
    pub drive_time: f64,
    slot: i64,
    slot_id: String,
    pub shown: String,
    /// The condition the headlights suit; it trails `shown` through a fade.
    lights: String,
    look: (weather::Look, weather::Look),
    /// How far the look has faded from the first of `look` to the second, 0..1.
    fade: f32,
    pub wrecked: bool,
    pub wrecked_s: f64,
    stuck_s: f64,
    pub off_road_s: f64,
    gave_up_seen: u32,
    impact_seen: f64,
    weather_rows: Vec<Cv>,
    pub(crate) graph: Option<Vec<Vec<usize>>>,
    pub yard: crate::yard::Yard,
    pub stunts: stunts::Stunts,
    /// Spectators the car knocked down since the stunts last counted them.
    pub(crate) knocked: usize,
    /// Metres driven and the top speed since the stats were last written.
    pub(crate) pending_m: f64,
    pub(crate) pending_top: f64,
    hit_last: bool,
    /// The rally run under way (or just ended, its result on screen); `None` at the menus.
    pub run: Option<run::Run>,
    pub run_screen: run::game::Screen,
    /// The draft card waiting on its confirmation.
    pub run_confirm: Option<String>,
    /// The opponent picked, whom the car pick and the run are against.
    pub run_opponent: String,
    /// The car a won run just handed over, for the gift screen, and the one it showed last.
    pub run_gift: Option<String>,
    pub(crate) run_gift_last: String,
    /// The car whose parts are open (or last were), the screen Back leaves them for, the part last pressed and the one being bought.
    pub parts_car: String,
    pub(crate) parts_from: run::game::Screen,
    pub(crate) part_cursor: String,
    pub(crate) part_confirm: Option<String>,
    /// Bumped whenever the run's screen changes; the shell shows the new page.
    pub run_rev: u64,
    /// When set, every run and menu backdrop is drawn from this seed, so tests and replays repeat.
    pub run_seed: Option<u64>,
    /// Differs every launch (the host sets it from the clock), so menu backdrops and runs don't repeat between sessions.
    pub launch_seed: u64,
    pub run_booted: bool,
    /// The host can close itself (desktop): the main screen offers Quit game.
    pub can_quit: bool,
    /// Quit game was pressed; the host saves and closes.
    pub quit: bool,
    /// The stunt money earned before the stage began.
    pub(crate) stunt_base: i64,
    /// The start line the menu backdrop is parked at.
    pub run_scenic: Option<[f32; 2]>,
    /// Free roam is on: the car to give back when it ends (`run::game::roam`).
    pub roam: Option<String>,
    /// The stage's tape across each untaken junction road (no hitbox); the renderer draws them.
    pub run_tapes: Vec<run::stage::Tape>,
    /// The stage being driven, recorded for the replay before the results (`stage_replay`).
    pub tape: crate::stage_replay::Tape,
    /// The replay on screen.
    pub playback: Option<crate::stage_replay::Playback>,
    /// The main menu's camera flying along the roads (`flyover`).
    pub flyover: Option<crate::flyover::Flyover>,
    /// The multiplayer lobby this player is in (`run::lobby`); `None` plays alone.
    pub lobby: Option<run::lobby::Lobby>,
    /// Lobby messages and events waiting for the host app to send or act on.
    pub net_out: Vec<run::lobby::Out>,
    /// What the multiplayer menu asked the network to do.
    pub net_cmd: Option<NetCmd>,
    /// A lobby problem to show the player (bad code, host left, can't connect).
    pub lobby_error: Option<String>,
    /// The other player the camera follows after this player's stage ended.
    pub spectate: Option<String>,
    /// The other players' cars, by peer id.
    pub remote: std::collections::BTreeMap<String, run::remote::Track>,
    /// This host can join lobbies (web and desktop, not phones).
    pub can_multiplayer: bool,
    /// The room code typed so far on the join page.
    pub join_code: String,
    /// Which slot of the room code the join page is editing.
    pub join_cursor: usize,
    /// What the Multiplayer pages show while a lobby is being created or joined.
    pub lobby_pending: Option<String>,
    /// The app's clock in seconds, the one other players' poses are stamped with as they arrive.
    pub net_now: f64,
    /// The rally the host proposed: opponent and seed.
    pub lobby_offer: Option<(String, u64)>,
    /// The stage this player pressed Start on, while the rest of the lobby hasn't.
    pub lobby_ready: Option<usize>,
}

/// A request from the menus to the network side.
#[derive(Clone, Debug, PartialEq)]
pub enum NetCmd {
    Create,
    Join(String),
    Leave,
}

impl WorldSystems {
    pub fn new() -> WorldSystems {
        WorldSystems {
            weather_seed: 1,
            forced_weather: String::new(),
            drive_time: 0.0,
            slot: -1,
            slot_id: String::new(),
            shown: String::new(),
            lights: String::new(),
            look: Default::default(),
            fade: 1.0,
            wrecked: false,
            wrecked_s: 0.0,
            stuck_s: 0.0,
            off_road_s: 0.0,
            gave_up_seen: 0,
            impact_seen: 0.0,
            weather_rows: Vec::new(),
            graph: None,
            yard: Default::default(),
            stunts: Default::default(),
            knocked: 0,
            pending_m: 0.0,
            pending_top: 0.0,
            hit_last: false,
            run: None,
            run_screen: Default::default(),
            run_confirm: None,
            run_opponent: String::new(),
            run_gift: None,
            run_gift_last: String::new(),
            parts_car: String::new(),
            parts_from: Default::default(),
            part_cursor: String::new(),
            part_confirm: None,
            run_rev: 0,
            run_seed: None,
            launch_seed: 0,
            can_quit: false,
            quit: false,
            run_booted: false,
            stunt_base: 0,
            run_scenic: None,
            roam: None,
            run_tapes: Vec::new(),
            tape: Default::default(),
            playback: None,
            flyover: None,
            lobby: None,
            net_out: Vec::new(),
            net_cmd: None,
            lobby_error: None,
            spectate: None,
            remote: Default::default(),
            can_multiplayer: false,
            join_code: String::new(),
            join_cursor: 0,
            lobby_pending: None,
            net_now: 0.0,
            lobby_offer: None,
            lobby_ready: None,
        }
    }
}

impl Default for WorldSystems {
    fn default() -> Self {
        Self::new()
    }
}

fn v3(a: [f32; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

fn basis_of(m: [[f32; 3]; 3]) -> Basis {
    Basis::from_columns(v3(m[0]), v3(m[1]), v3(m[2]))
}

impl Game {
    fn cfg_str(&self, name: &str) -> String {
        self.config.get(name).and_then(Cv::as_str).unwrap_or("").to_string()
    }

    fn car_pos(&self) -> Vec3 {
        self.car.vehicle.transform.origin
    }

    pub fn ground_height(&self, x: f64, z: f64) -> f64 {
        self.streamer.as_ref().map_or(0.0, |s| s.terrain.bake.height(x, z))
    }

    /// Reads the weather table and starts the configured weather; called once by `load`.
    pub(crate) fn start_world_systems(&mut self, seed: i64) {
        let s = &mut self.systems;
        s.weather_rows = Catalogue::authored().weather;
        s.weather_seed = make_stream(seed, "weather", 0).randi() as i64 | 1;
        if let Some(m) = self.config.get("level_start_money").and_then(Cv::as_i64) {
            self.profile.money = m;
        }
        let want = self.wanted_weather();
        self.show_weather(&want);
    }

    fn snow_here(&self) -> f64 {
        let p = self.car_pos();
        self.streamer.as_ref().map_or(0.0, |s| s.terrain.snow_at(p.x as f64, p.z as f64))
    }

    fn wanted_weather(&mut self) -> String {
        let hold = self.config.f64("level_weather_hold_s").max(1.0);
        let slot = (self.systems.drive_time / hold).floor() as i64;
        if slot != self.systems.slot {
            let pool = self.cfg_str("level_weather_pool");
            let first = self.cfg_str("level_weather");
            let rows = &self.systems.weather_rows;
            let known = |id: &str| Catalogue::by_id(rows, id).is_some();
            let id = weather::draw(&pool, &known, self.systems.weather_seed, slot, &first);
            self.systems.slot = slot;
            self.systems.slot_id = id;
        }
        if self.systems.forced_weather.is_empty() { self.systems.slot_id.clone() } else { self.systems.forced_weather.clone() }
    }

    /// Whether the whole map is snowy (the snow weather is on).
    pub fn world_snow(&self) -> bool {
        self.streamer.as_ref().is_some_and(|s| s.terrain.snow())
    }

    /// Makes the whole map snowy or not: the ground built so far is built again (synchronously: call it behind a screen,
    /// as a stage's roadmap is), and the renderer and minimap notice `world_snow` changed and swap the trees and repaint.
    pub fn set_world_snow(&mut self, on: bool) {
        let Some(s) = self.streamer.as_mut().filter(|s| s.terrain.snow() != on) else { return };
        s.terrain.set_snow(on);
        s.rebuild_meshes();
    }

    /// The Dev page's "Add money": the persistence layer saves the new balance like any other change.
    pub fn dev_add_money(&mut self, amount: i64) {
        self.profile.money += amount;
    }

    pub fn dev_level_up(&mut self) {
        let p = self.run_level();
        self.add_xp(p.need - p.into);
    }

    /// Turning Dev mode on puts every catalogue car in the player's collection; they stay when it goes off.
    pub fn dev_own_all_cars(&mut self) {
        for id in self.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str)) {
            if !self.profile.cars.contains(&json!(id)) {
                self.profile.cars.push(json!(id));
            }
        }
    }

    /// The weather ids the level draws from, for the Dev page's weather button.
    pub fn dev_weather_ids(&self) -> Vec<String> {
        let known = |id: &str| Catalogue::by_id(&self.systems.weather_rows, id).is_some();
        weather::parse_pool(&self.cfg_str("level_weather_pool"), &known).into_iter().map(|e| e.0).collect()
    }

    /// The Dev page's weather button: "" goes back to the level's own draw.
    pub fn dev_force_weather(&mut self, id: &str) {
        self.systems.forced_weather = id.to_string();
    }

    /// What condition `id` looks like once it has fully arrived.
    fn look_of(&self, id: &str) -> weather::Look {
        let row = Catalogue::by_id(&self.systems.weather_rows, id);
        let named = |block: Option<&Cv>, key: &str| block.and_then(|b| b.get(key)).and_then(Cv::as_str).and_then(|f| self.config.get(f));
        let num = |v: Option<&Cv>, or: f64| v.and_then(Cv::as_f64).unwrap_or(or) as f32;
        let look = row.and_then(|r| r.get("look"));
        // The level's own fog colour (`level_view.tscn`), used when the condition names none.
        let mut fog = [0.58, 0.62, 0.64];
        if let Some(c) = named(look, "background_color").and_then(Cv::as_list) {
            fog = std::array::from_fn(|i| c.get(i).and_then(Cv::as_f64).unwrap_or(0.0) as f32);
        }
        weather::Look {
            fog,
            // Thicker weather pulls the far end of the fog in.
            fog_end: self.config.f64("level_fog_end_m") as f32 / num(named(look, "fog_density_mult"), 1.0).max(0.0001),
            sky_affect: num(named(look, "fog_sky_affect"), 0.0),
            light: num(named(look, "sun_energy_mult"), 1.0),
            sway: num(named(row, "foliage_wind"), self.config.f64("foliage_wind_strength")),
            night_sky: row.is_some_and(|r| r.get("sky_panorama").is_some()),
        }
    }

    /// The sky and light to draw this tick.
    pub fn weather_look(&self) -> weather::Look {
        let (from, to) = &self.systems.look;
        weather::blend(from, to, self.systems.fade)
    }

    /// `LevelView.apply_weather`: the condition goes to the config, the tyres and the crosswind, and its look arrives at once.
    pub fn show_weather(&mut self, id: &str) {
        self.set_world_snow(id == weather::SNOW);
        let look = self.look_of(id);
        self.systems.look = (look, look);
        self.systems.fade = 1.0;
        self.systems.lights = id.to_string();
        let _ = self.config.set("weather", Cv::Str(id.to_string()));
        self.car.weather = id.to_string();
        self.car.drivetrain.cfg.weather = id.to_string();
        let seed = self.config.i64("track_seed");
        let field = |b: &Cv, k: &str| b.get(k).and_then(Cv::as_str).map_or(0.0, |f| self.config.get(f).and_then(Cv::as_f64).unwrap_or(0.0));
        self.car.wind = Catalogue::by_id(&self.systems.weather_rows, id)
            .and_then(|r| r.get("wind"))
            .map(|b| Wind { strength: field(b, "strength"), gust: field(b, "gust"), dir_deg: field(b, "dir_deg"), seed });
        self.systems.shown = id.to_string();
        self.trace_state.weather = id.to_string();
        self.trace_state.weather_setting = id.to_string();
    }

    /// `HeadlightCone.amount`: how strongly the shown weather switches the headlights on.
    pub fn headlight_amount(&self) -> f32 {
        crate::car_visual::headlight_amount(&self.config, &self.systems.weather_rows, &self.systems.lights)
    }

    /// `level_weather.gd`: the drive clock runs and a new hold slot swaps the weather.
    pub fn tick_weather(&mut self) {
        self.systems.drive_time += DT;
        let want = self.wanted_weather();
        if want != self.systems.shown {
            // In free roam a new weather fades in over `level_weather_fade_s`; a run stage starts in its own at once.
            let fading = self.systems.roam.is_some();
            let (from, lights) = (self.weather_look(), self.systems.lights.clone());
            self.show_weather(&want);
            if fading {
                self.systems.look.0 = from;
                self.systems.lights = lights;
                self.systems.fade = 0.0;
            }
        }
        if self.systems.fade < 1.0 {
            self.systems.fade = (self.systems.fade + (DT / self.config.f64("level_weather_fade_s").max(0.01)) as f32).min(1.0);
            if self.systems.fade >= weather::LIGHTS_AT {
                self.systems.lights.clone_from(&self.systems.shown);
            }
        }
    }

    /// How far the shown weather has faded in, 0..1.
    pub fn weather_fade(&self) -> f32 {
        self.systems.fade
    }

    /// `LevelView.set_snow`: bog drag and snow depth follow how snowy the ground under the car is (grip comes from the weather alone).
    pub fn set_snow(&mut self, snow: f64) {
        let depth = if snow >= 0.5 { self.config.f64("snow_visual_depth_m") } else { 0.0 };
        let drag = self.config.f64("level_snow_drag") * snow;
        self.car.tuning.deep_snow_drag = drag;
        for (name, v) in [("deep_snow_drag", drag), ("deep_snow_depth_m", depth)] {
            let _ = self.config.set_num(name, v);
        }
        self.car.drivetrain.cfg.deep_snow_depth_m = depth;
    }

    /// `level_view.gd` `_physics_process`: snow under the car bogs it down.
    pub(crate) fn tick_level_view(&mut self) {
        let snow = self.snow_here();
        self.set_snow(snow);
    }

    /// What `car.tick` leaves for the level: felled trees start falling, an engine giving up wrecks the car.
    pub(crate) fn after_car(&mut self) {
        if self.systems.roam.is_some() {
            self.roam_tick();
        }
        let v = self.car.approach_velocity;
        let flat = Vec3::new(v.x, 0.0, v.z);
        let dir = if flat.length_squared() > 0.0001 { flat.normalized() } else { Vec3::ZERO };
        let duration = self.config.f64("tree_fell_duration_s");
        let felled = std::mem::take(&mut self.car.felled_trees);
        if !felled.is_empty() {
            self.systems.stunts.spoil_near();
        }
        for id in felled {
            let Some(s) = self.streamer.as_ref() else { break };
            let f = &s.terrain.bake.raw.tree_xf[id as usize * 12..id as usize * 12 + 12];
            let standing = Transform3D::new(Basis { rows: [[f[0], f[1], f[2]], [f[4], f[5], f[6]], [f[8], f[9], f[10]]] }, Vec3::new(f[3], f[7], f[11]));
            self.felled.knock_down(id, standing, dir, duration);
        }
        let total = self.car.damage.impact_loss_total;
        let loss = total - self.systems.impact_seen;
        self.systems.impact_seen = total;
        if loss > 0.0 {
            self.systems.stunts.hit();
            if !self.systems.hit_last {
                self.stat(|s| s.add("crashes", 1.0));
            }
        }
        self.systems.hit_last = loss > 0.0;
        if self.car.damage.gave_up_count != self.systems.gave_up_seen {
            self.systems.gave_up_seen = self.car.damage.gave_up_count;
            self.systems.wrecked = true;
            self.systems.wrecked_s = 0.0;
            self.stat(|s| s.add("wrecks", 1.0));
            self.car.drivetrain.engine.killed = true;
        }
        if self.systems.wrecked {
            self.systems.wrecked_s += DT;
        }
        self.tick_stunts();
    }

    fn tick_stunts(&mut self) {
        self.systems.stunts.fade(DT);
        // The car was just placed somewhere, so nothing under way counts.
        if self.car.suppress_impact_frames > 0 {
            self.systems.stunts.reset();
        }
        if self.level.is_some() && !self.systems.wrecked {
            let speed = self.car.vehicle.linear_velocity.length() as f64;
            self.note_driving(speed, DT);
        }
        // Free roam pays nothing, stunts included.
        if self.systems.wrecked || self.level.is_none() || self.systems.roam.is_some() {
            self.systems.knocked = 0;
            return;
        }
        let (v, p) = (&self.car.vehicle, self.car_pos());
        let local = |k: usize| v.transform.basis.column(k).dot(v.linear_velocity) as f64;
        let (side, back) = (local(0), local(2));
        let slip = if side.hypot(back) <= 2.0 { 0.0 } else { (-side).atan2(-back) };
        let reach = self.config.f64("stunt_near_miss_radius_m");
        let half = self.half_width as f64;
        // ponytail: the car counts as a circle, so a tree off a corner reads a little far; use the hull if that shows.
        let near = self.trees.as_ref().map_or_else(Default::default, |t| t.standing_near(p.x, p.z, (reach + half) as f32).into_iter().map(|(id, d)| (id, (d as f64 - half).max(0.0))).collect());
        let reading = stunts::Reading { slip, speed: v.linear_velocity.length() as f64, wheels_down: v.wheels_in_contact(), near, knocked: std::mem::take(&mut self.systems.knocked) };
        let paid = self.systems.stunts.step(DT, &reading, &self.config);
        if !paid.is_empty() {
            let ended = std::mem::take(&mut self.systems.stunts.ended);
            self.stat(|s| s.stunts(&paid, &ended));
        }
        for paid in paid {
            self.profile.money += paid.money;
            self.systems.stunts.earned += paid.money;
            self.systems.stunts.say(format!("{} +{}", paid.label, ui::number::money(paid.money)), self.config.f64("stunt_message_s"));
            self.audio.play_beep(self.config.f64("stunt_sfx_freq_hz"), self.config.f64("stunt_sfx_duration_s"), 0.0);
        }
    }

    /// True once the wreck page would be up (the delay after the engine gave up): the car then gets no driver input.
    pub fn driverless(&self) -> bool {
        self.systems.wrecked && self.systems.wrecked_s >= self.config.f64("wreck_page_delay_s")
    }

    /// A car put in the old one's place starts its give-up and impact counts at zero.
    pub(crate) fn new_car_unwrecked(&mut self) {
        self.systems.gave_up_seen = 0;
        self.systems.impact_seen = 0.0;
        self.end_wreck();
    }

    fn end_wreck(&mut self) {
        self.systems.wrecked = false;
        self.car.drivetrain.engine.killed = false;
    }

    fn car_facing(&self) -> Vec3 {
        let z = self.car.vehicle.transform.basis.column(2);
        Vec3::new(-z.x, -z.y, -z.z)
    }

    /// On `p`, facing along `dir` (x, z), the ground around built first.
    pub fn place_car_facing(&mut self, p: [f64; 2], dir: [f32; 2]) {
        if let Some(s) = self.streamer.as_mut() {
            s.settle(p, [0.0, 0.0], self.tick_no * crate::load::TICK_US);
        }
        self.stream_world_at(p, [0.0, 0.0]);
        let len = dir[0].hypot(dir[1]).max(1e-6);
        let m = level::looking_at([dir[0] / len, 0.0, dir[1] / len], [0.0, 1.0, 0.0]);
        let y = self.ground_height(p[0], p[1]) + 1.0;
        self.car.reset_to(&mut self.world, Transform3D::new(basis_of(m), Vec3::new(p[0] as f32, y as f32, p[1] as f32)));
        if let Some(c) = self.chase.as_mut() {
            c.set_travel_dir(Vec3::new(dir[0] / len, 0.0, dir[1] / len));
        }
    }

    /// `LevelView.place_car_on`: the ground around `p` is built before the car lands there.
    pub fn place_car_on(&mut self, p: [f64; 2]) {
        if let Some(s) = self.streamer.as_mut() {
            s.settle(p, [0.0, 0.0], self.tick_no * crate::load::TICK_US);
        }
        self.stream_world_at(p, [0.0, 0.0]);
        let f = self.car_facing();
        let m = level::looking_at([f.x, f.y, f.z], [0.0, 1.0, 0.0]);
        let y = self.ground_height(p[0], p[1]) + 1.0;
        self.car.reset_to(&mut self.world, Transform3D::new(basis_of(m), Vec3::new(p[0] as f32, y as f32, p[1] as f32)));
    }

    /// `LevelView.respawn`: a wreck goes back to the spawn, mended and cold.
    pub fn respawn(&mut self) {
        if self.systems.wrecked {
            self.respawn_at_spawn();
            self.end_wreck();
        }
        self.car.damage.repair();
        self.car.damage.engine_temp = 0.0;
    }

    pub fn respawn_at_spawn(&mut self) {
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else { return };
        let pose = terrain.bake.spawn_pose(&|x, z| terrain.bake.height(x, z));
        let at = [pose.origin[0] as f64, pose.origin[2] as f64];
        if let Some(s) = self.streamer.as_mut() {
            s.settle(at, [0.0, 0.0], self.tick_no * crate::load::TICK_US);
        }
        self.stream_world_at(at, [0.0, 0.0]);
        self.car.reset_to(&mut self.world, Transform3D::new(basis_of(pose.basis), v3(pose.origin)));
    }

    fn is_off_road(&self, x: f64, z: f64) -> bool {
        let Some(s) = self.streamer.as_ref() else { return false };
        let margin = self.config.f64("off_road_margin_m");
        let near = s.terrain.bake.road_nearest(x, z);
        near[0] as f64 > near[2] as f64 + margin
            && s.terrain.bake.patch_distance(x, z) > margin
    }

    /// `RoadRecovery.reset_now`: onto the nearest road point, facing along it the way the car pointed; the nitrous charge is kept.
    pub fn reset_to_road(&mut self) {
        self.systems.stuck_s = 0.0;
        self.systems.off_road_s = 0.0;
        if self.car.damage.thermal && self.car.damage.hp <= 0.0 {
            return;
        }
        if self.run_reset_to_checkpoint() {
            return;
        }
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else { return };
        let (p, f) = (self.car_pos(), self.car_facing());
        let pose = terrain.bake.road_pose([p.x, p.z], [f.x, f.y, f.z], &|x, z| terrain.bake.height(x, z));
        let charge = self.car.drivetrain.engine.nitrous_charge;
        self.car.reset_to(&mut self.world, Transform3D::new(basis_of(pose.basis), v3(pose.origin)));
        self.car.drivetrain.engine.nitrous_charge = charge;
    }

    /// `road_recovery.gd`: a stuck, off-road or fallen car goes back on the road; `throttling` is the driver's pedal.
    pub(crate) fn tick_road_recovery(&mut self, throttling: bool) {
        if self.car.damage.thermal && self.car.damage.hp <= 0.0 {
            self.systems.stuck_s = 0.0;
            return;
        }
        let (p, up) = (self.car_pos(), self.car.vehicle.transform.basis.column(1).y as f64);
        let ground = self.ground_height(p.x as f64, p.z as f64);
        let c = &self.config;
        let enabled = c.bool("recovery_enabled");
        let stuck_now = enabled && {
            let slow = (self.car.vehicle.linear_velocity.length() as f64) < c.f64("recovery_speed_mps");
            slow && ((p.y as f64) < ground - c.f64("recovery_depth_m") || up < c.f64("recovery_upright_dot") || throttling)
        };
        let stuck = if stuck_now {
            self.systems.stuck_s += DT;
            self.systems.stuck_s >= c.f64("recovery_timeout_s")
        } else {
            self.systems.stuck_s = 0.0;
            false
        };
        let off = c.bool("off_track_reset_enabled") && self.is_off_road(p.x as f64, p.z as f64);
        let off_done = if off {
            self.systems.off_road_s += DT;
            self.systems.off_road_s >= c.f64("off_road_reset_timeout_s")
        } else {
            self.systems.off_road_s = 0.0;
            false
        };
        let fell = enabled && (p.y as f64) < ground - c.f64("recovery_void_depth_m");
        if stuck || off_done || fell {
            self.reset_to_road();
        }
    }
}
