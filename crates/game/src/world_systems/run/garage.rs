//! Each owned car's bought parts and which of them are fitted, and what money they and a stage against a car come to.

use crate::world_systems::roads::RoadMap;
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
        let parts = self.fitted_parts(car);
        fitting::model_key(car, parts.iter().any(|p| p == "aero"), parts.iter().filter_map(|p| fitting::kit_mode(p)).last())
    }

    fn save_parts(&mut self, car: &str, bought: Vec<String>, fitted: Vec<String>) {
        let mut all = self.profile.get_setting(GARAGE_KEY).cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
        all[car] = json!({"bought": bought, "fitted": fitted});
        self.profile.set_setting(GARAGE_KEY, all, 0.0);
    }

    pub(crate) fn split_one_off_swaps(&mut self) {
        for car in self.profile.models().map(String::from).collect::<Vec<_>>() {
            let mut bought = self.bought_parts(&car);
            let Some(at) = bought.iter().position(|b| b == fitting::SWAP) else { continue };
            let fitted = self.fitted_parts(&car);
            match fitted.iter().find(|f| fitting::part_type(f) == fitting::SWAP) {
                Some(engine) => bought[at] = engine.clone(),
                None => {
                    bought.remove(at);
                    self.profile.money += self.engine_price(&car);
                }
            }
            self.save_parts(&car, bought, fitted);
        }
    }

    pub(crate) fn refund_off_sale_parts(&mut self) {
        for car in self.profile.models().map(String::from).collect::<Vec<_>>() {
            let (gone, kept): (Vec<_>, Vec<_>) = self.bought_parts(&car).into_iter().partition(|p| fitting::off_sale(&self.catalogue, p));
            if gone.is_empty() {
                continue;
            }
            self.profile.money += gone.iter().map(|p| self.part_price(&car, p)).sum::<i64>();
            let fitted = self.fitted_parts(&car).into_iter().filter(|p| !gone.contains(p)).collect();
            self.save_parts(&car, kept, fitted);
        }
    }

    pub fn part_slots(&self) -> usize {
        self.config.f64("run_part_slots") as usize
    }

    fn money_scale(&self, pi: Option<i64>) -> f64 {
        let (reference, doubling) = (self.config.f64("run_money_pi_reference"), self.config.f64("run_money_pi_doubling"));
        ((pi.unwrap_or(0) as f64 - reference) / doubling).exp2()
    }

    pub fn pay_mult(&self, pi: Option<i64>) -> f64 {
        self.money_scale(pi).max(1.0)
    }

    pub fn opponent_pay_mult(&self, opponent: &str) -> f64 {
        self.pay_mult(self.stock_pi(opponent))
    }

    pub(crate) fn stock_pi(&self, car: &str) -> Option<i64> {
        self.perf_of(&fitting::record(car, &[]))
    }

    pub fn part_price(&self, car: &str, part: &str) -> i64 {
        if let Some(donor) = fitting::donor_in(part) {
            return self.engine_price(donor);
        }
        let points = fitting::price_pi(&self.catalogue, part).unwrap_or_else(|| self.stock_gain(car, part) as f64).max(self.config.f64("run_part_min_pi"));
        rounded(points * self.config.f64("run_part_price_per_pi") * self.money_scale(self.stock_pi(car)))
    }

    fn engine_price(&self, donor: &str) -> i64 {
        rounded(self.config.f64("run_swap_price") * self.money_scale(self.stock_pi(donor)))
    }

    pub(crate) fn engine_id(&self, car: &str) -> Option<&str> {
        fitting::engine_of(&self.catalogue, car)?.get("id").and_then(config::Value::as_str)
    }

    pub(crate) fn bought_engine(&self, car: &str, donor: &str) -> Option<String> {
        let engine = self.engine_id(donor)?;
        self.bought_parts(car).into_iter().find(|b| fitting::donor_in(b).and_then(|d| self.engine_id(d)) == Some(engine))
    }

    pub(crate) fn engine_choices(&self, car: &str) -> Vec<(String, bool)> {
        let mut cars = self.catalogue_ids();
        cars.sort_by_cached_key(|id| (self.bought_engine(car, id).as_deref() != Some(&fitting::swap_part(id)), !self.owns(id), self.stock_pi(id), id.clone()));
        let mut seen = vec![self.engine_id(car)];
        let mut out: Vec<(String, bool)> = cars
            .into_iter()
            .filter(|id| {
                let engine = self.engine_id(id);
                let new = engine.is_some() && !seen.contains(&engine);
                seen.push(engine);
                new
            })
            .map(|id| {
                let owned = self.owns(&id);
                (id, owned)
            })
            .collect();
        out.sort_by_cached_key(|(id, owned)| (!owned, self.stock_pi(id), id.clone()));
        out
    }

    fn stock_gain(&self, car: &str, part: &str) -> i64 {
        let with = self.perf_of(&fitting::record(car, &[(part.to_string(), self.part_level(part))]));
        with.zip(self.stock_pi(car)).map_or(0, |(new, stock)| new - stock)
    }

    pub fn part_gain(&self, car: &str, part: &str) -> Option<i64> {
        let now = self.run_record(car);
        let fitted = self.fitted_parts(car).into_iter().find(|f| f == part || part == fitting::SWAP && fitting::part_type(f) == fitting::SWAP);
        if let Some(f) = fitted {
            return Some(self.perf_of(&now)? - self.perf_of(&fitting::without_part(&now, &f))?);
        }
        let with = |id: &str| self.perf_of(&fitting::with_part(&now, id, self.part_level(id)));
        let after = if part == fitting::SWAP { self.swap_donors(car).iter().filter_map(|d| with(&fitting::swap_part(d))).max() } else { with(part) };
        Some(after? - self.perf_of(&now)?)
    }

    pub fn fitted_gain(&self, car: &str) -> Option<i64> {
        Some(self.perf_of_car(car)? - self.stock_pi(car)?)
    }

    pub fn has_free_slot(&self, car: &str, part: &str) -> bool {
        let fitted = self.fitted_parts(car);
        let swaps = fitted.iter().any(|f| fitting::part_type(f) == fitting::part_type(part));
        swaps || fitted.len() < self.part_slots()
    }

    pub fn can_fit(&self, car: &str, part: &str) -> bool {
        part != fitting::SWAP && self.bought_parts(car).iter().any(|b| b == part) && !self.fitted_parts(car).iter().any(|f| f == part) && self.has_free_slot(car, part)
    }

    pub(crate) fn hear_fit(&mut self) {
        self.audio.play_message("fit_part");
    }

    pub fn toggle_part(&mut self, car: &str, part: &str) -> bool {
        let done = self.switch_part(car, part);
        if done {
            self.hear_fit();
        }
        done
    }

    fn switch_part(&mut self, car: &str, part: &str) -> bool {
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
        let (sold, had) = match fitting::donor_in(part) {
            Some(donor) => (self.swap_donors(car).iter().any(|d| d == donor), self.bought_engine(car, donor).is_some()),
            None => (part != fitting::SWAP && fitting::shop_items(&self.catalogue, car).iter().any(|p| p == part), bought.iter().any(|b| b == part)),
        };
        if !sold || had || !self.owns(car) || self.profile.money < price {
            return false;
        }
        self.profile.money -= price;
        bought.push(part.into());
        let fitted = self.fitted_parts(car);
        self.save_parts(car, bought, fitted);
        if self.can_fit(car, part) {
            self.switch_part(car, part);
        }
        self.hear_fit();
        true
    }

    pub fn swap_donors(&self, car: &str) -> Vec<String> {
        self.profile.models().map(String::from).filter(|id| self.engine_id(id).is_some() && self.engine_id(id) != self.engine_id(car)).collect()
    }

    pub fn fit_engine(&mut self, car: &str, donor: &str) -> bool {
        let (bought, mut fitted) = (self.bought_parts(car), self.fitted_parts(car));
        let own = donor == car;
        if !own && !(self.bought_engine(car, donor).is_some() && self.has_free_slot(car, fitting::SWAP) && self.swap_donors(car).iter().any(|d| d == donor)) {
            return false;
        }
        fitted.retain(|f| fitting::part_type(f) != fitting::SWAP);
        if !own {
            fitted.push(fitting::swap_part(donor));
        }
        self.save_parts(car, bought, fitted);
        self.hear_fit();
        true
    }

    pub fn part_level(&self, part: &str) -> i64 {
        if fitting::is_system(&self.catalogue, part) { 2 } else { 1 }
    }

    pub fn run_record(&self, car: &str) -> Value {
        let parts: Vec<(String, i64)> = self.fitted_parts(car).into_iter().map(|p| {
            let level = self.part_level(&p);
            (p, level)
        }).collect();
        fitting::record(car, &parts)
    }

    pub fn perf_of(&self, owned: &Value) -> Option<i64> {
        self.raw_perf_of(owned).map(super::perf::shown)
    }

    pub fn raw_perf_of(&self, owned: &Value) -> Option<f64> {
        let key = owned.to_string();
        if let Some(pi) = self.systems.pi_cache.lock().unwrap().get(&key) {
            return Some(*pi);
        }
        let f = fitting::field(&self.catalogue, &self.authored, &self.config, owned)?;
        let car = super::game::sim_fielded(&self.config, &f.cfg);
        let pi = super::perf::raw(&car, self.perf_benchmark(), super::perf::Scale::from_config(&self.config));
        if self.systems.perf_route.get().is_some() {
            self.systems.pi_cache.lock().unwrap().insert(key, pi);
        }
        Some(pi)
    }

    pub fn perf_benchmark(&self) -> &super::perf::Benchmark {
        if let Some(b) = self.systems.perf_route.get() {
            return b;
        }
        let line = match self.systems.perf_job.lock().unwrap().take() {
            Some(job) => job.join().ok().flatten(),
            None => self.streamer.as_ref().zip(self.road_map()).and_then(|(s, map)| perf_line(&s.terrain, &map, &self.config)),
        };
        match line.and_then(|l| self.finish_perf_route(l)) {
            Some(b) => self.systems.perf_route.get_or_init(|| b),
            None => super::perf::fallback(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn perf_warm(&self) {
        let mut job = self.systems.perf_job.lock().unwrap();
        if job.is_some() || self.systems.perf_route.get().is_some() {
            return;
        }
        if let Some((s, map)) = self.streamer.as_ref().zip(self.road_map()) {
            let (terrain, config) = (s.terrain.clone(), self.config.clone());
            *job = Some(std::thread::spawn(move || perf_line(&terrain, &map, &config)));
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn perf_warm(&self) {}

    fn finish_perf_route(&self, raced: PerfLine) -> Option<super::perf::Benchmark> {
        let local = raced.line.iter().map(|&p| super::game::snowless_road_grip(self, p)).collect();
        Some(super::perf::Benchmark { line: raced.line, height: raced.height, local })
    }

    pub fn perf_of_car(&self, car: &str) -> Option<i64> {
        self.perf_of(&self.run_record(car))
    }

    pub fn boss_pi(&self, run: &super::Run) -> Option<f64> {
        self.rally_pi(&run.opponent, run.params.traps_before_boss(run.k))
    }

    fn rally_pi(&self, opponent: &str, trap_stages: usize) -> Option<f64> {
        let [min, max] = self.entry_range(opponent)?;
        Some((min + max) as f64 / 2.0 * self.config.f64("run_rival_growth").powi(trap_stages as i32))
    }

    fn effort_to_reach(&self, car: &str, pi: f64) -> Option<f64> {
        let car = super::game::stock_car(&self.catalogue, &self.authored, &self.config, car, "")?;
        Some(super::perf::effort_for(&car, self.perf_benchmark(), super::perf::Scale::from_config(&self.config), pi))
    }

    pub fn trap_car(&self, run: &super::Run) -> Option<super::target::Car> {
        let mut car = super::game::stock_car(&self.catalogue, &self.authored, &self.config, &run.opponent, run.params.weather_for(run.k))?;
        car.grip *= self.config.f64("run_draw_brake_grip");
        car.ease(self.effort_to_reach(&run.opponent, self.rally_pi(&run.opponent, run.params.traps_before(run.k))?)?);
        Some(car)
    }

    pub fn rival_effort(&self, run: &super::Run) -> Option<f64> {
        self.effort_to_reach(&run.opponent, self.boss_pi(run)?)
    }

    pub fn perf_text(&self, car: &str) -> String {
        self.perf_of_car(car).map_or(String::new(), |p| format!("PI {p}"))
    }
}

fn rounded(price: f64) -> i64 {
    let price = price.round().max(1.0) as i64;
    let step = 10i64.pow(price.ilog10().saturating_sub(2));
    (price + step / 2) / step * step
}

pub(crate) struct PerfLine {
    line: Vec<[f32; 2]>,
    height: Vec<f32>,
}

fn perf_line(terrain: &terrain::Terrain, map: &RoadMap, c: &config::Config) -> Option<PerfLine> {
    use super::stage::{self, Graph};
    let pos = &map.pos;
    if pos.len() < 2 {
        return None;
    }
    let height: Vec<f32> = pos.iter().map(|p| terrain.bake.height(p[0] as f64, p[1] as f64) as f32).collect();
    let g = Graph { pos, adj: &map.adj, height: &height };
    let params = super::Params::from_config(c);
    let mut rng = super::rng::Rng::new(super::perf::SEED);
    let spent = std::collections::HashSet::new();
    let mut best: Option<(usize, stage::Stage)> = None;
    let mut found = 0;
    for _ in 0..super::perf::CANDIDATES * 40 {
        if let Some(st) = stage::build(&g, rng.below(pos.len()), None, super::perf::STAGE_M, params.clear_m, params.tail_m, &spent, &mut rng).and_then(|st| stage::start_on_straight(&g, st)) {
            let v = super::perf::variety(&st.line);
            if best.as_ref().is_none_or(|b| v > b.0) {
                best = Some((v, st));
            }
            found += 1;
            if found >= super::perf::CANDIDATES {
                break;
            }
        }
    }
    let stage = best?.1;
    let line = super::target::Line { margin_m: c.f64("run_line_margin_m") as f32, iters: c.f64("run_line_iters") as usize, shortness: c.f64("run_line_shortness") as f32 };
    let widths = stage::widths(&terrain.bake.roads.sw, &stage.ids);
    let line = super::target::racing_line(&stage.line, &widths, line);
    let height = line.iter().map(|p| terrain.bake.height(p[0] as f64, p[1] as f64) as f32).collect();
    Some(PerfLine { line, height })
}
