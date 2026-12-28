//! Balance report for rally runs on Hafren: what speeding tickets buy on every car, and how far ahead of each boss they leave it (`features/code-notes/bake.md`).
use config::{Catalogue, Config};
use game::world_systems::run::game::{sim_fielded, stock_car};
use game::world_systems::run::tickets::Offer;
use game::world_systems::run::{loops, perf, stage, target, Params, Run};
use game::{fitting, Game, LevelFiles, Spawn};

const TICKETS_A_STAGE: [i64; 3] = [3, 5, 8];
const BOSSES: [usize; 2] = [2, 5];

type Bought = Vec<(String, i64)>;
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

fn with_one(bought: &Bought, id: &str) -> Bought {
    let mut out = bought.clone();
    match out.iter_mut().find(|b| b.0 == id) {
        Some(b) => b.1 += 1,
        None => out.push((id.into(), 1)),
    }
    out
}

fn spend(game: &Game, car: &str, offers: &[Offer], tickets: i64) -> Bought {
    let (shop, stock) = (game.ticket_shop(), fitting::record(car, &[]));
    let (mut bought, mut left) = (Bought::new(), tickets);
    loop {
        let has = |id: &str| bought.iter().find(|b| b.0 == id).map_or(0, |b| b.1);
        let open = offers.iter().filter(|o| o.price <= left && has(&o.id) < shop.most(&stock, o));
        let pi = |b: &Bought| game.raw_perf_of(&shop.fitted(&stock, offers, b)).unwrap_or(0.0);
        let now = pi(&bought);
        let best = open.map(|o| ((pi(&with_one(&bought, &o.id)) - now) / o.price as f64, o)).max_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, offer)) = best.filter(|b| b.0 > 0.0) else { return bought };
        left -= offer.price;
        bought = with_one(&bought, &offer.id);
    }
}

fn main() {
    let mut game = load();
    let cfg = &game.config.clone();
    let mut ids = game.catalogue_ids();
    ids.sort_by(|a, b| game.perf_of(&fitting::record(a, &[])).cmp(&game.perf_of(&fitting::record(b, &[]))));
    let offers: Vec<Vec<Offer>> = ids.iter().map(|id| game.ticket_offers(id)).collect();
    println!("PI added by the first and by all tickets of each system, from stock");
    for (id, offers) in ids.iter().zip(&offers) {
        let (shop, stock) = (game.ticket_shop(), fitting::record(id, &[]));
        let pi = |b: &Bought| game.perf_of(&shop.fitted(&stock, offers, b)).unwrap_or(0);
        let row: String = offers.iter().map(|o| format!("  {} {}x{} {:+}..{:+}", o.id, o.most, o.price, pi(&vec![(o.id.clone(), 1)]) - pi(&vec![]), pi(&vec![(o.id.clone(), o.most)]) - pi(&vec![]))).collect();
        println!("  {id:<12} PI {:>3}{row}", pi(&vec![]));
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
        .map(|lap| {
            let laps = loops::laps(paced(&loops::race(&g, lap, 2), &middle) / 2.0, 60.0 * cfg.f64("run_boss_race_min"));
            let st = loops::race(&g, lap, laps);
            println!("  {:>5.0} m x{laps} at {:>6.0},{:>6.0}", lap.length_m, st.line[0][0], st.line[0][1]);
            (target::racing_line(&st.line, &stage::widths(&bake.roads.sw, &st.ids), line), st.ids.iter().map(|&i| height[i]).collect())
        })
        .collect();
    let time = |car: &target::Car| routes.iter().map(|(l, h)| target::times(l, h, &[], car).last().copied().unwrap()).sum::<f64>();

    println!("\nlead over the bosses in % of the race time (+ ahead) when driven perfectly, best buys, after {TICKETS_A_STAGE:?} tickets a trap stage");
    let rivals = game.opponents();
    for (i, rival) in ids.iter().enumerate().filter(|(_, id)| rivals.contains(id)) {
        let enters = |id: &String| game.perf_of(&fitting::record(id, &[])).unwrap_or(0) >= game.entry_min(rival);
        let slowest = ids.iter().position(enters).unwrap_or(i);
        for (name, at) in [("slowest entry", slowest), ("one below", i.saturating_sub(1).max(slowest)), ("same car", i)] {
            print!("  vs {rival:<12} {name:<14} {:<12}", ids[at]);
            for k in BOSSES {
                let mut run = Run::new(&ids[at], rival, 1.0, 1, Params::from_config(cfg));
                run.k = k;
                for each in TICKETS_A_STAGE {
                    let bought = spend(&game, &ids[at], &offers[at], each * run.params.traps_before_boss(k) as i64);
                    let owned = game.ticket_shop().fitted(&fitting::record(&ids[at], &[]), &offers[at], &bought);
                    let mine = sim_fielded(cfg, &fitting::field(&game.catalogue, &game.authored, cfg, &owned).unwrap().cfg);
                    game.profile.owned = owned;
                    let mut boss = perf::eased(&stock_car(&game.catalogue, &game.authored, cfg, rival, "").unwrap(), game.rival_effort(&run).unwrap());
                    let races_before = (0..k).filter(|&k| run.params.is_boss(k)).count() as f64;
                    boss.grip *= cfg.f64("run_ghost_grip") + races_before * cfg.f64("run_ghost_grip_step");
                    print!(" {:+6.1}", (time(&boss) / time(&mine) - 1.0) * 100.0);
                }
                print!("  |");
            }
            println!();
        }
    }
}
