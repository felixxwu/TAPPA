//! The in-run pause menu: its list of rows and bottom bar, and the open/close/settings state machine behind Esc, Start and Back.

use super::common::{list_page, Entry, ListSpec, Page};
use crate::world_systems::run::game::RESTART_STAGE;
use ui::theme::Role;
use ui::{NodeId, Tree};

#[derive(Clone, Debug, Default)]
pub struct PauseModel {
    pub note: String,
    pub extras: Vec<String>,
    pub retries: i64,
    pub no_map: bool,
    pub narrow: bool,
}

impl PauseModel {
    pub fn run() -> PauseModel {
        PauseModel { extras: vec!["Quit run".into()], ..Default::default() }
    }
}

pub const CAR_MENU: &str = "Car";
pub const TUNE_CAR: &str = "Tune car";
pub const NARROW_BELOW: f32 = 680.0;
const CAR_ITEMS: [&str; 3] = [TUNE_CAR, "Change car", "Upgrades"];

fn row(key: &str) -> Entry {
    Entry::new(key, key)
}

pub fn has_car_menu(m: &PauseModel) -> bool {
    car_entries(m).len() > 1
}

pub fn entries(m: &PauseModel) -> Vec<Entry> {
    let mut e: Vec<Entry> = m.extras.iter().filter(|l| *l == RESTART_STAGE).map(|l| row(l).value(&format!("{} left", m.retries), Role::Gold)).collect();
    e.push(row("Reset to road"));
    if !m.no_map {
        e.push(row("Map"));
    }
    e.push(row(if has_car_menu(m) { CAR_MENU } else { TUNE_CAR }).opens());
    e.push(row("Photo Mode"));
    if m.narrow {
        e.push(row("Settings").opens());
    }
    e
}

pub fn leave_entry(m: &PauseModel) -> Option<Entry> {
    m.extras.iter().find(|l| *l != RESTART_STAGE && !CAR_ITEMS.contains(&l.as_str())).map(|l| row(l))
}

pub fn footer(m: &PauseModel) -> Vec<Entry> {
    let resume = Entry { main: true, ..row("Resume") };
    if m.narrow { vec![resume] } else { vec![row("Settings"), resume] }
}

pub fn car_entries(m: &PauseModel) -> Vec<Entry> {
    let mut e = vec![row(TUNE_CAR)];
    e.extend(m.extras.iter().filter(|l| CAR_ITEMS.contains(&l.as_str()) && *l != TUNE_CAR).map(|l| row(l)));
    e
}

pub fn build(tree: &mut Tree, m: &PauseModel, selected: &str) -> Page {
    let header = Some(m.note.clone()).filter(|n| !n.is_empty()).map(|n| (n, Role::Muted)).into_iter().collect();
    let known = entries(m).iter().chain(&footer(m)).chain(&leave_entry(m)).any(|e| e.key == selected);
    let focus = Some(if known { selected } else { "Resume" }.to_string());
    list_page(tree, &ListSpec { title: "Paused".into(), header, rows: entries(m), footer: footer(m), leave: leave_entry(m), focus, back_key: Some("Resume".into()), stack_footer: true, ..Default::default() })
}

pub fn build_car(tree: &mut Tree, m: &PauseModel, selected: &str) -> Page {
    let entries = car_entries(m);
    let selected = entries.iter().position(|e| e.key == selected).unwrap_or(0);
    list_page(tree, &ListSpec { title: "Car".into(), rows: entries, selected, footer: vec![Entry::new(CAR_MENU, "< Back")], back_key: Some(CAR_MENU.into()), ..Default::default() })
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree, &PauseModel { narrow: true, ..PauseModel::run() }, "Resume").root
}

#[derive(Clone, Debug, PartialEq)]
pub enum PauseEffect {
    None,
    Open,
    Resume,
    ShowSettings,
    LeaveSettings,
    ResetToRoad,
    PhotoMode,
    Extra(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PauseInput {
    Pause,
    Cancel,
}

#[derive(Default)]
pub struct Pause {
    pub armed: bool,
    pub open: bool,
    pub in_settings: bool,
    pub return_card: String,
}

impl Pause {
    pub fn set_armed(&mut self, on: bool) {
        self.armed = on;
    }

    pub fn button_visible(&self) -> bool {
        self.armed && !self.open
    }

    pub fn input(&mut self, i: PauseInput, modal_up: bool) -> PauseEffect {
        if !self.armed || modal_up {
            return PauseEffect::None;
        }
        if self.open && self.in_settings && i == PauseInput::Cancel {
            return self.leave_settings();
        }
        match (i, self.open) {
            (PauseInput::Pause, false) => self.open_menu(),
            (PauseInput::Pause, true) | (PauseInput::Cancel, true) => self.resume(),
            _ => PauseEffect::None,
        }
    }

    pub fn open_menu(&mut self) -> PauseEffect {
        if !self.armed {
            return PauseEffect::None;
        }
        self.open = true;
        self.in_settings = false;
        self.return_card = "Resume".into();
        PauseEffect::Open
    }

    pub fn resume(&mut self) -> PauseEffect {
        self.open = false;
        self.in_settings = false;
        PauseEffect::Resume
    }

    pub fn leave_settings(&mut self) -> PauseEffect {
        self.in_settings = false;
        self.return_card = "Settings".into();
        PauseEffect::LeaveSettings
    }

    pub fn pick(&mut self, key: &str) -> PauseEffect {
        match key {
            "Resume" => self.resume(),
            "Reset to road" => {
                self.resume();
                PauseEffect::ResetToRoad
            }
            "Photo Mode" => {
                self.armed = false;
                self.open = false;
                self.return_card = key.into();
                PauseEffect::PhotoMode
            }
            "Tune car" | "Car" => PauseEffect::None,
            "Settings" => {
                self.in_settings = true;
                PauseEffect::ShowSettings
            }
            other => {
                self.armed = false;
                self.open = false;
                self.return_card = other.into();
                PauseEffect::Extra(other.into())
            }
        }
    }

    pub fn returned(&mut self) {
        self.armed = true;
        self.open = true;
        self.in_settings = false;
    }
}
