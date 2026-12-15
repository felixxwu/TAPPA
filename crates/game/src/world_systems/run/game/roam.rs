//! Free roam: the main menu's sandbox, where the player drives anywhere with no stage.

use super::{Entry, Row, RunPage, Screen};
use crate::fitting;
use crate::pages::pause::PauseModel;
use crate::Game;
use serde_json::{json, Value};
use ui::theme::Role;

pub const CHANGE_CAR: &str = "Change car";
pub const UPGRADES: &str = "Upgrades";
pub const TELEPORT: &str = "Teleport";
pub const LEAVE: &str = "Leave free roam";
const CLEAR: &str = "clear";
const ENGINE: &str = "engine:";
pub const ROAM_KEY: &str = "roam_saved";

pub fn teleport_key(at: [f32; 2]) -> String {
    format!("tp:{}:{}", at[0], at[1])
}

fn parse_teleport(key: &str) -> Option<[f64; 2]> {
    let (x, z) = key.strip_prefix("tp:")?.split_once(':')?;
    Some([x.parse().ok()?, z.parse().ok()?])
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeleportMap {
    pub size_m: f32,
    pub car: [f32; 2],
    pub heading: [f32; 2],
}

impl Game {
    pub fn roaming(&self) -> bool {
        self.systems.roam.is_some()
    }

    pub fn pause_model(&self) -> PauseModel {
        if self.roaming() {
            PauseModel { extras: [CHANGE_CAR, UPGRADES, TELEPORT, LEAVE].map(String::from).to_vec() }
        } else if self.systems.run.is_some() {
            let mut m = PauseModel::run();
            if self.systems.lobby.as_ref().is_some_and(|l| !l.is_host()) {
                m.extras.clear();
            }
            m
        } else {
            PauseModel::default()
        }
    }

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

    fn roam_fresh_car(&mut self) {
        self.run_strip_parts();
        self.respawn_mend();
    }

    pub(super) fn roam_start(&mut self) {
        let id = fitting::car_id(self);
        self.systems.roam = Some(id.clone());
        if !id.is_empty() {
            fitting::switch_to(self, &id);
        }
        self.roam_fresh_car();
        self.roam_restore();
        self.run_goto(Screen::Roam);
    }

    pub fn roam_save(&mut self) {
        if !self.roaming() {
            return;
        }
        let t = &self.car.vehicle.transform;
        let (o, z) = (t.origin, t.basis.column(2));
        let level = self.config.get("level_path").and_then(config::Value::as_str).unwrap_or("").to_string();
        let saved = json!({"active": true, "level": level, "owned": self.profile.owned, "x": o.x, "z": o.z, "yaw": z.x.atan2(z.z)});
        if self.profile.get_setting(ROAM_KEY) != Some(&saved) {
            self.profile.set_setting(ROAM_KEY, saved, 0.0);
        }
    }

    fn roam_restore(&mut self) {
        let Some(saved) = self.profile.get_setting(ROAM_KEY).cloned() else { return };
        let owned = saved["owned"].clone();
        let Some(car) = owned["model_id"].as_str().filter(|m| self.catalogue_ids().iter().any(|c| c == m)).map(String::from) else { return };
        fitting::switch_to(self, &car);
        self.profile.owned = owned;
        fitting::apply(self);
        let level = self.config.get("level_path").and_then(config::Value::as_str).unwrap_or("");
        if let (true, Some(x), Some(z), Some(yaw)) = (saved["level"] == level, saved["x"].as_f64(), saved["z"].as_f64(), saved["yaw"].as_f64()) {
            self.place_car_at(x, z, yaw as f32);
        }
    }

    pub(super) fn roam_resume_on_boot(&mut self) {
        if !self.replaying() && self.profile.get_setting(ROAM_KEY).is_some_and(|s| s["active"] == true) {
            self.roam_start();
        }
    }

    pub(super) fn roam_leave(&mut self) {
        self.roam_save();
        let Some(id) = self.systems.roam.take() else { return };
        if let Some(mut saved) = self.profile.get_setting(ROAM_KEY).cloned() {
            saved["active"] = json!(false);
            self.profile.set_setting(ROAM_KEY, saved, 0.0);
        }
        if !id.is_empty() {
            fitting::switch_to(self, &id);
        }
        self.run_strip_parts();
        self.respawn_mend();
        self.run_scenic();
        self.run_goto(Screen::Main);
    }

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
                if let Some((id, way)) = k.strip_prefix("part:").and_then(|k| k.rsplit_once(':')) {
                    let (id, up) = (id.to_string(), way == "+");
                    self.roam_step_part(&id, up);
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

    fn roam_levels(&self, id: &str) -> std::ops::RangeInclusive<i64> {
        if fitting::is_system(&self.catalogue, id) {
            1..=fitting::max_level(&self.catalogue, id, self.level_max())
        } else {
            0..=1
        }
    }

    fn roam_parts(&self) -> Vec<String> {
        fitting::systems(&self.catalogue).into_iter().chain(fitting::shop_parts(&self.catalogue, &fitting::car_id(self))).collect()
    }

    fn roam_level(&self, id: &str) -> i64 {
        fitting::level_on(&self.profile.owned, id).unwrap_or(*self.roam_levels(id).start())
    }

    fn roam_step_part(&mut self, id: &str, up: bool) {
        if !self.roam_parts().iter().any(|p| p == id) {
            return;
        }
        let (range, now) = (self.roam_levels(id), self.roam_level(id));
        let (lo, hi) = (*range.start(), *range.end());
        let next = if up { if now >= hi { lo } else { now + 1 } } else if now <= lo { hi } else { now - 1 };
        self.profile.owned = if next == 0 { fitting::without_part(&self.profile.owned, id) } else { fitting::with_part(&self.profile.owned, id, next) };
        fitting::apply(self);
    }

    pub(super) fn roam_page(&self, page: &mut RunPage) -> Option<()> {
        match self.systems.run_screen {
            Screen::Roam => return None,
            Screen::RoamCars => {
                page.title = "Change car".into();
                page.header = vec!["Any car, for free roam only".into()];
                let mut cars = self.catalogue_ids();
                cars.sort_by_key(|id| self.car_price(id));
                let now = fitting::car_id(self);
                page.entries = cars
                    .iter()
                    .map(|id| {
                        let mut e = Entry::new(&format!("car:{id}"), &self.car_name(id)).car(id);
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
                page.header = vec!["Sandbox: any part, any level".into()];
                page.list = true;
                page.entries = self
                    .roam_parts()
                    .iter()
                    .map(|id| {
                        let (label, blurb) = fitting::part_label(&self.catalogue, id);
                        let level = self.roam_level(id);
                        let value = match level {
                            0 => "Off".to_string(),
                            _ if !fitting::is_system(&self.catalogue, id) => "On".to_string(),
                            l => format!("Level {l}"),
                        };
                        Entry::new(&format!("part:{id}"), &label).desc(&blurb).value(&value, if level == 0 { Role::Dim } else if value.starts_with("Level") { Role::Level } else { Role::Gold }).kind(Row::Step)
                    })
                    .chain(self.roam_engines().into_iter().map(|(car, row)| {
                        let text = |k: &str| row.get(k).and_then(config::Value::as_str).unwrap_or("").to_string();
                        let torque = row.get("peak_torque").and_then(config::Value::as_f64).unwrap_or(0.0);
                        let on = self.profile.owned["engine_from"].as_str() == Some(car.as_str());
                        Entry::new(&format!("{ENGINE}{car}"), &format!("{} engine", text("name")))
                            .desc(&format!("From the {}, {} Nm", self.car_name(&car), ui::number::grouped(torque.round() as i64)))
                            .value(if on { "On" } else { "Off" }, if on { Role::Gold } else { Role::Dim })
                    }))
                    .chain(std::iter::once(Entry::new(CLEAR, "Take all off")))
                    .collect();
                page.footer = vec![Entry::new("back", "Back")];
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
