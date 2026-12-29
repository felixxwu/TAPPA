//! Keeps the playing game's progress on disk and in the cloud: loads the save at start, writes changes as they happen, flushes on the way out and runs cloud sync.

use crate::cloud::{codec::Config, net::Transport, Cloud, Event};
use crate::profile::PROGRESS_SETTINGS;
use crate::save::Store;
use crate::world_systems::run::game::roam::ROAM_KEY;
use crate::world_systems::run::game::saved::SAVED_KEY;
use crate::Game;
use serde_json::{json, Value};
use std::rc::Rc;

const MONEY: &str = "level_money";
const CARS: &str = "level_cars";
const CAR: &str = "level_car";
const RALLY: &str = "level_rally";
const RETIRED: [&str; 5] = ["level_pose", "level_parts", "level_deliveries_done", "level_delivery", "level_map_seen"];
const ROAM_SAVE_EVERY_S: f64 = 5.0;

type Progress = (i64, Vec<Value>, Value);

pub struct Persist {
    store: Rc<dyn Store>,
    pub cloud: Cloud,
    pub events: Vec<Event>,
    written: Progress,
    seen_replacements: u64,
    roam_saved_at: f64,
    pub wiped: bool,
    pub reboot: bool,
    booted: bool,
}

fn driven_id(g: &Game) -> String {
    g.config.get("level_car_id").and_then(config::Value::as_str).unwrap_or("").to_string()
}

fn give_starter_car(g: &mut Game) {
    let id = driven_id(g);
    if g.profile.cars.is_empty() && !id.is_empty() {
        g.profile.cars.push(json!(id));
    }
}

fn car_value(g: &Game) -> Value {
    let id = driven_id(g);
    if id.is_empty() || g.roaming() {
        return Value::Null;
    }
    if g.profile.owned["model_id"].as_str() == Some(id.as_str()) {
        return g.profile.owned.clone();
    }
    json!({"model_id": id})
}

fn drive_saved(game: &mut Game, id: String, car: Value) {
    if id != crate::fitting::car_id(game) {
        game.respawn_mend();
    }
    let health = game.car.damage.health_fraction();
    let _ = game.config.set("level_car_id", config::Value::Str(id));
    crate::fitting::drive(game, car);
    let d = &mut game.car.damage;
    d.carry_hp(d.max_hp * health);
}

fn progress(g: &Game) -> Progress {
    (g.profile.money, g.profile.cars.clone(), car_value(g))
}

pub fn saved_volumes(game: &Game) -> (f64, f64, f64, f64) {
    use crate::audio::{music_director, DEFAULT_EFFECTS_VOLUME, DEFAULT_ENGINE_VOLUME, EFFECTS_VOLUME_KEY, ENGINE_VOLUME_KEY, MASTER_VOLUME_KEY, MUSIC_VOLUME_KEY};
    let get = |k: &str, d: f64| game.profile.get_setting(k).and_then(Value::as_f64).unwrap_or(d).clamp(0.0, 1.0);
    (get(MASTER_VOLUME_KEY, music_director::DEFAULT_MASTER_VOLUME), get(MUSIC_VOLUME_KEY, music_director::DEFAULT_VOLUME), get(EFFECTS_VOLUME_KEY, DEFAULT_EFFECTS_VOLUME), get(ENGINE_VOLUME_KEY, DEFAULT_ENGINE_VOLUME))
}

pub const FFB_SCALE_KEY: &str = "ffb_scale";

pub fn saved_ffb_slider(game: &Game) -> f64 {
    game.profile.get_setting(FFB_SCALE_KEY).and_then(Value::as_f64).unwrap_or_else(|| game.config.f64("ffb_slider_default")).clamp(0.0, 1.0)
}

pub fn saved_ffb_scale(game: &Game) -> f64 {
    ffb_scale_of(saved_ffb_slider(game))
}

pub fn ffb_scale_of(slider: f64) -> f64 {
    slider * slider
}

pub const FFB_DAMPER_KEY: &str = "ffb_damper";

pub fn saved_ffb_damper(game: &Game) -> f64 {
    game.profile.get_setting(FFB_DAMPER_KEY).and_then(Value::as_f64).unwrap_or_else(|| game.config.f64("ffb_damper")).clamp(0.0, 1.0)
}

pub const FFB_RUMBLE_KEY: &str = "ffb_rumble";

pub fn saved_ffb_rumble(game: &Game) -> f64 {
    game.profile.get_setting(FFB_RUMBLE_KEY).and_then(Value::as_f64).unwrap_or_else(|| game.config.f64("ffb_rumble_slider_default")).clamp(0.0, 1.0)
}

pub const FFB_INVERT_KEY: &str = "ffb_invert";
pub const WHEEL_LOCK_KEY: &str = "wheel_lock";
pub const PEDAL_DEADZONE_KEY: &str = "pedal_deadzone";
pub const WHEEL_LINEARITY_KEY: &str = "wheel_linearity";

pub fn saved_ffb_invert(game: &Game) -> bool {
    game.profile.get_setting(FFB_INVERT_KEY).and_then(Value::as_bool).unwrap_or_else(|| game.config.bool("ffb_invert"))
}

pub fn saved_wheel_feel(game: &Game, key: &str) -> Option<f32> {
    game.profile.get_setting(key).and_then(Value::as_f64).map(|v| v as f32)
}

pub fn apply_wheel_feel(game: &Game, wheel: &mut crate::input::wheel::WheelConfig) {
    for (key, field) in [(WHEEL_LOCK_KEY, &mut wheel.lock_share), (WHEEL_LINEARITY_KEY, &mut wheel.linearity)] {
        if let Some(v) = saved_wheel_feel(game, key) {
            *field = v;
        }
    }
}

fn restore_device_settings(game: &mut Game) {
    let (master, music, effects, engine) = saved_volumes(game);
    game.audio.set_master_volume(master);
    game.audio.set_music_volume(music);
    game.audio.set_effects_volume(effects);
    game.audio.set_engine_volume(engine);
    let camera = game.profile.get_setting(crate::camera::manager::SETTING_KEY).and_then(Value::as_i64);
    if let Some(c) = game.cameras.as_mut() {
        c.activate_current(camera);
    }
}

pub fn start_guest(game: &mut Game) {
    game.profile.load_or_new(&crate::save::MemStore::default());
    give_starter_car(game);
}

impl Persist {
    pub fn new(store: Rc<dyn Store>, transport: Rc<dyn Transport>, cfg: Config) -> Persist {
        let cloud = Cloud::new(transport, store.clone(), cfg);
        Persist { store, cloud, events: Vec::new(), written: (0, Vec::new(), Value::Null), seen_replacements: 0, roam_saved_at: 0.0, wiped: false, reboot: false, booted: false }
    }

    pub fn start(&mut self, game: &mut Game, page_query: &str) {
        game.profile.load_or_new(&*self.store);
        self.seen_replacements = game.profile.replacements;
        self.apply(game);
        restore_device_settings(game);
        if !std::mem::replace(&mut self.booted, true) {
            self.cloud.boot(None);
            self.cloud.open_link(page_query);
        }
    }

    pub fn start_in(&mut self, game: &mut Game, page_query: &str, named_car: Option<&str>) {
        self.start(game, page_query);
        if let Some(id) = named_car.filter(|id| *id != crate::fitting::car_id(game)) {
            crate::fitting::switch_to(game, id);
        }
    }

    pub fn saved_car(&self) -> Option<String> {
        let mut p = crate::profile::Profile::default();
        p.load_or_new(&*self.store);
        p.get_setting(CAR)?.get("model_id")?.as_str().map(String::from)
    }

    pub fn starting_car(&self, known: impl Fn(&str) -> bool, default: &str) -> Option<String> {
        self.saved_car().filter(|id| known(id)).or_else(|| Some(default.to_string()).filter(|d| known(d)))
    }

    pub fn frame(&mut self, game: &mut Game, now: f64) {
        self.record_changes(game, now);
        if game.profile.get_setting(RALLY).and_then(Value::as_str).unwrap_or("") != game.rally {
            game.profile.set_setting(RALLY, json!(game.rally), now);
        }
        let fitted_changed = game.roaming() && game.profile.get_setting(ROAM_KEY).is_none_or(|s| s["owned"] != game.profile.owned);
        if fitted_changed || now - self.roam_saved_at >= ROAM_SAVE_EVERY_S {
            self.roam_saved_at = now;
            game.roam_save();
        }
        game.profile.tick_save(&*self.store, now);
        self.cloud.set_may_land(game.systems.in_menu());
        self.cloud.tick(&mut game.profile, now);
        if game.profile.replacements != self.seen_replacements {
            self.seen_replacements = game.profile.replacements;
            if !game.systems.in_menu() {
                game.abandon_to_menu();
            }
            self.apply(game);
        }
        for e in self.cloud.take_events() {
            if let Event::ConflictDetected(_) | Event::AuthLost(_) = e {
                game.profile.flush_and_sync(&*self.store);
            }
            self.events.push(e);
        }
    }

    pub fn flush(&mut self, game: &mut Game, now: f64) {
        game.flush_driving();
        self.record_changes(game, now);
        game.roam_save();
        game.profile.flush_and_sync(&*self.store);
    }

    pub fn new_game(&mut self, game: &mut Game) -> crate::cloud::net::Op<crate::cloud::Out> {
        for k in RETIRED.into_iter().chain(PROGRESS_SETTINGS).chain([ROAM_KEY]) {
            game.profile.erase_setting(k, 0.0);
        }
        game.profile.reset_new_game(&*self.store);
        self.seen_replacements = game.profile.replacements;
        game.profile.money = game.config.get("level_start_money").and_then(config::Value::as_i64).unwrap_or(0);
        game.profile.cars.clear();
        game.profile.owned = Value::Null;
        game.set_rally("");
        game.systems.end_roam();
        let car = game.authored.get("level_car_id").cloned();
        if let Some(c) = car {
            let _ = game.config.set("level_car_id", c);
        }
        give_starter_car(game);
        crate::fitting::start(game);
        game.respawn_at_spawn();
        self.record(game, 0.0);
        self.wiped = true;
        self.cloud.publish_local_wipe()
    }

    pub fn open_link(&mut self, url: &str) {
        self.cloud.open_link(url);
    }

    fn record_changes(&mut self, game: &mut Game, now: f64) {
        if progress(game) != self.written {
            self.record(game, now);
        }
    }

    fn record(&mut self, game: &mut Game, now: f64) {
        let (money, cars, car) = progress(game);
        for (key, value) in [(MONEY, json!(money)), (CARS, Value::Array(cars.clone())), (CAR, car.clone())] {
            if !value.is_null() && game.profile.get_setting(key) != Some(&value) {
                game.profile.set_setting(key, value, now);
            }
        }
        self.written = (money, cars, car);
    }

    fn apply(&mut self, game: &mut Game) {
        let p = &mut game.profile;
        let nested = |k: &str| p.get_setting(k).map_or(Value::Null, |s| s["owned"].clone());
        let records = [p.get_setting(CAR).cloned().unwrap_or_default(), nested(ROAM_KEY), nested(SAVED_KEY)];
        crate::fitting::keep_tuning_of_old_records(p, &records);
        if let Some(m) = p.get_setting(MONEY).and_then(Value::as_f64) {
            p.money = m as i64;
        }
        if let Some(c) = p.get_setting(CARS).and_then(Value::as_array) {
            p.cars = c.clone();
        }
        let saved = game.profile.get_setting(CAR).filter(|c| c["model_id"].as_str().is_some_and(|m| game.catalogue.cars.iter().any(|s| s.get("id").and_then(config::Value::as_str) == Some(m)))).cloned();
        if let Some(car) = saved {
            let id = car["model_id"].as_str().unwrap_or("").to_string();
            drive_saved(game, id, car);
        }
        let known = game.level.as_ref().map(|l| crate::world::rally_names(&l.json)).unwrap_or_default();
        if let Some(r) = game.profile.get_setting(RALLY).and_then(Value::as_str).map(String::from).filter(|r| *r != game.rally && known.contains(r)) {
            game.set_rally(&r);
        }
        give_starter_car(game);
        self.written = progress(game);
        game.refund_off_sale_parts();
        game.split_one_off_swaps();
    }
}
