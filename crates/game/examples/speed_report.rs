//! Reads a speed log and shows how a player's speeds compare with simulated drivers at likely speed-trap spots (`features/debug-tools.md`, "Speed log").
use game::world_systems::run::speed_traps::{Placing, StageLog};

const MPS_PER_MPH: f64 = 0.44704;
const PLACING: Placing = Placing { most: 10, apart_m: 60.0, least_gap: 0.05 };
const TRIED: [f64; 6] = [0.7, 0.75, 0.8, 0.85, 0.9, 0.95];

fn quantile(sorted: &[f64], q: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "build/speed_log.jsonl".into());
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    for line in text.lines() {
        let log: StageLog = serde_json::from_str(line).unwrap_or_else(|e| panic!("{path}: {e}"));
        let length = log.along_m.last().copied().unwrap_or(0.0);
        let spots = log.trap_spots(PLACING);
        let extras = [(log.nitrous, "nitrous fitted"), (log.penalty_s > 0.0, "time penalty"), (log.hp < 0.9, "damaged")];
        let notes: String = extras.iter().filter(|(on, _)| *on).map(|(_, name)| format!(", {name}")).collect();
        println!("\n{} PI {}, stage {}, {}, {:.0} m in {:.1} s{notes}", log.car, log.pi, log.stage, log.weather, length, log.clock_s);
        println!("{:>7} {:>8} {:>8} {:>9} {:>6}", "at m", "you mph", "perfect", "of it", "skill");
        let mut skills = Vec::new();
        for &i in &spots {
            let perfect = log.speed_at(i, 1.0);
            match (log.driven_mps[i], log.skill_shown(i)) {
                (Some(mps), Some(skill)) => {
                    println!("{:>7.0} {:>8.0} {:>8.0} {:>8.0}% {:>6.2}", log.along_m[i], mps as f64 / MPS_PER_MPH, perfect / MPS_PER_MPH, mps as f64 / perfect * 100.0, skill);
                    skills.push(skill);
                }
                _ => println!("{:>7.0} {:>8} {:>8.0}", log.along_m[i], "-", perfect / MPS_PER_MPH),
            }
        }
        if skills.is_empty() {
            continue;
        }
        let points: Vec<String> = TRIED.iter().map(|t| format!("{t}: {}", skills.iter().filter(|s| *s >= t).count())).collect();
        println!("points out of {} if every target were set at skill  {}", spots.len(), points.join("  "));
        skills.sort_by(f64::total_cmp);
        println!("skill: lowest {:.2}, middle {:.2}, highest {:.2}", skills[0], quantile(&skills, 0.5), skills[skills.len() - 1]);
    }
}
