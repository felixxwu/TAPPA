//! The rally-run screens and money flow on a game with no level: what each screen offers and what its cards do.

use game::world_systems::run::game::Screen;
use game::world_systems::run::{stage::Stage, Params, Phase, Run, REPAIR};
use game::{Game, TickInput};
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GodotWorld;
use physics::Shape;
use serde_json::{json, Value};

fn game() -> Option<Game> {
    let template: Value = serde_json::from_slice(&std::fs::read(parity::reference("car_setup.json")?).unwrap()).unwrap();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GodotWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    Some(Game::new(gw, car))
}

fn keys(g: &Game) -> Vec<String> {
    g.run_page().map(|p| p.entries.iter().map(|e| e.key.clone()).collect()).unwrap_or_default()
}

fn straight() -> Stage {
    let line: Vec<[f32; 2]> = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
    Stage { ids: (0..11).collect(), length_m: 100.0, line, exits: vec![] }
}

fn cleared_run(g: &mut Game, car: &str) {
    let mut run = Run::new(1, car, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..11).map(f64::from).collect());
    run.phase = Phase::Cleared;
    run.xp_from = g.run_xp();
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Cleared;
}

#[test]
fn the_main_screen_leads_to_the_car_pick_shop_and_stats_and_back() {
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    assert_eq!(g.systems.run_screen, Screen::Main);
    for (key, screen) in [("start", Screen::Classes), ("shop", Screen::Shop), ("stats", Screen::Stats)] {
        assert!(keys(&g).contains(&key.to_string()));
        g.run_key(key);
        assert_eq!(g.systems.run_screen, screen);
        g.run_key("back");
        assert_eq!(g.systems.run_screen, Screen::Main);
    }
}

#[test]
fn the_car_pick_lists_exactly_the_owned_cars_and_the_shop_marks_them_owned() {
    let Some(mut g) = game() else { return };
    let all: Vec<String> = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    g.profile.cars = vec![json!(all[0])];
    g.run_menu_boot();
    g.run_key("start");
    g.run_key(&format!("class:{}", g.car_class(&all[0])));
    assert_eq!(keys(&g), vec![format!("car:{}", all[0])]);
    g.run_key("back");
    g.run_key("back");
    g.run_key("shop");
    let shop = keys(&g);
    assert_eq!(shop.len(), all.len(), "the shop lists every car");
    let page = g.run_page().unwrap();
    let mine = page.entries.iter().find(|e| e.key == format!("buy:{}", all[0])).unwrap();
    assert_eq!(mine.extra, "Owned");
}

#[test]
fn the_shop_lists_cars_by_class() {
    let Some(mut g) = game() else { return };
    g.profile.cars = vec![];
    g.run_menu_boot();
    g.run_key("shop");
    let classes: Vec<i64> = keys(&g).iter().filter_map(|k| k.strip_prefix("buy:")).map(|id| g.car_class(id)).collect();
    assert!(classes.windows(2).all(|w| w[0] <= w[1]), "{classes:?}");
}

#[test]
fn buying_a_car_takes_its_price_and_needs_the_money() {
    let Some(mut g) = game() else { return };
    let all: Vec<String> = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    g.profile.cars = vec![json!(all[0])];
    g.profile.money = 0;
    g.run_menu_boot();
    g.run_key("shop");
    let page = g.run_page().unwrap();
    let e = page.entries.iter().find(|e| e.greyed).expect("a car costs something with no money");
    let (key, id) = (e.key.clone(), e.key.trim_start_matches("buy:").to_string());
    g.run_key(&key);
    assert!(!g.profile.cars.contains(&json!(id)), "no money, no car");
    g.profile.money = i64::MAX / 4;
    g.add_xp(1_000_000_000);
    g.profile.set_setting("run_class_unlocked", json!(99), 0.0);
    g.run_key(&key);
    assert!(g.profile.cars.contains(&json!(id)));
    assert!(g.profile.money < i64::MAX / 4);
    g.run_key(&key);
    assert_eq!(g.profile.cars.iter().filter(|c| **c == json!(id)).count(), 1, "a car is bought once");
}

#[test]
fn a_cleared_stage_goes_to_the_draft_with_repair_last_and_repair_heals() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Draft);
    assert_eq!(keys(&g).last().map(String::as_str), Some(REPAIR));
    g.car.damage.hp = 1.0;
    g.car.damage.engine_temp = 100.0;
    g.run_key(REPAIR);
    assert_eq!(g.car.damage.hp, g.car.damage.max_hp, "Repair mends the car fully");
    assert_eq!(g.car.damage.engine_temp, 0.0, "and cools the engine");
}

#[test]
fn a_part_card_fits_the_part_and_a_second_copy_makes_it_stronger() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    g.profile.owned["parts"] = json!([]);
    let pool: Vec<String> = game::fitting::parts_for(&g.catalogue, &car).iter().filter_map(|p| p["id"].as_str().map(String::from)).filter(|id| !id.starts_with("tire:") && !id.starts_with("drivetrain:")).collect();
    let part = pool[0].clone();
    for held in 1..=2 {
        cleared_run(&mut g, &car);
        for _ in 1..held {
            g.systems.run.as_mut().unwrap().taken.push((part.clone(), held - 1));
        }
        g.run_key("continue");
        let run = g.systems.run.as_mut().unwrap();
        run.offer = vec![REPAIR.into(), part.clone()];
        let lost = g.car.damage.max_hp * 0.5;
        g.car.damage.hp = g.car.damage.max_hp - lost;
        g.run_key(&part);
        assert!((g.car.damage.max_hp - g.car.damage.hp - lost).abs() < 1e-6, "an upgrade doesn't mend the car");
        let level = g.profile.owned["parts"].as_array().unwrap().iter().find(|p| p["id"] == part.as_str()).map(|p| p["level"].as_f64().unwrap());
        assert_eq!(level, Some((held - 1) as f64));
    }
}

#[test]
fn quitting_ends_the_run_and_the_result_leads_back_to_the_main_screen() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.systems.run.as_mut().unwrap().phase = Phase::Driving;
    let money = g.profile.money;
    g.run_quit();
    assert_eq!(g.systems.run_screen, Screen::Over);
    assert_eq!(g.profile.money, money, "money already earned stays");
    assert_eq!(keys(&g), vec!["menu".to_string()]);
    g.run_key("menu");
    assert_eq!(g.systems.run_screen, Screen::Main);
    assert!(g.systems.run.is_none());
}

fn wrecked_on_a_stage(g: &mut Game, car: &str, retries: i64) {
    let mut p = Params::from_config(&g.config);
    p.retries = retries;
    let mut run = Run::new(1, car, 3, p);
    run.begin_stage(straight(), (0..11).map(f64::from).collect());
    run.ghost_line = run.stage.as_ref().unwrap().line.clone();
    run.phase = Phase::Driving;
    run.progress = 5;
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Stage;
    g.car.damage.hp = 0.0;
    g.car.damage.wheel_toe = [0.1; 4];
    g.car.damage.engine_temp = 100.0;
    g.systems.wrecked = true;
    g.tick(&TickInput::default());
}

#[test]
fn a_wrecked_stage_with_a_retry_left_is_driven_again_from_the_start_fully_repaired() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let runs = g.run_stats().runs;
    wrecked_on_a_stage(&mut g, &car, 1);
    assert_eq!(g.systems.run_screen, Screen::Failed);
    assert_eq!(keys(&g), vec!["retry".to_string(), "give_up".to_string()]);
    g.run_key("retry");
    assert_eq!(g.systems.run_screen, Screen::Stage);
    let run = g.systems.run.as_ref().unwrap();
    assert_eq!((run.phase, run.progress, run.retries_left), (Phase::Countdown, 0, 0));
    let d = &g.car.damage;
    assert_eq!((d.hp, d.wheel_toe, d.engine_temp), (d.max_hp, [0.0; 4], 0.0), "damage is all mended");
    assert!(!g.systems.wrecked);
    let o = g.car.vehicle.transform.origin;
    assert!(o.x.abs() < 0.5 && o.z.abs() < 0.5, "back on the start, car at {o:?}");
    assert_eq!(g.run_stats().runs, runs, "a retry is the same run");
}

#[test]
fn giving_up_or_running_out_of_retries_ends_the_run() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    wrecked_on_a_stage(&mut g, &car, 1);
    g.run_key("give_up");
    assert_eq!(g.systems.run_screen, Screen::Over);
    assert_eq!(keys(&g), vec!["menu".to_string()]);
    wrecked_on_a_stage(&mut g, &car, 0);
    assert_eq!(g.systems.run_screen, Screen::Over);
}

#[test]
fn a_reset_during_a_stage_goes_back_to_the_last_checkpoint() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let mut p = Params::from_config(&g.config);
    p.checkpoint_m = 30.0;
    let mut run = Run::new(1, &car, 3, p);
    run.begin_stage(straight(), (0..11).map(f64::from).collect());
    run.phase = Phase::Driving;
    run.progress = 8;
    g.systems.run = Some(run);
    g.reset_to_road();
    let o = g.car.vehicle.transform.origin;
    assert!((o.x - 60.0).abs() < 0.5 && o.z.abs() < 0.5, "car at {o:?}");
    assert_eq!(g.systems.run.as_ref().unwrap().progress, 6);
}

#[test]
fn the_skill_tree_spends_a_point_per_tile_each_level_after_the_one_before() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    g.run_menu_boot();
    g.run_key("skills");
    assert_eq!(g.systems.run_screen, Screen::Skills);
    let tree = g.run_page().and_then(|p| p.skills).expect("the skill tree's map");
    let line = tree.branches.iter().find(|b| b.nodes.len() > 1).expect("a card with levels").clone();
    let perk = tree.branches.iter().find_map(|b| b.nodes.iter().find(|n| n.key.starts_with("perk:"))).unwrap().key.clone();
    let part = line.nodes[0].key.trim_start_matches("level:").rsplit_once(':').unwrap().0.to_string();
    let (one, two) = (line.nodes[0].key.clone(), line.nodes[1].key.clone());
    let money = g.profile.money;

    assert_eq!(g.skill_points(), 0);
    assert!(!g.run_skill_buy(&one), "no points, nothing bought");
    g.add_xp(1_000_000_000);
    let points = g.skill_points();
    assert!(points >= 3, "levels gained give points");
    assert!(!g.run_skill_buy(&two), "level 2 waits for level 1");
    g.run_key(&one);
    assert_eq!(g.run_part_level(&part), 1);
    assert_eq!(g.skill_points(), points - 1);
    assert!(!g.run_skill_buy(&one), "a level is bought once");
    assert!(g.run_skill_buy(&two));
    assert_eq!(g.run_part_level(&part), 2);
    assert!(g.run_skill_buy(&perk));
    assert!(g.run_has_perk(&perk[5..]));
    assert!(!g.run_skill_buy(&perk), "a perk is bought once");
    assert_eq!(g.skill_points(), points - 3);
    assert_eq!(g.profile.money, money, "the tree costs no money");
    let tree = g.run_page().and_then(|p| p.skills).unwrap();
    let state = |k: &str| tree.branches.iter().flat_map(|b| &b.nodes).find(|n| n.key == k).unwrap().state;
    assert_eq!(state(&one), game::pages::skills::State::Owned);

    g.run_key("back");
    g.profile.owned["parts"] = json!([]);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.systems.run.as_mut().unwrap().offer = vec![REPAIR.into(), part.clone()];
    g.run_key(&part);
    let level = g.profile.owned["parts"].as_array().unwrap().iter().find(|p| p["id"] == part.as_str()).map(|p| p["level"].as_f64().unwrap());
    assert_eq!(level, Some(2.0), "the first card starts at the level bought in the tree");
}

#[test]
fn clearing_a_stage_gives_its_pay_as_xp_and_a_point_per_level() {
    let Some(mut g) = game() else { return };
    let _ = g.config.set("run_level_xp_base", config::Value::Float(1.0));
    let _ = g.config.set("run_level_xp_growth", config::Value::Float(1.0));
    let _ = g.config.set("run_skill_points_per_level", config::Value::Int(2));
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let mut run = Run::new(1, &car, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..11).map(|i| i as f64 * 100.0).collect());
    run.phase = Phase::Driving;
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Stage;
    g.dev_finish_stage();
    for _ in 0..3 {
        g.tick(&TickInput::default());
    }
    // The finish screen comes first, then the stage's replay.
    assert_eq!(g.systems.run_screen, Screen::Finish);
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Replay);
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Cleared);
    let pay = g.systems.run.as_ref().unwrap().pay.total();
    assert!(pay > 0);
    assert_eq!(g.run_xp(), pay);
    // One XP a level here, so every pound is a level.
    assert_eq!(g.run_level().level, 1 + pay);
    assert_eq!(g.skill_points(), 2 * pay);
    let r = g.run_page().and_then(|p| p.results).unwrap();
    let xp = r.xp.unwrap();
    assert_eq!((xp.from, xp.gained), (0, pay));
}

#[test]
fn the_main_screen_offers_quit_game_only_where_the_host_can_close() {
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    assert!(!keys(&g).contains(&"quit_game".to_string()));
    g.run_key("quit_game");
    assert!(!g.systems.quit);
    g.systems.can_quit = true;
    g.run_key("back");
    assert!(keys(&g).contains(&"quit_game".to_string()));
    g.run_key("quit_game");
    assert!(g.systems.quit);
}

#[test]
fn the_main_screen_shows_skill_points_waiting_to_be_spent() {
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    let extra = |g: &Game| g.run_page().unwrap().entries.iter().find(|e| e.key == "skills").unwrap().extra.clone();
    assert!(extra(&g).is_empty());
    g.add_xp(1_000_000_000);
    g.run_key("back");
    assert!(extra(&g).contains(&g.skill_points().to_string()));
}

#[test]
fn free_roam_offers_any_car_and_its_own_pause_rows_and_leaving_gives_the_car_back() {
    use game::world_systems::run::game::roam::{CHANGE_CAR, LEAVE, TELEPORT, UPGRADES};
    let Some(mut g) = game() else { return };
    let all: Vec<String> = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    g.profile.cars = vec![json!(all[0])];
    game::fitting::switch_to(&mut g, &all[0]);
    g.run_menu_boot();
    assert!(keys(&g).contains(&"roam".to_string()));
    assert!(g.pause_model().extras.is_empty() || !g.pause_model().extras.iter().any(|e| e == LEAVE), "the menus' pause has no free-roam rows");
    g.run_key("roam");
    assert!(g.roaming());
    assert_eq!(g.systems.run_screen, Screen::Roam);
    assert!(g.run_page().is_none(), "free roam is driven with no screen up");
    assert_eq!(g.pause_model().extras, [CHANGE_CAR, UPGRADES, TELEPORT, LEAVE].map(String::from).to_vec());
    g.run_key(CHANGE_CAR);
    let offered = keys(&g);
    assert!(all.iter().all(|id| offered.contains(&format!("car:{id}"))), "every catalogue car, owned or not");
    let other = all.iter().find(|id| **id != all[0]).unwrap().clone();
    g.run_key(&format!("car:{other}"));
    assert_eq!(game::fitting::car_id(&g), other);
    assert_eq!(g.systems.run_screen, Screen::Roam);
    g.run_key(LEAVE);
    assert!(!g.roaming());
    assert_eq!(g.systems.run_screen, Screen::Main);
    assert_eq!(game::fitting::car_id(&g), all[0], "the car free roam began with");
}

#[test]
fn free_roam_upgrades_step_a_part_up_its_levels_and_off_and_a_tyre_takes_its_slot() {
    use game::world_systems::run::game::roam::UPGRADES;
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).next().unwrap();
    game::fitting::switch_to(&mut g, &car);
    g.run_menu_boot();
    g.run_key("roam");
    g.run_key(UPGRADES);
    let parts = keys(&g);
    let fitted = |g: &Game| -> Vec<(String, f64)> {
        g.profile.owned["parts"].as_array().into_iter().flatten().filter(|p| p["on"].as_bool().unwrap_or(true)).map(|p| (p["id"].as_str().unwrap().to_string(), p["level"].as_f64().unwrap_or(0.0))).collect()
    };
    let levelled = parts.iter().find_map(|k| k.strip_prefix("part:").filter(|id| !id.starts_with("tire:") && !id.starts_with("drivetrain:") && *id != "nitrous")).unwrap().to_string();
    let top = g.config.f64("run_level_max") as usize;
    for level in 0..top {
        g.run_key(&format!("part:{levelled}"));
        assert_eq!(fitted(&g), vec![(levelled.clone(), level as f64)], "press {}", level + 1);
    }
    g.run_key(&format!("part:{levelled}"));
    assert!(fitted(&g).is_empty(), "past the top level it comes off");
    let tyres: Vec<&str> = parts.iter().filter_map(|k| k.strip_prefix("part:")).filter(|id| id.starts_with("tire:")).collect();
    if tyres.len() >= 2 {
        g.run_key(&format!("part:{}", tyres[0]));
        g.run_key(&format!("part:{}", tyres[1]));
        assert_eq!(fitted(&g).iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), vec![tyres[1]], "one set of tyres at a time");
    }
    g.run_key(&format!("part:{levelled}"));
    g.run_key("clear");
    assert!(fitted(&g).is_empty());
    assert_eq!(g.systems.run_screen, Screen::RoamParts, "the page stays up while fitting");
}

#[test]
fn free_roam_upgrades_swap_in_another_cars_engine_and_take_it_back_out() {
    use game::world_systems::run::game::roam::{CHANGE_CAR, UPGRADES};
    let Some(mut g) = game() else { return };
    let cars: Vec<String> = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    game::fitting::switch_to(&mut g, &cars[0]);
    g.run_menu_boot();
    g.run_key("roam");
    g.run_key(UPGRADES);
    let Some(swap) = keys(&g).into_iter().find(|k| k.starts_with("engine:")) else { return };
    assert_ne!(swap, format!("engine:{}", cars[0]), "no row for the engine already in");
    let stock = g.fitted.to_json();
    g.run_key(&swap);
    assert_eq!(g.profile.owned["engine_from"].as_str(), swap.strip_prefix("engine:"));
    assert_ne!(g.fitted.to_json(), stock, "the swapped engine is on the driven car");
    g.run_key(&swap);
    assert!(g.profile.owned["engine_from"].is_null(), "a second press takes it out");
    g.run_key(&swap);
    g.run_key("clear");
    assert!(g.profile.owned["engine_from"].is_null(), "Take all off takes the engine out too");
    g.run_key(&swap);
    g.run_key("back");
    g.run_key(CHANGE_CAR);
    g.run_key(&format!("car:{}", cars[1]));
    assert!(g.profile.owned["engine_from"].is_null(), "a new car comes with its own engine");
}

#[test]
fn free_roam_teleports_the_car_to_the_picked_spot() {
    use game::world_systems::run::game::roam::{teleport_key, TELEPORT};
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    g.run_key("roam");
    g.run_key(TELEPORT);
    assert_eq!(g.systems.run_screen, Screen::RoamMap);
    assert!(g.run_page().and_then(|p| p.teleport).is_some(), "the page is the map");
    g.run_key(&teleport_key([30.0, -40.0]));
    let p = g.car.vehicle.transform.origin;
    assert!((p.x - 30.0).abs() < 0.5 && (p.z + 40.0).abs() < 0.5, "the car is there: {p:?}");
    assert_eq!(g.systems.run_screen, Screen::Roam);
}

#[test]
fn free_roam_takes_no_damage_and_its_nitrous_never_runs_out() {
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    g.run_key("roam");
    assert!(!g.car.drivetrain.engine.config.has_nitrous(), "free roam starts bare: nitrous only when the player fits it");
    g.run_key(game::world_systems::run::game::roam::UPGRADES);
    g.run_key("part:nitrous");
    g.run_key("back");
    let full = g.car.drivetrain.engine.config.nitrous_tank_seconds;
    assert!(g.car.drivetrain.engine.config.has_nitrous());
    g.car.damage.hp = 0.0;
    g.car.drivetrain.engine.nitrous_charge = 0.0;
    g.tick(&TickInput::default());
    assert_eq!(g.car.damage.hp, g.car.damage.max_hp);
    assert_eq!(g.car.drivetrain.engine.nitrous_charge, full);
    assert!(!g.systems.wrecked);
    g.run_key(game::world_systems::run::game::roam::LEAVE);
    g.car.damage.hp = 1.0;
    g.tick(&TickInput::default());
    assert!(g.car.damage.hp < g.car.damage.max_hp, "outside free roam damage stays");
}

#[test]
fn every_card_on_offer_says_what_it_changes_on_the_car() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let pool: Vec<String> = game::fitting::parts_for(&g.catalogue, &car).iter().filter_map(|p| p["id"].as_str().map(String::from)).filter(|id| !id.starts_with("tire:") && !id.starts_with("drivetrain:")).collect();
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.systems.run.as_mut().unwrap().offer = pool.iter().cloned().chain([REPAIR.to_string()]).collect();
    for e in g.run_page().unwrap().entries {
        assert!(!e.desc.is_empty(), "{} has no line", e.key);
    }
}

#[test]
fn a_change_line_reads_the_difference_between_two_fieldings() {
    let Some(mut g) = game() else { return };
    let _ = g.config.set("run_ceiling_over_best", config::Value::Float(2.0));
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let owned = g.profile.owned.clone();
    let line = |a: &Value, b: &Value| game::fitting::change_line(&g.catalogue, &g.authored, &g.config, a, b);
    assert_eq!(line(&owned, &owned), "", "the same car changes nothing");
    let mut developed = owned.clone();
    developed["develop"] = json!(3);
    let up = line(&owned, &developed);
    assert!(up.starts_with('+') && up.contains(" hp"), "development adds power: {up}");
    let down = line(&developed, &owned);
    assert!(down.starts_with('-') && down.contains(" hp"), "and taking it away loses it: {down}");
}

#[test]
fn a_cleared_stage_develops_the_car_whatever_card_is_taken() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let torque = g.fitted.f64("peak_torque");
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.run_key(REPAIR);
    assert_eq!(g.profile.owned["develop"], json!(1));
    assert!(g.fitted.f64("peak_torque") > torque, "the engine moved towards the class ceiling");
}

#[test]
fn skill_levels_of_a_part_taken_out_move_to_its_replacement_and_refund_the_rest() {
    let Some(mut g) = game() else { return };
    g.profile.set_setting("run_part_levels", json!({"big_turbo": 2, "turbo": 1}), 0.0);
    g.profile.set_setting("run_skill_points", json!(0), 0.0);
    g.profile.owned = json!({"model_id": "x", "tuning": {}, "parts": [{"kind": "part", "id": "big_turbo", "level": 0.0, "on": true}]});
    g.migrate_merged_parts();
    assert_eq!(g.run_part_level("turbo"), 2, "the higher level stays");
    assert_eq!(g.run_part_level("big_turbo"), 0);
    assert_eq!(g.skill_points(), 1, "the other line's points come back");
    assert!(g.profile.owned["parts"].as_array().unwrap().is_empty());
}

#[test]
fn the_ghost_is_at_least_as_quick_on_paper_as_every_car_of_its_class() {
    let Some(g) = game() else { return };
    for spec in &g.catalogue.cars {
        let class = game::convergence::class_of(spec);
        let (_, ghost) = game::world_systems::run::game::reference_car(&g.catalogue, &g.config, class, "");
        let (_, own) = game::world_systems::run::game::sim_car(&g.catalogue, &g.config, spec, "");
        assert!(ghost.power_w / ghost.mass_kg >= own.power_w / own.mass_kg - 1e-6 && ghost.grip >= own.grip - 1e-9, "built from the class ceiling, not one car");
    }
}

#[test]
fn a_second_copy_of_a_card_closes_the_gap_again() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let axis = |id: &str| g.catalogue.parts.get("boosts").and_then(config::Value::as_list).and_then(|l| config::Catalogue::by_id(l, id)).and_then(|b| b.get("axis")).and_then(config::Value::as_str).is_some_and(|x| x != "mass");
    // Not Lightweight: its mass floor (`run_light_min_mass_frac`) can rightly stop a second copy short.
    let Some(part) = game::fitting::parts_for(&g.catalogue, &car).iter().filter_map(|p| p["id"].as_str().map(String::from)).find(|id| axis(id)) else { return };
    let mass = |o: &Value| game::fitting::field(&g.catalogue, &g.authored, &g.config, o).map(|f| (game::convergence::fielded(&f.cfg), f.cfg.f64("nitrous_boost_gain"))).unwrap();
    let bare = game::fitting::without_part(&g.profile.owned, &part);
    let (a, b, c) = (mass(&bare), mass(&game::fitting::with_part(&bare, &part, 0.0, 1)), mass(&game::fitting::with_part(&bare, &part, 1.0, 2)));
    let step = |x: &(game::convergence::Figures, f64), y: &(game::convergence::Figures, f64)| (y.0.w_per_kg - x.0.w_per_kg).abs() + (y.0.grip - x.0.grip).abs() + (y.0.brake_per_kg - x.0.brake_per_kg).abs() + (y.1 - x.1).abs();
    assert!(step(&b, &c) > 0.5 * step(&a, &b), "the second copy is a real step, not a few percent of the first");
}

#[test]
fn the_roadmap_holds_the_countdown_until_the_stage_is_started() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let mut run = Run::new(1, &car, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..11).map(f64::from).collect());
    run.k = 2;
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Roadmap;
    let m = g.run_page().unwrap().roadmap.expect("the roadmap is painted");
    assert_eq!((m.done, m.stages), (2, g.systems.run.as_ref().unwrap().params.stages));
    assert_eq!(keys(&g), vec!["go".to_string()]);
    let left = g.systems.run.as_ref().unwrap().countdown_s;
    for _ in 0..5 {
        g.tick(&TickInput::default());
    }
    assert_eq!(g.systems.run.as_ref().unwrap().countdown_s, left, "no countdown behind the roadmap");
    g.run_key("go");
    assert_eq!(g.systems.run_screen, Screen::Stage);
    g.tick(&TickInput::default());
    assert!(g.systems.run.as_ref().unwrap().countdown_s < left);
}

#[test]
fn a_card_over_repair_with_the_radiator_broken_asks_first() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    let card = keys(&g).into_iter().find(|k| k != REPAIR).expect("a card on offer");
    g.car.damage.cooling_broken = true;
    g.run_key(&card);
    assert_eq!(g.systems.run_screen, Screen::Draft, "nothing is taken yet");
    let spec = g.run_page().unwrap().confirm.expect("the warning is up");
    assert!(spec.actions.iter().any(|a| a.key == "run:repair"));
    g.run_key("run:cancel");
    assert!(g.run_page().unwrap().confirm.is_none(), "back to the draft");
    g.run_key(&card);
    g.run_key("run:take");
    assert_ne!(g.systems.run_screen, Screen::Draft, "the card was taken");
    assert!(g.run_page().map_or(true, |p| p.confirm.is_none()));
}

#[test]
fn a_coin_picked_up_shows_what_it_pays() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let mut run = Run::new(1, &car, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..11).map(f64::from).collect());
    let at = g.car.vehicle.transform.origin;
    run.set_coins(vec![[at.x as f32, at.z as f32]]);
    run.phase = Phase::Driving;
    let pays = run.coin_value();
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Stage;
    g.tick(&TickInput::default());
    assert_eq!(g.systems.run.as_ref().unwrap().coins_got, 1);
    assert_eq!(g.systems.stunts.message(), Some(format!("Coin +\u{a3}{pays}").as_str()));
}

/// A profile with one car of the lowest class, and none of the others.
fn class_one_player(g: &mut Game) -> (Vec<i64>, String) {
    let classes = g.all_classes();
    let low = g.catalogue_ids().into_iter().find(|id| g.car_class(id) == classes[0]).unwrap();
    g.profile.cars = vec![json!(low.clone())];
    g.profile.set_setting("run_class_unlocked", json!(classes[0]), 0.0);
    (classes, low)
}

#[test]
fn a_new_player_can_only_pick_and_buy_in_the_open_class() {
    let Some(mut g) = game() else { return };
    let (classes, low) = class_one_player(&mut g);
    if classes.len() < 2 {
        return;
    }
    g.profile.money = i64::MAX / 4;
    g.run_menu_boot();
    g.run_key("start");
    let page = g.run_page().unwrap();
    let locked: Vec<bool> = page.entries.iter().map(|e| e.greyed).collect();
    assert_eq!(locked.len(), classes.len(), "every class is listed");
    assert!(!locked[0] && locked[1..].iter().all(|&l| l), "only the first is open");
    g.run_key(&format!("class:{}", classes[1]));
    assert_eq!(g.systems.run_screen, Screen::Classes, "a locked class can't be entered");
    g.run_key(&format!("class:{}", classes[0]));
    assert_eq!(keys(&g), vec![format!("car:{low}")]);
    g.run_key("back");
    g.run_key("back");
    g.run_key("shop");
    let higher = g.catalogue_ids().into_iter().find(|id| g.car_class(id) == classes[1]).unwrap();
    g.run_key(&format!("buy:{higher}"));
    assert!(!g.profile.cars.contains(&json!(higher)), "no buying in a locked class");
}

#[test]
fn winning_a_run_opens_the_next_class_and_gifts_its_cheapest_car() {
    let Some(mut g) = game() else { return };
    let (classes, low) = class_one_player(&mut g);
    if classes.len() < 2 {
        return;
    }
    game::fitting::switch_to(&mut g, &low);
    let mut run = Run::new(classes[0], &low, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..11).map(f64::from).collect());
    run.k = run.params.stages - 1;
    run.phase = Phase::Cleared;
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Cleared;
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Victory);
    assert!(g.run_classes().contains(&classes[1]), "the next class is open");
    let gift = g.systems.run_gift.clone().expect("a car is gifted");
    assert_eq!(g.car_class(&gift), classes[1]);
    let cheapest = g.catalogue_ids().into_iter().filter(|id| g.car_class(id) == classes[1]).map(|id| g.car_price(&id)).min().unwrap();
    assert_eq!(g.car_price(&gift), cheapest, "the class's cheapest car");
    assert!(g.profile.cars.contains(&json!(gift)));
    g.run_key("gift");
    assert_eq!(g.systems.run_screen, Screen::Gift);
    assert_eq!(g.run_page().unwrap().gift.map(|x| x.car), Some(gift));
    g.run_key("menu");
    assert_eq!(g.systems.run_screen, Screen::Main);
}

#[test]
fn weather_fades_in_slowly_in_free_roam_and_at_once_on_a_stage() {
    let Some(mut g) = game() else { return };
    let ticks = (g.config.f64("level_weather_fade_s") * 60.0).ceil() as usize;
    g.systems.roam = Some(String::new());
    g.dev_force_weather("storm");
    g.tick_weather();
    assert!(g.weather_fade() < 0.5, "free roam starts the fade");
    for _ in 0..ticks {
        g.tick_weather();
    }
    assert_eq!(g.weather_fade(), 1.0, "and finishes it");
    g.systems.roam = None;
    g.dev_force_weather("fog");
    g.tick_weather();
    assert_eq!(g.weather_fade(), 1.0, "a stage's weather is there at once");
}

#[test]
fn a_card_that_would_change_nothing_is_not_offered() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let is_mass = |id: &str| g.catalogue.parts.get("boosts").and_then(config::Value::as_list).and_then(|l| config::Catalogue::by_id(l, id)).and_then(|b| b.get("axis")).and_then(config::Value::as_str) == Some("mass");
    let Some(part) = game::fitting::parts_for(&g.catalogue, &car).iter().filter_map(|p| p["id"].as_str().map(String::from)).find(|id| is_mass(id)) else { return };
    cleared_run(&mut g, &car);
    assert!(g.run_pool(g.systems.run.as_ref().unwrap()).contains(&part), "offered while it still takes weight off");
    // Enough copies to reach the weight floor: one more takes nothing off.
    let copies = 40;
    g.profile.owned = game::fitting::with_part(&g.profile.owned, &part, (copies - 1) as f64, copies);
    g.systems.run.as_mut().unwrap().taken = vec![(part.clone(), copies)];
    assert!(!g.run_pool(g.systems.run.as_ref().unwrap()).contains(&part));
}

#[test]
fn a_drivetrain_swap_costs_its_weight_without_buying_back_power_or_brakes() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let field = |o: &Value| game::fitting::field(&g.catalogue, &g.authored, &g.config, o).unwrap().cfg;
    let mut developed = g.profile.owned.clone();
    developed["develop"] = json!(3);
    let before = field(&developed);
    let mut seen = 0;
    for kit in game::fitting::parts_for(&g.catalogue, &car).iter().filter_map(|p| p["id"].as_str()).filter(|id| id.starts_with("drivetrain:")) {
        let after = field(&game::fitting::with_part(&developed, kit, 0.0, 1));
        assert!((game::convergence::power_w(&after) - game::convergence::power_w(&before)).abs() < 1.0, "{kit} changes power");
        assert!((after.f64("brake_torque") - before.f64("brake_torque")).abs() < 1e-6, "{kit} changes braking");
        assert!(after.f64("mass") > before.f64("mass") || after.f64("mass") < before.f64("mass"), "{kit} has a weight");
        seen += 1;
    }
    assert!(seen > 0, "the car takes a drivetrain kit");
}

/// Drives `ticks` of a stage on full throttle, returning the car's position and engine speed on each tick.
fn drive_stage(g: &mut Game, ticks: usize) -> Vec<(gdcompat::Vec3, f64)> {
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    // Settled on its wheels first, as on a start line.
    for _ in 0..120 {
        g.tick(&TickInput::default());
    }
    let mut run = Run::new(1, &car, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..11).map(f64::from).collect());
    run.phase = Phase::Driving;
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Stage;
    let throttle = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    (0..ticks)
        .map(|_| {
            g.tick(&throttle);
            (g.car.vehicle.transform.origin, g.car.drivetrain.engine.rpm())
        })
        .collect()
}

#[test]
fn the_replay_drives_the_stage_again_on_a_loop_and_puts_the_car_back_after() {
    let Some(mut g) = game() else { return };
    let driven = drive_stage(&mut g, 120);
    let end = g.car.vehicle.transform.origin;
    assert!((driven[119].0 - driven[0].0).length() > 5.0, "the car went somewhere");
    assert!(g.start_stage_replay());
    assert!(g.view().is_some(), "the director camera is the view");
    // Twice round: the replay follows the drive tick for tick, engine included, and starts again at the end.
    for lap in 0..2 {
        for (i, (at, rpm)) in driven.iter().enumerate() {
            g.tick(&TickInput::default());
            let here = g.car.vehicle.transform.origin;
            assert!((here - *at).length() < 0.5, "lap {lap} tick {i}: {here:?} vs {at:?}");
            assert!((g.car.drivetrain.engine.rpm() - rpm).abs() < 0.01 * rpm.max(1000.0), "lap {lap} tick {i}: rpm {} vs {rpm}", g.car.drivetrain.engine.rpm());
        }
    }
    g.stop_stage_replay();
    assert!(!g.replaying());
    assert!((g.car.vehicle.transform.origin - end).length() < 0.01, "the car is back where it finished");
}

#[test]
fn the_replay_screen_comes_before_the_results_and_continue_leads_to_them() {
    let Some(mut g) = game() else { return };
    drive_stage(&mut g, 30);
    assert!(g.start_stage_replay());
    g.systems.run.as_mut().unwrap().phase = Phase::Cleared;
    g.systems.run_screen = Screen::Replay;
    let page = g.run_page().unwrap();
    assert!(page.replay);
    assert_eq!(keys(&g), vec!["continue".to_string()]);
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Cleared);
    assert!(!g.replaying());
}

#[test]
fn the_director_cuts_through_every_shot_and_frames_far_cars_with_a_longer_lens() {
    use game::stage_replay::{Director, Shot, SHOT_DWELL_S};
    let mut d = Director::new(&config::Config::defaults(), 0.9);
    let mut seen = vec![d.shot];
    let mut car = gdcompat::Transform3D::IDENTITY;
    for _ in 0..(60.0 * SHOT_DWELL_S * 12.0) as usize {
        car.origin = car.origin + gdcompat::Vec3::new(0.0, 0.0, -0.5);
        d.step(&car, &|_, _| Some(-100.0), 1.0 / 60.0);
        if *seen.last().unwrap() != d.shot {
            seen.push(d.shot);
        }
        assert!(d.fov.is_finite() && d.fov > 1.0);
    }
    for s in [Shot::Orbit, Shot::Flyby, Shot::Wheel, Shot::HighWide, Shot::Roadside] {
        assert!(seen.contains(&s), "{s:?} never shown: {seen:?}");
    }
    d.shot = Shot::Roadside;
    assert!(d.target_fov(200.0) < d.target_fov(20.0), "a far car gets a longer lens");
}

#[test]
fn the_replay_shows_the_whole_car_even_from_the_cockpit() {
    let Some(mut g) = game() else { return };
    let mut cameras = game::camera::CameraManager::new(&g.config, None);
    cameras.set_mode(game::camera::Mode::Cockpit as i64);
    g.cameras = Some(cameras);
    drive_stage(&mut g, 30);
    assert!(g.in_cockpit());
    assert!(g.start_stage_replay());
    assert!(!g.in_cockpit(), "the director films the car, so its body and wheels are drawn and the cockpit is not");
    g.stop_stage_replay();
    assert!(g.in_cockpit(), "back in the seat after the replay");
}

#[test]
fn past_the_line_the_car_brakes_to_a_stop_under_the_margin_and_continue_starts_the_replay() {
    let Some(mut g) = game() else { return };
    drive_stage(&mut g, 120);
    let frames = g.systems.tape.frames.len();
    assert!(g.car.vehicle.linear_velocity.length() > 3.0, "moving at the line");
    {
        let run = g.systems.run.as_mut().unwrap();
        run.phase = Phase::Cleared;
        run.target_s = run.elapsed_s + 1.5;
    }
    g.systems.run_screen = Screen::Finish;
    let page = g.run_page().unwrap();
    assert!(page.replay, "the game plays on behind it");
    assert_eq!(page.header, vec![game::world_systems::run::game::finish_line(1.5)]);
    assert_eq!(keys(&g), vec!["continue".to_string()]);
    // Full throttle from the player is ignored: the car stops on the brakes and handbrake.
    let throttle = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    for _ in 0..600 {
        g.tick(&throttle);
    }
    assert!(g.car.vehicle.linear_velocity.length() < 0.5, "stopped: {}", g.car.vehicle.linear_velocity.length());
    // Nothing past the line damages the car.
    let hp = g.car.damage.hp;
    let _ = g.world.world.set_body_state(g.car.id, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, -25.0, 0.0], [0.0; 3]);
    for _ in 0..60 {
        g.tick(&throttle);
    }
    assert_eq!(g.car.damage.hp, hp, "a hard landing past the line costs nothing");
    assert_eq!(g.systems.tape.frames.len(), frames, "the run-off past the line isn't part of the replay");
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Replay);
    assert!(g.replaying());
}

#[test]
fn the_finish_line_reads_ahead_or_behind() {
    use game::world_systems::run::game::finish_line;
    assert!(finish_line(2.345).contains("2.35") && finish_line(2.345).starts_with("Beat"));
    assert!(finish_line(-0.5).contains("behind"));
}

#[test]
fn a_retried_stage_replays_the_attempt_that_cleared_it() {
    let Some(mut g) = game() else { return };
    drive_stage(&mut g, 90);
    assert_eq!(g.systems.tape.frames.len(), 90);
    g.systems.run.as_mut().unwrap().phase = Phase::Over(game::world_systems::run::Reason::Wrecked);
    g.systems.run_screen = Screen::Failed;
    g.run_key("retry");
    assert!(g.systems.tape.frames.is_empty(), "the failed attempt is dropped");
    let throttle = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    g.systems.run.as_mut().unwrap().phase = Phase::Driving;
    for _ in 0..40 {
        g.tick(&throttle);
    }
    assert_eq!(g.systems.tape.frames.len(), 40, "only the retry is on the tape");
}

#[test]
fn the_class_screen_says_what_a_stage_pays() {
    use game::world_systems::run::game::stage_pay_text;
    let mut cfg = config::Config::defaults();
    let _ = cfg.set("run_stage_pay_growth", config::Value::Float(1.0));
    let flat = Params::from_config(&cfg);
    assert!(stage_pay_text(&flat, 2).ends_with(" a stage") && !stage_pay_text(&flat, 2).contains(" to "));
    assert!(stage_pay_text(&flat, 2).replace(',', "").contains(&flat.stage_pay(2, 0).to_string()));
    let _ = cfg.set("run_stage_pay_growth", config::Value::Float(1.5));
    let rising = Params::from_config(&cfg);
    assert!(stage_pay_text(&rising, 1).contains(" to "));
    let Some(mut g) = game() else { return };
    g.systems.run_screen = Screen::Classes;
    let p = Params::from_config(&g.config);
    for e in g.run_page().unwrap().entries {
        let c: i64 = e.key.trim_start_matches("class:").parse().unwrap();
        assert!(e.desc.starts_with(&stage_pay_text(&p, c)), "{}: {}", e.key, e.desc);
    }
}

#[test]
fn a_new_level_shows_what_it_unlocked_before_the_run_goes_on() {
    let Some(mut g) = game() else { return };
    let (classes, low) = class_one_player(&mut g);
    let car = g.catalogue_ids().into_iter().find(|id| g.car_level(id) > 1).expect("a car needs a level");
    g.profile.money = i64::MAX / 4;
    g.profile.set_setting("run_class_unlocked", json!(99), 0.0);
    g.run_menu_boot();
    g.run_key("shop");
    g.run_key(&format!("buy:{car}"));
    assert!(!g.profile.cars.contains(&json!(car)), "no buying below the car's level");

    let mut run = Run::new(classes[0], &low, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..11).map(f64::from).collect());
    run.phase = Phase::Cleared;
    g.add_xp(1_000_000_000);
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Cleared;
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::LevelUp);
    assert!(keys(&g).contains(&format!("new:{car}")));
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Draft);
}
