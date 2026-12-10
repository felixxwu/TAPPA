//! Spectating in a lobby: which player the camera watches once this player's stage is over.

use game::world_systems::run::lobby::{Lobby, Msg};
use game::Game;
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GodotWorld;
use physics::Shape;
use serde_json::Value;

fn game() -> Option<Game> {
    let template: Value = serde_json::from_slice(&std::fs::read(parity::reference("car_setup.json")?).unwrap()).unwrap();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GodotWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    Some(Game::new(gw, car))
}

/// A host lobby of me, b, c and d, on stage 0, where I have given up and the rest still drive.
fn lobby() -> Lobby {
    let mut l = Lobby::host("ABCD", "me", 1);
    for p in ["b", "c", "d"] {
        l.receive(p, Msg::Hello { level: 1, version: game::world_systems::run::lobby::PROTOCOL }, 0.0);
    }
    l.propose("rival", 7);
    l.accept("car");
    for p in ["b", "c", "d"] {
        l.receive(p, Msg::Accept { car: "car".into() }, 0.0);
    }
    l.ready(0);
    for p in ["b", "c", "d"] {
        l.receive(p, Msg::Ready { stage: 0 }, 0.0);
    }
    l.gave_up(0, 0.0);
    assert_eq!(l.still_driving(), ["b", "c", "d"]);
    l
}

#[test]
fn spectating_cycles_through_players_still_driving() {
    let Some(mut g) = game() else { return };
    g.systems.lobby = Some(lobby());
    g.systems.spectate = Some("b".into());
    let mut seen = vec![];
    for _ in 0..3 {
        g.spectate_step(1);
        seen.push(g.systems.spectate.clone().unwrap());
    }
    assert_eq!(seen, ["c", "d", "b"]);
    g.spectate_step(-1);
    assert_eq!(g.systems.spectate.as_deref(), Some("d"));
    assert_eq!(g.spectate_hud().unwrap().0, "Spectating · Player 4");
}

#[test]
fn spectating_moves_on_when_that_player_finishes() {
    let Some(mut g) = game() else { return };
    g.systems.lobby = Some(lobby());
    g.systems.spectate = Some("c".into());
    g.systems.lobby.as_mut().unwrap().receive("c", Msg::Finished { id: "c".into(), stage: 0, beat: true }, 1.0);
    g.spectate_tick();
    assert_eq!(g.systems.spectate.as_deref(), Some("d"), "the next player after c in join order");
    g.systems.lobby.as_mut().unwrap().receive("d", Msg::GaveUp { id: "d".into(), stage: 0 }, 1.0);
    g.spectate_tick();
    assert_eq!(g.systems.spectate.as_deref(), Some("b"), "wraps round to the first still driving");
    g.systems.lobby.as_mut().unwrap().receive("b", Msg::Finished { id: "b".into(), stage: 0, beat: false }, 1.0);
    g.spectate_tick();
    assert_eq!(g.systems.spectate.as_deref(), Some("b"), "with nobody left it keeps the last one");
}

#[test]
fn the_watched_car_is_smoothed_between_messages_and_carries_its_gauges() {
    use game::world_systems::run::lobby::Pose;
    let Some(mut g) = game() else { return };
    g.systems.lobby = Some(lobby());
    g.systems.spectate = Some("b".into());
    let pose = |x: f32, rpm: f32| Pose { id: "b".into(), pos: [x, 0.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0], rpm, gear: 3, hp: 0.5, ..Default::default() };
    let track = g.systems.remote.entry("b".into()).or_default();
    track.push(pose(0.0, 2000.0), 10.0);
    track.push(pose(10.0, 4000.0), 10.2);
    g.systems.net_now = 10.2;
    let p = g.spectate_pose().unwrap();
    assert!(p.pos[0] > 0.0 && p.pos[0] < 10.0, "drawn between the two messages, not jumping to the last: {}", p.pos[0]);
    assert!(p.rpm > 2000.0 && p.rpm < 4000.0);
    assert_eq!((p.gear, p.hp), (3, 0.5));
}

#[test]
fn an_older_pose_without_gauges_still_reads() {
    let old = r#"{"id":"b","car":"c","stage":0,"t":1.0,"pos":[0,0,0],"rot":[0,0,0,1],"speed":3.0,"steer":0.0}"#;
    let p: game::world_systems::run::lobby::Pose = serde_json::from_str(old).unwrap();
    assert_eq!(p.rpm, 0.0);
}

#[test]
fn a_menu_in_a_lobby_does_not_pause_the_world() {
    let Some(mut g) = game() else { return };
    g.systems.roam = Some(Default::default());
    g.hold_for_menu(true);
    assert!(g.paused, "alone, the menu pauses");
    g.systems.lobby = Some(lobby());
    g.hold_for_menu(true);
    assert!(!g.paused, "in a lobby the others are still driving");
}

#[test]
fn players_still_driving_see_how_long_is_left_once_someone_finishes() {
    let Some(mut g) = game() else { return };
    let mut l = lobby();
    l.receive("b", Msg::Finished { id: "b".into(), stage: 0, beat: true }, 0.0);
    g.systems.lobby = Some(l);
    g.systems.run_screen = game::world_systems::run::game::Screen::Stage;
    assert!(g.lobby_wait_hud().unwrap().starts_with("A player finished · 0:"));
    g.systems.spectate = Some("c".into());
    assert_eq!(g.lobby_wait_hud(), None, "a spectator sees the wait under the spectating label instead");
}
