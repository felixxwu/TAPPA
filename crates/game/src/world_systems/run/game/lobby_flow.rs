//! A rally run played in a lobby: the host's pick, everyone's car, synced starts, and stage results decided together.

use super::super::lobby::Msg;
use super::super::Run;
use super::Screen;
use crate::pages::run::RunPage;
use crate::Game;

impl Game {
    /// The invite, waiting-for-cars and spectating pages.
    pub(crate) fn lobby_page(&self, _screen: Screen) -> Option<RunPage> {
        todo!()
    }

    /// Handles a press that means something different in a lobby; false when it should go the single-player way.
    pub(crate) fn lobby_key(&mut self, _key: &str) -> bool {
        false
    }

    /// In a lobby, a stage that just ended is reported and waits for the others; true when it did (so nothing is paid yet).
    pub(crate) fn lobby_report(&mut self, _run: &mut Run) -> bool {
        false
    }

    /// The lowest player level in the lobby, which decides the rallies it can race; `None` alone.
    pub(crate) fn lobby_min_level(&self) -> Option<i64> {
        self.systems.lobby.as_ref().map(|l| l.min_level())
    }

    /// Each game tick: runs the lobby's clock (the 30 s wait) and acts on what it decides.
    pub(crate) fn lobby_tick(&mut self) {}

    pub fn lobby_receive(&mut self, _from: &str, _msg: Msg) {
        todo!()
    }

    pub fn lobby_joined(&mut self, _peer: &str) {
        todo!()
    }

    pub fn lobby_left(&mut self, _peer: &str) {
        todo!()
    }
}
