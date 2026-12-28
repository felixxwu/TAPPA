//! The upgrade cards dealt between stages: which systems come up, the same for everyone in a rally, and how many tickets each costs.

use super::rng::Rng;
use crate::{fitting, Game};
use config::{Catalogue, Config};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const DEAL_SEED: u64 = 0x4341_5244_5350_494E;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub price: i64,
    pub sold: bool,
}

pub fn deal(all: &[String], open: impl Fn(&str) -> bool, n: usize, rng: &mut Rng, not_again: &[String]) -> Vec<String> {
    let mut order: Vec<String> = all.to_vec();
    rng.shuffle(&mut order);
    order.sort_by_key(|id| not_again.contains(id));
    order.into_iter().filter(|id| open(id)).take(n).collect()
}

pub fn price(c: &Config, gain: f64, stock_pi: f64) -> i64 {
    let share = gain / stock_pi.max(1.0) / c.f64("run_card_pi_share").max(1e-6);
    (share.round() as i64).clamp(c.f64("run_card_tickets_min") as i64, c.f64("run_card_tickets_max") as i64)
}

pub fn reroll_price(c: &Config, rerolls: i64) -> i64 {
    (c.f64("run_reroll_tickets") + c.f64("run_reroll_tickets_step") * rerolls as f64) as i64
}

pub fn level(owned: &Value, id: &str) -> i64 {
    fitting::level_on(owned, id).map_or(1, |level| if fitting::kit_mode(id).is_some() { 2 } else { level })
}

fn deck(cat: &Catalogue) -> Vec<String> {
    fitting::systems(cat).into_iter().chain([fitting::AWD_KIT.to_string()]).collect()
}

impl Game {
    pub fn card_pool(&self, car: &str, owned: &Value) -> Vec<String> {
        let mut pool = deck(&self.catalogue);
        pool.retain(|id| self.can_take(car, owned, id));
        pool
    }

    fn can_take(&self, car: &str, owned: &Value, id: &str) -> bool {
        if fitting::kit_mode(id) == Some(fitting::stock_mode(&self.catalogue, car)) {
            return false;
        }
        level(owned, id) < fitting::max_level(&self.catalogue, id, self.level_max())
    }

    pub fn deal_cards(&self, car: &str, owned: &Value, n: usize, rng: &mut Rng, not_again: &[String]) -> Vec<Card> {
        let ids = deal(&deck(&self.catalogue), |id| self.can_take(car, owned, id), n, rng, not_again);
        ids.into_iter().map(|id| Card { price: self.card_price(car, owned, &id), id, sold: false }).collect()
    }

    fn card_price(&self, car: &str, owned: &Value, id: &str) -> i64 {
        if let Some(price) = fitting::ticket_price(&self.catalogue, id) {
            return price;
        }
        let pi = |owned: &Value| self.raw_perf_of(owned).unwrap_or(0.0);
        price(&self.config, pi(&self.with_card(owned, id)) - pi(owned), pi(&fitting::record(car, &[])))
    }

    pub fn with_card(&self, owned: &Value, id: &str) -> Value {
        fitting::with_part(owned, id, level(owned, id) + 1)
    }
}

impl super::Run {
    pub(super) fn deal_rng(&self) -> Rng {
        Rng::new(self.seed ^ DEAL_SEED ^ ((self.k as u64 + 1) << 32) ^ self.rerolls as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn prices() -> Config {
        let mut c = Config::defaults();
        for (k, v) in [("run_card_pi_share", 0.1), ("run_card_tickets_min", 2.0), ("run_card_tickets_max", 6.0), ("run_reroll_tickets", 3.0), ("run_reroll_tickets_step", 2.0)] {
            c.set_num(k, v).unwrap();
        }
        c
    }

    #[test]
    fn a_card_costs_by_the_share_of_the_stock_pi_it_adds_within_the_bounds() {
        let c = prices();
        assert_eq!([0.0, 80.0, 124.0, 900.0].map(|gain| price(&c, gain, 200.0)), [2, 4, 6, 6]);
        assert_eq!(price(&c, 80.0, 400.0), 2, "a smaller share of a faster car");
        assert_eq!(price(&c, -30.0, 200.0), 2);
    }

    #[test]
    fn each_reroll_of_a_visit_is_dearer_than_the_last() {
        assert_eq!([0, 1, 2].map(|n| reroll_price(&prices(), n)), [3, 5, 7]);
    }

    #[test]
    fn players_are_dealt_the_same_cards_but_for_the_ones_a_car_cannot_take() {
        let all = ids(&["a", "b", "c", "d", "e", "f"]);
        for seed in 0..20 {
            let mine = deal(&all, |_| true, 3, &mut Rng::new(seed), &[]);
            let full = mine[1].clone();
            let theirs = deal(&all, |id| id != full, 3, &mut Rng::new(seed), &[]);
            assert_eq!((mine.len(), theirs.len()), (3, 3));
            assert_eq!([&theirs[0], &theirs[1]], [&mine[0], &mine[2]]);
            assert!(!mine.contains(&theirs[2]));
        }
    }

    #[test]
    fn a_reroll_deals_other_cards_while_there_are_any() {
        let all = ids(&["a", "b", "c", "d", "e"]);
        for seed in 0..20 {
            let next = deal(&all, |_| true, 3, &mut Rng::new(seed), &ids(&["a", "b", "c"]));
            assert!(next[..2].iter().all(|id| ["d", "e"].contains(&id.as_str())), "{next:?}");
            assert!(["a", "b", "c"].contains(&next[2].as_str()));
        }
    }

    #[test]
    fn a_kit_on_the_car_counts_as_taken() {
        let owned = fitting::record("x", &[(fitting::AWD_KIT.into(), 1), ("engine".into(), 2)]);
        assert_eq!([fitting::AWD_KIT, "engine", "tyres"].map(|id| level(&owned, id)), [2, 2, 1]);
    }
}
