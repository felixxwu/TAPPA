//! Free roam: the main menu's sandbox. The player drives anywhere with no stage, and its pause menu swaps to any
//! catalogue car, fits any upgrade at any level or any car's engine and teleports to any spot on the map. The car takes no damage and its
//! nitrous (fitted at the start) never runs out. Nothing in it pays money or XP.

use super::{Entry, RunPage, Screen};
use crate::fitting;
use crate::pages::pause::PauseModel;
use crate::Game;
use serde_json::{json, Value};

/// The pause menu's free-roam rows; each is also the key its press sends to `Game::run_key`.
pub const CHANGE_CAR: &str = "Change car";
pub const UPGRADES: &str = "Upgrades";
pub const TELEPORT: &str = "Teleport";
pub const LEAVE: &str = "Leave free roam";
/// The Upgrades page's row that takes every part off.
const CLEAR: &str = "clear";
/// The Upgrades page's engine rows: `engine:<car id>` fits that car's engine.
const ENGINE: &str = "engine:";
/// The part free roam fits on every car it starts, so its endless tank is there to use.
const NITROUS: &str = "nitrous";

/// A teleport map press: `tp:<x>:<z>` in metres.
pub fn teleport_key(at: [f32; 2]) -> String {
    format!("tp:{}:{}", at[0], at[1])
}

fn parse_teleport(key: &str) -> Option<[f64; 2]> {
    let (x, z) = key.strip_prefix("tp:")?.split_once(':')?;
    Some([x.parse().ok()?, z.parse().ok()?])
}

/// What the teleport map needs to know: the level's width in metres (centred on the origin) and where the car is and points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeleportMap {
    pub size_m: f32,
    pub car: [f32; 2],
    pub heading: [f32; 2],
}

impl Game {
    /// Whether free roam is on (driving, or one of its pages up).
    pub fn roaming(&self) -> bool {
        self.systems.roam.is_some()
    }

    /// The pause menu's own rows: free roam's, a run's Quit run, or none.
    pub fn pause_model(&self) -> PauseModel {
        if self.roaming() {
            PauseModel { extras: [CHANGE_CAR, UPGRADES, TELEPORT, LEAVE].map(String::from).to_vec() }
        } else if self.systems.run.is_some() {
            PauseModel::run()
        } else {
            PauseModel::default()
        }
    }

    /// Every tick of free roam: the car takes no damage (whatever a hit took is given back before it can wreck the car)
    /// and the nitrous tank stays full.
    pub(crate) fn roam_tick(&mut self) {
        let d = &mut self.car.damage;
        d.repair();
        d.engine_temp = 0.0;
        self.systems.gave_up_seen = d.gave_up_count;
        let e = &mut self.car.drivetrain.engine;
        if e.config.has_nitrous() {
            e.nitrous_charge = e.config.nitrous_tank_seconds;
            e.nitrous_emptied = false;
        }
    }

    /// The car bare but for nitrous, mended.
    fn roam_fresh_car(&mut self) {
        self.run_strip_parts();
        if self.roam_part(NITROUS).is_none() {
            self.roam_cycle_part(NITROUS);
        }
        self.respawn_mend();
    }

    /// From the main menu: the car the player last drove, bare, where the menu had it parked.
    pub(super) fn roam_start(&mut self) {
        let id = fitting::car_id(self);
        self.systems.roam = Some(id.clone());
        if !id.is_empty() {
            fitting::switch_to(self, &id);
        }
        self.roam_fresh_car();
        self.run_goto(Screen::Roam);
    }

    /// Back to the main menu in the car free roam began with.
    pub(super) fn roam_leave(&mut self) {
        let Some(id) = self.systems.roam.take() else { return };
        if !id.is_empty() {
            fitting::switch_to(self, &id);
        }
        self.run_strip_parts();
        self.respawn_mend();
        self.run_scenic();
        self.run_goto(Screen::Main);
    }

    /// A press on a free-roam page, or one of its pause rows.
    pub(super) fn roam_key(&mut self, key: &str) {
        match (self.systems.run_screen, key) {
            (_, CHANGE_CAR) => self.run_goto(Screen::RoamCars),
            (_, UPGRADES) => self.run_goto(Screen::RoamParts),
            (_, TELEPORT) => self.run_goto(Screen::RoamMap),
            (_, LEAVE) => self.roam_leave(),
            (Screen::RoamCars | Screen::RoamParts | Screen::RoamMap, "back") => self.run_goto(Screen::Roam),
            (Screen::RoamCars, k) => {
                if let Some(id) = k.strip_prefix("car:").filter(|id| self.catalogue_ids().iter().any(|c| c == id)) {
                    let (id, p) = (id.to_string(), self.car_pos());
                    fitting::switch_to(self, &id);
                    self.roam_fresh_car();
                    // The new body is put down where the old one was, so it starts on the ground at rest.
                    self.place_car_on([p.x as f64, p.z as f64]);
                    self.run_goto(Screen::Roam);
                }
            }
            (Screen::RoamParts, CLEAR) => {
                self.profile.owned["engine_from"] = Value::Null;
                self.run_strip_parts();
                self.run_bump();
            }
            (Screen::RoamParts, k) if k.starts_with(ENGINE) => {
                let from = &k[ENGINE.len()..];
                if self.roam_engines().iter().any(|(car, _)| car == from) {
                    let on = self.profile.owned["engine_from"].as_str() == Some(from);
                    self.profile.owned["engine_from"] = if on { Value::Null } else { json!(from) };
                    fitting::apply(self);
                    self.run_bump();
                }
            }
            (Screen::RoamParts, k) => {
                if let Some(id) = k.strip_prefix("part:") {
                    let id = id.to_string();
                    self.roam_cycle_part(&id);
                    self.run_bump();
                }
            }
            (Screen::RoamMap, k) => {
                if let Some(p) = parse_teleport(k) {
                    self.respawn_mend();
                    self.place_car_on(p);
                    self.run_goto(Screen::Roam);
                }
            }
            _ => {}
        }
    }

    /// Part `id`'s state on the car: `None` off, else its level from 0 (0 for parts without levels).
    fn roam_part(&self, id: &str) -> Option<i64> {
        let parts = self.profile.owned["parts"].as_array()?;
        let p = parts.iter().find(|p| p["id"] == id && p["on"].as_bool().unwrap_or(true))?;
        Some(p["level"].as_f64().unwrap_or(0.0) as i64)
    }

    /// Every engine the driven car can swap to, one per engine, as (the first car with it, the engine's catalogue row).
    fn roam_engines(&self) -> Vec<(String, &config::Value)> {
        let engine_of = |id: &str| self.catalogue.cars.iter().find(|c| c.get("id").and_then(config::Value::as_str) == Some(id)).and_then(|c| c.get("engine")).and_then(config::Value::as_str).map(String::from);
        let stock = engine_of(&fitting::car_id(self));
        let mut seen = vec![];
        let mut out = vec![];
        for car in self.catalogue_ids() {
            let Some(e) = engine_of(&car).filter(|e| Some(e) != stock.as_ref() && !seen.contains(e)) else { continue };
            if let Some(row) = config::Catalogue::by_id(&self.catalogue.engines, &e) {
                seen.push(e);
                out.push((car, row));
            }
        }
        out
    }

    fn has_levels(id: &str) -> bool {
        !id.starts_with("tire:") && !id.starts_with("drivetrain:")
    }

    /// One press: off → level 1 → … → the top level → off; a tyre or drive kit goes on (taking its slot from another) or off.
    fn roam_cycle_part(&mut self, id: &str) {
        if !fitting::parts_for(&self.catalogue, &fitting::car_id(self)).iter().any(|p| p["id"] == id) {
            return;
        }
        let top = self.level_max().max(1) - 1;
        let next = match self.roam_part(id) {
            None => Some(0),
            Some(l) if Self::has_levels(id) && l < top => Some(l + 1),
            Some(_) => None,
        };
        let parts = self.profile.owned["parts"].as_array().cloned().unwrap_or_default();
        let at = parts.iter().position(|p| p["id"] == id);
        match (next, at) {
            (None, Some(i)) => {
                let mut parts = parts;
                parts.remove(i);
                self.profile.owned["parts"] = Value::Array(parts);
                fitting::apply(self);
            }
            (Some(level), Some(i)) if parts[i]["on"].as_bool().unwrap_or(true) => {
                self.profile.owned["parts"][i]["level"] = json!(level as f64);
                fitting::apply(self);
            }
            (Some(level), at) => {
                if let Some(i) = at {
                    let mut parts = parts;
                    parts.remove(i);
                    self.profile.owned["parts"] = Value::Array(parts);
                }
                // Joins switched on, which switches off whatever shared its slot (another tyre, another drive kit).
                fitting::got_part(self, id);
                if let Some(p) = self.profile.owned["parts"].as_array_mut().and_then(|a| a.iter_mut().find(|p| p["id"] == id)) {
                    p["level"] = json!(level as f64);
                }
                fitting::apply(self);
            }
            (None, None) => {}
        }
    }

    /// The free-roam screens' models; `None` while driving.
    pub(super) fn roam_page(&self, page: &mut RunPage) -> Option<()> {
        match self.systems.run_screen {
            Screen::Roam => return None,
            Screen::RoamCars => {
                page.title = "Change car".into();
                page.header = vec!["Any car, for free roam only".into()];
                let mut cars = self.catalogue_ids();
                cars.sort_by_key(|id| (self.car_class(id), self.car_price(id)));
                let now = fitting::car_id(self);
                page.entries = cars
                    .iter()
                    .map(|id| {
                        let mut e = Entry::new(&format!("car:{id}"), &self.car_name(id)).sub(&format!("Class {}", self.car_class(id))).car(id);
                        if *id == now {
                            e.extra = "Driving".into();
                        }
                        e
                    })
                    .collect();
                page.selected = cars.iter().position(|id| *id == now).unwrap_or(0);
            }
            Screen::RoamParts => {
                page.title = "Upgrades".into();
                page.header = vec!["Press to step a part's level; past the top it comes off".into()];
                let top = self.level_max().max(1);
                page.entries = fitting::parts_for(&self.catalogue, &fitting::car_id(self))
                    .iter()
                    .filter_map(|p| p["id"].as_str())
                    .map(|id| {
                        let (label, _) = fitting::part_label(&self.catalogue, id);
                        // What the part gives at the level the next press puts it on (or the one it is on, at the top).
                        let level = match self.roam_part(id) {
                            Some(l) if Self::has_levels(id) && l + 1 < top => l + 1,
                            Some(l) => l,
                            None => 0,
                        };
                        let owned = &self.profile.owned;
                        let gives = self.part_change(id, &fitting::without_part(owned, id), &fitting::with_part(owned, id, level as f64, level + 1));
                        let mut e = Entry::new(&format!("part:{id}"), &label).icon(&fitting::part_icon(&self.catalogue, id)).desc(&gives);
                        e.extra = match self.roam_part(id) {
                            None => "Off".into(),
                            Some(_) if !Self::has_levels(id) => "On".into(),
                            Some(l) => format!("Level {} of {top}", l + 1),
                        };
                        e
                    })
                    .chain(self.roam_engines().into_iter().map(|(car, row)| {
                        let text = |k: &str| row.get(k).and_then(config::Value::as_str).unwrap_or("").to_string();
                        let torque = row.get("peak_torque").and_then(config::Value::as_f64).unwrap_or(0.0);
                        let mut e = Entry::new(&format!("{ENGINE}{car}"), &format!("{} engine", text("name"))).icon("engine_swap").desc(&format!("From the {}, {torque:.0} Nm", self.car_name(&car)));
                        e.extra = if self.profile.owned["engine_from"].as_str() == Some(car.as_str()) { "On".into() } else { "Off".into() };
                        e
                    }))
                    .chain(std::iter::once(Entry::new(CLEAR, "Take all off").icon("reset_road")))
                    .collect();
            }
            Screen::RoamMap => {
                page.title = "Teleport".into();
                let t = &self.car.vehicle.transform;
                let fwd = t.basis.column(2);
                let size_m = self.streamer.as_ref().map_or(0.0, |s| s.terrain.bake.raw.size as f32);
                page.teleport = Some(TeleportMap { size_m, car: [t.origin.x, t.origin.z], heading: [-fwd.x, -fwd.z] });
                page.entries = vec![Entry::new("back", "Back")];
            }
            _ => return None,
        }
        page.back_key = Some("back".into());
        Some(())
    }
}
