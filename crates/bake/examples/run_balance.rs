//! Balance report for rally runs on sample Hafren stages: fits the `run_effort` and `ghost_effort` tables (`features/code-notes/bake.md`).
use bake::ground::{chains, parse_patches, parse_yards, Ground, Terrain};
use config::{Catalogue, Config, Value as C};
use game::fitting;
use game::world_systems::roads::graph;
use game::world_systems::run::game::{ghost_effort, sim_fielded, stock_car};
use game::world_systems::run::{rng::Rng, stage::{self, Graph}, target, Params};

const STAGES_PER_LENGTH: usize = 6;
const DRAFTS: usize = 400;
const REPAIR_ONE_IN: usize = 3;
const FIRST_LEAD: f64 = 0.35;
const LAST_STAGE_LEAD_SHARE: f64 = 0.15;

fn picked_levels(cat: &Catalogue, p: &Params, picks: usize, awd: bool, rng: &mut Rng, seconds: &dyn Fn(&[(String, i64)]) -> f64) -> Vec<(String, i64)> {
    let mut levels: Vec<(String, i64)> = fitting::systems(cat).into_iter().chain((!awd).then(|| fitting::AWD_KIT.to_string())).map(|s| (s, 1)).collect();
    for _ in 0..picks {
        if rng.below(REPAIR_ONE_IN) == 0 {
            continue;
        }
        let mut open: Vec<usize> = (0..levels.len()).filter(|&j| levels[j].1 < fitting::max_level(cat, &levels[j].0, p.level_max)).collect();
        rng.shuffle(&mut open);
        open.truncate(p.cards);
        let taken = open.into_iter().map(|j| {
            let mut next = levels.clone();
            next[j].1 += 1;
            (seconds(&next), next)
        });
        if let Some((_, next)) = taken.min_by(|a, b| a.0.total_cmp(&b.0)) {
            levels = next;
        }
    }
    levels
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
    let mut p = Params::from_config(&cfg);
    p.effort_mult = 1.0;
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
    let ghost = |id: &str, k: usize, effort: f64| {
        let mut car = stock_car(&cat, &cfg, &cfg, id, "").unwrap();
        car.ease(effort);
        time(k, &car)
    };
    let cache = std::cell::RefCell::new(std::collections::HashMap::<(String, usize), f64>::new());
    let typical = |id: &str, k: usize| -> f64 {
        if let Some(t) = cache.borrow().get(&(id.to_string(), k)) {
            return *t;
        }
        let seen = std::cell::RefCell::new(std::collections::HashMap::<Vec<(String, i64)>, f64>::new());
        let seconds = |levels: &[(String, i64)]| -> f64 {
            *seen.borrow_mut().entry(levels.to_vec()).or_insert_with(|| {
                let mut all = levels.to_vec();
                all.retain(|(id, level)| id != fitting::AWD_KIT || *level > 1);
                time(k, &sim_fielded(&cfg, &fitting::field(&cat, &cfg, &cfg, &fitting::record(id, &all)).unwrap().cfg))
            })
        };
        let mut rng = Rng::new(11);
        let t = (0..DRAFTS).map(|_| seconds(&picked_levels(&cat, &p, k, fitting::kit_mode(fitting::AWD_KIT) == Some(fitting::stock_mode(&cat, id)), &mut rng, &seconds))).sum::<f64>() / DRAFTS as f64;
        cache.borrow_mut().insert((id.to_string(), k), t);
        t
    };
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
    let fit: Vec<String> = (0..p.stages)
        .map(|k| {
            let mine = typical(&starter, k);
            let fall = k as f64 / (p.stages - 1).max(1) as f64;
            let want = 1.0 + FIRST_LEAD * (1.0 - (1.0 - LAST_STAGE_LEAD_SHARE) * fall);
            let (mut lo, mut hi) = (0.05, 3.0);
            for _ in 0..30 {
                let e = (lo + hi) / 2.0;
                if ghost(&opponents[0].1, k, e) / mine > want { lo = e } else { hi = e }
            }
            format!("{:.3}", (lo + hi) / 2.0)
        })
        .collect();
    println!("run_effort = [{}]", fit.join(", "));
    let lead = |ghost_id: &str, car: &str, factor: f64| -> Vec<f64> { (0..p.stages).map(|k| (ghost(ghost_id, k, p.effort(k) * factor) / typical(car, k) - 1.0) * 100.0).collect() };
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let want = mean(&lead(&opponents[0].1, &starter, 1.0));
    println!("\nlead per stage over the ghost with the current table (+ ahead), best picks, no bought parts");
    for (i, (_, id, level)) in opponents.iter().enumerate() {
        let car = std::iter::once(&starter).chain(opponents[..i].iter().map(|c| &c.1)).min_by(|a, b| (0..p.stages).map(|k| typical(a, k)).sum::<f64>().total_cmp(&(0..p.stages).map(|k| typical(b, k)).sum::<f64>())).unwrap();
        let (mut lo, mut hi) = (0.2, 5.0);
        for _ in 0..30 {
            let f = (lo + hi) / 2.0;
            if mean(&lead(id, car, f)) > want { lo = f } else { hi = f }
        }
        let now = lead(id, car, ghost_effort(&cat, id));
        let row: String = now.iter().map(|m| format!(" {m:+6.1}")).collect();
        println!("  level {level:>2} vs {id:<12} best owned {car:<12}{row}   ghost_effort {:.3}", if i == 0 { 1.0 } else { (lo + hi) / 2.0 });
    }
}
