//! Each owned car's bought parts and which of them are fitted, and what money they and a stage against a car come to.

use crate::{fitting, Game};
use serde_json::{json, Value};

pub(crate) const GARAGE_KEY: &str = "garage";

impl Game {
    fn garage_list(&self, car: &str, list: &str) -> Vec<String> {
        let ids = self.profile.get_setting(GARAGE_KEY).and_then(|g| g.get(car)).and_then(|c| c.get(list)).and_then(Value::as_array);
        ids.into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
    }

    pub fn bought_parts(&self, car: &str) -> Vec<String> {
        self.garage_list(car, "bought")
    }

    pub fn fitted_parts(&self, car: &str) -> Vec<String> {
        self.garage_list(car, "fitted")
    }

    pub fn garage_model(&self, car: &str) -> String {
        fitting::model_key(car, self.fitted_parts(car).iter().any(|p| p == "aero"))
    }

    fn save_parts(&mut self, car: &str, bought: Vec<String>, fitted: Vec<String>) {
        let mut all = self.profile.get_setting(GARAGE_KEY).cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
        all[car] = json!({"bought": bought, "fitted": fitted});
        self.profile.set_setting(GARAGE_KEY, all, 0.0);
    }

    pub fn part_slots(&self) -> usize {
        self.config.f64("run_part_slots") as usize
    }

    pub fn price_scale(&self, car: &str) -> f64 {
        let floor = self.config.f64("run_price_floor").max(1.0);
        ((self.car_price(car) as f64).max(floor) / floor).powf(self.config.f64("run_pay_price_exponent"))
    }

    pub fn part_price(&self, car: &str, part: &str) -> i64 {
        (fitting::base_price(&self.catalogue, part) * self.price_scale(car) / 100.0).round() as i64 * 100
    }

    pub fn can_fit(&self, car: &str, part: &str) -> bool {
        let fitted = self.fitted_parts(car);
        let swaps = fitted.iter().any(|f| fitting::part_type(f) == fitting::part_type(part));
        self.bought_parts(car).iter().any(|b| b == part) && !fitted.iter().any(|f| f == part) && (swaps || fitted.len() < self.part_slots())
    }

    pub fn toggle_part(&mut self, car: &str, part: &str) -> bool {
        let (bought, mut fitted) = (self.bought_parts(car), self.fitted_parts(car));
        if fitted.iter().any(|f| f == part) {
            fitted.retain(|f| f != part);
        } else if self.can_fit(car, part) {
            fitted.retain(|f| fitting::part_type(f) != fitting::part_type(part));
            fitted.push(part.into());
        } else {
            return false;
        }
        self.save_parts(car, bought, fitted);
        true
    }

    pub fn buy_part(&mut self, car: &str, part: &str) -> bool {
        let price = self.part_price(car, part);
        let mut bought = self.bought_parts(car);
        let sold = fitting::shop_parts(&self.catalogue, car).iter().any(|p| p == part);
        if !sold || !self.owns(car) || bought.iter().any(|b| b == part) || self.profile.money < price {
            return false;
        }
        self.profile.money -= price;
        bought.push(part.into());
        let fitted = self.fitted_parts(car);
        self.save_parts(car, bought, fitted);
        if self.can_fit(car, part) {
            self.toggle_part(car, part);
        }
        true
    }

    pub fn run_record(&self, car: &str) -> Value {
        let parts: Vec<(String, i64)> = self.fitted_parts(car).into_iter().map(|p| (p, 1)).collect();
        fitting::record(car, &parts)
    }

    pub fn perf_of(&self, owned: &Value) -> Option<i64> {
        let f = fitting::field(&self.catalogue, &self.authored, &self.config, owned)?;
        let car = super::game::sim_fielded(&self.config, &f.cfg);
        Some(super::perf::score(&car, self.config.f64("perf_ref_time_s")))
    }

    pub fn perf_of_car(&self, car: &str) -> Option<i64> {
        self.perf_of(&self.run_record(car))
    }

    pub fn perf_of_opponent(&self, id: &str, stage: usize) -> Option<i64> {
        let params = super::Params::from_config(&self.config);
        let mut car = super::game::stock_car(&self.catalogue, &self.authored, &self.config, id, "")?;
        car.ease(params.effort(stage) * super::game::ghost_effort(&self.catalogue, id));
        Some(super::perf::score(&car, self.config.f64("perf_ref_time_s")))
    }

    pub fn perf_range_text(&self, id: &str) -> String {
        let last = super::Params::from_config(&self.config).stages.saturating_sub(1);
        match (self.perf_of_opponent(id, 0), self.perf_of_opponent(id, last)) {
            (Some(a), Some(b)) if a != b => format!("PI {a}-{b}"),
            (Some(a), _) => format!("PI {a}"),
            _ => String::new(),
        }
    }

    pub fn perf_text(&self, car: &str) -> String {
        self.perf_of_car(car).map_or(String::new(), |p| format!("PI {p}"))
    }
}
