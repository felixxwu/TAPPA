//! The upgrade cards between stages: buying them with speeding tickets, dealing new ones, and mending the car.

use super::{points, Entry, Popup, RunPage, Screen, LIMPING_HP};
use crate::fitting;
use crate::pages::common::Strip;
use crate::pages::confirm::{Action, ConfirmSpec};
use crate::pages::ready::Upgrade;
use crate::world_systems::run::cards::{self, Card};
use crate::world_systems::run::{compare, perf, Phase, Run};
use crate::Game;
use ui::theme::Role;

const CARD: &str = "card:";
pub const REROLL: &str = "reroll";
pub const REPAIR: &str = "repair";
const CONTINUE: &str = "continue";

fn tickets_text(n: i64) -> String {
    format!("{n} ticket{}", if n == 1 { "" } else { "s" })
}

impl Game {
    pub(super) fn open_upgrades(&mut self) {
        self.with_run(|game, run| {
            run.advance();
            if run.phase == Phase::Upgrades {
                if run.cards.is_empty() {
                    game.deal_to(run, &[]);
                }
                let repair = *run.repair_price.get_or_insert((game.config.f64("run_ticket_repair") as i64).min(run.tickets));
                if run.wrecked() && game.needs_repair() {
                    run.tickets -= repair;
                    game.mend();
                }
            }
            game.save_run(run);
        });
        self.run_goto(Screen::Upgrades);
    }

    fn deal_to(&mut self, run: &mut Run, not_again: &[String]) {
        run.cards = self.deal_cards(&run.car, &self.profile.owned, run.params.cards, &mut run.deal_rng(), not_again);
        self.systems.run_deal += 1;
    }

    pub(super) fn upgrades_key(&mut self, key: &str) {
        match key {
            "run:cancel" => self.systems.popup = None,
            "run:buy" => {
                if let Some(Popup::BuyCard(id)) = self.systems.popup.take() {
                    self.shop(|game, run| game.buy_card(run, &id));
                }
            }
            _ if self.systems.popup.is_some() => return,
            CONTINUE => return self.leave_upgrades(),
            "save_quit" => return self.run_save_quit(),
            REROLL => self.shop(Game::reroll),
            REPAIR => self.shop(Game::buy_repair),
            _ => {
                let Some(id) = key.strip_prefix(CARD) else { return };
                let buyable = self.systems.run().is_some_and(|run| run.cards.iter().any(|c| c.id == id && can_buy(run, c)));
                if buyable {
                    self.systems.popup = Some(Popup::BuyCard(id.to_string()));
                }
            }
        }
        self.run_bump();
    }

    fn shop(&mut self, spend: impl FnOnce(&mut Game, &mut Run) -> bool) {
        self.with_run(|game, run| {
            if run.phase == Phase::Upgrades && spend(game, run) {
                game.save_run(run);
            }
        });
    }

    fn buy_card(&mut self, run: &mut Run, id: &str) -> bool {
        let Some(i) = run.cards.iter().position(|c| c.id == id && can_buy(run, c)) else { return false };
        run.tickets -= run.cards[i].price;
        run.cards[i].sold = true;
        let lost = self.car.damage.max_hp - self.car.damage.hp;
        self.profile.owned = self.with_card(&self.profile.owned, id);
        fitting::apply(self);
        let d = &mut self.car.damage;
        d.carry_hp(d.max_hp - lost);
        self.hear_fit();
        true
    }

    fn reroll(&mut self, run: &mut Run) -> bool {
        let price = cards::reroll_price(&self.config, run.rerolls);
        if run.tickets < price || !self.has_other_cards(run) {
            return false;
        }
        run.tickets -= price;
        run.rerolls += 1;
        let shown: Vec<String> = run.cards.iter().map(|c| c.id.clone()).collect();
        self.deal_to(run, &shown);
        true
    }

    fn has_other_cards(&self, run: &Run) -> bool {
        self.card_pool(&run.car, &self.profile.owned).iter().any(|id| run.cards.iter().all(|c| c.sold || c.id != *id))
    }

    fn buy_repair(&mut self, run: &mut Run) -> bool {
        let price = run.repair_price.unwrap_or(0);
        if run.tickets < price || !self.needs_repair() {
            return false;
        }
        run.tickets -= price;
        self.mend();
        self.hear_fit();
        true
    }

    fn mend(&mut self) {
        self.car.damage.repair();
        self.car.damage.engine_temp = 0.0;
    }

    fn needs_repair(&self) -> bool {
        let d = &self.car.damage;
        d.hp < d.max_hp || d.cooling_broken || d.dents.any() || d.wheel_toe.iter().any(|t| *t != 0.0)
    }

    fn leave_upgrades(&mut self) {
        if self.systems.run_mut().is_some_and(Run::move_on) {
            self.run_next_stage();
        }
    }

    fn rallies_text(&self, pi: Option<i64>) -> String {
        let open = |id: &str| pi.and_then(|pi| self.pi_off_range(pi, id)) == Some(0);
        let numbers: Vec<String> = self.ranked_opponents().iter().enumerate().filter(|(_, (_, id))| open(id)).map(|(n, _)| (n + 1).to_string()).collect();
        if numbers.is_empty() { "No rallies".into() } else { format!("Rallies {}", numbers.join(", ")) }
    }

    pub(super) fn upgrades_page(&self, run: &Run, page: &mut RunPage) {
        page.title = "Upgrades".into();
        page.strip = Some(Strip { stages: run.params.stages, done: run.k + 1, current: None });
        page.next_weather = run.params.weather_for(run.k + 1).into();
        let pi = |pi: Option<i64>| pi.map_or("-".into(), |pi| pi.to_string());
        let own_pi = self.perf_of(&self.profile.owned);
        page.header = vec![format!("{} to spend", tickets_text(run.tickets)), format!("Your PI {}\n{}", pi(own_pi), self.rallies_text(own_pi)), format!("Boss PI {}", pi(self.boss_pi(run).map(perf::shown)))];
        page.header_roles = vec![Role::Gold, Role::Accent, Role::Red];
        page.entries = run.cards.iter().map(|c| self.priced_card(run, c)).collect();
        page.selected = 1;
        page.deal = self.systems.run_deal;
        page.reel = self.card_pool(&run.car, &self.profile.owned).iter().map(|id| self.upgrade_card(run, id)).collect();
        page.under_cards = vec![self.reroll_button(run), self.repair_button(run)];
        page.actions = vec![Entry::new(CONTINUE, "Continue").main()];
        if self.systems.lobby().is_none() {
            page.left_actions = vec![Entry::new("save_quit", "Save & quit")];
        }
        if let Some(Popup::BuyCard(id)) = &self.systems.popup {
            page.confirm = run.cards.iter().find(|c| c.id == *id).map(|c| self.buy_popup(run, c));
        }
    }

    fn buy_popup(&self, run: &Run, card: &Card) -> ConfirmSpec {
        let (label, owned) = (fitting::part_label(&self.catalogue, &card.id).0, &self.profile.owned);
        ConfirmSpec {
            title: format!("Buy {}?", fitting::mid_sentence(&label)),
            body: format!("{}. You have {}.", tickets_text(card.price), run.tickets),
            stats: compare::sheet(self, owned, &self.with_card(owned, &card.id)),
            actions: vec![Action::new("Cancel", "run:cancel"), Action::new("Buy", "run:buy")],
            default_index: 1,
            back_index: 0,
        }
    }

    fn upgrade_card(&self, run: &Run, id: &str) -> Entry {
        let (at, owned) = (cards::level(&self.profile.owned, id), &self.profile.owned);
        let after = self.with_card(owned, id);
        let gain = points(self.perf_of(&after).zip(self.perf_of(owned)).map(|(b, a)| b - a));
        let mut e = Entry::new(&format!("{CARD}{id}"), &fitting::part_label(&self.catalogue, id).0).icon(&fitting::part_icon(&self.catalogue, id)).desc(&format!("{} ({gain})", self.part_change(id, owned, &after)));
        let top = fitting::max_level(&self.catalogue, id, run.params.level_max);
        e.perf = format!("Level {} -> {}", at - 1, if at + 1 >= top { "Max".to_string() } else { at.to_string() });
        let too: Vec<String> = self.fitted_parts(&run.car).iter().filter(|p| fitting::follows(&self.catalogue, p) == Some(id)).map(|p| fitting::part_label(&self.catalogue, p).0).collect();
        if !too.is_empty() {
            e.subtitle = format!("{} too", too.join(", "));
        }
        e
    }

    fn priced_card(&self, run: &Run, card: &Card) -> Entry {
        if card.sold {
            let (label, _) = fitting::part_label(&self.catalogue, &card.id);
            return Entry::new(&format!("{CARD}{}", card.id), &label).icon(&fitting::part_icon(&self.catalogue, &card.id)).value("Sold", Role::Green).greyed();
        }
        let affordable = can_buy(run, card);
        let e = self.upgrade_card(run, &card.id).value(&tickets_text(card.price), if affordable { Role::Gold } else { Role::Red });
        if affordable { e } else { e.greyed() }
    }

    fn reroll_button(&self, run: &Run) -> Entry {
        let price = cards::reroll_price(&self.config, run.rerolls);
        let e = Entry::new(REROLL, "Reroll").icon("dice");
        if !self.has_other_cards(run) {
            return e.value("None left", Role::Muted).greyed();
        }
        let e = e.value(&tickets_text(price), Role::Gold);
        if run.tickets >= price { e } else { e.greyed() }
    }

    fn repair_button(&self, run: &Run) -> Entry {
        let d = &self.car.damage;
        let e = Entry::new(REPAIR, &format!("Repair {}%", compare::health_percent(d.hp.max(LIMPING_HP) / d.max_hp.max(1e-9)))).icon("repair");
        if !self.needs_repair() {
            return e.value(if run.wrecked() { "Mended" } else { "Not needed" }, Role::Muted).greyed();
        }
        let price = run.repair_price.unwrap_or(0);
        let e = e.value(&if price == 0 { "Free".into() } else { tickets_text(price) }, Role::Gold);
        if run.tickets >= price { e } else { e.greyed() }
    }

    pub(super) fn bought_upgrades(&self, run: &Run) -> Vec<Upgrade> {
        let (cat, owned, start) = (&self.catalogue, &self.profile.owned, self.run_record(&run.car));
        fitting::systems(cat)
            .into_iter()
            .chain([fitting::AWD_KIT.to_string()])
            .map(|id| (cards::level(owned, &id), id))
            .filter(|(level, id)| *level > cards::level(&start, id))
            .map(|(level, id)| {
                let before = fitting::with_part_from(owned, &start, &id);
                Upgrade { icon: fitting::part_icon(cat, &id), name: fitting::part_label(cat, &id).0, level, top: fitting::max_level(cat, &id, run.params.level_max), change: self.part_change(&id, &before, owned) }
            })
            .collect()
    }
}

fn can_buy(run: &Run, card: &Card) -> bool {
    !card.sold && run.tickets >= card.price
}
