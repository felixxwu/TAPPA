//! What each screen of a run shows: the title, rows and cards the menus draw.

use super::{points, stage_pay_text, time_text, Entry, Popup, RunPage, Screen, FIT_PARTS, LEVEL_STALE_NOTICE, LIMPING_HP, REROLL};
use crate::fitting;
use crate::pages::common::{Row, Strip};
use crate::pages::confirm::{Action, ConfirmSpec};
use crate::pages::ready::{self, Ready};
use crate::pages::roadmap::{Roadmap, Side};
use crate::world_systems::run::{compare, lobby, perf, Params, Phase, Reason, Run, REPAIR};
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
            Screen::Roadmap => self.roadmap_page(self.systems.run()?, &mut page),
            Screen::Ready => self.ready_page(self.systems.run()?, &mut page),
            Screen::Finish => self.finish_page(self.systems.run()?, &mut page),
            Screen::Replay => {
                page.replay = true;
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
            }
            Screen::Damage => self.damage_page(self.systems.run()?, &mut page),
            Screen::Cleared => self.cleared_page(self.systems.run()?, &mut page),
            Screen::Draft => self.draft_page(self.systems.run()?, &mut page),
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
        let best = self.best_owned_perf();
        page.entries = rallies
            .iter()
            .enumerate()
            .map(|(n, (pi, id))| {
                let min = self.entry_min_at(*pi);
                let won = self.owns(id);
                let mut e = Entry::new(&format!("opp:{id}"), &format!("Rally {}", n + 1)).desc(&format!("Reward: {}", self.car_name(id)));
                e.pay = stage_pay_text(&params, self.pay_mult(*pi));
                e.extra = format!("MIN. PI {min}");
                e.greyed = best.is_none_or(|b| b < min);
                e.role = Some(if e.greyed { Role::Muted } else { Role::Green });
                if e.greyed {
                    e.note = "Your cars are too slow".into();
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
        page.title = format!("vs {}: pick your car", self.car_name(&self.systems.run_opponent));
        let min = self.entry_min(&self.systems.run_opponent);
        page.entries = owned
            .iter()
            .map(|id| {
                let mut e = Entry::new(&format!("car:{id}"), &self.car_name(id)).car(&self.garage_model(id)).desc(&self.car_figures(id)).perf(&self.perf_text(id)).extra(&self.slots_text(id), true);
                if !self.can_enter(id, &self.systems.run_opponent) {
                    e.greyed = true;
                    e.note = format!("MIN. PI {min}");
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

    fn rival_side(&self, run: &Run) -> Side {
        let (perf, gain) = match self.rival_pi(run) {
            _ if run.rival_waits => ("Waiting for others".into(), String::new()),
            Some(pi) => (format!("PI {}", perf::shown(pi)), if run.rival_gain > 0 { format!("Increased by {}", run.rival_gain) } else { String::new() }),
            None => Default::default(),
        };
        Side { car: run.opponent.clone(), name: self.car_name(&run.opponent), perf, gain }
    }

    fn rival_now(&self, run: &Run) -> Option<String> {
        self.rival_pi(run).map(|pi| format!("Rival PI {}", perf::shown(pi)))
    }

    fn roadmap_page(&self, run: &Run, page: &mut RunPage) {
        page.roadmap = Some(Roadmap {
            stages: run.params.stages,
            done: run.k,
            retries: run.retries_left,
            you: Side { car: fitting::drawn_car(self), name: self.car_name(&run.car), perf: self.perf_of(&self.profile.owned).map_or(String::new(), |p| format!("PI {p}")), gain: String::new() },
            opponent: self.rival_side(run),
            target: if run.rival_waits { "-".into() } else { time_text(run.target_s) },
            length_m: run.stage.as_ref().map_or(0.0, |s| s.length_m),
            weather: run.params.weather_for(run.k).into(),
            pay: run.params.stage_pay(run.pay_mult, run.k),
            route: run.stage.as_ref().map_or(vec![], |s| s.line.iter().map(|p| [p[0] as f32, p[1] as f32]).collect()),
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
        page.finish = Some(crate::pages::finish::Finish { stage: run.k + 1, time_s: run.finish_s(), opponent: self.car_name(&run.opponent), target_s: run.target_s, penalty_s: run.penalty_s, stopped: run.stopped_by.map(|why| why.text().to_string()) });
        page.replay = true;
        page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
    }

    fn damage_page(&self, run: &Run, page: &mut RunPage) {
        let grading = crate::pages::damage::Grading::from_config(&self.config);
        let engine_pos = config::Catalogue::by_id(&self.catalogue.cars, &run.car).map_or(0.5, config::engine_pos);
        page.damage = Some(crate::pages::damage::DamageReport::new(run.k + 1, run.hp_history.clone(), &self.car.damage, engine_pos, &grading));
        page.strip = Some(strip(run, run.k + 1, None));
        page.next_weather = run.params.weather_for(run.k + 1).into();
        page.entries = damage_choices(run, &self.car.damage);
        page.selected = 1;
        if self.systems.popup == Some(Popup::Repair) {
            page.confirm = Some(ConfirmSpec { title: "Repair?".into(), body: [Some("Repairing skips your upgrade for this stage.".to_string()), self.rival_now(run)].into_iter().flatten().collect::<Vec<_>>().join("\n"), stats: Vec::new(), actions: vec![Action::new("Cancel", "run:cancel"), Action::new("Repair", "damage:repair")], default_index: 1, back_index: 0 });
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
        });
        page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
    }

    fn upgrade_card(&self, run: &Run, k: &str) -> Entry {
        let (label, _) = fitting::part_label(&self.catalogue, k);
        let (at, owned) = (run.level(k), &self.profile.owned);
        let after = fitting::with_part(owned, k, at + 1);
        let delta = match (self.perf_of(owned), self.perf_of(&after)) {
            (Some(a), Some(b)) => format!(" ({:+} PI)", b - a),
            _ => String::new(),
        };
        let mut e = Entry::new(k, &label).icon(&fitting::part_icon(&self.catalogue, k)).desc(&format!("{}{delta}", self.part_change(k, owned, &after)));
        let top = fitting::max_level(&self.catalogue, k, run.params.level_max);
        e.extra = format!("Level {} -> {}", at - 1, if at + 1 >= top { "Max".to_string() } else { at.to_string() });
        e.role = Some(Role::Accent);
        let too: Vec<String> = self.fitted_parts(&run.car).iter().filter(|p| fitting::follows(&self.catalogue, p) == Some(k)).map(|p| fitting::part_label(&self.catalogue, p).0).collect();
        if !too.is_empty() {
            e.subtitle = format!("{} too", too.join(", "));
        }
        e
    }

    fn draft_page(&self, run: &Run, page: &mut RunPage) {
        page.title = "Pick one".into();
        page.next_weather = run.params.weather_for(run.k + 1).into();
        page.strip = Some(strip(run, run.k + 1, None));
        page.header = std::iter::once("Levels last for this run".to_string()).chain(self.rival_now(run)).collect();
        page.back_key = Some("back".into());
        page.entries = run.offer.iter().filter(|k| *k != REPAIR).map(|k| self.upgrade_card(run, k)).collect();
        page.deal = self.systems.run_deal;
        let pool = self.run_pool(run);
        page.reel = pool.iter().map(|k| self.upgrade_card(run, k)).collect();
        page.reroll = Some(reroll_button(run, &pool));
        if self.systems.lobby().is_none() {
            page.actions = vec![Entry::new("save_quit", "Save & quit")];
        }
        if let Some(Popup::TakeCard(k)) = &self.systems.popup {
            let (label, _) = fitting::part_label(&self.catalogue, k);
            let owned = &self.profile.owned;
            let stats = compare::sheet(self, owned, &fitting::with_part(owned, k, run.level(k) + 1));
            let mut actions = vec![Action::new("Cancel", "run:cancel"), Action::new(&format!("Take {label}"), "run:take")];
            let mut body = String::new();
            if self.car.damage.cooling_broken {
                actions.insert(1, Action::new("Repair", "run:repair"));
                body = "Radiator damaged: without a repair the engine may overheat before the end of the next stage.".into();
            }
            page.confirm = Some(ConfirmSpec { title: format!("Take {}?", fitting::mid_sentence(&label)), body, stats, actions, default_index: 1, back_index: 0 });
        }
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
        let (cat, owned, start) = (&self.catalogue, &self.profile.owned, self.run_record(&run.car));
        let fitted = self.fitted_parts(&run.car);
        let slots = (0..self.part_slots()).map(|i| fitted.get(i).map(|p| ready::Part { icon: fitting::part_icon(cat, p), name: fitting::shop_label(cat, p).0, gain: points(self.part_gain(&run.car, p)) })).collect();
        let upgrades = run
            .taken
            .iter()
            .map(|(id, _)| (id, run.level(id)))
            .filter(|(id, level)| *level > fitting::level_on(&start, id).unwrap_or(1))
            .map(|(id, level)| {
                let before = fitting::with_part_from(owned, &start, id);
                ready::Upgrade { icon: fitting::part_icon(cat, id), name: fitting::part_label(cat, id).0, level, top: fitting::max_level(cat, id, run.params.level_max), change: self.part_change(id, &before, owned) }
            })
            .collect();
        Ready { stage: run.k + 1, stages: run.params.stages, slots, total: points(self.fitted_gain(&run.car)), upgrades }
    }
}

fn strip(run: &Run, done: usize, current: Option<usize>) -> Strip {
    Strip { stages: run.params.stages, done, current }
}

fn damage_choices(run: &Run, damage: &physics::damage::Damage) -> Vec<Entry> {
    let percent = |hp: f64| crate::pages::damage::health_percent((hp / damage.max_hp.max(1e-9)) as f32);
    let mut repair = Entry::new("damage:repair", "Repair to 100%").icon("repair");
    repair.note = "No upgrade this stage".into();
    let mut upgrade = Entry::new("damage:upgrade", "Upgrade car").icon("engine_swap");
    upgrade.note = format!("Start stage {} on {}% health", run.k + 2, percent(damage.hp.max(LIMPING_HP)));
    vec![repair, upgrade]
}

fn reroll_button(run: &Run, pool: &[String]) -> Entry {
    let left = run.rerolls_left;
    if left <= 0 {
        return Entry::new(REROLL, "Reroll used").icon("dice").greyed();
    }
    let button = Entry::new(REROLL, "Reroll").icon("dice");
    if run.can_reroll(pool) {
        button.value(&format!("{left} left this rally"), Role::Gold)
    } else {
        button.value("No other upgrades", Role::Muted).greyed()
    }
}
