//! Balance report for rally runs on Hafren: what the upgrade cards cost and add on every car, which cars fit each rally, and how far ahead of each boss average shopping leaves them (`features/code-notes/bake.md`).
use config::{Catalogue, Config};
use game::world_systems::run::game::{sim_fielded, stock_car};
use game::world_systems::run::cards::reroll_price;
use game::world_systems::run::rng::Rng;
use game::world_systems::run::{loops, perf, stage, target, Params, Run};
use game::{fitting, Game, LevelFiles, Spawn};
use serde_json::Value;

const TICKETS_A_STAGE: [i64; 3] = [4, 6, 8];
const SEEDS: u64 = 8;
const BOSSES: [usize; 2] = [2, 5];

type Route = (Vec<[f32; 2]>, Vec<f32>);

fn load() -> Game {
    let read = |p: &str| std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let (bake, level, buildings) = (read("tools/levels/hafren_5km.bake.bin"), read("tools/levels/hafren_5km.json"), read("tools/levels/hafren_5km.buildings.bin"));
    let (catalogue, authored) = (Catalogue::authored(), Config::defaults());
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0);
    let spawn = Spawn { pos: [0.0, 100.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0] };
    Game::load(&LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 1).unwrap()
}

fn visit(game: &Game, car: &str, owned: Value, tickets: &mut i64, rng: &mut Rng) -> Value {
    let (mut owned, mut rerolls, mut shown) = (owned, 0, Vec::new());
    loop {
        let mut cards = game.deal_cards(car, &owned, game.config.f64("run_cards") as usize, rng, &shown);
        shown = cards.iter().map(|c| c.id.clone()).collect();
        loop {
            let gain = |id: &str| game.raw_perf_of(&game.with_card(&owned, id)).unwrap_or(0.0) - game.raw_perf_of(&owned).unwrap_or(0.0);
            cards.retain(|c| c.price <= *tickets && gain(&c.id) > 0.0);
            let Some(best) = (0..cards.len()).max_by(|&a, &b| gain(&cards[a].id).total_cmp(&gain(&cards[b].id))) else { break };
            let card = cards.remove(best);
            *tickets -= card.price;
            owned = game.with_card(&owned, &card.id);
        }
        let price = reroll_price(&game.config, rerolls);
        if *tickets < price + 2 {
            return owned;
        }
        *tickets -= price;
        rerolls += 1;
    }
}

fn shopped(game: &Game, car: &str, from: &Value, visits: usize, each: i64, seed: u64) -> Value {
    let (mut owned, mut tickets, mut rng) = (from.clone(), 0, Rng::new(seed));
    for _ in 0..visits {
        tickets += each;
        owned = visit(game, car, owned, &mut tickets, &mut rng);
    }
    owned
}

fn setups(game: &Game, car: &str) -> Vec<(i64, Vec<String>)> {
    let parts = fitting::shop_parts(&game.catalogue, car);
    let mut all = vec![vec![]];
    for part in fitting::shop_items(&game.catalogue, car).into_iter().filter(|p| p != fitting::SWAP && (parts.contains(p) || fitting::is_system(&game.catalogue, p))) {
        let more: Vec<Vec<String>> = all.iter().filter(|set: &&Vec<String>| set.len() < game.part_slots()).filter(|set| set.iter().all(|p| fitting::part_type(p) != fitting::part_type(&part))).map(|set| set.iter().cloned().chain([part.clone()]).collect()).collect();
        all.extend(more);
    }
    all.into_iter().filter_map(|set| Some((game.perf_of(&record(game, car, &set))?, set))).collect()
}

fn record(game: &Game, car: &str, parts: &[String]) -> Value {
    fitting::record(car, &parts.iter().map(|p| (p.clone(), game.part_level(p))).collect::<Vec<_>>())
}

fn main() {
    let game = load();
    let cfg = &game.config.clone();
    let mut ids = game.catalogue_ids();
    ids.sort_by_key(|id| game.perf_of(&fitting::record(id, &[])));
    println!("every card on the stock car: tickets and PI added");
    for id in &ids {
        let stock = fitting::record(id, &[]);
        let pi = game.perf_of(&stock).unwrap_or(0);
        let cards = game.deal_cards(id, &stock, usize::MAX, &mut Rng::new(1), &[]);
        let row: String = cards.iter().map(|c| format!("  {} {} {:+}", c.id, c.price, game.perf_of(&game.with_card(&stock, &c.id)).unwrap_or(0) - pi)).collect();
        println!("  {id:<12} PI {pi:>3}{row}");
    }
    let setups: Vec<Vec<(i64, Vec<String>)>> = ids.iter().map(|id| setups(&game, id)).collect();
    println!("\nrallies: PI range, boss PI at each lap race, and the cars that fit (with how many garage parts at least)");
    for rival in game.opponents() {
        let [min, max] = game.entry_range(&rival).unwrap();
        let fits = |sets: &Vec<(i64, Vec<String>)>| sets.iter().filter(|(pi, _)| (min..=max).contains(pi)).map(|(_, set)| set.len()).min();
        let cars: String = ids.iter().zip(&setups).filter_map(|(id, sets)| fits(sets).map(|n| format!("  {id}:{n}"))).collect();
        println!("  {rival:<12} PI {:>3}  {min}-{max}{cars}", game.perf_of(&fitting::record(&rival, &[])).unwrap_or(0));
    }
    println!("\nPI after 2 and 4 visits as a multiple of the starting PI, mean over {SEEDS} deals, at {TICKETS_A_STAGE:?} tickets a trap stage");
    for id in &ids {
        let stock = fitting::record(id, &[]);
        let pi = game.raw_perf_of(&stock).unwrap();
        print!("  {id:<12}");
        for visits in [2, 4] {
            for each in TICKETS_A_STAGE {
                let mean = (0..SEEDS).map(|seed| game.raw_perf_of(&shopped(&game, id, &stock, visits, each, seed)).unwrap() / pi).sum::<f64>() / SEEDS as f64;
                print!(" {mean:.2}");
            }
            print!("  |");
        }
        println!();
    }

    let bake = &game.streamer.as_ref().unwrap().terrain.bake;
    let map = game::world_systems::roads::RoadMap::of(&bake.roads);
    let height: Vec<f32> = map.pos.iter().map(|p| bake.height(p[0] as f64, p[1] as f64) as f32).collect();
    let g = stage::Graph { pos: &map.pos, adj: &map.adj, height: &height };
    let started = std::time::Instant::now();
    let found = loops::find(&g, &loops::Params::from_config(cfg));
    println!("\n{} boss loops, found in {} ms", found.len(), started.elapsed().as_millis());
    let line = target::Line { margin_m: cfg.f64("run_line_margin_m") as f32, iters: cfg.f64("run_line_iters") as usize, shortness: cfg.f64("run_line_shortness") as f32 };
    let paced = |st: &stage::Stage, car: &target::Car| {
        let heights: Vec<f32> = st.ids.iter().map(|&i| height[i]).collect();
        target::times(&target::racing_line(&st.line, &stage::widths(&bake.roads.sw, &st.ids), line), &heights, &[], car).last().copied().unwrap()
    };
    let middle = sim_fielded(cfg, &fitting::field(&game.catalogue, &game.authored, cfg, &fitting::record(&ids[ids.len() / 2], &[])).unwrap().cfg);
    let routes: Vec<Route> = found
        .iter()
        .step_by(5)
        .map(|lap| {
            let laps = loops::laps(paced(&loops::race(&g, lap, 2), &middle) / 2.0, 60.0 * cfg.f64("run_boss_race_min"));
            let st = loops::race(&g, lap, laps);
            println!("  {:>5.0} m x{laps} at {:>6.0},{:>6.0}", lap.length_m, st.line[0][0], st.line[0][1]);
            (target::racing_line(&st.line, &stage::widths(&bake.roads.sw, &st.ids), line), st.ids.iter().map(|&i| height[i]).collect())
        })
        .collect();
    let time = |car: &target::Car| routes.iter().map(|(l, h)| target::times(l, h, &[], car).last().copied().unwrap()).sum::<f64>();

    println!("\nlead over the bosses in % of the race time (+ ahead) when driven perfectly, after average shopping at {TICKETS_A_STAGE:?} tickets a trap stage");
    for rival in game.opponents() {
        let [min, max] = game.entry_range(&rival).unwrap();
        for (id, sets) in ids.iter().zip(&setups) {
            let Some((pi, set)) = sets.iter().filter(|(pi, _)| (min..=max).contains(pi)).min_by_key(|(_, set)| set.len()) else { continue };
            print!("  vs {rival:<12} {id:<12} PI {pi:>3}");
            let start = record(&game, id, set);
            for k in BOSSES {
                let mut run = Run::new(id, &rival, 1.0, 1, Params::from_config(cfg));
                run.k = k;
                let mut boss = perf::eased(&stock_car(&game.catalogue, &game.authored, cfg, &rival, "").unwrap(), game.rival_effort(&run).unwrap());
                let races_before = (0..k).filter(|&k| run.params.is_boss(k)).count() as f64;
                boss.grip *= cfg.f64("run_ghost_grip") + races_before * cfg.f64("run_ghost_grip_step");
                let theirs = time(&boss);
                print!("  boss {:>3.0}:", game.boss_pi(&run).unwrap());
                for each in TICKETS_A_STAGE {
                    let owned = shopped(&game, id, &start, run.params.traps_before_boss(k), each, 7);
                    let mine = sim_fielded(cfg, &fitting::field(&game.catalogue, &game.authored, cfg, &owned).unwrap().cfg);
                    print!(" {:+5.1}", (theirs / time(&mine) - 1.0) * 100.0);
                }
                print!("  |");
            }
            println!();
        }
    }
}
