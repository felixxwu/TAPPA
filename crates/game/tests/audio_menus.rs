//! Fitting a part, counting money and the lobby's comings and goings: each is heard once, when it happens.

use game::audio::{sounds, Audio};
use game::fitting;
use game::pages::results::Results;
use game::world_systems::run::game::Screen;
use game::world_systems::run::lobby::{Lobby, Msg, PROTOCOL};
use game::world_systems::run::{stage::Stage, Params, Phase, Run};
use game::Game;
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use serde_json::json;
use synth::mix::Command;

const IDS: [&str; 4] = ["fit_part", "lobby_join", "lobby_leave", "lobby_ready"];

fn heard(g: &mut Game) -> Vec<&'static str> {
    let id = |c| match c {
        Command::Shot(s) => IDS.into_iter().find(|id| sounds::shot(id).is_some_and(|row| row.parts == s.parts)),
        _ => None,
    };
    g.audio.take_commands().into_iter().filter_map(id).collect()
}

fn listening() -> Game {
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    g.audio = Audio::new(&g.config, 0, false, false);
    g
}

#[test]
fn each_garage_fit_sounds_once_and_a_refused_one_never() {
    let mut g = listening();
    let ids = g.catalogue_ids();
    let car = ids[0].clone();
    g.profile.cars = ids.iter().map(|id| json!(id)).collect();
    g.profile.money = 0;
    assert!(!g.buy_part(&car, "turbo") && !g.toggle_part(&car, "turbo"));
    assert!(!g.fit_engine(&car, &ids[1]));
    assert_eq!(heard(&mut g), [""; 0], "nothing was fitted");

    g.profile.money = i64::MAX / 4;
    assert!(g.buy_part(&car, "turbo"));
    assert_eq!(heard(&mut g), ["fit_part"], "bought and fitted in one go is one sound");
    assert!(!g.buy_part(&car, "turbo"));
    assert_eq!(heard(&mut g), [""; 0]);
    for _ in 0..2 {
        assert!(g.toggle_part(&car, "turbo"));
        assert_eq!(heard(&mut g), ["fit_part"]);
    }
    assert!(g.buy_part(&car, fitting::SWAP));
    assert_eq!(heard(&mut g), ["fit_part"]);
    let donor = g.swap_donors(&car)[0].clone();
    assert!(g.fit_engine(&car, &donor));
    assert_eq!(heard(&mut g), ["fit_part"]);
    assert!(!g.fit_engine(&car, "nobody"));
    assert_eq!(heard(&mut g), [""; 0]);
}

fn straight() -> Stage {
    let line: Vec<[f32; 2]> = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
    Stage { ids: (0..11).collect(), length_m: 100.0, line, exits: vec![] }
}

fn damage_report() -> Game {
    let mut g = listening();
    let car = g.catalogue_ids()[0].clone();
    g.profile.cars = vec![json!(car)];
    fitting::switch_to(&mut g, &car);
    let mut run = Run::new(&car, &car, 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.phase = Phase::Cleared;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Cleared;
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Damage);
    g.audio.take_commands();
    g
}

#[test]
fn a_draft_pick_sounds_once_when_it_is_taken() {
    let mut g = damage_report();
    g.run_key("damage:upgrade");
    g.systems.run_mut().unwrap().offer = vec!["engine".into()];
    g.run_key("run:take");
    g.run_key("tyres");
    g.run_key("engine");
    assert_eq!(heard(&mut g), [""; 0], "asking to take it, or for one not offered, fits nothing");
    g.run_key("run:take");
    assert_eq!(heard(&mut g), ["fit_part"]);
    g.run_key("run:take");
    assert_eq!(heard(&mut g), [""; 0]);
}

#[test]
fn a_repair_sounds_once_when_it_is_done() {
    let mut g = damage_report();
    g.run_key("damage:repair");
    assert_eq!(heard(&mut g), [""; 0], "a healthy car is asked about first");
    g.run_key("damage:repair");
    assert_eq!(heard(&mut g), ["fit_part"]);
    g.run_key("damage:repair");
    assert_eq!(heard(&mut g), [""; 0]);
}

fn hello() -> Msg {
    Msg::Hello { version: PROTOCOL, bake: String::new() }
}

fn members(ids: &[&str]) -> Msg {
    Msg::Members(ids.iter().map(|s| s.to_string()).collect())
}

fn hosting() -> Game {
    let mut g = listening();
    g.systems.enter_lobby(Lobby::host("K7Q2", "h"));
    g
}

fn guest() -> Game {
    let mut g = listening();
    g.systems.enter_lobby(Lobby::guest("K7Q2", "me", "h"));
    g
}

#[test]
fn a_host_hears_each_player_join_and_leave_once() {
    let mut g = hosting();
    g.lobby_joined("g1");
    assert_eq!(heard(&mut g), [""; 0], "connecting is not yet joining");
    g.lobby_receive("g1", hello());
    assert_eq!(heard(&mut g), ["lobby_join"]);
    g.lobby_receive("g1", hello());
    assert_eq!(heard(&mut g), [""; 0]);
    g.lobby_receive("g2", hello());
    assert_eq!(heard(&mut g), ["lobby_join"]);
    g.lobby_receive("g1", Msg::Leave);
    assert_eq!(heard(&mut g), ["lobby_leave"]);
    g.lobby_left("g1");
    assert_eq!(heard(&mut g), [""; 0]);
    g.lobby_left("g2");
    assert_eq!(heard(&mut g), ["lobby_leave"]);
}

#[test]
fn a_guest_hears_the_others_come_and_go_but_not_who_was_already_there() {
    let mut g = guest();
    g.lobby_joined("h");
    g.lobby_receive("h", members(&["h", "g1", "me"]));
    assert_eq!(heard(&mut g), [""; 0], "arriving is silent");
    g.lobby_receive("h", members(&["h", "g1", "me", "g2"]));
    assert_eq!(heard(&mut g), ["lobby_join"]);
    g.lobby_receive("h", members(&["h", "me", "g2"]));
    assert_eq!(heard(&mut g), ["lobby_leave"]);
    g.lobby_receive("h", members(&["h", "me", "g2"]));
    assert_eq!(heard(&mut g), [""; 0]);
}

#[test]
fn a_guest_hears_the_host_leave_once_and_nothing_when_turned_away() {
    let mut g = guest();
    g.lobby_receive("h", members(&["h", "me"]));
    g.lobby_receive("h", Msg::Leave);
    g.lobby_left("h");
    assert_eq!(heard(&mut g), ["lobby_leave"]);

    let mut g = guest();
    g.lobby_receive("h", Msg::Refused("Lobby is full".into()));
    assert_eq!(heard(&mut g), [""; 0]);
}

fn racing_lobby() -> Game {
    let mut lobby = Lobby::host("K7Q2", "h");
    for g in ["g1", "g2"] {
        lobby.receive(g, hello(), 0.0);
    }
    lobby.propose("rival", 1);
    lobby.accept("car");
    for g in ["g1", "g2"] {
        lobby.receive(g, Msg::Accept { car: "car".into() }, 0.0);
    }
    let mut g = listening();
    g.systems.enter_lobby(lobby);
    g
}

#[test]
fn a_host_hears_each_other_player_get_ready_once() {
    let mut g = racing_lobby();
    let ready = || Msg::Ready { stage: 0 };
    g.lobby_receive("g1", ready());
    assert_eq!(heard(&mut g), ["lobby_ready"]);
    g.lobby_receive("g1", ready());
    g.lobby_receive("stranger", ready());
    g.lobby_receive("h", ready());
    assert_eq!(heard(&mut g), [""; 0]);
    g.lobby_receive("g2", ready());
    assert_eq!(heard(&mut g), ["lobby_ready"]);
}

#[test]
fn your_own_ready_is_silent_and_so_is_a_split_screen_seats_copy_of_the_lobby() {
    let mut g = racing_lobby();
    g.systems.start_run(Run::new("car", "rival", 1.0, 3, Params::from_config(&g.config)));
    g.systems.run_screen = Screen::Ready;
    g.run_key("go");
    assert!(g.systems.lobby().unwrap().pressed_ready(0));
    assert_eq!(heard(&mut g), [""; 0]);

    let mut g = hosting();
    g.audio.seat = true;
    g.lobby_receive("g1", hello());
    g.lobby_receive("g1", Msg::Leave);
    assert_eq!(heard(&mut g), [""; 0]);
}

fn pay() -> Results {
    Results { stage: 1, stages: 3, time_s: Some(50.0), penalty_s: 0.0, target_s: 55.0, lines: vec![("a", 1000), ("b", 0)], purse: 4000, graph: Default::default() }
}

#[test]
fn money_is_counting_only_while_the_shown_amounts_change() {
    let r = pay();
    let counting: Vec<f32> = (0..600).map(|i| i as f32 / 60.0).filter(|&t| r.counted_on(t, t + 1.0 / 60.0)).collect();
    assert!(!counting.is_empty());
    let last = counting.last().copied().unwrap();
    assert!(last < 5.0, "it stops once everything has landed, not at {last}");
    assert!(!r.counted_on(0.0, 10.0), "skipping to the end is not counting");
    assert!(!r.counted_on(1.0, 1.0), "nor is painting the same moment again");
    assert!(!Results { lines: vec![("a", 0)], ..pay() }.counted_on(1.0, 1.1), "nor is nothing earned");
}
