//! Rally runs: a chain of timed stages on the level's roads, paid by the clock, with one temporary upgrade picked after each.
//! `Run` is the pure state machine (no game, no catalogue); `game.rs` ties it to the car, the world and the profile.

pub mod game;
pub mod rng;
pub mod stage;

use config::Config;
use rng::Rng;
use stage::Stage;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    TooSlow,
    Wrecked,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// The car is held on the line while the countdown runs.
    Countdown,
    Driving,
    /// Finished inside the target: the pay is shown.
    Cleared,
    /// Picking one of the offered cards.
    Draft,
    Over(Reason),
    Victory,
}

/// The tuning (`run_*` in the config) a run reads.
#[derive(Clone, Debug)]
pub struct Params {
    pub stages: usize,
    pub first_m: f64,
    pub step_m: f64,
    pub clear_m: f32,
    pub tail_m: f32,
    pub countdown_s: f64,
    pub speed_mps: f64,
    pub slack: f64,
    pub tighten: f64,
    pub penalty_s: f64,
    pub pay_base: f64,
    pub pay_growth: f64,
    pub class_pay: Vec<f64>,
    pub fast_per_s: f64,
    pub victory_bonus: f64,
    pub repair_first: f64,
    pub repair_last: f64,
    pub window: usize,
    pub cards: usize,
    /// A weather id per stage; the last one holds for any later stage.
    pub weather: Vec<String>,
}

impl Params {
    pub fn from_config(c: &Config) -> Params {
        let class_pay = c.get("run_class_pay").and_then(config::Value::as_str).unwrap_or("1").split(',').filter_map(|s| s.trim().parse().ok()).collect();
        Params {
            stages: c.f64("run_stages") as usize,
            first_m: c.f64("run_stage_first_m"),
            step_m: c.f64("run_stage_step_m"),
            clear_m: c.f64("run_route_clear_m") as f32,
            tail_m: c.f64("run_route_tail_m") as f32,
            countdown_s: c.f64("run_countdown_s"),
            speed_mps: c.f64("run_target_speed_mps"),
            slack: c.f64("run_target_slack"),
            tighten: c.f64("run_target_tighten"),
            penalty_s: c.f64("run_spectator_penalty_s"),
            pay_base: c.f64("run_stage_pay_base"),
            pay_growth: c.f64("run_stage_pay_growth"),
            class_pay,
            fast_per_s: c.f64("run_fast_bonus_per_s"),
            victory_bonus: c.f64("run_victory_bonus"),
            repair_first: c.f64("run_repair_frac_first"),
            repair_last: c.f64("run_repair_frac_last"),
            window: c.f64("run_progress_window") as usize,
            cards: c.f64("run_cards") as usize,
            weather: c.get("run_stage_weather").and_then(config::Value::as_str).unwrap_or("").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        }
    }

    /// Route length the stage `k` (from 0) asks for.
    pub fn stage_m(&self, k: usize) -> f64 {
        self.first_m + self.step_m * k as f64
    }

    /// The time to beat on stage `k`: the route at a flat speed, with slack, tightened for each stage done.
    pub fn target_s(&self, length_m: f64, k: usize) -> f64 {
        length_m / self.speed_mps.max(0.1) * self.slack * self.tighten.powi(k as i32)
    }

    /// The weather of stage `k` ("" leaves the level's own draw).
    pub fn weather_for(&self, k: usize) -> &str {
        self.weather.get(k).or_else(|| self.weather.last()).map_or("", String::as_str)
    }

    /// What a class pays against class 1 (the last entry for any class past the table).
    pub fn class_mult(&self, class: i64) -> f64 {
        let i = (class.max(1) as usize - 1).min(self.class_pay.len().saturating_sub(1));
        self.class_pay.get(i).copied().unwrap_or(1.0)
    }

    /// The share of the car's health Repair gives after stage `k`: from `repair_first` down to `repair_last`.
    pub fn repair_frac(&self, k: usize) -> f64 {
        let t = if self.stages <= 2 { 0.0 } else { (k as f64 / (self.stages - 1) as f64).min(1.0) };
        self.repair_first + (self.repair_last - self.repair_first) * t
    }
}

/// What a cleared stage paid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Payout {
    pub stage: i64,
    pub fast: i64,
    /// Stunt money earned on the stage (already in the purse).
    pub stunts: i64,
}

impl Payout {
    pub fn total(&self) -> i64 {
        self.stage + self.fast + self.stunts
    }
}

/// The key of the card that repairs the car.
pub const REPAIR: &str = "repair";

pub struct Run {
    pub class: i64,
    pub car: String,
    /// The stage being driven, from 0.
    pub k: usize,
    pub phase: Phase,
    pub stage: Option<Stage>,
    pub progress: usize,
    pub elapsed_s: f64,
    pub penalty_s: f64,
    pub countdown_s: f64,
    pub target_s: f64,
    pub pay: Payout,
    /// Money the run has earned: stage pay, fast bonuses, stunts and the victory bonus.
    pub earned: i64,
    pub victory_bonus: i64,
    /// Card keys on offer, Repair first.
    pub offer: Vec<String>,
    /// The upgrades taken this run and how many times each.
    pub taken: Vec<(String, i64)>,
    pub params: Params,
    cum: Vec<f32>,
    rng: Rng,
}

impl Run {
    pub fn new(class: i64, car: &str, seed: u64, params: Params) -> Run {
        Run { class, car: car.into(), k: 0, phase: Phase::Countdown, stage: None, progress: 0, elapsed_s: 0.0, penalty_s: 0.0, countdown_s: 0.0, target_s: 0.0, pay: Payout::default(), earned: 0, victory_bonus: 0, offer: Vec::new(), taken: Vec::new(), params, cum: Vec::new(), rng: Rng::new(seed) }
    }

    /// The generator the stage builder and the card draw share, so a seed replays the same run.
    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    /// Stage `k` starts on `stage`: the clock is zero and the countdown is running.
    pub fn begin_stage(&mut self, stage: Stage) {
        let mut cum = vec![0.0];
        for w in stage.line.windows(2) {
            let d = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
            cum.push(cum.last().copied().unwrap_or(0.0) + d);
        }
        self.target_s = self.params.target_s(stage.length_m as f64, self.k);
        self.cum = cum;
        self.stage = Some(stage);
        self.progress = 0;
        self.elapsed_s = 0.0;
        self.penalty_s = 0.0;
        self.countdown_s = self.params.countdown_s;
        self.pay = Payout::default();
        self.phase = Phase::Countdown;
    }

    /// The stage clock including penalties.
    pub fn time_s(&self) -> f64 {
        self.elapsed_s + self.penalty_s
    }

    /// How far ahead (negative) or behind (positive) the target pace the run is at this point of the route, in seconds.
    pub fn delta_s(&self) -> f64 {
        let total = self.cum.last().copied().unwrap_or(0.0).max(1e-3) as f64;
        let at = self.cum.get(self.progress).copied().unwrap_or(0.0) as f64;
        self.time_s() - self.target_s * at / total
    }

    /// Metres of route left.
    pub fn left_m(&self) -> f64 {
        let total = self.cum.last().copied().unwrap_or(0.0);
        (total - self.cum.get(self.progress).copied().unwrap_or(0.0)).max(0.0) as f64
    }

    /// One tick of `dt` seconds with the car at `p`; `hits` is the spectators knocked down this tick and `stunts` the stunt money earned on the stage so far. Returns true when the phase changed.
    pub fn tick(&mut self, dt: f64, p: [f32; 2], wrecked: bool, hits: usize, stunts: i64) -> bool {
        match self.phase {
            Phase::Countdown => {
                self.countdown_s -= dt;
                if self.countdown_s <= 0.0 {
                    self.phase = Phase::Driving;
                    return true;
                }
                false
            }
            Phase::Driving => {
                self.elapsed_s += dt;
                self.penalty_s += hits as f64 * self.params.penalty_s;
                if wrecked {
                    self.phase = Phase::Over(Reason::Wrecked);
                    return true;
                }
                if let Some(s) = &self.stage {
                    self.progress = stage::progress(&s.line, self.progress, self.params.window, p);
                    if self.progress + 1 >= s.line.len() {
                        return self.finish(stunts);
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn finish(&mut self, stunts: i64) -> bool {
        let mult = self.params.class_mult(self.class);
        let spare = self.target_s - self.time_s();
        if spare < 0.0 {
            self.phase = Phase::Over(Reason::TooSlow);
            return true;
        }
        self.pay = Payout {
            stage: (self.params.pay_base * self.params.pay_growth.powi(self.k as i32) * mult).round() as i64,
            fast: (spare * self.params.fast_per_s * mult).round() as i64,
            stunts,
        };
        // Stunt money is already in the purse; the rest is paid by the host from `pay`.
        self.earned += self.pay.total();
        self.phase = Phase::Cleared;
        true
    }

    /// After the pay screen: the last stage wins the run, else the cards are drawn from `pool` (the part keys the car can take).
    pub fn advance(&mut self, pool: &[String]) {
        if self.phase != Phase::Cleared {
            return;
        }
        if self.k + 1 >= self.params.stages {
            self.victory_bonus = (self.params.victory_bonus * self.params.class_mult(self.class)).round() as i64;
            self.earned += self.victory_bonus;
            self.phase = Phase::Victory;
            return;
        }
        let mut pool = pool.to_vec();
        self.rng.shuffle(&mut pool);
        pool.truncate(self.params.cards);
        self.offer = std::iter::once(REPAIR.to_string()).chain(pool).collect();
        self.phase = Phase::Draft;
    }

    /// Takes card `key`; the run moves on to the next stage (which the host then builds). Returns how many times the card is now held (0 for Repair), or `None` for a key not on offer.
    pub fn pick(&mut self, key: &str) -> Option<i64> {
        if self.phase != Phase::Draft || !self.offer.iter().any(|o| o == key) {
            return None;
        }
        let held = if key == REPAIR {
            0
        } else if let Some(t) = self.taken.iter_mut().find(|t| t.0 == key) {
            t.1 += 1;
            t.1
        } else {
            self.taken.push((key.to_string(), 1));
            1
        };
        self.offer.clear();
        self.k += 1;
        Some(held)
    }

    /// Ends the run by the player's choice.
    pub fn quit(&mut self) {
        if !matches!(self.phase, Phase::Over(_) | Phase::Victory) {
            self.phase = Phase::Over(Reason::Quit);
        }
    }

    /// How often `key` has been taken this run.
    pub fn held(&self, key: &str) -> i64 {
        self.taken.iter().find(|t| t.0 == key).map_or(0, |t| t.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> Params {
        let mut c = Config::defaults();
        for (k, v) in [("run_stages", "3"), ("run_stage_first_m", "100"), ("run_stage_step_m", "50"), ("run_route_clear_m", "10"), ("run_route_tail_m", "50"), ("run_countdown_s", "1"), ("run_target_speed_mps", "10"), ("run_target_slack", "1.5"), ("run_target_tighten", "1"), ("run_spectator_penalty_s", "5"), ("run_stage_pay_base", "100"), ("run_stage_pay_growth", "2"), ("run_fast_bonus_per_s", "10"), ("run_victory_bonus", "500"), ("run_repair_frac_first", "0.6"), ("run_repair_frac_last", "0.2"), ("run_progress_window", "10"), ("run_cards", "3")] {
            c.set_num(k, v.parse().unwrap()).unwrap();
        }
        let mut p = Params::from_config(&c);
        p.class_pay = vec![1.0, 2.0];
        p
    }

    fn straight(n: usize) -> Stage {
        let line: Vec<[f32; 2]> = (0..n).map(|i| [i as f32 * 10.0, 0.0]).collect();
        Stage { ids: (0..n).collect(), length_m: (n - 1) as f32 * 10.0, line, exits: vec![] }
    }

    fn drive(r: &mut Run, speed: f32) {
        let n = r.stage.as_ref().unwrap().line.len();
        for i in 0..n * 100 {
            if r.phase != Phase::Driving && r.phase != Phase::Countdown { break; }
            r.tick(0.1, [i as f32 * speed * 0.1, 0.0], false, 0, 0);
        }
    }

    #[test]
    fn fast_clear_pays_then_drafts_then_next_stage() {
        let mut r = Run::new(2, "x", 1, params());
        r.begin_stage(straight(11));
        drive(&mut r, 30.0);
        assert_eq!(r.phase, Phase::Cleared);
        assert!(r.pay.total() > 0);
        r.advance(&["a".into(), "b".into(), "c".into(), "d".into()]);
        assert_eq!(r.phase, Phase::Draft);
        assert_eq!(r.offer[0], REPAIR);
        assert_eq!(r.offer.len(), 1 + r.params.cards);
        assert!(r.pick("nope").is_none());
        let k = r.offer[1].clone();
        assert_eq!(r.pick(&k), Some(1));
        assert_eq!(r.k, 1);
    }

    #[test]
    fn weather_follows_the_stage_and_holds_on_the_last_entry() {
        let mut p = params();
        p.weather = vec!["a".into(), "b".into()];
        assert_eq!((p.weather_for(0), p.weather_for(1), p.weather_for(7)), ("a", "b", "b"));
        p.weather.clear();
        assert_eq!(p.weather_for(0), "");
    }

    #[test]
    fn too_slow_ends_the_run() {
        let mut r = Run::new(1, "x", 1, params());
        r.begin_stage(straight(11));
        drive(&mut r, 2.0);
        assert_eq!(r.phase, Phase::Over(Reason::TooSlow));
    }

    #[test]
    fn wreck_and_quit_end_the_run_and_penalties_add_time() {
        let mut r = Run::new(1, "x", 1, params());
        r.begin_stage(straight(11));
        r.countdown_s = 0.0;
        r.tick(0.1, [0.0, 0.0], false, 0, 0);
        assert_eq!(r.phase, Phase::Driving);
        let before = r.time_s();
        r.tick(0.1, [0.0, 0.0], false, 2, 0);
        assert!(r.time_s() > before + 2.0 * r.params.penalty_s - 1e-9);
        r.tick(0.1, [0.0, 0.0], true, 0, 0);
        assert_eq!(r.phase, Phase::Over(Reason::Wrecked));
        let mut q = Run::new(1, "x", 1, params());
        q.quit();
        assert_eq!(q.phase, Phase::Over(Reason::Quit));
    }

    #[test]
    fn last_stage_wins_with_a_bonus_and_higher_class_pays_more() {
        let mut a = Run::new(1, "x", 1, params());
        let mut b = Run::new(2, "x", 1, params());
        for r in [&mut a, &mut b] {
            for k in 0..r.params.stages {
                r.k = k;
                r.begin_stage(straight(11));
                drive(r, 30.0);
                r.advance(&[]);
                if k + 1 < r.params.stages { r.pick(REPAIR); }
            }
            assert_eq!(r.phase, Phase::Victory);
        }
        assert!(b.earned > a.earned);
    }
}
