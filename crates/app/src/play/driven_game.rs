//! The game together with the input that drives it: the player's, or a recorded file's, tick by tick.

use crate::game_loop::Sim;
use game::tick::TickInput;
use game::Game;

const LOG_TICKS: usize = 36_000;

pub struct Play {
    pub(crate) game: Game,
    pub(crate) input: TickInput,
    pub(super) log: Vec<TickInput>,
    pub(super) replay: Vec<TickInput>,
    pub(crate) alpha: f64,
}

impl Play {
    pub(crate) fn new(game: Game) -> Play {
        Play { game, input: TickInput::default(), log: Vec::new(), replay: Vec::new(), alpha: 1.0 }
    }

    pub(crate) fn take_input(&mut self, input: TickInput) {
        let unread_taps = self.input.0[10] as u32;
        self.input = neutral_while_paused(self.game.menu_up, input);
        if !self.game.menu_up {
            self.input.0[10] = (unread_taps | input.0[10] as u32) as f32;
        }
    }
}

impl Sim for Play {
    fn paused(&self) -> bool {
        self.game.paused
    }
    fn step(&mut self) -> bool {
        if let Some(t) = self.replay.get(self.game.tick_no as usize) {
            self.input = *t;
        }
        self.game.tick(&self.input);
        if self.log.len() >= LOG_TICKS {
            self.log.drain(..LOG_TICKS / 2);
        }
        self.log.push(self.input);
        self.input.0[10] = 0.0;
        true
    }
    fn tick_no(&self) -> usize {
        self.game.tick_no as usize
    }
    fn set_alpha(&mut self, alpha: f64) {
        self.alpha = alpha;
    }
    fn game(&self) -> Option<&Game> {
        Some(&self.game)
    }
}

fn neutral_while_paused(paused: bool, input: TickInput) -> TickInput {
    if paused { TickInput::default() } else { input }
}

pub(super) fn load_replay(path: &str) -> Result<Vec<TickInput>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    text.lines()
        .enumerate()
        .map(|(i, l)| {
            let mut t = TickInput::default();
            let values: Vec<&str> = l.split_whitespace().collect();
            if values.len() != t.0.len() {
                return Err(format!("{path}: line {}: expected {} numbers, found {}", i + 1, t.0.len(), values.len()));
            }
            for (slot, v) in t.0.iter_mut().zip(values) {
                *slot = v.parse().map_err(|_| format!("{path}: line {}: not a number: {v}", i + 1))?;
            }
            Ok(t)
        })
        .collect()
}

#[cfg(test)]
mod replay_tests {
    use super::*;
    use crate::play::test_game;

    #[test]
    fn a_missing_inputs_file_is_reported_by_its_path() {
        let err = load_replay("no-such-inputs-file.txt").unwrap_err();
        assert!(err.starts_with("no-such-inputs-file.txt:"), "{err}");
    }

    #[test]
    fn each_line_fills_the_input_slots_in_order() {
        let path = std::env::temp_dir().join(format!("replay-inputs-{}.txt", std::process::id()));
        std::fs::write(&path, "1 0.5 0 0 0 0 0 0 0 0 0\n0 0.25 0 0 0 0 0 0 0 0 0\n").unwrap();
        let frames = load_replay(path.to_str().unwrap());
        std::fs::remove_file(&path).ok();
        let frames = frames.unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].0[0], 1.0);
        assert_eq!(frames[0].0[1], 0.5);
        assert_eq!(frames[1].0[1], 0.25);
    }

    #[test]
    fn an_inputs_file_replaces_the_live_input_until_it_runs_out() {
        let throttle = |v: f32| TickInput::pack(&[v, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
        let mut play = Play::new(test_game());
        play.game.menu_up = false;
        play.replay = vec![throttle(0.25), throttle(0.5)];
        for _ in 0..3 {
            play.take_input(throttle(1.0));
            play.step();
        }
        assert_eq!(play.log, [throttle(0.25), throttle(0.5), throttle(1.0)]);
    }

    #[test]
    fn a_line_with_a_bad_number_fails_the_load_and_names_the_line() {
        let path = std::env::temp_dir().join(format!("replay-bad-{}.txt", std::process::id()));
        std::fs::write(&path, "1 0.5 0 0 0 0 0 0 0 0 0\n0 oops 0 0 0 0 0 0 0 0 0\n").unwrap();
        let err = load_replay(path.to_str().unwrap()).unwrap_err();
        std::fs::remove_file(&path).ok();
        assert!(err.contains("line 2"), "{err}");
        assert!(err.contains("oops"), "{err}");
    }

    #[test]
    fn a_line_with_the_wrong_count_of_numbers_fails_the_load() {
        let path = std::env::temp_dir().join(format!("replay-short-{}.txt", std::process::id()));
        std::fs::write(&path, "1 0.5\n").unwrap();
        let err = load_replay(path.to_str().unwrap()).unwrap_err();
        std::fs::remove_file(&path).ok();
        assert!(err.contains("line 1"), "{err}");
        assert!(err.contains("expected 11 numbers"), "{err}");
    }
}

#[cfg(test)]
mod pause_tests {
    use super::*;

    #[test]
    fn paused_game_gets_neutral_input() {
        let held = TickInput::pack(&[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0], &[8]);
        assert_eq!(neutral_while_paused(true, held), TickInput::default());
        assert_eq!(neutral_while_paused(false, held), held);
    }
}

#[cfg(test)]
mod frame_input_tests {
    use super::*;
    use crate::play::test_game;
    use game::tick::{TICK_RESET, TICK_SHIFT_UP};

    fn tapped(bits: &[usize]) -> TickInput {
        TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], bits)
    }

    #[test]
    fn a_tap_waits_for_the_next_tick_when_a_frame_runs_none() {
        let mut play = Play::new(test_game());
        play.game.menu_up = false;
        play.take_input(tapped(&[TICK_RESET]));
        play.take_input(tapped(&[TICK_SHIFT_UP]));
        assert_eq!(play.input, tapped(&[TICK_RESET, TICK_SHIFT_UP]));
    }

    #[test]
    fn opening_a_menu_drops_held_input_and_waiting_taps() {
        let mut play = Play::new(test_game());
        play.game.menu_up = false;
        play.take_input(tapped(&[TICK_RESET]));
        play.game.menu_up = true;
        play.take_input(tapped(&[TICK_SHIFT_UP]));
        assert_eq!(play.input, TickInput::default());
    }
}
