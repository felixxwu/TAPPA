//! Decides frame by frame which knob to cut or raise to stay inside the frame budget, learning each knob's cost from what its changes did (`adaptive_controller.gd`). Time arrives in the samples; nothing here reads a clock.

use super::knob::Knob;
use config::{Config, Value};
use std::collections::VecDeque;

const NOISE_MS: f64 = 0.2;
const MAX_COST_MS: f64 = 50.0;
const MIN_WINDOW: usize = 10;

#[derive(Clone, Debug)]
pub struct Params {
    pub margin: f64,
    pub window_s: f64,
    pub over_hold_s: f64,
    pub raise_hold_s: f64,
    pub fast_climb_factor: f64,
    pub drop_cooldown_s: f64,
    pub settle_s: f64,
    pub experiment_s: f64,
    pub revert_window_s: f64,
    pub backoff_s: Vec<f64>,
    pub backoff_shrink_s: f64,
    pub estimate_decay_s: f64,
    pub pause_ms: f64,
    pub miss_factor: f64,
    pub miss_count: i64,
}

impl Params {
    pub fn from_config(c: &Config) -> Params {
        let backoff_s = match c.get("adaptive_backoff_s") {
            Some(Value::List(l)) => l.iter().filter_map(Value::as_f64).collect(),
            _ => vec![30.0],
        };
        Params {
            margin: c.f64("adaptive_margin"),
            window_s: c.f64("adaptive_window_s"),
            over_hold_s: c.f64("adaptive_over_hold_s"),
            raise_hold_s: c.f64("adaptive_raise_hold_s"),
            fast_climb_factor: c.f64("adaptive_fast_climb_factor"),
            drop_cooldown_s: c.f64("adaptive_drop_cooldown_s"),
            settle_s: c.f64("adaptive_settle_s"),
            experiment_s: c.f64("adaptive_experiment_s"),
            revert_window_s: c.f64("adaptive_revert_window_s"),
            backoff_s,
            backoff_shrink_s: c.f64("adaptive_backoff_shrink_s"),
            estimate_decay_s: c.f64("adaptive_estimate_decay_s"),
            pause_ms: c.f64("adaptive_pause_ms"),
            miss_factor: c.f64("adaptive_miss_factor"),
            miss_count: c.i64("adaptive_miss_count"),
        }
    }
}

/// One drawn frame. `near_misses` is -1 when there is no streamer.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub now_s: f64,
    pub cost_ms: f64,
    pub budget_ms: f64,
    pub interval_ms: f64,
    pub gpu_ms: f64,
    pub draws: f64,
    pub prims: f64,
    pub quiet: bool,
    pub near_misses: i64,
}

/// A knob moved to `level`; the caller puts it into effect.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub knob: usize,
    pub level: i64,
    pub at_s: f64,
}

struct LastRaise {
    knob: usize,
    from: i64,
    at_s: f64,
    headroom: f64,
}

struct Experiment {
    knob: usize,
    from: i64,
    to: i64,
    at_s: f64,
    before: [f32; 3],
    sum: f64,
    n: f64,
    d_sum: f64,
    p_sum: f64,
}

#[derive(Clone, Copy)]
struct Frame {
    now: f64,
    cost: f64,
    interval: f64,
    draws: f64,
    prims: f64,
}

pub struct Controller {
    pub knobs: Vec<Knob>,
    pub params: Params,
    pub enabled: bool,
    pub at_floor: bool,
    pub last_decision_s: f64,
    changes: Vec<Change>,
    hist: VecDeque<Frame>,
    over_since: f64,
    room_since: f64,
    hold_until: f64,
    next_drop_s: f64,
    last_raise: Option<LastRaise>,
    exp: Option<Experiment>,
    misses: i64,
    decay_at: f64,
    fit: [f64; 10],
    per_draw: f64,
    per_kprim: f64,
    fit_ok: bool,
    fit_age: i64,
}

impl Controller {
    pub fn new(knobs: Vec<Knob>, params: Params) -> Controller {
        Controller {
            knobs,
            params,
            enabled: true,
            at_floor: false,
            last_decision_s: f64::NEG_INFINITY,
            changes: Vec::new(),
            hist: VecDeque::new(),
            over_since: f64::INFINITY,
            room_since: f64::INFINITY,
            hold_until: f64::NEG_INFINITY,
            next_drop_s: f64::NEG_INFINITY,
            last_raise: None,
            exp: None,
            misses: -1,
            decay_at: 0.0,
            fit: [0.0; 10],
            per_draw: 0.0,
            per_kprim: 0.0,
            fit_ok: false,
            fit_age: 0,
        }
    }

    /// The knob moves made since the last call, oldest first.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    pub fn feed(&mut self, s: &Sample) {
        if !self.enabled {
            return;
        }
        let now = s.now_s;
        if s.interval_ms > self.params.pause_ms {
            self.disturbed(now);
            return;
        }
        let cost = s.cost_ms.max(s.gpu_ms);
        let budget = s.budget_ms;
        self.hist.push_back(Frame { now, cost, interval: s.interval_ms, draws: s.draws, prims: s.prims });
        let keep_s = self.params.window_s.max(self.params.experiment_s) + 0.1;
        while self.hist.len() > 1 && self.hist[0].now < now - keep_s {
            self.hist.pop_front();
        }
        if s.quiet {
            self.fit_add(s.draws, s.prims / 1000.0, cost);
        }
        self.decay(now);
        self.measure(now, cost, s.draws, s.prims, s.quiet);
        let missed_now = self.misses >= 0 && s.near_misses > self.misses;
        self.misses = s.near_misses;
        if now < self.hold_until || self.window_size() < MIN_WINDOW {
            return;
        }
        if missed_now {
            self.drop_for_miss(now);
        }
        let target = budget * self.params.margin;
        let p90 = self.p90_ms();
        let over = p90 > target || self.missed(budget) >= self.params.miss_count;
        if over {
            self.room_since = f64::INFINITY;
            self.over_since = self.over_since.min(now);
            if now - self.over_since >= self.params.over_hold_s && now >= self.next_drop_s {
                self.drop(now, p90 - target);
            }
            return;
        }
        self.over_since = f64::INFINITY;
        let room = target - p90;
        self.room_since = self.room_since.min(now);
        if self.at_floor && now - self.room_since >= self.params.raise_hold_s {
            self.at_floor = false;
        }
        if self.exp.is_none() {
            self.raise(now, room);
        }
    }

    /// Something unrelated to the knobs changed what a frame costs (teleport, weather, menus).
    pub fn disturbed(&mut self, now_s: f64) {
        self.misses = -1;
        self.exp = None;
        self.last_raise = None;
        self.hist.clear();
        self.over_since = f64::INFINITY;
        self.room_since = f64::INFINITY;
        self.hold_until = now_s + self.params.settle_s;
    }

    pub fn p90_ms(&self) -> f64 {
        let mut costs: Vec<f64> = (self.window_start()..self.hist.len()).map(|i| self.hist[i].cost).collect();
        if costs.is_empty() {
            return 0.0;
        }
        costs.sort_by(f64::total_cmp);
        costs[(costs.len() - 1).min((costs.len() as f64 * 0.9) as usize)]
    }

    pub fn headroom_ms(&self, budget_ms: f64) -> f64 {
        budget_ms * self.params.margin - self.p90_ms()
    }

    pub fn est_cost(k: &Knob) -> f64 {
        if k.samples > 0 { k.cost_ms } else { k.prior_ms }
    }

    pub fn ms_per_draw(&self) -> f64 {
        if self.fit_ok { self.per_draw.max(0.0) } else { 0.0 }
    }

    pub fn ms_per_kprim(&self) -> f64 {
        if self.fit_ok { self.per_kprim.max(0.0) } else { 0.0 }
    }

    pub fn raise_wait_s(&self, k: &Knob, now_s: f64) -> f64 {
        (k.backoff_until_s - now_s).max(0.0)
    }

    pub fn to_dict(&self) -> serde_json::Value {
        let knobs: serde_json::Map<String, serde_json::Value> = self
            .knobs
            .iter()
            .map(|k| {
                let e = serde_json::json!({"level": k.level, "cost_ms": k.cost_ms, "samples": k.samples, "fails": k.fails, "backoff_until_s": k.backoff_until_s});
                (k.id.clone(), e)
            })
            .collect();
        serde_json::json!({ "knobs": knobs })
    }

    /// Restores what `to_dict` saved, tolerating missing, unknown or out-of-range entries.
    pub fn from_dict(&mut self, d: &serde_json::Value, now_s: f64) {
        let Some(saved) = d.get("knobs").and_then(|v| v.as_object()) else { return };
        let max_backoff = now_s + self.params.backoff_s.last().copied().unwrap_or(0.0);
        for k in &mut self.knobs {
            let Some(e) = saved.get(&k.id).filter(|e| e.is_object()) else { continue };
            k.level = (num(&e["level"], k.level as f64) as i64).clamp(0, k.top());
            k.cost_ms = num(&e["cost_ms"], k.prior_ms).clamp(0.0, MAX_COST_MS);
            k.samples = (num(&e["samples"], 0.0) as i64).max(0);
            k.fails = (num(&e["fails"], 0.0) as i64).clamp(0, 8);
            k.backoff_until_s = num(&e["backoff_until_s"], 0.0).clamp(0.0, max_backoff);
        }
    }

    fn window_start(&self) -> usize {
        let Some(last) = self.hist.back() else { return 0 };
        let since = (last.now - self.params.window_s).max(self.last_decision_s + self.params.settle_s);
        let mut i = self.hist.len() - 1;
        while i > 0 && self.hist[i - 1].now >= since {
            i -= 1;
        }
        i
    }

    fn window_size(&self) -> usize {
        match self.hist.back() {
            Some(last) if last.now >= self.last_decision_s + self.params.settle_s => self.hist.len() - self.window_start(),
            _ => 0,
        }
    }

    fn missed(&self, budget: f64) -> i64 {
        (self.window_start()..self.hist.len()).filter(|&i| self.hist[i].interval >= budget * self.params.miss_factor).count() as i64
    }

    fn drop(&mut self, now: f64, over_by: f64) {
        if let Some(r) = &self.last_raise {
            if now - r.at_s <= self.params.revert_window_s {
                let (i, from, headroom) = (r.knob, r.from, r.headroom);
                let k = &mut self.knobs[i];
                k.cost_ms = Self::est_cost(k).max(headroom + over_by);
                k.samples = k.samples.max(1);
                self.fail(i, now);
                self.change(i, from, now);
                return;
            }
        }
        let mut pick = None;
        let mut best = f64::NEG_INFINITY;
        for (i, k) in self.knobs.iter().enumerate() {
            if k.last_resort || k.level <= 0 {
                continue;
            }
            let score = Self::est_cost(k) / k.step_weight(k.level).max(0.001);
            if score > best {
                best = score;
                pick = Some(i);
            }
        }
        if pick.is_none() {
            let exp_knob = self.exp.as_ref().map(|e| e.knob);
            pick = self.knobs.iter().enumerate().position(|(i, k)| k.last_resort && k.level > 0 && now >= k.backoff_until_s && exp_knob != Some(i));
        }
        match pick {
            None => {
                self.at_floor = true;
                self.next_drop_s = now + self.params.drop_cooldown_s;
            }
            Some(i) => {
                let to = self.knobs[i].level - 1;
                self.change(i, to, now);
            }
        }
    }

    fn drop_for_miss(&mut self, now: f64) {
        for i in 0..self.knobs.len() {
            let k = &self.knobs[i];
            if k.miss_target && k.level > 0 && now >= self.next_drop_s {
                let recent_raise = matches!(&self.last_raise, Some(r) if r.knob == i && now - r.at_s <= self.params.revert_window_s);
                if recent_raise {
                    self.fail(i, now);
                } else {
                    let k = &mut self.knobs[i];
                    k.backoff_until_s = k.backoff_until_s.max(now + self.params.backoff_s[0]);
                }
                let to = self.knobs[i].level - 1;
                self.change(i, to, now);
                return;
            }
        }
    }

    fn raise(&mut self, now: f64, room: f64) {
        let held = now - self.room_since;
        for i in 0..self.knobs.len() {
            let k = &self.knobs[i];
            if k.last_resort && k.level < k.top() && now >= k.backoff_until_s {
                if held >= self.params.raise_hold_s {
                    self.raise_knob(i, now, room);
                }
                return;
            }
        }
        let mut pick = None;
        let mut best = f64::NEG_INFINITY;
        for (i, k) in self.knobs.iter().enumerate() {
            if k.level >= k.top() || now < k.backoff_until_s {
                continue;
            }
            let w = k.step_weight(k.level + 1);
            let c = Self::est_cost(k);
            if w <= 0.0 || c > room {
                continue;
            }
            let score = w / c.max(0.01);
            if score > best {
                best = score;
                pick = Some(i);
            }
        }
        let Some(i) = pick else { return };
        if held >= self.params.raise_hold_s || (held >= self.params.settle_s && room > Self::est_cost(&self.knobs[i]) * self.params.fast_climb_factor) {
            self.raise_knob(i, now, room);
        }
    }

    fn raise_knob(&mut self, i: usize, now: f64, room: f64) {
        self.last_raise = Some(LastRaise { knob: i, from: self.knobs[i].level, at_s: now, headroom: room });
        let to = self.knobs[i].level + 1;
        self.change(i, to, now);
    }

    fn change(&mut self, i: usize, to: i64, now: f64) {
        let from = self.knobs[i].level;
        let before = self.mean_since(now - self.params.experiment_s);
        self.knobs[i].set_level(to);
        let level = self.knobs[i].level;
        self.changes.push(Change { knob: i, level, at_s: now });
        self.last_decision_s = now;
        self.next_drop_s = now + self.params.drop_cooldown_s;
        self.room_since = f64::INFINITY;
        self.over_since = f64::INFINITY;
        self.exp = before.map(|before| Experiment { knob: i, from, to, at_s: now, before, sum: 0.0, n: 0.0, d_sum: 0.0, p_sum: 0.0 });
        if to < from {
            self.last_raise = None;
        }
    }

    fn fail(&mut self, i: usize, now: f64) {
        let sched = &self.params.backoff_s;
        let k = &mut self.knobs[i];
        k.fails += 1;
        k.last_fail_s = now;
        k.backoff_until_s = now + sched[((k.fails - 1) as usize).min(sched.len() - 1)];
        self.last_raise = None;
    }

    fn measure(&mut self, now: f64, cost: f64, draws: f64, prims: f64, quiet: bool) {
        let Some(e) = &mut self.exp else { return };
        let start = e.at_s + self.params.settle_s;
        if now < start {
            return;
        }
        if now > start + self.params.experiment_s * 3.0 {
            self.exp = None;
            return;
        }
        if !quiet {
            return;
        }
        e.sum += cost;
        e.d_sum += draws;
        e.p_sum += prims;
        e.n += 1.0;
        if now < start + self.params.experiment_s {
            return;
        }
        let (n, i, steps, before) = (e.n, e.knob, (e.to - e.from) as f64, e.before);
        let (mean_cost, mean_draws, mean_prims, from) = (e.sum / n, e.d_sum / n, e.p_sum / n, e.from);
        let timed = (mean_cost - before[0] as f64) / steps;
        let mut sample = timed;
        self.knobs[i].from_fit = false;
        if self.fit_ok {
            let by_draws = ((mean_draws - before[1] as f64) * self.ms_per_draw() + (mean_prims - before[2] as f64) / 1000.0 * self.ms_per_kprim()) / steps;
            if by_draws > 0.0 {
                sample = 0.5 * (timed + by_draws);
                self.knobs[i].from_fit = true;
            }
        }
        if self.knobs[i].last_resort && steps < 0.0 && timed < NOISE_MS {
            self.fail(i, now);
            self.at_floor = true;
            self.knobs[i].set_level(from);
            self.exp = None;
            self.last_decision_s = now;
            return;
        }
        sample = sample.max(0.0);
        let k = &mut self.knobs[i];
        k.samples += 1;
        let base = if k.samples > 1 { k.cost_ms } else { k.prior_ms };
        let w = (1.0 / k.samples as f64).max(0.3);
        k.cost_ms = base + (sample - base) * w;
        self.exp = None;
    }

    /// Mean (cost, draws, prims) in f32 like Godot's Vector3; `None` with fewer than 10 frames.
    fn mean_since(&self, since: f64) -> Option<[f32; 3]> {
        let mut sum = [0f32; 3];
        let mut n = 0;
        for f in self.hist.iter().rev() {
            if f.now < since {
                break;
            }
            sum[0] += f.cost as f32;
            sum[1] += f.draws as f32;
            sum[2] += f.prims as f32;
            n += 1;
        }
        (n >= 10).then(|| sum.map(|s| s / n as f32))
    }

    fn decay(&mut self, now: f64) {
        if now < self.decay_at {
            return;
        }
        let dt = if self.decay_at > 0.0 { 1.0 } else { 0.0 };
        self.decay_at = now + 1.0;
        let (decay_s, shrink_s) = (self.params.estimate_decay_s, self.params.backoff_shrink_s);
        for k in &mut self.knobs {
            if k.samples > 0 && dt > 0.0 {
                k.cost_ms += (k.prior_ms - k.cost_ms) * (dt / decay_s).clamp(0.0, 1.0);
            }
            if k.fails > 0 && now - k.last_fail_s > shrink_s {
                k.fails -= 1;
                k.last_fail_s = now;
            }
        }
    }

    /// Least-squares fit of frame cost against draw calls and thousands of primitives, slowly forgetting old frames.
    fn fit_add(&mut self, x: f64, y: f64, c: f64) {
        const FORGET: f64 = 0.9995;
        let add = [1.0, x, y, c, x * x, y * y, x * y, x * c, y * c, c * c];
        for (f, a) in self.fit.iter_mut().zip(add) {
            *f = *f * FORGET + a;
        }
        self.fit_age += 1;
        if self.fit_age % 30 != 0 {
            return;
        }
        let f = &self.fit;
        let n = f[0];
        if n < 300.0 {
            self.fit_ok = false;
            return;
        }
        let (mx, my, mc) = (f[1] / n, f[2] / n, f[3] / n);
        let sxx = f[4] / n - mx * mx;
        let syy = f[5] / n - my * my;
        let sxy = f[6] / n - mx * my;
        let sxc = f[7] / n - mx * mc;
        let syc = f[8] / n - my * mc;
        let det = sxx * syy - sxy * sxy;
        if sxx <= 0.0 || syy <= 0.0 || det <= 1e-6 * sxx * syy {
            self.fit_ok = false;
            return;
        }
        self.per_draw = (sxc * syy - syc * sxy) / det;
        self.per_kprim = (syc * sxx - sxc * sxy) / det;
        self.fit_ok = true;
    }
}

fn num(v: &serde_json::Value, fallback: f64) -> f64 {
    v.as_f64().filter(|x| x.is_finite()).unwrap_or(fallback)
}
