//! Writes a free-running car trace in the golden's format for `tools/drift_report.py`: every 10 s it restores a golden row and drives 10 s on the recorded inputs.
//! A report, not a gate: `cargo run --release -p parity --bin drift [out.jsonl.gz]`, then `python3 tools/drift_report.py goldens/car_step.jsonl.gz build/parity/drift.jsonl.gz --svg build/parity/drift.svg`.

use parity::carrun::{root, CarRun};
use serde_json::json;
use std::io::Write;

const SEGMENT_TICKS: usize = 600;

fn main() {
    let Some(mut run) = CarRun::load() else {
        eprintln!("drift: golden or reference files missing");
        std::process::exit(1);
    };
    let out = std::env::args().nth(1).map(std::path::PathBuf::from).unwrap_or_else(|| root().join("build/parity/drift.jsonl.gz"));
    let mut text = String::from("{\"format\":1,\"free\":true,\"drift\":true}\n");
    let n = run.rows.len();
    let mut start = 0;
    while start + 1 < n {
        run.restore(start);
        for i in start..(start + SEGMENT_TICKS).min(n - 1) {
            let input = run.input(i);
            let snap = run.car.snapshot(&run.gw);
            text.push_str(&json!({"tick": run.rows[i]["tick"], "input": run.rows[i]["input"], "snap": snap}).to_string());
            text.push('\n');
            run.tick(&input);
        }
        start += SEGMENT_TICKS;
    }
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    let mut gz = std::process::Command::new("gzip").arg("-c").stdin(std::process::Stdio::piped()).stdout(std::fs::File::create(&out).unwrap()).spawn().unwrap();
    gz.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    assert!(gz.wait().unwrap().success());
    eprintln!("wrote {}", out.display());
}
