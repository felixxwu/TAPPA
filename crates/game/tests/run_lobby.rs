//! Two games joined in one lobby, their messages carried between them: shared stages, group results, spectating and the host's calls.

use game::replay::Recording;
use game::world_systems::run::game::Screen;
use game::world_systems::run::lobby::{Lobby, Out};
use game::world_systems::run::{stage::Stage, Params, Phase, Run, REPAIR};
use game::world_systems::NetCmd;
use game::{Game, LevelFiles, Spawn, TickInput};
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

fn read(p: &str) -> Option<Vec<u8>> {
    std::fs::read(format!("{}/../../{p}", env!("CARGO_MANIFEST_DIR"))).ok()
}

/// A game on the real Hafren level, so stages are built on its roads.
fn level_game() -> Option<Game> {
    let (bake, level, buildings) = (read("tools/levels/hafren_5km.bake.bin")?, read("tools/levels/hafren_5km.json")?, read("tools/levels/hafren_5km.buildings.bin")?);
    let setup: Value = serde_json::from_slice(&std::fs::read(parity::reference("car_setup.json")?).unwrap()).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0).with_geometry(setup["wheels"].clone(), setup["body"].clone());
    let rec = Recording::parse(&read("benchmark/runs/hafren.rec")?).unwrap();
    let first = rec.pose(0).unwrap();
    let spawn = Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    Game::load(&LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 1).ok()
}

fn keys(g: &Game) -> Vec<String> {
    g.run_page().map(|p| p.entries.iter().chain(&p.footer).map(|e| e.key.clone()).filter(|k| !k.is_empty()).collect()).unwrap_or_default()
}

/// Carries every message each game queued to the other, until both are quiet.
fn pump(h: &mut Game, g: &mut Game) {
    loop {
        let (from_h, from_g) = (std::mem::take(&mut h.systems.net_out), std::mem::take(&mut g.systems.net_out));
        if from_h.is_empty() && from_g.is_empty() {
            return;
        }
        for o in from_h {
            let Out::Send { msg, .. } = o else { panic!("an event was left for the app: {o:?}") };
            g.lobby_receive("h", msg);
        }
        for o in from_g {
            let Out::Send { msg, .. } = o else { panic!("an event was left for the app: {o:?}") };
            h.lobby_receive("g", msg);
        }
    }
}

/// Puts the host `h` (at `levels.0`) and a guest `g` (at `levels.1`) in one lobby, each owning its first catalogue car.
fn link(h: &mut Game, g: &mut Game, levels: (i64, i64)) {
    for x in [&mut *h, &mut *g] {
        let car = x.catalogue_ids()[0].clone();
        x.profile.cars = vec![json!(car)];
        game::fitting::switch_to(x, &car);
        x.run_menu_boot();
    }
    h.systems.lobby = Some(Lobby::host("K7Q2", "h", levels.0));
    g.systems.lobby = Some(Lobby::guest("K7Q2", "g", "h", levels.1));
    h.lobby_joined("g");
    g.lobby_joined("h");
    pump(h, g);
}

fn press(x: &mut Game, key: &str) {
    x.run_key(key);
}

/// The host picks the first open rally and both pick their car; the lobby starts it.
fn pick_rally(h: &mut Game, g: &mut Game) {
    press(h, "start");
    let opponent = h.opponents().into_iter().find(|o| h.opponent_open(o)).expect("a rally open at level 1");
    press(h, &format!("opp:{opponent}"));
    pump(h, g);
    assert_eq!(h.systems.run_screen, Screen::Cars);
    assert_eq!(g.systems.run_screen, Screen::Invite, "the guest is asked to join");
    press(g, "accept");
    assert_eq!(g.systems.run_screen, Screen::Cars);
    assert_eq!(g.run_page().unwrap().title, h.run_page().unwrap().title, "the guest's car page names the same opponent");
    for x in [&mut *h, &mut *g] {
        let car = x.catalogue_ids()[0].clone();
        press(x, &format!("car:{car}"));
    }
    pump(h, g);
}

fn straight() -> Stage {
    let line: Vec<[f32; 2]> = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
    Stage { ids: (0..11).collect(), length_m: 100.0, line, exits: vec![] }
}

/// With no level to build stages on: a straight stage on the roadmap, both press Go and the lobby starts it.
fn racing() -> Option<(Game, Game)> {
    let (mut h, mut g) = (game()?, game()?);
    link(&mut h, &mut g, (1, 1));
    pick_rally(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        let mut p = Params::from_config(&x.config);
        p.retries = 1;
        let mut run = Run::new(&x.catalogue_ids()[0], "o", 1.0, 3, p);
        run.begin_stage(straight(), (0..11).map(f64::from).collect());
        run.ghost_line = run.stage.as_ref().unwrap().line.clone();
        x.systems.run = Some(run);
        x.systems.run_screen = Screen::Roadmap;
    }
    let start_title = |x: &Game| x.run_page().map(|p| p.entries[0].title.clone()).unwrap_or_default();
    press(&mut h, "go");
    pump(&mut h, &mut g);
    assert_eq!(h.systems.run_screen, Screen::Roadmap, "Go waits for everyone");
    assert_eq!(start_title(&h), "Waiting for others");
    assert_ne!(start_title(&g), "Waiting for others");
    press(&mut g, "go");
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        assert_eq!(x.systems.run_screen, Screen::Stage);
        x.systems.run.as_mut().unwrap().countdown_s = 0.0;
        x.tick(&TickInput::default());
        assert_eq!(x.systems.run.as_ref().unwrap().phase, Phase::Driving);
    }
    Some((h, g))
}

fn finish(x: &mut Game) {
    x.dev_finish_stage();
    x.tick(&TickInput::default());
}

fn wreck(x: &mut Game) {
    x.car.damage.hp = 0.0;
    x.systems.wrecked = true;
    x.tick(&TickInput::default());
}

fn line(x: &Game) -> Vec<[f32; 2]> {
    x.systems.run.as_ref().unwrap().stage.as_ref().unwrap().line.clone()
}

#[test]
fn lobby_players_drive_the_same_stage_after_different_draft_picks() {
    let (Some(mut h), Some(mut g)) = (level_game(), level_game()) else { return };
    link(&mut h, &mut g, (1, 1));
    pick_rally(&mut h, &mut g);
    for x in [&h, &g] {
        assert_eq!(x.systems.run_screen, Screen::Roadmap, "the rally started for both");
    }
    assert_eq!(line(&h), line(&g), "the first stage is the same road");
    press(&mut h, "go");
    press(&mut g, "go");
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        x.systems.run.as_mut().unwrap().countdown_s = 0.0;
        x.tick(&TickInput::default());
        finish(x);
    }
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        assert_eq!(x.systems.run_screen, Screen::Finish);
        for _ in 0..3 {
            if x.systems.run_screen != Screen::Draft {
                press(x, "continue");
            }
        }
        assert_eq!(x.systems.run_screen, Screen::Draft);
    }
    press(&mut h, REPAIR);
    let card = keys(&g).into_iter().find(|k| k != REPAIR).expect("a card on offer");
    press(&mut g, &card);
    press(&mut g, "run:take");
    for x in [&h, &g] {
        assert_eq!(x.systems.run_screen, Screen::Roadmap);
    }
    assert_ne!(h.systems.run.as_ref().unwrap().taken, g.systems.run.as_ref().unwrap().taken, "they drafted differently");
    assert_eq!(line(&h), line(&g), "and still drive the same second stage");
}

#[test]
fn a_stage_beaten_by_one_player_clears_it_for_both() {
    let Some((mut h, mut g)) = racing() else { return };
    let money = g.profile.money;
    finish(&mut h);
    pump(&mut h, &mut g);
    assert_eq!(h.systems.run_screen, Screen::Waiting, "the host waits for the guest");
    wreck(&mut g);
    pump(&mut h, &mut g);
    assert_eq!(h.systems.run_screen, Screen::Finish);
    assert_eq!(g.systems.run_screen, Screen::Finish, "the guest's wreck is cleared by the host's finish");
    let pay = &g.systems.run.as_ref().unwrap().pay;
    assert_eq!(pay.fast, 0, "no speed bonus for a stage someone else beat");
    assert!(pay.stage > 0);
    assert!(g.profile.money > money, "the stage pay is paid");
}

#[test]
fn a_wreck_in_a_lobby_spectates_instead_of_failing() {
    let Some((mut h, mut g)) = racing() else { return };
    let money = g.profile.money;
    wreck(&mut g);
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Waiting);
    assert!(g.run_page().is_none(), "no menu over the player being watched");
    assert_eq!(g.systems.spectate.as_deref(), Some("h"));
    assert_eq!(g.profile.money, money, "nothing is paid until the stage is settled");
    assert_eq!(h.systems.run_screen, Screen::Stage, "the host drives on");
}

#[test]
fn the_rally_list_opens_only_what_the_lowest_level_can_race() {
    let (Some(mut h), Some(mut g)) = (game(), game()) else { return };
    let Some(locked) = h.opponents().into_iter().find(|o| h.car_level(o) > 1) else { return };
    h.systems.lobby = Some(Lobby::host("K7Q2", "h", 99));
    assert!(h.opponent_open(&locked), "alone the host's own level counts");
    link(&mut h, &mut g, (99, 1));
    assert!(!h.opponent_open(&locked), "with a level 1 guest the rally is shut");
    press(&mut h, "start");
    let entry = h.run_page().unwrap().entries.into_iter().find(|e| e.key == format!("opp:{locked}")).unwrap();
    assert!(entry.greyed);
    press(&mut h, &format!("opp:{locked}"));
    pump(&mut h, &mut g);
    assert_eq!(h.systems.run_screen, Screen::Opponents, "a shut rally can't be proposed");
    assert_ne!(g.systems.run_screen, Screen::Invite);
}

#[test]
fn only_the_host_decides_a_retry() {
    let Some((mut h, mut g)) = racing() else { return };
    wreck(&mut g);
    wreck(&mut h);
    pump(&mut h, &mut g);
    for x in [&h, &g] {
        assert_eq!(x.systems.run_screen, Screen::Failed);
    }
    press(&mut g, "retry");
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Failed, "a guest's retry does nothing");
    assert_eq!(h.systems.run_screen, Screen::Failed);
    press(&mut h, "retry");
    pump(&mut h, &mut g);
    for x in [&h, &g] {
        assert_eq!(x.systems.run_screen, Screen::Roadmap, "both drive the stage again");
        assert_eq!(x.systems.run.as_ref().unwrap().retries_left, 0);
    }
}

#[test]
fn a_dropped_host_ends_the_run_with_a_message() {
    let Some((_h, mut g)) = racing() else { return };
    g.lobby_left("h");
    assert!(g.systems.lobby.is_none());
    assert!(g.systems.run.is_none(), "the run is left");
    assert!(g.systems.lobby_error.is_some());
    assert_eq!(g.systems.run_screen, Screen::Multiplayer, "where the message shows");
    assert_eq!(g.systems.net_cmd, Some(NetCmd::Leave));
    assert!(g.systems.remote.is_empty());
}
