//! The Multiplayer menu: create or join a lobby by its room code, or leave it.

use super::Screen;
use crate::pages::run::RunPage;
use crate::Game;

impl Game {
    /// The Multiplayer and room-code pages.
    pub(crate) fn mp_page(&self, _screen: Screen) -> Option<RunPage> {
        todo!()
    }

    /// Handles a press on the Multiplayer menus (and the main screen's Multiplayer entry); false when the key isn't theirs.
    pub(crate) fn mp_key(&mut self, _key: &str) -> bool {
        false
    }
}
