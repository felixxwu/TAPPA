//! Balance report for rally runs: on sample Hafren stages, how far ahead of (+) or behind (-) the ghost each car of each class
//! is, stage by stage (on the roads' own heights), after a typical draft and with no cards at all. Timed by the target pace's own speed profile, so it
//! compares cars with each other and with the ghost, not with a human. `cargo run --release -p bake --example run_balance`.
//! The shape to aim for is in `features/rally-runs.md`, "Upgrades close the gap".
use bake::ground::{chains, parse_patches, parse_yards, Ground, Terrain};
use config::{Catalogue, Config, Value as C};
use game::fitting;
use game::world_systems::roads::graph;
use game::world_systems::run::game::{reference_car, sim_fielded};
use game::world_systems::run::{rng::Rng, stage::{self, Graph}, target, Params};
use serde_json::json;

/// The cards a typical run takes, one after each stage: a repeat is the same card a level up.
const DRAFT: [&str; 7] = ["turbo", "aero", "brakes", "lightweight", "supercharger", "turbo", "aero"];
const STAGES_PER_LENGTH: usize = 6;

/// Random drafts per car for the typical run, and how often the player takes Repair (every this many picks).
const DRAFTS: usize = 40;
const REPAIR_EVERY: usize = 3;
/// The typical run's lead over the ghost on the last stage, as a share of its lead on the first; the stages between fall
/// in a straight line. A player who just beats stage 1 can't drive much closer to perfect by the end of the run.
const LAST_STAGE_LEAD_SHARE: f64 = 0.55;

fn owned(id: &str, k: usize, cards: bool) -> serde_json::Value {
    owned_with(id, k, &DRAFT[..if cards { k.min(DRAFT.len()) } else { 0 }])
}

/// The car after stage `k`'s development and the cards `picks`.
fn owned_with(id: &str, k: usize, picks: &[&str]) -> serde_json::Value {
    let mut parts: Vec<serde_json::Value> = Vec::new();
    for card in picks {
        match parts.iter_mut().find(|p| p["id"] == *card) {
            Some(p) => {
                p["level"] = json!(p["level"].as_f64().unwrap() + 1.0);
                p["copies"] = json!(p["copies"].as_i64().unwrap() + 1);
            }
            None => parts.push(json!({"kind": "part", "id": card, "level": 0.0, "copies": 1, "on": true})),
        }
    }
    json!({"model_id": id, "tuning": {}, "parts": parts, "develop": k})
}

/// One random run's picks, as the game deals them: 3 cards from the car's pool with at least one pace card
/// (`Run::advance`), Repair every `REPAIR_EVERY`th pick, otherwise a random pace card from the offer.
fn random_draft(cat: &Catalogue, id: &str, picks: usize, cards: usize, rng: &mut Rng) -> Vec<String> {
    let pool: Vec<String> = fitting::parts_for(cat, id).iter().filter_map(|p| p["id"].as_str()).filter(|k| !k.starts_with("tire:")).map(String::from).collect();
    let mut out = Vec::new();
    for i in 0..picks {
        let mut offer = pool.clone();
        rng.shuffle(&mut offer);
        let n = cards.min(offer.len());
        if !offer[..n].iter().any(|k| fitting::is_pace_card(cat, k)) {
            if let Some(j) = offer[n..].iter().position(|k| fitting::is_pace_card(cat, k)) {
                offer.swap(n - 1, n + j);
            }
        }
        offer.truncate(n);
        if (i + 1) % REPAIR_EVERY == 0 {
            continue;
        }
        let pace: Vec<&String> = offer.iter().filter(|k| fitting::is_pace_card(cat, k)).collect();
        if !pace.is_empty() {
            out.push(pace[rng.below(pace.len())].clone());
        }
    }
    out
}

fn middle_spec(cat: &Catalogue, class: i64) -> &C {
    let mut cars: Vec<&C> = cat.cars.iter().filter(|s| game::convergence::class_of(s) == class).collect();
    cars.sort_by_key(|s| s.get("price").and_then(C::as_i64).unwrap_or(0));
    cars[cars.len() / 2]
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
    // Racing lines of a few stages of each length.
    let lines: Vec<Vec<(Vec<[f32; 2]>, Vec<f32>)>> = (0..p.stages)
        .map(|k| {
            let mut out = Vec::new();
            while out.len() < STAGES_PER_LENGTH {
                if let Some(st) = stage::build(&gr, rng.below(pos.len()), None, p.stage_m(k) as f32, p.clear_m, p.tail_m, &mut rng) {
                    let widths: Vec<f32> = st.ids.iter().map(|&i| r.sw.get(i).copied().unwrap_or(0.0)).collect();
                    out.push((target::racing_line(&st.line, &widths, line), st.ids.iter().map(|&i| height[i]).collect()));
                }
            }
            out
        })
        .collect();
    let time = |k: usize, car: &target::Car| -> f64 { lines[k].iter().map(|(l, h)| *target::times(l, h, &[], car).last().unwrap()).sum() };
    let mut classes: Vec<i64> = cat.cars.iter().map(game::convergence::class_of).collect();
    classes.sort_unstable();
    classes.dedup();
    for class in classes {
        let (_, ghost) = reference_car(&cat, &cfg, class, "");
        let mut ids: Vec<(i64, String)> = cat.cars.iter().filter(|s| game::convergence::class_of(s) == class).map(|s| (s.get("price").and_then(C::as_i64).unwrap_or(0), s.get("id").and_then(C::as_str).unwrap().to_string())).collect();
        ids.sort();
        for (_, id) in &ids {
            let bare = owned(id, 0, false);
            let lines: Vec<String> = fitting::parts_for(&cat, id).iter().filter_map(|p| p["id"].as_str()).filter(|k| !k.contains(':')).map(|k| format!("{k}: {}", fitting::change_line(&cat, &cfg, &cfg, &bare, &fitting::with_part(&bare, k, 0.0, 1)))).collect();
            println!("\n  {id} first-card lines: {}", lines.join(" | "));
        }
        println!("\nclass {class}  ghost margin per stage (+ ahead), typical draft | develop only");
        for (_, id) in &ids {
            let mut row = format!("  {id:<12}");
            let mut bare = String::new();
            for k in 0..p.stages {
                let effort = p.effort(class, k);
                let mut gh = ghost.clone();
                gh.grip *= effort;
                gh.power_w *= effort;
                let target_s = time(k, &gh);
                let margin = |cards: bool| {
                    let f = fitting::field(&cat, &cfg, &cfg, &owned(id, k, cards)).unwrap();
                    (target_s / time(k, &sim_fielded(&cfg, &f.cfg)) - 1.0) * 100.0
                };
                row += &format!(" {:+6.1}", margin(true));
                bare += &format!(" {:+6.1}", margin(false));
            }
            println!("{row}  |{bare}");
        }
        // The effort per stage whose ghost sets the same time as the old one (the class's middle car, stock, at the current
        // table's effort): keeps the difficulty the tables were tuned to by hand while the ceiling ghost replaces the middle car.
        let (_, middle) = game::world_systems::run::game::sim_car(&cat, &cfg, middle_spec(&cat, class), "");
        let fit: Vec<String> = (0..p.stages)
            .map(|k| {
                let mut old = middle.clone();
                old.grip *= p.effort(class, k);
                old.power_w *= p.effort(class, k);
                let want = time(k, &old);
                let (mut lo, mut hi) = (0.05, 3.0);
                for _ in 0..30 {
                    let e = (lo + hi) / 2.0;
                    let mut gh = ghost.clone();
                    gh.grip *= e;
                    gh.power_w *= e;
                    if time(k, &gh) > want { lo = e } else { hi = e }
                }
                format!("{:.3}", (lo + hi) / 2.0 / p.effort_mult)
            })
            .collect();
        println!("  same-time run_effort_class{class} = [{}]", fit.join(", "));
        // The typical run: the median time of the middle car over random drafts (Repair every REPAIR_EVERY picks).
        let mid = middle_spec(&cat, class).get("id").and_then(C::as_str).unwrap().to_string();
        let mut drng = Rng::new(11);
        let drafts: Vec<Vec<String>> = (0..DRAFTS).map(|_| random_draft(&cat, &mid, p.stages, p.cards, &mut drng)).collect();
        let typical_time = |k: usize| -> f64 {
            let mut t: Vec<f64> = drafts
                .iter()
                .map(|d| {
                    // The picks taken before stage k: k picks, of which the Repairs gave nothing.
                    let taken = (0..k).filter(|i| (i + 1) % REPAIR_EVERY != 0).count();
                    let picks: Vec<&str> = d.iter().take(taken).map(String::as_str).collect();
                    let f = fitting::field(&cat, &cfg, &cfg, &owned_with(&mid, k, &picks)).unwrap();
                    time(k, &sim_fielded(&cfg, &f.cfg))
                })
                .collect();
            t.sort_by(|a, b| a.partial_cmp(b).unwrap());
            t[t.len() / 2]
        };
        let mut typical_row = format!("  {mid:<12}");
        let first_lead = {
            let mut gh = ghost.clone();
            gh.grip *= p.effort(class, 0);
            gh.power_w *= p.effort(class, 0);
            time(0, &gh) / typical_time(0) - 1.0
        };
        let refit: Vec<String> = (0..p.stages)
            .map(|k| {
                let mine = typical_time(k);
                let mut gh = ghost.clone();
                gh.grip *= p.effort(class, k);
                gh.power_w *= p.effort(class, k);
                typical_row += &format!(" {:+6.1}", (time(k, &gh) / mine - 1.0) * 100.0);
                // The lead the typical run should have: stage 1's, falling in a line to LAST_STAGE_LEAD_SHARE of it.
                let fall = k as f64 / (p.stages - 1).max(1) as f64;
                let want = 1.0 + first_lead * (1.0 - (1.0 - LAST_STAGE_LEAD_SHARE) * fall);
                let (mut lo, mut hi) = (0.05, 3.0);
                for _ in 0..30 {
                    let e = (lo + hi) / 2.0;
                    let mut g2 = ghost.clone();
                    g2.grip *= e;
                    g2.power_w *= e;
                    if time(k, &g2) / mine > want { lo = e } else { hi = e }
                }
                format!("{:.3}", (lo + hi) / 2.0 / p.effort_mult)
            })
            .collect();
        println!("  typical run (median of {DRAFTS} random drafts, Repair every {REPAIR_EVERY} picks):{typical_row}");
        println!("  typical-run run_effort_class{class} (stage 8 lead {:.0}% of stage 1's) = [{}]", LAST_STAGE_LEAD_SHARE * 100.0, refit.join(", "));
    }
}
