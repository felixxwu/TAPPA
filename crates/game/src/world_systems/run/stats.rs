//! Lifetime totals and records kept in the profile and shown on the Stats page; the game feeds them from where each event happens.

use super::game::STATS_KEY;
use crate::world_systems::stunts::{Ended, Payout};
use crate::Game;
use serde_json::{json, Map, Value};

/// Driven metres kept in memory before they are written to the profile.
const FLUSH_M: f64 = 250.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub runs: i64,
    pub wins: i64,
    pub stages: i64,
    pub best_stage: i64,
    pub earned: i64,
    /// Everything newer than the fields above, by name: counts and totals add up, records (`best`) keep the biggest.
    pub rec: Map<String, Value>,
}

impl Stats {
    pub fn from_json(v: Option<&Value>) -> Stats {
        let n = |k: &str| v.and_then(|v| v.get(k)).and_then(Value::as_i64).unwrap_or(0);
        let rec = v.and_then(|v| v.get("rec")).and_then(Value::as_object).cloned().unwrap_or_default();
        Stats { runs: n("runs"), wins: n("wins"), stages: n("stages"), best_stage: n("best_stage"), earned: n("earned"), rec }
    }

    pub fn to_json(&self) -> Value {
        json!({"runs": self.runs, "wins": self.wins, "stages": self.stages, "best_stage": self.best_stage, "earned": self.earned, "rec": self.rec})
    }

    pub fn get(&self, k: &str) -> f64 {
        self.rec.get(k).and_then(Value::as_f64).unwrap_or(0.0)
    }

    pub fn add(&mut self, k: &str, x: f64) {
        self.rec.insert(k.into(), json!(self.get(k) + x));
    }

    pub fn best(&mut self, k: &str, x: f64) {
        if x > self.get(k) {
            self.rec.insert(k.into(), json!(x));
        }
    }

    pub fn drove(&mut self, metres: f64, top_mps: f64) {
        self.add("distance_m", metres);
        self.best("top_speed_mps", top_mps);
    }

    /// Counts what the stunts paid this tick and the drifts and jumps that ended.
    pub fn stunts(&mut self, paid: &[Payout], ended: &[Ended]) {
        for p in paid {
            self.add("stunt_money", p.money as f64);
            match p.label {
                "Near miss" => self.add("near_misses", 1.0),
                "Reverse entry" => self.add("reverse_entries", 1.0),
                "Speed" => self.add("speed_runs", 1.0),
                "Bowling" => self.add("bowling", 1.0),
                _ => {}
            }
        }
        for e in ended {
            let k = if e.label == "Drift" { "drift" } else { "jump" };
            self.add(&format!("{k}s"), 1.0);
            self.add(&format!("{k}_total_m"), e.metres);
            self.best(&format!("{k}_best_s"), e.seconds);
            self.best(&format!("{k}_best_m"), e.metres);
            self.best(&format!("{k}_best_pay"), e.money as f64);
        }
    }
}

impl Game {
    pub fn run_stats(&self) -> Stats {
        Stats::from_json(self.profile.get_setting(STATS_KEY))
    }

    pub(crate) fn save_stats(&mut self, s: &Stats) {
        self.profile.set_setting(STATS_KEY, s.to_json(), 0.0);
    }

    /// Changes the saved stats with `f` and saves them.
    pub(crate) fn stat(&mut self, f: impl FnOnce(&mut Stats)) {
        let mut s = self.run_stats();
        f(&mut s);
        self.save_stats(&s);
    }

    /// The stats with the distance and top speed not yet written included, for the page.
    pub fn run_stats_live(&self) -> Stats {
        let mut s = self.run_stats();
        s.drove(self.systems.pending_m, self.systems.pending_top);
        s
    }

    /// Counts a tick's driving; writes it out once enough has built up.
    pub(crate) fn note_driving(&mut self, speed: f64, dt: f64) {
        self.systems.pending_m += speed * dt;
        self.systems.pending_top = self.systems.pending_top.max(speed);
        if self.systems.pending_m >= FLUSH_M {
            self.flush_driving();
        }
    }

    pub(crate) fn flush_driving(&mut self) {
        let (m, top) = (std::mem::take(&mut self.systems.pending_m), std::mem::take(&mut self.systems.pending_top));
        if m > 0.0 {
            self.stat(|s| s.drove(m, top));
        }
    }
}
