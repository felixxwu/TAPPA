//! What the player is doing now: in the menus, in free roam, or in a rally run with one view of it.

use super::run::Run;
use super::WorldSystems;
use crate::flyover::Flyover;
use crate::stage_replay::Playback;
use crate::Game;

pub(crate) enum Activity {
    Menu { flyover: Option<Flyover> },
    Roam { car: String },
    Run(Box<Racing>),
}

pub(crate) struct Racing {
    pub run: Run,
    pub view: RunView,
}

#[derive(Default)]
pub(crate) enum RunView {
    #[default]
    Driving,
    Spectating(String),
    Intro(super::run::intro::Flight),
    Replay(Playback),
}

impl Default for Activity {
    fn default() -> Activity {
        Activity::Menu { flyover: None }
    }
}

impl WorldSystems {
    pub fn run(&self) -> Option<&Run> {
        self.racing().map(|r| &r.run)
    }

    pub fn run_mut(&mut self) -> Option<&mut Run> {
        self.racing_mut().map(|r| &mut r.run)
    }

    pub fn start_run(&mut self, run: Run) {
        self.activity = Activity::Run(Box::new(Racing { run, view: RunView::Driving }));
    }

    pub fn start_roam(&mut self, car: String) {
        self.activity = Activity::Roam { car };
    }

    pub fn end_run(&mut self) -> Option<Run> {
        self.take_racing().map(|r| r.run)
    }

    pub fn end_roam(&mut self) -> Option<String> {
        match std::mem::take(&mut self.activity) {
            Activity::Roam { car } => Some(car),
            other => {
                self.activity = other;
                None
            }
        }
    }

    pub(crate) fn flyover(&self) -> Option<&Flyover> {
        match &self.activity {
            Activity::Menu { flyover } => flyover.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn menu_flyover(&mut self) -> Option<&mut Option<Flyover>> {
        match &mut self.activity {
            Activity::Menu { flyover } => Some(flyover),
            _ => None,
        }
    }

    pub fn roaming(&self) -> bool {
        matches!(self.activity, Activity::Roam { .. })
    }

    pub fn in_menu(&self) -> bool {
        matches!(self.activity, Activity::Menu { .. })
    }

    pub fn spectating(&self) -> Option<&str> {
        match &self.racing()?.view {
            RunView::Spectating(id) => Some(id),
            _ => None,
        }
    }

    pub fn watch(&mut self, player: &str) {
        if let Some(r) = self.racing_mut() {
            r.view = RunView::Spectating(player.to_string());
        }
    }

    pub(crate) fn intro(&self) -> Option<&super::run::intro::Flight> {
        match &self.racing()?.view {
            RunView::Intro(f) => Some(f),
            _ => None,
        }
    }

    pub(crate) fn intro_mut(&mut self) -> Option<&mut super::run::intro::Flight> {
        match &mut self.racing_mut()?.view {
            RunView::Intro(f) => Some(f),
            _ => None,
        }
    }

    pub(crate) fn fly_intro(&mut self, flight: Option<super::run::intro::Flight>) {
        if let Some(r) = self.racing_mut() {
            r.view = flight.map_or(RunView::Driving, RunView::Intro);
        }
    }

    pub fn playback(&self) -> Option<&Playback> {
        match &self.racing()?.view {
            RunView::Replay(p) => Some(p),
            _ => None,
        }
    }

    pub(crate) fn playback_mut(&mut self) -> Option<&mut Playback> {
        match &mut self.racing_mut()?.view {
            RunView::Replay(p) => Some(p),
            _ => None,
        }
    }

    pub(crate) fn play_back(&mut self, playback: Playback) {
        if let Some(r) = self.racing_mut() {
            r.view = RunView::Replay(playback);
        }
    }

    pub(crate) fn take_playback(&mut self) -> Option<Playback> {
        let r = self.racing_mut()?;
        match std::mem::take(&mut r.view) {
            RunView::Replay(p) => Some(p),
            other => {
                r.view = other;
                None
            }
        }
    }

    fn take_racing(&mut self) -> Option<Box<Racing>> {
        match std::mem::take(&mut self.activity) {
            Activity::Run(r) => Some(r),
            other => {
                self.activity = other;
                None
            }
        }
    }

    fn racing(&self) -> Option<&Racing> {
        match &self.activity {
            Activity::Run(r) => Some(r),
            _ => None,
        }
    }

    fn racing_mut(&mut self) -> Option<&mut Racing> {
        match &mut self.activity {
            Activity::Run(r) => Some(r),
            _ => None,
        }
    }
}

impl Game {
    pub(crate) fn with_racing<R>(&mut self, f: impl FnOnce(&mut Game, &mut Racing) -> R) -> Option<R> {
        let mut racing = self.systems.take_racing()?;
        let out = f(self, &mut racing);
        self.systems.activity = Activity::Run(racing);
        Some(out)
    }

    pub(crate) fn with_run<R>(&mut self, f: impl FnOnce(&mut Game, &mut Run) -> R) -> Option<R> {
        self.with_racing(|game, racing| f(game, &mut racing.run))
    }
}
