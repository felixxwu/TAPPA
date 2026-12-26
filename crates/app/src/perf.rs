//! Per-frame timings of a replay, written as the JSON report the benchmark tools read (`tools/bench_collector.py`).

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
    pub gpu_ms: Vec<(f64, f64)>,
    pub long: bool,
}

const SPIKE_MS: f64 = 28.0;

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

fn percentile(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s.get((q * (s.len().max(1) - 1) as f64).round() as usize).copied().unwrap_or(0.0)
}

fn peak(v: &[f64]) -> f64 {
    v.iter().copied().fold(0.0, f64::max)
}

impl Perf {
    pub fn track(&mut self, name: &str, ms: f64) {
        self.scripts.entry(name.into()).or_default().push(ms);
    }

    fn minutes(&self) -> Vec<Value> {
        let minute = |t_s: f64| (t_s / 60.0) as usize;
        let count = self.t_s.last().map_or(0, |t| minute(*t) + 1);
        (0..count)
            .map(|m| {
                let pick = |v: &[f64]| -> Vec<f64> { self.t_s.iter().zip(v).filter(|(t, _)| minute(**t) == m).map(|(_, x)| *x).collect() };
                let gpu = self.gpu_ms.iter().copied().filter(|(t, _)| minute(*t) == m).collect();
                let part = Perf { frame_ms: pick(&self.frame_ms), busy_ms: pick(&self.busy_ms), gpu_ms: gpu, ..Default::default() };
                let s = part.stats();
                let keys = ["frames", "fps_avg", "fps_1pct_low", "busy_avg_ms", "busy_p95_ms", "gpu_avg_ms", "gpu_p95_ms"];
                let mut row: Map<_, _> = keys.iter().map(|k| (k.to_string(), s[*k].clone())).collect();
                row.insert("minute".into(), json!(m + 1));
                Value::Object(row)
            })
            .collect()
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
        let gpu: Vec<f64> = self.gpu_ms.iter().map(|(_, ms)| *ms).collect();
        let timed = !gpu.is_empty();
        s.insert("gpu_avg_ms".into(), json!(timed.then(|| mean(&gpu))));
        s.insert("gpu_p95_ms".into(), json!(timed.then(|| percentile(&gpu, 0.95))));
        Value::Object(s)
    }

    fn scripts_ms(&self) -> Vec<f64> {
        (0..self.frame_ms.len()).map(|i| self.scripts.values().map(|v| v.get(i).copied().unwrap_or(0.0)).sum()).collect()
    }

    pub fn report(&self, label: &str, timestamp: &str, device: Value) -> Value {
        let frames = |v: &[f64]| if self.long { json!([]) } else { json!(v) };
        json!({
            "schema": "rally-bench/1",
            "timestamp": timestamp,
            "label": label,
            "device": device,
            "disabled_toggles": [],
            "stats": self.stats(),
            "minutes": if self.long { self.minutes() } else { Vec::new() },
            "scripts": self.scripts.iter().map(|(k, v)| (k.clone(), json!(mean(v)))).collect::<Map<_, _>>(),
            "draw_breakdown": self.peak.clone().unwrap_or(json!({})),
            "frames": {
                "frame_ms": frames(&self.frame_ms),
                "busy_ms": frames(&self.busy_ms),
                "draw_phase_ms": frames(&self.draw_phase_ms),
                "t_s": frames(&self.t_s),
                "physics_ms": frames(&self.physics_ms),
                "scripts_ms": frames(&self.scripts_ms()),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_run_reports_each_minute_and_leaves_the_frames_out() {
        let mut p = Perf { long: true, ..Default::default() };
        for (t_s, ms) in [(1.0, 10.0), (59.9, 10.0), (60.0, 40.0), (119.0, 40.0)] {
            p.t_s.push(t_s);
            p.frame_ms.push(ms);
            p.busy_ms.push(ms / 2.0);
            p.draw_phase_ms.push(1.0);
        }
        p.gpu_ms = vec![(2.0, 6.0), (61.0, 30.0)];
        let r = p.report("long", "2026-01-01T00:00:00", json!({}));
        let rows = r["minutes"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0]["fps_avg"].as_f64(), rows[1]["fps_avg"].as_f64()), (Some(100.0), Some(25.0)));
        assert_eq!((rows[0]["busy_p95_ms"].as_f64(), rows[1]["busy_p95_ms"].as_f64()), (Some(5.0), Some(20.0)));
        assert_eq!((rows[0]["gpu_p95_ms"].as_f64(), rows[1]["gpu_p95_ms"].as_f64()), (Some(6.0), Some(30.0)));
        assert_eq!(r["stats"]["frames"], 4);
        assert!(r["frames"]["frame_ms"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_browser_without_gpu_timing_reports_none_not_zero() {
        let p = Perf { long: true, t_s: vec![0.0], frame_ms: vec![10.0], busy_ms: vec![1.0], ..Default::default() };
        let r = p.report("long", "2026-01-01T00:00:00", json!({}));
        assert!(r["minutes"][0]["gpu_p95_ms"].is_null() && r["stats"]["gpu_p95_ms"].is_null());
    }

    #[test]
    fn report_has_the_keys_the_benchmark_tools_read() {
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
        for k in ["schema", "timestamp", "label", "device", "disabled_toggles", "stats", "scripts", "draw_breakdown", "frames"] {
            assert!(r.get(k).is_some(), "{k}");
        }
    }
}
