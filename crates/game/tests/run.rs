//! The rally-run screens and money flow on a game with no level: what each screen offers and what its cards do.

use game::world_systems::run::game::Screen;
use game::world_systems::run::{stage::Stage, Params, Phase, Run, REPAIR};
use game::Game;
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
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Cleared;
}

#[test]
fn the_main_screen_leads_to_the_car_pick_shop_and_stats_and_back() {
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    assert_eq!(g.systems.run_screen, Screen::Main);
    for (key, screen) in [("start", Screen::Cars), ("shop", Screen::Shop), ("stats", Screen::Stats)] {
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
    assert_eq!(keys(&g), vec![format!("car:{}", all[0])]);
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
    g.profile.money = 1_000_000;
    g.run_key(&key);
    assert!(g.profile.cars.contains(&json!(id)));
    assert!(g.profile.money < 1_000_000);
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
fn the_workshop_sells_perks_once_and_card_levels_that_start_cards_stronger() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    g.run_key("workshop");
    assert_eq!(g.systems.run_screen, Screen::Workshop);
    let ks = keys(&g);
    let perk = ks.iter().find(|k| k.starts_with("perk:")).unwrap().clone();
    let part = ks.iter().find_map(|k| k.strip_prefix("level:")).filter(|k| game::fitting::parts_for(&g.catalogue, &car).iter().any(|p| p["id"] == *k)).unwrap().to_string();
    g.profile.money = 0;
    g.run_key(&perk);
    assert!(!g.run_has_perk(&perk[5..]), "no money, no perk");
    g.profile.money = 10_000_000;
    g.run_key(&perk);
    assert!(g.run_has_perk(&perk[5..]));
    let after = g.profile.money;
    g.run_key(&perk);
    assert_eq!(g.profile.money, after, "a perk is bought once");
    g.run_key(&format!("level:{part}"));
    assert_eq!(g.run_part_level(&part), 1);
    assert!(g.profile.money < after);
    g.run_key("back");
    g.profile.owned["parts"] = json!([]);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.systems.run.as_mut().unwrap().offer = vec![REPAIR.into(), part.clone()];
    g.run_key(&part);
    let level = g.profile.owned["parts"].as_array().unwrap().iter().find(|p| p["id"] == part.as_str()).map(|p| p["level"].as_f64().unwrap());
    assert_eq!(level, Some(1.0), "the first card starts at the bought level");
}
