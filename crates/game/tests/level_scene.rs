//! What the Hafren level stands up (building, shop and start-line boxes, rallies, delivery targets) counted from its data files, and cargo health through a delivery.

use assets::bake::LevelBake;
use game::replay::Recording;
use game::{Game, LevelFiles, Spawn, TickInput};
use level::Bake;
use serde_json::{json, Value};
use std::collections::HashSet;

fn read(p: &str) -> Option<Vec<u8>> {
    std::fs::read(format!("{}/../../{p}", env!("CARGO_MANIFEST_DIR"))).ok()
}

struct Files {
    bake: Vec<u8>,
    level: Vec<u8>,
    buildings: Vec<u8>,
}

fn files() -> Option<Files> {
    Some(Files { bake: read("tools/levels/hafren_5km.bake.bin")?, level: read("tools/levels/hafren_5km.json")?, buildings: read("tools/levels/hafren_5km.buildings.bin")? })
}

fn kind_count(list: &[assets::buildings::Building], kind: &str) -> usize {
    list.iter().filter(|b| b.head["kind"].as_str().unwrap_or("") == kind).count()
}

fn len(level: &Value, key: &str) -> usize {
    level[key].as_array().map_or(0, Vec::len)
}

#[test]
fn the_baked_buildings_shops_and_start_lines_match_the_level_data() {
    let Some(f) = files() else { return };
    let level: Value = serde_json::from_slice(&f.level).unwrap();
    let list = assets::buildings::parse_bin(&f.buildings).unwrap();
    assert_eq!(kind_count(&list, ""), len(&level, "buildings"), "one baked box per building");
    assert_eq!(kind_count(&list, "farm"), len(&level, "farms"), "one baked mesh per farm");
    assert_eq!(kind_count(&list, "shop"), len(&level, "shops"), "one baked shop per shop");
    let lines = kind_count(&list, "start_line");
    assert!(lines > 0, "rallies need at least one start-line variant");
    let seeds: Vec<i64> = list.iter().filter(|b| b.head["kind"] == "start_line").map(|b| b.head["seed"].as_i64().unwrap()).collect();
    assert_eq!(seeds.iter().collect::<HashSet<_>>().len(), lines, "start-line seeds are distinct");
    assert_eq!(game::world::start_line_texts(&f.buildings).unwrap().len(), lines);
    assert_eq!(game::world::start_line_shapes(&f.buildings).unwrap().len(), lines, "every variant has a collider");
    for r in level["rallies"].as_array().unwrap() {
        let name = r["name"].as_str().unwrap();
        assert_eq!(game::world::rally_lines(&level, name, &seeds).len(), 2, "{name} stands a start and a finish line");
    }
}

#[test]
fn the_scenery_has_one_solid_per_building_farm_part_and_shop_plus_the_log_piles_and_edge_wall() {
    let Some(f) = files() else { return };
    let level: Value = serde_json::from_slice(&f.level).unwrap();
    let bake = Bake::new(LevelBake::load(&f.bake).unwrap());
    let list = assets::buildings::parse_bin(&f.buildings).unwrap();
    let piles = game::log_piles::bodies(&bake, &level).len();
    let solids = game::world::scenery(&bake, &level, &f.buildings).unwrap().len();
    let farm_parts: usize = list.iter().filter(|b| b.head["kind"] == "farm").map(|b| assets::buildings::footprints(&b.head).len()).sum();
    assert_eq!(solids, kind_count(&list, "") + farm_parts + kind_count(&list, "shop") + piles + 1);
    let labels = game::world::shop_labels(&|x, z| bake.height(x, z), &f.buildings).unwrap();
    assert!(len(&level, "shops") == 0 || !labels.is_empty(), "shops carry sign text");
}

#[test]
fn teleports_are_uniquely_named_and_every_delivery_goes_to_one() {
    let Some(f) = files() else { return };
    let level: Value = serde_json::from_slice(&f.level).unwrap();
    let teleports = level["teleports"].as_array().unwrap();
    let names: HashSet<&str> = teleports.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), teleports.len(), "teleport names are unique");
    let mut jobs = 0;
    for t in teleports {
        for d in t["deliveries"].as_array().into_iter().flatten() {
            jobs += 1;
            let to = d["to"].as_str().unwrap();
            assert!(names.contains(to), "delivery to {to} has no teleport");
            assert_ne!(to, t["name"].as_str().unwrap(), "a delivery doesn't go back to where it starts");
        }
    }
    assert!(jobs > 0, "the level offers deliveries");
}

fn load() -> Option<Game> {
    load_with_setup().map(|g| g.0)
}

fn load_with_setup() -> Option<(Game, config::CarSetup)> {
    let f = files()?;
    let (setup_path, rec) = (parity::reference("car_setup.json")?, read("benchmark/runs/hafren.rec")?);
    let setup: Value = serde_json::from_slice(&std::fs::read(setup_path).unwrap()).unwrap();
    let rec = Recording::parse(&rec).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0).with_geometry(setup["wheels"].clone(), setup["body"].clone());
    let first = rec.pose(0).unwrap();
    let spawn = Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    let game = Game::load(&LevelFiles { bake: &f.bake, level: &f.level, buildings: &f.buildings }, cfg, &car, spawn, 1).unwrap();
    Some((game, car))
}

#[test]
fn a_delivery_starts_with_whole_cargo_weighs_the_car_and_pays_out_at_its_destination() {
    let Some(mut game) = load() else { return };
    let level = game.level.as_ref().unwrap().json.clone();
    let teleports = level["teleports"].as_array().unwrap();
    let from = teleports.iter().position(|t| t["deliveries"].as_array().is_some_and(|d| !d.is_empty())).unwrap();
    let to = teleports.iter().find(|t| t["name"] == teleports[from]["deliveries"][0]["to"]).unwrap();
    game.trace_state.delivery = json!({});
    game.start_delivery_at(from, 0);
    let d = game.trace_state.delivery.clone();
    assert_eq!(d["cargo_hp"], 100.0, "the cargo starts whole");
    let (pay, kg) = (d["pay"].as_i64().unwrap(), d["kg"].as_f64().unwrap());
    let weight = |g: &Game| 1.0 / g.world.world.mass_state(g.car.id).inv_mass;
    let empty_mass = weight(&game);
    game.tick(&TickInput::default());
    assert!((weight(&game) - empty_mass - kg as f32).abs() < 0.1, "cargo adds its weight");
    let money = game.profile.money;
    game.place_car_on([to["x"].as_f64().unwrap(), to["z"].as_f64().unwrap()]);
    game.tick(&TickInput::default());
    assert_eq!(game.profile.money, money + pay, "arriving pays the job");
    assert_eq!(game.trace_state.delivery, json!({}));
    assert!(game.trace_state.done.contains(&d["key"]));
    game.tick(&TickInput::default());
    assert!((weight(&game) - empty_mass).abs() < 0.1, "the cargo is off the car");
}

#[test]
fn a_loaded_cars_engine_gives_up_at_zero_hp_and_a_swapped_in_car_is_not_wrecked() {
    let Some((mut game, setup)) = load_with_setup() else { return };
    for _ in 0..2 {
        let hp = game.car.damage.hp;
        game.car.damage.apply_loss(hp);
        game.tick(&Default::default());
        assert!(game.systems.wrecked);
        game.swap_car(&setup);
        game.tick(&Default::default());
        assert!(!game.systems.wrecked);
    }
}

#[test]
fn a_jump_in_the_level_pays_money_and_a_reset_mid_air_does_not() {
    let Some(mut game) = load() else { return };
    let idle = TickInput::default();
    let hop = |game: &mut Game| {
        for _ in 0..200 {
            game.tick(&idle);
        }
        let s = game.world.world.body_state(game.car.id);
        game.world.world.set_body_state(game.car.id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], [0.0, 6.0, 0.0], [0.0; 3]);
        for _ in 0..30 {
            game.tick(&idle);
        }
    };
    hop(&mut game);
    let money = game.profile.money;
    for _ in 0..200 {
        game.tick(&idle);
    }
    assert!(game.profile.money > money, "landing pays");
    assert_eq!(game.profile.money - money, game.systems.stunts.earned);
    hop(&mut game);
    game.reset_to_road();
    let money = game.profile.money;
    for _ in 0..200 {
        game.tick(&idle);
    }
    assert_eq!(game.profile.money, money);
}

#[test]
fn a_seed_bought_for_an_empty_plot_is_sown_on_arrival_and_its_seller_moves() {
    let Some(mut game) = load() else { return };
    assert!(game.plot_is_empty(0));
    let offers = game.seed_offers(0);
    assert_eq!(offers.len(), game::world_systems::seeds::kinds().len());
    assert!(offers.iter().all(|o| o.line.len() > 2), "every seller has a road to the farm");
    let bought = offers[0].clone();
    game.buy_seed(0, 0, &bought);
    assert!(game.plot_is_empty(0), "nothing grows until the seed is home");
    let farm = game.level.as_ref().unwrap().json["farmSites"][0].clone();
    game.place_car_on([farm["x"].as_f64().unwrap(), farm["z"].as_f64().unwrap()]);
    game.tick(&game::TickInput::default());
    game.dev_own_all_cars();
    let owned = game.profile.cars.len();
    game.dev_own_all_cars();
    assert_eq!((owned >= game.catalogue.cars.len(), game.profile.cars.len()), (true, owned), "every car once");
    assert_eq!(game.plot_look(0), Some("Seeded"));
    assert!(game.plot_label(0).contains(':'), "{}", game.plot_label(0));
    game.skip_growth(3600.0);
    assert_eq!(game.plot_look(0), Some(bought.crop));
    assert!(!game.plot_is_empty(0));
    assert!(game.trace_state.delivery.get("cargo").is_none());
    let now = game.seed_offers(0);
    assert_ne!(now[0].from, bought.from);
    assert_eq!(now[1..].iter().map(|o| &o.from).collect::<Vec<_>>(), offers[1..].iter().map(|o| &o.from).collect::<Vec<_>>());
    assert!(game.plot_label(0).ends_with("ready to sell"));
    let buyers = game.buyers(0, bought.crop);
    assert!(buyers.len() > 1 && buyers.iter().all(|o| o.line.len() > 2));
    let money = game.profile.money;
    game.sell_crop(0, 0, &buyers[0]);
    assert!(game.plot_is_empty(0), "harvesting empties the plot");
    game.place_car_on([buyers[0].at[0] as f64, buyers[0].at[1] as f64]);
    game.tick(&game::TickInput::default());
    assert_eq!(game.profile.money, money + game::world_systems::seeds::sell_price(bought.crop));
    game.sell_crop(0, 0, &buyers[0]);
    assert!(game.trace_state.delivery.get("cargo").is_none(), "an empty plot has nothing to sell");
}

#[test]
fn snow_under_the_car_seats_the_bog_drag_and_leaving_it_clears_it() {
    let Some(mut game) = load() else { return };
    game.set_snow(1.0);
    assert!(game.car.tuning.deep_snow_drag > 0.0 && game.car.drivetrain.cfg.deep_snow_depth_m > 0.0);
    game.set_snow(0.0);
    assert_eq!((game.car.tuning.deep_snow_drag, game.car.drivetrain.cfg.deep_snow_depth_m), (0.0, 0.0));
}
