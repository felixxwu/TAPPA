//! Watching another player's car once this player's stage is over.

use crate::camera::View;
use crate::Game;

impl Game {
    /// The chase camera on the player being watched; `None` when not spectating.
    pub(crate) fn spectate_view(&self) -> Option<View> {
        None
    }

    /// Switches to the next (`dir` 1) or previous (-1) player still driving.
    pub fn spectate_step(&mut self, _dir: i32) {
        todo!()
    }
}
