//! A rally run on the real Hafren level: the stage is built on its roads, the car is held for the countdown, and driving the route to its end clears the stage.

use game::replay::Recording;
use game::world_systems::run::game::Screen;
use game::world_systems::run::Phase;
use game::{Game, LevelFiles, Spawn, TickInput};
use serde_json::{json, Value};

fn read(p: &str) -> Option<Vec<u8>> {
    std::fs::read(format!("{}/../../{p}", env!("CARGO_MANIFEST_DIR"))).ok()
}

fn load() -> Option<Game> {
    let (bake, level, buildings) = (read("tools/levels/hafren_5km.bake.bin")?, read("tools/levels/hafren_5km.json")?, read("tools/levels/hafren_5km.buildings.bin")?);
    let (setup_path, rec) = (parity::reference("car_setup.json")?, read("benchmark/runs/hafren.rec")?);
    let setup: Value = serde_json::from_slice(&std::fs::read(setup_path).unwrap()).unwrap();
    let rec = Recording::parse(&rec).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0).with_geometry(setup["wheels"].clone(), setup["body"].clone());
    let first = rec.pose(0).unwrap();
    let spawn = Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    Game::load(&LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 1).ok()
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
        let r = game.systems.run.as_ref().unwrap();
        let s = r.stage.as_ref().unwrap();
        (s.line.clone(), s.length_m, r.target_s)
    };
    assert!(length >= game.systems.run.as_ref().unwrap().params.stage_m(0) as f32 - 1.0, "the route is as long as asked");
    let at = game.car.vehicle.transform.origin;
    assert!(((at.x - line[0][0]).powi(2) + (at.z - line[0][1]).powi(2)).sqrt() < 5.0, "the car stands on the start of the route");
    let ghost = game.systems.run.as_ref().unwrap().ghost_line[0];
    assert!((at.x - ghost[0]).hypot(at.z - ghost[1]) < 0.01, "the ghost sets off from where the car waits");
    assert_eq!(game.systems.run.as_ref().unwrap().phase, Phase::Countdown);
    assert!(game.systems.run_tapes.len() < 40);
    assert_eq!(game.systems.run_screen, Screen::Roadmap, "the roadmap shows before the stage");
    assert_eq!(game.systems.run.as_ref().unwrap().opponent, opponent);
    game.run_key("go");
    let gas = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[0]);
    for _ in 0..60 {
        game.tick(&gas);
    }
    assert!(game.car.vehicle.linear_velocity.length() < 2.0, "the car is held while the countdown runs");
    for _ in 0..240 {
        game.tick(&gas);
    }
    assert_eq!(game.systems.run.as_ref().unwrap().phase, Phase::Driving);
    // Drive the route by putting the car on each sample in turn, well inside the target time.
    for (i, p) in line.iter().enumerate().step_by(8) {
        if game.systems.run.as_ref().unwrap().phase != Phase::Driving {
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
    let r = game.systems.run.as_ref().unwrap();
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
    game.car.damage.wheel_toe = [0.2; 4];
    game.car.damage.damper_wear = [0.2; 4];
    game.car.damage.engine_temp = 100.0;
    game.run_key("continue");
    let card = game.run_page().unwrap().entries.iter().map(|e| e.key.clone()).find(|k| k != "repair").unwrap();
    game.run_key(&card);
    game.run_key("run:take");
    assert_eq!(game.systems.run.as_ref().unwrap().phase, Phase::Countdown, "the next stage is on");
    assert_eq!((game.car.damage.wheel_toe, game.car.damage.damper_wear, game.car.damage.engine_temp), ([0.0; 4], [0.0; 4], 0.0), "a new stage starts with straight wheels, fresh dampers and a cool engine");
    game.dev_finish_stage();
    assert_eq!(game.systems.run.as_ref().unwrap().phase, Phase::Countdown, "nothing to skip before the stage is under way");
    game.run_key("go");
    for _ in 0..300 {
        game.tick(&TickInput::default());
    }
    game.dev_finish_stage();
    for _ in 0..4 {
        game.tick(&TickInput::default());
    }
    assert_eq!(game.systems.run.as_ref().unwrap().phase, Phase::Cleared, "the dev skip clears the stage");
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
        game.systems.run.as_ref()?.stage.as_ref().map(|s| s.line.clone())
    };
    let (Some(a), Some(b)) = (first_line(), first_line()) else { return };
    assert_eq!(a, b);
}
