//! The Multiplayer menu: create or join a lobby by its room code, or leave it.

use super::Screen;
use crate::pages::common::Entry;
use crate::pages::confirm::{Action, ConfirmSpec};
use crate::pages::join_code;
use crate::pages::run::RunPage;
use crate::world_systems::NetCmd;
use crate::Game;

/// The Multiplayer page, given the lobby's code and player count when in one.
pub fn multiplayer_page(lobby: Option<(&str, usize)>) -> RunPage {
    let mut page = RunPage { id: "Multiplayer".into(), title: "Multiplayer".into(), list: true, footer: vec![Entry::new("back", "Back")], back_key: Some("back".into()), ..Default::default() };
    match lobby {
        Some((code, n)) => {
            page.header = vec![format!("Lobby {code} · {n} player{}", if n == 1 { "" } else { "s" })];
            page.entries = vec![Entry::new("leave", "Leave lobby")];
        }
        None => {
            page.entries = vec![Entry::new("create", "Create a lobby").desc("Get a room code to give your friends"), Entry::new("join", "Join a lobby").desc("Type in a friend's room code")];
        }
    }
    page
}

impl Game {
    /// Once a join has gone through, the code page gives way to the Multiplayer page.
    fn mp_screen(&self) -> Screen {
        match self.systems.run_screen {
            Screen::JoinCode if self.systems.lobby.is_some() => Screen::Multiplayer,
            s => s,
        }
    }

    /// The Multiplayer and room-code pages.
    pub(crate) fn mp_page(&self, _screen: Screen) -> Option<RunPage> {
        let s = &self.systems;
        let mut page = match self.mp_screen() {
            Screen::Multiplayer => multiplayer_page(s.lobby.as_ref().map(|l| (l.code(), l.count()))),
            Screen::JoinCode => join_code::page(&s.join_code, s.join_cursor),
            _ => return None,
        };
        if let Some(p) = s.lobby_pending.as_ref().filter(|_| s.lobby.is_none() && s.lobby_error.is_none()) {
            page.header = vec![p.clone()];
            page.entries.retain(|e| e.key == "code");
            page.footer = vec![Entry::new("back", "Cancel")];
        }
        if let Some(e) = &s.lobby_error {
            page.confirm = Some(ConfirmSpec { title: "Multiplayer".into(), body: e.clone(), stats: Vec::new(), actions: vec![Action::new("OK", "run:mp_ok")], default_index: 0, back_index: 0 });
        }
        Some(page)
    }

    /// Handles a press on the Multiplayer menus (and the main screen's Multiplayer entry); false when the key isn't theirs.
    pub(crate) fn mp_key(&mut self, key: &str) -> bool {
        let in_lobby = self.systems.lobby.is_some();
        match (self.mp_screen(), key) {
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
            // While a join is under way the code can't change underneath it.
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
            (Screen::JoinCode, "join" | "code:ok") => {
                if let Some(code) = join_code::complete(&self.systems.join_code) {
                    self.systems.lobby_pending = Some(format!("Joining lobby {code}..."));
                    self.systems.net_cmd = Some(NetCmd::Join(code));
                    self.run_bump();
                }
            }
            (Screen::JoinCode, k) if k.starts_with("type:") => {
                (self.systems.join_code, self.systems.join_cursor) = join_code::typed(&self.systems.join_code, self.systems.join_cursor, &k["type:".len()..]);
                self.run_bump();
            }
            (Screen::JoinCode, "code:-" | "code:+") => {
                let c = &mut self.systems.join_cursor;
                *c = if key == "code:-" { c.saturating_sub(1) } else { (*c + 1).min(join_code::LEN - 1) };
                self.run_bump();
            }
            (Screen::JoinCode, "code:up" | "code:down") => {
                self.systems.join_code = join_code::step(&self.systems.join_code, self.systems.join_cursor, key == "code:up");
                self.run_bump();
            }
            _ => return false,
        }
        true
    }
}
