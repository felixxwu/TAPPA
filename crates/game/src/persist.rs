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

/// The progress the game holds in memory, in the shape Godot keeps it under `settings`.
type Progress = (i64, Vec<Value>, Value, Vec<Value>);

pub struct Persist {
    store: Rc<dyn Store>,
    pub cloud: Cloud,
    pub events: Vec<Event>,
    written: Progress,
    seen_replacements: u64,
}

fn progress(g: &Game) -> Progress {
    (g.profile.money, g.profile.cars.clone(), g.profile.parts.clone(), g.trace_state.done.clone())
}

impl Persist {
    pub fn new(store: Rc<dyn Store>, transport: Rc<dyn Transport>, cfg: Config) -> Persist {
        let cloud = Cloud::new(transport, store.clone(), cfg);
        Persist { store, cloud, events: Vec::new(), written: (0, Vec::new(), Value::Null, Vec::new()), seen_replacements: 0 }
    }

    /// Call once the level is loaded: reads the save, applies the stored progress, restores the cloud session and finishes a sign-in whose code came in on the page URL.
    pub fn start(&mut self, game: &mut Game, page_query: &str) {
        game.profile.load_or_new(&*self.store);
        self.seen_replacements = game.profile.replacements;
        self.apply(game);
        self.cloud.boot(None);
        self.cloud.open_link(page_query);
    }

    /// Call every frame with the wall clock in seconds.
    pub fn frame(&mut self, game: &mut Game, now: f64) {
        if progress(game) != self.written {
            self.record(game, now);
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
        game.profile.flush_and_sync(&*self.store);
    }

    /// Starts a new game: wipes the career, then uploads the empty save over the cloud copy.
    pub fn new_game(&mut self, game: &mut Game) -> crate::cloud::net::Op<crate::cloud::Out> {
        game.profile.reset_new_game(&*self.store);
        self.cloud.publish_local_wipe()
    }

    /// An emailed sign-in link opened the app.
    pub fn open_link(&mut self, url: &str) {
        self.cloud.open_link(url);
    }

    fn record(&mut self, game: &mut Game, now: f64) {
        let (money, cars, parts, done) = progress(game);
        let p = &mut game.profile;
        p.set_setting(MONEY, json!(money), now);
        p.set_setting(CARS, Value::Array(cars.clone()), now);
        p.set_setting(PARTS, parts.clone(), now);
        p.set_setting(DONE, Value::Array(done.clone()), now);
        self.written = (money, cars, parts, done);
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
        if let Some(d) = p.get_setting(DONE).and_then(Value::as_array) {
            game.trace_state.done = d.clone();
        }
        self.written = progress(game);
    }
}
