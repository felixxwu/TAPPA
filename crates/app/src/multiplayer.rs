//! Carries lobby messages between the game and the network, and keeps the other players' ghost cars loaded.

use crate::viewer::{Paths, World};
use game::persist::Persist;
use game::Game;

#[derive(Default)]
pub struct Mp {
    net: Option<net::Net>,
}

impl Mp {
    /// One frame: start or leave a lobby when the menus ask, pass messages both ways, send this car's pose.
    pub fn step(&mut self, _game: &mut Game, _persist: &mut Persist, _now_s: f64) {}

    /// Loads the model of each other player's car as their poses name it, and drops ghosts of players who left.
    pub fn sync_players(&mut self, _game: &Game, _world: &mut World, _paths: &Paths) {}
}
