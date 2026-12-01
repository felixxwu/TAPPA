//! The new player's tutorial (`level_view.gd` `_tutor_on_drive` and friends): flags, and the conversations the game queues for the shell to show.

use super::deliveries;
use crate::pages::npc_lines::{self, fill};
use crate::Game;
use gdcompat::Vec3;
use serde_json::json;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Speaker {
    Tutor,
    Dispatcher,
    Recipient,
}

impl Speaker {
    /// The portrait's file name under `textures/npc/`.
    pub fn portrait(self) -> &'static str {
        match self {
            Speaker::Tutor => "tutorial",
            Speaker::Dispatcher => "dispatcher",
            Speaker::Recipient => "recipient",
        }
    }
}

/// One conversation; `then_store` is the shop the menu opens on once it is dismissed.
#[derive(Clone, Debug, PartialEq)]
pub struct Talk {
    pub who: Speaker,
    pub pages: Vec<String>,
    pub then_store: Option<usize>,
}

/// Not saved: quitting mid-tutorial skips the rest of it, as in Godot.
#[derive(Default)]
pub struct Tutorial {
    pub intro_shown: bool,
    pub on_drive: bool,
    pub shopped_since_drive: bool,
    pub greet_at_pickup: bool,
    pub greet_at_drop: bool,
    pub talks: VecDeque<Talk>,
}

impl Game {
    fn say(&mut self, who: Speaker, pages: Vec<String>, then_store: Option<usize>) {
        self.systems.tutorial.talks.push_back(Talk { who, pages, then_store });
    }

    /// `LevelView.start_shop`: `level_start_shop`, else the first shop; `None` with no shops.
    pub fn start_shop(&self) -> Option<usize> {
        let shops = self.level.as_ref()?.json["shops"].as_array()?;
        let want = self.cfg_str("level_start_shop");
        shops.iter().position(|s| s["name"].as_str() == Some(&want)).or(if shops.is_empty() { None } else { Some(0) })
    }

    /// `LevelView.shop_centre`: the shop's model (else the shop) on the ground, two metres up; what the intro camera circles.
    pub fn shop_centre(&self, i: usize) -> Option<Vec3> {
        let s = &self.level.as_ref()?.json["shops"].get(i)?;
        let m = if s["model"].is_object() { &s["model"] } else { s };
        let (x, z) = (m["x"].as_f64()?, m["z"].as_f64()?);
        Some(Vec3::new(x as f32, (self.ground_height(x, z) + 2.0) as f32, z as f32))
    }

    /// `_start_without_car`: a player with no car hears the welcome, then the start shop opens. Once per run.
    pub fn begin_tutorial(&mut self) {
        let t = &self.systems.tutorial;
        if t.intro_shown || !self.profile.cars.is_empty() || self.level.is_none() {
            return;
        }
        let Some(shop) = self.start_shop() else { return };
        self.systems.tutorial.intro_shown = true;
        if let Some(c) = self.shop_centre(shop) {
            let at = [c.x as f64, c.z as f64];
            if let Some(s) = self.streamer.as_mut() {
                s.settle(at, [0.0, 0.0], self.tick_no * crate::load::TICK_US);
            }
            self.stream_world_at(at, [0.0, 0.0]);
            let mut pose = self.car.vehicle.transform;
            pose.origin = c + Vec3::new(0.0, -50.0, 0.0);
            self.car.reset_to(&mut self.world, pose);
        }
        let pages = fill(&npc_lines::WELCOME, self.profile.money);
        self.say(Speaker::Tutor, pages, Some(shop));
    }

    /// `_drive_bought_car` / `_menu_point`: leaving shop `i`, the car stands on its point (the first car is lifted out from underground).
    pub fn park_at_shop(&mut self, i: usize) {
        if let Some(p) = self.systems.shop_points.get(i).copied() {
            self.place_car_on(p);
        }
    }

    /// `_got_car` for the first car: the sat nav leads to the first delivery point and the tutor speaks once the player leaves the shop.
    pub fn tutor_first_car(&mut self) {
        let to = self.cfg_str("level_spawn_teleport");
        if to.is_empty() {
            return;
        }
        self.trace_state.delivery = json!({"from": "", "to": to});
        let t = &mut self.systems.tutorial;
        t.on_drive = true;
        t.greet_at_pickup = true;
    }

    /// The player has left the shop after the first car: the tutor points them to the delivery.
    pub fn tutor_drive_off(&mut self) {
        let t = &mut self.systems.tutorial;
        t.on_drive = false;
        t.shopped_since_drive = false;
        self.say(Speaker::Tutor, npc_lines::FIRST_DRIVE.iter().map(|s| s.to_string()).collect(), None);
    }

    /// How many deliveries the teleport point called `name` still has on offer (`LevelView._offered_at`).
    pub fn offered_at(&self, name: &str) -> i64 {
        let Some(points) = self.level.as_ref().and_then(|l| l.json["teleports"].as_array()) else { return 0 };
        let Some(t) = points.iter().find(|t| t["name"].as_str() == Some(name)) else { return 0 };
        let jobs = t["deliveries"].as_array().into_iter().flatten();
        jobs.filter(|m| !self.trace_state.done.iter().any(|d| d.as_str() == Some(&deliveries::key(t, m)))).count() as i64
    }

    /// Whether the dispatcher is still waiting at point `i`: the car must have stopped there (where Enter opens its jobs) and the player must have been in a shop since driving off.
    pub fn pickup_waits(&self, i: usize) -> bool {
        let t = &self.systems.tutorial;
        t.greet_at_pickup && !(self.service_at() == Some(i) && t.shopped_since_drive)
    }

    /// A shop was opened by pulling up at it (not from the map): the dispatcher counts it.
    pub fn entered_shop(&mut self) {
        self.systems.tutorial.shopped_since_drive = true;
    }

    /// The first pick-up point reached: the dispatcher greets, and the recipient will thank the player later.
    pub fn greet_at_pickup(&mut self, to: &str) {
        let t = &mut self.systems.tutorial;
        t.greet_at_pickup = false;
        t.greet_at_drop = true;
        let n = self.offered_at(to);
        self.say(Speaker::Dispatcher, fill(&npc_lines::DISPATCHER_GREETING, n), None);
    }

    pub fn thank_at_drop(&mut self, to: &str) {
        self.systems.tutorial.greet_at_drop = false;
        let n = self.offered_at(to);
        self.say(Speaker::Recipient, fill(&npc_lines::RECIPIENT_THANKS, n), None);
    }

    pub fn next_talk(&mut self) -> Option<Talk> {
        self.systems.tutorial.talks.pop_front()
    }
}
