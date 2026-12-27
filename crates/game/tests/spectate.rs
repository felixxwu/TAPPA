//! Spectating in a lobby: which player the camera watches once this player's stage is over.

use game::world_systems::run::game::{ghost_car, ghost_motion};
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

fn out_of_the_stage(g: &Game) -> Run {
    let mut run = Run::new(&g.catalogue_ids()[0], "o", 1.0, 3, Params::from_config(&g.config));
    run.phase = Phase::Over(Reason::Wrecked);
    run
}

fn watch(g: &mut Game, player: &str) {
    if g.systems.run().is_none() {
        g.systems.start_run(out_of_the_stage(g));
    }
    g.systems.watch(player);
}

fn lobby() -> Lobby {
    let mut l = Lobby::host("ABCD", "me");
    for p in ["b", "c", "d"] {
        l.receive(p, Msg::Hello { version: game::world_systems::run::lobby::PROTOCOL, bake: String::new() }, 0.0);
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
    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    let mut seen = vec![];
    for _ in 0..3 {
        g.spectate_step(1);
        seen.push(g.systems.spectating().unwrap().to_string());
    }
    assert_eq!(seen, ["c", "d", "b"]);
    g.spectate_step(-1);
    assert_eq!(g.systems.spectating(), Some("d"));
    assert_eq!(g.spectate_hud().unwrap().0, "Spectating · Player 4");
}

#[test]
fn spectating_moves_on_when_that_player_finishes() {
    let Some(mut g) = game() else { return };
    g.systems.enter_lobby(lobby());
    watch(&mut g, "c");
    g.systems.lobby_mut().unwrap().receive("c", Msg::Finished { id: "c".into(), stage: 0, beat: true, time: 5.0 }, 1.0);
    g.spectate_tick();
    assert_eq!(g.systems.spectating(), Some("d"), "the next player after c in join order");
    g.systems.lobby_mut().unwrap().receive("d", Msg::GaveUp { id: "d".into(), stage: 0 }, 1.0);
    g.spectate_tick();
    assert_eq!(g.systems.spectating(), Some("b"), "wraps round to the first still driving");
    g.systems.lobby_mut().unwrap().receive("b", Msg::Finished { id: "b".into(), stage: 0, beat: false, time: 7.0 }, 1.0);
    g.spectate_tick();
    assert_eq!(g.systems.spectating(), Some("b"), "with nobody left it keeps the last one");
}

#[test]
fn the_watched_car_is_smoothed_between_messages_and_carries_its_gauges() {
    let Some(mut g) = game() else { return };
    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    let pose = |x: f32, rpm: f32, t: f64| Pose { id: "b".into(), t, pos: [x, 0.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0], rpm, gear: 3, hp: 0.5, ..Default::default() };
    let track = g.systems.remote_mut().unwrap().entry("b".into()).or_default();
    track.push(pose(0.0, 2000.0, 10.0), 10.0);
    track.push(pose(10.0, 4000.0, 10.2), 10.2);
    g.systems.net_now = 10.3;
    let p = g.spectate_pose().unwrap();
    assert!(p.pos[0] > 0.0 && p.pos[0] < 10.0, "drawn between the two messages, not jumping to the last: {}", p.pos[0]);
    assert!(p.rpm > 2000.0 && p.rpm < 4000.0);
    assert_eq!((p.gear, p.hp), (3, 0.5));
}

#[test]
fn a_watched_player_on_nitrous_shows_it_and_what_they_do_not_send_stays_blank() {
    let Some(mut g) = game() else { return };
    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    for (t, nitrous) in [(10.0, true), (20.0, false)] {
        g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(Pose { nitrous, t, ..friend("b", 4.0, 40.0) }, t);
        g.systems.net_now = t;
        let shown = g.shown_car();
        assert!(shown.watched);
        assert_eq!(shown.body.nitrous_delivering, nitrous);
        assert_eq!((shown.boost, shown.nitrous, shown.abs), (None, None, None), "turbo gauge, bottle level and ABS light");
        assert!(shown.damage.is_none(), "only the health is sent");
    }
}

#[test]
fn a_wrecked_player_sees_the_watched_cars_health_not_their_own_damage() {
    use game::hud::hud::{gauge_color, Hud, HP_HUE_FULL};
    let Some(mut g) = game() else { return };
    g.config.set("hud_hp_enabled", config::Value::Bool(true)).unwrap();
    g.car.damage.thermal = true;
    g.car.damage.cooling_broken = true;
    let mut hud = Hud::default();
    hud.update_health(&g, 0.016);
    assert_eq!(hud.cooling_text, "RADIATOR DAMAGED");
    g.car.damage.hp = 0.0;
    hud.update_health(&g, 10.0);
    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(Pose { hp: 1.0, ..friend("b", 4.0, 40.0) }, 10.0);
    g.systems.net_now = 10.0;
    hud.update_health(&g, 0.016);
    assert_eq!(hud.dial.hp, 1.0);
    assert_eq!(hud.dial.hp_color, gauge_color(HP_HUE_FULL), "an undamaged car's rim is green and steady");
    assert_eq!(hud.cooling_text, "", "the radiator warning belongs to the parked car");
    assert!(hud.dial.temp < 0.0 && !hud.dial.overheating);
    assert_eq!(hud.impact_flash, 0.0);
}

#[test]
fn the_rev_counter_is_marked_for_the_watched_cars_engine() {
    use game::hud::{dial::scale_for, hud::Hud};
    let Some(mut g) = game() else { return };
    let own = g.car.drivetrain.engine.config.redline_rpm as f32;
    let watched = own + 3000.0;
    let mut hud = Hud::default();
    hud.update_gauges(&g);
    assert_eq!((hud.dial.redline_rpm, hud.dial.scale_rpm), (own, scale_for(own)));
    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(Pose { rpm: watched - 100.0, redline: watched, gear: 3, ..friend("b", 4.0, 40.0) }, 10.0);
    g.systems.net_now = 10.0;
    hud.update_gauges(&g);
    assert_eq!((hud.dial.rpm, hud.dial.gear_text.as_str()), (watched - 100.0, "3"));
    assert_eq!((hud.dial.redline_rpm, hud.dial.scale_rpm), (watched, scale_for(watched)));
    g.systems.remote_mut().unwrap().insert("b".into(), Default::default());
    g.systems.remote_mut().unwrap().get_mut("b").unwrap().push(Pose { rpm: 2000.0, ..friend("b", 4.0, 40.0) }, 10.0);
    hud.update_gauges(&g);
    assert_eq!(hud.dial.redline_rpm, own, "a player on an older build sends no redline");
}

#[test]
fn everything_about_the_shown_car_comes_from_the_watched_player() {
    let Some(mut g) = game() else { return };
    let own = g.shown_car();
    assert!(!own.watched && own.damage.is_some());
    assert_eq!((own.body.transform, own.gear), (g.car.vehicle.transform, g.car.drivetrain.engine.gear));

    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    g.systems.net_now = 10.2;
    let track = g.systems.remote_mut().unwrap().entry("b".into()).or_default();
    for (t, x) in [(4.0, 40.0), (4.1, 42.0), (4.2, 44.0)] {
        track.push(Pose { speed: 20.0, rpm: 5000.0, redline: 9000.0, gear: 4, hp: 0.25, ..friend("b", t, x) }, t + 6.0);
    }
    let car = g.shown_car();
    assert!(car.watched && car.body.transform.origin.x >= 40.0);
    assert!(car.body.velocity.x > 0.0, "it is moving, though the player's own car is parked");
    assert_eq!((car.speed_mps, car.rpm, car.redline_rpm, car.gear, car.health), (20.0, 5000.0, 9000.0, 4, 0.25));
    assert!(car.damage.is_none() && car.boost.is_none() && car.nitrous.is_none() && car.abs.is_none(), "not sent, so never the parked car's");
}

#[test]
fn the_hud_reads_the_shown_car_never_the_players_own() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/hud");
    let reads_own = |p: &std::path::Path| std::fs::read_to_string(p).unwrap().contains("game.car.");
    let files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    let wrong: Vec<_> = files.iter().filter(|p| reads_own(p)).collect();
    assert!(!files.is_empty() && wrong.is_empty(), "use Game::shown_car, which is the watched player's car while spectating: {wrong:?}");
}

fn paced_run(g: &mut Game, phase: Phase, elapsed_s: f64) {
    let mut run = Run::new("car", "rival", 1.0, 7, Params::from_config(&g.config));
    run.phase = phase;
    run.elapsed_s = elapsed_s;
    run.ghost_line = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
    run.pace = (0..11).map(|i| i as f64).collect();
    run.target_s = 10.0;
    g.systems.start_run(run);
}

fn friend(id: &str, t: f64, x: f32) -> Pose {
    Pose { id: id.into(), stage: 0, t, pos: [x, 0.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0], ..Default::default() }
}

#[test]
fn mouse_touch_and_stick_look_round_the_watched_car_whatever_camera_is_saved() {
    use game::camera::{manager::Mode, CameraManager, ChaseCamera, ChaseParams};
    for mode in [Mode::Chase, Mode::Bonnet, Mode::Cockpit] {
        let Some(mut g) = game() else { return };
        g.chase = Some(ChaseCamera::new(ChaseParams::from_config(&g.config, 9.8)));
        g.cameras = Some(CameraManager::new(&g.config, Some(mode as i64)));
        g.systems.enter_lobby(lobby());
        g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(friend("b", 4.0, 40.0), 10.0);
        g.systems.net_now = 10.0;
        let yaw = |g: &Game| g.chase.as_ref().unwrap().look_yaw();
        g.look_mouse(50.0, true);
        assert_eq!(yaw(&g) != 0.0, mode == Mode::Chase, "{mode:?}: driving, only the chase camera looks round");

        watch(&mut g, "b");
        let before = yaw(&g);
        g.look_mouse(50.0, true);
        let moused = yaw(&g);
        assert_ne!(moused, before, "{mode:?}: mouse");
        g.look_touch_pressed(7, false);
        g.look_touch_drag(7, 50.0);
        let dragged = yaw(&g);
        assert_ne!(dragged, moused, "{mode:?}: touch");
        g.look_touch_released(7);
        g.look_touch_drag(7, 50.0);
        assert_eq!(yaw(&g), dragged, "{mode:?}: a lifted finger no longer looks");

        g.look_stick = Some(1.0);
        g.menu_up = true;
        g.spectate_tick();
        assert_eq!(yaw(&g), dragged, "{mode:?}: the stick is the menu's while one is up");
        g.menu_up = false;
        g.spectate_tick();
        assert_ne!(yaw(&g), dragged, "{mode:?}: stick");
    }
}

#[test]
fn the_camera_button_leaves_the_saved_camera_alone_while_watching_another_player() {
    use game::camera::{
        manager::{MODES, SETTING_KEY},
        CameraManager, ChaseCamera, ChaseParams,
    };
    let Some(mut g) = game() else { return };
    g.chase = Some(ChaseCamera::new(ChaseParams::from_config(&g.config, 9.8)));
    g.cameras = Some(CameraManager::new(&g.config, None));
    g.systems.enter_lobby(lobby());
    g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(friend("b", 4.0, 40.0), 10.0);
    g.systems.net_now = 10.0;
    let picked = |g: &Game| (g.cameras.as_ref().unwrap().mode(), g.profile.get_setting(SETTING_KEY).and_then(|v| v.as_i64()));

    watch(&mut g, "b");
    g.cycle_camera(1.0);
    assert_eq!(picked(&g), (MODES[0].0, None), "watching");

    g.systems.start_run(out_of_the_stage(&g));
    g.menu_up = true;
    g.cycle_camera(2.0);
    assert_eq!(picked(&g), (MODES[0].0, None), "in a menu");

    g.menu_up = false;
    g.cycle_camera(3.0);
    assert_eq!(picked(&g), (MODES[1].0, Some(MODES[1].0 as i64)), "driving");
}

#[test]
fn the_camera_is_behind_a_watched_car_at_once_when_it_goes_back_to_a_checkpoint() {
    use game::camera::{CameraManager, ChaseCamera, ChaseParams};
    let Some(mut g) = game() else { return };
    g.chase = Some(ChaseCamera::new(ChaseParams::from_config(&g.config, 9.8)));
    g.cameras = Some(CameraManager::new(&g.config, None));
    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    g.systems.net_now = 10.0;
    g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(friend("b", 4.0, 40.0), 10.0);
    for _ in 0..60 {
        g.spectate_tick();
    }
    g.systems.remote_mut().unwrap().get_mut("b").unwrap().push(Pose { rot: [0.0, 1.0, 0.0, 0.0], ..friend("b", 4.1, 400.0) }, 10.1);
    g.systems.net_now = 10.1;
    g.spectate_tick();
    let v = g.view().unwrap().transform.origin;
    assert!(v.z < -1.0 && (v.x - 400.0).abs() < 0.1, "it faces +Z there: {v:?}");
}

#[test]
fn the_camera_is_behind_the_next_watched_car_at_once() {
    use game::camera::{CameraManager, ChaseCamera, ChaseParams};
    let Some(mut g) = game() else { return };
    g.chase = Some(ChaseCamera::new(ChaseParams::from_config(&g.config, 9.8)));
    g.cameras = Some(CameraManager::new(&g.config, None));
    g.systems.enter_lobby(lobby());
    g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(friend("b", 4.0, 40.0), 10.0);
    g.systems.remote_mut().unwrap().entry("c".into()).or_default().push(Pose { rot: [0.0, 1.0, 0.0, 0.0], ..friend("c", 4.0, 50.0) }, 10.0);
    g.systems.net_now = 10.0;
    let behind_z = |g: &Game| g.view().unwrap().transform.origin.z;
    watch(&mut g, "b");
    for _ in 0..60 {
        g.spectate_tick();
    }
    assert!(behind_z(&g) > 1.0, "b faces -Z");
    g.spectate_step(1);
    g.spectate_tick();
    let v = g.view().unwrap().transform.origin;
    assert!(v.z < -1.0 && (v.x - 50.0).abs() < 0.1, "c faces +Z: {v:?}");
}

#[test]
fn the_camera_keeps_its_distance_from_the_tail_of_a_longer_or_shorter_watched_car() {
    use config::Value::{Float, List, Map, Str};
    use game::camera::{CameraManager, ChaseCamera, ChaseParams};
    let Some(mut g) = game() else { return };
    let sized = |id: &str, length: f64| Map(vec![("id".into(), Str(id.into())), ("body".into(), List(vec![Float(1.8), Float(0.5), Float(length)]))]);
    g.catalogue.cars = vec![sized("short", 3.0), sized("long", 7.0)];
    g.chase = Some(ChaseCamera::new(ChaseParams::from_config(&g.config, 9.8)));
    g.cameras = Some(CameraManager::new(&g.config, None));
    g.systems.enter_lobby(lobby());
    g.systems.net_now = 10.0;
    let mut distance = |id: &str, car: &str| {
        g.systems.remote_mut().unwrap().entry(id.into()).or_default().push(Pose { car: car.into(), ..friend(id, 4.0, 40.0) }, 10.0);
        watch(&mut g, id);
        g.spectate_tick();
        (g.view().unwrap().transform.origin - gdcompat::Vec3::new(40.0, 0.0, 0.0)).length()
    };
    let (short, long) = (distance("b", "short"), distance("c", "long"));
    assert!((long - short - 2.0).abs() < 1e-3, "half the 4 m difference in length: {short} then {long}");
    assert_eq!(distance("d", "long+aero+drive2"), long, "fitted parts in the name do not hide the length");
}

#[test]
fn while_spectating_the_target_ghost_runs_on_the_watched_players_clock() {
    let Some(mut g) = game() else { return };
    paced_run(&mut g, Phase::Over(Reason::Wrecked), 1.0);
    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(friend("b", 4.0, 40.0), 10.0);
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
    g.systems.enter_lobby(lobby());
    g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(friend("b", 2.0, 20.0), 10.0);
    g.systems.remote_mut().unwrap().entry("c".into()).or_default().push(friend("c", 6.5, 60.0), 10.0);
    g.systems.net_now = 10.0;
    watch(&mut g, "b");
    assert_eq!(ghost_motion(&g).unwrap().0, 2.0);
    assert!(g.spectate_pose().is_some(), "the watched friend's car is there alongside the target ghost");
    assert!(g.spectate_delta().unwrap().abs() < 1e-3);
    g.spectate_step(1);
    assert_eq!(g.systems.spectating(), Some("c"));
    assert_eq!(ghost_motion(&g).unwrap().0, 6.5);
    assert!(g.spectate_pose().is_some());
    assert!((g.spectate_delta().unwrap() - 0.5).abs() < 1e-3, "60 m is 6.0 s on the pace; the watched clock is 6.5 s");
}

#[test]
fn spectating_shows_the_watched_delta_not_your_own() {
    let Some(mut g) = game() else { return };
    paced_run(&mut g, Phase::Driving, 1.0);
    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    g.systems.remote_mut().unwrap().entry("b".into()).or_default().push(friend("b", 4.5, 50.0), 10.0);
    g.systems.net_now = 10.0;
    assert!(g.run_hud().is_none(), "your own delta is hidden while spectating");
    assert!((g.spectate_delta().unwrap() + 0.5).abs() < 1e-3, "50 m is 5.0 s on the pace; the watched clock is 4.5 s");
    assert_eq!(g.spectate_hud().unwrap().0, "Spectating · Player 2");
}

#[test]
fn the_off_road_countdown_is_only_shown_to_a_player_driving_their_own_car() {
    let Some(mut g) = game() else { return };
    g.config.set_num("off_road_warning_after_s", 1.0).unwrap();
    g.config.set_num("off_road_reset_timeout_s", 5.0).unwrap();
    g.systems.attempt.off_road_s = 2.0;
    assert!(g.off_road_hud().unwrap().ends_with("3.0"));
    g.systems.attempt.wreck_s = Some(0.0);
    assert_eq!(g.off_road_hud(), None, "a wreck is never put back on the road, so its countdown would stay up frozen");
    g.systems.attempt.wreck_s = None;
    g.systems.enter_lobby(lobby());
    watch(&mut g, "b");
    assert_eq!(g.off_road_hud(), None, "the countdown belongs to the parked car, not the watched one");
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
    g.systems.start_roam(Default::default());
    g.hold_for_menu(true);
    assert!(g.paused, "alone, the menu pauses");
    g.systems.enter_lobby(lobby());
    g.hold_for_menu(true);
    assert!(!g.paused, "in a lobby the others are still driving");
}

#[test]
fn players_still_driving_see_how_long_is_left_once_someone_finishes() {
    let Some(mut g) = game() else { return };
    let mut l = lobby();
    l.receive("b", Msg::Finished { id: "b".into(), stage: 0, beat: true, time: 5.0 }, 0.0);
    g.systems.enter_lobby(l);
    g.systems.run_screen = game::world_systems::run::game::Screen::Stage;
    assert!(g.lobby_wait_hud().unwrap().starts_with("A player finished · 0:"));
    watch(&mut g, "c");
    assert_eq!(g.lobby_wait_hud(), None, "a spectator sees the wait under the spectating label instead");
}
