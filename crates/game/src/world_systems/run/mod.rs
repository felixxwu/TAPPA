//! Rally runs: a chain of timed stages against one opponent's car, paid by the clock, with one level picked after each.
//! `Run` is the pure state machine (no game, no catalogue); `game.rs` ties it to the car, the world and the profile.

pub mod compare;
pub mod game;
pub mod garage;
pub mod ghost;
pub mod levels;
pub mod lobby;
pub mod remote;
pub mod rng;
pub mod stage;
pub mod stats;
pub mod target;

use config::Config;
use rng::Rng;
use stage::Stage;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    TooSlow,
    Wrecked,
    Quit,
}


/// Stage pay comes in whole multiples of this.
const PAY_STEP: f64 = 500.0;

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
    /// Each stage of a rally is this many times as long as the one before.
    pub growth: f64,
    /// Which rally this is (opponents cheapest first, from 0); each one's first stage is `rally_step_m` longer than the last one's.
    pub rally: usize,
    pub rally_step_m: f64,
    pub clear_m: f32,
    pub tail_m: f32,
    pub countdown_s: f64,
    /// The ghost's effort per stage.
    pub efforts: Vec<f64>,
    pub effort_mult: f64,
    pub pay_base: f64,
    pub pay_growth: f64,
    pub fast_per_s: f64,
    pub victory_bonus: f64,
    pub window: usize,
    pub cards: usize,
    /// The most a system or part can be levelled to.
    pub level_max: i64,
    /// Route metres between checkpoints, where a reset puts the car back.
    pub checkpoint_m: f64,
    /// The least route metres between coins, what each pays (before the opponent's multiplier) and how near the car must pass to take one.
    pub coin_gap_m: f64,
    pub coin_pay: f64,
    pub coin_reach_m: f32,
    /// A weather id per stage; the last one holds for any later stage. From config it is the pool, easiest first, that `Run::new` draws from.
    pub weather: Vec<String>,
    /// How many of a run's last stages are never the easiest weather.
    pub weather_hard_last: usize,
    /// Free retries of a failed stage (wrecked or too slow) per run.
    pub retries: i64,
    /// A cut off the road costs this many times the ghost's time for the road skipped, less the time spent off it.
    pub cut_mult: f64,
    /// Cut penalties up to this many seconds are let off.
    pub cut_grace_s: f64,
}

impl Params {
    pub fn from_config(c: &Config) -> Params {
        Params {
            stages: c.f64("run_stages") as usize,
            first_m: c.f64("run_stage_first_m"),
            growth: c.f64("run_stage_length_growth"),
            rally: 0,
            rally_step_m: c.f64("run_rally_first_step_m"),
            clear_m: c.f64("run_route_clear_m") as f32,
            tail_m: c.f64("run_route_tail_m") as f32,
            countdown_s: c.f64("run_countdown_s"),
            efforts: c.get("run_effort").and_then(config::Value::as_list).into_iter().flatten().filter_map(config::Value::as_f64).collect(),
            effort_mult: c.get("run_effort_scale").and_then(config::Value::as_f64).unwrap_or(1.0),
            pay_base: c.f64("run_stage_pay_base"),
            pay_growth: c.f64("run_stage_pay_growth"),
            fast_per_s: c.f64("run_fast_bonus_per_s"),
            victory_bonus: c.f64("run_victory_bonus"),
            window: c.f64("run_progress_window") as usize,
            cards: c.f64("run_cards") as usize,
            level_max: c.f64("run_level_max") as i64,
            checkpoint_m: c.f64("run_checkpoint_m"),
            coin_gap_m: c.f64("run_coin_gap_m"),
            coin_pay: c.f64("run_coin_pay"),
            coin_reach_m: c.f64("run_coin_reach_m") as f32,
            retries: c.f64("run_retries") as i64,
            cut_mult: c.f64("run_cut_penalty_mult"),
            cut_grace_s: c.f64("run_cut_penalty_grace_s"),
            weather: c.get("run_stage_weather").and_then(config::Value::as_str).unwrap_or("").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            weather_hard_last: c.f64("run_weather_hard_last") as usize,
        }
    }

    /// Route length the stage `k` (from 0) asks for.
    pub fn stage_m(&self, k: usize) -> f64 {
        (self.first_m + self.rally_step_m * self.rally as f64) * self.growth.powi(k as i32)
    }

    /// The share of the opponent car's grip and power the ghost drives with on stage `k`; its time is the one to beat.
    /// A short table holds on its last entry.
    pub fn effort(&self, k: usize) -> f64 {
        self.efforts.get(k).or_else(|| self.efforts.last()).copied().unwrap_or(1.0) * self.effort_mult
    }

    /// The weather of stage `k` ("" leaves the level's own draw).
    pub fn weather_for(&self, k: usize) -> &str {
        self.weather.get(k).or_else(|| self.weather.last()).map_or("", String::as_str)
    }

    /// What clearing stage `k` (from 0) pays against an opponent worth `mult`, before the speed bonus, coins and stunts.
    pub fn stage_pay(&self, mult: f64, k: usize) -> i64 {
        ((self.pay_base * self.pay_growth.powi(k as i32) * mult / PAY_STEP).round().max(1.0) * PAY_STEP) as i64
    }
}

/// Keeps the weather draw apart from the stage and card draws, so a change to one doesn't reshuffle the other.
const WEATHER_SEED: u64 = 0x5745_4154_4845_5221;
/// The least chance weight any weather keeps, so every one stays possible where allowed.
const WEATHER_FLOOR: f64 = 0.05;

/// A run's weather per stage from the pool (easiest first): the first stage gets the easiest, later stages lean towards harder
/// weather the further in they are, and the last `weather_hard_last` never get the easiest.
pub fn draw_weather(p: &Params, rng: &mut Rng) -> Vec<String> {
    let (pool, n) = (&p.weather, p.stages.max(1));
    let m = pool.len();
    (0..n)
        .map(|k| {
            if k == 0 || m < 2 {
                return pool.first().cloned().unwrap_or_default();
            }
            let t = k as f64 / (n - 1).max(1) as f64;
            let w: Vec<f64> = (0..m).map(|i| if i == 0 && k + p.weather_hard_last >= n { 0.0 } else { (1.0 - (i as f64 / (m - 1) as f64 - t).abs()).max(WEATHER_FLOOR) }).collect();
            let mut x = (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64 * w.iter().sum::<f64>();
            let i = w.iter().position(|wi| {
                x -= wi;
                x < 0.0
            });
            pool[i.unwrap_or(m - 1)].clone()
        })
        .collect()
}

/// What a cleared stage paid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Payout {
    pub stage: i64,
    pub fast: i64,
    pub coins: i64,
    /// Stunt money earned on the stage (already in the purse).
    pub stunts: i64,
}

impl Payout {
    pub fn total(&self) -> i64 {
        self.stage + self.fast + self.coins + self.stunts
    }
}

/// The key of the card that repairs the car.
pub const REPAIR: &str = "repair";

/// Route samples either side of the car's progress the ghost's line is searched over.
const PACE_SPAN: usize = 10;

pub struct Run {
    pub car: String,
    /// The car raced against, which a win hands over.
    pub opponent: String,
    /// What this opponent pays against the cheapest.
    pub pay_mult: f64,
    /// The stage being driven, from 0.
    pub k: usize,
    pub phase: Phase,
    pub stage: Option<Stage>,
    pub progress: usize,
    pub elapsed_s: f64,
    /// Seconds added to the clock for cutting off the road; the stage is judged on `elapsed_s + penalty_s`.
    pub penalty_s: f64,
    /// While the car is off the route: the sample it left at and the clock then.
    left_route: Option<(usize, f64)>,
    pub countdown_s: f64,
    pub target_s: f64,
    /// Seconds into the stage the target pace reaches each route sample (the last is `target_s`): the delta and the ghost.
    pub pace: Vec<f64>,
    /// The ghost car's cornering limit in g.
    pub ghost_grip: f64,
    /// Where the car was last tick.
    at: [f32; 2],
    /// The ghost's racing line, one point abreast of each route sample.
    pub ghost_line: Vec<[f32; 2]>,
    /// The racing line drawn on the road: like the ghost's, but staying further from the edges.
    pub shown_line: Vec<[f32; 2]>,
    /// The speed the player's car may carry at each sample of `shown_line` and still make the bends ahead.
    pub brake_limit: Vec<f64>,
    pub pay: Payout,
    /// Money the run has earned: stage pay, fast bonuses, stunts and the victory bonus.
    pub earned: i64,
    pub victory_bonus: i64,
    /// The player's XP before this stage's pay went in (the cleared screen fills the bar from there).
    pub xp_from: i64,
    /// Card keys on offer, Repair first.
    pub offer: Vec<String>,
    /// The upgrades taken this run and how many times each.
    pub taken: Vec<(String, i64)>,
    pub params: Params,
    /// The stage's coins still standing, and how many were taken.
    pub coins: Vec<[f32; 2]>,
    pub coins_got: i64,
    /// The stage's coins as it began, put back for a retry.
    start_coins: Vec<[f32; 2]>,
    /// Retries of a failed stage still to use this run.
    pub retries_left: i64,
    /// Road samples earlier stages drove: no later stage of the run uses them again.
    pub spent: std::collections::HashSet<usize>,
    cum: Vec<f32>,
    rng: Rng,
    seed: u64,
}

impl Run {
    pub fn new(car: &str, opponent: &str, pay_mult: f64, seed: u64, mut params: Params) -> Run {
        params.weather = draw_weather(&params, &mut Rng::new(seed ^ WEATHER_SEED));
        Run { car: car.into(), opponent: opponent.into(), pay_mult, k: 0, phase: Phase::Countdown, stage: None, progress: 0, elapsed_s: 0.0, penalty_s: 0.0, left_route: None, countdown_s: 0.0, target_s: 0.0, pace: Vec::new(), ghost_grip: 1.0, at: [0.0; 2], ghost_line: Vec::new(), shown_line: Vec::new(), brake_limit: Vec::new(), pay: Payout::default(), earned: 0, victory_bonus: 0, xp_from: 0, offer: Vec::new(), taken: Vec::new(), coins: Vec::new(), coins_got: 0, start_coins: Vec::new(), retries_left: params.retries.max(0), spent: Default::default(), cum: Vec::new(), rng: Rng::new(seed), seed, params }
    }

    /// The generator the card draw uses, so a seed replays the same run.
    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    /// The generator stage `k` is built from: the same for every player sharing the seed, whatever cards each drew.
    pub fn stage_rng(&self) -> Rng {
        Rng::new(self.seed ^ (self.k as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    /// Someone else in the lobby beat the target: this stage counts as cleared, without the fast bonus.
    pub fn group_clear(&mut self) {
        let stage = self.params.stage_pay(self.pay_mult, self.k);
        self.pay = Payout { stage, fast: 0, coins: (self.coins_got as f64 * self.params.coin_pay * self.pay_mult).round() as i64, stunts: self.pay.stunts };
        self.earned += self.pay.total();
        self.phase = Phase::Cleared;
    }

    /// The lobby's wait ran out with this player still driving: the stage ends here, no retry spent.
    pub fn stop(&mut self) {
        if matches!(self.phase, Phase::Countdown | Phase::Driving) {
            self.phase = Phase::Over(Reason::TooSlow);
        }
    }

    /// Stage `k` starts on `stage`, `pace` being the ghost's seconds to each of its samples (the last is the target): the clock is zero and the countdown is running.
    pub fn begin_stage(&mut self, stage: Stage, pace: Vec<f64>) {
        let mut cum = vec![0.0];
        for w in stage.line.windows(2) {
            let d = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
            cum.push(cum.last().copied().unwrap_or(0.0) + d);
        }
        self.target_s = pace.last().copied().unwrap_or(0.0);
        self.pace = pace;
        self.coins.clear();
        self.start_coins.clear();
        self.cum = cum;
        self.stage = Some(stage);
        self.restart();
    }

    /// The stage's coins: they stand again if the stage is retried.
    pub fn set_coins(&mut self, coins: Vec<[f32; 2]>) {
        self.coins = coins.clone();
        self.start_coins = coins;
    }

    /// The clock back to zero and the countdown running, on the stage already built.
    fn restart(&mut self) {
        self.coins_got = 0;
        self.progress = 0;
        self.elapsed_s = 0.0;
        self.penalty_s = 0.0;
        self.left_route = None;
        self.countdown_s = self.params.countdown_s;
        self.pay = Payout::default();
        self.phase = Phase::Countdown;
    }

    /// Whether the stage just lost can be driven again: wrecked or too slow, with a retry left.
    pub fn can_retry(&self) -> bool {
        matches!(self.phase, Phase::Over(Reason::Wrecked | Reason::TooSlow)) && self.retries_left > 0 && self.stage.is_some()
    }

    /// Spends a retry on the failed stage: the same route, ghost and coins, from the start. False when none can be used.
    pub fn retry(&mut self) -> bool {
        if !self.can_retry() {
            return false;
        }
        self.retries_left -= 1;
        self.coins = self.start_coins.clone();
        self.restart();
        true
    }

    /// How far ahead (negative) or behind (positive) the target pace the run is at this point of the route, in seconds.
    pub fn delta_s(&self) -> f64 {
        self.total_s() - self.pace_here()
    }

    /// The time the stage is judged on: the clock plus any cut penalty.
    pub fn total_s(&self) -> f64 {
        self.elapsed_s + self.penalty_s
    }

    /// Too slow only because of the cut penalty: the clock alone beat the target.
    pub fn lost_to_penalty(&self) -> bool {
        self.phase == Phase::Over(Reason::TooSlow) && self.elapsed_s <= self.target_s
    }

    /// When the ghost passes where the car is. Read off the ghost's own line, whose samples sit up to a few metres along from the road centre's.
    fn pace_here(&self) -> f64 {
        let (l, t, p) = (&self.ghost_line, &self.pace, self.at);
        let n = l.len().min(t.len());
        let near = (self.progress.saturating_sub(PACE_SPAN)..(self.progress + PACE_SPAN).min(n.saturating_sub(1))).map(|i| {
            let (a, b) = (l[i], l[i + 1]);
            let (ux, uz) = (b[0] - a[0], b[1] - a[1]);
            let f = (((p[0] - a[0]) * ux + (p[1] - a[1]) * uz) / (ux * ux + uz * uz).max(1e-9)).clamp(0.0, 1.0);
            ((p[0] - a[0] - ux * f).hypot(p[1] - a[1] - uz * f), t[i] + (t[i + 1] - t[i]) * f as f64)
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map_or_else(|| t.get(self.progress).copied().unwrap_or(0.0), |x| x.1)
    }

    /// The route sample of the last checkpoint passed (the start counts as one).
    pub fn checkpoint(&self) -> usize {
        let step = self.params.checkpoint_m.max(1.0) as f32;
        let at = self.cum.get(self.progress).copied().unwrap_or(0.0);
        let mark = (at / step).floor() * step;
        self.cum[..=self.progress.min(self.cum.len().saturating_sub(1))].iter().rposition(|c| *c <= mark).unwrap_or(0)
    }

    /// The car was put back at the last checkpoint: progress goes back with it.
    pub fn back_to_checkpoint(&mut self) -> usize {
        self.progress = self.checkpoint();
        self.left_route = None;
        self.progress
    }

    /// Metres of route left.
    pub fn left_m(&self) -> f64 {
        let total = self.cum.last().copied().unwrap_or(0.0);
        (total - self.cum.get(self.progress).copied().unwrap_or(0.0)).max(0.0) as f64
    }

    /// One tick of `dt` seconds with the car at `p`; `stunts` the stunt money earned on the stage so far. Returns true when the phase changed.
    pub fn tick(&mut self, dt: f64, p: [f32; 2], wrecked: bool, stunts: i64) -> bool {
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
                self.at = p;
                let reach = self.params.coin_reach_m;
                let before = self.coins.len();
                self.coins.retain(|c| (c[0] - p[0]).hypot(c[1] - p[1]) > reach);
                self.coins_got += (before - self.coins.len()) as i64;
                if wrecked {
                    self.phase = Phase::Over(Reason::Wrecked);
                    return true;
                }
                if let Some(s) = &self.stage {
                    let from = self.progress;
                    self.progress = stage::progress(&s.line, from, self.params.window, p);
                    let done = self.progress + 1 >= s.line.len();
                    let on = stage::on_route(&s.line, self.progress, p);
                    match self.left_route {
                        // The car waits behind the first sample, so the start itself never counts as leaving.
                        None if !on && !done && from > 0 => self.left_route = Some((from, self.elapsed_s)),
                        Some((left, t)) if on || done => {
                            self.left_route = None;
                            self.penalty_s += self.cut_penalty(left, self.elapsed_s - t);
                        }
                        _ => {}
                    }
                    if done {
                        return self.finish(stunts);
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// What one coin pays in this run (paid with the stage's pay at the finish).
    pub fn coin_value(&self) -> i64 {
        (self.params.coin_pay * self.pay_mult).round() as i64
    }

    /// The penalty for rejoining the route at `progress` after leaving it at sample `left`, `off_s` seconds ago: nothing when the time off cost the player at least `cut_mult` times the ghost's time for the road skipped, or when it is within the grace.
    fn cut_penalty(&self, left: usize, off_s: f64) -> f64 {
        let at = |i: usize| self.pace.get(i).copied().unwrap_or(0.0);
        let p = self.params.cut_mult * (at(self.progress) - at(left)) - off_s;
        if p > self.params.cut_grace_s { p } else { 0.0 }
    }

    fn finish(&mut self, stunts: i64) -> bool {
        let mult = self.pay_mult;
        let spare = self.target_s - self.total_s();
        if spare < 0.0 {
            self.phase = Phase::Over(Reason::TooSlow);
            return true;
        }
        let stage = self.params.stage_pay(mult, self.k);
        self.pay = Payout {
            stage,
            // Never more than the stage itself pays, however far under the target time.
            fast: ((spare * self.params.fast_per_s * mult).round() as i64).min(stage),
            coins: (self.coins_got as f64 * self.params.coin_pay * mult).round() as i64,
            stunts,
        };
        // Stunt money is already in the purse; the rest is paid by the host from `pay`.
        self.earned += self.pay.total();
        self.phase = Phase::Cleared;
        true
    }

    /// After the pay screen: the last stage wins the run, else the cards are drawn from `pool` (the keys that can still be levelled).
    pub fn advance(&mut self, pool: &[String]) {
        if self.phase != Phase::Cleared {
            return;
        }
        if self.k + 1 >= self.params.stages {
            self.victory_bonus = (self.params.victory_bonus * self.pay_mult).round() as i64;
            self.earned += self.victory_bonus;
            self.phase = Phase::Victory;
            return;
        }
        let mut pool = pool.to_vec();
        self.rng.shuffle(&mut pool);
        pool.truncate(self.params.cards);
        self.offer = pool.into_iter().chain(std::iter::once(REPAIR.to_string())).collect();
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

    /// The level `key` is at: 1 as every run starts, one more for each time it was taken.
    pub fn level(&self, key: &str) -> i64 {
        1 + self.held(key)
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
        for (k, v) in [("run_stages", "3"), ("run_stage_first_m", "100"), ("run_stage_length_growth", "1.5"), ("run_route_clear_m", "10"), ("run_route_tail_m", "50"), ("run_countdown_s", "1"), ("run_stage_pay_base", "100"), ("run_stage_pay_growth", "2"), ("run_fast_bonus_per_s", "10"), ("run_victory_bonus", "500"), ("run_progress_window", "10"), ("run_cards", "3"), ("run_level_max", "3"), ("run_checkpoint_m", "30"), ("run_coin_gap_m", "25"), ("run_coin_pay", "10"), ("run_coin_reach_m", "3")] {
            c.set_num(k, v.parse().unwrap()).unwrap();
        }
        Params::from_config(&c)
    }

    #[test]
    fn stage_rng_ignores_draft_draws() {
        let (mut a, b) = (Run::new("x", "o", 1.0, 7, params()), Run::new("y", "o", 1.0, 7, params()));
        for _ in 0..5 {
            a.rng().next_u64();
        }
        assert_eq!(a.stage_rng().next_u64(), b.stage_rng().next_u64());
        let mut later = Run::new("x", "o", 1.0, 7, params());
        later.k = 1;
        assert_ne!(later.stage_rng().next_u64(), b.stage_rng().next_u64());
    }

    fn straight(n: usize) -> Stage {
        let line: Vec<[f32; 2]> = (0..n).map(|i| [i as f32 * 10.0, 0.0]).collect();
        Stage { ids: (0..n).collect(), length_m: (n - 1) as f32 * 10.0, line, exits: vec![] }
    }

    /// A ghost taking 1.5 s per sample of `straight(n)`.
    fn steady(n: usize) -> Vec<f64> {
        (0..n).map(|i| i as f64 * 1.5).collect()
    }

    fn drive(r: &mut Run, speed: f32) {
        let n = r.stage.as_ref().unwrap().line.len();
        for i in 0..n * 100 {
            if r.phase != Phase::Driving && r.phase != Phase::Countdown { break; }
            r.tick(0.1, [i as f32 * speed * 0.1, 0.0], false, 0);
        }
    }

    #[test]
    fn fast_clear_pays_then_drafts_then_next_stage() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(11));
        drive(&mut r, 30.0);
        assert_eq!(r.phase, Phase::Cleared);
        assert!(r.pay.total() > 0);
        r.advance(&["a".into(), "b".into(), "c".into(), "d".into()]);
        assert_eq!(r.phase, Phase::Draft);
        assert_eq!(r.offer.last().map(String::as_str), Some(REPAIR));
        assert_eq!(r.offer.len(), 1 + r.params.cards);
        assert!(r.pick("nope").is_none());
        let k = r.offer[0].clone();
        assert_eq!(r.pick(&k), Some(1));
        assert_eq!(r.level(&k), 2, "that item, one level up");
        assert_eq!(r.k, 1);
    }

    #[test]
    fn speed_bonus_never_beats_the_stage_pay() {
        let mut p = params();
        p.fast_per_s = 1e9;
        let mut r = Run::new("x", "o", 1.0, 1, p);
        r.begin_stage(straight(11), steady(11));
        drive(&mut r, 30.0);
        assert_eq!(r.phase, Phase::Cleared);
        assert!(r.pay.fast > 0);
        assert_eq!(r.pay.fast, r.pay.stage);
    }

    #[test]
    fn checkpoints_are_the_last_mark_passed() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(11));
        assert_eq!(r.checkpoint(), 0);
        r.progress = 5;
        assert_eq!(r.checkpoint(), 3);
        assert_eq!(r.back_to_checkpoint(), 3);
        assert_eq!(r.progress, 3);
    }

    #[test]
    fn driving_through_coins_takes_and_pays_them() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(11));
        r.coins = vec![[30.0, 0.0], [70.0, 0.0]];
        let n = r.coins.len();
        r.countdown_s = 0.0;
        drive(&mut r, 30.0);
        assert_eq!(r.phase, Phase::Cleared);
        assert_eq!(r.coins_got, n as i64);
        assert!(r.coins.is_empty());
        assert!(r.pay.coins > 0);
        let mut miss = Run::new("x", "o", 1.0, 1, params());
        miss.begin_stage(straight(11), steady(11));
        miss.coins = vec![[30.0, 0.0]];
        miss.countdown_s = 0.0;
        miss.tick(0.1, [0.0, 50.0], false, 0);
        miss.tick(0.1, [50.0, 50.0], false, 0);
        assert_eq!(miss.coins_got, 0, "a coin away from the car stays");
    }

    #[test]
    fn drawn_weather_starts_easiest_keeps_it_off_the_last_stages_and_grows_harder() {
        let mut p = params();
        p.stages = 6;
        p.weather_hard_last = 2;
        p.weather = ["a", "b", "c", "d"].map(String::from).to_vec();
        let mut hardness = vec![0usize; p.stages];
        for seed in 0..400 {
            let w = draw_weather(&p, &mut Rng::new(seed));
            assert_eq!(w.len(), p.stages);
            assert_eq!(w[0], "a");
            assert!(w[4..].iter().all(|x| x != "a"), "{w:?}");
            for (k, x) in w.iter().enumerate() {
                hardness[k] += p.weather.iter().position(|y| y == x).unwrap();
            }
        }
        assert!(hardness.windows(2).all(|h| h[0] < h[1]), "{hardness:?}");
        assert_ne!(draw_weather(&p, &mut Rng::new(1)), draw_weather(&p, &mut Rng::new(2)));
    }

    #[test]
    fn weather_follows_the_stage_and_holds_on_the_last_entry() {
        let mut p = params();
        p.weather = vec!["a".into(), "b".into()];
        assert_eq!((p.weather_for(0), p.weather_for(1), p.weather_for(7)), ("a", "b", "b"));
        p.weather.clear();
        assert_eq!(p.weather_for(0), "");
    }

    /// Starts `r` driving, then takes it through `path`, one point per 0.1 s tick.
    fn drive_through(r: &mut Run, path: &[[f32; 2]]) {
        r.countdown_s = 0.0;
        r.tick(0.1, [0.0, 0.0], false, 0);
        for &p in path {
            r.tick(0.1, p, false, 0);
        }
    }

    fn cut_params() -> Params {
        let mut p = params();
        (p.cut_mult, p.cut_grace_s) = (2.0, 1.0);
        p
    }

    #[test]
    fn cutting_off_the_road_adds_a_penalty_that_can_lose_the_stage() {
        let mut r = Run::new("x", "o", 1.0, 1, cut_params());
        r.begin_stage(straight(11), steady(11));
        drive_through(&mut r, &[[10.0, 0.0], [20.0, 0.0], [40.0, 30.0], [100.0, 0.0]]);
        assert!(r.penalty_s > 0.0);
        assert!(r.elapsed_s < r.target_s, "the clock alone beat the target");
        assert_eq!(r.phase, Phase::Over(Reason::TooSlow));
        assert!(r.lost_to_penalty());
    }

    #[test]
    fn an_off_that_gains_nothing_or_little_costs_nothing() {
        let mut r = Run::new("x", "o", 1.0, 1, cut_params());
        r.begin_stage(straight(11), steady(11));
        let mut path = vec![[10.0, 0.0], [20.0, 0.0]];
        path.extend(std::iter::repeat_n([25.0, 30.0], 30));
        path.push([30.0, 0.0]);
        drive_through(&mut r, &path);
        assert_eq!(r.penalty_s, 0.0, "slower off the road than the ghost on it");
        let mut path = vec![[40.0, 0.0]];
        path.extend(std::iter::repeat_n([45.0, 30.0], 25));
        path.push([50.0, 0.0]);
        for &p in &path {
            r.tick(0.1, p, false, 0);
        }
        assert_eq!(r.penalty_s, 0.0, "a gain under the grace is let off");
        assert_eq!(r.phase, Phase::Driving);
    }

    #[test]
    fn each_rally_starts_longer_than_the_one_before() {
        let mut p = params();
        p.rally_step_m = 100.0;
        let first = |rally| Params { rally, ..p.clone() }.stage_m(0);
        assert_eq!(first(1) - first(0), 100.0);
        assert_eq!(first(4) - first(3), 100.0);
        assert_eq!(Params { rally: 2, ..p.clone() }.stage_m(1), first(2) * p.growth, "stages within a rally still grow by the stage multiplier");
    }

    #[test]
    fn too_slow_ends_the_run() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(11));
        drive(&mut r, 2.0);
        assert_eq!(r.phase, Phase::Over(Reason::TooSlow));
    }

    #[test]
    fn wreck_and_quit_end_the_run() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(11));
        r.countdown_s = 0.0;
        r.tick(0.1, [0.0, 0.0], false, 0);
        assert_eq!(r.phase, Phase::Driving);
        r.tick(0.1, [0.0, 0.0], true, 0);
        assert_eq!(r.phase, Phase::Over(Reason::Wrecked));
        let mut q = Run::new("x", "o", 1.0, 1, params());
        q.quit();
        assert_eq!(q.phase, Phase::Over(Reason::Quit));
    }

    #[test]
    fn a_lost_stage_can_be_retried_from_the_start_until_the_retries_run_out() {
        let mut p = params();
        p.retries = 2;
        let mut r = Run::new("x", "o", 1.0, 1, p);
        r.begin_stage(straight(11), steady(11));
        r.set_coins(vec![[30.0, 0.0], [70.0, 0.0]]);
        for left in [1, 0] {
            drive(&mut r, 2.0);
            assert_eq!(r.phase, Phase::Over(Reason::TooSlow));
            assert_eq!(r.coins_got, 2);
            assert!(r.can_retry());
            assert!(r.retry());
            assert_eq!((r.phase, r.retries_left, r.progress, r.elapsed_s, r.coins.len(), r.coins_got), (Phase::Countdown, left, 0, 0.0, 2, 0), "the same stage from the start, its coins back");
        }
        r.countdown_s = 0.0;
        r.tick(0.1, [0.0, 0.0], false, 0);
        r.tick(0.1, [0.0, 0.0], true, 0);
        assert_eq!(r.phase, Phase::Over(Reason::Wrecked));
        assert!(!r.can_retry() && !r.retry(), "no retries left");
        assert_eq!(r.phase, Phase::Over(Reason::Wrecked));
    }

    #[test]
    fn quitting_is_not_retried() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(11));
        r.retries_left = 1;
        r.quit();
        assert!(!r.retry());
        assert_eq!(r.phase, Phase::Over(Reason::Quit));
    }

    #[test]
    fn last_stage_wins_with_a_bonus_and_a_dearer_opponent_pays_more() {
        let mut a = Run::new("x", "o", 1.0, 1, params());
        let mut b = Run::new("x", "o", 2.0, 1, params());
        for r in [&mut a, &mut b] {
            for k in 0..r.params.stages {
                r.k = k;
                r.begin_stage(straight(11), steady(11));
                drive(r, 30.0);
                r.advance(&[]);
                if k + 1 < r.params.stages { r.pick(REPAIR); }
            }
            assert_eq!(r.phase, Phase::Victory);
        }
        assert!(b.earned > a.earned);
    }

    #[test]
    fn a_car_level_with_the_ghost_reads_no_delta_even_where_its_samples_run_ahead_of_the_road() {
        let mut r = Run::new("a", "o", 1.0, 1, params());
        r.ghost_line = (0..50).map(|i| [i as f32 * 5.0 + 4.0, 1.0]).collect();
        r.pace = (0..50).map(|i| i as f64 * 0.5).collect();
        (r.progress, r.at, r.elapsed_s) = (11, [56.5, -1.0], 5.25);
        assert!(r.delta_s().abs() < 1e-6, "{}", r.delta_s());
    }

    #[test]
    fn effort_is_looked_up_by_stage_and_holds_on_the_last_entry() {
        let mut p = params();
        p.efforts = vec![0.5, 0.6];
        p.effort_mult = 1.0;
        assert_eq!((p.effort(0), p.effort(1), p.effort(7)), (0.5, 0.6, 0.6));
        p.effort_mult = 0.5;
        assert_eq!(p.effort(1), 0.3, "the global scale multiplies every entry");
    }

    #[test]
    fn a_group_clear_pays_the_stage_and_coins_but_no_speed_bonus() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(11));
        r.coins_got = 2;
        r.phase = Phase::Over(Reason::Wrecked);
        r.group_clear();
        assert_eq!(r.phase, Phase::Cleared);
        assert_eq!(r.pay.stage, r.params.stage_pay(1.0, 0));
        assert_eq!(r.pay.fast, 0);
        assert!(r.pay.coins > 0);
        assert_eq!(r.earned, r.pay.total());
    }

    #[test]
    fn stopping_ends_the_stage_without_spending_a_retry() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(11));
        let left = r.retries_left;
        r.stop();
        assert!(matches!(r.phase, Phase::Over(_)));
        assert_eq!(r.retries_left, left);
        assert_eq!(r.can_retry(), left > 0);
    }
}
