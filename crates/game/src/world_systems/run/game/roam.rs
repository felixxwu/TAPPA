//! Free roam: the main menu's sandbox, where the player drives anywhere with no stage.

use super::{group_entry, points, Entry, Row, RunPage, Screen, GROUP_KEY};
use crate::fitting;
use crate::pages::pause::PauseModel;
use crate::tick::TICK_DT;
use crate::Game;
use serde_json::json;
use ui::theme::Role;

pub const CHANGE_CAR: &str = "Change car";
pub const UPGRADES: &str = "Upgrades";
pub const LEAVE: &str = "Leave free roam";
pub const ROAM_MIN_HP: f64 = 1.0;
const CLEAR: &str = "clear";
const ENGINE: &str = "engine:";
const ENGINE_SWAPS: &str = "Engine swaps";
pub const ROAM_KEY: &str = "roam_saved";

impl Game {
    pub fn teleport_to(&mut self, at: [f32; 2]) {
        if self.roaming() {
            self.respawn_mend();
        }
        self.place_car_on_road(at);
    }

    pub fn can_open_map(&self) -> bool {
        self.systems.run.is_none()
    }

    pub fn roaming(&self) -> bool {
        self.systems.roam.is_some()
    }

    pub fn pause_model(&self) -> PauseModel {
        if self.roaming() {
            PauseModel { extras: [CHANGE_CAR, UPGRADES, LEAVE].map(String::from).to_vec(), no_map: !self.can_open_map(), ..Default::default() }
        } else if let Some(run) = &self.systems.run {
            let mut m = PauseModel::run();
            m.no_map = !self.can_open_map();
            m.note = format!("Stage {} of {}", run.k + 1, run.params.stages);
            if self.systems.run_screen == super::Screen::Stage && self.systems.lobby.is_none() && run.can_restart() {
                m.extras.insert(0, super::RESTART_STAGE.into());
                m.retries = run.retries_left;
            }
            if !self.can_quit_run() {
                m.extras.clear();
            }
            m
        } else {
            PauseModel::default()
        }
    }

    pub(crate) fn roam_tick(&mut self) {
        let heal = self.config.f64("free_roam_heal_hp_per_s") * TICK_DT;
        let physics::car::Car { damage: d, dcfg, .. } = &mut self.car;
        d.heal(heal, dcfg);
        if d.hp >= d.max_hp {
            d.cooling_broken = false;
        }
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
        fitting::drive(self, owned);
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
            (_, UPGRADES) => {
                self.reset_part_group();
                self.run_goto(Screen::RoamParts);
            }
            (_, LEAVE) => self.roam_leave(),
            (Screen::RoamParts, "back") if self.close_part_group() => {}
            (Screen::RoamCars | Screen::RoamParts, "back") => self.run_goto(Screen::Roam),
            (Screen::RoamCars, k) if k.strip_prefix("car:") == Some(fitting::car_id(self).as_str()) => self.run_goto(Screen::Roam),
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
                self.run_strip_parts();
                self.run_bump();
            }
            (Screen::RoamParts, k) if k.starts_with(GROUP_KEY) => {
                self.systems.part_group = Some(k[GROUP_KEY.len()..].to_string());
                self.run_bump();
            }
            (Screen::RoamParts, k) if k.starts_with(ENGINE) => {
                let from = &k[ENGINE.len()..];
                if self.roam_engines().iter().any(|(car, _)| car == from) {
                    let (owned, part) = (&self.profile.owned, fitting::swap_part(from));
                    let on = fitting::swap_donor(owned) == Some(from);
                    self.profile.owned = if on { fitting::without_part(owned, &part) } else { fitting::with_part(owned, &part, 1) };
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

    pub fn roam_gain(&self, id: &str) -> Option<i64> {
        let (owned, lowest, level) = (&self.profile.owned, *self.roam_levels(id).start(), self.roam_level(id));
        let at = |level: i64| self.perf_of(&if level == 0 { fitting::without_part(owned, id) } else { fitting::with_part(owned, id, level) });
        Some(if level > lowest { at(level)? - at(lowest)? } else { at(lowest + 1)? - self.perf_of(owned)? })
    }

    fn roam_part_row(&self, id: &str) -> Entry {
        let label = fitting::shop_label(&self.catalogue, id).0;
        let (value, role) = match self.roam_level(id) {
            0 => ("Off".to_string(), Role::Dim),
            _ if !fitting::is_system(&self.catalogue, id) => ("On".to_string(), Role::Gold),
            l if l >= *self.roam_levels(id).end() => ("Max".to_string(), Role::Accent),
            l => (format!("Level {}", l - 1), Role::Accent),
        };
        Entry::new(&format!("part:{id}"), &label).perf(&points(self.roam_gain(id))).value(&value, role).kind(Row::Step)
    }

    fn roam_engine_rows(&self) -> Vec<Entry> {
        self.roam_engines()
            .into_iter()
            .map(|(car, row)| {
                let name = row.get("name").and_then(config::Value::as_str).unwrap_or("");
                let torque = row.get("peak_torque").and_then(config::Value::as_f64).unwrap_or(0.0);
                let on = fitting::swap_donor(&self.profile.owned) == Some(car.as_str());
                Entry::new(&format!("{ENGINE}{car}"), &format!("{name} engine"))
                    .desc(&format!("From the {}, {} Nm", self.car_name(&car), ui::number::grouped(torque.round() as i64)))
                    .value(if on { "On" } else { "Off" }, if on { Role::Gold } else { Role::Dim })
            })
            .collect()
    }

    pub(super) fn roam_page(&self, page: &mut RunPage) -> Option<()> {
        match self.systems.run_screen {
            Screen::Roam => return None,
            Screen::RoamCars => {
                page.title = "Change car".into();
                page.header = vec!["Any car, for free roam only".into()];
                let mut cars = self.catalogue_ids();
                cars.sort_by_cached_key(|id| (self.stock_pi(id), id.clone()));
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
                page.footer = vec![Entry::new("back", "Back")];
            }
            Screen::RoamParts => {
                page.list = true;
                page.footer = vec![Entry::new("back", "Back")];
                let groups = fitting::groups(&self.catalogue, &self.roam_parts());
                if let Some(name) = &self.systems.part_group {
                    page.id = format!("{}:{name}", page.id);
                    page.title = if name == ENGINE_SWAPS { name.clone() } else { format!("{name} upgrades") };
                    page.entries = if name == ENGINE_SWAPS { self.roam_engine_rows() } else { groups.iter().filter(|g| g.name == *name).flat_map(|g| &g.parts).map(|id| self.roam_part_row(id)).collect() };
                } else {
                    page.title = "Upgrades".into();
                    page.header = vec!["Sandbox: any part, any level".into()];
                    page.entries = groups
                        .iter()
                        .map(|g| match g.parts.iter().filter(|id| self.roam_level(id) > *self.roam_levels(id).start()).count() {
                            0 => group_entry(g),
                            n => group_entry(g).value(&format!("{n} fitted"), Role::Gold),
                        })
                        .collect();
                    if !self.roam_engines().is_empty() {
                        let e = Entry::new(&format!("{GROUP_KEY}{ENGINE_SWAPS}"), ENGINE_SWAPS);
                        page.entries.push(if fitting::swap_donor(&self.profile.owned).is_some() { e.value("1 fitted", Role::Gold) } else { e });
                    }
                    page.entries.push(Entry::new(CLEAR, "Take all off"));
                    page.selected = page.entries.iter().position(|e| e.key == self.systems.part_cursor).unwrap_or(0);
                }
            }
            _ => return None,
        }
        page.back_key = Some("back".into());
        Some(())
    }
}
