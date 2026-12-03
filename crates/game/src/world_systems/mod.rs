//! The level's gameplay systems (weather, deliveries, shops, service points, wrecks, road recovery) as `Game` steps in Godot's node order.

pub mod deliveries;
pub mod loot;
pub mod rallies;
pub mod seeds;
pub mod stunts;
pub mod talk;
pub mod weather;

use crate::Game;
use config::{Catalogue, Value as Cv};
use gdcompat::streams::make_stream;
use gdcompat::{Basis, Transform3D, Vec3};
use physics::car::Wind;
use serde_json::{json, Value};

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
    pub last_point: Option<usize>,
    pub wrecked: bool,
    pub wrecked_s: f64,
    stuck_s: f64,
    pub off_road_s: f64,
    gave_up_seen: u32,
    impact_seen: f64,
    pub points: Vec<[f64; 2]>,
    pub shop_points: Vec<[f64; 2]>,
    pub farm_points: Vec<[f64; 2]>,
    names: Vec<String>,
    weather_rows: Vec<Cv>,
    graph: Option<Vec<Vec<usize>>>,
    pub talks: talk::Talks,
    pub yard: crate::yard::Yard,
    pub stunts: stunts::Stunts,
    /// Spectators the car knocked down since the stunts last counted them.
    pub(crate) knocked: usize,
    /// The farm site a seed has just been planted at, until the shell shows it.
    pub planted_at: Option<usize>,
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
            last_point: None,
            wrecked: false,
            wrecked_s: 0.0,
            stuck_s: 0.0,
            off_road_s: 0.0,
            gave_up_seen: 0,
            impact_seen: 0.0,
            points: Vec::new(),
            shop_points: Vec::new(),
            farm_points: Vec::new(),
            names: Vec::new(),
            weather_rows: Vec::new(),
            graph: None,
            talks: Default::default(),
            yard: Default::default(),
            stunts: Default::default(),
            knocked: 0,
            planted_at: None,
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

    fn near(&self, points: &[[f64; 2]]) -> Option<usize> {
        let p = self.car_pos();
        let r = self.config.f64("level_service_radius_m");
        points.iter().position(|q| ((q[0] - p.x as f64).powi(2) + (q[1] - p.z as f64).powi(2)).sqrt() <= r)
    }

    fn near_point(&self) -> Option<usize> {
        self.near(&self.systems.points)
    }

    fn stopped(&self) -> bool {
        let slow = (self.car.vehicle.linear_velocity.length() as f64) <= self.config.f64("level_service_max_speed");
        !self.paused && !self.systems.wrecked && slow
    }

    /// `LevelView.service_at`: the delivery point the car has stopped beside, so its jobs can be opened.
    pub fn service_at(&self) -> Option<usize> {
        self.stopped().then(|| self.near_point()).flatten()
    }

    /// `LevelView.shop_at`: the shop the car has stopped beside, so its stock can be opened.
    pub fn shop_at(&self) -> Option<usize> {
        self.stopped().then(|| self.near(&self.systems.shop_points)).flatten()
    }

    /// The farm site the car has stopped beside, so its top-down view can be opened.
    pub fn farm_at(&self) -> Option<usize> {
        self.stopped().then(|| self.near(&self.systems.farm_points)).flatten()
    }

    /// The first `farmCameras` entry of farm site `i` as the pose it looks from.
    pub fn farm_camera(&self, i: usize) -> Option<crate::shell::farm_view::Pose> {
        let json = &self.level.as_ref()?.json;
        let id = &json["farmSites"].get(i)?["farm"];
        let cam = json["farmCameras"].as_array()?.iter().find(|c| c["farm"] == *id).and_then(crate::shell::farm_view::FarmCamera::from_json)?;
        Some(cam.pose(self.ground_height(cam.x, cam.z)))
    }

    /// The crop plots of farm site `i`, for picking one from its top-down view.
    pub fn farm_plots(&self, i: usize) -> crate::shell::farm_view::Plots {
        let Some(json) = self.level.as_ref().map(|l| &l.json) else { return Default::default() };
        json["farmSites"].get(i).map(|s| crate::shell::farm_view::Plots::from_json(json, &s["farm"])).unwrap_or_default()
    }

    /// The jobs still on offer at teleport point `i` as page rows.
    pub fn offered_rows(&mut self, i: usize) -> Vec<crate::pages::deliveries::Row> {
        crate::pages::deliveries::rows_at(self, i)
    }

    /// Reads the level's service points and weather table, starts the configured weather and an empty delivery; called once by `load`.
    pub(crate) fn start_world_systems(&mut self, seed: i64) {
        let teleports = self.level.as_ref().and_then(|l| l.json["teleports"].as_array().cloned()).unwrap_or_default();
        let s = &mut self.systems;
        s.points = teleports.iter().map(|t| [t["x"].as_f64().unwrap_or(0.0), t["z"].as_f64().unwrap_or(0.0)]).collect();
        let shops = self.level.as_ref().and_then(|l| l.json["shops"].as_array().cloned()).unwrap_or_default();
        let s = &mut self.systems;
        s.shop_points = shops.iter().map(|t| [t["x"].as_f64().unwrap_or(0.0), t["z"].as_f64().unwrap_or(0.0)]).collect();
        let farms = self.level.as_ref().and_then(|l| l.json["farmSites"].as_array().cloned()).unwrap_or_default();
        let s = &mut self.systems;
        s.farm_points = farms.iter().map(|t| [t["x"].as_f64().unwrap_or(0.0), t["z"].as_f64().unwrap_or(0.0)]).collect();
        s.names = teleports.iter().map(|t| t["name"].as_str().unwrap_or("").to_string()).collect();
        s.weather_rows = Catalogue::authored().weather;
        s.weather_seed = make_stream(seed, "weather", 0).randi() as i64 | 1;
        self.trace_state.delivery = json!({});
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
        let id = if self.systems.forced_weather.is_empty() { self.systems.slot_id.clone() } else { self.systems.forced_weather.clone() };
        weather::resolve(&id, self.snow_here())
    }

    /// The Dev page's "Add money": the persistence layer saves the new balance like any other change.
    pub fn dev_add_money(&mut self, amount: i64) {
        self.profile.money += amount;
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
    pub(crate) fn tick_weather(&mut self) {
        self.systems.drive_time += DT;
        let want = self.wanted_weather();
        if want != self.systems.shown {
            let (from, lights) = (self.weather_look(), self.systems.lights.clone());
            self.show_weather(&want);
            self.systems.look.0 = from;
            self.systems.lights = lights;
            self.systems.fade = 0.0;
        }
        if self.systems.fade < 1.0 {
            self.systems.fade = (self.systems.fade + (DT / self.config.f64("level_weather_fade_s").max(0.01)) as f32).min(1.0);
            if self.systems.fade >= weather::LIGHTS_AT {
                self.systems.lights.clone_from(&self.systems.shown);
            }
        }
    }

    /// `LevelView.set_snow`: grip, bog drag and snow depth follow how snowy the ground under the car is.
    pub fn set_snow(&mut self, snow: f64) {
        static BASE: std::sync::OnceLock<config::Config> = std::sync::OnceLock::new();
        let base = BASE.get_or_init(config::Config::defaults);
        let mix = |name: &str, snow_name: &str| {
            let (a, b) = (base.f64(name), self.config.f64(snow_name));
            a + (b - a) * snow
        };
        let (grass, gravel, tarmac) = (mix("grass_grip", "snow_grass_grip"), mix("gravel_grip", "snow_gravel_grip"), mix("tarmac_grip", "snow_tarmac_grip"));
        let depth = if snow >= 0.5 { self.config.f64("snow_visual_depth_m") } else { 0.0 };
        let drag = self.config.f64("level_snow_drag") * snow;
        self.car.tuning.deep_snow_drag = drag;
        for (name, v) in [("grass_grip", grass), ("gravel_grip", gravel), ("tarmac_grip", tarmac), ("deep_snow_drag", drag), ("deep_snow_depth_m", depth)] {
            let _ = self.config.set_num(name, v);
        }
        let c = &mut self.car.drivetrain.cfg;
        (c.grass_grip, c.gravel_grip, c.tarmac_grip, c.deep_snow_depth_m) = (grass, gravel, tarmac, depth);
    }

    /// `level_view.gd` `_physics_process`: service points heal, a delivery completes, cargo weighs and snow changes the grip.
    pub(crate) fn tick_level_view(&mut self) {
        self.heal_at_points();
        self.check_delivery();
        let d = &self.trace_state.delivery;
        let cargo_kg = if d.get("cargo_hp").is_some() { d["kg"].as_f64().unwrap_or(0.0) } else { 0.0 };
        if self.car.needs_weighing(cargo_kg as f32) {
            let spots = crate::car_visual::cargo_spots(&crate::fitting::car_id(self));
            self.car.set_load(&mut self.world, cargo_kg as f32, &spots);
        }
        let snow = self.snow_here();
        self.set_snow(snow);
    }

    fn heal_at_points(&mut self) {
        if let Some(i) = self.near_point() {
            self.systems.last_point = Some(i);
        } else if self.near(&self.systems.farm_points).is_none() {
            return;
        }
        if self.systems.wrecked {
            self.end_wreck();
        }
        let rate = self.config.f64("level_service_heal_hp_s");
        let d = &mut self.car.damage;
        if d.hp < d.max_hp {
            d.heal(rate * DT);
            if d.hp >= d.max_hp {
                d.repair();
            }
        }
    }

    fn check_delivery(&mut self) {
        if self.trace_state.delivery.get("seed").is_some() {
            return self.check_seed_delivery();
        }
        let d = &self.trace_state.delivery;
        let Some(to) = d.get("to").and_then(Value::as_str).map(str::to_string) else { return };
        let Some(i) = self.near_point() else { return };
        if self.systems.names[i] != to {
            return;
        }
        if d.get("cargo").is_none() {
            self.trace_state.delivery = json!({});
            return;
        }
        self.profile.money += d["pay"].as_i64().unwrap_or(0);
        if let Some(key) = d.get("key") {
            self.trace_state.done.push(key.clone());
        }
        self.trace_state.delivery = json!({});
    }

    /// `LevelView._on_car_damaged`: cargo loses the same share of its health as the car does of its HP; at 0 the delivery fails.
    fn cargo_damaged(&mut self, loss: f64) {
        let share = loss / self.car.damage.max_hp * 100.0;
        let d = &mut self.trace_state.delivery;
        let Some(hp) = d.get("cargo_hp").and_then(Value::as_f64) else { return };
        let hp = (hp - share).max(0.0);
        d["cargo_hp"] = json!(hp);
        if hp <= 0.0 {
            *d = json!({});
        }
    }

    /// What `car.tick` leaves for the level: felled trees start falling, impact loss reaches the cargo, an engine giving up wrecks the car.
    pub(crate) fn after_car(&mut self) {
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
            self.cargo_damaged(loss);
            self.systems.stunts.hit();
        }
        if self.car.damage.gave_up_count != self.systems.gave_up_seen {
            self.systems.gave_up_seen = self.car.damage.gave_up_count;
            self.systems.wrecked = true;
            self.systems.wrecked_s = 0.0;
            self.car.drivetrain.engine.killed = true;
            if self.cargo_aboard() {
                self.trace_state.delivery = json!({});
            }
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
        if self.systems.wrecked || self.level.is_none() {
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
        for paid in self.systems.stunts.step(DT, &reading, &self.config) {
            self.profile.money += paid.money;
            self.systems.stunts.earned += paid.money;
            self.systems.stunts.say(format!("{} +\u{a3}{}", paid.label, paid.money), self.config.f64("stunt_message_s"));
            self.audio.play_beep(self.config.f64("stunt_sfx_freq_hz"), self.config.f64("stunt_sfx_duration_s"), 0.0);
        }
    }

    /// True once the wreck page would be up (the delay after the engine gave up): the car then gets no driver input.
    pub fn driverless(&self) -> bool {
        self.systems.wrecked && self.systems.wrecked_s >= self.config.f64("wreck_page_delay_s")
    }

    /// Where a wreck goes back to, "" when it is the spawn.
    pub fn respawn_name(&self) -> &str {
        self.systems.last_point.and_then(|i| self.systems.names.get(i)).map_or("", String::as_str)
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

    /// `LevelView.teleport_pose`: on `p`, facing the point's compass heading, else the car's own facing.
    pub fn teleport_pose(&self, p: [f64; 2]) -> Transform3D {
        let mut facing = self.car_facing();
        if let Some(j) = self.level.as_ref().map(|l| &l.json) {
            for t in ["teleports", "shops", "farmSites"].iter().flat_map(|k| j[*k].as_array().into_iter().flatten()) {
                if t["x"].as_f64() == Some(p[0]) && t["z"].as_f64() == Some(p[1]) {
                    if let Some(h) = t["heading"].as_f64() {
                        let h = h.to_radians() as f32;
                        facing = Vec3::new(h.sin(), 0.0, -h.cos());
                    }
                }
            }
        }
        let m = level::looking_at([facing.x, facing.y, facing.z], [0.0, 1.0, 0.0]);
        let y = self.ground_height(p[0], p[1]) + 1.0;
        Transform3D::new(basis_of(m), Vec3::new(p[0] as f32, y as f32, p[1] as f32))
    }

    /// `LevelView.place_car_on`: the ground around `p` is built before the car lands there.
    pub fn place_car_on(&mut self, p: [f64; 2]) {
        if let Some(s) = self.streamer.as_mut() {
            s.settle(p, [0.0, 0.0], self.tick_no * crate::load::TICK_US);
        }
        self.stream_world_at(p, [0.0, 0.0]);
        let pose = self.teleport_pose(p);
        self.car.reset_to(&mut self.world, pose);
    }

    /// `LevelView.respawn`: back at the last service point visited (or the spawn when wrecked), mended and cold.
    pub fn respawn(&mut self) {
        if self.systems.wrecked {
            let point = self.systems.last_point.and_then(|i| self.systems.points.get(i).copied());
            match point {
                Some(p) => self.place_car_on(p),
                None => self.respawn_at_spawn(),
            }
            self.end_wreck();
        }
        self.car.damage.repair();
        self.car.damage.engine_temp = 0.0;
    }

    /// The first farm site of the level save: where a new player starts.
    fn farm_site(&self) -> Option<[f64; 2]> {
        let f = self.level.as_ref()?.json["farmSites"].get(0)?;
        Some([f["x"].as_f64()?, f["z"].as_f64()?])
    }

    /// `LevelView.shop_centre`: the shop's model (else the shop) on the ground, two metres up; what the shop camera circles.
    pub fn shop_centre(&self, i: usize) -> Option<Vec3> {
        let s = &self.level.as_ref()?.json["shops"].get(i)?;
        let m = if s["model"].is_object() { &s["model"] } else { s };
        let (x, z) = (m["x"].as_f64()?, m["z"].as_f64()?);
        Some(Vec3::new(x as f32, (self.ground_height(x, z) + 2.0) as f32, z as f32))
    }

    /// Leaving shop `i`, the car stands on its point.
    pub fn park_at_shop(&mut self, i: usize) {
        if let Some(p) = self.systems.shop_points.get(i).copied() {
            self.place_car_on(p);
        }
    }

    pub fn respawn_at_spawn(&mut self) {
        if let Some(p) = self.farm_site() {
            return self.place_car_on(p);
        }
        let name = self.cfg_str("level_spawn_teleport");
        if let Some(p) = self.systems.names.iter().position(|n| *n == name).map(|i| self.systems.points[i]) {
            return self.place_car_on(p);
        }
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else { return };
        let pose = terrain.bake.spawn_pose(&|x, z| terrain.bake.height(x, z));
        self.car.reset_to(&mut self.world, Transform3D::new(basis_of(pose.basis), v3(pose.origin)));
    }

    fn is_off_road(&self, x: f64, z: f64) -> bool {
        let Some(s) = self.streamer.as_ref() else { return false };
        let margin = self.config.f64("off_road_margin_m");
        let near = s.terrain.bake.road_nearest(x, z);
        near[0] as f64 > near[2] as f64 + margin
            && s.terrain.bake.patch_distance(x, z) > margin
            && !self.level.as_ref().is_some_and(|l| crate::shell::farm_view::on_a_plot(&l.json, x, z))
    }

    /// `RoadRecovery.reset_now`: onto the nearest road point, facing along it the way the car pointed; the nitrous charge is kept.
    pub fn reset_to_road(&mut self) {
        self.systems.stuck_s = 0.0;
        self.systems.off_road_s = 0.0;
        if self.car.damage.thermal && self.car.damage.hp <= 0.0 {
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

    /// `LevelView.delivery_info`: cargo, weight, road distance and pay of delivery `m` from teleport `t`.
    pub fn delivery_info(&mut self, t: &Value, m: &Value) -> Value {
        let target = self.level.as_ref().and_then(|l| l.json["teleports"].as_array().and_then(|a| a.iter().find(|o| o["name"] == m["to"]).cloned()));
        let mut km = 0.0;
        if let (Some(o), Some(s)) = (target, self.streamer.as_ref()) {
            let roads = &s.terrain.bake.roads;
            let adj = self.systems.graph.get_or_insert_with(|| deliveries::graph(roads));
            let at = |v: &Value| [v["x"].as_f64().unwrap_or(0.0) as f32, v["z"].as_f64().unwrap_or(0.0) as f32];
            km = deliveries::line_km(&deliveries::route(roads, adj, at(t), at(&o)));
        }
        deliveries::info(t, m, km, self.config.f64("level_delivery_pay_per_km"))
    }

    /// `LevelView._start_delivery_here`: the job starts picked up, so its cargo is whole.
    pub fn start_delivery_at(&mut self, teleport: usize, delivery: usize) {
        let Some(t) = self.level.as_ref().and_then(|l| l.json["teleports"].get(teleport).cloned()) else { return };
        let Some(m) = t["deliveries"].get(delivery).cloned() else { return };
        let info = self.delivery_info(&t, &m);
        self.trace_state.delivery = json!({
            "from": t["name"], "to": m["to"], "key": deliveries::key(&t, &m),
            "pay": info["pay"], "cargo": info["cargo"], "kg": info["kg"], "cargo_hp": 100.0,
        });
    }

    fn stock_item(&self, shop: usize, item: usize, field: &str) -> Option<String> {
        let j = &self.level.as_ref()?.json;
        j["shops"].get(shop)?["stock"].get(item)?[field].as_str().map(str::to_string)
    }

    /// `LevelView._got_car` for a shop's stock item: the car is owned from now on.
    pub fn buy_car_at(&mut self, shop: usize, item: usize) {
        if let Some(id) = self.stock_item(shop, item, "car") {
            self.profile.cars.push(json!(id));
        }
    }

    /// `LevelView._got_part`: the part is unlocked for the car being driven.
    pub fn buy_part_at(&mut self, shop: usize, item: usize) {
        let Some(id) = self.stock_item(shop, item, "part") else { return };
        let car = self.cfg_str("level_car_id");
        if !self.profile.parts.is_object() {
            self.profile.parts = json!({});
        }
        let list = &mut self.profile.parts[car.as_str()];
        match list.as_array_mut() {
            Some(a) => a.push(json!(id)),
            None => *list = json!([id]),
        }
    }
}
