//! Per-frame timings of a replay, written as the same JSON the Godot benchmark reports (`BenchmarkReport.build`).

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Perf {
    pub frame_ms: Vec<f64>,
    pub busy_ms: Vec<f64>,
    pub draw_phase_ms: Vec<f64>,
    pub t_s: Vec<f64>,
    pub physics_ms: Vec<f64>,
    pub scripts: BTreeMap<String, Vec<f64>>,
    pub peak: Option<Value>,
}

const SPIKE_MS: f64 = 28.0;

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

/// Nearest rank, as `BenchmarkStats.percentile`.
fn percentile(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s.get((q * (s.len().max(1) - 1) as f64).round() as usize).copied().unwrap_or(0.0)
}

fn peak(v: &[f64]) -> f64 {
    v.iter().copied().fold(0.0, f64::max)
}

impl Perf {
    /// Adds `ms` to the named per-frame timer, like `PerfLog.track`; call once per name per frame.
    pub fn track(&mut self, name: &str, ms: f64) {
        self.scripts.entry(name.into()).or_default().push(ms);
    }

    pub fn stats(&self) -> Value {
        let total: f64 = self.frame_ms.iter().sum();
        let p99 = percentile(&self.frame_ms, 0.99);
        let mut s = Map::new();
        s.insert("frames".into(), json!(self.frame_ms.len()));
        s.insert("duration_s".into(), json!(total / 1000.0));
        s.insert("fps_avg".into(), json!(if total > 0.0 { self.frame_ms.len() as f64 * 1000.0 / total } else { 0.0 }));
        s.insert("fps_1pct_low".into(), json!(if p99 > 0.0 { 1000.0 / p99 } else { 0.0 }));
        s.insert("frame_avg_ms".into(), json!(mean(&self.frame_ms)));
        s.insert("frame_p95_ms".into(), json!(percentile(&self.frame_ms, 0.95)));
        s.insert("frame_p99_ms".into(), json!(p99));
        s.insert("frame_max_ms".into(), json!(peak(&self.frame_ms)));
        s.insert("spikes".into(), json!(self.frame_ms.iter().filter(|f| **f >= SPIKE_MS).count()));
        s.insert("spike_ms".into(), json!(SPIKE_MS));
        s.insert("disabled".into(), json!([]));
        for (name, v) in [("busy", &self.busy_ms), ("draw_phase", &self.draw_phase_ms)] {
            s.insert(format!("{name}_avg_ms"), json!(mean(v)));
            s.insert(format!("{name}_p95_ms"), json!(percentile(v, 0.95)));
            s.insert(format!("{name}_p99_ms"), json!(percentile(v, 0.99)));
            s.insert(format!("{name}_max_ms"), json!(peak(v)));
        }
        Value::Object(s)
    }

    fn scripts_ms(&self) -> Vec<f64> {
        (0..self.frame_ms.len()).map(|i| self.scripts.values().map(|v| v.get(i).copied().unwrap_or(0.0)).sum()).collect()
    }

    pub fn report(&self, label: &str, timestamp: &str, device: Value) -> Value {
        json!({
            "schema": "rally-bench/1",
            "timestamp": timestamp,
            "label": label,
            "device": device,
            "disabled_toggles": [],
            "stats": self.stats(),
            "scripts": self.scripts.iter().map(|(k, v)| (k.clone(), json!(mean(v)))).collect::<Map<_, _>>(),
            "load_ms": {},
            "draw_breakdown": self.peak.clone().unwrap_or(json!({})),
            "frames": {
                "frame_ms": self.frame_ms,
                "busy_ms": self.busy_ms,
                "draw_phase_ms": self.draw_phase_ms,
                "t_s": self.t_s,
                "physics_ms": self.physics_ms,
                "scripts_ms": self.scripts_ms(),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_has_the_godot_report_keys() {
        let mut p = Perf { frame_ms: vec![10.0, 20.0, 30.0], busy_ms: vec![1.0, 2.0, 3.0], draw_phase_ms: vec![0.5; 3], t_s: vec![0.0, 0.1, 0.2], ..Default::default() };
        for _ in 0..3 {
            p.track("game.tick", 1.0);
        }
        let r = p.report("rust-viewer-x", "2026-01-01T00:00:00", json!({"os": "macOS", "model": "m", "web": false}));
        for k in ["busy_avg_ms", "busy_p95_ms", "busy_p99_ms", "busy_max_ms", "draw_phase_p95_ms", "draw_phase_p99_ms"] {
            assert!(r["stats"][k].is_number(), "{k}");
        }
        assert_eq!(r["frames"]["frame_ms"].as_array().unwrap().len(), 3);
        assert_eq!(r["stats"]["frame_p95_ms"], 30.0);
        assert_eq!(r["scripts"]["game.tick"], 1.0);
        assert_eq!(r["frames"]["scripts_ms"].as_array().unwrap().len(), 3);
        for k in ["schema", "timestamp", "label", "device", "disabled_toggles", "stats", "scripts", "load_ms", "draw_breakdown", "frames"] {
            assert!(r.get(k).is_some(), "{k}");
        }
    }
}
