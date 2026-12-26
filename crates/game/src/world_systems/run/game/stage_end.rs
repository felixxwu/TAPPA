//! The one way out of a stage: every ending settles pay, counts the run and picks the next screen and view here.

use super::super::{Phase, Reason, Run};
use super::{ghost_start, Screen};
use crate::world_systems::activity::RunView;
use crate::world_systems::run::lobby::{Event, Out};
use crate::Game;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum StageEnd {
    Driven,
    Group { stage: usize, cleared: bool },
    Quit,
    Restart,
    GiveUp,
    NoStage,
}

enum After {
    Unchanged,
    Show(Screen),
    Watch(Option<String>),
}

impl Game {
    pub(crate) fn end_stage(&mut self, end: StageEnd) {
        if end == StageEnd::Quit {
            self.stop_stage_replay();
        }
        let screen = self.with_racing(|game, racing| {
            let (screen, view) = match game.after_stage(&mut racing.run, end) {
                After::Unchanged => return None,
                After::Show(screen) => (screen, RunView::Driving),
                After::Watch(player) => (Screen::Waiting, player.map_or(RunView::Driving, RunView::Spectating)),
            };
            racing.view = view;
            Some(screen)
        });
        if let Some(screen) = screen.flatten() {
            self.run_goto(screen);
        }
    }

    fn after_stage(&mut self, run: &mut Run, end: StageEnd) -> After {
        match end {
            StageEnd::Driven => {
                if run.phase == Phase::Cleared {
                    self.end_wreck();
                }
                self.hear_phase(run.phase);
                self.report_to_lobby(run).unwrap_or_else(|| self.settled(run))
            }
            StageEnd::Group { stage, cleared } => self.group_decided(run, stage, cleared),
            StageEnd::Quit => {
                let cleared = run.phase == Phase::Cleared;
                if cleared {
                    self.pay_stage(run);
                }
                if cleared && run.k + 1 >= run.params.stages {
                    run.advance_with(&[]);
                    return After::Show(self.run_won(run));
                }
                run.quit(self.stage_stunts());
                self.run_over(run)
            }
            StageEnd::Restart => {
                if !run.restart_stage(self.stage_stunts()) {
                    return After::Unchanged;
                }
                self.back_to_start(run);
                After::Show(Screen::Stage)
            }
            StageEnd::GiveUp => self.run_over(run),
            StageEnd::NoStage => {
                run.halt();
                self.run_over(run)
            }
        }
    }

    fn settled(&mut self, run: &mut Run) -> After {
        match run.phase {
            Phase::Cleared => {
                self.pay_stage(run);
                After::Show(Screen::Finish)
            }
            Phase::Over(_) if run.can_retry() => After::Show(Screen::Failed),
            Phase::Over(_) => self.run_over(run),
            _ => After::Unchanged,
        }
    }

    pub(super) fn lost_stage_screen(&mut self) {
        let screen = self.with_run(|game, run| match game.settled(run) {
            After::Show(screen) => Some(screen),
            _ => None,
        });
        if let Some(screen) = screen.flatten() {
            self.run_goto(screen);
        }
    }

    fn run_over(&mut self, run: &mut Run) -> After {
        self.run_finish_stats(run, false);
        After::Show(Screen::Over)
    }

    fn pay_stage(&mut self, run: &mut Run) {
        if std::mem::replace(&mut run.paid, true) {
            return;
        }
        let mut history = self.systems.tape.hp_timeline();
        let end = self.hp_fraction();
        if history.last().is_none_or(|last| (last - end).abs() > 1e-4) {
            history.push(end);
        }
        run.hp_history = history;
        if let Some(time) = run.finish_s() {
            self.stat(|s| s.best("best_margin_s", run.target_s - time));
        }
        self.profile.money += run.pay.due();
    }

    pub(super) fn back_to_start(&mut self, run: &Run) {
        if let Some((ghost, dir)) = ghost_start(run) {
            self.stand_at_start(run, ghost, dir);
        }
        self.respawn_mend();
    }

    fn report_to_lobby(&mut self, run: &mut Run) -> Option<After> {
        let now = self.lobby_now();
        let lobby = self.systems.lobby.as_mut()?;
        let out = match run.phase {
            Phase::Cleared => lobby.finished(run.k, true, run.total_s(), now),
            Phase::Over(Reason::TooSlow) => lobby.finished(run.k, false, run.total_s(), now),
            Phase::Over(Reason::Wrecked) => lobby.wrecked(run.k, now),
            Phase::Over(_) => lobby.gave_up(run.k, now),
            _ => return None,
        };
        let mut after = After::Watch(lobby.still_driving().first().cloned());
        for o in out {
            match o {
                Out::Event(Event::Result { stage, cleared }) => match self.group_decided(run, stage, cleared) {
                    After::Unchanged => {}
                    decided => after = decided,
                },
                o => self.lobby_out(vec![o]),
            }
        }
        Some(after)
    }

    fn group_decided(&mut self, run: &mut Run, stage: usize, cleared: bool) -> After {
        if stage != run.k || run.paid || run.phase == Phase::Over(Reason::Quit) {
            return After::Unchanged;
        }
        let driving = matches!(run.phase, Phase::Countdown | Phase::Driving);
        run.stop(|| self.settle_stunts());
        if cleared && run.phase != Phase::Cleared {
            run.group_clear();
        }
        if run.phase != Phase::Cleared {
            if driving {
                self.hear_loss();
            }
            return After::Show(Screen::Leaderboard);
        }
        let after = self.settled(run);
        if self.systems.lobby.as_ref().is_some_and(|l| l.is_host()) && run.k + 1 < run.params.stages {
            let pool = self.run_pool(run);
            let cards = run.roll_draft(&pool);
            self.lobby_do(|l| l.send_draft(stage, cards));
        }
        after
    }
}
