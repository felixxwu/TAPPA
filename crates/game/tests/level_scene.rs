//! What the Hafren level stands up (building, shop and start-line boxes, rallies) counted from its data files, and the loaded car through wrecks, jumps and snow.

use assets::bake::LevelBake;
use game::replay::Recording;
use game::{Game, LevelFiles, Spawn, TickInput};
use level::Bake;
use serde_json::Value;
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
fn owning_every_car_twice_adds_each_car_once() {
    let Some(mut game) = load() else { return };
    game.dev_own_all_cars();
    let owned = game.profile.cars.len();
    game.dev_own_all_cars();
    assert_eq!((owned >= game.catalogue.cars.len(), game.profile.cars.len()), (true, owned), "every car once");
}

#[test]
fn snow_under_the_car_seats_the_bog_drag_and_leaving_it_clears_it() {
    let Some(mut game) = load() else { return };
    game.set_snow(1.0);
    assert!(game.car.tuning.deep_snow_drag > 0.0 && game.car.drivetrain.cfg.deep_snow_depth_m > 0.0);
    game.set_snow(0.0);
    assert_eq!((game.car.tuning.deep_snow_drag, game.car.drivetrain.cfg.deep_snow_depth_m), (0.0, 0.0));
}
