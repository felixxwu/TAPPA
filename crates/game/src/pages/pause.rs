//! The in-run pause menu: its card list, and the open/close/settings state machine behind Esc, Start and Back.

use super::common::{card_page, CardSpec, Entry, Page};
use ui::{NodeId, Tree};

/// Host rows beside the built-in ones: the level puts "Map", "Deliveries", "Garage", "Parts", "Tune car" after Resume.
#[derive(Clone, Debug, Default)]
pub struct PauseModel {
    pub after_resume: Vec<String>,
    pub extras: Vec<String>,
}

impl PauseModel {
    /// The level's pause menu: Map, Deliveries, Garage, Parts and Tune car after Resume.
    /// The pause menu during a rally run: Quit run beside the usual rows.
    pub fn run() -> PauseModel {
        PauseModel { after_resume: vec![], extras: vec!["Quit run".into()] }
    }

    /// The old free-roam pause menu.
    pub fn level() -> PauseModel {
        PauseModel { after_resume: ["Map", "Deliveries", "Garage", "Parts", "Tune car"].map(String::from).to_vec(), extras: vec![] }
    }
}

/// `PauseMenu.EXTRA_ICONS`: the card icon of a host row.
fn host_icon(label: &str) -> &'static str {
    match label {
        "Map" => "map",
        "Deliveries" => "generic",
        "Garage" => "car",
        "Parts" => "parts",
        "Tune car" => "tune",
        "Quit run" => "quit",
        _ => "generic",
    }
}

pub fn entries(m: &PauseModel) -> Vec<Entry> {
    let host = |l: &String| Entry::new(l, l).icon(host_icon(l));
    let mut e = vec![Entry::new("Resume", "Resume").icon("resume_run")];
    e.extend(m.after_resume.iter().map(host));
    e.push(Entry::new("Reset to road", "Reset to road").icon("reset_road"));
    e.push(Entry::new("Photo Mode", "Photo Mode").icon("photo"));
    e.extend(m.extras.iter().map(host));
    e.push(Entry::new("Settings", "Settings").icon("settings"));
    e
}

pub fn build(tree: &mut Tree, m: &PauseModel, selected: &str) -> Page {
    let entries = entries(m);
    let selected = entries.iter().position(|e| e.key == selected).unwrap_or(0);
    card_page(tree, &CardSpec { title: "Paused".into(), entries, selected, back_key: Some("Resume".into()), backdrop: true, ..Default::default() })
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree, &PauseModel::level(), "Resume").root
}

/// What the host must do after a press.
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
    /// The card to put the cursor on when the menu is shown again.
    pub return_card: String,
}

impl Pause {
    /// Armed only once the world has loaded; disarming never closes an open menu.
    pub fn set_armed(&mut self, on: bool) {
        self.armed = on;
    }

    /// The pause button is offered only while the menu is armed and closed.
    pub fn button_visible(&self) -> bool {
        self.armed && !self.open
    }

    /// Esc/Start toggle the menu; Back steps out of settings, else resumes. `modal_up` is a popup or the cloud cover.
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

    /// A card was activated.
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

    /// The host's page (map, garage, photo mode) closed: show the menu again on the card that opened it.
    pub fn returned(&mut self) {
        self.armed = true;
        self.open = true;
        self.in_settings = false;
    }
}
