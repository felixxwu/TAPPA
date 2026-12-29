//! The level's gameplay systems (weather, wrecks, road recovery, stunts, rally runs) as `Game` steps in tick order.

pub(crate) mod activity;
mod connection;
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

#[derive(Default)]
pub struct Attempt {
    pub wreck_s: Option<f64>,
    pub(crate) wreck_facing_rad: f64,
    pub stuck_s: f64,
    pub off_road_s: f64,
    pub(crate) stunt_base: i64,
    pub tape: crate::stage_replay::Tape,
    pub(crate) watching_since: Option<i64>,
}

impl Attempt {
    pub(crate) fn after_earning(stunt_base: i64) -> Attempt {
        Attempt { stunt_base, ..Default::default() }
    }
}

pub struct WorldSystems {
    pub weather_seed: i64,
    pub forced_weather: String,
    pub drive_time: f64,
    slot: i64,
    slot_id: String,
    pub shown: String,
    lights: String,
    look: (weather::Look, weather::Look),
    fade: f32,
    pub attempt: Attempt,
    gave_up_seen: u32,
    impact_seen: f64,
    weather_rows: Vec<Cv>,
    pub(crate) road_map: std::sync::OnceLock<std::sync::Arc<roads::RoadMap>>,
    pub(crate) perf_route: std::sync::OnceLock<run::perf::Benchmark>,
    pub(crate) pi_cache: std::sync::Mutex<std::collections::HashMap<String, f64>>,
    pub(crate) perf_job: std::sync::Mutex<Option<std::thread::JoinHandle<Option<run::garage::PerfLine>>>>,
    pub stunts: stunts::Stunts,
    pub(crate) knocked: usize,
    pub(crate) pending_m: f64,
    pub(crate) pending_top: f64,
    hit_last: bool,
    activity: activity::Activity,
    pub run_screen: run::game::Screen,
    pub popup: Option<run::game::Popup>,
    pub run_opponent: String,
    pub run_gift: Option<String>,
    pub(crate) run_gift_last: String,
    pub parts_car: String,
    pub(crate) parts_from: run::game::Screen,
    pub(crate) part_cursor: String,
    pub(crate) engine_cursor: String,
    pub(crate) part_group: Option<String>,
    pub run_rev: u64,
    pub(crate) run_deal: u64,
    pub run_seed: Option<u64>,
    pub intros: bool,
    pub launch_seed: u64,
    pub run_booted: bool,
    pub can_quit: bool,
    pub speed_log: Option<std::path::PathBuf>,
    pub quit: bool,
    pub run_scenic: Option<[f32; 2]>,
    pub run_tapes: Vec<run::stage::Tape>,
    connection: connection::Connection,
    pub net_out: Vec<run::lobby::Out>,
    pub net_cmd: Option<NetCmd>,
    pub can_multiplayer: bool,
    pub join_code: String,
    pub join_cursor: usize,
    pub net_now: f64,
    pub can_split: bool,
    pub local_seat: bool,
    pub local_slots: Vec<String>,
    pub keyboard_share: run::game::mp_menu::KeyboardShare,
    pub local_join: bool,
    pub local_remove: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NetCmd {
    Create,
    Join(String),
    Leave,
}

impl WorldSystems {
    pub fn wrecked(&self) -> bool {
        self.attempt.wreck_s.is_some()
    }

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
            attempt: Default::default(),
            gave_up_seen: 0,
            impact_seen: 0.0,
            weather_rows: Vec::new(),
            road_map: Default::default(),
            perf_route: std::sync::OnceLock::new(),
            pi_cache: Default::default(),
            perf_job: Default::default(),
            stunts: Default::default(),
            knocked: 0,
            pending_m: 0.0,
            pending_top: 0.0,
            hit_last: false,
            activity: Default::default(),
            run_screen: Default::default(),
            popup: None,
            run_opponent: String::new(),
            run_gift: None,
            run_gift_last: String::new(),
            parts_car: String::new(),
            parts_from: Default::default(),
            part_cursor: String::new(),
            engine_cursor: String::new(),
            part_group: None,
            run_rev: 0,
            run_deal: 0,
            run_seed: None,
            intros: false,
            launch_seed: 0,
            can_quit: false,
            speed_log: std::env::var_os("TAPPA_SPEED_LOG").map(Into::into),
            quit: false,
            run_booted: false,
            run_scenic: None,
            run_tapes: Vec::new(),
            connection: Default::default(),
            net_out: Vec::new(),
            net_cmd: None,
            can_multiplayer: false,
            join_code: String::new(),
            join_cursor: 0,
            net_now: 0.0,
            can_split: false,
            local_seat: false,
            local_slots: Vec::new(),
            keyboard_share: Default::default(),
            local_join: false,
            local_remove: false,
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

    pub fn weather_is_wet(&self) -> bool {
        let shown = self.catalogue.weather.iter().find(|w| w.get("id").and_then(config::Value::as_str) == Some(self.systems.shown.as_str()));
        shown.and_then(|w| w.get("particles")).and_then(config::Value::as_str) == Some("rain")
    }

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

    pub fn world_snow(&self) -> bool {
        self.streamer.as_ref().is_some_and(|s| s.terrain.snow())
    }

    pub fn set_world_snow(&mut self, on: bool) {
        let Some(s) = self.streamer.as_mut().filter(|s| s.terrain.snow() != on) else { return };
        s.terrain.set_snow(on);
        s.rebuild_meshes();
        self.tick_snow();
    }

    pub fn dev_add_money(&mut self, amount: i64) {
        self.profile.money += amount;
    }

    pub fn dev_own_all_cars(&mut self) {
        for id in self.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str)) {
            if !self.profile.owns(id) {
                self.profile.cars.push(json!(id));
            }
        }
    }

    pub fn dev_weather_ids(&self) -> Vec<String> {
        self.catalogue.weather.iter().filter_map(|w| w.get("id").and_then(Cv::as_str)).map(String::from).collect()
    }

    pub fn dev_force_weather(&mut self, id: &str) {
        if id.is_empty() || self.dev_weather_ids().iter().any(|known| known == id) {
            self.systems.forced_weather = id.to_string();
        }
    }

    fn look_of(&self, id: &str) -> weather::Look {
        let row = Catalogue::by_id(&self.systems.weather_rows, id);
        let named = |block: Option<&Cv>, key: &str| block.and_then(|b| b.get(key)).and_then(Cv::as_str).and_then(|f| self.config.get(f));
        let num = |v: Option<&Cv>, or: f64| v.and_then(Cv::as_f64).unwrap_or(or) as f32;
        let look = row.and_then(|r| r.get("look"));
        let mut fog = [0.58, 0.62, 0.64];
        if let Some(c) = named(look, "background_color").and_then(Cv::as_list) {
            fog = std::array::from_fn(|i| c.get(i).and_then(Cv::as_f64).unwrap_or(0.0) as f32);
        }
        weather::Look {
            fog,
            fog_end: self.config.f64("level_fog_end_m") as f32 / num(named(look, "fog_density_mult"), 1.0).max(0.0001),
            sky_affect: num(named(look, "fog_sky_affect"), 0.0),
            light: num(named(look, "sun_energy_mult"), 1.0),
            sway: num(named(row, "foliage_wind"), self.config.f64("foliage_wind_strength")),
            night_sky: if row.is_some_and(|r| r.get("sky_panorama").is_some()) { 1.0 } else { 0.0 },
        }
    }

    pub fn weather_look(&self) -> weather::Look {
        let (from, to) = &self.systems.look;
        weather::blend(from, to, self.systems.fade)
    }

    pub fn show_weather(&mut self, id: &str) {
        self.set_world_snow(id == weather::SNOW);
        let look = self.look_of(id);
        self.systems.look = (look, look);
        self.systems.fade = 1.0;
        self.systems.lights = id.to_string();
        self.put_car_in_weather(id);
        self.systems.shown = id.to_string();
        if let Some(s) = self.spectators.as_mut() {
            s.set_weather(id);
        }
    }

    pub(crate) fn put_car_in_weather(&mut self, id: &str) {
        let _ = self.config.set("weather", Cv::Str(id.to_string()));
        self.car.weather = id.to_string();
        self.car.drivetrain.cfg.weather = id.to_string();
        let seed = self.config.i64("track_seed");
        let field = |b: &Cv, k: &str| b.get(k).and_then(Cv::as_str).map_or(0.0, |f| self.config.get(f).and_then(Cv::as_f64).unwrap_or(0.0));
        self.car.wind = Catalogue::by_id(&self.systems.weather_rows, id)
            .and_then(|r| r.get("wind"))
            .map(|b| Wind { strength: field(b, "strength"), gust: field(b, "gust"), dir_deg: field(b, "dir_deg"), seed });
    }

    pub fn headlight_amount(&self) -> f32 {
        crate::car_visual::headlight_amount(&self.config, &self.systems.weather_rows, &self.systems.lights)
    }

    pub fn tick_weather(&mut self) {
        self.systems.drive_time += DT;
        let want = self.wanted_weather();
        if want != self.systems.shown {
            let fading = self.systems.roaming();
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

    pub fn weather_fade(&self) -> f32 {
        self.systems.fade
    }

    pub fn set_snow(&mut self, snow: f64) {
        let depth = if snow >= 0.5 { self.config.f64("snow_visual_depth_m") } else { 0.0 };
        let drag = self.config.f64("level_snow_drag") * snow;
        self.car.tuning.deep_snow_drag = drag;
        for (name, v) in [("deep_snow_drag", drag), ("deep_snow_depth_m", depth)] {
            let _ = self.config.set_num(name, v);
        }
        self.car.drivetrain.cfg.deep_snow_depth_m = depth;
    }

    pub(crate) fn tick_snow(&mut self) {
        let snow = self.snow_here();
        self.set_snow(snow);
    }

    pub(crate) fn after_car(&mut self) {
        if self.systems.roaming() {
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
        let mut fells = Vec::new();
        for id in felled {
            let Some(trees) = self.trees.as_ref() else { break };
            let f = &trees.transforms()[id as usize * 12..id as usize * 12 + 12];
            let standing = Transform3D::new(Basis { rows: [[f[0], f[1], f[2]], [f[4], f[5], f[6]], [f[8], f[9], f[10]]] }, Vec3::new(f[3], f[7], f[11]));
            let fell = crate::stage_replay::Fell { id, standing, dir, duration };
            self.record_stage_fell(fell);
            self.felled.knock_down(id, standing, dir, duration);
            fells.push(fell);
        }
        if let Some(fell) = crate::audio::largest(&fells) {
            self.hear_tree(fell);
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
            self.systems.attempt.wreck_s = Some(0.0);
            let back = self.car.vehicle.transform.basis.column(2);
            self.systems.attempt.wreck_facing_rad = self.clearest_wreck_angle((back.x as f64).atan2(back.z as f64));
            self.audio.note(crate::audio::noise::Noise { id: "wreck", gain_db: 0.0, pan: 0.0, at: None });
            self.stat(|s| s.add("wrecks", 1.0));
            self.car.drivetrain.engine.killed = true;
        }
        if let Some(s) = &mut self.systems.attempt.wreck_s {
            *s += DT;
        }
        self.tick_stunts();
    }

    fn tick_stunts(&mut self) {
        self.systems.stunts.fade(DT);
        if self.car.suppress_impact_frames > 0 || self.run_launching() {
            self.systems.stunts.reset();
        }
        if self.level.is_some() && !self.systems.wrecked() {
            let speed = self.car.vehicle.linear_velocity.length() as f64;
            self.note_driving(speed, DT);
        }
        let stage_over = self.systems.run().is_some() && !self.run_active();
        if self.systems.wrecked() || self.level.is_none() || self.systems.roaming() || stage_over || self.run_launching() {
            self.systems.knocked = 0;
            return;
        }
        let (v, p) = (&self.car.vehicle, self.car_pos());
        let local = |k: usize| v.transform.basis.column(k).dot(v.linear_velocity) as f64;
        let (side, back) = (local(0), local(2));
        let slip = if side.hypot(back) <= 2.0 { 0.0 } else { (-side).atan2(-back) };
        let reach = self.config.f64("stunt_near_miss_radius_m");
        let half = self.half_width as f64;
        let near = self.trees.as_ref().map_or_else(Default::default, |t| t.standing_near(p.x, p.z, (reach + half) as f32).into_iter().map(|(id, d)| (id, (d as f64 - half).max(0.0))).collect());
        let reading = stunts::Reading { slip, speed: v.linear_velocity.length() as f64, wheels_down: v.wheels_in_contact(), tipped: v.transform.basis.column(1).y < 0.5, near, knocked: std::mem::take(&mut self.systems.knocked) };
        let paid = self.systems.stunts.step(DT, &reading, &self.config);
        self.pay_stunts(paid);
    }

    pub(crate) fn settle_stunts(&mut self) -> i64 {
        if !self.systems.wrecked() {
            let paid = self.systems.stunts.settle(&self.config);
            self.pay_stunts(paid);
        }
        self.stage_stunts()
    }

    pub(crate) fn stage_stunts(&self) -> i64 {
        self.systems.stunts.earned - self.systems.attempt.stunt_base
    }

    fn pay_stunts(&mut self, paid: Vec<stunts::Payout>) {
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

    pub fn driverless(&self) -> bool {
        self.systems.attempt.wreck_s.is_some_and(|s| s >= self.config.f64("wreck_page_delay_s"))
    }

    pub(crate) fn new_car_unwrecked(&mut self) {
        self.systems.gave_up_seen = 0;
        self.systems.impact_seen = 0.0;
        self.end_wreck();
    }

    pub(crate) fn end_wreck(&mut self) {
        self.systems.attempt.wreck_s = None;
        self.car.drivetrain.engine.killed = false;
    }

    fn car_facing(&self) -> Vec3 {
        let z = self.car.vehicle.transform.basis.column(2);
        Vec3::new(-z.x, -z.y, -z.z)
    }

    pub fn place_car_facing(&mut self, p: [f64; 2], dir: [f32; 2]) {
        self.build_world_round(p);
        let len = dir[0].hypot(dir[1]).max(1e-6);
        let m = level::looking_at([dir[0] / len, 0.0, dir[1] / len], [0.0, 1.0, 0.0]);
        let y = self.ground_height(p[0], p[1]) + 1.0;
        self.put_car(Transform3D::new(basis_of(m), Vec3::new(p[0] as f32, y as f32, p[1] as f32)));
    }

    pub fn place_car_on(&mut self, p: [f64; 2]) {
        self.build_world_round(p);
        let f = self.car_facing();
        let m = level::looking_at([f.x, f.y, f.z], [0.0, 1.0, 0.0]);
        let y = self.ground_height(p[0], p[1]) + 1.0;
        self.put_car(Transform3D::new(basis_of(m), Vec3::new(p[0] as f32, y as f32, p[1] as f32)));
    }

    pub fn place_car_on_road(&mut self, p: [f32; 2]) {
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else {
            self.place_car_on([p[0] as f64, p[1] as f64]);
            return;
        };
        let f = self.car_facing();
        let pose = terrain.bake.road_pose(p, [f.x, f.y, f.z], &|x, z| terrain.bake.height(x, z));
        let at = [pose.origin[0] as f64, pose.origin[2] as f64];
        self.build_world_round(at);
        self.put_car(Transform3D::new(basis_of(pose.basis), v3(pose.origin)));
    }

    pub fn respawn(&mut self) {
        if self.systems.wrecked() {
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
        self.build_world_round(at);
        self.put_car(Transform3D::new(basis_of(pose.basis), v3(pose.origin)));
    }

    fn is_off_road(&self, x: f64, z: f64) -> bool {
        let Some(s) = self.streamer.as_ref() else { return false };
        let margin = self.config.f64("off_road_margin_m");
        let off_road = s.terrain.bake.road_nearest(x, z).is_none_or(|n| n.dist_m as f64 > n.half_width_m as f64 + margin);
        off_road && s.terrain.bake.patch_distance(x, z).is_none_or(|d| d > margin)
    }

    pub fn reset_to_road(&mut self) {
        let skipped_s = self.wait_left_s();
        if self.put_back_on_road() && self.run_driving() {
            let Some(run) = self.systems.run_mut().filter(|r| r.traps.is_none()) else { return };
            run.penalty_s += skipped_s;
            self.systems.stunts.say(format!("+{skipped_s:.1} s reset"), self.config.f64("stunt_message_s"));
        }
    }

    fn wait_left_s(&self) -> f64 {
        let (a, c) = (&self.systems.attempt, &self.config);
        let full = c.f64("off_road_reset_timeout_s");
        let stuck = if a.stuck_s > 0.0 { c.f64("recovery_timeout_s") - a.stuck_s } else { full };
        (full - a.off_road_s).min(stuck).max(0.0)
    }

    fn put_back_on_road(&mut self) -> bool {
        self.systems.attempt.stuck_s = 0.0;
        self.systems.attempt.off_road_s = 0.0;
        if self.run_finishing() || self.car.damage.thermal && self.car.damage.hp <= 0.0 {
            return false;
        }
        if self.run_reset_to_checkpoint() {
            self.hear_driving("reset");
            return true;
        }
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else { return false };
        let (p, f) = (self.car_pos(), self.car_facing());
        let pose = terrain.bake.road_pose([p.x, p.z], [f.x, f.y, f.z], &|x, z| terrain.bake.height(x, z));
        self.put_car(Transform3D::new(basis_of(pose.basis), v3(pose.origin)));
        self.hear_driving("reset");
        true
    }

    pub fn off_road_hud(&self) -> Option<String> {
        if self.systems.wrecked() || self.systems.spectating().is_some() {
            return None;
        }
        let c = &self.config;
        crate::hud::chrome::off_road_text(self.systems.attempt.off_road_s, c.f64("off_road_warning_after_s"), c.f64("off_road_reset_timeout_s"))
    }

    pub fn tick_road_recovery(&mut self, throttling: bool) {
        if self.run_finishing() {
            self.systems.attempt.stuck_s = 0.0;
            self.systems.attempt.off_road_s = 0.0;
            return;
        }
        if self.car.damage.thermal && self.car.damage.hp <= 0.0 {
            self.systems.attempt.stuck_s = 0.0;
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
            self.systems.attempt.stuck_s += DT;
            self.systems.attempt.stuck_s >= c.f64("recovery_timeout_s")
        } else {
            self.systems.attempt.stuck_s = 0.0;
            false
        };
        let off = c.bool("off_track_reset_enabled") && self.is_off_road(p.x as f64, p.z as f64);
        let off_done = if off {
            self.systems.attempt.off_road_s += DT;
            self.systems.attempt.off_road_s >= c.f64("off_road_reset_timeout_s")
        } else {
            self.systems.attempt.off_road_s = 0.0;
            false
        };
        let fell = enabled && (p.y as f64) < ground - c.f64("recovery_void_depth_m");
        if stuck || off_done || fell {
            self.put_back_on_road();
        }
    }
}
