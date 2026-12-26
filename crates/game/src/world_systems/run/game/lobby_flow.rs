//! A rally run played in a lobby: the host's pick, everyone's car, synced starts, and stage results decided together.

use super::super::lobby::{Event, Msg, Out};
use super::super::{Phase, Reason, Run};
use super::Screen;
use crate::pages::common::{Entry, Row};
use crate::pages::run::RunPage;
use crate::world_systems::NetCmd;
use crate::Game;
use ui::theme::Role;

fn waiting(what: &str) -> Entry {
    Entry::new("", what).kind(Row::Info)
}

fn dnf_text(why: Reason) -> &'static str {
    match why {
        Reason::Quit => "Gave up",
        why => why.text(),
    }
}

impl Game {
    pub(crate) fn lobby_page(&self, screen: Screen) -> Option<RunPage> {
        let mut page = RunPage { id: format!("{screen:?}"), list: true, ..Default::default() };
        match screen {
            Screen::Invite => match &self.systems.lobby_offer {
                Some((opponent, _)) => {
                    let n = self.opponents().iter().position(|o| o == opponent).map_or(0, |i| i + 1);
                    page.title = "Join the rally?".into();
                    page.header = vec![format!("Rally {n} · Opponent: {}", self.car_name(opponent))];
                    page.entries = vec![Entry::new("accept", "Join the rally"), Entry::new("decline", "Not this time")];
                    page.back_key = Some("decline".into());
                }
                None => {
                    page.title = "Race".into();
                    page.entries = vec![waiting("Waiting for the host to pick a rally")];
                    page.footer = vec![Entry::new("back", "Back")];
                    page.back_key = Some("back".into());
                }
            },
            Screen::WaitStart => {
                page.title = "Race".into();
                page.entries = vec![waiting("Waiting for everyone to pick a car")];
                page.footer = vec![Entry::new("back", "Cancel")];
                page.back_key = Some("back".into());
            }
            Screen::Leaderboard => {
                let (Some(run), Some(lobby)) = (self.systems.run.as_ref(), self.systems.lobby.as_ref()) else { return None };
                page.title = format!("Stage {} results", run.k + 1);
                page.header = vec![format!("Target {}", super::time_text(run.target_s))];
                let standings = lobby.standings();
                let winner = standings.first().and_then(|s| s.time);
                page.entries = standings
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let who = match lobby.player_number(&s.id) {
                            0 => "Player left".to_string(),
                            n => format!("Player {n}"),
                        };
                        let e = Entry::new("", &format!("{}. {who}", i + 1)).kind(Row::Info);
                        match (s.time, winner) {
                            (Some(t), _) if i == 0 => e.value(&super::time_text(t), Role::Gold),
                            (Some(t), Some(w)) => e.value(&format!("+{:.2}s", (t - w).max(0.0)), Role::Ink),
                            _ => e.value("DNF", Role::Red).desc(s.out.map_or("", dnf_text)),
                        }
                    })
                    .collect();
                page.footer = vec![Entry::new("continue", "Continue")];
            }
            _ => return None,
        }
        Some(page)
    }

    pub(crate) fn lobby_dress(&self, page: &mut RunPage) {
        let on_ready = self.systems.run_screen == Screen::Ready && self.systems.run.as_ref().map(|r| r.k) == self.systems.lobby_ready;
        let rival_waits = self.systems.run_screen == Screen::Ready && self.systems.run.as_ref().is_some_and(|r| r.rival_waits);
        if (on_ready || rival_waits) && self.systems.lobby.is_some() {
            if let Some(start) = page.entries.iter_mut().find(|e| e.key == "go") {
                start.title = "Waiting for others".into();
                start.greyed = true;
            }
        }
        if self.systems.run_screen == Screen::Failed && self.systems.lobby.as_ref().is_some_and(|l| !l.is_host()) {
            page.entries = vec![waiting("Waiting for the host to retry or give up")];
        }
    }

    pub(crate) fn lobby_key(&mut self, key: &str) -> bool {
        let Some(host) = self.systems.lobby.as_ref().map(|l| l.is_host()) else { return false };
        match (self.systems.run_screen, key) {
            (Screen::Main, "start") if !host => self.run_goto(Screen::Invite),
            (Screen::Opponents, "back") => return false,
            (Screen::Opponents, k) => {
                if let Some(id) = k.strip_prefix("opp:").filter(|id| host && self.opponent_open(id)) {
                    self.systems.run_opponent = id.to_string();
                    let seed = self.run_seed();
                    self.lobby_do(|l| l.propose(id, seed));
                }
            }
            (Screen::Invite, "back") => self.run_goto(Screen::Main),
            (Screen::Invite, "accept") if self.systems.lobby_offer.is_some() => {
                self.systems.parts_car = if self.systems.local_seat { crate::fitting::car_id(self) } else { self.owned_ids().pop().unwrap_or_default() };
                self.run_goto(Screen::Cars);
            }
            (Screen::Invite, "decline") | (Screen::Cars | Screen::WaitStart, "back") => {
                self.lobby_do(|l| l.decline());
                self.systems.lobby_offer = None;
                self.run_goto(if host { Screen::Opponents } else { Screen::Main });
            }
            (Screen::Cars, k) if k.starts_with("car:") => {
                let id = &k["car:".len()..];
                if self.owns(id) {
                    self.systems.parts_car = id.to_string();
                    self.run_goto(Screen::WaitStart);
                    self.lobby_do(|l| l.accept(id));
                }
            }
            (Screen::Ready, "go") => {
                let Some(k) = self.systems.run.as_ref().map(|r| r.k) else { return false };
                if self.systems.run.as_ref().is_some_and(|r| r.rival_waits) {
                    return true;
                }
                self.systems.lobby_ready = Some(k);
                self.lobby_do(|l| l.ready(k));
                self.run_bump();
            }
            (Screen::Failed, "retry") => self.lobby_do(|l| l.retry()),
            (Screen::Failed, "give_up") => self.lobby_do(|l| l.over()),
            (Screen::Waiting, "spec:prev") => self.spectate_step(-1),
            (Screen::Waiting, "spec:next") => self.spectate_step(1),
            _ => return false,
        }
        true
    }

    pub(crate) fn lobby_report(&mut self, run: &mut Run) -> bool {
        let now = self.lobby_now();
        let Some(lobby) = self.systems.lobby.as_mut() else { return false };
        let out = match run.phase {
            Phase::Cleared => lobby.finished(run.k, true, run.total_s(), now),
            Phase::Over(Reason::TooSlow) => lobby.finished(run.k, false, run.total_s(), now),
            Phase::Over(Reason::Wrecked) => lobby.wrecked(run.k, now),
            Phase::Over(_) => lobby.gave_up(run.k, now),
            _ => return false,
        };
        self.systems.spectate = lobby.still_driving().first().cloned();
        self.systems.run_screen = Screen::Waiting;
        self.run_bump();
        for o in out {
            match o {
                Out::Event(Event::Result { stage, cleared }) => self.lobby_result(run, stage, cleared),
                o => self.lobby_out(vec![o]),
            }
        }
        true
    }

    pub fn lobby_wreck_hud(&self) -> Option<String> {
        self.systems.lobby.as_ref()?.wreck_notice(self.lobby_now())
    }

    pub(crate) fn lobby_tick(&mut self) {
        let now = self.lobby_now();
        self.lobby_do(|l| l.tick(now));
    }

    pub fn lobby_receive(&mut self, from: &str, msg: Msg) {
        let now = self.lobby_now();
        let drawing_only = matches!(msg, Msg::Pose(_) | Msg::Dents(_));
        self.lobby_key_bake();
        let Some(lobby) = self.systems.lobby.as_mut() else { return };
        let (hosting, readied) = (lobby.is_host(), lobby.newly_ready(from, &msg));
        let others = if drawing_only { Vec::new() } else { lobby.others() };
        let out = lobby.receive(from, msg, now);
        if !drawing_only {
            let lobby = &*lobby;
            self.systems.remote.retain(|id, _| lobby.player_number(id) > 0);
            self.run_bump();
        }
        self.lobby_out(out);
        if !drawing_only {
            self.hear_company(hosting, &others);
        }
        if readied {
            self.audio.play_shared("lobby_ready");
        }
    }

    pub fn lobby_joined(&mut self, peer: &str) {
        self.lobby_key_bake();
        self.lobby_do(|l| l.joined(peer));
        self.run_bump();
    }

    pub fn lobby_left(&mut self, peer: &str) {
        self.systems.remote.remove(peer);
        let now = self.lobby_now();
        let before = self.systems.lobby.as_ref().map(|l| (l.is_host(), l.others()));
        self.lobby_do(|l| l.left(peer, now));
        self.run_bump();
        if let Some((hosting, others)) = before {
            self.hear_company(hosting, &others);
        }
    }

    fn hear_company(&mut self, hosting: bool, before: &[String]) {
        if !hosting && before.is_empty() {
            return;
        }
        let now = self.systems.lobby.as_ref().map(|l| l.others()).unwrap_or_default();
        if now.iter().any(|p| !before.contains(p)) {
            self.audio.play_shared("lobby_join");
        }
        if before.iter().any(|p| !now.contains(p)) {
            self.audio.play_shared("lobby_leave");
        }
    }

    fn lobby_key_bake(&mut self) {
        if let (Some(lobby), Some(level)) = (self.systems.lobby.as_mut(), self.level.as_ref()) {
            lobby.set_bake(&level.bake_key);
        }
    }

    pub(crate) fn lobby_do(&mut self, f: impl FnOnce(&mut super::super::lobby::Lobby) -> Vec<Out>) {
        if let Some(l) = self.systems.lobby.as_mut() {
            let out = f(l);
            self.lobby_out(out);
        }
    }

    fn lobby_out(&mut self, out: Vec<Out>) {
        for o in out {
            match o {
                Out::Send { .. } => self.systems.net_out.push(o),
                Out::Event(e) => self.lobby_event(e),
            }
        }
    }

    fn lobby_event(&mut self, e: Event) {
        let host = self.systems.lobby.as_ref().is_some_and(|l| l.is_host());
        let in_run = self.systems.run.as_ref().is_some_and(|r| !matches!(r.phase, Phase::Over(_) | Phase::Victory));
        let stage_failed = matches!(self.systems.run_screen, Screen::Leaderboard | Screen::Failed) && !in_run;
        match e {
            Event::Proposed { opponent, seed } => {
                self.roam_leave();
                if in_run {
                    self.run_abandon();
                }
                if self.systems.run.is_some() {
                    self.run_leave();
                }
                self.systems.lobby_offer = Some((opponent.clone(), seed));
                self.systems.run_opponent = opponent;
                if host {
                    self.systems.parts_car = self.owned_ids().pop().unwrap_or_default();
                    self.run_goto(Screen::Cars);
                } else if self.systems.local_seat {
                    self.systems.parts_car = crate::fitting::car_id(self);
                    self.run_goto(Screen::Cars);
                } else {
                    self.run_goto(Screen::Invite);
                }
            }
            Event::Cancelled => {
                self.systems.lobby_offer = None;
                let picking_car = match self.systems.run_screen {
                    Screen::Invite | Screen::Cars | Screen::WaitStart => true,
                    Screen::Parts | Screen::Engines => self.systems.parts_from == Screen::Cars,
                    _ => false,
                };
                if !in_run && picking_car {
                    self.run_goto(if host { Screen::Opponents } else { Screen::Main });
                }
            }
            Event::Start { opponent, seed } if !in_run => {
                self.systems.lobby_offer = None;
                self.systems.lobby_ready = None;
                let car = self.systems.parts_car.clone();
                let fixed = self.systems.run_seed.replace(seed);
                self.run_start(&car, &opponent);
                self.systems.run_seed = fixed;
            }
            Event::Go { stage } => {
                self.systems.lobby_ready = None;
                if self.systems.run_screen == Screen::Ready && self.systems.run.as_ref().is_some_and(|r| r.k == stage) {
                    self.run_goto(Screen::Stage);
                }
            }
            Event::Result { stage, cleared } => {
                let Some(mut run) = self.systems.run.take() else { return };
                self.lobby_result(&mut run, stage, cleared);
                self.systems.run = Some(run);
            }
            Event::Draft { stage } => {
                if self.systems.run.as_ref().is_some_and(|r| r.k == stage && r.phase == Phase::Cleared) {
                    self.run_continue();
                }
            }
            Event::AveragePi { stage, pi } => {
                let Some(mut run) = self.systems.run.take() else { return };
                if run.k == stage && run.rival_waits {
                    self.rival_catches_up(&mut run, pi);
                    self.run_repace(&mut run);
                }
                self.systems.run = Some(run);
                self.run_bump();
            }
            Event::Retry if stage_failed => {
                self.run_retry();
                if self.systems.run_screen == Screen::Stage {
                    self.run_goto(Screen::Roadmap);
                }
            }
            Event::Over if stage_failed => self.run_give_up(),
            Event::Over if self.systems.run.is_some() && !matches!(self.systems.run_screen, Screen::Over | Screen::Victory) => self.run_abandon(),
            Event::Ended(reason) => {
                self.roam_leave();
                self.systems.lobby = None;
                self.systems.lobby_ready = None;
                if self.systems.run.is_some() {
                    self.run_quit();
                    self.run_leave();
                }
                self.systems.lobby_offer = None;
                self.systems.spectate = None;
                self.systems.remote.clear();
                self.systems.net_cmd = Some(NetCmd::Leave);
                self.systems.lobby_error = Some(reason);
                self.run_goto(Screen::Multiplayer);
            }
            _ => {}
        }
    }

    fn lobby_result(&mut self, run: &mut Run, stage: usize, cleared: bool) {
        self.systems.spectate = None;
        if stage != run.k || run.phase == Phase::Over(Reason::Quit) {
            return;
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
            self.systems.run_screen = Screen::Leaderboard;
            self.run_bump();
            return;
        }
        self.run_settle(run);
        let host = self.systems.lobby.as_ref().is_some_and(|l| l.is_host());
        if host && run.k == stage && run.k + 1 < run.params.stages {
            let pool = self.run_pool(run);
            let cards = run.roll_draft(&pool);
            self.lobby_do(|l| l.send_draft(stage, cards));
        }
    }
}
