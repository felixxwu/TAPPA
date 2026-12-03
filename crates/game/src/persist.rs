//! Keeps the playing game's progress on disk and in the cloud: loads the save at start, writes changes as they happen, flushes on the way out and runs cloud sync.

use crate::cloud::{codec::Config, net::Transport, Cloud, Event};
use crate::save::Store;
use crate::Game;
use serde_json::{json, Value};
use std::rc::Rc;

const MONEY: &str = "level_money";
const CARS: &str = "level_cars";
const PARTS: &str = "level_parts";
const DONE: &str = "level_deliveries_done";
const FARM: &str = "farm";
const CAR: &str = "level_car";
const POSE: &str = "level_pose";
const RALLY: &str = "level_rally";
const DELIVERY: &str = "level_delivery";
const POSE_EVERY_S: f64 = 5.0;

/// The progress the game holds in memory, in the shape Godot keeps it under `settings`.
type Progress = (i64, Vec<Value>, Value, Vec<Value>, Value, Value, Value);

pub struct Persist {
    store: Rc<dyn Store>,
    pub cloud: Cloud,
    pub events: Vec<Event>,
    written: Progress,
    seen_replacements: u64,
    pose_at: f64,
    /// Set by `new_game`; the shell takes it to clear its own state (map fog, open conversation).
    pub wiped: bool,
    /// Set once a wipe is fully done (cloud answered, any failure notice dismissed); the app then restarts the game like a fresh launch.
    pub reboot: bool,
    booted: bool,
}

fn driven_id(g: &Game) -> String {
    g.config.get("level_car_id").and_then(config::Value::as_str).unwrap_or("").to_string()
}

/// A player who owns no car starts with the default one.
fn give_starter_car(g: &mut Game) {
    let id = driven_id(g);
    if g.profile.cars.is_empty() && !id.is_empty() {
        g.profile.cars.push(json!(id));
    }
}

/// The car being driven in the shape of Godot's `level_car`: its owned entry, else just its model id; `Null` when the game has no car id.
fn car_value(g: &Game) -> Value {
    let id = driven_id(g);
    if id.is_empty() {
        return Value::Null;
    }
    if g.profile.owned["model_id"].as_str() == Some(id.as_str()) {
        return g.profile.owned.clone();
    }
    json!({"model_id": id})
}

fn progress(g: &Game) -> Progress {
    (g.profile.money, g.profile.cars.clone(), g.profile.parts.clone(), g.trace_state.done.clone(), car_value(g), g.farm.clone(), g.trace_state.delivery.clone())
}

fn pose_value(g: &Game) -> Value {
    let t = &g.car.vehicle.transform;
    let (o, z) = (t.origin, t.basis.column(2));
    let level = g.config.get("level_path").and_then(config::Value::as_str).unwrap_or("");
    json!({"level": level, "x": o.x, "z": o.z, "yaw": z.x.atan2(z.z)})
}

/// The saved spot (x, z, yaw) if it was saved on this level and is finite; anything else is no pose.
fn saved_pose(v: Option<&Value>, level: &str) -> Option<(f64, f64, f32)> {
    let v = v?.as_object()?;
    if v.get("level")?.as_str()? != level {
        return None;
    }
    let n = |k: &str| v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
    Some((n("x")?, n("z")?, n("yaw").unwrap_or(0.0) as f32))
}

impl Persist {
    pub fn new(store: Rc<dyn Store>, transport: Rc<dyn Transport>, cfg: Config) -> Persist {
        let cloud = Cloud::new(transport, store.clone(), cfg);
        Persist { store, cloud, events: Vec::new(), written: (0, Vec::new(), Value::Null, Vec::new(), Value::Null, Value::Null, Value::Null), seen_replacements: 0, pose_at: 0.0, wiped: false, reboot: false, booted: false }
    }

    /// Call once the level is loaded: reads the save, applies the stored progress, restores the cloud session and finishes a sign-in whose code came in on the page URL.
    pub fn start(&mut self, game: &mut Game, page_query: &str) {
        game.profile.load_or_new(&*self.store);
        self.seen_replacements = game.profile.replacements;
        self.apply(game);
        if !std::mem::replace(&mut self.booted, true) {
            self.cloud.boot(None);
            self.cloud.open_link(page_query);
        }
    }

    /// The model id of the car saved last time, for choosing which car to build before the game exists.
    pub fn saved_car(&self) -> Option<String> {
        let mut p = crate::profile::Profile::default();
        p.load_or_new(&*self.store);
        p.get_setting(CAR)?.get("model_id")?.as_str().map(String::from)
    }

    /// The car a play session starts in: the saved one if the catalogue still has it, else the new-player default (`level_car_id`), never the replay's.
    pub fn starting_car(&self, known: impl Fn(&str) -> bool, default: &str) -> Option<String> {
        self.saved_car().filter(|id| known(id)).or_else(|| Some(default.to_string()).filter(|d| known(d)))
    }

    /// Puts the car where it was parked last time, if that was on this level; otherwise at the new-player spawn (the starting farm).
    pub fn place_saved(&self, game: &mut Game) {
        let level = game.config.get("level_path").and_then(config::Value::as_str).unwrap_or("").to_string();
        if let Some((x, z, yaw)) = saved_pose(game.profile.get_setting(POSE), &level) {
            game.place_car_at(x, z, yaw);
        } else {
            game.respawn_at_spawn();
        }
    }

    /// Call every frame with the wall clock in seconds.
    pub fn frame(&mut self, game: &mut Game, now: f64) {
        if progress(game) != self.written {
            self.record(game, now);
        }
        if game.profile.get_setting(RALLY).and_then(Value::as_str).unwrap_or("") != game.trace_state.rally {
            game.profile.set_setting(RALLY, json!(game.trace_state.rally), now);
        }
        if now - self.pose_at >= POSE_EVERY_S {
            self.record_pose(game, now);
        }
        game.profile.tick_save(&*self.store, now);
        self.cloud.tick(&mut game.profile, now);
        if game.profile.replacements != self.seen_replacements {
            self.seen_replacements = game.profile.replacements;
            self.apply(game);
        }
        for e in self.cloud.take_events() {
            if let Event::ConflictDetected(_) | Event::AuthLost(_) = e {
                game.profile.flush_and_sync(&*self.store);
            }
            self.events.push(e);
        }
    }

    /// The window is closing, hidden or paused: write everything now and let the cloud try a last upload.
    pub fn flush(&mut self, game: &mut Game, now: f64) {
        self.record(game, now);
        self.record_pose(game, now);
        game.profile.flush_and_sync(&*self.store);
    }

    /// Starts a new game (`LevelView.forget_progress` + `Save.reset_new_game`): forgets the progress kept in the device settings, wipes the career, puts the game back to a first-time player's (the default car at the starting farm), then uploads the empty save over the cloud copy.
    pub fn new_game(&mut self, game: &mut Game) -> crate::cloud::net::Op<crate::cloud::Out> {
        for k in [MONEY, CARS, PARTS, DONE, FARM, CAR, POSE, RALLY, DELIVERY, crate::hud::live::SEEN_KEY] {
            game.profile.erase_setting(k, 0.0);
        }
        game.profile.reset_new_game(&*self.store);
        self.seen_replacements = game.profile.replacements;
        game.profile.money = game.config.get("level_start_money").and_then(config::Value::as_i64).unwrap_or(0);
        game.profile.cars.clear();
        game.profile.parts = Value::Null;
        game.profile.owned = Value::Null;
        game.trace_state.done.clear();
        game.farm = Value::Null;
        game.trace_state.delivery = json!({});
        game.set_rally("");
        let car = game.authored.get("level_car_id").cloned();
        if let Some(c) = car {
            let _ = game.config.set("level_car_id", c);
        }
        give_starter_car(game);
        crate::fitting::start(game);
        game.respawn_at_spawn();
        self.written = progress(game);
        self.wiped = true;
        self.cloud.publish_local_wipe()
    }

    /// An emailed sign-in link opened the app.
    pub fn open_link(&mut self, url: &str) {
        self.cloud.open_link(url);
    }

    fn record_pose(&mut self, game: &mut Game, now: f64) {
        self.pose_at = now;
        let pose = pose_value(game);
        if game.profile.get_setting(POSE) != Some(&pose) {
            game.profile.set_setting(POSE, pose, now);
        }
    }

    fn record(&mut self, game: &mut Game, now: f64) {
        let (money, cars, parts, done, car, farm, delivery) = progress(game);
        let p = &mut game.profile;
        p.set_setting(MONEY, json!(money), now);
        p.set_setting(CARS, Value::Array(cars.clone()), now);
        p.set_setting(PARTS, parts.clone(), now);
        p.set_setting(DONE, Value::Array(done.clone()), now);
        if !car.is_null() {
            p.set_setting(CAR, car.clone(), now);
        }
        p.set_setting(FARM, farm.clone(), now);
        p.set_setting(DELIVERY, delivery.clone(), now);
        self.written = (money, cars, parts, done, car, farm, delivery);
    }

    fn apply(&mut self, game: &mut Game) {
        let p = &mut game.profile;
        if let Some(m) = p.get_setting(MONEY).and_then(Value::as_f64) {
            p.money = m as i64;
        }
        if let Some(c) = p.get_setting(CARS).and_then(Value::as_array) {
            p.cars = c.clone();
        }
        if let Some(parts) = p.get_setting(PARTS).filter(|v| v.is_object()) {
            p.parts = parts.clone();
        }
        let saved = p.get_setting(CAR).filter(|c| c["model_id"].as_str().is_some_and(|m| game.catalogue.cars.iter().any(|s| s.get("id").and_then(config::Value::as_str) == Some(m)))).cloned();
        if let Some(d) = p.get_setting(DONE).and_then(Value::as_array) {
            game.trace_state.done = d.clone();
        }
        if let Some(f) = p.get_setting(FARM) {
            game.farm = f.clone();
        }
        game.trace_state.delivery = p.get_setting(DELIVERY).filter(|d| d.is_object()).cloned().unwrap_or_else(|| json!({}));
        if let Some(car) = saved {
            let id = car["model_id"].as_str().unwrap_or("").to_string();
            let _ = game.config.set("level_car_id", config::Value::Str(id));
            game.profile.owned = car;
            crate::fitting::start(game);
        }
        if let Some(r) = game.profile.get_setting(RALLY).and_then(Value::as_str).map(String::from).filter(|r| *r != game.trace_state.rally) {
            game.set_rally(&r);
        }
        give_starter_car(game);
        self.written = progress(game);
    }
}
