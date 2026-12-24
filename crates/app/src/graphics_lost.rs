//! What the player is told when the browser takes the graphics device away: what was kept, what was lost, and to reload.

use game::world_systems::run::Phase;
use game::Game;

pub fn message(game: Option<&Game>) -> String {
    let mut parts = vec!["The browser stopped the game's graphics, which can happen when the device is short of memory."];
    if let Some(g) = game {
        parts.push(if g.profile.save_failing { "Your latest progress could not be saved." } else { "Your progress is saved." });
        if g.systems.run.as_ref().is_some_and(|r| !matches!(r.phase, Phase::Over(_) | Phase::Victory)) {
            parts.push("The rally you were in has ended.");
        }
        if let Some(lobby) = &g.systems.lobby {
            parts.push(if lobby.is_host() { "Your lobby is closed." } else { "You have left the lobby." });
        }
    }
    parts.push("Reload to play again.");
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::test_game;
    use game::world_systems::run::{lobby::Lobby, Params, Run};

    fn driving_game() -> Game {
        let mut g = test_game();
        g.systems.run = Some(Run::new("car", "rival", 1.0, 1, Params::from_config(&config::Config::defaults())));
        g
    }

    #[test]
    fn before_the_game_has_loaded_nothing_is_said_about_progress() {
        let text = message(None);
        assert!(!text.contains("progress"), "{text}");
        assert!(text.ends_with("Reload to play again."), "{text}");
    }

    #[test]
    fn a_failed_save_is_never_called_saved() {
        let mut g = test_game();
        assert!(message(Some(&g)).contains("Your progress is saved."));
        g.profile.save_failing = true;
        let text = message(Some(&g));
        assert!(text.contains("could not be saved") && !text.contains("is saved"), "{text}");
    }

    #[test]
    fn only_a_rally_still_being_driven_is_reported_as_ended() {
        let mut g = driving_game();
        assert!(message(Some(&g)).contains("rally you were in has ended"));
        g.systems.run.as_mut().unwrap().phase = Phase::Victory;
        assert!(!message(Some(&g)).contains("rally"));
        assert!(!message(Some(&test_game())).contains("rally"));
    }

    #[test]
    fn a_host_closes_the_lobby_and_a_guest_leaves_it() {
        let mut g = test_game();
        g.systems.lobby = Some(Lobby::host("ABCD", "me"));
        assert!(message(Some(&g)).contains("Your lobby is closed."));
        g.systems.lobby = Some(Lobby::guest("ABCD", "me", "them"));
        assert!(message(Some(&g)).contains("You have left the lobby."));
    }
}
