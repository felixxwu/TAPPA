//! Two games joined in one lobby, their messages carried between them: shared stages, group results, spectating and the host's calls.

use assets::testing::repo_file as read;
use game::replay::Recording;
use game::world_systems::run::game::roam::CHANGE_CAR;
use game::world_systems::run::game::Screen;
use game::world_systems::run::lobby::{Lobby, Out, WAIT_S};
use game::world_systems::run::{stage::Stage, Params, Phase, Run, REPAIR};
use game::world_systems::NetCmd;
use game::{Game, LevelFiles, Spawn, TickInput};
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use serde_json::json;

fn game() -> Option<Game> {
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    Some(Game::new(gw, car))
}

fn level_game() -> Option<Game> {
    let (bake, level, buildings) = (read("tools/levels/hafren_5km.bake.bin")?, read("tools/levels/hafren_5km.json")?, read("tools/levels/hafren_5km.buildings.bin")?);
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0);
    let rec = Recording::parse(&read("benchmark/runs/hafren.rec")?).unwrap();
    let first = rec.pose(0).unwrap();
    let spawn = Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    Some(Game::load(&LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 1).unwrap())
}

fn keys(g: &Game) -> Vec<String> {
    g.run_page().map(|p| p.entries.iter().chain(&p.footer).map(|e| e.key.clone()).filter(|k| !k.is_empty()).collect()).unwrap_or_default()
}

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

fn link(h: &mut Game, g: &mut Game) {
    for x in [&mut *h, &mut *g] {
        let _ = x.config.set("run_entry_below", config::Value::Float(10_000.0));
        let car = x.catalogue_ids()[0].clone();
        x.profile.cars = vec![json!(car)];
        game::fitting::switch_to(x, &car);
        x.run_menu_boot();
    }
    h.systems.enter_lobby(Lobby::host("K7Q2", "h"));
    g.systems.enter_lobby(Lobby::guest("K7Q2", "g", "h"));
    h.lobby_joined("g");
    g.lobby_joined("h");
    pump(h, g);
}

fn press(x: &mut Game, key: &str) {
    x.run_key(key);
}

fn pick_rally(h: &mut Game, g: &mut Game) {
    press(h, "start");
    let opponent = h.opponents().into_iter().find(|o| h.opponent_open(o)).expect("a rally open");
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

#[test]
fn a_local_seat_picks_its_car_before_the_host_starts() {
    let (Some(mut h), Some(mut g)) = (game(), game()) else { return };
    link(&mut h, &mut g);
    g.systems.local_seat = true;
    let car = g.catalogue_ids().last().unwrap().clone();
    g.profile.cars.push(json!(car));
    game::fitting::switch_to(&mut g, &car);
    press(&mut h, "start");
    let opponent = h.opponents().into_iter().find(|o| h.opponent_open(o)).expect("a rally open");
    press(&mut h, &format!("opp:{opponent}"));
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Cars, "a local seat goes straight to its car page");
    assert_eq!(g.systems.parts_car, car, "the seat's car page starts on the car picked for its slot");
    press(&mut g, &format!("car:{car}"));
    assert_eq!(g.systems.run_screen, Screen::WaitStart);
    let host_car = h.catalogue_ids()[0].clone();
    press(&mut h, &format!("car:{host_car}"));
    pump(&mut h, &mut g);
    assert!(!g.systems.invited(), "the host starts once everyone has picked a car");
}

#[test]
fn a_rally_called_off_while_fitting_parts_for_it_closes_the_parts_page() {
    for (fitter_hosts, after) in [(true, Screen::Opponents), (false, Screen::Main)] {
        for page in [Screen::Parts, Screen::Engines] {
            let (Some(mut h), Some(mut g)) = (game(), game()) else { return };
            link(&mut h, &mut g);
            press(&mut h, "start");
            let opponent = h.opponents().into_iter().find(|o| h.opponent_open(o)).expect("a rally open");
            press(&mut h, &format!("opp:{opponent}"));
            pump(&mut h, &mut g);
            press(&mut g, "accept");
            let (fitter, other) = if fitter_hosts { (&mut h, &mut g) } else { (&mut g, &mut h) };
            let car = fitter.catalogue_ids()[0].clone();
            press(fitter, &format!("fit:car:{car}"));
            assert_eq!(fitter.systems.run_screen, Screen::Parts);
            fitter.systems.run_screen = page;
            press(other, "back");
            pump(&mut h, &mut g);
            let fitter = if fitter_hosts { &h } else { &g };
            assert_eq!(fitter.systems.run_screen, after, "{page:?} led back to picking a car for a rally nobody was in");
        }
    }
}

#[test]
fn a_rally_called_off_leaves_a_guest_in_the_garage_alone() {
    let (Some(mut h), Some(mut g)) = (game(), game()) else { return };
    link(&mut h, &mut g);
    press(&mut h, "start");
    let opponent = h.opponents().into_iter().find(|o| h.opponent_open(o)).expect("a rally open");
    press(&mut h, &format!("opp:{opponent}"));
    pump(&mut h, &mut g);
    let car = g.catalogue_ids()[0].clone();
    g.systems.run_screen = Screen::Main;
    press(&mut g, "garage");
    press(&mut g, &format!("car:{car}"));
    press(&mut h, "back");
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Parts);
}

#[test]
fn a_rally_proposed_to_a_guest_in_free_roam_can_be_joined() {
    let (Some(mut h), Some(mut g)) = (game(), game()) else { return };
    link(&mut h, &mut g);
    let (own, other) = (g.catalogue_ids()[0].clone(), g.catalogue_ids()[1].clone());
    press(&mut g, "roam");
    press(&mut g, CHANGE_CAR);
    press(&mut g, &format!("car:{other}"));
    assert!(g.roaming());
    pick_rally(&mut h, &mut g);
    assert!(!g.roaming());
    assert_eq!(game::fitting::car_id(&g), own, "the borrowed car stays in free roam");
    assert!(!g.systems.invited(), "everyone has picked a car, so the rally starts");
}

#[test]
fn a_guest_in_free_roam_can_close_the_message_that_the_host_left() {
    let (Some(mut h), Some(mut g)) = (game(), game()) else { return };
    link(&mut h, &mut g);
    press(&mut g, "roam");
    g.lobby_left("h");
    assert!(g.run_page().unwrap().confirm.is_some());
    press(&mut g, "run:mp_ok");
    assert!(g.run_page().unwrap().confirm.is_none());
    press(&mut g, "back");
    assert_eq!(g.systems.run_screen, Screen::Main);
}

fn straight() -> Stage {
    let line: Vec<[f32; 2]> = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
    Stage { ids: (0..11).collect(), length_m: 100.0, line, exits: vec![] }
}

fn racing() -> Option<(Game, Game)> {
    racing_from(0, 1)
}

fn racing_from(k: usize, retries: i64) -> Option<(Game, Game)> {
    let (mut h, mut g) = (game()?, game()?);
    link(&mut h, &mut g);
    pick_rally(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        let mut p = Params::from_config(&x.config);
        p.retries = retries;
        let mut run = Run::new(&x.catalogue_ids()[0], "o", 1.0, 3, p);
        run.k = k;
        run.begin_stage(straight(), (0..11).map(f64::from).collect());
        run.ghost_line = run.stage.as_ref().unwrap().line.clone();
        x.systems.start_run(run);
        x.systems.run_screen = Screen::Roadmap;
    }
    let start_title = |x: &Game| x.run_page().and_then(|p| p.entries.iter().find(|e| e.key == "go").map(|e| e.title.clone())).unwrap_or_default();
    press(&mut h, "go");
    press(&mut g, "go");
    press(&mut h, "go");
    pump(&mut h, &mut g);
    assert_eq!(h.systems.run_screen, Screen::Ready, "Go waits for everyone");
    assert_eq!(start_title(&h), "Waiting for others");
    let start_off = |x: &Game| x.run_page().unwrap().entries.iter().any(|e| e.key == "go" && e.greyed);
    assert!(start_off(&h) && !start_off(&g), "only the player already waiting has nothing to press");
    assert_ne!(start_title(&g), "Waiting for others");
    press(&mut g, "go");
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        assert_eq!(x.systems.run_screen, Screen::Stage);
        x.systems.run_mut().unwrap().countdown_s = 0.0;
        x.tick(&TickInput::default());
        assert_eq!(x.systems.run().unwrap().phase, Phase::Driving);
    }
    Some((h, g))
}

fn finish(x: &mut Game) {
    x.dev_finish_stage();
    x.tick(&TickInput::default());
}

fn to_draft(x: &mut Game) {
    for _ in 0..8 {
        match x.systems.run_screen {
            Screen::Draft => return,
            Screen::Damage => press(x, "damage:upgrade"),
            _ => press(x, "continue"),
        }
    }
    assert_eq!(x.systems.run_screen, Screen::Draft);
}

fn wreck(x: &mut Game) {
    x.car.damage.hp = 0.0;
    x.systems.attempt.wreck_s = Some(x.config.f64("wreck_page_delay_s"));
    x.tick(&TickInput::default());
}

fn listen(x: &mut Game) {
    x.audio = game::audio::Audio::new(&x.config, 0, false, false);
}

fn endings(x: &mut Game) -> Vec<&'static str> {
    let id = |c| match c {
        synth::mix::Command::Shot(s) => ["finish", "lost"].into_iter().find(|id| game::audio::sounds::shot(id).is_some_and(|row| row.parts == s.parts)),
        _ => None,
    };
    x.audio.take_commands().into_iter().filter_map(id).collect()
}

fn line(x: &Game) -> Vec<[f32; 2]> {
    x.systems.run().unwrap().stage.as_ref().unwrap().line.clone()
}

#[test]
fn lobby_players_drive_the_same_stage_after_different_draft_picks() {
    let (Some(mut h), Some(mut g)) = (level_game(), level_game()) else { return };
    link(&mut h, &mut g);
    pick_rally(&mut h, &mut g);
    for x in [&h, &g] {
        assert_eq!(x.systems.run_screen, Screen::Roadmap, "the rally started for both");
    }
    assert_eq!(line(&h), line(&g), "the first stage is the same road");
    for x in [&mut h, &mut g] {
        press(x, "go");
        press(x, "go");
    }
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        x.systems.run_mut().unwrap().countdown_s = 0.0;
        x.tick(&TickInput::default());
        finish(x);
    }
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        assert_eq!(x.systems.run_screen, Screen::Finish);
        to_draft(x);
    }
    let cards = |x: &Game| x.systems.run().unwrap().offer.iter().filter(|k| *k != REPAIR).cloned().collect::<Vec<_>>();
    assert_eq!(cards(&h), cards(&g), "both players get the host's upgrade choices");
    press(&mut h, "back");
    assert_eq!(h.systems.run_screen, Screen::Damage, "back from the draft returns to the damage report");
    let before = h.rival_pi(h.systems.run().unwrap()).unwrap();
    press(&mut h, "damage:repair");
    press(&mut h, "damage:repair");
    let waiting = |x: &Game| x.run_page().unwrap().roadmap.unwrap().opponent.perf;
    assert_eq!(waiting(&h), "Waiting for others", "the ghost depends on everyone's pick");
    press(&mut h, "go");
    assert!(h.run_page().unwrap().entries.iter().any(|e| e.key == "go" && e.greyed), "the stage can't start before the ghost is known");
    press(&mut h, "go");
    assert!(!h.systems.lobby().unwrap().pressed_ready(h.systems.run().unwrap().k));
    h.systems.run_screen = Screen::Roadmap;
    let card = keys(&g).into_iter().find(|k| k != REPAIR).expect("a card on offer");
    press(&mut g, &card);
    press(&mut g, "run:take");
    press(&mut g, "run:take");
    pump(&mut h, &mut g);
    for x in [&h, &g] {
        assert_eq!(x.systems.run_screen, Screen::Roadmap);
    }
    let average = [&h, &g].map(|x| x.raw_perf_of(&x.profile.owned).unwrap()).iter().sum::<f64>() / 2.0;
    let (host, guest) = (h.systems.run().unwrap(), g.systems.run().unwrap());
    assert_eq!(host.rival_pi, Some(host.params.catch_up(before, average)), "the ghost closes on the players' average");
    assert_eq!((host.rival_pi, &host.pace), (guest.rival_pi, &guest.pace), "and is the same for both");
    assert_ne!(waiting(&h), "Waiting for others");
    assert_ne!(h.systems.run().unwrap().taken, g.systems.run().unwrap().taken, "they drafted differently");
    assert_eq!(line(&h), line(&g), "and still drive the same second stage");
}

#[test]
fn a_guest_replaces_a_shared_card_it_cannot_take() {
    let Some((mut h, mut g)) = racing() else { return };
    finish(&mut h);
    finish(&mut g);
    pump(&mut h, &mut g);
    let host_cards = h.systems.lobby().and_then(|l| l.draft_cards(0)).expect("the host rolled the draft");
    let blocked = host_cards[0].clone();
    g.systems.run_mut().unwrap().taken.push((blocked.clone(), 99));
    for x in [&mut h, &mut g] {
        to_draft(x);
    }
    let g_cards: Vec<String> = g.systems.run().unwrap().offer.iter().filter(|k| *k != REPAIR).cloned().collect();
    let h_cards: Vec<String> = h.systems.run().unwrap().offer.iter().filter(|k| *k != REPAIR).cloned().collect();
    assert_eq!(h_cards, host_cards);
    assert_eq!(g_cards.len(), host_cards.len());
    assert!(!g_cards.contains(&blocked), "the maxed card was substituted");
    assert_ne!(h_cards, g_cards);
    let pool = g.run_pool(g.systems.run().unwrap());
    assert!(g_cards.iter().all(|c| pool.contains(c)), "the replacement is a real card for the guest");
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
    let pay = &g.systems.run().unwrap().pay;
    assert_eq!(pay.fast, 0, "no speed bonus for a stage someone else beat");
    assert!(pay.stage > 0);
    assert!(g.profile.money > money, "the stage pay is paid");
}

#[test]
fn a_player_who_never_reached_the_finish_is_shown_no_time_and_sets_no_margin_record() {
    for wrecked in [true, false] {
        let Some((mut h, mut g)) = racing() else { return };
        finish(&mut h);
        pump(&mut h, &mut g);
        if wrecked {
            wreck(&mut g);
        } else {
            h.tick_no += (WAIT_S * 60.0) as i64;
            h.tick(&TickInput::default());
        }
        pump(&mut h, &mut g);
        assert_eq!(g.systems.run_screen, Screen::Finish, "wrecked: {wrecked}");
        assert!(h.run_stats().get("best_margin_s") > 0.0);
        assert_eq!(g.run_stats().get("best_margin_s"), 0.0, "wrecked: {wrecked}");
        let board = g.run_page().unwrap().finish.unwrap();
        assert!(board.stopped.as_deref().unwrap().contains(if wrecked { "Wrecked" } else { "Out of time" }) && board.time_s.is_none(), "{board:?}");
        for (x, finished) in [(&mut h, true), (&mut g, false)] {
            while x.systems.run_screen != Screen::Cleared {
                press(x, "continue");
            }
            assert_eq!(x.run_page().unwrap().results.unwrap().time_s.is_some(), finished);
        }
    }
}

#[test]
fn a_wreck_in_a_lobby_spectates_instead_of_failing() {
    let Some((mut h, mut g)) = racing() else { return };
    let money = g.profile.money;
    wreck(&mut g);
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Waiting);
    assert!(g.run_page().is_none(), "no menu over the player being watched");
    assert_eq!(g.systems.spectating(), Some("h"));
    assert_eq!(g.profile.money, money, "nothing is paid until the stage is settled");
    assert_eq!(h.systems.run_screen, Screen::Stage, "the host drives on");
}

#[test]
fn a_partner_wreck_shows_a_notice_but_giving_up_does_not() {
    let Some((mut h, mut g)) = racing() else { return };
    wreck(&mut g);
    pump(&mut h, &mut g);
    assert_eq!(h.lobby_wreck_hud().as_deref(), Some("Player 2 wrecked"));
    assert!(g.lobby_wreck_hud().is_none(), "the wrecked player is not notified");

    let Some((mut h, mut g)) = racing() else { return };
    wreck(&mut h);
    pump(&mut h, &mut g);
    assert_eq!(g.lobby_wreck_hud().as_deref(), Some("Player 1 wrecked"));
    assert!(h.lobby_wreck_hud().is_none());

    let Some((mut h, mut g)) = racing() else { return };
    g.systems.run_mut().unwrap().elapsed_s = 100_000.0;
    finish(&mut g);
    pump(&mut h, &mut g);
    assert!(h.lobby_wreck_hud().is_none(), "a too-slow finish is not a wreck notice");
}

#[test]
fn the_leaderboard_says_why_each_player_has_no_time() {
    for (stop, why) in [(wreck as fn(&mut Game), "Wrecked"), (|_| {}, "Out of time")] {
        let Some((mut h, mut g)) = racing() else { return };
        stop(&mut g);
        pump(&mut h, &mut g);
        finish(&mut h);
        pump(&mut h, &mut g);
        h.tick_no += (WAIT_S * 60.0) as i64;
        h.tick(&TickInput::default());
        pump(&mut h, &mut g);
        for x in [&mut h, &mut g] {
            x.systems.run_screen = Screen::Leaderboard;
            let row = x.run_page().unwrap().entries[1].clone();
            assert_eq!((row.title.as_str(), row.extra.as_str(), row.desc.as_str()), ("2. Player 2", "DNF", why));
        }
    }
}

#[test]
fn a_player_still_inside_the_target_when_the_wait_ends_is_told_the_time_ran_out() {
    let Some((mut h, mut g)) = racing() else { return };
    h.systems.run_mut().unwrap().penalty_s = 100.0;
    finish(&mut h);
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Stage, "the guest drives on");
    h.tick_no += (WAIT_S * 60.0) as i64;
    h.tick(&TickInput::default());
    pump(&mut h, &mut g);
    let run = g.systems.run().unwrap();
    assert!(run.total_s() < run.target_s && run.penalty_s == 0.0);
    press(&mut g, "continue");
    assert_eq!(g.systems.run_screen, Screen::Failed);
    let header = g.run_page().unwrap().header.join("\n");
    assert!(header.contains("Out of time"), "{header}");
    assert!(!header.contains("Too slow") && !header.contains("penalty"), "{header}");
    press(&mut h, "continue");
    assert!(h.run_page().unwrap().header.join("\n").contains("penalty"), "the host really did lose to its penalty");
    press(&mut h, "give_up");
    pump(&mut h, &mut g);
    assert_eq!(g.run_page().unwrap().header[0], "Out of time");
}

#[test]
fn a_stunt_under_way_when_the_wait_ends_is_paid_once_and_counted() {
    use game::world_systems::stunts::Reading;
    let Some((mut h, mut g)) = racing() else { return };
    let money = g.profile.money;
    finish(&mut h);
    pump(&mut h, &mut g);
    for wheels_down in [4, 0] {
        g.systems.stunts.step(1.0, &Reading { wheels_down, ..Default::default() }, &g.config);
    }
    h.tick_no += (WAIT_S * 60.0) as i64;
    h.tick(&TickInput::default());
    pump(&mut h, &mut g);
    let run = g.systems.run().unwrap();
    assert_eq!(run.phase, Phase::Cleared);
    assert!(run.pay.stunts > 0, "the jump counts although the stage ended under it");
    assert_eq!((run.earned, g.profile.money - money), (run.pay.total(), run.pay.total()));
}

#[test]
fn when_the_wait_ends_a_wreck_keeps_the_stunts_already_paid_but_not_the_one_under_way() {
    use game::world_systems::stunts::Reading;
    let Some((mut h, mut g)) = racing() else { return };
    let money = g.profile.money;
    finish(&mut h);
    pump(&mut h, &mut g);
    for wheels_down in [4, 0] {
        g.systems.stunts.step(1.0, &Reading { wheels_down, ..Default::default() }, &g.config);
    }
    g.systems.stunts.earned += 40;
    g.profile.money += 40;
    g.systems.attempt.wreck_s = Some(0.0);
    h.tick_no += (WAIT_S * 60.0) as i64;
    h.tick(&TickInput::default());
    pump(&mut h, &mut g);
    let run = g.systems.run().unwrap();
    assert_eq!((run.phase, run.pay.stunts), (Phase::Cleared, 40));
    assert_eq!((run.earned, g.profile.money - money), (run.pay.total(), run.pay.total()));
}

#[test]
fn only_the_host_decides_a_retry() {
    let Some((mut h, mut g)) = racing() else { return };
    wreck(&mut g);
    wreck(&mut h);
    pump(&mut h, &mut g);
    for x in [&h, &g] {
        assert_eq!(x.systems.run_screen, Screen::Leaderboard);
    }
    let board = h.run_page().expect("the leaderboard before the failed screen");
    assert_eq!(board.title, "Stage 1 results");
    assert!(board.header[0].starts_with("Target "));
    assert_eq!(board.entries.len(), 2);
    assert!(board.entries.iter().all(|e| e.extra == "DNF"), "both wrecked");
    for x in [&mut h, &mut g] {
        press(x, "continue");
    }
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
        assert_eq!(x.systems.run().unwrap().retries_left, 0);
    }
}

#[test]
fn the_hosts_call_reaches_a_guest_still_reading_the_results() {
    for (call, screen) in [("retry", Screen::Roadmap), ("give_up", Screen::Over)] {
        let Some((mut h, mut g)) = racing() else { return };
        wreck(&mut g);
        wreck(&mut h);
        pump(&mut h, &mut g);
        press(&mut h, "continue");
        press(&mut h, call);
        assert_eq!(g.systems.run_screen, Screen::Leaderboard, "the guest has not pressed Continue");
        pump(&mut h, &mut g);
        for x in [&h, &g] {
            assert_eq!(x.systems.run_screen, screen, "{call}");
        }
        assert_eq!(g.run_page().unwrap().header, h.run_page().unwrap().header, "{call}");
        assert_eq!(g.systems.run().unwrap().phase, h.systems.run().unwrap().phase, "{call}");
    }
}

#[test]
fn a_dropped_host_ends_the_run_with_a_message() {
    let Some((_h, mut g)) = racing() else { return };
    g.lobby_left("h");
    assert!(g.systems.lobby().is_none());
    assert!(g.systems.run().is_none(), "the run is left");
    assert!(g.systems.lobby_error().is_some());
    assert_eq!(g.systems.run_screen, Screen::Multiplayer, "where the message shows");
    assert_eq!(g.systems.net_cmd, Some(NetCmd::Leave));
    assert!(g.systems.remote().is_empty());
}

#[test]
fn losing_the_host_during_the_replay_ends_the_replay() {
    let Some((mut h, mut g)) = racing() else { return };
    finish(&mut g);
    finish(&mut h);
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Finish);
    press(&mut g, "continue");
    assert!(g.replaying());
    g.lobby_left("h");
    assert_eq!(g.systems.run_screen, Screen::Multiplayer);
    assert!(!g.replaying(), "a replay left running would drive the next stage's car");
}

#[test]
fn losing_the_host_after_clearing_the_last_stage_still_wins_the_car() {
    for shared in [true, false] {
        let Some((mut h, mut g)) = racing() else { return };
        let opponent = g.opponents()[0].clone();
        assert!(!g.owns(&opponent));
        for x in [&mut h, &mut g] {
            let run = x.systems.run_mut().unwrap();
            run.opponent = opponent.clone();
            run.params.stages = 1;
        }
        let money = g.profile.money;
        finish(&mut g);
        if shared {
            finish(&mut h);
            pump(&mut h, &mut g);
        }
        assert_eq!(g.systems.run_screen, if shared { Screen::Finish } else { Screen::Waiting });
        let run = g.systems.run().unwrap();
        let bonus = (run.params.victory_bonus * run.pay_mult).round() as i64;
        let due = run.pay.stage + run.pay.fast + run.pay.coins + bonus;
        g.lobby_left("h");
        assert!(g.owns(&opponent), "shared result: {shared}");
        assert_eq!(g.profile.money - money, due, "the stage and the win are paid once, shared result: {shared}");
        assert_eq!(g.systems.run_screen, Screen::Multiplayer);
    }
}

#[test]
fn a_rally_proposed_while_a_guest_still_reads_its_last_result_can_be_joined() {
    let Some((mut h, mut g)) = racing() else { return };
    let opponent = g.opponents()[0].clone();
    for x in [&mut h, &mut g] {
        let run = x.systems.run_mut().unwrap();
        run.opponent = opponent.clone();
        run.params.stages = 1;
    }
    let money = g.profile.money;
    finish(&mut g);
    finish(&mut h);
    pump(&mut h, &mut g);
    let run = g.systems.run().unwrap();
    let due = run.pay.stage + run.pay.fast + run.pay.coins + (run.params.victory_bonus * run.pay_mult).round() as i64;
    for _ in 0..8 {
        if h.systems.run_screen != Screen::Victory {
            press(&mut h, "continue");
        }
    }
    assert_eq!(h.systems.run_screen, Screen::Victory);
    press(&mut h, "menu");
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Finish);
    pick_rally(&mut h, &mut g);
    assert!(g.owns(&opponent), "the won car is not lost");
    assert_eq!(g.profile.money - money, due, "the stage and the win are paid once");
    assert_eq!(g.systems.run_gift, None, "the next win does not show this car again");
    assert!(!g.systems.invited(), "everyone has picked a car, so the rally starts");
}

#[test]
fn losing_the_host_while_waiting_for_the_others_still_pays_the_cleared_stage() {
    let Some((_h, mut g)) = racing() else { return };
    let money = g.profile.money;
    finish(&mut g);
    assert_eq!(g.systems.run_screen, Screen::Waiting);
    let pay = g.systems.run().unwrap().pay.clone();
    g.lobby_left("h");
    assert_eq!(g.profile.money - money, pay.stage + pay.fast + pay.coins);
}

#[test]
fn losing_the_host_after_losing_the_stage_still_ends_and_counts_the_run() {
    for decided in [false, true] {
        let Some((_h, mut g)) = racing() else { return };
        {
            let run = g.systems.run_mut().unwrap();
            (run.k, run.earned) = (2, 700);
        }
        let before = g.run_stats();
        wreck(&mut g);
        assert_eq!(g.systems.run_screen, Screen::Waiting);
        if decided {
            g.systems.run_screen = Screen::Failed;
        }
        g.lobby_left("h");
        let after = g.run_stats();
        assert!(g.systems.run().is_none(), "the run is left, stage decided: {decided}");
        assert_eq!((after.stages - before.stages, after.earned - before.earned), (2, 700), "stage decided: {decided}");
        assert!(!g.systems.wrecked() && g.car.damage.hp > 0.0, "the car is mended for the menu");
        assert_eq!(g.systems.run_screen, Screen::Multiplayer);
    }
}

#[test]
fn quitting_a_rally_stops_the_seat_and_makes_it_pick_a_car_again() {
    let Some((mut h, mut g)) = racing() else { return };
    g.systems.local_seat = true;
    assert!(h.pause_model().extras.contains(&"Quit run".to_string()), "the host can quit the rally");
    assert!(!g.pause_model().extras.contains(&"Quit run".to_string()), "a guest has no Quit run row");
    let briefed = |x: &mut Game| {
        let screen = std::mem::replace(&mut x.systems.run_screen, Screen::Roadmap);
        let quits = x.run_page().unwrap().entries.iter().any(|e| e.key == "quit");
        x.systems.run_screen = screen;
        quits
    };
    assert_eq!((briefed(&mut h), briefed(&mut g)), (true, false), "nor has the guest's briefing a Quit run button");
    g.run_quit();
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Stage, "a guest calling quit does nothing");
    assert!(g.run_driving());
    h.run_quit();
    pump(&mut h, &mut g);
    assert_ne!(g.systems.run_screen, Screen::Stage, "the seat leaves the stage when the host quits");
    assert!(!g.run_driving(), "the seat is no longer driving");
    press(&mut h, "menu");
    assert_eq!(h.systems.run_screen, Screen::Main);
    press(&mut h, "start");
    let opponent = h.opponents().into_iter().find(|o| h.opponent_open(o)).expect("a rally open");
    press(&mut h, &format!("opp:{opponent}"));
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Cars, "the seat picks a car for the new rally");
    let host_car = h.catalogue_ids()[0].clone();
    press(&mut h, &format!("car:{host_car}"));
    pump(&mut h, &mut g);
    assert_eq!(h.systems.run_screen, Screen::WaitStart, "the host waits for the seat's car pick");
    assert_eq!(g.systems.run_screen, Screen::Cars);
    let seat_car = g.catalogue_ids()[0].clone();
    press(&mut g, &format!("car:{seat_car}"));
    pump(&mut h, &mut g);
    assert!(!h.systems.invited() && !g.systems.invited(), "the new rally starts once both have picked");
}

#[test]
fn a_host_that_is_done_with_the_stage_can_still_end_the_rally_for_everyone() {
    for done in [wreck, finish] {
        let Some((mut h, mut g)) = racing() else { return };
        done(&mut h);
        pump(&mut h, &mut g);
        assert_eq!(h.systems.run_screen, Screen::Waiting, "the host watches the guest");
        assert!(g.run_driving());
        h.run_quit();
        pump(&mut h, &mut g);
        for x in [&h, &g] {
            assert_eq!(x.systems.run_screen, Screen::Over);
        }
        assert!(!g.run_driving(), "the guest is not left racing in a rally without a host");
    }
}

#[test]
fn a_car_that_is_done_with_the_stage_stays_put_while_its_player_watches_the_others() {
    let Some(mut g) = level_game() else { return };
    let at = g.car.vehicle.transform.origin;
    g.place_car_on([at.x as f64 + 60.0, at.z as f64 + 60.0]);
    g.tick(&TickInput::default());
    assert!(g.systems.attempt.off_road_s > 0.0, "the car is off the road");
    g.systems.run_screen = Screen::Waiting;
    let parked = g.car.vehicle.transform.origin;
    let moved = |g: &Game| {
        let o = g.car.vehicle.transform.origin;
        (o.x - parked.x).hypot(o.z - parked.z)
    };
    g.systems.attempt.off_road_s = g.config.f64("off_road_reset_timeout_s");
    g.tick(&TickInput::default());
    assert!(moved(&g) < 1.0, "the off-road clock moved it {} m", moved(&g));
    assert_eq!(g.systems.attempt.off_road_s, 0.0, "nothing is counted down to");
    g.tick(&TickInput::pack(&[0.0; 10], &[game::tick::TICK_RESET]));
    assert!(moved(&g) < 1.0, "the reset button moved it {} m", moved(&g));
    g.reset_to_road();
    assert!(moved(&g) < 1.0, "the pause menu's reset moved it {} m", moved(&g));
}

#[test]
fn a_host_quitting_while_the_last_stage_is_still_driven_keeps_its_victory() {
    let Some((mut h, mut g)) = racing() else { return };
    for x in [&mut h, &mut g] {
        x.systems.run_mut().unwrap().params.stages = 1;
    }
    finish(&mut h);
    pump(&mut h, &mut g);
    assert_eq!(h.systems.run_screen, Screen::Waiting);
    h.run_quit();
    pump(&mut h, &mut g);
    assert_eq!(h.systems.run_screen, Screen::Victory);
    assert_eq!(g.systems.run_screen, Screen::Over);
}

#[test]
fn a_guest_ready_when_the_host_quits_can_press_start_in_the_next_rally() {
    let (Some(mut h), Some(mut g)) = (level_game(), level_game()) else { return };
    link(&mut h, &mut g);
    pick_rally(&mut h, &mut g);
    press(&mut g, "go");
    press(&mut g, "go");
    pump(&mut h, &mut g);
    press(&mut h, "quit");
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        assert_eq!(x.systems.run_screen, Screen::Over);
        press(x, "menu");
    }
    pick_rally(&mut h, &mut g);
    press(&mut g, "go");
    assert_eq!(g.systems.run_screen, Screen::Ready);
    let page = g.run_page().unwrap();
    assert!(page.entries.iter().any(|e| e.key == "go" && !e.greyed), "Start can be pressed again");
}

#[test]
fn a_lobby_stage_shows_the_leaderboard_before_the_draft_for_everyone() {
    let Some((mut h, mut g)) = racing() else { return };
    h.systems.run_mut().unwrap().elapsed_s = 5.0;
    finish(&mut h);
    g.systems.run_mut().unwrap().elapsed_s = 7.0;
    finish(&mut g);
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        for _ in 0..4 {
            if x.systems.run_screen != Screen::Leaderboard {
                press(x, "continue");
            }
        }
        assert_eq!(x.systems.run_screen, Screen::Leaderboard);
    }
    let rows = |x: &Game| x.run_page().unwrap().entries.iter().map(|e| (e.title.clone(), e.extra.clone())).collect::<Vec<_>>();
    let h_rows = rows(&h);
    assert_eq!(h_rows, rows(&g), "everyone sees the same standings");
    assert!(h_rows[0].0.starts_with("1. Player 1"), "{h_rows:?}");
    assert!(h_rows[1].0.starts_with("2. Player 2"), "{h_rows:?}");
    assert!(h_rows[0].1.contains(':'), "the winner shows their time: {h_rows:?}");
    assert!(h_rows[1].1.starts_with('+'), "the others show their gap to the winner: {h_rows:?}");
    let header = h.run_page().unwrap().header;
    assert!(header[0].starts_with("Target "), "{header:?}");
    press(&mut h, "continue");
    press(&mut g, "continue");
    for x in [&h, &g] {
        assert_eq!(x.systems.run_screen, Screen::Damage, "after the leaderboard comes the damage report");
        assert!(x.run_page().unwrap().damage.is_some());
    }
    press(&mut h, "damage:upgrade");
    press(&mut g, "damage:upgrade");
    for x in [&h, &g] {
        assert_eq!(x.systems.run_screen, Screen::Draft);
    }
}

#[test]
fn a_wrecked_car_upgraded_instead_of_repaired_starts_the_next_stage_ready_to_wreck_again() {
    let (Some(mut h), Some(mut g)) = (level_game(), level_game()) else { return };
    link(&mut h, &mut g);
    pick_rally(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        press(x, "go");
        press(x, "go");
    }
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        x.systems.run_mut().unwrap().countdown_s = 0.0;
        x.tick(&TickInput::default());
    }
    wreck(&mut g);
    finish(&mut h);
    pump(&mut h, &mut g);
    to_draft(&mut g);
    let card = g.run_page().unwrap().entries[0].key.clone();
    press(&mut g, &card);
    press(&mut g, "run:take");
    assert_eq!(g.systems.run_screen, Screen::Roadmap);
    let d = &mut g.car.damage;
    assert!(d.hp > 0.0 && d.hp < d.max_hp * 0.05, "it limps on, unrepaired: {}", d.hp);
    let wrecks = d.gave_up_count;
    d.thermal = true;
    d.apply_loss(50.0);
    assert_eq!(d.gave_up_count, wrecks + 1);
}

#[test]
fn a_player_wrecked_in_one_stage_drives_the_next_one() {
    let (Some(mut h), Some(mut g)) = (level_game(), level_game()) else { return };
    link(&mut h, &mut g);
    pick_rally(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        press(x, "go");
        press(x, "go");
    }
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        x.systems.run_mut().unwrap().countdown_s = 0.0;
        x.tick(&TickInput::default());
    }
    wreck(&mut g);
    finish(&mut h);
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        to_draft(x);
        press(x, "back");
        press(x, "damage:repair");
        if x.systems.run_screen == Screen::Damage {
            press(x, "damage:repair");
        }
    }
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        assert_eq!(x.systems.run_screen, Screen::Roadmap);
    }
    for x in [&mut h, &mut g] {
        press(x, "go");
        press(x, "go");
    }
    pump(&mut h, &mut g);
    for x in [&mut h, &mut g] {
        x.systems.run_mut().unwrap().countdown_s = 0.0;
        x.tick(&TickInput::default());
    }
    assert_eq!(g.systems.run().unwrap().phase, Phase::Driving, "the wrecked player is not wrecked again as the stage starts");
    assert!(!g.systems.wrecked());
}

#[test]
fn each_lobby_finish_sounds_once_and_the_groups_result_adds_nothing() {
    let Some((mut h, mut g)) = racing() else { return };
    for x in [&mut h, &mut g] {
        listen(x);
    }
    finish(&mut h);
    pump(&mut h, &mut g);
    finish(&mut g);
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Finish);
    assert_eq!([endings(&mut h), endings(&mut g)], [["finish"], ["finish"]]);

    let Some((mut h, mut g)) = racing() else { return };
    for x in [&mut h, &mut g] {
        listen(x);
    }
    wreck(&mut g);
    pump(&mut h, &mut g);
    finish(&mut h);
    pump(&mut h, &mut g);
    assert_eq!(g.systems.run_screen, Screen::Finish);
    assert_eq!(endings(&mut h), ["finish"]);
    assert!(endings(&mut g).is_empty());
}

#[test]
fn a_player_cut_off_by_the_wait_hears_a_loss_only_when_the_stage_was_lost() {
    for lost in [true, false] {
        let Some((mut h, mut g)) = racing() else { return };
        for x in [&mut h, &mut g] {
            listen(x);
        }
        if lost {
            h.systems.run_mut().unwrap().penalty_s = 100.0;
        }
        finish(&mut h);
        pump(&mut h, &mut g);
        h.tick_no += (WAIT_S * 60.0) as i64;
        h.tick(&TickInput::default());
        pump(&mut h, &mut g);
        assert_ne!(g.systems.run_screen, Screen::Stage);
        assert_eq!(endings(&mut g), if lost { vec!["lost"] } else { vec![] });
        assert_eq!(endings(&mut h), [if lost { "lost" } else { "finish" }]);
    }
}

fn alone(k: usize, retries: i64) -> Option<Game> {
    let mut x = game()?;
    let mut p = Params::from_config(&x.config);
    p.retries = retries;
    let mut run = Run::new(&x.catalogue_ids()[0], "o", 1.0, 3, p);
    run.k = k;
    run.begin_stage(straight(), (0..11).map(f64::from).collect());
    run.countdown_s = 0.0;
    x.systems.start_run(run);
    x.systems.run_screen = Screen::Stage;
    x.tick(&TickInput::default());
    assert_eq!(x.systems.run().unwrap().phase, Phase::Driving);
    Some(x)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seat {
    Alone,
    Host,
    Guest,
}

struct Seated {
    seat: Seat,
    me: Game,
    other: Option<Game>,
    money: i64,
    counted: i64,
}

const STAGES_BEFORE: usize = 2;

#[derive(Debug, PartialEq)]
struct Seen {
    screen: Screen,
    pay: bool,
    counted: i64,
    watching: bool,
}

fn seen(screen: Screen, pay: bool, counted: usize, watching: bool) -> Seen {
    Seen { screen, pay, counted: counted as i64, watching }
}

impl Seated {
    fn new(seat: Seat, retries: i64) -> Option<Seated> {
        let (me, other) = match seat {
            Seat::Alone => (alone(STAGES_BEFORE, retries)?, None),
            Seat::Host => racing_from(STAGES_BEFORE, retries).map(|(h, g)| (h, Some(g)))?,
            Seat::Guest => racing_from(STAGES_BEFORE, retries).map(|(h, g)| (g, Some(h)))?,
        };
        let (money, counted) = (me.profile.money, me.run_stats().stages);
        Some(Seated { seat, me, other, money, counted })
    }

    fn act(&mut self, f: impl FnOnce(&mut Game, Option<&mut Game>)) {
        f(&mut self.me, self.other.as_mut());
        match (self.seat, &mut self.other) {
            (Seat::Host, Some(g)) => pump(&mut self.me, g),
            (Seat::Guest, Some(h)) => pump(h, &mut self.me),
            _ => {}
        }
    }

    fn time_runs_out(&mut self) {
        self.act(|me, other| {
            for x in std::iter::once(me).chain(other) {
                x.tick_no += (WAIT_S * 60.0) as i64;
                x.tick(&TickInput::default());
            }
        });
    }

    fn seen(&self) -> Seen {
        let paid = self.me.profile.money - self.money;
        let due = self.me.systems.run().map_or(paid, |r| r.pay.due());
        assert!(paid == 0 || paid == due, "paid {paid} of {due}: all of it once or none of it");
        Seen { screen: self.me.systems.run_screen, pay: paid > 0, counted: self.me.run_stats().stages - self.counted, watching: self.me.systems.spectating().is_some() }
    }
}

fn too_slow(x: &mut Game) {
    x.systems.run_mut().unwrap().penalty_s = 100.0;
    finish(x);
}

fn quit(x: &mut Game) {
    x.run_quit();
}

fn restart(x: &mut Game) {
    press(x, game::world_systems::run::game::RESTART_STAGE);
}

#[test]
fn every_way_a_stage_ends_pays_counts_and_shows_the_same_for_a_solo_player_a_host_and_a_guest() {
    use Seat::*;
    let nothing = |screen| seen(screen, false, 0, false);
    let waiting = || seen(Screen::Waiting, false, 0, true);
    let counted = |screen, n| seen(screen, false, n, false);
    type End = fn(&mut Game);
    let cases: [(&str, End, i64, [Seen; 3]); 9] = [
        ("finish", finish, 1, [seen(Screen::Finish, true, 0, false), waiting(), waiting()]),
        ("too slow", too_slow, 1, [nothing(Screen::Failed), waiting(), waiting()]),
        ("too slow, no retries", too_slow, 0, [counted(Screen::Over, 2), waiting(), waiting()]),
        ("wreck", wreck, 1, [nothing(Screen::Failed), waiting(), waiting()]),
        ("wreck, no retries", wreck, 0, [counted(Screen::Over, 2), waiting(), waiting()]),
        ("quit", quit, 1, [counted(Screen::Over, 2), counted(Screen::Over, 2), nothing(Screen::Stage)]),
        ("quit, no retries", quit, 0, [counted(Screen::Over, 2), counted(Screen::Over, 2), nothing(Screen::Stage)]),
        ("restart", restart, 1, [nothing(Screen::Stage), nothing(Screen::Stage), nothing(Screen::Stage)]),
        ("restart, no retries", restart, 0, [nothing(Screen::Stage), nothing(Screen::Stage), nothing(Screen::Stage)]),
    ];
    for (name, end, retries, expected) in cases {
        for (seat, expected) in [Alone, Host, Guest].into_iter().zip(expected) {
            let mut s = Seated::new(seat, retries).unwrap();
            s.act(|me, _| end(me));
            assert_eq!(s.seen(), expected, "{name} as {seat:?}");
            let restarted = name == "restart" && seat == Alone;
            assert_eq!(s.me.systems.run().unwrap().retries_left, retries - i64::from(restarted), "{name} as {seat:?}");
        }
    }
}

#[test]
fn quitting_a_finished_stage_pays_it_once_and_counts_it() {
    for seat in [Seat::Alone, Seat::Host] {
        let mut s = Seated::new(seat, 1).unwrap();
        s.act(|me, _| finish(me));
        s.act(|me, _| quit(me));
        assert_eq!(s.seen(), seen(Screen::Over, true, STAGES_BEFORE + 1, false), "{seat:?}");
        s.act(|me, _| press(me, "menu"));
        assert_eq!(s.me.systems.run_screen, Screen::Main);
        assert_eq!(s.me.run_stats().stages - s.counted, STAGES_BEFORE as i64 + 1, "{seat:?}: leaving counts nothing more");
    }
}

#[test]
fn the_groups_result_pays_or_fails_the_host_and_the_guest_alike() {
    type End = fn(&mut Game);
    let cases: [(&str, End, End, Seen); 4] = [
        ("both finish", finish, finish, seen(Screen::Finish, true, 0, false)),
        ("only the other finishes", wreck, finish, seen(Screen::Finish, true, 0, false)),
        ("only this player finishes", finish, too_slow, seen(Screen::Finish, true, 0, false)),
        ("nobody finishes", wreck, too_slow, seen(Screen::Leaderboard, false, 0, false)),
    ];
    for (name, mine, theirs, expected) in cases {
        for seat in [Seat::Host, Seat::Guest] {
            let mut s = Seated::new(seat, 1).unwrap();
            s.act(|me, _| mine(me));
            s.act(|_, other| theirs(other.unwrap()));
            assert_eq!(s.seen(), expected, "{name}, as {seat:?}");
        }
    }
}

#[test]
fn the_wait_running_out_ends_the_stage_for_a_host_and_a_guest_alike() {
    type End = fn(&mut Game);
    let cases: [(End, Seen); 2] = [(finish, seen(Screen::Finish, true, 0, false)), (too_slow, seen(Screen::Leaderboard, false, 0, false))];
    for (theirs, expected) in cases {
        for seat in [Seat::Host, Seat::Guest] {
            let mut s = Seated::new(seat, 1).unwrap();
            s.act(|_, other| theirs(other.unwrap()));
            assert_eq!(s.seen(), seen(Screen::Stage, false, 0, false), "{seat:?} drives on");
            s.time_runs_out();
            assert_eq!(s.seen(), expected, "as {seat:?}");
        }
    }
}

#[test]
fn the_other_player_leaving_ends_the_run_only_for_the_guest() {
    for (seat, expected) in [(Seat::Host, seen(Screen::Stage, false, 0, false)), (Seat::Guest, seen(Screen::Multiplayer, false, STAGES_BEFORE, false))] {
        let mut s = Seated::new(seat, 1).unwrap();
        s.me.lobby_left(if seat == Seat::Host { "g" } else { "h" });
        assert_eq!(s.seen(), expected, "as {seat:?}");
        assert_eq!(s.me.systems.run().is_some(), seat == Seat::Host);
    }
}

#[test]
fn a_result_sent_twice_pays_the_stage_once_and_leaves_the_replay_playing() {
    let mut s = Seated::new(Seat::Guest, 1).unwrap();
    s.act(|me, _| finish(me));
    s.act(|_, other| wreck(other.unwrap()));
    assert_eq!(s.seen(), seen(Screen::Finish, true, 0, false));
    press(&mut s.me, "continue");
    assert_eq!(s.me.systems.run_screen, Screen::Replay);
    s.me.lobby_receive("h", game::world_systems::run::lobby::Msg::Result { stage: STAGES_BEFORE, cleared: true, standings: Vec::new() });
    assert_eq!(s.seen(), seen(Screen::Replay, true, 0, false));
}

#[test]
fn whatever_ends_the_stage_the_run_earned_exactly_what_the_purse_gained() {
    use Seat::*;
    const PAID_STUNTS: i64 = 40;
    type End = fn(&mut Game);
    let cases: [(&str, End, &[Seat]); 5] = [("finish", finish, &[Alone, Host, Guest]), ("too slow", too_slow, &[Alone, Host, Guest]), ("wreck", wreck, &[Alone, Host, Guest]), ("quit", quit, &[Alone, Host]), ("restart", restart, &[Alone])];
    for (name, end, seats) in cases {
        for &seat in seats {
            let mut s = Seated::new(seat, 1).unwrap();
            s.act(|me, _| {
                me.systems.stunts.earned += PAID_STUNTS;
                me.profile.money += PAID_STUNTS;
                end(me);
            });
            if s.me.systems.run_screen == Screen::Waiting {
                s.act(|_, other| wreck(other.unwrap()));
            }
            if s.me.systems.run_screen == Screen::Leaderboard {
                s.act(|me, _| press(me, "continue"));
            }
            if s.me.systems.run_screen == Screen::Failed {
                s.act(|me, other| press(if seat == Guest { other.unwrap() } else { me }, "give_up"));
            }
            let run = s.me.systems.run().unwrap();
            assert_eq!(run.earned, s.me.profile.money - s.money, "{name} as {seat:?}, on {:?}", s.me.systems.run_screen);
        }
    }
}

#[test]
fn a_reroll_changes_only_the_cards_of_the_player_who_used_it() {
    for host_rerolls in [true, false] {
        let Some((mut h, mut g)) = racing() else { return };
        finish(&mut h);
        finish(&mut g);
        pump(&mut h, &mut g);
        to_draft(&mut h);
        if host_rerolls {
            press(&mut h, "run:reroll");
        }
        pump(&mut h, &mut g);
        to_draft(&mut g);
        let offer = |x: &Game| x.systems.run().unwrap().offer.clone();
        let shared = h.systems.lobby().and_then(|l| l.draft_cards(0)).unwrap();
        if !host_rerolls {
            press(&mut g, "run:reroll");
        }
        let (user, other) = if host_rerolls { (&mut h, &mut g) } else { (&mut g, &mut h) };
        assert_eq!(offer(other), shared, "the other player keeps the shared cards");
        let dealt = offer(user);
        assert!(dealt.iter().all(|c| !shared.contains(c)), "{shared:?} became {dealt:?}");
        press(user, "back");
        press(user, "damage:upgrade");
        pump(&mut h, &mut g);
        let (user, other) = if host_rerolls { (&h, &g) } else { (&g, &h) };
        assert_eq!((offer(user), offer(other)), (dealt, shared), "leaving the draft and coming back keeps both hands");
        assert_eq!((user.systems.run().unwrap().rerolls_left, other.systems.run().unwrap().rerolls_left), (0, 1));
    }
}
