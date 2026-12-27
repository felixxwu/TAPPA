//! Balance report for rally runs on sample Hafren stages: the lead each stage leaves over a rival that catches up between them (`features/code-notes/bake.md`).
use bake::ground::{chains, parse_patches, parse_yards, Ground, Terrain};
use config::{Catalogue, Config, Value as C};
use game::fitting;
use std::collections::HashMap;
use game::world_systems::roads::graph;
use game::world_systems::run::game::{sim_fielded, stock_car};
use game::world_systems::run::{perf, rng::Rng, stage::{self, Graph}, target, Params};

const STAGES_PER_LENGTH: usize = 6;
const DRAFTS: usize = 400;
const REPAIR_ONE_IN: usize = 3;
const EFFORTS: usize = 60;
const EFFORT_STEP: f64 = 0.05;

type Levels = Vec<(String, i64)>;

struct Drive {
    pi: f64,
    stage_s: f64,
}

fn next_levels(cat: &Catalogue, p: &Params, levels: Levels, rng: &mut Rng, seconds: &mut dyn FnMut(&Levels) -> f64) -> Levels {
    if rng.below(REPAIR_ONE_IN) == 0 {
        return levels;
    }
    let mut open: Vec<usize> = (0..levels.len()).filter(|&j| levels[j].1 < fitting::max_level(cat, &levels[j].0, p.level_max)).collect();
    rng.shuffle(&mut open);
    open.truncate(p.cards);
    let taken = open.into_iter().map(|j| {
        let mut next = levels.clone();
        next[j].1 += 1;
        (seconds(&next), next)
    });
    taken.min_by(|a, b| a.0.total_cmp(&b.0)).map_or(levels, |t| t.1)
}

fn at_pi(table: &[Drive], pi: f64) -> f64 {
    let i = table.partition_point(|d| d.pi < pi).clamp(1, table.len() - 1);
    let (a, b) = (&table[i - 1], &table[i]);
    let t = ((pi - a.pi) / (b.pi - a.pi)).clamp(0.0, 1.0);
    a.stage_s + (b.stage_s - a.stage_s) * t
}

fn main() {
    let d: serde_json::Value = serde_json::from_slice(&std::fs::read("tools/levels/hafren_5km.json").unwrap()).unwrap();
    let size = d["size"].as_f64().unwrap();
    let hm = assets::level_json::decode_height(&d).unwrap();
    let g = Ground::build(Terrain::new(size, hm), &chains(&d), parse_patches(&d), parse_yards(&d));
    let r = &g.roads;
    let adj = graph(r);
    let pos: Vec<[f32; 2]> = r.sx.iter().zip(&r.sz).map(|(x, z)| [*x, *z]).collect();
    let gr = Graph { pos: &pos, adj: &adj, height: &[] };
    let height: Vec<f32> = pos.iter().map(|p| g.ground(p[0] as f64, p[1] as f64) as f32).collect();
    let (cat, cfg) = (Catalogue::authored(), Config::defaults());
    let p = Params::from_config(&cfg);
    let line = target::Line { margin_m: cfg.f64("run_line_margin_m") as f32, iters: cfg.f64("run_line_iters") as usize, shortness: cfg.f64("run_line_shortness") as f32 };
    let mut rng = Rng::new(7);
    let lines: Vec<Vec<(Vec<[f32; 2]>, Vec<f32>)>> = (0..p.stages)
        .map(|k| {
            let mut out = Vec::new();
            while out.len() < STAGES_PER_LENGTH {
                if let Some(st) = stage::build(&gr, rng.below(pos.len()), None, p.stage_m(k) as f32, p.clear_m, p.tail_m, &Default::default(), &mut rng) {
                    let widths: Vec<f32> = st.ids.iter().map(|&i| r.sw.get(i).copied().unwrap_or(0.0)).collect();
                    out.push((target::racing_line(&st.line, &widths, line), st.ids.iter().map(|&i| height[i]).collect()));
                }
            }
            out
        })
        .collect();
    let time = |k: usize, car: &target::Car| -> f64 { lines[k].iter().map(|(l, h)| *target::times(l, h, &[], car).last().unwrap()).sum() };
    let bench = std::iter::repeat_with(|| stage::build(&gr, rng.below(pos.len()), None, perf::STAGE_M, p.clear_m, p.tail_m, &Default::default(), &mut rng)).flatten().next().map(|st| {
        let widths: Vec<f32> = st.ids.iter().map(|&i| r.sw.get(i).copied().unwrap_or(0.0)).collect();
        (target::racing_line(&st.line, &widths, line), st.ids.iter().map(|&i| height[i]).collect::<Vec<f32>>())
    }).unwrap();
    let bench_s = |car: &target::Car| *target::times(&bench.0, &bench.1, &[], car).last().unwrap();
    let scale = perf::Scale::from_config(&cfg);
    let ids: Vec<String> = cat.cars.iter().map(|s| s.get("id").and_then(C::as_str).unwrap().to_string()).collect();
    let drafts_of = |id: &str| -> Vec<Vec<Drive>> {
        let car = |levels: &Levels| {
            let mut all = levels.clone();
            all.retain(|(id, level)| id != fitting::AWD_KIT || *level > 1);
            sim_fielded(&cfg, &fitting::field(&cat, &cfg, &cfg, &fitting::record(id, &all)).unwrap().cfg)
        };
        let awd = fitting::kit_mode(fitting::AWD_KIT) == Some(fitting::stock_mode(&cat, id));
        let stock: Levels = fitting::systems(&cat).into_iter().chain((!awd).then(|| fitting::AWD_KIT.to_string())).map(|s| (s, 1)).collect();
        let (mut benched, mut staged) = (HashMap::<Levels, f64>::new(), HashMap::<(Levels, usize), f64>::new());
        let mut seconds = |levels: &Levels| *benched.entry(levels.clone()).or_insert_with(|| bench_s(&car(levels)));
        let mut rng = Rng::new(11);
        let mut drafts = Vec::new();
        for _ in 0..DRAFTS {
            let mut levels = stock.clone();
            let mut drives = Vec::new();
            for k in 0..p.stages {
                if k > 0 {
                    levels = next_levels(&cat, &p, levels, &mut rng, &mut seconds);
                }
                let stage_s = *staged.entry((levels.clone(), k)).or_insert_with(|| time(k, &car(&levels)));
                drives.push(Drive { pi: perf::raw_for_time(seconds(&levels), scale), stage_s });
            }
            drafts.push(drives);
        }
        drafts
    };
    let ghost_grip = cfg.f64("run_ghost_grip");
    let ghosts_of = |id: &str| -> Vec<Vec<Drive>> {
        let stock = stock_car(&cat, &cfg, &cfg, id, "").unwrap();
        let cars: Vec<target::Car> = (1..=EFFORTS).map(|i| perf::eased(&stock, i as f64 * EFFORT_STEP)).collect();
        (0..p.stages).map(|k| cars.iter().map(|c| Drive { pi: perf::raw_for_time(bench_s(c), scale), stage_s: time(k, &target::Car { grip: c.grip * ghost_grip, ..c.clone() }) }).collect()).collect()
    };
    let (drafts, ghosts): (HashMap<&str, Vec<Vec<Drive>>>, HashMap<&str, Vec<Vec<Drive>>>) = std::thread::scope(|s| {
        let jobs: Vec<_> = ids.iter().map(|id| s.spawn(|| ((id.as_str(), drafts_of(id)), (id.as_str(), ghosts_of(id))))).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).unzip()
    });
    let typical = |id: &str, k: usize| drafts[id].iter().map(|d| d[k].stage_s).sum::<f64>() / DRAFTS as f64;
    let num = |s: &C, k: &str| s.get(k).and_then(C::as_i64).unwrap_or(0);
    let starter = cfg.get("level_car_id").and_then(C::as_str).unwrap().to_string();
    let stock_s = |id: &str| (0..p.stages).map(|k| time(k, &stock_car(&cat, &cfg, &cfg, id, "").unwrap())).sum::<f64>();
    let mut cars: Vec<(f64, String, i64)> = cat.cars.iter().map(|s| (s.get("id").and_then(C::as_str).unwrap().to_string(), num(s, "level"))).map(|(id, level)| (stock_s(&id), id, level)).collect();
    cars.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let opponents: Vec<&(f64, String, i64)> = cars.iter().filter(|c| c.1 != starter).collect();
    println!("seconds one pick of each upgrade saves over a run, from stock");
    for (_, id, _) in &cars {
        let time = |levels: &[(String, i64)]| (0..p.stages).map(|k| time(k, &sim_fielded(&cfg, &fitting::field(&cat, &cfg, &cfg, &fitting::record(id, levels)).unwrap().cfg))).sum::<f64>();
        let stock = time(&[]);
        let row: String = fitting::systems(&cat).iter().map(|s| format!(" {s} {:.1}", stock - time(&[(s.clone(), 2)]))).collect();
        println!("  {id:<12}{row}");
    }
    println!("seconds each upgrade would save at each pick along the best-pick path (upgrades build on earlier picks)");
    for id in ["acty", "mx5", "beast"] {
        let time = |levels: &[(String, i64)]| (0..p.stages).map(|k| time(k, &sim_fielded(&cfg, &fitting::field(&cat, &cfg, &cfg, &fitting::record(id, levels)).unwrap().cfg))).sum::<f64>();
        let mut levels: Vec<(String, i64)> = fitting::systems(&cat).into_iter().map(|s| (s, 1)).collect();
        println!("  {id}");
        for pick in 1..p.stages {
            let now = time(&levels);
            let gains: Vec<(String, f64)> = (0..levels.len())
                .filter(|&j| levels[j].1 < fitting::max_level(&cat, &levels[j].0, p.level_max))
                .map(|j| {
                    let mut next = levels.clone();
                    next[j].1 += 1;
                    (levels[j].0.clone(), now - time(&next))
                })
                .collect();
            println!("    pick {pick}:{}", gains.iter().map(|(s, g)| format!(" {s} {g:.0}")).collect::<String>());
            let best = gains.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|g| g.0.clone()).unwrap();
            levels.iter_mut().filter(|l| l.0 == best).for_each(|l| l.1 += 1);
        }
    }
    println!("stock pace over a run, best picks (opponents should get quicker down the PI order)");
    for (_, id, level) in &cars {
        println!("  level {level:>2}  {id:<12} {:7.1} s", (0..p.stages).map(|k| typical(id, k)).sum::<f64>());
    }
    let lead = |opponent: &str, car: &str| -> Vec<f64> {
        let start = perf::raw_for_time(bench_s(&perf::eased(&stock_car(&cat, &cfg, &cfg, opponent, "").unwrap(), p.effort_start)), scale);
        let mut ghost_s = vec![0.0; p.stages];
        for draft in &drafts[car] {
            let mut rival = start;
            for (k, mine) in draft.iter().enumerate() {
                if k > 0 {
                    rival = p.catch_up(rival, mine.pi);
                }
                ghost_s[k] += at_pi(&ghosts[opponent][k], rival) / DRAFTS as f64;
            }
        }
        ghost_s.iter().enumerate().map(|(k, s)| (s / typical(car, k) - 1.0) * 100.0).collect()
    };
    println!("\nlead per stage over the ghost in % (+ ahead), best picks, no bought parts, start {} catch-up {} ghost grip {ghost_grip}", p.effort_start, p.catch_up);
    let run_s = |id: &str| (0..p.stages).map(|k| typical(id, k)).sum::<f64>();
    for (i, (_, id, level)) in opponents.iter().enumerate() {
        let car = std::iter::once(&starter).chain(opponents[..i].iter().map(|c| &c.1)).min_by(|a, b| run_s(a).total_cmp(&run_s(b))).unwrap();
        let row: String = lead(id, car).iter().map(|m| format!(" {m:+6.1}")).collect();
        println!("  level {level:>2} vs {id:<12} best owned {car:<12}{row}");
    }
}
