//! The Multiplayer menu: create or join a lobby by its room code, or leave it.

use super::Screen;
use crate::pages::common::Entry;
use crate::pages::confirm::{Action, ConfirmSpec};
use crate::pages::join_code;
use crate::pages::run::RunPage;
use crate::world_systems::run::lobby::MAX_LOCAL_PLAYERS;
use crate::world_systems::NetCmd;
use crate::Game;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum KeyboardShare {
    #[default]
    Unavailable,
    Offered,
    Shared,
}

const HALVES: [&str; 2] = [
    "Left: WASD drive, Space handbrake, Shift nitrous, Esc pause",
    "Right: Arrows drive, / handbrake, . nitrous, Backspace pause",
];

pub struct Seats {
    pub can_add: bool,
    pub slots: Vec<String>,
    pub joining: bool,
    pub keyboard: KeyboardShare,
}

pub fn multiplayer_page(lobby: Option<(&str, usize)>, seats: &Seats) -> RunPage {
    let mut page = RunPage { id: "Multiplayer".into(), title: "Multiplayer".into(), list: true, footer: vec![Entry::new("back", "Back")], back_key: Some("back".into()), ..Default::default() };
    match lobby {
        Some((code, n)) => {
            page.header = vec![format!("Lobby {code} · {n} player{}", if n == 1 { "" } else { "s" })];
            page.entries = Vec::new();
            if seats.can_add {
                page.entries.push(Entry::new("local", "Local split screen").desc("Share this screen: up to 4 on controllers and keyboard"));
            }
            page.entries.push(Entry::new("leave", "Leave lobby"));
        }
        None => {
            page.entries = vec![Entry::new("create", "Create a lobby").desc("Get a room code to give your friends"), Entry::new("join", "Join a lobby")];
        }
    }
    if seats.joining {
        page.title = "Local split screen".into();
        let empty = |i: usize| match seats.keyboard {
            KeyboardShare::Unavailable => "Press A or Enter to join",
            KeyboardShare::Offered if i == seats.slots.len() => "Press A to join or E to share the keyboard",
            KeyboardShare::Offered | KeyboardShare::Shared => "Press A to join",
        };
        page.header = (0..MAX_LOCAL_PLAYERS).map(|i| format!("Slot {} · {}", i + 1, seats.slots.get(i).map_or(empty(i), |d| d.as_str()))).collect();
        if seats.keyboard == KeyboardShare::Shared {
            page.header.extend(HALVES.map(String::from));
        }
        page.entries = if seats.slots.is_empty() { Vec::new() } else { vec![Entry::new("local_remove", "Remove last player")] };
        page.footer = vec![Entry::new("back", "Done")];
    }
    page
}

impl Game {
    fn mp_screen(&self) -> Screen {
        match self.systems.run_screen {
            Screen::JoinCode if self.systems.lobby.is_some() => Screen::Multiplayer,
            s => s,
        }
    }

    pub(crate) fn mp_page(&self, _screen: Screen) -> Option<RunPage> {
        let s = &self.systems;
        let screen = self.mp_screen();
        let mut page = match screen {
            Screen::Multiplayer => multiplayer_page(s.lobby.as_ref().map(|l| (l.code(), l.count())), &Seats { can_add: s.can_split && s.lobby.as_ref().is_none_or(|l| l.is_host()), slots: s.local_slots.clone(), joining: s.local_join, keyboard: s.keyboard_share }),
            Screen::JoinCode => join_code::page(&s.join_code, s.join_cursor),
            _ => return None,
        };
        if screen == Screen::Multiplayer {
            page.id = match (s.lobby.is_some(), s.local_join) {
                (true, true) => "Multiplayer:local".into(),
                (true, false) => "Multiplayer:lobby".into(),
                _ => page.id.clone(),
            };
        }
        if let Some(p) = s.lobby_pending.as_ref().filter(|_| s.lobby.is_none() && s.lobby_error.is_none()) {
            page.header = vec![p.clone()];
            page.keypad.clear();
            page.footer = vec![Entry::new("back", "Cancel")];
        }
        if let Some(e) = &s.lobby_error {
            page.confirm = Some(ConfirmSpec { title: "Multiplayer".into(), body: e.clone(), stats: Vec::new(), actions: vec![Action::new("OK", "run:mp_ok")], default_index: 0, back_index: 0 });
        }
        Some(page)
    }

    pub(crate) fn mp_key(&mut self, key: &str) -> bool {
        let in_lobby = self.systems.lobby.is_some();
        match (self.mp_screen(), key) {
            (Screen::Multiplayer, "back") if self.systems.local_join => {
                self.systems.local_join = false;
                self.run_bump();
            }
            (Screen::Multiplayer, "local") if in_lobby && self.systems.can_split && self.systems.lobby.as_ref().is_some_and(|l| l.is_host()) => {
                self.systems.local_join = true;
                self.run_bump();
            }
            (Screen::Multiplayer, "local_remove") if !self.systems.local_slots.is_empty() => {
                self.systems.local_remove = true;
                self.run_bump();
            }
            (Screen::Multiplayer | Screen::JoinCode, "back") if self.systems.lobby_pending.is_some() && !in_lobby => {
                self.systems.lobby_pending = None;
                self.systems.net_cmd = Some(NetCmd::Leave);
                self.run_bump();
            }
            (Screen::Main, "mp") | (Screen::JoinCode, "back") => self.run_goto(Screen::Multiplayer),
            (Screen::Multiplayer | Screen::JoinCode, "run:mp_ok") => {
                self.systems.lobby_error = None;
                self.systems.lobby_pending = None;
                self.run_goto(Screen::Multiplayer);
            }
            (Screen::JoinCode, _) if self.systems.lobby_pending.is_some() && !in_lobby => {}
            (Screen::Multiplayer, "back") => self.run_goto(Screen::Main),
            (Screen::Multiplayer, "create") if !in_lobby && self.systems.lobby_pending.is_none() => {
                self.systems.net_cmd = Some(NetCmd::Create);
                self.systems.lobby_pending = Some("Creating a lobby...".into());
                self.run_bump();
            }
            (Screen::Multiplayer, "join") if !in_lobby => {
                self.systems.join_code.clear();
                self.systems.join_cursor = 0;
                self.run_goto(Screen::JoinCode);
            }
            (Screen::Multiplayer, "leave") => {
                if let Some(mut l) = self.systems.lobby.take() {
                    let out = l.leave();
                    self.systems.net_out.extend(out);
                }
                self.systems.net_cmd = Some(NetCmd::Leave);
                self.run_bump();
            }
            (Screen::JoinCode, "join") => match join_code::complete(&self.systems.join_code) {
                Some(code) => {
                    self.systems.lobby_pending = Some(format!("Joining lobby {code}..."));
                    self.systems.net_cmd = Some(NetCmd::Join(code));
                    self.run_bump();
                }
                None => {
                    if let Some(gap) = join_code::first_gap(&self.systems.join_code) {
                        self.systems.join_cursor = gap;
                        self.run_bump();
                    }
                }
            },
            (Screen::JoinCode, k) if k.starts_with("type:") => {
                (self.systems.join_code, self.systems.join_cursor) = join_code::typed(&self.systems.join_code, self.systems.join_cursor, &k["type:".len()..]);
                self.run_bump();
            }
            _ => return false,
        }
        true
    }
}
