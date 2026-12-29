//! A rally run on the real Hafren level: the stage is built on its roads, the car is held for the countdown, and driving the route to its end clears the stage.

use assets::testing::repo_file as read;
use game::replay::Recording;
use game::world_systems::run::game::Screen;
use game::world_systems::run::{Params, Phase, Reason, Run};
use game::{Game, LevelFiles, Spawn, TickInput};
use gdcompat::{Basis, Transform3D, Vec3};
use serde_json::json;

fn load() -> Option<Game> {
    load_with_car(0)
}

fn load_races() -> Option<Game> {
    let mut game = load()?;
    let _ = game.config.set("run_boss_every", config::Value::Int(1));
    Some(game)
}

fn load_with_car(index: usize) -> Option<Game> {
    load_car(index, true)
}

fn load_car(index: usize, wide_entry: bool) -> Option<Game> {
    let (bake, level, buildings) = (read("tools/levels/hafren_5km.bake.bin")?, read("tools/levels/hafren_5km.json")?, read("tools/levels/hafren_5km.buildings.bin")?);
    let rec = read("benchmark/runs/hafren.rec")?;
    let rec = Recording::parse(&rec).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, index);
    if wide_entry {
        let _ = cfg.set("run_entry_any_car", config::Value::Bool(true));
    }
    let first = rec.pose(0).unwrap();
    let spawn = Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    Some(Game::load(&LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 1).unwrap())
}

fn boards(game: &Game) -> Vec<String> {
    let lines = &game.level.as_ref().unwrap().active;
    lines.iter().flat_map(|p| game::world::line_signs(p, &|_, _| 0.0)).map(|l| l.text).filter(|t| t.starts_with("SS")).collect()
}

#[test]
fn a_run_builds_a_stage_holds_the_countdown_and_clears_when_the_route_is_driven() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    assert_eq!(game.systems.run_screen, Screen::Main);
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent), "a stage fits on the level's roads");
    let (line, length, target) = {
        let r = game.systems.run().unwrap();
        let s = r.stage.as_ref().unwrap();
        (s.line.clone(), s.length_m, r.target_s)
    };
    assert!(length >= game.systems.run().unwrap().params.stage_m(0) as f32 - 1.0, "the route is as long as asked");
    let at = game.car.vehicle.transform.origin;
    let ghost = game.systems.run().unwrap().ghost_line[0];
    let (to_line, to_ghost) = ((at.x - line[0][0]).hypot(at.z - line[0][1]), (at.x - ghost[0]).hypot(at.z - ghost[1]));
    assert!(to_ghost > 1.0 && to_line > (ghost[0] - line[0][0]).hypot(ghost[1] - line[0][1]), "the car waits behind the ghost, which waits behind the line");
    assert_eq!(game.systems.run().unwrap().phase, Phase::Countdown);
    assert!(game.systems.run_tapes.len() < 40);
    assert_eq!(boards(&game), ["SS1", "SS1"], "the boards at both ends name the stage");
    assert_eq!(game.systems.run_screen, Screen::Roadmap, "the roadmap shows before the stage");
    assert_eq!(game.systems.run().unwrap().opponent, opponent);
    game.run_key("go");
    game.run_key("go");
    let gas = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[0]);
    for _ in 0..60 {
        game.tick(&gas);
    }
    assert!(game.car.vehicle.linear_velocity.length() < 2.0, "the car is held while the countdown runs");
    for _ in 0..240 {
        game.tick(&gas);
    }
    assert_eq!(game.systems.run().unwrap().phase, Phase::Driving);
    for (i, p) in line.iter().enumerate().step_by(8) {
        if game.systems.run().unwrap().phase != Phase::Driving {
            break;
        }
        game.place_car_on([p[0] as f64, p[1] as f64]);
        game.tick(&TickInput::default());
        let _ = i;
    }
    let last = *line.last().unwrap();
    game.place_car_on([last[0] as f64, last[1] as f64]);
    for _ in 0..4 {
        game.tick(&TickInput::default());
    }
    let r = game.systems.run().unwrap();
    assert!(target > 0.0);
    assert_eq!(r.phase, Phase::Cleared, "reaching the end well inside the target clears the stage");
    assert_eq!(game.systems.run_screen, Screen::Finish, "past the line the margin over the ghost shows");
    game.run_key("continue");
    assert_eq!(game.systems.run_screen, Screen::Replay, "the stage's replay shows before its results");
    for _ in 0..30 {
        game.tick(&TickInput::default());
    }
    game.run_key("continue");
    assert_eq!(game.systems.run_screen, Screen::Cleared);
    assert!(game.profile.money > 0);
    let struck = physics::dents::Hit { at: gdcompat::Vec3::new(-0.9, 0.0, -1.6), push: gdcompat::Vec3::new(1.0, 0.0, 0.0) };
    let dcfg = game.car.dcfg.clone();
    game.car.damage.dent(struck, dcfg.impact_max_loss, &dcfg);
    let (dents, toe) = (game.car.damage.dents.clone(), game.car.damage.wheel_toe);
    assert!(dents.any());
    game.car.damage.damper_wear = [0.2; 4];
    game.car.damage.engine_temp = 100.0;
    game.run_key("continue");
    assert_eq!(game.systems.run_screen, Screen::Upgrades);
    game.run_key("continue");
    assert_eq!(game.systems.run().unwrap().phase, Phase::Countdown, "the next stage is on");
    assert_eq!(boards(&game), ["SS2", "SS2"]);
    assert_eq!((game.car.damage.damper_wear, game.car.damage.engine_temp), ([0.0; 4], 0.0), "a new stage starts with fresh dampers and a cool engine");
    let bend_kept = game.car.damage.wheel_toe.iter().zip(toe).all(|(now, was)| (now - was).abs() < 1e-6);
    assert!(game.car.damage.dents == dents && bend_kept, "an unrepaired car starts the next stage as dented and bent as it finished the last");
    game.dev_finish_stage();
    assert_eq!(game.systems.run().unwrap().phase, Phase::Countdown, "nothing to skip before the stage is under way");
    game.run_key("go");
    game.run_key("go");
    for _ in 0..300 {
        game.tick(&TickInput::default());
    }
    game.dev_finish_stage();
    for _ in 0..4 {
        game.tick(&TickInput::default());
    }
    assert_eq!(game.systems.run().unwrap().phase, Phase::Cleared, "the dev skip clears the stage");
}

#[test]
fn a_stunt_under_way_at_the_finish_line_is_in_that_stages_pay_and_nothing_scores_after_it() {
    use game::world_systems::stunts::Reading;
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.run_key("go");
    game.run_key("go");
    while game.systems.run().unwrap().phase == Phase::Countdown {
        game.tick(&TickInput::default());
    }
    let money = game.profile.money;
    let jump = |game: &mut Game| {
        for wheels_down in [4, 0] {
            game.systems.stunts.step(1.0, &Reading { wheels_down, ..Default::default() }, &game.config);
        }
    };
    jump(&mut game);
    let car_at = game.car.vehicle.transform.origin;
    let run = game.systems.run_mut().unwrap();
    let line = &mut run.stage.as_mut().unwrap().line;
    *line.last_mut().unwrap() = [car_at.x, car_at.z];
    run.progress = line.len() - 1;
    game.tick(&TickInput::default());
    let run = game.systems.run().unwrap();
    assert_eq!(run.phase, Phase::Cleared);
    assert!(run.pay.stunts > 0, "the jump counts although it had not been paid yet");
    assert_eq!((run.earned, game.profile.money - money), (run.pay.total(), run.pay.total()));
    let money = game.profile.money;
    jump(&mut game);
    for _ in 0..120 {
        game.tick(&TickInput::default());
    }
    assert_eq!(game.profile.money, money, "the stage is over");
}

#[test]
fn holding_the_throttle_past_the_finish_line_leaves_the_stopped_car_where_it_is() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.systems.run_seed = Some(7);
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.run_key("go");
    game.run_key("go");
    while game.systems.run().unwrap().phase == Phase::Countdown {
        game.tick(&TickInput::default());
    }
    game.dev_finish_stage();
    let gas = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    for _ in 0..120 {
        game.tick(&gas);
    }
    assert_eq!(game.systems.run_screen, Screen::Finish);
    let stopped = game.car.vehicle.transform.origin;
    for tick in 0..(game.config.f64("recovery_timeout_s") * 120.0) as usize {
        game.tick(&gas);
        let moved = (game.car.vehicle.transform.origin - stopped).length();
        assert!(moved < 0.2, "tick {tick}: the car jumped {moved} m");
    }
}

#[test]
fn a_fixed_run_seed_gives_the_same_first_stage() {
    let first_line = || {
        let mut game = load()?;
        let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str)?.to_string();
        game.profile.cars = vec![json!(car)];
        game.systems.run_seed = Some(7);
        game.run_menu_boot();
        let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o))?;
        assert!(game.run_start(&car, &opponent));
        game.systems.run()?.stage.as_ref().map(|s| s.line.clone())
    };
    let (Some(a), Some(b)) = (first_line(), first_line()) else { return };
    assert_eq!(a, b);
}

#[test]
fn a_stages_target_time_is_for_its_own_weather_not_the_one_before_it() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    game.systems.run_seed = Some(7);
    let mut target_after_a_tick = |weather: &str| {
        game.config.set("run_stage_weather", config::Value::Str(weather.into())).unwrap();
        assert!(game.run_start(&car, &opponent));
        let run = game.systems.run().unwrap();
        let built = (run.target_s, run.brake_limit.clone());
        game.tick(&TickInput::default());
        built
    };
    let from_dry = target_after_a_tick("snow");
    let from_snow = target_after_a_tick("snow");
    assert_eq!(from_dry.0, from_snow.0, "the ghost of a snow stage is slowed by the ice whatever came before");
    assert_eq!(from_dry.1, from_snow.1, "and so are the line's braking points");
    let thawed = target_after_a_tick("dry");
    let dry = target_after_a_tick("dry");
    assert_eq!(thawed.0, dry.0, "a dry stage after a snow one has no ice in its target");
    assert!(from_dry.0 > dry.0);
}

#[test]
fn on_an_icy_stage_the_ghost_slides_no_wider_than_a_tyre_on_that_ground_grips() {
    let Some(mut game) = load_races() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    game.systems.run_seed = Some(7);
    game.config.set("run_stage_weather", config::Value::Str("snow".into())).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.systems.run_mut().unwrap().phase = Phase::Driving;
    let mut icy = 0;
    for second in 0..game.systems.run().unwrap().target_s as usize {
        game.systems.run_mut().unwrap().elapsed_s = second as f64;
        let (_, ghost) = game::world_systems::run::game::ghost_motion(&game).unwrap();
        let tyre = engine_sim::surface::surface_tire_params(&game.car.drivetrain.cfg, 1.0, game.surface.as_deref(), Vec3::new(ghost.at[0], 0.0, ghost.at[1]));
        let widest = physics::car::peak_grip_angle(tyre.slip_peak) as f32;
        assert!((ghost.max_drift - widest).abs() < 1e-5, "at {second} s the ghost may slide {} rad, a tyre there grips to {widest}", ghost.max_drift);
        icy += (tyre.ice_weight > 0.5) as usize;
    }
    assert!(icy > 0, "the ghost crosses ice on this stage");
}

#[test]
fn lobby_members_start_from_the_same_spot_whatever_car_they_loaded() {
    let catalogue = config::Catalogue::authored();
    let Some(probe) = load() else { return };
    let car = probe.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let mut starts = Vec::new();
    for index in 0..catalogue.cars.len() {
        let Some(mut game) = load_with_car(index) else { return };
        game.systems.run_seed = Some(7);
        game.profile.cars = vec![json!(car)];
        game.run_menu_boot();
        let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).expect("an opponent is open at the first level");
        assert!(game.run_start(&car, &opponent));
        let o = game.car.vehicle.transform.origin;
        starts.push([o.x, o.y, o.z]);
    }
    for start in &starts {
        for axis in 0..3 {
            assert!((start[axis] - starts[0][axis]).abs() < 1e-3, "every member starts on the same spot, got {starts:?}");
        }
    }
}

#[test]
fn the_main_menu_camera_flies_along_the_road_at_a_steady_pace_and_stays_above_ground() {
    let Some(mut game) = load() else { return };
    game.run_menu_boot();
    game.hold_for_menu(true);
    assert!(!game.paused, "the main screen does not freeze the world");
    game.tick(&TickInput::default());
    let first = game.view().expect("the flyover gives the view").transform.origin;
    let mut last = first;
    for _ in 0..600 {
        game.tick(&TickInput::default());
        let v = game.view().unwrap().transform;
        let ground = game.ground_height(v.origin.x as f64, v.origin.z as f64) as f32;
        assert!(v.origin.y > ground, "the camera stays above the ground");
        assert!((v.origin - last).length() < 1.0, "no jumps between ticks");
        last = v.origin;
    }
    assert!((last - first).length() > 20.0, "ten seconds of flying covers ground");
    game.run_key("start");
    assert_eq!(game.systems.run_screen, Screen::Opponents);
    game.tick(&TickInput::default());
    let v = game.view().unwrap().transform.origin;
    assert!((v - last).length() < 1.0, "the rally pick carries on the same flight");
}

#[test]
fn the_car_behind_the_main_menu_stands_along_the_road_whichever_way_it_faced_before() {
    let Some(mut game) = load() else { return };
    let terrain = game.streamer.as_ref().unwrap().terrain.clone();
    let roads = &terrain.bake.roads;
    let mut spots = std::collections::HashSet::new();
    for seed in 0..24 {
        game.place_car_at(0.0, 0.0, seed as f32 * 0.7);
        game.systems.run_seed = Some(seed);
        (game.systems.run_booted, game.systems.run_scenic) = (false, None);
        game.run_menu_boot();
        let car = game.car.vehicle.transform;
        let (at, forward) = (car.origin, car.basis.column(2));
        let i = roads.nearest_sample(at.x as f64, at.z as f64);
        let road = [roads.sx[i + 1] - roads.sx[i], roads.sz[i + 1] - roads.sz[i]];
        let along = (forward.x * road[0] + forward.z * road[1]).abs() / road[0].hypot(road[1]);
        assert!(along > 0.99, "at {:.0}, {:.0} the car is turned {:.0} degrees from the road", at.x, at.z, along.acos().to_degrees());
        spots.insert([at.x as i32, at.z as i32]);
    }
    assert!(spots.len() > 1, "more than one start or finish was tried");
}

#[test]
fn only_a_menu_over_a_stage_freezes_the_world() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.hold_for_menu(true);
    assert!((game.menu_up, game.paused) == (true, false), "the roadmap takes the input but the world moves");
    game.run_key("go");
    game.run_key("go");
    game.hold_for_menu(false);
    assert!(!game.menu_up && !game.paused);
    game.hold_for_menu(true);
    assert!(game.paused, "the pause menu on a stage freezes it");
}

#[test]
fn behind_a_menu_the_car_stays_braked_and_takes_no_damage() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.hold_for_menu(true);
    let (start, hp) = (game.car.vehicle.transform.origin, game.car.damage.hp);
    let gas = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[0]);
    for _ in 0..180 {
        game.tick(&gas);
    }
    let moved = game.car.vehicle.transform.origin - start;
    assert!((moved.x.hypot(moved.z)) < 0.5, "held on the brakes, whatever is pressed: moved {moved:?}");
    game.car.vehicle.linear_velocity = gdcompat::Vec3::new(0.0, -30.0, 0.0);
    for _ in 0..30 {
        game.tick(&gas);
    }
    assert_eq!(game.car.damage.hp, hp, "no damage behind a menu");
}

#[test]
fn the_performance_benchmark_is_a_long_varied_real_stage_that_is_built_once() {
    let Some(game) = load() else { return };
    let b = game.perf_benchmark();
    let length: f32 = b.line.windows(2).map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1])).sum();
    assert!(length > 3000.0, "a long stage, not the built-in route");
    assert!(game::world_systems::run::perf::variety(&b.line) > 0, "every radius class has corners");
    assert!(std::ptr::eq(b, game.perf_benchmark()), "built once and kept");
    let car = game.catalogue_ids()[0].clone();
    assert!(game.perf_of_car(&car).is_some());
}

#[test]
fn a_cars_score_is_the_same_whether_it_is_first_worked_out_in_snow_or_not() {
    let (Some(dry), Some(mut snowy)) = (load(), load()) else { return };
    snowy.set_world_snow(true);
    let car = dry.catalogue_ids()[0].clone();
    assert_eq!(snowy.perf_of_car(&car), dry.perf_of_car(&car));
    assert_eq!(snowy.perf_benchmark().local, dry.perf_benchmark().local, "no ice patches on the benchmark route");
}

#[test]
fn a_cars_performance_index_follows_the_parts_fitted_to_it_and_back() {
    let Some(mut g) = load() else { return };
    let car = g.catalogue_ids()[0].clone();
    g.profile.cars = vec![serde_json::json!(car)];
    g.profile.money = i64::MAX / 4;
    let stock = g.perf_of_car(&car);
    assert!(g.buy_part(&car, "turbo"));
    let fitted = g.perf_of_car(&car);
    assert!(fitted > stock);
    assert!(g.toggle_part(&car, "turbo"));
    assert_eq!(g.perf_of_car(&car), stock);
    assert!(g.toggle_part(&car, "turbo"));
    assert_eq!(g.perf_of_car(&car), fitted);
}

#[test]
fn a_map_teleport_faces_along_the_road_it_lands_on() {
    let Some(mut game) = load() else { return };
    let bake = game.streamer.as_ref().unwrap().terrain.bake.clone();
    let n = bake.raw.sx.len();
    let i = (1..n - 2).find(|&i| {
        let (dx, dz) = (bake.raw.sx[i + 1] - bake.raw.sx[i], bake.raw.sz[i + 1] - bake.raw.sz[i]);
        (dx * dx + dz * dz).sqrt() > 5.0 && dx.abs() < dz.abs()
    }).unwrap();
    let at = [bake.raw.sx[i], bake.raw.sz[i]];
    let near = bake.nearest_sample(at[0] as f64, at[1] as f64);
    let (a, b) = if near + 1 < n { (near, near + 1) } else { (near - 1, near) };
    let (dx, dz) = (bake.raw.sx[b] - bake.raw.sx[a], bake.raw.sz[b] - bake.raw.sz[a]);
    let len = (dx * dx + dz * dz).sqrt();
    let facing_x = Basis::from_columns(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(-1.0, 0.0, 0.0));
    let o = game.car.vehicle.transform.origin;
    game.car.reset_to(&mut game.world, Transform3D::new(facing_x, o));
    game.teleport_to(at);
    let fwd = -game.car.vehicle.transform.basis.column(2);
    let along = ((fwd.x * dx + fwd.z * dz) / len).abs();
    assert!(along > 0.98, "the car faces along the road it was teleported onto: {fwd:?} vs {dx},{dz}");
    let p = game.car.vehicle.transform.origin;
    let near = bake.nearest_sample(p.x as f64, p.z as f64);
    let dist = (bake.raw.sx[near] - p.x).hypot(bake.raw.sz[near] - p.z);
    assert!(dist < 5.0, "the car is on the road near the target: {dist} m off");
}

#[test]
fn rally_one_only_picks_mostly_downhill_stages() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents()[0].clone();
    for attempt in 0..8 {
        assert!(game.run_start(&car, &opponent), "a stage fits on the level's roads");
        let line = game.systems.run().unwrap().stage.as_ref().unwrap().line.clone();
        let terrain = game.streamer.as_ref().unwrap().terrain.clone();
        let (mut down, mut total) = (0.0, 0.0);
        for w in line.windows(2) {
            let h = |p: [f32; 2]| terrain.bake.height(p[0] as f64, p[1] as f64);
            let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) as f64;
            total += d;
            if h(w[1]) < h(w[0]) {
                down += d;
            }
        }
        assert!(down > total * 0.5, "attempt {attempt}: only {:.0}% of the stage goes down", down / total * 100.0);
    }
}

#[test]
fn whatever_rallies_you_win_in_whatever_order_you_are_never_stuck() {
    let Some(mut g) = load_car(0, false) else { return };
    let starter = g.authored.get("level_car_id").and_then(config::Value::as_str).unwrap().to_string();
    g.profile.cars = vec![json!(starter)];
    g.run_menu_boot();
    let opponents = g.opponents();
    assert!(opponents.len() < 20, "the search is over subsets of the prizes");
    let ranges: Vec<[i64; 2]> = opponents.iter().map(|id| g.entry_range(id).unwrap()).collect();
    let entered = |car: &str| {
        let parts = game::fitting::shop_parts(&g.catalogue, car);
        let pairs = parts.iter().enumerate().flat_map(|(i, a)| parts[i + 1..].iter().map(move |b| vec![a.clone(), b.clone()]));
        let sets = [vec![]].into_iter().chain(parts.iter().map(|p| vec![p.clone()])).chain(pairs);
        let scores: Vec<i64> = sets.filter(|s| s.len() < 2 || game::fitting::part_type(&s[0]) != game::fitting::part_type(&s[1])).map(|s| g.perf_of(&game::fitting::record(car, &s.into_iter().map(|p| (p, 1)).collect::<Vec<_>>())).unwrap()).collect();
        ranges.iter().enumerate().filter(|(_, [min, max])| scores.iter().any(|pi| (min..=max).contains(&pi))).fold(0u32, |all, (i, _)| all | 1 << i)
    };
    let (first, by_prize) = (entered(&starter), opponents.iter().map(|id| entered(id)).collect::<Vec<_>>());
    assert!(g.can_enter(&starter, &opponents[0]), "the starter car needs no parts for the first rally");
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![0u32];
    while let Some(won) = stack.pop() {
        if !seen.insert(won) {
            continue;
        }
        let owned: Vec<usize> = (0..opponents.len()).filter(|i| won >> i & 1 == 1).collect();
        let next = owned.iter().fold(first, |all, &i| all | by_prize[i]) & !won;
        assert!(next != 0 || owned.len() == opponents.len(), "stuck owning {:?} after starting on {starter}", owned.iter().map(|&i| &opponents[i]).collect::<Vec<_>>());
        stack.extend((0..opponents.len()).filter(|i| next >> i & 1 == 1).map(|i| won | 1 << i));
    }
}

#[test]
#[ignore]
fn measure_perf() {
    use game::world_systems::run::{game::stock_car, perf};
    let Some(mut g) = load_car(0, false) else { return };
    g.run_menu_boot();
    let lvl = g.config.f64("run_level_max") as i64;
    eprintln!("MEASURE car, stock time_s, stock PI, maxed PI, pay, entry range, part prices");
    for id in g.catalogue_ids() {
        let time_s = perf::time_s(&stock_car(&g.catalogue, &g.authored, &g.config, &id, "").unwrap(), g.perf_benchmark());
        let (kits, plain): (Vec<_>, Vec<_>) = game::fitting::shop_items(&g.catalogue, &id).into_iter().partition(|p| game::fitting::part_type(p) == "drivetrain");
        let base: Vec<(String, i64)> = plain.iter().map(|p| (p.clone(), game::fitting::max_level(&g.catalogue, p, lvl))).collect();
        let kitted = kits.iter().map(|k| base.iter().cloned().chain([(k.clone(), 2)]).collect::<Vec<_>>());
        let score = |parts: &[(String, i64)]| g.perf_of(&game::fitting::record(&id, parts)).unwrap();
        let maxed = kitted.map(|parts| score(&parts)).chain([score(&base)]).max().unwrap();
        let prices: Vec<String> = plain.iter().chain(&kits).map(|p| format!("{p}={}", g.part_price(&id, p))).collect();
        eprintln!("MEASURE {id}, {time_s:.2}, {}, {maxed}, {:.3}, {:?}, {}", score(&[]), g.opponent_pay_mult(&id), g.entry_range(&id), prices.join(" "));
    }
}

#[test]
fn a_rally_card_shows_what_the_run_then_pays() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.config.set("run_money_pi_reference", config::Value::Float(0.0)).unwrap();
    game.run_menu_boot();
    game.run_key("start");
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    let shown = game.run_page().unwrap().entries.into_iter().find(|e| e.key == format!("opp:{opponent}")).unwrap().pay;
    assert!(game.run_start(&car, &opponent));
    let run = game.systems.run().unwrap();
    assert_eq!(shown, game::world_systems::run::game::stage_pay_text(&run.params, run.pay_mult));
}

#[test]
fn a_part_priced_before_the_menu_boots_uses_the_real_benchmark_route() {
    let Some(g) = load_car(0, false) else { return };
    let id = g.catalogue_ids()[0].clone();
    let part = game::fitting::shop_parts(&g.catalogue, &id)[0].clone();
    g.part_price(&id, &part);
    assert_ne!(g.perf_benchmark().line, game::world_systems::run::perf::fallback().line);
}

#[test]
fn rallies_are_listed_from_the_lowest_performance_index_to_the_highest() {
    let Some(g) = load_car(0, false) else { return };
    let scores: Vec<i64> = g.opponents().iter().map(|id| g.perf_of(&game::fitting::record(id, &[])).unwrap()).collect();
    assert!(scores.windows(2).all(|w| w[0] <= w[1]), "{scores:?}");
}

#[test]
#[ignore]
fn compare_two_cars() {
    let Some(g) = load_car(0, false) else { return };
    let r = |id: &str| game::fitting::record(id, &[]);
    for s in game::world_systems::run::compare::sheet(&g, &r("charger"), &r("viper")) {
        println!("{:16} charger {:>10}  viper {:>10}", s.name, s.before, s.after);
    }
    for id in ["charger", "viper"] {
        let car = game::world_systems::run::game::stock_car(&g.catalogue, &g.authored, &g.config, id, "").unwrap();
        println!("{id}: mass {} power {} grip {} driven {} loadsens {} shift {} top {}", car.mass_kg, car.power_w, car.grip, car.driven, car.load_sens, car.shift_s, car.top_mps);
        for v in [2, 5, 10, 15, 20, 25, 30, 40] {
            let p = car.pull[v];
            println!("  v={v} gear {} force {:.0} tyre_push {:.0}", p.gear, p.force_n, car.tyre_accel(v as f64, 1.0) * car.mass_kg * car.driven);
        }
    }
}

#[test]
#[ignore]
fn measure_engine_swaps() {
    let Some(mut g) = load_car(0, false) else { return };
    g.run_menu_boot();
    let ids = g.catalogue_ids();
    for car in &ids {
        let score = |parts: &[(String, i64)]| g.perf_of(&game::fitting::record(car, parts)).unwrap();
        let swaps: Vec<String> = ids.iter().filter(|d| *d != car).map(|d| format!("{d} {}", score(&[(game::fitting::swap_part(d), 1)]))).collect();
        let parts: Vec<String> = game::fitting::shop_items(&g.catalogue, car).into_iter().filter(|p| p != game::fitting::SWAP).map(|p| format!("{p} {}", score(&[(p.clone(), g.part_level(&p))]))).collect();
        let prices: Vec<String> = game::fitting::shop_items(&g.catalogue, car).iter().map(|p| format!("{p} {}", g.part_price(car, p))).collect();
        eprintln!("MEASURE {car} stock {}\n   swaps: {}\n   parts: {}\n   prices: {}", score(&[]), swaps.join(", "), parts.join(", "), prices.join(", "));
    }
}

#[test]
fn a_car_parked_across_a_ground_tile_edge_stands_still_while_the_menu_camera_flies_elsewhere() {
    let Some(mut game) = load() else { return };
    let terrain = game.streamer.as_ref().unwrap().terrain.clone();
    let chunk_m = terrain.settings.chunk_m;
    let roads = &terrain.bake.roads;
    let across = |x: f64| (x - (x / chunk_m).round() * chunk_m).abs() < 0.2;
    let spot = roads.sx.iter().zip(&roads.sz).map(|(x, z)| [*x as f64, *z as f64]).find(|p| across(p[0])).unwrap();
    game.run_menu_boot();
    game.place_car_on(spot);
    let handbrake = TickInput::pack(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    for _ in 0..120 {
        game.tick(&handbrake);
    }
    let mut heights = Vec::new();
    for _ in 0..120 {
        game.tick(&handbrake);
        heights.push(game.car.vehicle.transform.origin.y);
    }
    let (eye, car) = (game.flyover_view().unwrap().transform.origin, game.car.vehicle.transform.origin);
    assert!((eye.x - car.x).hypot(eye.z - car.z) > 200.0, "the camera flew somewhere else");
    let (low, high) = heights.iter().fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(*y), hi.max(*y)));
    assert!(high - low < 0.02, "the ground under one side came and went: the car rocked by {} m", high - low);
}

#[test]
fn trees_round_the_car_stay_solid_while_the_camera_is_elsewhere() {
    let Some(mut game) = load() else { return };
    game.run_menu_boot();
    for _ in 0..240 {
        game.tick(&TickInput::default());
    }
    let (eye, car) = (game.flyover_view().unwrap().transform.origin, game.car.vehicle.transform.origin);
    assert!((eye.x - car.x).hypot(eye.z - car.z) > 200.0, "the camera flew somewhere else");
    let trees = game.trees.as_ref().unwrap();
    let near = trees.standing_near(car.x, car.z, trees.params.collision_m);
    assert!(!near.is_empty(), "trees line the road");
    for (id, _) in near {
        let [x, y, z] = trees.center(id);
        let hit = game.world.world.cast_ray([x - 1.0, y, z], [x + 1.0, y, z], 1, None);
        assert!(hit.is_some_and(|h| trees.hit(h.body, 0).is_some()), "the car would drive through tree {id}");
    }
}

#[test]
fn a_run_starts_with_the_tuning_its_car_was_given_before() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue_ids()[0].clone();
    game.profile.cars = vec![json!(car)];
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    game::fitting::switch_to(&mut game, &car);
    game::fitting::set_tuning(&mut game, "brake_bias", 0.5);
    assert!(game.run_start(&car, &opponent));
    assert_eq!(game::fitting::tuning_of(&game.catalogue, &game.profile.owned)[1], 0.5);
}

#[test]
fn tuning_the_car_before_or_during_a_stage_moves_the_lines_braking_points() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    game.systems.run_seed = Some(7);
    let mut spec = game.catalogue.cars[0].to_json();
    spec["downforce_front"] = json!(0.0);
    spec["downforce_rear"] = json!(3.0);
    game.catalogue.cars[0] = config::Value::from_json(&spec);
    let limits = |game: &Game| game.systems.run().unwrap().brake_limit.clone();
    assert!(game.run_start(&car, &opponent));
    let untuned = limits(&game);
    game::fitting::set_tuning(&mut game, "aero_balance", -1.0);
    let tuned = limits(&game);
    assert!(tuned.iter().zip(&untuned).all(|(t, u)| t <= u) && tuned != untuned, "less downforce, so brake earlier");
    assert!(game.run_start(&car, &opponent));
    assert_eq!(tuned, limits(&game), "the same as a stage built with that tuning");
}

#[test]
fn each_racing_line_choice_draws_its_own_chevrons() {
    use game::world_systems::run::game::{racing_line, racing_line_chevrons, RacingLine, RACING_LINE_KEY};
    let Some(mut game) = load_races() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    game.systems.run_seed = Some(7);
    assert!(game.run_start(&car, &opponent));
    let mut drawn = |saved: serde_json::Value, speed: f32| -> Vec<f32> {
        game.profile.set_setting(RACING_LINE_KEY, saved, 0.0);
        game.car.vehicle.linear_velocity.x = speed;
        racing_line_chevrons(&game).iter().map(|c| c.brake).collect()
    };
    let full = drawn(json!(RacingLine::Full as i64), 25.0);
    let red = full.iter().filter(|b| **b > 0.0).count();
    assert!(red > 0 && red < full.len(), "{red} of {} warn", full.len());
    assert_eq!(drawn(json!(RacingLine::Braking as i64), 25.0), full.iter().copied().filter(|b| *b > 0.0).collect::<Vec<_>>());
    assert_eq!(drawn(json!(RacingLine::Line as i64), 25.0), vec![0.0; full.len()]);
    assert!(drawn(json!(RacingLine::Off as i64), 25.0).is_empty());
    for (saved, choice) in [(json!(true), RacingLine::Full), (json!(false), RacingLine::Off), (json!("?"), RacingLine::Full)] {
        game.profile.set_setting(RACING_LINE_KEY, saved, 0.0);
        assert_eq!(racing_line(&game), choice);
    }
}

#[test]
fn the_racing_line_warns_by_brake_bias_and_by_where_the_car_really_is() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    game.systems.run_seed = Some(7);
    assert!(game.run_start(&car, &opponent));

    let balance = |game: &Game| game.systems.run().unwrap().cue_car.as_ref().unwrap().balance.unwrap();
    let neutral = balance(&game);
    assert!(neutral.dive > 0.0 && neutral.dive < 1.0, "braking presses the nose down: {}", neutral.dive);
    let limits = game.systems.run().unwrap().brake_limit.clone();
    game::fitting::set_tuning(&mut game, "brake_bias", -1.0);
    assert!(balance(&game).front.brakes < neutral.front.brakes);
    assert_ne!(limits, game.systems.run().unwrap().brake_limit);

    let line = game.systems.run().unwrap().shown_line.clone();
    let (a, b) = (line[0], line[1]);
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    let (dx, dz) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
    game.config.set_num("grass_grip", 0.05).unwrap();
    let mut warned = |off: f32| -> f32 {
        let v = &mut game.car.vehicle;
        (v.transform.origin.x, v.transform.origin.z) = (a[0] - dz * off, a[1] + dx * off);
        (v.linear_velocity.x, v.linear_velocity.z) = (dx * 20.0, dz * 20.0);
        game::world_systems::run::game::racing_line_chevrons(&game).iter().map(|c| c.brake).sum()
    };
    let on_line = warned(0.0);
    assert!(warned(9.0) > on_line && warned(-9.0) > on_line, "off on slippery grass, it says brake sooner");
}

#[test]
fn people_knocked_down_near_the_start_stand_again_when_the_stage_is_restarted() {
    let Some(mut game) = load_races() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.run_key("go");
    game.run_key("go");
    let fallen = |g: &Game| g.spectators.as_ref().unwrap().fallen(&g.world).len();
    let standing = |g: &Game| g.spectators.as_ref().unwrap().figures(&|_, _| 0.0);
    for _ in 0..480 {
        game.tick(&TickInput::default());
    }
    assert_eq!(game.systems.run().unwrap().phase, Phase::Driving);
    let start = game.car.vehicle.transform.origin;
    let near = |p: &[f32; 3]| (p[0] - start.x).hypot(p[2] - start.z);
    let someone = standing(&game).into_iter().map(|f| f.pos).min_by(|a, b| near(a).total_cmp(&near(b))).expect("a crowd lines the start");
    game.place_car_on([someone[0] as f64, someone[2] as f64]);
    game.audio = game::audio::Audio::new(&game.config, 0, false, false);
    game.tick(&TickInput::default());
    assert!(fallen(&game) > 0, "the car lands among the crowd");
    game.update_engine_audio(None);
    let person = game::audio::sounds::shot("knock_person").unwrap().parts;
    let thuds = game.audio.take_commands().iter().filter(|c| matches!(c, synth::mix::Command::Shot(s) if s.parts == person)).count();
    assert_eq!(thuds, 1, "one thud however many fall");
    game.run_key(game::world_systems::run::game::RESTART_STAGE);
    assert_eq!(game.systems.run().unwrap().phase, Phase::Countdown);
    assert_eq!(fallen(&game), 0);
    assert!(!standing(&game).is_empty(), "the crowd is there at once, not half a second later");
}

#[test]
fn a_tree_felled_on_a_stage_stands_again_when_the_stage_is_restarted() {
    let Some(mut game) = load_races() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.systems.run_seed = Some(7);
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.run_key("go");
    game.run_key("go");
    for _ in 0..480 {
        game.tick(&TickInput::default());
    }
    assert_eq!(game.systems.run().unwrap().phase, Phase::Driving);
    let at = game.car.vehicle.transform.origin;
    let near = |g: &Game| g.trees.as_ref().unwrap().standing_near(at.x, at.z, 150.0);
    let standing = near(&game);
    let id = standing.first().expect("trees line the start").0;
    game.trees.as_mut().unwrap().fell(&mut game.world, id);
    game.car.felled_trees.push(id);
    game.tick(&TickInput::default());
    assert!(game.felled.is_fallen(id) && near(&game).len() == standing.len() - 1);
    game.run_key(game::world_systems::run::game::RESTART_STAGE);
    assert!(!game.felled.is_fallen(id), "drawn standing");
    assert_eq!(near(&game), standing, "and solid");
}

#[test]
fn the_replay_starts_with_the_trees_and_people_of_the_stage_standing() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.run_key("go");
    game.run_key("go");
    let people_down = |g: &Game| g.spectators.as_ref().unwrap().fallen(&g.world).len();
    let people_up = |g: &Game| g.spectators.as_ref().unwrap().figures(&|_, _| 0.0);
    while game.systems.attempt.tape.frames.is_empty() {
        game.tick(&TickInput::default());
    }
    let start = game.car.vehicle.transform.origin;
    let trees = game.trees.as_ref().unwrap().standing_near(start.x, start.z, 150.0);
    let (on_stage, past_the_line) = (trees[0].0, trees[1].0);
    let fell = |g: &mut Game, id: u32| {
        g.trees.as_mut().unwrap().fell(&mut g.world, id);
        g.car.felled_trees.push(id);
        g.tick(&TickInput::default());
    };
    for _ in 0..20 {
        game.tick(&TickInput::default());
    }
    let felled_at = game.systems.attempt.tape.frames.len();
    fell(&mut game, on_stage);
    let near = |p: &[f32; 3]| (p[0] - start.x).hypot(p[2] - start.z);
    let someone = people_up(&game).into_iter().map(|f| f.pos).min_by(|a, b| near(a).total_cmp(&near(b))).expect("a crowd lines the start");
    game.place_car_on([someone[0] as f64, someone[2] as f64]);
    for _ in 0..10 {
        game.tick(&TickInput::default());
    }
    assert!(people_down(&game) > 0, "the car lands among the crowd");
    let ticks = game.systems.attempt.tape.frames.len();
    game.systems.run_mut().unwrap().phase = Phase::Cleared;
    fell(&mut game, past_the_line);
    let lying = |g: &Game| [on_stage, past_the_line].map(|id| g.felled.pose(id).map(|t| t.basis.rows));
    let finished = lying(&game);
    assert!(finished.iter().all(Option::is_some));

    assert!(game.start_stage_replay());
    for lap in 0..2 {
        for i in 0..ticks {
            game.tick(&TickInput::default());
            assert_eq!(game.felled.is_fallen(on_stage), i >= felled_at, "lap {lap} tick {i}");
            assert!(!game.felled.is_fallen(past_the_line), "it fell after the replayed part");
            if i == 0 {
                assert_eq!(people_down(&game), 0, "lap {lap}");
                assert!(!people_up(&game).is_empty(), "lap {lap}: the crowd is there at once");
            }
        }
    }
    let rev = game.felled.rev();
    game.stop_stage_replay();
    assert_eq!(lying(&game), finished, "the trees lie as they did at the finish");
    assert_ne!(game.felled.rev(), rev, "and are redrawn");
    assert_eq!(people_down(&game), 0);
    assert!(game.trees.as_ref().unwrap().standing_near(start.x, start.z, 150.0).iter().all(|(id, _)| *id != on_stage), "still not solid");
}

#[test]
fn a_restarted_stage_drives_exactly_like_its_first_try() {
    let Some(mut game) = load_races() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.systems.run_seed = Some(7);
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.run_key("go");
    game.run_key("go");
    let gas = TickInput::pack(&[1.0, 0.0, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[0]);
    let attempt = |game: &mut Game| {
        (0..480)
            .map(|_| {
                game.tick(&gas);
                let run = game.systems.run().unwrap();
                let (body, damage, engine) = (game.world.world.body_state(game.car.id), &game.car.damage, &game.car.drivetrain.engine);
                let people = game.spectators.as_ref().unwrap();
                format!(
                    "phase {:?} pay {:?} message {}\nbody {body:?}\nhp {} heat {} dampers {:?} toe {:?}\nrpm {}\ncamera {:?}\npeople {} down {}\ntrees {} taped {}",
                    run.phase,
                    run.pay,
                    game.systems.stunts.message().is_some(),
                    damage.hp,
                    damage.engine_temp,
                    damage.damper_wear,
                    damage.wheel_toe,
                    engine.rpm(),
                    game.chase.as_ref().unwrap().transform,
                    people.figures(&|_, _| 0.0).len(),
                    people.fallen(&game.world).len(),
                    game.trees.as_ref().unwrap().standing_near(body[0], body[2], 150.0).len(),
                    game.systems.attempt.tape.frames.len()
                )
            })
            .collect::<Vec<_>>()
    };
    let first = attempt(&mut game);
    assert_eq!(game.systems.run().unwrap().phase, Phase::Driving, "the first try gets past the countdown");
    let at = game.car.vehicle.transform.origin;
    let id = game.trees.as_ref().unwrap().standing_near(at.x, at.z, 150.0)[0].0;
    game.trees.as_mut().unwrap().fell(&mut game.world, id);
    game.car.felled_trees.push(id);
    game.systems.stunts.earned += 500;
    game.car.damage.wheel_toe = [0.02; 4];
    game.car.damage.hp *= 0.5;
    game.car.damage.engine_temp = 50.0;
    game.car.damage.damper_wear = [0.2; 4];
    game.tick(&gas);
    game.run_key(game::world_systems::run::game::RESTART_STAGE);
    let again = attempt(&mut game);
    for (i, (a, b)) in first.iter().zip(&again).enumerate() {
        assert!(a == b, "tick {i}\nfirst:\n{a}\nagain:\n{b}");
    }
}

#[test]
fn stunt_money_from_a_try_that_did_not_clear_the_stage_is_in_what_the_run_earned() {
    let Some(mut game) = load_races() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.run_key("go");
    game.run_key("go");
    let drive = |game: &mut Game| {
        for _ in 0..60 * 20 {
            if game.run_driving() {
                break;
            }
            game.tick(&Default::default());
        }
        assert!(game.run_driving());
    };
    drive(&mut game);
    game.systems.stunts.earned += 500;
    game.run_key(game::world_systems::run::game::RESTART_STAGE);
    assert_eq!(game.systems.run().unwrap().earned, 500, "after a restart");
    drive(&mut game);
    game.systems.stunts.earned += 40;
    game.run_quit();
    assert_eq!(game.systems.run().unwrap().earned, 540, "after quitting mid-stage");
    assert_eq!(game.run_stats().earned, 540);
}

#[test]
fn nobody_beside_the_road_has_their_place_inside_a_building() {
    let Some(mut game) = load() else { return };
    let mut crowds = game.spectators.take().unwrap();
    let bake = &game.streamer.as_ref().unwrap().terrain.bake;
    let buildings = &game.level.as_ref().unwrap().building_footprints;
    let indoors = |p: &game::crowd::V2| {
        buildings.iter().any(|b| {
            let (dx, dz) = (p.x - b.centre[0], p.y - b.centre[1]);
            let [c, s] = b.length_dir;
            (dx * c + dz * s).abs() < b.half_length_width[0] && (dz * c - dx * s).abs() < b.half_length_width[1]
        })
    };
    let mut pose = game::spectators::CarPose::of(&game.car, game.half_length, game.half_width);
    for (i, d) in crowds.defs.clone().into_iter().enumerate() {
        pose.origin = Vec3::new(d.x as f32, 0.0, d.z as f32);
        crowds.restart(&pose, &game.config, bake, &mut game.world);
        let Some(live) = crowds.group(i) else { continue };
        let inside: Vec<_> = live.group.home.iter().filter(|h| indoors(h)).collect();
        assert!(inside.is_empty(), "group {i}: {inside:?}");
    }
}

#[test]
fn the_crowds_beside_a_watched_player_react_to_that_players_car() {
    use game::world_systems::run::lobby::{Lobby, Pose};
    let Some(mut game) = load() else { return };
    game.tick(&TickInput::default());
    let away = |g: &Game, d: &game::spectators::GroupDef| {
        let own = g.car.vehicle.transform.origin;
        (d.x - own.x as f64).hypot(d.z - own.z as f64)
    };
    let far_off = 2.0 * game.config.f64("level_spectator_despawn_m");
    let crowd = game.spectators.as_ref().unwrap().defs.iter().position(|d| away(&game, d) > far_off).expect("a crowd far from the player's own car");
    let def = game.spectators.as_ref().unwrap().defs[crowd];
    let watched_at = |g: &mut Game, x: f32, z: f32| {
        let y = g.ground_height(x as f64, z as f64) as f32 + 0.5;
        g.systems.remote_mut().unwrap().insert("b".into(), Default::default());
        g.systems.remote_mut().unwrap().get_mut("b").unwrap().push(Pose { id: "b".into(), t: 5.0, pos: [x, y, z], rot: [0.0, 0.0, 0.0, 1.0], ..Default::default() }, 5.0);
    };
    game.systems.enter_lobby(Lobby::host("ABCD", "me"));
    game.systems.net_now = 5.0;
    watched_at(&mut game, def.x as f32, def.z as f32 + 40.0);
    let out_of_the_stage = |g: &Game| {
        let mut run = Run::new("car", "rival", 1.0, 1, Params::from_config(&g.config));
        run.phase = Phase::Over(Reason::Wrecked);
        run
    };
    game.systems.start_run(out_of_the_stage(&game));
    game.systems.watch("b");
    for _ in 0..60 {
        game.tick(&TickInput::default());
    }
    let someone = game.spectators.as_ref().unwrap().group(crowd).expect("the crowd beside the watched car is there").group.pos[0];
    watched_at(&mut game, someone.x, someone.y);
    game.tick(&TickInput::default());
    let crowds = game.spectators.as_ref().unwrap();
    assert!(!crowds.fallen(&game.world).is_empty(), "the watched car knocks people over");
    game.systems.start_run(out_of_the_stage(&game));
    for _ in 0..60 {
        game.tick(&TickInput::default());
    }
    assert!(game.spectators.as_ref().unwrap().group(crowd).is_none(), "back at the player's own car");
}

#[test]
fn a_ghost_leaving_grip_unused_drives_with_less_of_it_but_keeps_its_pi() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue_ids()[0].clone();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    let mut started_with = |share: f64| {
        game.config.set_num("run_ghost_grip", share).unwrap();
        assert!(game.run_start(&car, &opponent));
        let run = game.systems.run().unwrap();
        (run.ghost_grip, game.boss_pi(run).unwrap())
    };
    let (full, full_pi) = started_with(1.0);
    let (part, part_pi) = started_with(0.8);
    assert!((part / full - 0.8).abs() < 1e-9);
    assert_eq!(part_pi, full_pi);
}

#[test]
fn a_driven_stage_is_added_to_the_speed_log_with_the_players_and_the_simulated_speeds() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let path = std::env::temp_dir().join(format!("tappa-driven-log-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    game.systems.speed_log = Some(path.clone());
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.run_key("go");
    game.run_key("go");
    for _ in 0..300 {
        game.tick(&TickInput::default());
    }
    let line = game.systems.run().unwrap().stage.as_ref().unwrap().line.clone();
    for p in &line {
        if game.systems.run().unwrap().phase != Phase::Driving {
            break;
        }
        game.place_car_on([p[0] as f64, p[1] as f64]);
        let (id, pose) = (game.car.id, game.car.vehicle.transform);
        game.world.world.set_body_state(id, physics::vehicle::arr(pose.origin), physics::vehicle::quat_from_basis(&pose.basis), [12.0, 0.0, 0.0], [0.0; 3]);
        game.tick(&TickInput::default());
    }
    assert_eq!(game.systems.run().unwrap().phase, Phase::Cleared);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let logs: Vec<game::world_systems::run::speed_traps::StageLog> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!((logs.len(), logs[0].car.as_str(), logs[0].stage), (1, car.as_str(), 1));
    let log = &logs[0];
    assert!(log.along_m.len() == line.len() && log.driven_mps.len() == line.len() && log.simulated_mps.iter().all(|v| v.len() == line.len()));
    let driven: Vec<f32> = log.driven_mps.iter().skip(5).flatten().copied().collect();
    assert!(driven.len() > line.len() / 2 && driven.iter().all(|v| (v - 12.0).abs() < 3.0), "{driven:?}");
    assert!(!log.trap_spots(10, 40.0).is_empty(), "a real stage has places for traps");
}

#[test]
fn a_trap_stage_pays_a_ticket_for_each_trap_passed_fast_enough_and_shows_no_time_to_beat() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    let traps = game.systems.run().unwrap().traps.clone().expect("the first stage has traps").traps;
    assert_eq!(traps.len(), game.config.f64("run_traps") as usize);
    assert!(traps.iter().all(|t| t.target_mph > 15), "{traps:?}");
    let asked = |game: &mut Game, k: usize| {
        let at = std::mem::replace(&mut game.systems.run_mut().unwrap().k, k);
        let car = game.trap_car(game.systems.run().unwrap());
        game.systems.run_mut().unwrap().k = at;
        (car.power_w, car.brake_n)
    };
    let bare = game.profile.owned.clone();
    let before = asked(&mut game, 0);
    game.profile.owned = game::fitting::with_part(&bare, "engine", 3);
    assert!(asked(&mut game, 0).0 > before.0, "the limits follow the car you drive");
    game.profile.owned = bare;
    let m = game.run_page().unwrap().roadmap.unwrap();
    assert_eq!(m.traps.iter().map(|t| t.mph).collect::<Vec<_>>(), traps.iter().map(|t| t.target_mph).collect::<Vec<_>>());
    assert!(m.traps.windows(2).all(|w| w[0].along < w[1].along) && m.traps[9].along == 1.0, "{:?}", m.traps);
    game.run_key("go");
    game.run_key("go");
    for _ in 0..300 {
        game.tick(&TickInput::default());
    }
    assert!(game.trap_hud().is_some() && game.pause_model().retries == 0);
    let line = game.systems.run().unwrap().stage.as_ref().unwrap().line.clone();
    let lost = traps[3].sample;
    for (i, p) in line.iter().enumerate() {
        if game.systems.run().unwrap().phase != Phase::Driving {
            break;
        }
        game.place_car_on([p[0] as f64, p[1] as f64]);
        let (id, pose) = (game.car.id, game.car.vehicle.transform);
        let fast = if i.abs_diff(lost) < 6 { 2.0 } else { 90.0 };
        game.world.world.set_body_state(id, physics::vehicle::arr(pose.origin), physics::vehicle::quat_from_basis(&pose.basis), [fast, 0.0, 0.0], [0.0; 3]);
        game.tick(&TickInput::default());
    }
    let run = game.systems.run().unwrap();
    assert_eq!((run.phase, run.tickets), (Phase::Cleared, traps.len() as i64 - 1), "{:?}", run.traps);
    assert_eq!(game.run_page().unwrap().finish.unwrap().tickets, Some([traps.len() as i64 - 1, traps.len() as i64]));
}

#[test]
fn a_faster_car_meets_higher_limits_at_the_same_traps() {
    let Some(mut game) = load() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    game.systems.run_seed = Some(7);
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    let mut course = |downforce: i64, tyres: i64| {
        assert!(game.run_start(&car, &opponent));
        game.profile.owned = game::fitting::with_part(&game.profile.owned.clone(), "tyres", tyres);
        game.profile.owned = game::fitting::with_part(&game.profile.owned.clone(), "downforce", downforce);
        {
            let run = game.systems.run_mut().unwrap();
            (run.k, run.phase) = (0, Phase::Cleared);
        }
        game.systems.run_screen = Screen::Cleared;
        game.run_key("continue");
        game.run_key("continue");
        let run = game.systems.run().unwrap();
        let traps = run.traps.clone().expect("a trap stage").traps;
        (run.stage.as_ref().unwrap().ids.clone(), traps.iter().map(|t| t.sample).collect::<Vec<_>>(), traps.iter().map(|t| t.target_mph as i64).sum::<i64>())
    };
    let slow = course(1, 1);
    let fast = course(3, 3);
    assert_eq!((&slow.0, &slow.1), (&fast.0, &fast.1), "the route and the traps are the same whatever you drive");
    assert!(fast.2 > slow.2, "{} against {}", fast.2, slow.2);
}

#[test]
fn a_boss_stage_races_laps_of_a_loop_at_a_pace_that_never_follows_your_car() {
    let Some(mut game) = load() else { return };
    let _ = game.config.set("run_stages", config::Value::Int(6));
    let _ = game.config.set("run_boss_every", config::Value::Int(3));
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    let mut raced = vec![];
    let mut paces = vec![];
    for k in [2, 5] {
        {
            let run = game.systems.run_mut().unwrap();
            (run.k, run.phase) = (k - 1, Phase::Cleared);
        }
        game.systems.run_screen = Screen::Cleared;
        game.run_key("continue");
        game.run_key("continue");
        let run = game.systems.run().unwrap();
        let stage = run.stage.as_ref().unwrap();
        assert_eq!(run.k, k);
        let (race_s, lap_s) = (run.target_s, run.target_s / run.laps as f64);
        let bosses_before = if k == 2 { 0.0 } else { 1.0 };
        let wanted_s = 60.0 * (game.config.f64("run_boss_race_min") + bosses_before * game.config.f64("run_boss_race_step_min"));
        assert!((race_s - wanted_s).abs() < 0.6 * lap_s, "{} laps in {race_s:.0} s, wanted {wanted_s} s", run.laps);
        let lap = (stage.line.len() - 1) / run.laps;
        assert_eq!(stage.line[0], stage.line[lap], "a lap ends where it starts");
        assert!((1000.0..=3000.0).contains(&(stage.length_m / run.laps as f32)));
        assert!(run.traps.is_none() && run.target_s > 0.0);
        assert_eq!(boards(&game).len(), 1, "one arch marks the start and the finish");
        raced.push(stage.ids[..lap].to_vec());
        paces.push(game.boss_pi(run).unwrap());
        let bare = game.profile.owned.clone();
        game.profile.owned = game::fitting::with_part(&bare, "engine", 3);
        assert_eq!(game.boss_pi(game.systems.run().unwrap()), paces.last().copied(), "upgrades only ever make it easier");
        game.profile.owned = bare;
    }
    assert_ne!(raced[0], raced[1], "each boss has a loop of its own");
    assert_eq!(paces[1], paces[0], "a rally's boss has one PI");
}

fn started_with_intros() -> Option<Game> {
    let mut game = load()?;
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    game.systems.intros = true;
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    Some(game)
}

#[test]
fn a_runs_first_trap_stage_opens_on_one_unbroken_flight_past_three_of_its_cameras() {
    let Some(mut game) = started_with_intros() else { return };
    assert_eq!(game.systems.run_screen, Screen::Intro);
    let traps = game.systems.run().unwrap().traps.clone().unwrap().traps;
    let mut last = game.view().unwrap().transform;
    let (mut shown, mut near, mut told) = (Vec::new(), vec![f32::MAX; traps.len()], false);
    for _ in 0..3600 {
        game.tick(&TickInput::default());
        if game.systems.run_screen != Screen::Intro {
            break;
        }
        let card = game.run_page().unwrap().intro.expect("a card over the flight");
        let game::pages::intro::Intro::Traps { trap, mph, deal, .. } = card else { panic!("{card:?}") };
        assert_eq!(mph, traps[trap - 1].target_mph);
        if shown.last() != Some(&trap) {
            shown.push(trap);
        }
        told |= deal;
        let now = game.view().unwrap().transform;
        assert!((now.origin - last.origin).length() < 2.5, "no cuts: {} m in a tick", (now.origin - last.origin).length());
        assert!(now.basis.column(2).dot(last.basis.column(2)) > 0.995, "nor does the aim jump");
        last = now;
        for (t, near) in traps.iter().zip(&mut near) {
            *near = near.min((now.origin.x - t.at[0]).hypot(now.origin.z - t.at[1]));
        }
    }
    assert_eq!(game.systems.run_screen, Screen::Roadmap, "the flight ends by itself");
    assert!(shown.len() == 3 && shown[1] == shown[0] + 1 && shown[2] == shown[1] + 1, "{shown:?}");
    assert!(shown.iter().all(|&n| near[n - 1] < 20.0), "{near:?}");
    assert!(told, "it ends on what the traps are worth");
}

#[test]
fn a_stage_intro_can_be_skipped_and_later_trap_stages_have_none() {
    let Some(mut game) = started_with_intros() else { return };
    game.run_key("go");
    assert_eq!(game.systems.run_screen, Screen::Roadmap);
    {
        let run = game.systems.run_mut().unwrap();
        (run.k, run.phase) = (0, Phase::Cleared);
    }
    game.systems.run_screen = Screen::Cleared;
    game.run_key("continue");
    game.run_key("continue");
    assert_eq!((game.systems.run().unwrap().k, game.systems.run_screen), (1, Screen::Roadmap));
}

#[test]
fn a_boss_stage_opens_on_a_card_of_your_car_against_theirs() {
    let Some(mut game) = started_with_intros() else { return };
    game.run_key("go");
    let _ = game.config.set("run_boss_every", config::Value::Int(1));
    {
        let run = game.systems.run_mut().unwrap();
        run.params.boss_every = 2;
        (run.k, run.phase) = (0, Phase::Cleared);
    }
    game.systems.run_screen = Screen::Cleared;
    game.run_key("continue");
    game.run_key("continue");
    assert_eq!(game.systems.run_screen, Screen::Intro);
    let run = game.systems.run().unwrap();
    let (mine, theirs, pi) = (run.car.clone(), run.opponent.clone(), game.boss_pi(run).unwrap());
    let card = game.run_page().unwrap().intro.unwrap();
    let game::pages::intro::Intro::Versus { you, boss, .. } = card else { panic!("{card:?}") };
    assert_eq!((you.car, boss.car, boss.pi), (mine, theirs, pi.round() as i64));
    for _ in 0..1200 {
        game.tick(&TickInput::default());
    }
    assert_eq!(game.systems.run_screen, Screen::Intro, "the card waits to be read");
    game.run_key("go");
    assert_eq!(game.systems.run_screen, Screen::Roadmap);
}

#[test]
fn a_boss_drives_off_before_your_car_rolls_up_to_the_line_and_the_countdown_starts() {
    let Some(mut game) = load_races() else { return };
    let car = game.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game.profile.cars = vec![json!(car)];
    game.run_menu_boot();
    let opponent = game.opponents().into_iter().find(|o| game.opponent_open(o)).unwrap();
    assert!(game.run_start(&car, &opponent));
    game.run_key("go");
    game.run_key("go");
    let line_up = game.systems.run().unwrap().ghost_line[0];
    let from_line = |g: &Game| (g.car.vehicle.transform.origin.x - line_up[0]).hypot(g.car.vehicle.transform.origin.z - line_up[1]);
    let boss_from_line = |g: &Game| {
        let at = game::world_systems::run::game::ghost_motion(g).unwrap().1.at;
        (at[0] - line_up[0]).hypot(at[1] - line_up[1])
    };
    let behind = from_line(&game);
    assert!(behind > 3.0 && game.systems.run().unwrap().launching(), "{behind}");
    let (mut ticks, mut braked, mut fastest) = (0, false, 0.0f32);
    while game.systems.run().unwrap().launching() {
        game.tick(&TickInput::default());
        braked |= game.car.brake_lamp > 0.0;
        assert!(game.car.drivetrain.engine.gear >= 0, "rolling up never selects reverse");
        fastest = fastest.max(game.car.vehicle.linear_velocity.length());
        ticks += 1;
        assert!(ticks < 900, "the countdown comes");
    }
    assert!(fastest > 2.0 && braked, "driven up and braked to a stop, not carried: {fastest} m/s, braked {braked}");
    assert!(boss_from_line(&game) > 8.0, "the boss has gone: {}", boss_from_line(&game));
    assert!(from_line(&game) < 0.8, "your car rolled up to the line: {}", from_line(&game));
    while game.systems.run().unwrap().phase == Phase::Countdown {
        game.tick(&TickInput::default());
    }
    let run = game.systems.run().unwrap();
    assert!(run.elapsed_s < 0.1 && from_line(&game) < 0.8);
    assert!(game.car.drivetrain.engine.gear >= 0, "nor is it in reverse at the green light");
    assert!(boss_from_line(&game) > 30.0, "a head start: {}", boss_from_line(&game));
    assert!(run.delta_s() > 3.0, "you start behind: {}", run.delta_s());
    assert!((run.ghost_time_at(run.target_s) - run.target_s).abs() < 1e-6, "the boss still crosses the line on the time to beat");
}

#[test]
fn a_boss_car_is_solid_far_off_and_see_through_up_close() {
    let alpha = |d: f64| game::world_systems::run::game::ghost_alpha(d, 5.0, 25.0, 0.2);
    assert_eq!((alpha(0.0), alpha(5.0), alpha(25.0), alpha(300.0)), (0.2, 0.2, 1.0, 1.0));
    assert!(alpha(10.0) > 0.2 && alpha(20.0) > alpha(10.0) && alpha(20.0) < 1.0);
}
