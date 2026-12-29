//! What each screen of a run shows: the title, rows and cards the menus draw.

use super::{points, stage_pay_text, time_text, Entry, RunPage, Screen, FIT_PARTS, LEVEL_STALE_NOTICE};
use crate::fitting;
use crate::pages::common::{Row, Strip};
use crate::pages::intro::{Contender, Intro};
use crate::pages::ready::{self, Ready};
use crate::pages::roadmap::{Opponent, Roadmap, TrapMark};
use crate::world_systems::run::{compare, lobby, perf, speed_traps, Params, Phase, Reason, Run};
use crate::Game;
use ui::number::money;
use ui::theme::Role;

impl Game {
    pub fn run_page(&self) -> Option<RunPage> {
        let mut page = RunPage { id: format!("{:?}", self.systems.run_screen), ..Default::default() };
        match self.systems.run_screen {
            Screen::Stage => return None,
            Screen::Roam | Screen::RoamCars | Screen::RoamParts => {
                self.roam_page(&mut page)?;
            }
            Screen::Multiplayer | Screen::JoinCode => return self.mp_page(self.systems.run_screen),
            Screen::Invite | Screen::WaitStart | Screen::Waiting | Screen::Leaderboard => return self.lobby_page(self.systems.run_screen),
            Screen::Main => self.main_page(&mut page),
            Screen::Opponents => self.opponents_page(&mut page),
            Screen::Resume => self.resume_page(&mut page),
            Screen::Cars => self.cars_page(&mut page),
            Screen::Garage => self.garage_page(&mut page),
            Screen::Parts => self.parts_page(&mut page),
            Screen::Engines => self.engines_page(&mut page),
            Screen::Stats => self.stats_page(&mut page),
            Screen::Intro => self.intro_page(self.systems.run()?, &mut page),
            Screen::Roadmap => self.roadmap_page(self.systems.run()?, &mut page),
            Screen::Ready => self.ready_page(self.systems.run()?, &mut page),
            Screen::Finish => self.finish_page(self.systems.run()?, &mut page),
            Screen::Replay => {
                page.replay = true;
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
            }
            Screen::Cleared => self.cleared_page(self.systems.run()?, &mut page),
            Screen::Upgrades => self.upgrades_page(self.systems.run()?, &mut page),
            Screen::Failed => self.failed_page(self.systems.run()?, &mut page),
            Screen::Over | Screen::Victory => self.over_page(self.systems.run()?, &mut page),
        }
        page.gear = self.systems.run_screen.has_gear();
        self.lobby_dress(&mut page);
        Some(page)
    }

    fn main_page(&self, page: &mut RunPage) {
        page.title = "TAPPA".into();
        page.cards_centred = true;
        page.entries = vec![
            Entry::new("start", "Race").icon("race"),
            Entry::new("garage", "Garage").icon("garage"),
        ];
        if self.systems.can_multiplayer {
            page.entries.push(Entry::new("mp", "Multiplayer").icon("multiplayer"));
        }
        page.entries.extend([
            Entry::new("roam", "Free roam").icon("roam"),
            Entry::new("stats", "Stats").icon("stats"),
            Entry::new("settings", "Settings").icon("settings"),
        ]);
        if self.systems.can_quit {
            page.entries.push(Entry::new("quit_game", "Quit game").icon("quit"));
        }
        if self.level.as_ref().is_some_and(|l| l.stale_bake) {
            page.header = vec![LEVEL_STALE_NOTICE.into()];
            page.header_roles = vec![Role::Red];
        }
    }

    fn opponents_page(&self, page: &mut RunPage) {
        let params = Params::from_config(&self.config);
        page.title = "Pick a rally".into();
        page.header = vec![format!("Beat all {} stages to win their car", params.stages)];
        let rallies = self.ranked_opponents();
        page.entries = rallies
            .iter()
            .enumerate()
            .map(|(n, (pi, id))| {
                let [min, max] = self.entry_range(id).unwrap_or_default();
                let won = self.owns(id);
                let mut e = Entry::new(&format!("opp:{id}"), &format!("Rally {}", n + 1)).desc(&format!("Reward: {}", self.car_name(id)));
                e.pay = stage_pay_text(&params, self.pay_mult(*pi));
                e.extra = format!("PI {min}-{max}");
                e.greyed = !self.opponent_open(id);
                e.role = Some(if e.greyed { Role::Muted } else { Role::Green });
                if e.greyed {
                    e.note = "No car in range".into();
                    e.icon = "lock".into();
                } else {
                    e.icon = "trophy".into();
                    e.icon_role = won.then_some(Role::Gold);
                }
                e
            })
            .collect();
        let open = |e: &Entry| !e.greyed;
        let next = page.entries.iter().zip(&rallies).position(|(e, (_, id))| open(e) && !self.owns(id)).or_else(|| page.entries.iter().rposition(open));
        page.selected = rallies.iter().position(|(_, id)| *id == self.systems.run_opponent).or(next).unwrap_or(0);
        page.back_key = Some("back".into());
    }

    fn cars_page(&self, page: &mut RunPage) {
        let owned = self.owned_ids();
        let rival = self.car_name(&self.systems.run_opponent);
        page.title = format!("vs {rival}: pick your car");
        page.narrow_heading = Some(("Pick your car".into(), format!("vs {rival}")));
        let range = self.entry_range(&self.systems.run_opponent);
        page.header = range.map(|[min, max]| format!("Enter a car of PI {min}-{max}")).into_iter().collect();
        page.entries = owned
            .iter()
            .map(|id| {
                let mut e = Entry::new(&format!("car:{id}"), &self.car_name(id)).car(&self.garage_model(id)).desc(&self.car_figures(id)).perf(&self.perf_text(id)).extra(&self.slots_text(id), true);
                if !self.can_enter(id, &self.systems.run_opponent) {
                    e.greyed = true;
                    e.note = match self.off_range(id, &self.systems.run_opponent) {
                        Some(off) if off > 0 => format!("{off} PI too fast"),
                        off => format!("{} PI too slow", off.map_or(0, i64::abs)),
                    };
                }
                e
            })
            .collect();
        page.selected = owned.iter().position(|id| *id == self.systems.parts_car).unwrap_or(0);
        page.actions = vec![Entry::new(FIT_PARTS, "Fit parts")];
        page.back_key = Some("back".into());
    }

    fn garage_page(&self, page: &mut RunPage) {
        let owned = self.owned_ids();
        page.title = "Garage".into();
        page.header = vec![money(self.profile.money)];
        page.header_roles = vec![Role::Money];
        let records: Vec<_> = owned.iter().map(|id| self.run_record(id)).collect();
        let card = |((id, record), stats): ((&String, &serde_json::Value), _)| {
            let e = Entry::new(&format!("car:{id}"), &self.car_name(id)).car(&self.garage_model(id));
            Entry { stats, ..e.desc(&self.slots_text(id)).sub(&fitting::engine_text(&self.catalogue, fitting::swap_donor(record).unwrap_or(id))).perf(&self.perf_text(id)) }
        };
        page.entries = owned.iter().zip(&records).zip(compare::garage_stats(self, &records)).map(card).collect();
        let left = self.catalogue.cars.len().saturating_sub(owned.len());
        if left > 0 {
            page.entries.push(Entry::new("", &format!("{left} to win")).icon("trophy").greyed());
        }
        page.selected = owned.iter().position(|id| *id == self.systems.parts_car).unwrap_or(0);
        page.back_key = Some("back".into());
    }

    fn stats_page(&self, page: &mut RunPage) {
        let s = self.run_stats_live();
        page.title = "Stats".into();
        let n = |k: &str| ui::number::grouped(s.get(k).round() as i64);
        let metres = |m: f64| if m >= 1000.0 { format!("{:.1} km", m / 1000.0) } else { format!("{} m", m.round() as i64) };
        let secs = |t: f64| format!("{t:.1} s");
        let row = |name: &str, v: String, role: Role, section: &str| Entry::new("", name).value(&v, role).section(section);
        let ink = |name: &str, v: String, section: &str| row(name, v, Role::Ink, section);
        let cash = |name: &str, v: i64, section: &str| row(name, money(v), Role::Money, section);
        page.list = true;
        page.entries = vec![
            ink("Rallies started", s.runs.to_string(), "Racing"),
            ink("Rallies won", s.wins.to_string(), "Racing"),
            ink("Stages cleared", s.stages.to_string(), "Racing"),
            ink("Best run", format!("{} {}", s.best_stage, if s.best_stage == 1 { "stage" } else { "stages" }), "Racing"),
            ink("Biggest margin over the ghost", secs(s.get("best_margin_s")), "Racing"),
            ink("Cars won", format!("{} of {}", self.profile.models().count(), self.catalogue.cars.len()), "Racing"),
            ink("Coins collected", n("coins"), "Racing"),
            ink("Distance driven", metres(s.get("distance_m")), "Driving"),
            ink("Top speed", format!("{} mph", (s.get("top_speed_mps") / 0.44704).round() as i64), "Driving"),
            ink("Crashes", n("crashes"), "Driving"),
            ink("Wrecks", n("wrecks"), "Driving"),
            ink("Drifts", n("drifts"), "Drifting"),
            ink("Longest drift", format!("{}, {}", metres(s.get("drift_best_m")), secs(s.get("drift_best_s"))), "Drifting"),
            ink("Total drift distance", metres(s.get("drift_total_m")), "Drifting"),
            cash("Best drift", s.get("drift_best_pay") as i64, "Drifting"),
            ink("Jumps", n("jumps"), "Jumping"),
            ink("Longest jump", format!("{}, {}", metres(s.get("jump_best_m")), secs(s.get("jump_best_s"))), "Jumping"),
            ink("Total jump distance", metres(s.get("jump_total_m")), "Jumping"),
            cash("Best jump", s.get("jump_best_pay") as i64, "Jumping"),
            ink("Near misses", n("near_misses"), "Other stunts"),
            ink("Reverse entries", n("reverse_entries"), "Other stunts"),
            ink("360s", n("spins"), "Other stunts"),
            ink("Speed runs", n("speed_runs"), "Other stunts"),
            ink("Spectator bowling", n("bowling"), "Other stunts"),
            cash("Earned from stunts", s.get("stunt_money") as i64, "Money"),
            cash("Earned from rallies", s.earned, "Money"),
        ];
        for e in &mut page.entries {
            e.row = Row::Press;
        }
        page.footer = vec![Entry::new("back", "Back")];
        page.back_key = Some("back".into());
    }

    fn intro_page(&self, run: &Run, page: &mut RunPage) {
        let showing = self.systems.intro().map(super::super::intro::Flight::showing);
        page.intro = Some(match showing {
            Some(s) => Intro::Traps { stage: run.k + 1, stages: run.params.stages, trap: s.trap + 1, traps: run.traps.as_ref().map_or(0, |c| c.traps.len()), mph: run.traps.as_ref().and_then(|c| c.traps.get(s.trap)).map_or(0, |t| t.target_mph), deal: s.deal },
            None => Intro::Versus {
                stage: run.k + 1,
                you: Contender { car: run.car.clone(), name: self.car_name(&run.car), pi: self.perf_of(&self.profile.owned).unwrap_or(0) },
                boss: Contender { car: run.opponent.clone(), name: self.car_name(&run.opponent), pi: perf::shown(self.boss_pi(run).unwrap_or(0.0)) },
                laps: run.laps,
                retries: run.retries_left,
                last: run.k + 1 == run.params.stages,
            },
        });
        let skip = showing.is_some();
        page.entries = vec![Entry::new("go", if skip { "Skip" } else { "Continue" }).icon("resume_run")];
        page.back_key = Some("go".into());
    }

    fn roadmap_page(&self, run: &Run, page: &mut RunPage) {
        let theirs = self.boss_pi(run).unwrap_or(0.0);
        let traps = run.stage.as_ref().zip(run.traps.as_ref()).map_or(vec![], |(stage, course)| {
            let along_m = speed_traps::along(&stage.line);
            let whole = along_m.last().copied().unwrap_or(0.0).max(1e-6);
            course.traps.iter().map(|t| TrapMark { along: (along_m[t.sample] / whole) as f32, mph: t.target_mph }).collect()
        });
        page.roadmap = Some(Roadmap {
            stages: run.params.stages,
            done: run.k,
            races: (0..run.params.stages).filter(|&k| run.params.is_boss(k)).collect(),
            retries: run.retries_left,
            opponent: Opponent { car: run.opponent.clone(), name: self.car_name(&run.opponent), pi: perf::shown(theirs) },
            duel: if traps.is_empty() { compare::duel(self, run) } else { vec![] },
            length_m: run.stage.as_ref().map_or(0.0, |s| s.length_m),
            laps: run.laps,
            weather: run.params.weather_for(run.k).into(),
            pay: run.params.stage_pay(run.pay_mult, run.k),
            route: run.stage.as_ref().map_or(vec![], |s| s.line[..=(s.line.len() - 1) / run.laps].to_vec()),
            traps,
        });
        page.entries = vec![Entry::new("go", "Continue").icon("resume_run")];
        if self.can_quit_run() {
            page.entries.push(Entry::new("quit", "Quit run"));
        }
    }

    fn ready_page(&self, run: &Run, page: &mut RunPage) {
        page.ready = Some(self.ready_sheet(run));
        page.entries = vec![Entry::new("go", &format!("Start stage {}", run.k + 1)), Entry::new(crate::pages::ready::TUNE, "Tune car")];
    }

    fn finish_page(&self, run: &Run, page: &mut RunPage) {
        page.finish = Some(crate::pages::finish::Finish { stage: run.k + 1, time_s: run.finish_s(), opponent: self.car_name(&run.opponent), target_s: run.target_s, penalty_s: run.penalty_s, stopped: run.stopped_by.map(|why| why.text().to_string()), tickets: run.traps.as_ref().map(|c| [c.beaten(), c.traps.len() as i64]), flash: self.finish_flash(run) });
        page.replay = true;
        page.entries = vec![Entry::new("continue", if run.wrecked() { "Repair & continue" } else { "Continue" }).icon("resume_run")];
        if run.can_retry() && self.systems.lobby().is_none() {
            page.entries.push(Entry::new("retry", "Restart stage"));
        }
    }

    fn cleared_page(&self, run: &Run, page: &mut RunPage) {
        page.results = Some(crate::pages::results::Results {
            stage: run.k + 1,
            stages: run.params.stages,
            time_s: run.finish_s(),
            penalty_s: run.penalty_s,
            target_s: run.target_s,
            lines: vec![("Stage pay", run.pay.stage), ("Speed bonus", run.pay.fast), ("Coins", run.pay.coins), ("Stunts", run.pay.stunts)],
            purse: self.profile.money,
            graph: crate::pages::stage_graph::StageGraph::of(run, self.systems.lobby()),
            tickets: run.traps.as_ref().map(|c| crate::pages::tickets::Tickets { traps: c.traps.clone(), to_spend: run.tickets }),
        });
        page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
    }

    fn failed_page(&self, run: &Run, page: &mut RunPage) {
        page.list = true;
        page.title = format!("Stage {} failed", run.k + 1);
        page.strip = Some(strip(run, run.k, Some(run.k)));
        let mut header = vec![match run.phase {
            Phase::Over(Reason::Wrecked) => "Wrecked".to_string(),
            Phase::Over(Reason::OutOfTime) => format!("Out of time: the stage ends {} s after the first finish", lobby::WAIT_S),
            _ => format!("Too slow by {:.2} s: {}   Target {}", (run.total_s() - run.target_s).max(0.01), time_text(run.total_s()), time_text(run.target_s)),
        }];
        if run.lost_to_penalty() {
            header.push(format!("You beat the target on the clock, but the {:.2} s time penalty lost the stage", run.penalty_s));
        } else if run.phase == Phase::Over(Reason::TooSlow) && run.penalty_s > 0.0 {
            header.push(format!("Includes a {:.2} s time penalty", run.penalty_s));
        }
        header.push(format!("Free retries left for this stage {} of {}", run.retries_left, run.params.retries));
        page.header = header;
        page.header_roles = vec![Role::Red];
        let retry = Entry::new("retry", "Retry stage").desc("Drive this stage again, the car fully repaired").value(&format!("{} left", run.retries_left), Role::Gold);
        page.entries = vec![retry, Entry::new("give_up", "Give up")];
    }

    fn over_page(&self, run: &Run, page: &mut RunPage) {
        let won = self.systems.run_screen == Screen::Victory;
        let why = match run.phase {
            Phase::Over(Reason::TooSlow) if run.lost_to_penalty() => "Too slow after the time penalty".to_string(),
            Phase::Over(reason) => reason.text().to_string(),
            _ => format!("You beat the {}", self.car_name(&run.opponent)),
        };
        let totals = [("Stages cleared", format!("{} of {}", run.k + won as usize, run.params.stages), Role::Ink), ("Earned", money(run.earned), Role::Money), ("Money", money(self.profile.money), Role::Money)];
        if let Some(id) = self.systems.run_gift.as_ref().filter(|_| won) {
            let lines = totals.into_iter().map(|(label, value, role)| (label.to_string(), value, ui::theme::role_color(role))).collect();
            page.gift = Some(crate::pages::gift::Gift { car: id.clone(), name: self.car_name(id), beat: why, lines });
            page.entries = vec![Entry::new("garage", "Garage"), Entry::new("menu", "Main menu")];
            return;
        }
        page.list = true;
        page.title = if won { "Victory".into() } else { "Run over".into() };
        page.header = vec![why];
        page.header_roles = vec![if won { Role::Green } else { Role::Red }];
        page.entries = totals.into_iter().map(|(label, value, role)| Entry::new("", label).value(&value, role).kind(Row::Info)).collect();
        page.footer = vec![Entry::new("menu", "Main menu")];
    }

    fn ready_sheet(&self, run: &Run) -> Ready {
        let cat = &self.catalogue;
        let fitted = self.fitted_parts(&run.car);
        let slots = (0..self.part_slots()).map(|i| fitted.get(i).map(|p| ready::Part { icon: fitting::part_icon(cat, p), name: fitting::shop_label(cat, p).0, gain: points(self.part_gain(&run.car, p)) })).collect();
        let upgrades = self.bought_upgrades(run);
        Ready { stage: run.k + 1, stages: run.params.stages, slots, total: points(self.fitted_gain(&run.car)), upgrades }
    }
}

fn strip(run: &Run, done: usize, current: Option<usize>) -> Strip {
    Strip { stages: run.params.stages, done, current }
}
