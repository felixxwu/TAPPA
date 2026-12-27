//! What the Hafren level stands up (building, shop and start-line boxes, rallies) counted from its data files, and the loaded car through wrecks, jumps and snow.

use assets::bake::LevelBake;
use assets::testing::repo_file as read;
use game::replay::Recording;
use game::{Game, LevelFiles, Spawn, TickInput};
use level::Bake;
use serde_json::Value;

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
fn the_baked_buildings_and_shops_match_the_level_data() {
    let Some(f) = files() else { return };
    let level: Value = serde_json::from_slice(&f.level).unwrap();
    let list = assets::buildings::parse_bin(&f.buildings).unwrap();
    assert_eq!(kind_count(&list, ""), len(&level, "buildings"), "one baked box per building");
    assert_eq!(kind_count(&list, "farm"), len(&level, "farms"), "one baked mesh per farm");
    assert_eq!(kind_count(&list, "shop"), len(&level, "shops"), "one baked shop per shop");
    let seeds = game::world::line_seeds();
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
    let piles = game::log_piles::bodies(&bake, &level).unwrap().len();
    let scenery = game::world::scenery(&bake, &level, &list).unwrap();
    let fences = scenery.iter().filter(|b| b.kind == physics::statics::Kind::YardFence).count();
    let fenced = list.iter().filter(|b| b.head["fence"].as_array().is_some_and(|f| !f.is_empty())).count();
    assert_eq!(fences, fenced, "each shop with a yard fence gets one solid fence");
    let rows = |h: &Value| h["solids"].as_array().map_or(1, Vec::len);
    let walls: usize = list.iter().map(|b| b.head["parts"].as_array().map_or(rows(&b.head), |p| p.iter().map(rows).sum())).sum();
    let flat: usize = list.iter().filter(|b| b.head["kind"] == "spectator").count();
    let boxes: usize = scenery.iter().filter(|b| matches!(b.kind, physics::statics::Kind::Building | physics::statics::Kind::Shop)).map(|b| b.boxes.len()).sum();
    assert_eq!(boxes, walls - flat, "every building stands as the solids its bake lists, or one box when it lists none");
    let solids = scenery.len() - fences;
    let farm_parts: usize = list.iter().filter(|b| b.head["kind"] == "farm").map(|b| assets::buildings::footprints(&b.head).len()).sum();
    assert_eq!(solids, kind_count(&list, "") + farm_parts + kind_count(&list, "shop") + piles + 1);
    assert_eq!(game::world::building_footprints(&list).len(), solids - piles - 1, "the map draws every solid building");
    let labels = game::world::shop_labels(&|x, z| bake.height(x, z), &list).unwrap();
    assert!(len(&level, "shops") == 0 || !labels.is_empty(), "shops carry sign text");
}

#[test]
fn every_log_pile_in_the_level_touches_the_ground_at_all_four_corners() {
    let Some(f) = files() else { return };
    let level: Value = serde_json::from_slice(&f.level).unwrap();
    let bake = Bake::new(LevelBake::load(&f.bake).unwrap());
    for pile in game::log_piles::piles(&bake, &level).unwrap() {
        let size = pile.size();
        for (a, b) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
            let at = [0, 1, 2].map(|k| pile.foot[k] + pile.columns[0][k] * size[0] * a + pile.columns[2][k] * size[2] * b);
            let above = at[1] - bake.height(at[0] as f64, at[2] as f64) as f32;
            assert!((-0.4..0.05).contains(&above), "log pile {} at {:.1}, {:.1} has a corner {above:.2} m above the ground; move it to flatter ground", pile.index, pile.foot[0], pile.foot[2]);
        }
    }
}

#[test]
fn the_edge_wall_stands_on_the_ground_all_the_way_round_the_level() {
    let Some(f) = files() else { return };
    let level: Value = serde_json::from_slice(&f.level).unwrap();
    let bake = Bake::new(LevelBake::load(&f.bake).unwrap());
    let scenery = game::world::scenery(&bake, &level, &assets::buildings::parse_bin(&f.buildings).unwrap()).unwrap();
    let wall = scenery.iter().find(|b| b.kind == physics::statics::Kind::EdgeWall).unwrap();
    let mut gw = physics::world::GameWorld::new();
    gw.add_static(&physics::Shape::compound_boxes(&wall.boxes), [0.0; 3], 1, 1);
    let half = bake.raw.size / 2.0;
    let steps = 500;
    for i in 1..steps {
        let along = (i as f64 / steps as f64 * 2.0 - 1.0) * half;
        for (side, out) in [([half, along], [1.0, 0.0]), ([-half, along], [-1.0, 0.0]), ([along, half], [0.0, 1.0]), ([along, -half], [0.0, -1.0])] {
            let ground = bake.height(side[0], side[1]);
            for above in [0.5, 50.0] {
                let at = |d: f64| [(side[0] + out[0] * d) as f32, (ground + above) as f32, (side[1] + out[1] * d) as f32];
                assert!(gw.world.cast_ray(at(-2.0), at(2.0), 1, None).is_some(), "a car {above} m above the ground at {side:?} (height {ground:.1}) drives off the level");
            }
        }
    }
}

fn load() -> Option<Game> {
    load_with_setup().map(|g| g.0)
}

fn load_with_setup() -> Option<(Game, config::CarSetup)> {
    let f = files()?;
    let rec = read("benchmark/runs/hafren.rec")?;
    let rec = Recording::parse(&rec).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0);
    let first = rec.pose(0).unwrap();
    let spawn = Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    let game = Game::load(&LevelFiles { bake: &f.bake, level: &f.level, buildings: &f.buildings }, cfg, &car, spawn, 1).unwrap();
    Some((game, car))
}

#[test]
fn a_start_line_stands_no_colliders() {
    let Some(mut game) = load() else { return };
    let level = game.level.as_ref().unwrap().json.clone();
    let seeds = game::world::line_seeds();
    let Some((seed, x, z, yaw)) = game::world::rally_lines(&level, level["rallies"][0]["name"].as_str().unwrap(), &seeds).into_iter().next() else { return };
    game.show_lines(&[(seed, x, z, yaw)], None);
    let pose = game.level.as_ref().unwrap().active[0].clone();
    let (s, c) = pose.yaw.sin_cos();
    let mut hits = 0;
    for along in [-10.0, -5.0, 0.0, 5.0, 10.0] {
        for h in [0.5, 1.0, 1.5, 2.0, 3.0, 4.0] {
            let at = |across: f64| [(pose.x + c * across + s * along) as f32, (pose.y + h) as f32, (pose.z - s * across + c * along) as f32];
            if game.world.world.cast_ray(at(-15.0), at(15.0), 1, None).is_some() { hits += 1; }
        }
    }
    assert_eq!(hits, 0, "the start line blocks the road");
}

#[test]
fn a_loaded_cars_engine_gives_up_at_zero_hp_and_a_swapped_in_car_is_not_wrecked() {
    let Some((mut game, setup)) = load_with_setup() else { return };
    for _ in 0..2 {
        let hp = game.car.damage.hp;
        game.car.damage.apply_loss(hp);
        game.tick(&Default::default());
        assert!(game.systems.wrecked());
        game.swap_car(&setup);
        game.tick(&Default::default());
        assert!(!game.systems.wrecked());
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
    game.audio = game::audio::Audio::new(&game.config, 0, false, false);
    game.audio.take_commands();
    game.reset_to_road();
    let shots = game.audio.take_commands().into_iter().filter(|c| matches!(c, synth::mix::Command::Shot(_)));
    assert_eq!(shots.count(), 1, "a reset in free roam is heard");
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

#[test]
fn snow_ices_patches_of_the_road_and_leaves_the_rest_alone() {
    let Some(mut game) = load() else { return };
    let Some(rec) = read("benchmark/runs/hafren.rec").and_then(|r| Recording::parse(&r).ok()) else { return };
    let points: Vec<_> = (0..).map_while(|i| rec.pose(i * 25)).map(|p| p.origin()).collect();
    let grip = |game: &Game, at: &gdcompat::Vec3| {
        engine_sim::surface::surface_tire_params(&game.car.drivetrain.cfg, 1.0, game.surface.as_deref(), *at)
    };
    let dry: Vec<_> = points.iter().map(|p| grip(&game, p)).collect();
    assert!(dry.iter().all(|s| s.ice_weight == 0.0), "no ice without snow");
    game.set_snow(1.0);
    let snowy: Vec<_> = points.iter().map(|p| grip(&game, p)).collect();
    assert!(snowy.iter().any(|s| s.ice_weight > 0.5), "some road is icy");
    assert!(snowy.iter().any(|s| s.ice_weight == 0.0 && s.road_weight > 0.9), "some road is bare");
    for (d, s) in dry.iter().zip(&snowy) {
        if s.ice_weight > 0.5 { assert!(s.mu_mult < d.mu_mult, "ice is slipperier"); }
    }
}
