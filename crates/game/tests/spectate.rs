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
