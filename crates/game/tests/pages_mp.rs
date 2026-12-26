//! The Multiplayer menu and the room-code page: what they offer, what they ask the network for, and how errors come back.

use game::pages::menus::{Effect, Menus};
use game::world_systems::run::game::mp_menu::KeyboardShare;
use game::world_systems::run::game::Screen;
use game::world_systems::run::lobby::{Lobby, Msg, PROTOCOL};
use game::world_systems::run::{Params, Phase, Run};
use game::world_systems::NetCmd;
use game::Game;
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use ui::layout::Rect;
use ui::nav::Action as Nav;
use ui::FontMetrics;

fn game() -> Option<Game> {
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    g.systems.can_multiplayer = true;
    Some(g)
}

fn font() -> Option<FontMetrics> {
    let bytes = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn")?;
    Some(FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap())
}

fn keys(g: &Game) -> Vec<String> {
    g.run_page().map(|p| p.entries.iter().chain(&p.footer).map(|e| e.key.clone()).filter(|k| !k.is_empty()).collect()).unwrap_or_default()
}

fn show(m: &mut Menus, g: &Game, font: &FontMetrics) {
    m.open_run(g.run_page().unwrap());
    m.update();
    for r in m.roots() {
        m.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 720.0), font);
    }
}

fn press(m: &mut Menus, g: &mut Game, font: &FontMetrics, a: Nav) {
    for fx in m.press(a) {
        if let Effect::RunKey(k) = fx {
            g.run_key(&k);
        }
    }
    show(m, g, font);
}

#[test]
fn the_join_code_page_is_navigable_by_keys_and_pad() {
    let (Some(mut g), Some(font)) = (game(), font()) else { return };
    g.systems.run_screen = Screen::Main;
    assert!(keys(&g).contains(&"mp".to_string()));
    g.run_key("mp");
    g.run_key("join");
    assert_eq!(g.systems.run_screen, Screen::JoinCode);
    let mut m = Menus::default();
    show(&mut m, &g, &font);
    for a in [Nav::Accept, Nav::Right, Nav::Accept, Nav::Down, Nav::Accept, Nav::Down, Nav::Accept] {
        press(&mut m, &mut g, &font, a);
    }
    assert_eq!(g.systems.join_code, "QWSX", "the pad moves over the keypad and accepting a key types it");
    assert_eq!(g.systems.net_cmd, None, "typing the code does not join until Join is pressed");
    for a in [Nav::Down, Nav::Accept] {
        press(&mut m, &mut g, &font, a);
    }
    assert_eq!(g.systems.net_cmd, Some(NetCmd::Join("QWSX".into())));
    let page = g.run_page().unwrap();
    assert_eq!(page.header, ["Joining lobby QWSX..."], "a join shows it is under way");
    assert_eq!(page.footer.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Cancel"]);
    g.run_key("type:x");
    assert_eq!(g.systems.join_code, "QWSX", "the code can't change while it is being joined");
    press(&mut m, &mut g, &font, Nav::Back);
    assert_eq!(g.systems.net_cmd, Some(NetCmd::Leave), "Cancel abandons the join");
    assert_eq!(g.systems.run_screen, Screen::JoinCode);
    press(&mut m, &mut g, &font, Nav::Back);
    assert_eq!(g.systems.run_screen, Screen::Multiplayer);
}

#[test]
fn the_multiplayer_page_offers_create_and_join_then_leave_in_a_lobby() {
    let Some(mut g) = game() else { return };
    g.systems.run_screen = Screen::Main;
    g.run_key("mp");
    assert_eq!(keys(&g), ["create", "join", "back"]);
    g.run_key("create");
    assert_eq!(g.systems.net_cmd, Some(NetCmd::Create));
    assert_eq!(g.run_page().unwrap().header, ["Creating a lobby..."]);
    g.systems.net_cmd = None;
    g.systems.enter_lobby(Lobby::host("K7Q2", "me"));
    assert_eq!(keys(&g), ["leave", "back"]);
    assert!(g.run_page().unwrap().header[0].starts_with("Lobby K7Q2"));
    g.run_key("leave");
    assert!(g.systems.lobby().is_none());
    assert_eq!(g.systems.net_cmd, Some(NetCmd::Leave));
    g.run_key("back");
    assert_eq!(g.systems.run_screen, Screen::Main);
}

#[test]
fn an_error_shows_and_returns_to_the_multiplayer_page() {
    let (Some(mut g), Some(font)) = (game(), font()) else { return };
    g.systems.run_screen = Screen::JoinCode;
    g.systems.fail_lobby("No lobby with that code".into());
    assert_eq!(g.run_page().unwrap().confirm.unwrap().body, "No lobby with that code");
    let mut m = Menus::default();
    show(&mut m, &g, &font);
    press(&mut m, &mut g, &font, Nav::Accept);
    assert_eq!(g.systems.lobby_error(), None);
    assert_eq!(g.systems.run_screen, Screen::Multiplayer);
    assert!(g.run_page().unwrap().confirm.is_none());
}

#[test]
fn split_screen_needs_a_lobby_then_shows_four_slots_that_fill_as_players_join() {
    let Some(mut g) = game() else { return };
    g.systems.can_split = true;
    g.systems.run_screen = Screen::Main;
    g.run_key("mp");
    assert_eq!(keys(&g), ["create", "join", "back"]);
    g.systems.enter_lobby(Lobby::host("K7Q2", "me"));
    assert_eq!(keys(&g), ["local", "leave", "back"]);
    g.run_key("local");
    assert!(g.systems.local_join);
    let slots = g.run_page().unwrap().header;
    assert_eq!(slots.iter().filter(|s| s.starts_with("Slot")).count(), 4);
    assert!(slots.iter().filter(|s| s.starts_with("Slot")).all(|s| s.contains("Press A or Enter to join")));
    g.systems.local_slots = vec!["Keyboard".into(), "Controller 2".into()];
    let slots = g.run_page().unwrap().header;
    assert!(slots[0].ends_with("Keyboard") && slots[1].ends_with("Controller 2") && slots[2].contains("Press A or Enter"));
    g.systems.keyboard_share = KeyboardShare::Offered;
    let slots = g.run_page().unwrap().header;
    assert!(slots[2].contains("E to share the keyboard") && !slots[3].contains("E to share"), "only the next free slot offers it");
    g.systems.keyboard_share = KeyboardShare::Shared;
    let shared = g.run_page().unwrap().header;
    assert!(!shared.iter().any(|s| s.contains("E to share") || s.contains("Enter")), "nobody can join with a keyboard that is full");
    assert!(["Left:", "Right:"].iter().all(|half| shared.iter().any(|s| s.starts_with(half))), "both players are told their keys");
    assert!(!slots.iter().any(|s| s.contains("Left / Right") || s.to_lowercase().contains("car")), "the join page asks for no car: cars are picked when a rally starts");
    assert_eq!(keys(&g), ["local_remove", "back"]);
    g.run_key("local_remove");
    assert!(g.systems.local_remove);
    g.run_key("back");
    assert!(!g.systems.local_join);
}

#[test]
fn creating_a_lobby_focuses_the_first_entry() {
    let (Some(mut g), Some(font)) = (game(), font()) else { return };
    g.systems.can_split = true;
    g.systems.run_screen = Screen::Main;
    g.run_key("mp");
    let mut m = Menus::default();
    show(&mut m, &g, &font);
    press(&mut m, &mut g, &font, Nav::Accept);
    assert_eq!(g.systems.net_cmd, Some(NetCmd::Create));
    g.systems.net_cmd = None;
    g.systems.enter_lobby(Lobby::host("K7Q2", "me"));
    show(&mut m, &g, &font);
    press(&mut m, &mut g, &font, Nav::Accept);
    assert!(g.systems.local_join, "Accept picks Local split screen, not Back");
}

#[test]
fn a_guest_cannot_add_local_players() {
    let Some(mut g) = game() else { return };
    g.systems.can_split = true;
    g.systems.run_screen = Screen::Multiplayer;
    g.systems.enter_lobby(Lobby::guest("K7Q2", "me", "host"));
    assert_eq!(keys(&g), ["leave", "back"]);
}

#[test]
fn the_leaderboard_shows_everyone_and_continue_is_reachable_by_keyboard_and_pad() {
    let (Some(mut g), Some(font)) = (game(), font()) else { return };
    let car = g.catalogue_ids()[0].clone();
    let mut l = Lobby::host("K7Q2", "me");
    l.receive("p", Msg::Hello { version: PROTOCOL, bake: String::new() }, 0.0);
    l.propose("rival", 1);
    l.accept("car");
    l.receive("p", Msg::Accept { car: "car".into() }, 0.0);
    l.ready(0);
    l.receive("p", Msg::Ready { stage: 0 }, 0.0);
    l.finished(0, true, 12.5, 5.0);
    l.receive("p", Msg::Finished { id: "p".into(), stage: 0, beat: false, time: 14.25 }, 5.0);
    g.systems.enter_lobby(l);
    let mut run = Run::new(&car, "rival", 1.0, 6, Params::from_config(&g.config));
    run.k = 0;
    run.phase = Phase::Cleared;
    run.target_s = 80.0;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Leaderboard;
    let page = g.run_page().unwrap();
    assert_eq!(page.header, ["Target 1:20.0"]);
    assert_eq!(page.entries.iter().map(|e| (e.title.as_str(), e.extra.as_str())).collect::<Vec<_>>(), [("1. Player 1", "0:12.5"), ("2. Player 2", "+1.75s")]);
    let mut m = Menus::default();
    show(&mut m, &g, &font);
    press(&mut m, &mut g, &font, Nav::Accept);
    assert_eq!(g.systems.run_screen, Screen::Damage, "Continue advances to the damage report");
    let report = g.run_page().unwrap().damage.expect("the damage report is up");
    assert_eq!(report.stage, 1);
    show(&mut m, &g, &font);
    press(&mut m, &mut g, &font, Nav::Accept);
    assert_eq!(g.systems.run_screen, Screen::Draft, "Upgrade car is focused and opens the draft");
}

#[test]
fn a_leaderboard_row_for_a_player_who_has_left_says_so_instead_of_a_zero_number() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue_ids()[0].clone();
    let mut l = Lobby::host("K7Q2", "me");
    l.receive("p", Msg::Hello { version: PROTOCOL, bake: String::new() }, 0.0);
    l.propose("rival", 1);
    l.accept("car");
    l.receive("p", Msg::Accept { car: "car".into() }, 0.0);
    l.ready(0);
    l.receive("p", Msg::Ready { stage: 0 }, 0.0);
    l.finished(0, true, 12.5, 5.0);
    l.receive("p", Msg::Finished { id: "p".into(), stage: 0, beat: false, time: 14.25 }, 5.0);
    l.left("p", 6.0);
    g.systems.enter_lobby(l);
    let mut run = Run::new(&car, "rival", 1.0, 6, Params::from_config(&g.config));
    run.k = 0;
    run.phase = Phase::Cleared;
    run.target_s = 80.0;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Leaderboard;
    let page = g.run_page().unwrap();
    assert_eq!(page.entries.iter().map(|e| (e.title.as_str(), e.extra.as_str())).collect::<Vec<_>>(), [("1. Player 1", "0:12.5"), ("2. Player left", "+1.75s")]);
}

#[test]
fn the_damage_report_buttons_work_by_keyboard_and_pad_and_repair_skips_the_draft() {
    let (Some(mut g), Some(font)) = (game(), font()) else { return };
    let car = g.catalogue_ids()[0].clone();
    let mut run = Run::new(&car, "rival", 1.0, 6, Params::from_config(&g.config));
    run.k = 0;
    run.phase = Phase::Cleared;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Damage;
    g.car.damage.hp = g.car.damage.max_hp * 0.5;
    let mut m = Menus::default();
    show(&mut m, &g, &font);
    assert_eq!(keys(&g), ["damage:repair", "damage:upgrade"]);
    let page = g.run_page().unwrap();
    assert_eq!(page.damage.unwrap().percent(), 50);
    press(&mut m, &mut g, &font, Nav::Accept);
    assert_eq!(g.systems.run_screen, Screen::Draft, "Accept on the preselected card opens the upgrade draft");
    press(&mut m, &mut g, &font, Nav::Back);
    assert_eq!(g.systems.run_screen, Screen::Draft, "the first press only lands the spinning cards");
    press(&mut m, &mut g, &font, Nav::Back);
    assert_eq!(g.systems.run_screen, Screen::Damage, "Back on the draft returns to the damage report");
    show(&mut m, &g, &font);
    press(&mut m, &mut g, &font, Nav::Left);
    press(&mut m, &mut g, &font, Nav::Accept);
    assert_ne!(g.systems.run_screen, Screen::Draft, "Repair skips the draft");
    assert_eq!(g.car.damage.hp, g.car.damage.max_hp, "Repair mends the car");
}

fn tap(m: &mut Menus, g: &mut Game, font: &FontMetrics, key: &str) {
    let n = m.page.as_ref().and_then(|p| p.node(key)).unwrap_or_else(|| panic!("the join page has a {key} control"));
    let at = m.tree.n(n).rect.center();
    let mut fx = m.pointer_down(at);
    fx.extend(m.pointer_up(at));
    for e in fx {
        if let Effect::RunKey(k) = e {
            g.run_key(&k);
        }
    }
    show(m, g, font);
}

#[test]
fn a_touch_player_can_type_the_room_code_on_the_on_screen_keypad() {
    let (Some(mut g), Some(font)) = (game(), font()) else { return };
    g.systems.run_screen = Screen::Main;
    g.run_key("mp");
    g.run_key("join");
    g.systems.net_cmd = None;
    let mut m = Menus::default();
    show(&mut m, &g, &font);
    for key in ["type:a", "type:b", "type:z", "type:a"] {
        tap(&mut m, &mut g, &font, key);
    }
    assert_eq!(g.systems.join_code, "ABZA");
    tap(&mut m, &mut g, &font, "type:back");
    assert_eq!(g.systems.join_code, "ABZ ", "Delete clears the letter behind the cursor");
    tap(&mut m, &mut g, &font, "type:j");
    assert_eq!(g.systems.join_code, "ABZJ");
    tap(&mut m, &mut g, &font, "join");
    assert_eq!(g.systems.net_cmd, Some(NetCmd::Join("ABZJ".into())));
    assert!(m.page.as_ref().unwrap().node("type:a").is_none(), "the keypad goes away while the join is under way");
}

#[test]
fn join_with_a_short_code_moves_the_cursor_to_the_first_empty_slot() {
    let (Some(mut g), Some(font)) = (game(), font()) else { return };
    g.systems.run_screen = Screen::Main;
    g.run_key("mp");
    g.run_key("join");
    g.systems.net_cmd = None;
    let mut m = Menus::default();
    show(&mut m, &g, &font);
    tap(&mut m, &mut g, &font, "type:a");
    tap(&mut m, &mut g, &font, "join");
    assert_eq!(g.systems.net_cmd, None, "a code with empty slots does not join");
    assert_eq!(g.systems.run_screen, Screen::JoinCode);
    assert_eq!(g.systems.join_cursor, 1, "Join points the cursor at the first empty slot");
}

#[test]
fn back_on_a_failed_join_clears_the_message_and_nothing_else_can_be_started_behind_it() {
    let Some(mut g) = game() else { return };
    g.systems.run_screen = Screen::Multiplayer;
    g.systems.fail_lobby("No connection".into());
    g.run_key("create");
    assert_eq!((g.systems.net_cmd.clone(), g.systems.lobby_error()), (None, Some("No connection")));
    g.run_key("back");
    assert_eq!((g.systems.lobby_error(), g.systems.run_screen), (None, Screen::Multiplayer));
    g.run_key("create");
    assert_eq!(g.systems.net_cmd, Some(NetCmd::Create));
}

#[test]
fn leaving_a_lobby_takes_its_invite_ready_mark_and_cars_with_it() {
    use game::world_systems::run::lobby::Msg;
    let Some(mut g) = game() else { return };
    let host = || Lobby::host("K7Q2", "me");
    for fails in [false, true] {
        g.systems.enter_lobby(host());
        g.systems.lobby_mut().unwrap().propose("rival", 1);
        g.systems.remote_mut().unwrap().insert("g1".into(), Default::default());
        assert!(g.systems.invited());
        if fails {
            g.systems.fail_lobby("Lost".into());
            assert!(g.systems.leave_lobby().is_none());
            assert_eq!(g.systems.lobby_error(), Some("Lost"), "the network closing afterwards keeps the reason on screen");
        } else {
            g.systems.leave_lobby();
        }
        assert!(!g.systems.invited() && g.systems.remote().is_empty());
        g.lobby_receive("g1", Msg::Leave);
        g.systems.enter_lobby(host());
        assert!(!g.systems.invited() && g.systems.remote().is_empty() && !g.systems.lobby().unwrap().pressed_ready(0));
    }
}
