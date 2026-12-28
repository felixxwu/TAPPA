//! The upgrade page between stages: spending speeding tickets on small steps of the car's systems, or on a repair, and taking them back until the next stage.

use super::{points, Entry, RunPage, Screen, LIMPING_HP};
use crate::fitting;
use crate::pages::common::{Row, Strip};
use crate::pages::ready::Upgrade;
use crate::world_systems::run::tickets::Offer;
use crate::world_systems::run::{compare, Phase, Run};
use crate::Game;
use serde_json::Value;
use ui::theme::Role;

const BUY: &str = "buy:";
const REPAIR_ROW: &str = "repair";
const CONTINUE: &str = "continue";

fn count(bought: &[(String, i64)], id: &str) -> i64 {
    bought.iter().find(|b| b.0 == id).map_or(0, |b| b.1)
}

fn one_more(bought: &[(String, i64)], id: &str, by: i64) -> Vec<(String, i64)> {
    let mut out = bought.to_vec();
    match out.iter_mut().find(|b| b.0 == id) {
        Some(b) => b.1 += by,
        None => out.push((id.to_string(), by)),
    }
    out.retain(|b| b.1 > 0);
    out
}

fn tickets_text(n: i64) -> String {
    format!("{n} ticket{}", if n == 1 { "" } else { "s" })
}

impl Game {
    pub(super) fn open_upgrades(&mut self) {
        self.with_run(|game, run| {
            run.advance();
            if run.phase == Phase::Upgrades && run.offers.is_empty() {
                run.offers = game.ticket_offers(&run.car);
            }
            if run.phase == Phase::Upgrades && run.wrecked() && !run.repair {
                run.repair = true;
                run.tickets -= game.repair_tickets().min(run.tickets);
            }
            game.save_run(run);
        });
        self.run_goto(Screen::Upgrades);
    }

    pub(super) fn owned_with(&self, run: &Run, bought: &[(String, i64)]) -> Value {
        let mut owned = self.ticket_shop().fitted(&self.run_record(&run.car), &run.offers, bought);
        if let Some(tuning) = self.profile.owned.get("tuning") {
            owned["tuning"] = tuning.clone();
        }
        owned
    }

    pub(super) fn upgrades_key(&mut self, key: &str) {
        match key {
            CONTINUE => self.leave_upgrades(),
            "save_quit" => self.run_save_quit(),
            _ => {
                let Some((id, way)) = key.strip_prefix(BUY).and_then(|k| k.rsplit_once(':')) else { return };
                let (id, up) = (id.to_string(), way == "+");
                if self.with_run(|game, run| game.spend_tickets(run, &id, up)) == Some(true) {
                    self.with_run(|game, run| game.save_run(run));
                    self.hear_fit();
                }
                self.run_bump();
            }
        }
    }

    fn spend_tickets(&mut self, run: &mut Run, id: &str, up: bool) -> bool {
        if run.phase != Phase::Upgrades {
            return false;
        }
        if id == REPAIR_ROW {
            let price = self.repair_tickets();
            let open = if up { !run.repair && run.tickets >= price && self.needs_repair() } else { run.repair && !run.wrecked() };
            if open {
                run.repair = up;
                run.tickets -= if up { price } else { -price };
            }
            return open;
        }
        let Some(offer) = run.offers.iter().find(|o| o.id == id).cloned() else { return false };
        let has = count(&run.bought, id);
        let open = if up { self.can_buy(run, &offer) } else { has > count(&run.bought_before, id) };
        if !open {
            return false;
        }
        let by = if up { 1 } else { -1 };
        run.tickets -= by * offer.price;
        run.bought = one_more(&run.bought, id, by);
        let lost = self.car.damage.max_hp - self.car.damage.hp;
        self.profile.owned = self.owned_with(run, &run.bought);
        fitting::apply(self);
        let d = &mut self.car.damage;
        d.carry_hp(d.max_hp - lost);
        true
    }

    fn can_buy(&self, run: &Run, offer: &Offer) -> bool {
        run.tickets >= offer.price && count(&run.bought, &offer.id) < self.ticket_shop().most(&self.run_record(&run.car), offer)
    }

    fn repair_tickets(&self) -> i64 {
        self.config.f64("run_ticket_repair") as i64
    }

    fn needs_repair(&self) -> bool {
        let d = &self.car.damage;
        d.hp < d.max_hp || d.cooling_broken || d.dents.any() || d.wheel_toe.iter().any(|t| *t != 0.0)
    }

    fn leave_upgrades(&mut self) {
        let Some(run) = self.systems.run_mut() else { return };
        let repair = std::mem::take(&mut run.repair);
        run.bought_before = run.bought.clone();
        if !run.move_on() {
            return;
        }
        if repair {
            self.car.damage.repair();
            self.car.damage.engine_temp = 0.0;
        }
        self.run_next_stage();
    }

    pub(super) fn upgrades_page(&self, run: &Run, page: &mut RunPage) {
        page.title = "Upgrades".into();
        page.list = true;
        page.strip = Some(Strip { stages: run.params.stages, done: run.k + 1, current: None });
        page.banner = format!("{} to spend", tickets_text(run.tickets));
        page.next_weather = run.params.weather_for(run.k + 1).into();
        let garage = self.run_record(&run.car);
        let now = self.perf_of(&self.profile.owned);
        page.stats = compare::sheet(self, &self.owned_with(run, &run.bought_before), &self.profile.owned);
        page.stats.insert(page.stats.len().min(1), self.health_stat(run.repair));
        page.entries = run.offers.iter().filter_map(|o| self.upgrade_row(run, o, &garage, now)).collect();
        let at = if self.needs_repair() { 0 } else { page.entries.len() };
        page.entries.insert(at, self.repair_row(run));
        page.footer = vec![Entry::new(CONTINUE, "Continue").main()];
        if self.systems.lobby().is_none() {
            page.footer.insert(0, Entry::new("save_quit", "Save & quit"));
        }
    }

    fn health_stat(&self, repair: bool) -> compare::Stat {
        let d = &self.car.damage;
        let now = compare::health_percent(d.hp.max(LIMPING_HP) / d.max_hp.max(1e-9));
        let after = if repair { 100 } else { now };
        compare::Stat { name: "Health".into(), before: format!("{now}%"), after: format!("{after}%"), better: (after > now).then_some(true) }
    }

    fn upgrade_row(&self, run: &Run, offer: &Offer, garage: &Value, now: Option<i64>) -> Option<Entry> {
        let (has, most) = (count(&run.bought, &offer.id), self.ticket_shop().most(garage, offer));
        if most < 1 {
            return None;
        }
        let row = Entry::new(&format!("{BUY}{}", offer.id), &fitting::part_label(&self.catalogue, &offer.id).0).icon(&fitting::part_icon(&self.catalogue, &offer.id)).kind(Row::Step);
        let new = has > count(&run.bought_before, &offer.id);
        let row = row.ends(!new, !self.can_buy(run, offer));
        if has >= most {
            let row = row.value("Max", Role::Green);
            return Some(if new { row } else { row.greyed() });
        }
        let after = self.owned_with(run, &one_more(&run.bought, &offer.id, 1));
        let gain = self.perf_of(&after).zip(now).map(|(after, now)| after - now).filter(|g| *g != 0);
        let row = row.perf(&points(gain)).value(&format!("{has} of {most}   {}", tickets_text(offer.price)), if has > 0 { Role::Accent } else { Role::Ink });
        Some(if self.can_buy(run, offer) || new { row } else { row.greyed() })
    }

    pub(super) fn bought_upgrades(&self, run: &Run) -> Vec<Upgrade> {
        let (cat, garage, shop) = (&self.catalogue, self.run_record(&run.car), self.ticket_shop());
        run.bought
            .iter()
            .filter_map(|(id, n)| {
                let offer = run.offers.iter().find(|o| o.id == *id)?;
                let without = self.owned_with(run, &run.bought.iter().filter(|b| b.0 != *id).cloned().collect::<Vec<_>>());
                Some(Upgrade { icon: fitting::part_icon(cat, id), name: fitting::part_label(cat, id).0, level: 1 + n, top: 1 + shop.most(&garage, offer), change: self.part_change(id, &without, &self.profile.owned) })
            })
            .collect()
    }

    fn repair_row(&self, run: &Run) -> Entry {
        let row = Entry::new(&format!("{BUY}{REPAIR_ROW}"), "Repair to 100%").icon("repair").kind(Row::Step);
        if run.wrecked() {
            return row.desc(&format!("You wrecked the car: the repair took up to {}", tickets_text(self.repair_tickets()))).value("Repaired", Role::Green).greyed();
        }
        if run.repair {
            return row.value("Repaired", Role::Green).ends(false, true);
        }
        if !self.needs_repair() {
            return row.value("Not needed", Role::Muted).greyed();
        }
        let row = if self.car.damage.cooling_broken { row.desc("The radiator is damaged: the engine may overheat on the next stage") } else { row };
        let row = row.value(&tickets_text(self.repair_tickets()), Role::Gold).ends(true, false);
        if run.tickets >= self.repair_tickets() { row } else { row.greyed() }
    }
}
