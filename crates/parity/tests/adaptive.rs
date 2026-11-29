//! The adaptive controller against Godot's `adaptive_controller.gd` on a scripted closed-loop frame series (`tools/parity/adaptive.gd` -> build/parity/adaptive.jsonl).

use config::Config;
use game::adaptive::{Controller, Knob, Params, Sample};
use serde_json::Value;

const PER_LEVEL_MS: [f64; 4] = [1.5, 2.5, 0.8, 3.0];

fn d(v: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

fn knobs() -> Vec<Knob> {
    let spec: [(&str, i64, &[f64], f64, bool, bool); 4] = [
        ("a", 5, &[1.0, 1.0, 2.0, 3.0, 4.0], 0.5, false, false),
        ("b", 4, &[1.0; 4], 0.3, true, false),
        ("c", 3, &[0.5; 3], 0.2, false, false),
        ("res", 4, &[1.0; 4], 1.0, false, true),
    ];
    spec.iter()
        .map(|&(id, levels, w, prior, miss, last)| {
            let mut k = Knob::new(id, id, levels);
            k.weights = w.to_vec();
            k.prior_ms = prior;
            k.cost_ms = prior;
            k.miss_target = miss;
            k.last_resort = last;
            k
        })
        .collect()
}

#[test]
fn controller_matches_godot_on_a_closed_loop_series() {
    let Some(path) = parity::reference("adaptive.jsonl") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let mut c = Controller::new(knobs(), Params::from_config(&Config::defaults()));
    let mut i = 0usize;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        if let Some(t) = row.get("disturb") {
            c.disturbed(d(t));
            continue;
        }
        let now = i as f64 / 60.0;
        let sum_levels: i64 = c.knobs.iter().map(|k| k.level).sum();
        let mut cost = d(&row["base"]);
        for (j, k) in c.knobs.iter().enumerate() {
            cost += PER_LEVEL_MS[j] * k.level as f64;
        }
        c.feed(&Sample {
            now_s: now,
            cost_ms: cost,
            budget_ms: 1000.0 / 60.0,
            interval_ms: d(&row["interval"]),
            gpu_ms: 0.0,
            draws: 100.0 + 40.0 * sum_levels as f64,
            prims: 20000.0 + 8000.0 * sum_levels as f64,
            quiet: row["quiet"].as_bool().unwrap(),
            near_misses: row["misses"].as_i64().unwrap(),
        });
        let levels: Vec<i64> = c.knobs.iter().map(|k| k.level).collect();
        let want: Vec<i64> = row["levels"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        assert_eq!(levels, want, "frame {i}");
        assert_eq!(c.at_floor, row["at_floor"].as_bool().unwrap(), "frame {i} at_floor");
        assert!((c.p90_ms() - d(&row["p90"])).abs() < 1e-9, "frame {i} p90");
        assert!((c.knobs[0].cost_ms - d(&row["cost_ms"])).abs() < 1e-6, "frame {i} learned cost");
        i += 1;
    }
    assert!(i > 7000);
}
