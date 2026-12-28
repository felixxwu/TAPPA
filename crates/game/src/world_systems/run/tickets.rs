//! What speeding tickets buy: small steps of a car's systems, each sized to raise the stock car's PI by the same share, and the car they add up to.

use crate::{fitting, Game};
use config::{Catalogue, Config};
use serde_json::Value;

const HALVINGS: usize = 14;
const SLACK: f64 = 1e-6;
const SHORT_STEP: f64 = 0.01;

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub id: String,
    pub share: f64,
    pub most: i64,
    pub price: i64,
    pub full_steps: f64,
}

pub struct Shop<'a> {
    pub cat: &'a Catalogue,
    pub authored: &'a Config,
    pub base: &'a Config,
}

impl Shop<'_> {
    pub fn offers(&self, car: &str, score: impl Fn(&Value) -> Option<f64>) -> Vec<Offer> {
        let stock = fitting::record(car, &[]);
        let Some(stock_pi) = score(&stock) else { return vec![] };
        let target = stock_pi * (1.0 + self.base.f64("run_ticket_pi_share"));
        let most = (self.base.f64("run_ticket_steps_max") as i64).max(1);
        fitting::ticket_systems(self.cat, car)
            .into_iter()
            .filter_map(|id| {
                let number = |key: &str| fitting::ticket_number(self.cat, &id, key);
                let usual = self.base.f64("run_level_max") as i64;
                let full_steps = number("ticket_levels").unwrap_or(fitting::max_level(self.cat, &id, usual) - 1) as f64;
                let raised = |share: f64| fitting::with_steps(&stock, &id, share * full_steps);
                let (share, most, price) = if let Some(price) = number("tickets") {
                    (1.0, 1, price)
                } else if let Some(steps) = number("ticket_steps") {
                    if !self.differs(&stock, &raised(1.0)) {
                        return None;
                    }
                    (1.0 / steps.max(1) as f64, steps.max(1), 1)
                } else {
                    if score(&raised(1.0))? <= stock_pi {
                        return None;
                    }
                    let share = share_for(target, |share| score(&raised(share)).unwrap_or(stock_pi));
                    (share, whole_steps(1.0, share, most), 1)
                };
                Some(Offer { id, share, most, price, full_steps })
            })
            .collect()
    }

    fn differs(&self, before: &Value, after: &Value) -> bool {
        let fitted = |owned: &Value| fitting::field(self.cat, self.authored, self.base, owned).map(|f| f.cfg.to_json());
        fitted(before) != fitted(after)
    }

    pub fn most(&self, garage: &Value, offer: &Offer) -> i64 {
        whole_steps(self.open_share(garage, offer), offer.share, offer.most)
    }

    pub fn fitted(&self, garage: &Value, offers: &[Offer], bought: &[(String, i64)]) -> Value {
        let mut owned = garage.clone();
        for (id, n) in bought {
            let Some(offer) = offers.iter().find(|o| o.id == *id) else { continue };
            let open = self.open_share(garage, offer);
            let n = (*n).min(self.most(garage, offer));
            if n < 1 {
                continue;
            }
            owned = if fitting::kit_mode(id).is_some() {
                fitting::with_part(&owned, id, 1)
            } else {
                fitting::with_steps(&owned, id, fitting::steps_on(garage, id) + (n as f64 * offer.share).min(open) * offer.full_steps)
            };
        }
        owned
    }

    fn open_share(&self, garage: &Value, offer: &Offer) -> f64 {
        let whole = fitting::kit_mode(&offer.id).is_some() && fitting::level_on(garage, &offer.id).is_some()
            || fitting::part_of(self.cat, &offer.id).is_some_and(|parent| fitting::steps_on(garage, parent) > 0.0);
        if whole { 0.0 } else { (1.0 - fitting::steps_on(garage, &offer.id) / offer.full_steps.max(SLACK)).max(0.0) }
    }
}

fn whole_steps(open: f64, share: f64, most: i64) -> i64 {
    if open <= SLACK { 0 } else { ((open / share + SHORT_STEP) as i64).clamp(1, most) }
}

fn share_for(target: f64, score: impl Fn(f64) -> f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..HALVINGS {
        let mid = (lo + hi) * 0.5;
        if score(mid) < target { lo = mid } else { hi = mid }
    }
    hi
}

impl Game {
    pub fn ticket_shop(&self) -> Shop<'_> {
        Shop { cat: &self.catalogue, authored: &self.authored, base: &self.config }
    }

    pub fn ticket_offers(&self, car: &str) -> Vec<Offer> {
        self.ticket_shop().offers(car, |owned| self.raw_perf_of(owned))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Made {
        cat: Catalogue,
        base: Config,
        car: String,
    }

    impl Made {
        fn new() -> Made {
            let mut cat = Catalogue::authored();
            cat.parts = config::Value::from_json(&json!({
                "boosts": [
                    {"id": "engine", "system": "power", "step": "run_engine_level_step"},
                    {"id": "tyres", "system": "grip", "step": "run_tyre_level_step"},
                    {"id": "armour", "system": "hp", "max": 2, "tickets": 5},
                    {"id": "gearbox", "system": "gearbox", "step": "run_gearbox_shift_s", "max": 2},
                    {"id": "shifts", "system": "gearbox", "step": "run_gearbox_shift_s", "max": 2, "part_of": "gearbox"},
                    {"id": "diff", "system": "diff", "max": 2, "part_of": "gearbox", "ticket_steps": 4},
                    {"id": "aero", "levelled": {"downforce": "run_boost_downforce_n"}, "follows": "engine"}
                ],
                "kits": [{"mode": 0, "mass_kg": 0}, {"mode": 1, "mass_kg": 0, "tickets": 3}]
            }));
            let mut spec = cat.cars[0].to_json();
            (spec["drive_mode"], spec["diff_lock_axle"]) = (json!(0), json!(0.1));
            cat.cars[0] = config::Value::from_json(&spec);
            let mut base = Config::defaults();
            for (key, value) in [("run_level_max", 3.0), ("run_engine_level_step", 0.25), ("run_tyre_level_step", 0.005), ("run_ticket_pi_share", 0.1), ("run_ticket_steps_max", 12.0), ("diff_lock_rwd", 0.5)] {
                base.set_num(key, value).unwrap();
            }
            let car = spec["id"].as_str().unwrap().to_string();
            Made { cat, base, car }
        }

        fn shop(&self) -> Shop<'_> {
            Shop { cat: &self.cat, authored: &self.base, base: &self.base }
        }

        fn cfg(&self, owned: &Value) -> Config {
            fitting::field(&self.cat, &self.base, &self.base, owned).unwrap().cfg
        }

        fn stock(&self) -> Value {
            fitting::record(&self.car, &[])
        }

        fn score(&self, owned: &Value) -> Option<f64> {
            let (now, stock) = (self.cfg(owned), self.cfg(&self.stock()));
            let ratio = |key: &str| now.f64(key) / stock.f64(key);
            Some(100.0 * ratio("peak_torque") * ratio("wheel_friction_slip_front"))
        }

        fn offers(&self) -> Vec<Offer> {
            self.shop().offers(&self.car, |owned| self.score(owned))
        }
    }

    fn offer<'a>(offers: &'a [Offer], id: &str) -> &'a Offer {
        offers.iter().find(|o| o.id == id).unwrap_or_else(|| panic!("{id} is offered"))
    }

    fn bought(id: &str, n: i64) -> [(String, i64); 1] {
        [(id.to_string(), n)]
    }

    #[test]
    fn a_ticket_adds_the_same_share_of_the_stock_score_until_the_full_effect_runs_out() {
        let made = Made::new();
        let offers = made.offers();
        let engine = offer(&offers, "engine");
        assert_eq!((engine.most, engine.price), (5, 1), "half as much again, a tenth at a time");
        for n in 1..=5 {
            let score = made.score(&made.shop().fitted(&made.stock(), &offers, &bought("engine", n))).unwrap();
            assert!((score - (100.0 + 10.0 * n as f64)).abs() < 0.1, "{n} tickets score {score}");
        }
    }

    #[test]
    fn a_system_too_weak_for_one_step_sells_its_full_effect_for_one_ticket() {
        let made = Made::new();
        let offers = made.offers();
        let tyres = offer(&offers, "tyres");
        assert_eq!((tyres.share, tyres.most), (1.0, 1));
        assert_eq!(made.shop().fitted(&made.stock(), &offers, &bought("tyres", 9)), fitting::with_part(&made.stock(), "tyres", 3));
    }

    #[test]
    fn small_steps_stop_at_the_most_tickets_a_system_takes() {
        let mut made = Made::new();
        made.base.set_num("run_ticket_pi_share", 0.01).unwrap();
        assert_eq!(offer(&made.offers(), "engine").most, 12);
    }

    #[test]
    fn a_garage_part_stays_and_leaves_fewer_steps_to_buy() {
        let made = Made::new();
        let (shop, offers) = (made.shop(), made.offers());
        let garage = fitting::with_part(&made.stock(), "engine", 2);
        let engine = offer(&offers, "engine");
        assert_eq!(shop.most(&garage, engine), 2);
        assert_eq!(shop.fitted(&garage, &offers, &[]), garage);
        let steps = fitting::steps_on(&shop.fitted(&garage, &offers, &bought("engine", 1)), "engine");
        assert!((steps - (1.0 + engine.share * 2.0)).abs() < 1e-9, "{steps}");
        assert_eq!(shop.most(&fitting::with_part(&made.stock(), "engine", 3), engine), 0);
    }

    #[test]
    fn whole_parts_cost_several_tickets_once() {
        let made = Made::new();
        let (shop, offers) = (made.shop(), made.offers());
        assert_eq!((offer(&offers, "armour").price, offer(&offers, "armour").most), (5, 1));
        assert_eq!((offer(&offers, fitting::AWD_KIT).price, offer(&offers, fitting::AWD_KIT).most), (3, 1));
        let both = shop.fitted(&made.stock(), &offers, &[("armour".into(), 1), (fitting::AWD_KIT.into(), 1)]);
        let f = fitting::field(&made.cat, &made.base, &made.base, &both).unwrap();
        assert_eq!((f.invulnerable, f.drive_mode), (true, 1));
        assert_eq!(shop.most(&both, offer(&offers, fitting::AWD_KIT)), 0);
    }

    #[test]
    fn the_diff_tightens_by_hand_set_steps_from_the_cars_own_lock() {
        let made = Made::new();
        let (shop, offers) = (made.shop(), made.offers());
        let lock = |n: i64| made.cfg(&shop.fitted(&made.stock(), &offers, &bought("diff", n))).f64("diff_lock_axle");
        for (n, expected) in [(0, 0.1), (1, 0.2), (2, 0.3), (4, 0.5)] {
            assert!((lock(n) - expected).abs() < 1e-9, "{n} tickets lock {}", lock(n));
        }
    }

    #[test]
    fn the_garage_gearbox_is_never_offered_and_already_holds_both_of_its_halves() {
        let made = Made::new();
        let offers = made.offers();
        assert!(offers.iter().all(|o| o.id != "gearbox"));
        let garage = fitting::with_part(&made.stock(), "gearbox", 2);
        assert_eq!(made.shop().most(&garage, offer(&offers, "diff")), 0);
        assert!(fitting::systems(&made.cat).iter().all(|id| id != "shifts" && id != "diff"), "the garage still sells one gearbox");
    }

    #[test]
    fn quicker_shifts_come_a_little_at_a_time_and_end_at_the_garage_gearbox() {
        let made = Made::new();
        let at = |id: &str, steps: f64| made.cfg(&fitting::with_steps(&made.stock(), id, steps));
        let (stock, half, full, garage) = (made.cfg(&made.stock()), at("shifts", 0.5), at("shifts", 1.0), at("gearbox", 1.0));
        assert!(stock.f64("shift_time") > half.f64("shift_time") && half.f64("shift_time") > full.f64("shift_time"));
        assert_eq!((full.f64("shift_time"), full.get("gear_ratios")), (garage.f64("shift_time"), garage.get("gear_ratios")));
    }

    #[test]
    fn a_following_part_grows_by_the_same_share_as_its_system() {
        let made = Made::new();
        let garage = fitting::with_part(&made.stock(), "aero", 1);
        let downforce = |steps: f64| made.cfg(&fitting::with_steps(&garage, "engine", steps)).f64("downforce_front");
        let (none, half, one) = (downforce(0.0), downforce(0.5), downforce(1.0));
        assert!(one > none && (half - (none + one) * 0.5).abs() < 1e-9, "{none} {half} {one}");
    }
}
