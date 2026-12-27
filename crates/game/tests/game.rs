//! `Game::tick` on a flat ground with a synthetic car, scripted steps and the recording reader.

use game::replay::{Recording, STRIDE};
use game::trace::{self, ActHost};
use game::{Game, TickInput};
use physics::car::{Car, CarInput};
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use serde_json::json;

fn flat_car() -> Option<(GameWorld, Car)> {
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    Some((gw, car))
}

fn gas() -> TickInput {
    TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[0])
}

#[test]
fn accelerate_drives_the_car_forward() {
    let Some((gw, car)) = flat_car() else { return };
    let mut game = Game::new(gw, car);
    for _ in 0..150 {
        game.tick(&TickInput::default());
    }
    let start = game.car.vehicle.transform.origin;
    let nose = -game.car.vehicle.transform.basis.column(2);
    for _ in 0..90 {
        game.tick(&gas());
    }
    assert!((game.car.vehicle.transform.origin - start).dot(nose) > 2.0);
    assert_eq!(game.tick_no, 240);
}

#[test]
fn a_paused_game_does_not_tick() {
    let Some((gw, car)) = flat_car() else { return };
    let mut game = Game::new(gw, car);
    game.paused = true;
    game.tick(&gas());
    assert_eq!(game.tick_no, 0);
}

#[test]
fn game_tick_matches_ticking_the_car_directly() {
    let (Some((gw, car)), Some((mut gw2, mut car2))) = (flat_car(), flat_car()) else { return };
    let mut game = Game::new(gw, car);
    for t in 0..120 {
        let input = if t < 60 { TickInput::default() } else { gas() };
        game.tick(&input);
        car2.tick(&mut gw2, &CarInput(input.0), None, None, None);
        assert_eq!(game.car.snapshot(&game.world), car2.snapshot(&gw2), "tick {t}");
    }
}

#[test]
fn final_save_drops_only_the_wall_clock_keys() {
    let profile = json!({"created_utc": "x", "updated_utc": "y", "settings": {"level_money": 5}, "schema_version": 3});
    assert_eq!(trace::final_save(&profile), json!({"settings": {"level_money": 5}, "schema_version": 3}));
    assert!(profile.get("updated_utc").is_some());
}

#[derive(Default)]
struct Log(Vec<String>);

impl ActHost for Log {
    fn set_rally(&mut self, n: &str) {
        self.0.push(format!("rally {n}"));
    }
    fn set_money(&mut self, a: i64) {
        self.0.push(format!("money {a}"));
    }
    fn wreck(&mut self, hp: f64) {
        self.0.push(format!("wreck {hp}"));
    }
}

#[test]
fn scripted_steps_reach_the_host_and_unknown_ones_error() {
    let mut log = Log::default();
    trace::act(&mut log, &json!({"tick": 1, "do": "set_rally", "args": {"name": "R"}})).unwrap();
    trace::act(&mut log, &json!({"tick": 1, "do": "money", "args": {"amount": 50}})).unwrap();
    assert_eq!(log.0, ["rally R", "money 50"]);
    assert!(trace::act(&mut log, &json!({"do": "nope"})).is_err());
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend(4u32.to_le_bytes());
    out.extend((s.len() as u32).to_le_bytes());
    out.extend(s.as_bytes());
    out.resize(out.len().next_multiple_of(4), 0);
}

fn put_f32s(out: &mut Vec<u8>, v: &[f32]) {
    out.extend(32u32.to_le_bytes());
    out.extend((v.len() as u32).to_le_bytes());
    v.iter().for_each(|f| out.extend(f.to_le_bytes()));
}

#[test]
fn a_store_var_recording_decodes() {
    let mut body = Vec::new();
    body.extend(27u32.to_le_bytes());
    body.extend(5u32.to_le_bytes());
    put_str(&mut body, "format");
    body.extend(2u32.to_le_bytes());
    body.extend(2u32.to_le_bytes());
    put_str(&mut body, "car");
    put_str(&mut body, "x");
    put_str(&mut body, "auto_gearbox");
    body.extend(1u32.to_le_bytes());
    body.extend(1u32.to_le_bytes());
    put_str(&mut body, "ticks");
    let ticks: Vec<f32> = (0..STRIDE * 2).map(|i| i as f32).collect();
    put_f32s(&mut body, &ticks);
    put_str(&mut body, "inputs");
    body.extend(28u32.to_le_bytes());
    body.extend(2u32.to_le_bytes());
    put_f32s(&mut body, &gas().0);
    put_f32s(&mut body, &TickInput::default().0);
    let mut file = (body.len() as u32).to_le_bytes().to_vec();
    file.extend(body);

    let rec = Recording::parse(&file).unwrap();
    assert_eq!((rec.format, rec.car.as_str(), rec.auto_gearbox, rec.len()), (2, "x", true, 2));
    assert_eq!(rec.inputs[0], gas());
    assert!(rec.inputs[0].just_pressed(0) && !rec.inputs[1].just_pressed(0));
    assert_eq!(rec.pose(1).unwrap().linear, [33.0, 34.0, 35.0]);
    assert!(rec.pose(2).is_none());
    assert!(Recording::parse(&file[..20]).is_err());
}

#[test]
fn a_format_2_recording_needs_a_pose_for_every_input_row() {
    for (poses, ok) in [(2, true), (1, false)] {
        let mut body = Vec::new();
        body.extend(27u32.to_le_bytes());
        body.extend(3u32.to_le_bytes());
        put_str(&mut body, "format");
        body.extend(2u32.to_le_bytes());
        body.extend(2u32.to_le_bytes());
        put_str(&mut body, "ticks");
        let ticks: Vec<f32> = (0..STRIDE * poses).map(|i| i as f32).collect();
        put_f32s(&mut body, &ticks);
        put_str(&mut body, "inputs");
        body.extend(28u32.to_le_bytes());
        body.extend(2u32.to_le_bytes());
        put_f32s(&mut body, &gas().0);
        put_f32s(&mut body, &TickInput::default().0);
        let mut file = (body.len() as u32).to_le_bytes().to_vec();
        file.extend(body);
        assert_eq!(Recording::parse(&file).is_ok(), ok, "{poses} pose rows for 2 input rows");
    }
}

#[test]
fn the_recorded_hafren_drive_decodes() {
    let Some(bytes) = assets::testing::repo_file("benchmark/runs/hafren_free.rec") else { return };
    let rec = Recording::parse(&bytes).unwrap();
    assert!(!rec.is_empty());
    assert_eq!(rec.ticks.len() % STRIDE, 0);
}

fn quiet_game() -> Option<Game> {
    let (gw, car) = flat_car()?;
    Some(Game::new(gw, car))
}

#[test]
fn a_scripted_step_runs_during_its_own_tick() {
    let Some(mut game) = quiet_game() else { return };
    game.script = vec![json!({"tick": 2, "do": "money", "args": {"amount": 50}})];
    let before = game.profile.money;
    for _ in 0..2 {
        game.tick(&TickInput::default());
    }
    assert_eq!(game.profile.money, before);
    game.tick(&TickInput::default());
    assert_eq!(game.profile.money, 50);
}

#[test]
fn loading_garbage_level_files_is_an_error_not_a_panic() {
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0);
    let files = game::LevelFiles { bake: b"nope", level: b"{}", buildings: b"" };
    assert!(Game::load(&files, cfg, &car, game::Spawn { pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0] }, 1).is_err());
}

#[test]
fn every_seat_shares_the_level_data_without_its_packed_images_and_damaged_cover_fails_the_load() {
    use assets::testing::repo_file as read;
    let (Some(bake), Some(level), Some(buildings)) = (read("tools/levels/hafren_5km.bake.bin"), read("tools/levels/hafren_5km.json"), read("tools/levels/hafren_5km.buildings.bin")) else { return };
    let files = game::LevelFiles { bake: &bake, level: &level, buildings: &buildings };
    let shared = std::sync::Arc::new(game::SharedLevel::build(&files).unwrap());
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let seat = || {
        let mut cfg = authored.clone();
        let car = catalogue.apply_car(&mut cfg, &authored, 0);
        Game::load_shared(shared.clone(), cfg, &car, game::Spawn { pos: [0.0, 100.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0] }, 1).unwrap()
    };
    assert!(!shared.cover.is_empty());
    for game in [seat(), seat()] {
        let state = game.level.as_ref().unwrap();
        assert!(std::sync::Arc::ptr_eq(&state.cover, &shared.cover));
        assert!(std::sync::Arc::ptr_eq(&state.json, &shared.json));
        assert!(std::sync::Arc::ptr_eq(game.trees.as_ref().unwrap().transforms(), &shared.bake.raw.tree_xf));
        let holders = std::sync::Arc::strong_count(&shared.cover);
        let _hud = game::hud::live::LiveHud::new(&game).unwrap();
        assert_eq!(std::sync::Arc::strong_count(&shared.cover), holders + 1, "the minimap reads the level's own cover, not a copy");
    }
    let kept = serde_json::to_vec(&*shared.json).unwrap().len();
    assert!(kept < level.len() / 10, "{kept} bytes of level JSON kept after decoding");
    assert!(shared.json["coverKinds"].is_object());
    let mut damaged: serde_json::Value = serde_json::from_slice(&level).unwrap();
    damaged["coverWebp"] = serde_json::json!("AQID");
    let damaged = serde_json::to_vec(&damaged).unwrap();
    let error = game::SharedLevel::build(&game::LevelFiles { level: &damaged, ..files }).err().unwrap();
    assert!(error.contains("ground cover"), "{error}");
}

#[test]
fn the_loaded_level_holds_the_car_up_and_builds_its_own_ground() {
    use assets::testing::repo_file as read;
    let (Some(bake), Some(level), Some(buildings), Some(rec)) = (
        read("tools/levels/hafren_5km.bake.bin"),
        read("tools/levels/hafren_5km.json"),
        read("tools/levels/hafren_5km.buildings.bin"),
        read("benchmark/runs/hafren.rec"),
    ) else {
        return;
    };
    let rec = Recording::parse(&rec).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0);
    let first = rec.pose(0).unwrap();
    let spawn = game::Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    let start_y = spawn.pos[1];
    let mut game = Game::load(&game::LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 1).unwrap();
    assert!(game.level.as_ref().unwrap().ground.len() > 0);
    for _ in 0..180 {
        game.tick(&TickInput::default());
    }
    let y = game.car.vehicle.transform.origin.y;
    assert!((y - start_y).abs() < 3.0, "the car should rest on the streamed ground, not fall: {start_y} -> {y}");
}

#[test]
fn a_new_player_starts_at_the_spawn_with_its_near_ground_built() {
    use assets::testing::repo_file as read;
    let (Some(bake), Some(level), Some(buildings), Some(rec)) = (
        read("tools/levels/hafren_5km.bake.bin"),
        read("tools/levels/hafren_5km.json"),
        read("tools/levels/hafren_5km.buildings.bin"),
        read("benchmark/runs/hafren.rec"),
    ) else {
        return;
    };
    let rec = Recording::parse(&rec).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0);
    let first = rec.pose(0).unwrap();
    let spawn = game::Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    let mut game = Game::load(&game::LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 1).unwrap();
    game.respawn_at_spawn();
    let (sx, sz) = (game.car.vehicle.transform.origin.x as f64, game.car.vehicle.transform.origin.z as f64);
    let c = gdcompat::Vec3::new(sx as f32, 0.0, sz as f32);
    let near = game.streamer.as_ref().unwrap().chunks.iter().any(|((level, _), ch)| {
        let (j, o) = (&ch.job, ch.job.origin);
        *level == terrain::Level::Near as u8 && (c.x - o[0]) >= 0.0 && (c.x - o[0]) as f64 <= j.size_m && (c.z - o[1]) >= 0.0 && (c.z - o[1]) as f64 <= j.size_m
    });
    assert!(near, "the spawn's near ground must be built when the car lands, or it floats over coarse terrain");
}

#[test]
fn the_chase_camera_steps_each_tick_and_the_view_follows_it() {
    let Some(mut game) = quiet_game() else { return };
    assert!(game.view().is_none(), "a game with no cameras has no view");
    let cfg = config::Config::defaults();
    game.chase = Some(game::camera::ChaseCamera::new(game::camera::ChaseParams::from_config(&cfg, 9.8)));
    game.cameras = Some(game::camera::CameraManager::new(&cfg, None));
    let before = game.chase.as_ref().unwrap().transform.origin;
    for _ in 0..30 {
        game.tick(&gas());
    }
    let car = game.car.vehicle.transform.origin;
    let view = game.view().unwrap();
    assert_ne!(view.transform.origin, before);
    assert!((view.transform.origin - car).length() < 30.0, "the camera trails the car");
    game.cameras.as_mut().unwrap().set_mode(game::camera::Mode::Bonnet as i64);
    let bonnet = game.view().unwrap();
    assert!((bonnet.transform.origin - car).length() < 5.0, "the bonnet view sits on the car");
}

#[test]
fn putting_a_moving_car_somewhere_else_does_not_jolt_the_chase_camera() {
    let Some(mut game) = quiet_game() else { return };
    let cfg = config::Config::defaults();
    let mut params = game::camera::ChaseParams::from_config(&cfg, 9.8);
    params.shake_max = 0.0;
    params.tilt_roll_gain = 1.0;
    params.tilt_max = 0.5;
    params.tilt_smoothing = 1000.0;
    game.chase = Some(game::camera::ChaseCamera::new(params));
    game.cameras = Some(game::camera::CameraManager::new(&cfg, None));
    game.world.world.set_body_state(game.car.id, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0], [20.0, 0.0, 0.0], [0.0; 3]);
    game.tick(&TickInput::default());
    assert!(game.car.vehicle.linear_velocity.x > 10.0, "the car is sliding sideways");
    game.place_car_on([50.0, 0.0]);
    game.tick(&TickInput::default());
    let roll = game.chase.as_ref().unwrap().transform.basis.column(0).y;
    assert!(roll.abs() < 1e-3, "the sudden stop leaned the camera: {roll}");
}

#[test]
fn the_chase_camera_is_at_its_usual_height_at_once_when_the_car_is_put_lower_down() {
    let Some(mut game) = quiet_game() else { return };
    let cfg = config::Config::defaults();
    game.chase = Some(game::camera::ChaseCamera::new(game::camera::ChaseParams::from_config(&cfg, 9.8)));
    game.cameras = Some(game::camera::CameraManager::new(&cfg, None));
    let above_car = |g: &Game| g.view().unwrap().transform.origin.y - g.car.vehicle.transform.origin.y;
    game.place_car_on([0.0, 0.0]);
    game.tick(&TickInput::default());
    let usual = above_car(&game);
    game.world.world.set_body_state(game.car.id, [0.0, 25.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0; 3], [0.0; 3]);
    for _ in 0..20 {
        game.tick(&TickInput::default());
    }
    game.place_car_on([50.0, 0.0]);
    game.tick(&TickInput::default());
    let now = above_car(&game);
    assert!((now - usual).abs() < 0.5, "the camera sits {now} m above the car, not {usual} m");
}

#[test]
fn the_chase_camera_is_behind_the_car_at_once_after_a_slide_ends_in_a_reset() {
    let Some(mut game) = quiet_game() else { return };
    let cfg = config::Config::defaults();
    game.chase = Some(game::camera::ChaseCamera::new(game::camera::ChaseParams::from_config(&cfg, 9.8)));
    game.cameras = Some(game::camera::CameraManager::new(&cfg, None));
    for _ in 0..90 {
        game.world.world.set_body_state(game.car.id, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0], [20.0, 0.0, 0.0], [0.0; 3]);
        game.tick(&TickInput::default());
    }
    let behind = |g: &Game| {
        let car = g.car.vehicle.transform;
        let back = g.view().unwrap().transform.origin - car.origin;
        gdcompat::Vec3::new(back.x, 0.0, back.z).normalized().dot(car.basis.column(2))
    };
    assert!(behind(&game) < 0.5, "the camera follows the slide, not the nose");
    game.place_car_on([50.0, 0.0]);
    game.tick(&TickInput::default());
    assert!(behind(&game) > 0.99, "{}", behind(&game));
}

#[test]
fn a_menu_opening_frees_a_held_look_finger_so_the_next_one_can_look() {
    let Some(mut game) = quiet_game() else { return };
    let cfg = config::Config::defaults();
    game.chase = Some(game::camera::ChaseCamera::new(game::camera::ChaseParams::from_config(&cfg, 9.8)));
    game.cameras = Some(game::camera::CameraManager::new(&cfg, None));
    game.look_touch_pressed(7, false);
    game.hold_for_menu(true);
    game.hold_for_menu(false);
    game.look_touch_pressed(8, false);
    game.look_touch_drag(8, 10.0);
    assert!(game.chase.as_ref().unwrap().look_yaw() != 0.0);
}

#[test]
fn the_look_stick_swings_the_chase_camera_only_while_no_menu_is_up() {
    let Some(mut game) = quiet_game() else { return };
    let cfg = config::Config::defaults();
    game.chase = Some(game::camera::ChaseCamera::new(game::camera::ChaseParams::from_config(&cfg, 9.8)));
    game.cameras = Some(game::camera::CameraManager::new(&cfg, None));
    let yaw = |g: &game::Game| g.chase.as_ref().unwrap().look_yaw();
    game.look_stick = Some(1.0);
    game.hold_for_menu(true);
    assert!(!game.paused, "the world moves behind this menu, as it does in a lobby");
    game.tick(&TickInput::default());
    assert_eq!(yaw(&game), 0.0);
    game.hold_for_menu(false);
    game.tick(&TickInput::default());
    assert_eq!(yaw(&game), 1.0);
}

#[test]
fn the_look_stick_turns_the_bonnet_and_cockpit_cameras_at_once_and_only_while_no_menu_is_up() {
    use game::camera::manager::Mode;
    let Some(mut game) = quiet_game() else { return };
    let cfg = config::Config::defaults();
    game.chase = Some(game::camera::ChaseCamera::new(game::camera::ChaseParams::from_config(&cfg, 9.8)));
    game.cameras = Some(game::camera::CameraManager::new(&cfg, None));
    (game.half_width, game.half_length) = (0.8, 2.0);
    for mode in [Mode::Bonnet, Mode::Cockpit] {
        game.cameras.as_mut().unwrap().set_mode(mode as i64);
        let view = |g: &game::Game| g.view().unwrap().transform;
        let ahead = view(&game);
        game.look_stick = Some(std::f32::consts::PI);
        let back = view(&game);
        assert!((back.basis.column(2) + ahead.basis.column(2)).length() < 1e-4, "{mode:?}: looks back");
        let behind = (back.origin - game.car.vehicle.transform.origin).dot(ahead.basis.column(2));
        assert!(behind > 2.0, "{mode:?}: the eye is {behind} m behind the middle of the car");
        game.hold_for_menu(true);
        assert_eq!(view(&game).origin, ahead.origin, "{mode:?}: the stick is the menu's while one is up");
        game.hold_for_menu(false);
        game.look_stick = None;
        assert_eq!(view(&game).basis.column(2), ahead.basis.column(2), "{mode:?}: let go");
    }
}

#[test]
fn owning_every_car_adds_none_the_player_already_has_as_a_record() {
    let Some(mut game) = quiet_game() else { return };
    let all = game.catalogue_ids();
    game.profile.cars = vec![serde_json::json!({"model_id": all[0], "instance_id": 1, "tuning": {}})];
    game.dev_own_all_cars();
    assert_eq!(game.profile.cars.len(), all.len(), "each model once");
}

fn wreck_game() -> Option<Game> {
    let mut game = quiet_game()?;
    for _ in 0..150 {
        game.tick(&TickInput::default());
    }
    game.car.damage.max_hp = 100.0;
    game.car.damage.hp = 100.0;
    Some(game)
}

#[test]
fn a_car_at_zero_hp_wrecks_then_respawns_mended() {
    let Some(mut game) = wreck_game() else { return };
    game.car.damage.thermal = true;
    let cfg = config::Config::defaults();
    game.chase = Some(game::camera::ChaseCamera::new(game::camera::ChaseParams::from_config(&cfg, 9.8)));
    game.cameras = Some(game::camera::CameraManager::new(&cfg, None));
    game.cameras.as_mut().unwrap().set_mode(game::camera::Mode::Cockpit as i64);
    assert!(game.in_cockpit());
    let hp = game.car.damage.hp;
    game.car.damage.apply_loss(hp);
    game.tick(&TickInput::default());
    assert!(game.systems.wrecked() && game.car.drivetrain.engine.killed);
    assert!(!game.in_cockpit(), "a wreck is watched from outside");
    let delay = (game.config.f64("wreck_page_delay_s") * 60.0) as usize + 2;
    for _ in 0..delay {
        game.tick(&TickInput::default());
    }
    assert!(game.driverless() && game.systems.wrecked());
    game.respawn();
    game.tick(&TickInput::default());
    assert!(!game.systems.wrecked() && !game.car.drivetrain.engine.killed);
    assert!(game.in_cockpit(), "the player's own camera is back");
    assert_eq!(game.car.damage.hp, game.car.damage.max_hp);
}

#[test]
fn a_wall_beside_a_wreck_never_hides_it_from_the_camera() {
    let wall = |game: &mut Game, at: [f32; 3], half: [f32; 3]| {
        let c = game.car.vehicle.transform.origin;
        let spec = physics::BodySpec { layer: 1, mask: 1, ..Default::default() };
        game.world.world.add_body_ex(&physics::Shape::boxed(half), [c.x + at[0], c.y + at[1], c.z + at[2]], [0.0, 0.0, 0.0, 1.0], physics::Motion::Static, spec);
    };
    let sides = [([0.0, 0.0, 5.0], [9.0, 9.0, 0.5]), ([0.0, 0.0, -5.0], [9.0, 9.0, 0.5]), ([5.0, 0.0, 0.0], [0.5, 9.0, 9.0]), ([-5.0, 0.0, 0.0], [0.5, 9.0, 9.0])];
    for walls in [&sides[..1], &sides[1..2], &sides[..]] {
        let Some(mut game) = wreck_game() else { return };
        game.car.damage.thermal = true;
        let cfg = config::Config::defaults();
        game.chase = Some(game::camera::ChaseCamera::new(game::camera::ChaseParams::from_config(&cfg, 9.8)));
        game.cameras = Some(game::camera::CameraManager::new(&cfg, None));
        for (at, half) in walls {
            wall(&mut game, *at, *half);
        }
        game.car.damage.apply_loss(game.car.damage.hp);
        for tick in 0..(cfg.f64("wreck_page_delay_s") * 60.0) as usize {
            game.tick(&TickInput::default());
            assert!(game.systems.wrecked());
            let (car, eye) = (game.car.vehicle.transform.origin, game.view().unwrap().transform.origin);
            let hidden = game.world.world.cast_ray([car.x, car.y, car.z], [eye.x, eye.y, eye.z], 1, Some(game.car.id));
            assert!(hidden.is_none(), "{} walls, tick {tick}: the view is blocked", walls.len());
            if walls.len() == 1 {
                assert!((eye - car).length() > 0.9 * cfg.f64("wreck_orbit_m") as f32, "one wall leaves room for the full orbit");
            }
        }
    }
}
