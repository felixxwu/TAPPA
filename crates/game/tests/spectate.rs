//! Spectating in a lobby: which player the camera watches once this player's stage is over.

use game::world_systems::run::game::{delta_text, ghost_car, ghost_motion};
use game::world_systems::run::lobby::{Lobby, Msg, Pose};
use game::world_systems::run::{Params, Phase, Reason, Run};
use game::Game;
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;

fn game() -> Option<Game> {
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    Some(Game::new(gw, car))
}

fn lobby() -> Lobby {
    let mut l = Lobby::host("ABCD", "me", 1);
    for p in ["b", "c", "d"] {
        l.receive(p, Msg::Hello { level: 1, version: game::world_systems::run::lobby::PROTOCOL, bake: String::new() }, 0.0);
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
    g.systems.lobby.as_mut().unwrap().receive("c", Msg::Finished { id: "c".into(), stage: 0, beat: true, time: 5.0 }, 1.0);
    g.spectate_tick();
    assert_eq!(g.systems.spectate.as_deref(), Some("d"), "the next player after c in join order");
    g.systems.lobby.as_mut().unwrap().receive("d", Msg::GaveUp { id: "d".into(), stage: 0 }, 1.0);
    g.spectate_tick();
    assert_eq!(g.systems.spectate.as_deref(), Some("b"), "wraps round to the first still driving");
    g.systems.lobby.as_mut().unwrap().receive("b", Msg::Finished { id: "b".into(), stage: 0, beat: false, time: 7.0 }, 1.0);
    g.spectate_tick();
    assert_eq!(g.systems.spectate.as_deref(), Some("b"), "with nobody left it keeps the last one");
}

#[test]
fn the_watched_car_is_smoothed_between_messages_and_carries_its_gauges() {
    let Some(mut g) = game() else { return };
    g.systems.lobby = Some(lobby());
    g.systems.spectate = Some("b".into());
    let pose = |x: f32, rpm: f32, t: f64| Pose { id: "b".into(), t, pos: [x, 0.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0], rpm, gear: 3, hp: 0.5, ..Default::default() };
    let track = g.systems.remote.entry("b".into()).or_default();
    track.push(pose(0.0, 2000.0, 10.0), 10.0);
    track.push(pose(10.0, 4000.0, 10.2), 10.2);
    g.systems.net_now = 10.3;
    let p = g.spectate_pose().unwrap();
    assert!(p.pos[0] > 0.0 && p.pos[0] < 10.0, "drawn between the two messages, not jumping to the last: {}", p.pos[0]);
    assert!(p.rpm > 2000.0 && p.rpm < 4000.0);
    assert_eq!((p.gear, p.hp), (3, 0.5));
}

fn paced_run(g: &mut Game, phase: Phase, elapsed_s: f64) {
    let mut run = Run::new("car", "rival", 1.0, 7, Params::from_config(&g.config));
    run.phase = phase;
    run.elapsed_s = elapsed_s;
    run.ghost_line = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
    run.pace = (0..11).map(|i| i as f64).collect();
    run.target_s = 10.0;
    g.systems.run = Some(run);
}

fn friend(id: &str, t: f64, x: f32) -> Pose {
    Pose { id: id.into(), stage: 0, t, pos: [x, 0.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0], ..Default::default() }
}

#[test]
fn while_spectating_the_target_ghost_runs_on_the_watched_players_clock() {
    let Some(mut g) = game() else { return };
    paced_run(&mut g, Phase::Over(Reason::Wrecked), 1.0);
    g.systems.lobby = Some(lobby());
    g.systems.spectate = Some("b".into());
    g.systems.remote.entry("b".into()).or_default().push(friend("b", 4.0, 40.0), 10.0);
    g.systems.net_now = 10.0;
    let (clock, motion) = ghost_motion(&g).expect("the watched player's target ghost is drawn");
    assert_eq!(clock, 4.0, "not the player's own frozen clock of 1.0 s");
    assert!((motion.at[0] - 40.0).abs() < 1e-3, "the pace ghost is where it is at the watched clock: {:?}", motion.at);
    assert_eq!(ghost_car(&g), Some("rival"));
}

#[test]
fn each_watched_player_gets_their_own_target_ghost_and_delta() {
    let Some(mut g) = game() else { return };
    paced_run(&mut g, Phase::Over(Reason::Wrecked), 9.0);
    g.systems.lobby = Some(lobby());
    g.systems.remote.entry("b".into()).or_default().push(friend("b", 2.0, 20.0), 10.0);
    g.systems.remote.entry("c".into()).or_default().push(friend("c", 6.5, 60.0), 10.0);
    g.systems.net_now = 10.0;
    g.systems.spectate = Some("b".into());
    assert_eq!(ghost_motion(&g).unwrap().0, 2.0);
    assert!(g.spectate_pose().is_some(), "the watched friend's car is there alongside the target ghost");
    assert_eq!(g.spectate_delta().unwrap(), (delta_text(0.0), true));
    g.spectate_step(1);
    assert_eq!(g.systems.spectate.as_deref(), Some("c"));
    assert_eq!(ghost_motion(&g).unwrap().0, 6.5);
    assert!(g.spectate_pose().is_some());
    let (text, ahead) = g.spectate_delta().unwrap();
    assert_eq!(text, delta_text(0.5), "60 m is 6.0 s on the pace; the watched clock is 6.5 s");
    assert!(!ahead);
}

#[test]
fn spectating_shows_the_watched_delta_not_your_own() {
    let Some(mut g) = game() else { return };
    paced_run(&mut g, Phase::Driving, 1.0);
    g.systems.lobby = Some(lobby());
    g.systems.spectate = Some("b".into());
    g.systems.remote.entry("b".into()).or_default().push(friend("b", 4.5, 50.0), 10.0);
    g.systems.net_now = 10.0;
    assert!(g.run_hud().is_none(), "your own delta is hidden while spectating");
    let (text, ahead) = g.spectate_delta().unwrap();
    assert_eq!(text, delta_text(-0.5), "50 m is 5.0 s on the pace; the watched clock is 4.5 s");
    assert!(ahead);
    assert_eq!(g.spectate_hud().unwrap().0, "Spectating · Player 2");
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
    l.receive("b", Msg::Finished { id: "b".into(), stage: 0, beat: true, time: 5.0 }, 0.0);
    g.systems.lobby = Some(l);
    g.systems.run_screen = game::world_systems::run::game::Screen::Stage;
    assert!(g.lobby_wait_hud().unwrap().starts_with("A player finished · 0:"));
    g.systems.spectate = Some("c".into());
    assert_eq!(g.lobby_wait_hud(), None, "a spectator sees the wait under the spectating label instead");
}
