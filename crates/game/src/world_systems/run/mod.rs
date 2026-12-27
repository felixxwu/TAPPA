//! Rally runs: a chain of timed stages against one opponent's car, paid by the clock, with one level picked after each.

pub mod compare;
pub mod game;
pub mod garage;
pub mod ghost;
pub mod lobby;
pub mod perf;
pub mod remote;
pub mod rng;
pub mod stage;
pub mod stats;
pub mod target;
pub mod trace;

use config::Config;
use rng::Rng;
use serde::{Deserialize, Serialize};
use stage::Stage;
use trace::Trace;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reason {
    TooSlow,
    OutOfTime,
    Wrecked,
    Quit,
}

impl Reason {
    pub fn text(self) -> &'static str {
        match self {
            Reason::TooSlow => "Too slow",
            Reason::OutOfTime => "Out of time",
            Reason::Wrecked => "Wrecked",
            Reason::Quit => "You quit",
        }
    }
}

const PAY_STEP: f64 = 500.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WrongWay {
    ClosedRoad,
    Backwards,
}

impl WrongWay {
    pub fn advice(self) -> &'static str {
        match self {
            WrongWay::ClosedRoad => "This road is closed",
            WrongWay::Backwards => "Turn around",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Countdown,
    Driving,
    Cleared,
    Draft,
    Over(Reason),
    Victory,
}

#[derive(Clone, Debug)]
pub struct Params {
    pub stages: usize,
    pub first_m: f64,
    pub growth: f64,
    pub rally: usize,
    pub rally_step_m: f64,
    pub clear_m: f32,
    pub tail_m: f32,
    pub countdown_s: f64,
    pub effort_start: f64,
    pub catch_up: f64,
    pub pay_base: f64,
    pub pay_growth: f64,
    pub fast_per_s: f64,
    pub victory_bonus: f64,
    pub window: usize,
    pub cards: usize,
    pub level_max: i64,
    pub checkpoint_m: f64,
    pub coin_gap_m: f64,
    pub coin_pay: f64,
    pub coin_reach_m: f32,
    pub weather: Vec<String>,
    pub weather_hard_last: usize,
    pub retries: i64,
    pub rerolls: i64,
    pub cut_mult: f64,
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
            effort_start: c.f64("run_effort_start"),
            catch_up: c.f64("run_catch_up"),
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
            rerolls: c.f64("run_rerolls") as i64,
            cut_mult: c.f64("run_cut_penalty_mult"),
            cut_grace_s: c.f64("run_cut_penalty_grace_s"),
            weather: c.get("run_stage_weather").and_then(config::Value::as_str).unwrap_or("").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            weather_hard_last: c.f64("run_weather_hard_last") as usize,
        }
    }

    pub fn stage_m(&self, k: usize) -> f64 {
        (self.first_m + self.rally_step_m * self.rally as f64) * self.growth.powi(k as i32)
    }

    pub fn catch_up(&self, rival: f64, player: f64) -> f64 {
        rival + self.catch_up * (player - rival).max(0.0)
    }

    pub fn weather_for(&self, k: usize) -> &str {
        self.weather.get(k).or_else(|| self.weather.last()).map_or("", String::as_str)
    }

    pub fn stage_pay(&self, mult: f64, k: usize) -> i64 {
        ((self.pay_base * self.pay_growth.powi(k as i32) * mult / PAY_STEP).round().max(1.0) * PAY_STEP) as i64
    }

    pub fn victory_pay(&self, mult: f64) -> i64 {
        (self.victory_bonus * mult).round() as i64
    }

    pub fn rally_pay(&self, mult: f64) -> i64 {
        (0..self.stages).map(|k| self.stage_pay(mult, k)).sum::<i64>() + self.victory_pay(mult)
    }
}

const WEATHER_SEED: u64 = 0x5745_4154_4845_5221;
const WEATHER_FLOOR: f64 = 0.05;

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Payout {
    pub stage: i64,
    pub fast: i64,
    pub coins: i64,
    pub stunts: i64,
}

impl Payout {
    pub fn total(&self) -> i64 {
        self.due() + self.stunts
    }

    pub fn due(&self) -> i64 {
        self.stage + self.fast + self.coins
    }
}

pub const REPAIR: &str = "repair";

fn draft_slot_rng(seed: u64, stage: usize, slot: usize, host_card: &str) -> Rng {
    let mut h = seed ^ (stage as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (slot as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    for b in host_card.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x1000_0000_01B3);
    }
    Rng::new(h)
}

const PACE_SPAN: usize = 10;

const SHOWN_MIN_SHARE: f32 = 0.8;
const SHOWN_SLACK_M: f32 = 50.0;

#[cfg_attr(test, derive(Clone, Debug))]
pub struct Run {
    pub car: String,
    pub opponent: String,
    pub pay_mult: f64,
    pub k: usize,
    pub phase: Phase,
    pub stage: Option<Stage>,
    pub progress: usize,
    pub elapsed_s: f64,
    pub penalty_s: f64,
    left_route: Option<(usize, f64)>,
    pub stopped_by: Option<Reason>,
    pub countdown_s: f64,
    pub target_s: f64,
    pub pace: Vec<f64>,
    pub ghost_grip: f64,
    pub rival_pi: Option<f64>,
    pub rival_gain: i64,
    pub rival_waits: bool,
    at: [f32; 2],
    pub ghost_line: Vec<[f32; 2]>,
    pub ghost_height: Vec<f32>,
    pub shown_line: Vec<[f32; 2]>,
    pub brake_limit: Vec<f64>,
    pub cue_car: Option<target::Car>,
    pub pay: Payout,
    pub earned: i64,
    pub victory_bonus: i64,
    pub offer: Vec<String>,
    pub hp_history: Vec<f32>,
    pub taken: Vec<(String, i64)>,
    pub params: Params,
    pub coins: Vec<[f32; 2]>,
    pub coins_got: i64,
    start_coins: Vec<[f32; 2]>,
    pub retries_left: i64,
    pub rerolls_left: i64,
    pub spent: std::collections::HashSet<usize>,
    cum: Vec<f32>,
    pub trace: Trace,
    stats_counted: bool,
    pub(crate) paid: bool,
    rng: Rng,
    seed: u64,
}

impl Run {
    pub fn new(car: &str, opponent: &str, pay_mult: f64, seed: u64, mut params: Params) -> Run {
        params.weather = draw_weather(&params, &mut Rng::new(seed ^ WEATHER_SEED));
        Run { car: car.into(), opponent: opponent.into(), pay_mult, k: 0, phase: Phase::Countdown, stage: None, progress: 0, elapsed_s: 0.0, penalty_s: 0.0, left_route: None, stopped_by: None, countdown_s: 0.0, target_s: 0.0, pace: Vec::new(), ghost_grip: 1.0, rival_pi: None, rival_gain: 0, rival_waits: false, at: [0.0; 2], ghost_line: Vec::new(), ghost_height: Vec::new(), shown_line: Vec::new(), brake_limit: Vec::new(), cue_car: None, pay: Payout::default(), earned: 0, victory_bonus: 0, offer: Vec::new(), hp_history: Vec::new(), taken: Vec::new(), coins: Vec::new(), coins_got: 0, start_coins: Vec::new(), retries_left: params.retries.max(0), rerolls_left: params.rerolls.max(0), spent: Default::default(), cum: Vec::new(), trace: Trace::default(), stats_counted: false, paid: false, rng: Rng::new(seed), seed, params }
    }

    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    pub fn stage_rng(&self) -> Rng {
        Rng::new(self.seed ^ (self.k as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    pub fn group_clear(&mut self) {
        self.stopped_by = match self.phase {
            Phase::Over(why) if why != Reason::TooSlow => Some(why),
            _ => None,
        };
        let stage = self.params.stage_pay(self.pay_mult, self.k);
        self.pay = Payout { stage, fast: 0, coins: self.coins_pay(), stunts: self.pay.stunts };
        self.earned += self.pay.due();
        self.phase = Phase::Cleared;
    }

    pub fn stop(&mut self, final_stunts: impl FnOnce() -> i64) {
        match self.phase {
            Phase::Countdown => self.phase = Phase::Over(Reason::OutOfTime),
            Phase::Driving => self.end_driving(Phase::Over(Reason::OutOfTime), final_stunts),
            _ => {}
        }
    }

    fn end_driving(&mut self, phase: Phase, final_stunts: impl FnOnce() -> i64) {
        self.pay.stunts = final_stunts();
        self.earned += self.pay.stunts;
        self.phase = phase;
    }

    pub fn begin_stage(&mut self, stage: Stage, pace: Vec<f64>) {
        let mut cum = vec![0.0];
        for w in stage.line.windows(2) {
            let d = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
            cum.push(cum.last().copied().unwrap_or(0.0) + d);
        }
        self.set_pace(pace);
        self.start_coins.clear();
        self.cum = cum;
        self.stage = Some(stage);
        self.restart();
    }

    pub fn set_pace(&mut self, pace: Vec<f64>) {
        self.target_s = pace.last().copied().unwrap_or(0.0);
        self.pace = pace;
    }

    pub fn set_coins(&mut self, coins: Vec<[f32; 2]>) {
        self.coins = coins.clone();
        self.start_coins = coins;
    }

    fn restart(&mut self) {
        let Run {
            car: _,
            opponent: _,
            pay_mult: _,
            k: _,
            phase,
            stage: _,
            progress,
            elapsed_s,
            penalty_s,
            left_route,
            stopped_by,
            countdown_s,
            target_s: _,
            pace: _,
            ghost_grip: _,
            rival_pi: _,
            rival_gain: _,
            rival_waits: _,
            at,
            ghost_line,
            ghost_height: _,
            shown_line: _,
            brake_limit: _,
            cue_car: _,
            pay,
            earned: _,
            victory_bonus: _,
            offer: _,
            hp_history,
            taken: _,
            params,
            coins,
            coins_got,
            start_coins,
            retries_left: _,
            rerolls_left: _,
            spent: _,
            cum: _,
            trace,
            stats_counted: _,
            paid,
            rng: _,
            seed: _,
        } = self;
        *phase = Phase::Countdown;
        *progress = 0;
        *elapsed_s = 0.0;
        *penalty_s = 0.0;
        *left_route = None;
        *stopped_by = None;
        *countdown_s = params.countdown_s;
        *at = ghost_line.first().copied().unwrap_or_default();
        *pay = Payout::default();
        hp_history.clear();
        coins.clone_from(start_coins);
        *coins_got = 0;
        *trace = Trace::default();
        *paid = false;
    }

    pub fn can_retry(&self) -> bool {
        matches!(self.phase, Phase::Over(Reason::Wrecked | Reason::TooSlow | Reason::OutOfTime)) && self.retries_left > 0 && self.stage.is_some()
    }

    pub fn can_restart(&self) -> bool {
        matches!(self.phase, Phase::Countdown | Phase::Driving) && self.retries_left > 0 && self.stage.is_some()
    }

    pub fn retry(&mut self) -> bool {
        if !self.can_retry() {
            return false;
        }
        self.spend_retry()
    }

    pub fn restart_stage(&mut self, stunts: i64) -> bool {
        if !self.can_restart() {
            return false;
        }
        self.quit(stunts);
        self.spend_retry()
    }

    fn spend_retry(&mut self) -> bool {
        self.retries_left -= 1;
        self.restart();
        true
    }

    pub fn delta_s(&self) -> f64 {
        self.total_s() - self.pace_here()
    }

    pub fn total_s(&self) -> f64 {
        self.elapsed_s + self.penalty_s
    }

    pub fn finish_s(&self) -> Option<f64> {
        self.stopped_by.is_none().then(|| self.total_s())
    }

    pub fn lost_to_penalty(&self) -> bool {
        self.phase == Phase::Over(Reason::TooSlow) && self.elapsed_s <= self.target_s
    }

    fn pace_here(&self) -> f64 {
        let (l, t, p) = (&self.ghost_line, &self.pace, self.at);
        let n = l.len().min(t.len());
        let here = self.progress + 1;
        let near = (here.saturating_sub(PACE_SPAN)..(here + PACE_SPAN).min(n.saturating_sub(1))).map(|i| {
            let (a, b) = (l[i], l[i + 1]);
            let (ux, uz) = (b[0] - a[0], b[1] - a[1]);
            let f = (((p[0] - a[0]) * ux + (p[1] - a[1]) * uz) / (ux * ux + uz * uz).max(1e-9)).clamp(0.0, 1.0);
            ((p[0] - a[0] - ux * f).hypot(p[1] - a[1] - uz * f), t[i] + (t[i + 1] - t[i]) * f as f64)
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map_or_else(|| t.get(here).copied().unwrap_or(0.0), |x| x.1)
    }

    pub fn checkpoint(&self) -> usize {
        let Some(last) = self.cum.len().checked_sub(1) else { return 0 };
        let step = self.params.checkpoint_m.max(1.0) as f32;
        let reached = self.left_route.map_or(self.progress, |(left, _)| left).min(last);
        let mark = (self.cum[reached] / step).floor() * step;
        self.cum[..=reached].iter().rposition(|c| *c <= mark).unwrap_or(0)
    }

    pub fn back_to_checkpoint(&mut self) -> usize {
        self.progress = self.checkpoint();
        self.left_route = None;
        self.progress
    }

    pub fn shown_here_m(&self) -> f32 {
        let road = self.cum.get(self.progress).copied().unwrap_or(0.0);
        let Some(&p) = self.stage.as_ref().and_then(|s| s.line.get(self.progress)) else { return 0.0 };
        let (mut s, mut last, mut best) = (0.0, self.shown_line.first().copied().unwrap_or(p), (f32::MAX, 0.0));
        for &q in &self.shown_line {
            s += (q[0] - last[0]).hypot(q[1] - last[1]);
            last = q;
            let off = (q[0] - p[0]).hypot(q[1] - p[1]);
            if off < best.0 && s >= road * SHOWN_MIN_SHARE - SHOWN_SLACK_M && s <= road + SHOWN_SLACK_M {
                best = (off, s);
            }
        }
        best.1
    }

    pub fn left_m(&self) -> f64 {
        (self.stage_m() - self.along_m()).max(0.0)
    }

    pub fn stage_m(&self) -> f64 {
        self.cum.last().copied().unwrap_or(0.0) as f64
    }

    pub fn along_m(&self) -> f64 {
        self.cum.get(self.progress).copied().unwrap_or(0.0) as f64
    }

    pub fn pace_points(&self) -> Vec<[f64; 2]> {
        let route = self.pace.iter().skip(1).zip(&self.cum).map(|(t, m)| [*t, *m as f64]);
        std::iter::once([0.0, 0.0]).chain(route).collect()
    }

    pub fn tick(&mut self, dt: f64, p: [f32; 2], wrecked: bool, final_stunts: impl FnOnce() -> i64) -> bool {
        match self.phase {
            Phase::Countdown => {
                self.countdown_s -= dt;
                self.at = p;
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
                    self.end_driving(Phase::Over(Reason::Wrecked), final_stunts);
                    return true;
                }
                if let Some(s) = &self.stage {
                    let from = self.progress;
                    self.progress = stage::progress(&s.line, from, self.params.window, p);
                    let on = stage::on_route(&s.line, self.progress, p);
                    let done = on && self.progress + 1 >= s.line.len();
                    match self.left_route {
                        None if !on && from > 0 => self.left_route = Some((from, self.elapsed_s)),
                        Some((left, t)) if on => {
                            self.left_route = None;
                            self.penalty_s += self.cut_penalty(left, self.elapsed_s - t);
                        }
                        _ => {}
                    }
                    self.trace.add(self.elapsed_s, self.along_m());
                    if done {
                        return self.finish(final_stunts);
                    }
                }
                false
            }
            _ => false,
        }
    }

    pub fn off_route(&self) -> bool {
        self.phase == Phase::Driving && self.left_route.is_some()
    }

    pub fn wrong_way(&self, forward: [f32; 2]) -> Option<WrongWay> {
        let line = &self.stage.as_ref().filter(|_| self.off_route())?.line;
        match stage::dir_on_passed(line, self.progress, self.at) {
            None => Some(WrongWay::ClosedRoad),
            Some(dir) => (dir[0] * forward[0] + dir[1] * forward[1] < 0.0).then_some(WrongWay::Backwards),
        }
    }

    pub fn coin_value(&self) -> i64 {
        (self.params.coin_pay * self.pay_mult).round() as i64
    }

    fn coins_pay(&self) -> i64 {
        self.coins_got * self.coin_value()
    }

    fn cut_penalty(&self, left: usize, off_s: f64) -> f64 {
        let at = |i: usize| self.pace.get(i + 1).copied().unwrap_or(0.0);
        let p = self.params.cut_mult * (at(self.progress) - at(left)) - off_s;
        if p > self.params.cut_grace_s { p } else { 0.0 }
    }

    fn finish(&mut self, final_stunts: impl FnOnce() -> i64) -> bool {
        self.trace.finish(self.total_s());
        let mult = self.pay_mult;
        let spare = self.target_s - self.total_s();
        if spare < 0.0 {
            self.end_driving(Phase::Over(Reason::TooSlow), final_stunts);
            return true;
        }
        self.end_driving(Phase::Cleared, final_stunts);
        let stage = self.params.stage_pay(mult, self.k);
        self.pay = Payout {
            stage,
            fast: ((spare * self.params.fast_per_s * mult).round() as i64).min(stage),
            coins: self.coins_pay(),
            stunts: self.pay.stunts,
        };
        self.earned += self.pay.due();
        true
    }

    pub fn roll_draft(&mut self, pool: &[String]) -> Vec<String> {
        let mut pool = pool.to_vec();
        self.rng.shuffle(&mut pool);
        pool.truncate(self.params.cards);
        pool
    }

    pub fn can_reroll(&self, pool: &[String]) -> bool {
        self.phase == Phase::Draft && self.rerolls_left > 0 && pool.iter().any(|c| !self.offer.contains(c))
    }

    pub fn reroll(&mut self, pool: &[String]) -> bool {
        if !self.can_reroll(pool) {
            return false;
        }
        let (old, new): (Vec<String>, Vec<String>) = pool.iter().cloned().partition(|c| self.offer.contains(c));
        let mut cards = self.roll_draft(&new);
        cards.extend(self.roll_draft(&old));
        cards.truncate(self.params.cards);
        self.offer = cards;
        self.rerolls_left -= 1;
        true
    }

    pub fn advance(&mut self, pool: &[String]) {
        if !self.advanceable() {
            return;
        }
        let cards = self.roll_draft(pool);
        self.open_draft(&cards);
    }

    pub fn advance_with(&mut self, cards: &[String]) {
        if !self.advanceable() {
            return;
        }
        self.open_draft(cards);
    }

    fn advanceable(&mut self) -> bool {
        if self.phase != Phase::Cleared {
            return false;
        }
        if self.k + 1 >= self.params.stages {
            self.victory_bonus = self.params.victory_pay(self.pay_mult);
            self.earned += self.victory_bonus;
            self.phase = Phase::Victory;
            return false;
        }
        true
    }

    fn open_draft(&mut self, cards: &[String]) {
        self.offer = cards.to_vec();
        self.phase = Phase::Draft;
    }

    pub fn repair_advance(&mut self) -> bool {
        if self.phase == Phase::Cleared {
            if !self.advanceable() {
                return false;
            }
        } else if self.phase != Phase::Draft {
            return false;
        }
        self.offer.clear();
        self.move_on();
        true
    }

    pub fn shared_draft(&self, host: &[String], own_pool: &[String]) -> Vec<String> {
        let reserved: Vec<&String> = host.iter().filter(|c| own_pool.contains(c)).collect();
        let mut used: Vec<String> = Vec::new();
        let mut cards = Vec::new();
        for (slot, card) in host.iter().enumerate() {
            if own_pool.contains(card) && !used.contains(card) {
                used.push(card.clone());
                cards.push(card.clone());
                continue;
            }
            let mut cand: Vec<&String> = own_pool.iter().filter(|c| !used.contains(c) && !reserved.contains(c)).collect();
            if cand.is_empty() {
                cand = own_pool.iter().filter(|c| !used.contains(c)).collect();
            }
            if cand.is_empty() {
                continue;
            }
            let pick = cand[draft_slot_rng(self.seed, self.k, slot, card).below(cand.len())].clone();
            used.push(pick.clone());
            cards.push(pick);
        }
        cards
    }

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
        self.move_on();
        Some(held)
    }

    fn move_on(&mut self) {
        self.k += 1;
        self.retries_left = self.params.retries;
    }

    pub fn quit(&mut self, stunts: i64) {
        match self.phase {
            Phase::Cleared | Phase::Draft => {
                self.k += 1;
                self.offer.clear();
            }
            Phase::Driving => self.end_driving(Phase::Over(Reason::Quit), || stunts),
            _ => {}
        }
        self.halt();
    }

    pub fn halt(&mut self) {
        if !matches!(self.phase, Phase::Over(_) | Phase::Victory) {
            self.phase = Phase::Over(Reason::Quit);
        }
    }

    pub fn level(&self, key: &str) -> i64 {
        1 + self.held(key)
    }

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

    fn steady(n: usize) -> Vec<f64> {
        (0..n).map(|i| i as f64 * 1.5).collect()
    }

    fn drive(r: &mut Run, speed: f32) {
        let n = r.stage.as_ref().unwrap().line.len();
        for i in 0..n * 100 {
            if r.phase != Phase::Driving && r.phase != Phase::Countdown { break; }
            r.tick(0.1, [i as f32 * speed * 0.1, 0.0], false, || 0);
        }
    }

    #[test]
    fn fast_clear_pays_then_drafts_then_next_stage() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        drive(&mut r, 30.0);
        assert_eq!(r.phase, Phase::Cleared);
        assert!(r.pay.total() > 0);
        r.advance(&["a".into(), "b".into(), "c".into(), "d".into()]);
        assert_eq!(r.phase, Phase::Draft);
        assert_eq!(r.offer.len(), r.params.cards);
        assert!(!r.offer.contains(&REPAIR.to_string()), "repair is chosen on the damage report, not in the draft");
        assert!(r.pick("nope").is_none());
        let k = r.offer[0].clone();
        assert_eq!(r.pick(&k), Some(1));
        assert_eq!(r.level(&k), 2, "that item, one level up");
        assert_eq!(r.k, 1);
    }

    #[test]
    fn the_stage_is_traced_from_the_start_to_the_official_time_at_the_finish() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        drive(&mut r, 30.0);
        let points = r.trace.over(r.stage_m());
        assert!(points.len() > 5 && points[0][0] < 0.2, "{points:?}");
        assert!(points.windows(2).all(|w| w[1][0] > w[0][0] && w[1][1] >= w[0][1]), "{points:?}");
        assert_eq!(points.last(), Some(&[r.total_s(), 100.0]));
    }

    #[test]
    fn a_stage_driven_again_is_traced_afresh() {
        let started = || {
            let mut r = Run::new("x", "o", 1.0, 1, Params { retries: 2, ..params() });
            r.begin_stage(straight(31), steady(32));
            drive_through(&mut r, &[[20.0, 0.0], [40.0, 0.0], [60.0, 0.0]]);
            assert!(!r.trace.over(r.stage_m()).is_empty());
            r
        };
        let mut again = started();
        assert!(again.restart_stage(0));
        assert!(again.trace.over(300.0).is_empty());
        let mut retried = started();
        retried.tick(0.1, [60.0, 0.0], true, || 0);
        assert!(!retried.trace.over(300.0).is_empty(), "a wreck keeps the line it had");
        assert!(retried.retry());
        assert!(retried.trace.over(300.0).is_empty());
        let mut next = started();
        next.begin_stage(straight(11), steady(12));
        assert!(next.trace.over(300.0).is_empty());
    }

    #[test]
    fn a_checkpoint_reset_shows_as_a_drop_in_the_trace() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(31), steady(32));
        let up: Vec<[f32; 2]> = (0..12).map(|i| [i as f32 * 7.0, 0.0]).collect();
        drive_through(&mut r, &up);
        let before = r.along_m();
        r.back_to_checkpoint();
        let at = [r.along_m() as f32, 0.0];
        assert!(r.along_m() < before);
        for _ in 0..10 {
            r.tick(0.1, at, false, || 0);
        }
        let points = r.trace.over(r.stage_m());
        assert!(points.windows(2).any(|w| w[1][1] < w[0][1]), "{points:?}");
    }

    #[test]
    fn the_targets_pace_is_a_line_from_the_start_to_the_target_time_at_the_finish() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        let points = r.pace_points();
        assert_eq!((points[0], points[1], points[2]), ([0.0, 0.0], [1.5, 0.0], [3.0, 10.0]));
        assert_eq!(points.last(), Some(&[r.target_s, 100.0]));
    }

    #[test]
    fn repair_advance_skips_the_draft_and_clears_an_open_offer() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        drive(&mut r, 30.0);
        assert_eq!(r.phase, Phase::Cleared);
        assert!(r.repair_advance(), "from cleared it goes straight to the next stage");
        assert_eq!((r.k, r.phase), (1, Phase::Cleared));
        r.advance_with(&["a".into(), "b".into()]);
        assert_eq!(r.phase, Phase::Draft);
        assert!(r.repair_advance(), "after opening the draft it still skips it");
        assert_eq!(r.k, 2);
        assert!(r.offer.is_empty());
        let mut last = Run::new("x", "o", 1.0, 1, params());
        last.k = last.params.stages - 1;
        last.begin_stage(straight(11), steady(12));
        drive(&mut last, 30.0);
        assert!(!last.repair_advance(), "the last stage finishes the run instead");
        assert_eq!(last.phase, Phase::Victory);
    }

    fn drafting(pool: &[String], rerolls: i64) -> Run {
        let mut r = Run::new("x", "o", 1.0, 1, Params { rerolls, retries: 1, ..params() });
        r.begin_stage(straight(11), steady(12));
        drive(&mut r, 30.0);
        r.advance(pool);
        assert_eq!(r.phase, Phase::Draft);
        r
    }

    #[test]
    fn a_reroll_deals_cards_that_were_not_on_offer_and_is_spent_for_the_whole_run() {
        let pool: Vec<String> = ["a", "b", "c", "d", "e", "f", "g"].map(String::from).to_vec();
        let mut r = drafting(&pool, 1);
        let old = r.offer.clone();
        assert!(r.reroll(&pool));
        assert_eq!((r.offer.len(), r.rerolls_left, r.phase, r.k), (old.len(), 0, Phase::Draft, 0));
        assert!(r.offer.iter().all(|c| pool.contains(c) && !old.contains(c)), "{old:?} became {:?}", r.offer);
        let new = r.offer.clone();
        assert!(!r.reroll(&pool), "only the one");
        assert_eq!(r.offer, new);
        r.pick(&new[0]);
        r.begin_stage(straight(11), steady(12));
        assert!(r.restart_stage(0));
        drive(&mut r, 30.0);
        r.advance(&pool);
        assert_eq!(r.phase, Phase::Draft);
        assert!(!r.can_reroll(&pool), "a later draft does not bring it back");
    }

    #[test]
    fn a_reroll_from_a_small_pool_fills_up_with_old_cards_and_is_refused_when_nothing_is_new() {
        let pool: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        let mut r = drafting(&pool, 1);
        let old = r.offer.clone();
        let new = pool.iter().find(|c| !old.contains(c)).unwrap();
        assert!(!r.reroll(&old), "no other card to deal");
        assert_eq!((r.rerolls_left, &r.offer), (1, &old), "a refused reroll is not spent");
        assert!(r.reroll(&pool));
        assert!(r.offer.contains(new));
        assert_eq!(r.offer.iter().collect::<std::collections::HashSet<_>>().len(), old.len(), "still a full hand with no card twice");
    }

    #[test]
    fn shared_draft_keeps_takeable_cards_and_substitutes_the_rest_deterministically() {
        let r = Run::new("x", "o", 1.0, 7, params());
        let host: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        let own: Vec<String> = ["a", "x", "y", "z"].map(String::from).to_vec();
        let got = r.shared_draft(&host, &own);
        assert_eq!(got.len(), 3, "still three cards");
        assert_eq!(got[0], "a", "a card the guest has is kept in its slot");
        assert!(got.iter().all(|c| own.contains(c)), "every card comes from the guest's own pool");
        assert_eq!(got, r.shared_draft(&host, &own), "the substitution is deterministic");
        let all_shared = r.shared_draft(&host, &host);
        assert_eq!(all_shared, host, "with the same pool the host's cards are unchanged");
    }

    #[test]
    fn a_shared_offer_opens_the_draft_with_the_hosts_cards() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        drive(&mut r, 30.0);
        assert_eq!(r.phase, Phase::Cleared);
        r.advance_with(&["b".into(), "a".into()]);
        assert_eq!(r.phase, Phase::Draft);
        assert_eq!(r.offer, vec!["b".to_string(), "a".to_string()]);
        assert_eq!(r.pick("a"), Some(1));
        assert_eq!(r.k, 1);
    }

    #[test]
    fn speed_bonus_never_beats_the_stage_pay() {
        let mut p = params();
        p.fast_per_s = 1e9;
        let mut r = Run::new("x", "o", 1.0, 1, p);
        r.begin_stage(straight(11), steady(12));
        drive(&mut r, 30.0);
        assert_eq!(r.phase, Phase::Cleared);
        assert!(r.pay.fast > 0);
        assert_eq!(r.pay.fast, r.pay.stage);
    }

    #[test]
    fn the_distance_along_the_drawn_line_follows_that_line_not_the_road() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        r.shown_line = (0..=50).map(|i| [i as f32 * 2.0, 0.0]).collect();
        r.progress = 5;
        assert_eq!(r.shown_here_m(), 50.0);
    }

    #[test]
    fn checkpoints_are_the_last_mark_passed() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        assert_eq!(r.checkpoint(), 0);
        r.progress = 5;
        assert_eq!(r.checkpoint(), 3);
        assert_eq!(r.back_to_checkpoint(), 3);
        assert_eq!(r.progress, 3);
    }

    #[test]
    fn a_reset_off_the_route_goes_back_to_before_it_was_left_not_past_the_road_cut() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(31), steady(32));
        drive_through(&mut r, &[[20.0, 0.0], [40.0, 0.0], [90.0, 30.0], [170.0, 30.0]]);
        assert!(r.off_route());
        assert_eq!(r.back_to_checkpoint(), 3);
        r.tick(0.1, [30.0, 0.0], false, || 0);
        assert_eq!((r.progress, r.off_route(), r.penalty_s), (3, false, 0.0));
    }

    #[test]
    fn turning_back_on_the_stage_is_told_apart_from_a_closed_road() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(31), steady(32));
        drive_through(&mut r, &[[20.0, 0.0], [40.0, 0.0], [60.0, 0.0]]);
        let (ahead, back) = ([1.0, 0.0], [-1.0, 0.0]);
        assert_eq!(r.wrong_way(back), None, "still at the furthest point");
        drive_through(&mut r, &[[30.0, 0.0]]);
        assert_eq!(r.wrong_way(back), Some(WrongWay::Backwards));
        assert_eq!(r.wrong_way(ahead), None, "driving the stage again after turning round");
        drive_through(&mut r, &[[30.0, 40.0]]);
        assert_eq!(r.wrong_way(ahead), Some(WrongWay::ClosedRoad));
    }

    #[test]
    fn a_checkpoint_with_no_stage_loaded_is_the_start_not_a_panic() {
        let r = Run::new("x", "o", 1.0, 1, params());
        assert_eq!(r.checkpoint(), 0);
    }

    #[test]
    fn driving_through_coins_takes_and_pays_them() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        r.coins = vec![[30.0, 0.0], [70.0, 0.0]];
        let n = r.coins.len();
        r.countdown_s = 0.0;
        drive(&mut r, 30.0);
        assert_eq!(r.phase, Phase::Cleared);
        assert_eq!(r.coins_got, n as i64);
        assert!(r.coins.is_empty());
        assert!(r.pay.coins > 0);
        let mut miss = Run::new("x", "o", 1.0, 1, params());
        miss.begin_stage(straight(11), steady(12));
        miss.coins = vec![[30.0, 0.0]];
        miss.countdown_s = 0.0;
        miss.tick(0.1, [0.0, 50.0], false, || 0);
        miss.tick(0.1, [50.0, 50.0], false, || 0);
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

    fn drive_through(r: &mut Run, path: &[[f32; 2]]) {
        r.countdown_s = 0.0;
        r.tick(0.1, [0.0, 0.0], false, || 0);
        for &p in path {
            r.tick(0.1, p, false, || 0);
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
        r.begin_stage(straight(11), steady(12));
        drive_through(&mut r, &[[10.0, 0.0], [20.0, 0.0], [40.0, 30.0], [100.0, 0.0]]);
        assert!(r.penalty_s > 0.0);
        assert!(r.elapsed_s < r.target_s, "the clock alone beat the target");
        assert_eq!(r.phase, Phase::Over(Reason::TooSlow));
        assert!(r.lost_to_penalty());
    }

    #[test]
    fn an_off_that_gains_nothing_or_little_costs_nothing() {
        let mut r = Run::new("x", "o", 1.0, 1, cut_params());
        r.begin_stage(straight(11), steady(12));
        let mut path = vec![[10.0, 0.0], [20.0, 0.0]];
        path.extend(std::iter::repeat_n([25.0, 30.0], 30));
        path.push([30.0, 0.0]);
        drive_through(&mut r, &path);
        assert_eq!(r.penalty_s, 0.0, "slower off the road than the ghost on it");
        let mut path = vec![[40.0, 0.0]];
        path.extend(std::iter::repeat_n([45.0, 30.0], 25));
        path.push([50.0, 0.0]);
        for &p in &path {
            r.tick(0.1, p, false, || 0);
        }
        assert_eq!(r.penalty_s, 0.0, "a gain under the grace is let off");
        assert_eq!(r.phase, Phase::Driving);
    }

    #[test]
    fn passing_far_to_the_side_of_the_finish_does_not_finish_the_stage() {
        let mut r = Run::new("x", "o", 1.0, 1, cut_params());
        r.begin_stage(straight(11), steady(12));
        drive_through(&mut r, &[[20.0, 0.0], [40.0, 0.0], [60.0, 60.0], [100.0, 60.0], [110.0, 60.0]]);
        assert_eq!((r.phase, r.off_route()), (Phase::Driving, true));
        r.tick(0.1, [100.0, 0.0], false, || 0);
        assert_ne!(r.phase, Phase::Driving, "over the line itself");
        assert!(r.penalty_s > 0.0, "the road cut on the way is still charged");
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
        r.begin_stage(straight(11), steady(12));
        drive(&mut r, 2.0);
        assert_eq!(r.phase, Phase::Over(Reason::TooSlow));
    }

    #[test]
    fn wreck_and_quit_end_the_run() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        r.countdown_s = 0.0;
        r.tick(0.1, [0.0, 0.0], false, || 0);
        assert_eq!(r.phase, Phase::Driving);
        r.tick(0.1, [0.0, 0.0], true, || 0);
        assert_eq!(r.phase, Phase::Over(Reason::Wrecked));
        let mut q = Run::new("x", "o", 1.0, 1, params());
        q.quit(0);
        assert_eq!(q.phase, Phase::Over(Reason::Quit));
    }

    #[test]
    fn a_lost_stage_can_be_retried_from_the_start_until_the_retries_run_out() {
        let mut p = params();
        p.retries = 2;
        let mut r = Run::new("x", "o", 1.0, 1, p);
        r.begin_stage(straight(11), steady(12));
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
        r.tick(0.1, [0.0, 0.0], false, || 0);
        r.tick(0.1, [0.0, 0.0], true, || 0);
        assert_eq!(r.phase, Phase::Over(Reason::Wrecked));
        assert!(!r.can_retry() && !r.retry(), "no retries left");
        assert_eq!(r.phase, Phase::Over(Reason::Wrecked));
    }

    #[test]
    fn every_new_stage_starts_with_its_own_retry_and_an_unused_one_is_lost() {
        for spent in [0, 1] {
            for repaired in [false, true] {
                let mut r = Run::new("x", "o", 1.0, 1, Params { retries: 1, ..params() });
                r.retries_left -= spent;
                r.phase = Phase::Cleared;
                if repaired {
                    assert!(r.repair_advance());
                } else {
                    r.advance_with(&["a".to_string()]);
                    assert!(r.pick("a").is_some());
                }
                assert_eq!((r.k, r.retries_left), (1, 1), "{spent} spent, repaired: {repaired}");
            }
        }
    }

    #[test]
    fn a_retried_stage_is_the_fresh_one_again_apart_from_what_the_run_keeps() {
        let mut p = params();
        p.retries = 1;
        let mut r = Run::new("x", "o", 1.0, 1, p);
        r.ghost_line = straight(12).line;
        r.begin_stage(straight(11), steady(12));
        r.set_coins(vec![[30.0, 0.0], [70.0, 0.0]]);
        let fresh = r.clone();
        r.countdown_s = 0.0;
        for x in [0.0, 30.0, 50.0] {
            r.tick(0.1, [x, 0.0], false, || 0);
        }
        r.tick(0.1, [50.0, 90.0], false, || 0);
        r.penalty_s = 2.0;
        r.tick(0.1, [50.0, 90.0], true, || 300);
        assert_eq!((r.phase, r.coins_got, r.off_route(), r.left_route.is_some()), (Phase::Over(Reason::Wrecked), 1, false, true));
        (r.paid, r.stats_counted) = (true, true);
        r.hp_history.push(0.5);
        assert!(r.retry());
        assert_eq!((r.retries_left, r.earned, r.stats_counted), (0, 300, true), "a spent retry, stunt money and the counted run stay");
        (r.retries_left, r.earned, r.stats_counted) = (fresh.retries_left, fresh.earned, fresh.stats_counted);
        assert_eq!(format!("{r:#?}"), format!("{fresh:#?}"));
    }

    #[test]
    fn stunt_money_counts_as_earned_once_however_the_driving_ends() {
        type End = fn(&mut Run);
        let ends: [(&str, End); 4] = [
            ("wrecked", |r| {
                r.tick(0.1, [0.0, 0.0], true, || 300);
            }),
            ("stopped", |r| r.stop(|| 300)),
            ("quit", |r| r.quit(300)),
            ("restarted", |r| assert!(r.restart_stage(300))),
        ];
        for (how, end) in ends {
            let mut p = params();
            p.retries = 1;
            let mut r = Run::new("x", "o", 1.0, 1, p);
            r.begin_stage(straight(11), steady(12));
            drive_through(&mut r, &[[10.0, 0.0]]);
            assert_eq!(r.phase, Phase::Driving, "{how}");
            end(&mut r);
            assert_eq!(r.earned, 300, "{how}");
            r.quit(300);
            assert_eq!(r.earned, 300, "{how}, then quit");
        }
    }

    #[test]
    fn quitting_is_not_retried() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        r.retries_left = 1;
        r.quit(0);
        assert!(!r.retry());
        assert_eq!(r.phase, Phase::Over(Reason::Quit));
    }

    #[test]
    fn quitting_after_a_stage_is_cleared_counts_that_stage() {
        for advanced in [false, true] {
            let mut r = Run::new("x", "o", 1.0, 1, params());
            r.begin_stage(straight(11), steady(12));
            drive(&mut r, 30.0);
            assert_eq!(r.phase, Phase::Cleared);
            if advanced {
                r.advance(&[]);
                assert_eq!(r.phase, Phase::Draft);
            }
            r.quit(0);
            assert_eq!((r.k, r.phase), (1, Phase::Over(Reason::Quit)), "advanced: {advanced}");
        }
    }

    #[test]
    fn quitting_during_a_stage_counts_only_the_stages_before_it() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        r.quit(0);
        assert_eq!(r.k, 0);
    }

    #[test]
    fn last_stage_wins_with_a_bonus_and_a_dearer_opponent_pays_more() {
        let mut a = Run::new("x", "o", 1.0, 1, params());
        let mut b = Run::new("x", "o", 2.0, 1, params());
        for r in [&mut a, &mut b] {
            for k in 0..r.params.stages {
                r.k = k;
                r.begin_stage(straight(11), steady(12));
                drive(r, 30.0);
                r.advance(&[]);
                if k + 1 < r.params.stages { r.repair_advance(); }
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
    fn the_first_delta_at_the_green_light_is_measured_from_the_start_not_where_the_car_was_before() {
        let mut r = Run::new("a", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        r.ghost_line = (0..12).map(|i| [i as f32 * 10.0 - 10.0, 0.0]).collect();
        r.at = [50.0, 0.0];
        r.countdown_s = 0.0;
        r.tick(0.1, [-10.0, 0.0], false, || 0);
        assert_eq!((r.phase, r.delta_s()), (Phase::Driving, 0.0));
    }

    #[test]
    fn the_rival_closes_its_share_of_the_gap_and_holds_when_it_is_ahead() {
        let p = Params { catch_up: 0.65, ..params() };
        assert_eq!(p.catch_up(200.0, 300.0), 265.0);
        assert_eq!(p.catch_up(-100.0, 100.0), 30.0);
        assert_eq!((p.catch_up(300.0, 300.0), p.catch_up(300.0, 200.0)), (300.0, 300.0));
    }

    #[test]
    fn a_group_clear_pays_the_stage_and_coins_but_no_speed_bonus() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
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
    fn a_group_clear_counts_the_stunts_of_a_player_who_wrecked_or_was_too_slow() {
        for wrecked in [true, false] {
            let mut r = Run::new("x", "o", 1.0, 1, params());
            r.begin_stage(straight(11), steady(12));
            drive_through(&mut r, &[[10.0, 0.0]]);
            r.elapsed_s = r.target_s + 1.0;
            r.tick(0.1, if wrecked { [20.0, 0.0] } else { [100.0, 0.0] }, wrecked, || 300);
            assert!(matches!(r.phase, Phase::Over(_)), "wrecked: {wrecked}");
            r.group_clear();
            assert_eq!((r.pay.stunts, r.earned), (300, r.pay.stage + r.pay.coins + 300), "wrecked: {wrecked}");
        }
    }

    #[test]
    fn coins_pay_what_each_pickup_showed_even_with_a_fractional_multiplier() {
        let mut r = Run::new("x", "o", 1.25, 1, params());
        r.params.coin_pay = 10.0;
        r.begin_stage(straight(11), steady(12));
        r.coins_got = 2;
        r.phase = Phase::Over(Reason::Wrecked);
        r.group_clear();
        assert_eq!(r.pay.coins, 2 * r.coin_value());
    }

    #[test]
    fn stopping_ends_the_stage_without_spending_a_retry() {
        let mut r = Run::new("x", "o", 1.0, 1, params());
        r.begin_stage(straight(11), steady(12));
        let left = r.retries_left;
        r.stop(|| 0);
        assert!(matches!(r.phase, Phase::Over(_)));
        assert_eq!(r.retries_left, left);
        assert_eq!(r.can_retry(), left > 0);
    }
}
