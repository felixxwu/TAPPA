//! `Game::tick` on a flat ground with a synthetic car, the event diff on hand-built snapshots (port of `test_game_trace.gd`) and the recording reader.

use game::replay::{Recording, STRIDE};
use game::trace::{self, ActHost};
use game::{Game, TickInput};
use physics::car::{Car, CarInput};
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GodotWorld;
use physics::Shape;
use serde_json::{json, Value};

fn flat_car() -> Option<(GodotWorld, Car)> {
    let template: Value = serde_json::from_slice(&std::fs::read(parity::reference("car_setup.json")?).unwrap()).unwrap();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GodotWorld::new();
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

fn state() -> Value {
    json!({
        "money": 100, "delivery": {}, "done": [], "cars": ["a"], "parts": {"a": []},
        "weather": "dry", "weather_setting": "dry", "discovered": 3, "discovery_hash": "h0", "rally": "",
        "beeps": [], "hp": 1000.0, "engine_temp": 90.0, "wrecked": false,
        "engine_sfx": {"bov": false, "nitrous": false, "emptied": false, "misfires": 0, "limiter_cuts": 0},
    })
}

fn with(changes: Value) -> Value {
    let mut s = state();
    for (k, v) in changes.as_object().unwrap() {
        s[k] = v.clone();
    }
    s
}

fn kinds(events: &[game::GameEvent]) -> Vec<&str> {
    events.iter().map(|e| e.kind.as_str()).collect()
}

#[test]
fn equal_states_give_no_events() {
    assert!(trace::diff(&state(), &state(), 5).is_empty());
}

#[test]
fn each_kind_fires_once_on_its_change_with_the_tick() {
    let changes = [
        ("money", json!({"money": 150})),
        ("delivery_started", json!({"delivery": {"to": "B", "key": "k"}})),
        ("delivered", json!({"done": ["k"]})),
        ("bought_car", json!({"cars": ["a", "b"]})),
        ("bought_part", json!({"parts": {"a": ["turbo"]}})),
        ("weather", json!({"weather": "rain"})),
        ("discovered", json!({"discovered": 4, "discovery_hash": "h1"})),
        ("rally", json!({"rally": "Hafren"})),
        ("hp", json!({"hp": 900.0})),
        ("engine_temp", json!({"engine_temp": 91.0})),
        ("wrecked", json!({"wrecked": true})),
        ("beep", json!({"beeps": [{"hz": 0.0, "sec": 0.0, "db": 0.0}]})),
        ("engine_sfx", json!({"engine_sfx": {"bov": true, "nitrous": false, "emptied": false, "misfires": 0, "limiter_cuts": 0}})),
    ];
    for (kind, change) in changes {
        let events = trace::diff(&state(), &with(change), 42);
        assert_eq!(kinds(&events), [kind], "{kind}");
        assert_eq!(events[0].tick, 42, "{kind}");
    }
}

#[test]
fn an_integer_and_the_same_float_are_not_a_change() {
    assert!(trace::diff(&state(), &with(json!({"money": 100.0})), 1).is_empty());
}

#[test]
fn picking_up_a_delivery_fires_once() {
    let started = with(json!({"delivery": {"to": "B", "key": "k"}}));
    let loaded = with(json!({"delivery": {"to": "B", "key": "k", "cargo_hp": 100.0}}));
    assert_eq!(kinds(&trace::diff(&started, &loaded, 1)), ["picked_up"]);
    assert!(trace::diff(&loaded, &loaded, 2).is_empty());
}

#[test]
fn completing_a_delivery_pays_and_does_not_report_a_drop() {
    let on = with(json!({"delivery": {"to": "B", "key": "k", "cargo_hp": 100.0}}));
    let done = with(json!({"money": 200, "done": ["k"]}));
    assert_eq!(kinds(&trace::diff(&on, &done, 1)), ["money", "delivered"]);
}

#[test]
fn dropping_a_delivery_is_reported() {
    let on = with(json!({"delivery": {"to": "B", "key": "k"}}));
    assert_eq!(kinds(&trace::diff(&on, &state(), 1)), ["delivery_dropped"]);
}

#[test]
fn event_order_is_stable() {
    let now = with(json!({"money": 1, "rally": "R", "hp": 1.0, "weather": "fog", "cars": ["a", "c"]}));
    let first = trace::diff(&state(), &now, 7);
    assert_eq!(kinds(&first), ["money", "bought_car", "weather", "rally", "hp"]);
    assert_eq!(trace::diff(&state(), &now, 7), first);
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
    fn start_delivery(&mut self, t: usize, d: usize) {
        self.0.push(format!("delivery {t} {d}"));
    }
    fn buy_part(&mut self, s: usize, i: usize) {
        self.0.push(format!("part {s} {i}"));
    }
    fn buy_car(&mut self, s: usize, i: usize) {
        self.0.push(format!("car {s} {i}"));
    }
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
    trace::act(&mut log, &json!({"tick": 1, "do": "buy_part", "args": {"shop": 2, "item": 3}})).unwrap();
    trace::act(&mut log, &json!({"tick": 1, "do": "money", "args": {"amount": 50}})).unwrap();
    assert_eq!(log.0, ["part 2 3", "money 50"]);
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
fn the_recorded_hafren_drive_decodes() {
    let Ok(bytes) = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../benchmark/runs/hafren_free.rec")) else { return };
    let rec = Recording::parse(&bytes).unwrap();
    assert!(!rec.is_empty());
    assert_eq!(rec.ticks.len() % STRIDE, 0);
}

fn quiet_game() -> Option<Game> {
    let (gw, car) = flat_car()?;
    Some(Game::new(gw, car))
}

#[test]
fn a_change_made_during_a_tick_is_reported_at_the_next_tick() {
    let Some(mut game) = quiet_game() else { return };
    game.profile.money = 10;
    game.tick(&TickInput::default());
    assert!(game.events.is_empty(), "tick 0 only sets the baseline");
    game.profile.money = 25;
    game.tick(&TickInput::default());
    assert_eq!(kinds(&game.events), ["money"]);
    assert_eq!(game.events[0].tick, 1);
}

#[test]
fn a_scripted_step_runs_after_the_diff_so_its_effect_shows_a_tick_later() {
    let Some(mut game) = quiet_game() else { return };
    game.script = vec![json!({"tick": 2, "do": "money", "args": {"amount": 50}})];
    for _ in 0..3 {
        game.tick(&TickInput::default());
    }
    assert!(game.events.is_empty(), "the step ran during tick 2, after tick 2's diff");
    game.tick(&TickInput::default());
    assert_eq!(kinds(&game.events), ["money"]);
    assert_eq!(game.events[0].tick, 3);
    assert_eq!(game.profile.money, 50);
}

#[test]
fn the_snapshot_reads_money_cars_and_parts_from_the_profile() {
    let mut profile = game::Profile::default();
    profile.money = 70;
    profile.cars = vec![json!("a")];
    let now = trace::read(&profile, &Default::default());
    assert_eq!(now["money"], 70);
    assert_eq!(now["cars"], json!(["a"]));
}

#[test]
fn loading_garbage_level_files_is_an_error_not_a_panic() {
    let Some(setup) = std::fs::read(parity::reference("car_setup.json").unwrap_or_default()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0).with_geometry(setup["wheels"].clone(), setup["body"].clone());
    let files = game::LevelFiles { bake: b"nope", level: b"{}", buildings: b"" };
    assert!(Game::load(&files, cfg, &car, game::Spawn { pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0] }, 1).is_err());
}

#[test]
fn the_loaded_level_holds_the_car_up_and_builds_its_own_ground() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let read = |p: &str| std::fs::read(format!("{root}/{p}")).ok();
    let (Some(setup_path), Some(bake), Some(level), Some(buildings), Some(rec)) = (
        parity::reference("car_setup.json"),
        read("tools/levels/hafren_5km.bake.bin"),
        read("tools/levels/hafren_5km.json"),
        read("tools/levels/hafren_5km.buildings.bin"),
        read("benchmark/runs/hafren.rec"),
    ) else {
        return;
    };
    let setup: Value = serde_json::from_slice(&std::fs::read(setup_path).unwrap()).unwrap();
    let rec = Recording::parse(&rec).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0).with_geometry(setup["wheels"].clone(), setup["body"].clone());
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
fn a_new_player_s_start_shop_has_its_near_ground_built_before_the_intro() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let read = |p: &str| std::fs::read(format!("{root}/{p}")).ok();
    let (Some(setup_path), Some(bake), Some(level), Some(buildings), Some(rec)) = (
        parity::reference("car_setup.json"),
        read("tools/levels/hafren_5km.bake.bin"),
        read("tools/levels/hafren_5km.json"),
        read("tools/levels/hafren_5km.buildings.bin"),
        read("benchmark/runs/hafren.rec"),
    ) else {
        return;
    };
    let setup: Value = serde_json::from_slice(&std::fs::read(setup_path).unwrap()).unwrap();
    let rec = Recording::parse(&rec).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0).with_geometry(setup["wheels"].clone(), setup["body"].clone());
    let first = rec.pose(0).unwrap();
    let spawn = game::Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    let mut game = Game::load(&game::LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 1).unwrap();
    game.profile.cars.clear();
    game.begin_tutorial();
    let Some(shop) = game.start_shop() else { return };
    let c = game.shop_centre(shop).unwrap();
    let near = game.streamer.as_ref().unwrap().chunks.iter().any(|((level, _), ch)| {
        let (j, o) = (&ch.job, ch.job.origin);
        *level == terrain::Level::Near as u8 && (c.x - o[0]) >= 0.0 && (c.x - o[0]) as f64 <= j.size_m && (c.z - o[1]) >= 0.0 && (c.z - o[1]) as f64 <= j.size_m
    });
    assert!(near, "the shop's near ground must be built when the intro starts, or the shop floats over coarse terrain");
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
fn a_shop_opens_only_when_the_car_has_stopped_beside_it() {
    let Some(mut game) = quiet_game() else { return };
    let here = [game.car.vehicle.transform.origin.x as f64, game.car.vehicle.transform.origin.z as f64];
    game.systems.shop_points = vec![[here[0] + 5000.0, here[1]], here];
    assert_eq!(game.shop_at(), Some(1));
    game.paused = true;
    assert_eq!(game.shop_at(), None, "not while a menu is up");
    game.paused = false;
    game.systems.shop_points = vec![[here[0] + 5000.0, here[1]]];
    assert_eq!(game.shop_at(), None, "too far away");
}

#[test]
fn the_dispatcher_waits_for_a_stop_at_the_point_and_a_shop_pulled_up_at() {
    let Some(mut game) = quiet_game() else { return };
    let here = [game.car.vehicle.transform.origin.x as f64, game.car.vehicle.transform.origin.z as f64];
    game.systems.points = vec![here];
    assert!(!game.pickup_waits(0), "nothing to greet yet");
    game.systems.tutorial.greet_at_pickup = true;
    assert!(game.pickup_waits(0), "no shop yet");
    game.entered_shop();
    assert!(!game.pickup_waits(0));
    game.paused = true;
    assert!(game.pickup_waits(0), "only once stopped there, which a menu or a map breaks");
}

fn parked(car: &str, x: f32) -> game::yard::YardCar {
    let size = game::yard::CarSize { lo: [-1.0, 0.0, -2.0], hi: [1.0, 1.5, 2.0] };
    game::yard::YardCar { shop: 0, car: car.into(), pos: [x, 0.0, 0.0], yaw: 0.0, size }
}

#[test]
fn a_for_sale_car_leaves_once_its_model_is_owned() {
    let Some(mut game) = quiet_game() else { return };
    game.set_yard(vec![parked("a", 10_000.0), parked("b", 20_000.0)]);
    assert_eq!(game.systems.yard.hidden(), [false, false]);
    game.profile.cars.push(serde_json::json!("a"));
    game.sync_yard();
    assert_eq!(game.systems.yard.hidden(), [true, false], "only the owned model leaves");
}

#[test]
fn an_owned_model_is_not_parked_when_the_yard_is_set() {
    let Some(mut game) = quiet_game() else { return };
    game.profile.cars.push(serde_json::json!("a"));
    game.set_yard(vec![parked("a", 10_000.0), parked("b", 20_000.0)]);
    assert_eq!(game.systems.yard.hidden(), [true, false]);
}

fn cargo_game() -> Option<Game> {
    let mut game = quiet_game()?;
    for _ in 0..150 {
        game.tick(&TickInput::default());
    }
    game.car.damage.max_hp = 100.0;
    game.car.damage.hp = 100.0;
    game.trace_state.delivery = json!({"to": "B", "key": "k", "cargo": "Post", "kg": 10.0, "cargo_hp": 100.0});
    Some(game)
}

#[test]
fn cargo_loses_the_same_share_of_its_health_as_the_car_loses_of_its_hp() {
    let Some(mut game) = cargo_game() else { return };
    let before = game.car.damage.impact_loss_total;
    game.car.damage.impact_loss_total += 30.0;
    game.tick(&TickInput::default());
    let loss = game.car.damage.impact_loss_total - before;
    let hp = game.trace_state.delivery["cargo_hp"].as_f64().unwrap();
    assert!((hp - (100.0 - loss / game.car.damage.max_hp * 100.0)).abs() < 1e-9, "cargo_hp {hp} after losing {loss}");
    assert!(hp < 100.0);
    game.tick(&TickInput::default());
    assert_eq!(game.trace_state.delivery["cargo_hp"].as_f64().unwrap(), hp, "no new impact, no new cargo damage");
}

#[test]
fn cargo_destroyed_fails_the_delivery() {
    let Some(mut game) = cargo_game() else { return };
    game.car.damage.impact_loss_total += 500.0;
    game.tick(&TickInput::default());
    assert_eq!(game.trace_state.delivery, json!({}), "cargo at 0 ends the delivery");
}

#[test]
fn a_car_at_zero_hp_wrecks_losing_its_cargo_then_respawns_mended() {
    let Some(mut game) = cargo_game() else { return };
    game.car.damage.thermal = true;
    let hp = game.car.damage.hp;
    game.car.damage.apply_loss(hp);
    game.tick(&TickInput::default());
    assert!(game.systems.wrecked && game.car.drivetrain.engine.killed && !game.driverless());
    assert_eq!(game.trace_state.delivery, json!({}), "the cargo is lost with the car");
    let delay = (game.config.f64("wreck_page_delay_s") * 60.0) as usize + 2;
    for _ in 0..delay {
        game.tick(&TickInput::default());
    }
    assert!(game.driverless() && game.systems.wrecked);
    game.respawn();
    game.tick(&TickInput::default());
    assert!(!game.systems.wrecked && !game.car.drivetrain.engine.killed);
    assert_eq!(game.car.damage.hp, game.car.damage.max_hp);
}
