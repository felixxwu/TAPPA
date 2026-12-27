//! The rally-run screens and money flow on a game with no level: what each screen offers and what its cards do.

use game::world_systems::run::game::Screen;
use game::world_systems::run::{stage::Stage, Params, Phase, Run, WrongWay, REPAIR};
use game::{Game, TickInput};
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use serde_json::{json, Value};

fn game() -> Option<Game> {
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    Some(Game::new(gw, car))
}

fn keys(g: &Game) -> Vec<String> {
    g.run_page().map(|p| p.entries.iter().chain(&p.footer).map(|e| e.key.clone()).filter(|k| !k.is_empty()).collect()).unwrap_or_default()
}

fn straight() -> Stage {
    let line: Vec<[f32; 2]> = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
    Stage { ids: (0..11).collect(), length_m: 100.0, line, exits: vec![] }
}

fn cleared_run(g: &mut Game, car: &str) {
    let opponent = first_car(g);
    let mut run = Run::new(car, &opponent, 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.phase = Phase::Cleared;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Cleared;
}

fn first_car(g: &Game) -> String {
    g.catalogue_ids()[0].clone()
}

fn new_player(g: &mut Game) -> String {
    let starter = g.authored.get("level_car_id").and_then(config::Value::as_str).unwrap().to_string();
    g.profile.cars = vec![json!(starter)];
    starter
}

fn won_last_stage(g: &mut Game, car: &str, opponent: &str) {
    cleared_run(g, car);
    let run = g.systems.run_mut().unwrap();
    run.opponent = opponent.into();
    run.k = run.params.stages - 1;
    g.run_key("continue");
}

#[test]
fn the_main_screen_leads_to_the_opponents_garage_and_stats_and_back() {
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    assert_eq!(g.systems.run_screen, Screen::Main);
    for (key, screen) in [("start", Screen::Opponents), ("garage", Screen::Garage), ("stats", Screen::Stats)] {
        assert!(keys(&g).contains(&key.to_string()));
        g.run_key(key);
        assert_eq!(g.systems.run_screen, screen);
        g.run_key("back");
        assert_eq!(g.systems.run_screen, Screen::Main);
    }
}

#[test]
fn the_main_screen_cards_are_centred_with_nothing_under_their_titles() {
    let Some(mut g) = game() else { return };
    (g.systems.can_multiplayer, g.systems.can_quit) = (true, true);
    g.run_menu_boot();
    let page = g.run_page().unwrap();
    assert!(page.cards_centred);
    for e in &page.entries {
        assert_eq!([&e.desc, &e.subtitle, &e.perf, &e.extra, &e.note], [""; 5], "{}", e.key);
    }
}

#[test]
fn a_rally_opens_when_a_car_you_own_scores_its_minimum_or_more() {
    let Some(mut g) = game() else { return };
    let starter = new_player(&mut g);
    let mine = g.perf_of_car(&starter).unwrap();
    for id in g.opponents() {
        assert_eq!(g.opponent_open(&id), mine >= g.entry_min(&id), "{id}");
    }
    let _ = g.config.set("run_entry_below", config::Value::Float(10_000.0));
    assert!(g.opponents().iter().all(|id| g.opponent_open(id)), "a low minimum lets every car in");
    let _ = g.config.set("run_entry_below", config::Value::Float(0.0));
    for id in g.opponents() {
        let min = g.entry_min(&id);
        let score = g.perf_of(&game::fitting::record(&id, &[])).unwrap();
        assert_eq!(min % 10, 0, "{id}");
        assert!((0..10).contains(&(score - min)), "no margin rounds only down to the ten below the opponent's own score");
    }
}

#[test]
fn a_car_far_better_than_the_opponent_can_still_enter() {
    let mut g = game().unwrap();
    let (slow, _) = field_with_a_slow_car_below_the_minimum(&mut g);
    g.profile.cars = g.catalogue_ids().into_iter().map(|id| json!(id)).collect();
    g.config.set("level_car_id", config::Value::Str(String::new())).unwrap();
    let fast = g.catalogue_ids().into_iter().max_by_key(|id| g.perf_of_car(id)).unwrap();
    assert!(g.perf_of_car(&fast) > g.perf_of_car(&slow));
    assert!(g.can_enter(&fast, &slow));
}

#[test]
fn a_closed_rally_shows_a_lock_where_an_open_one_shows_a_trophy_and_neither_shows_a_car() {
    let Some(mut g) = game() else { return };
    new_player(&mut g);
    g.run_menu_boot();
    g.run_key("start");
    for (below, open) in [(10_000.0, true), (-10_000.0, false)] {
        let _ = g.config.set("run_entry_below", config::Value::Float(below));
        for e in g.run_page().unwrap().entries {
            let id = e.key.trim_start_matches("opp:");
            assert_eq!(g.opponent_open(id), open, "{id}");
            assert_eq!((e.car.as_str(), e.icon.as_str()), ("", if open { "trophy" } else { "lock" }), "{id}");
        }
    }
}

#[test]
fn a_rally_card_shows_its_opponent_and_its_minimum_and_nothing_else() {
    let Some(mut g) = game() else { return };
    let starter = new_player(&mut g);
    g.config.set("run_stage_pay_growth", config::Value::Float(1.0)).unwrap();
    let gap = g.perf_of_car(&g.opponents()[0]).unwrap() - g.perf_of_car(&starter).unwrap();
    g.config.set_num("run_entry_below", gap.max(0) as f64).unwrap();
    g.run_menu_boot();
    g.run_key("start");
    let page = g.run_page().unwrap();
    assert_eq!(page.entries.len(), g.opponents().len(), "every opponent is listed");
    assert!(!g.opponents().contains(&starter), "the starter car is nobody's prize");
    for e in &page.entries {
        let id = e.key.trim_start_matches("opp:");
        assert!(e.title.starts_with("Rally "));
        let name = config::Catalogue::by_id(&g.catalogue.cars, id).and_then(|c| c.get("name")).and_then(config::Value::as_str).unwrap();
        assert_eq!(e.desc, format!("Reward: {name}"), "the card names the car to win");
        let pay = Params::from_config(&g.config).stage_pay(g.opponent_pay_mult(id), 0);
        assert_eq!(e.pay, format!("{} per stage", ui::number::money(pay)), "{id}");
        assert!(e.perf.is_empty() && e.subtitle.is_empty(), "{id}");
        assert_eq!(e.note, if g.opponent_open(id) { "" } else { "Your cars are too slow" }, "{id}");
        assert_eq!(e.extra, format!("MIN. PI {}", g.entry_min(id)), "{id}");
        let want = if g.opponent_open(id) { ui::theme::Role::Green } else { ui::theme::Role::Muted };
        assert_eq!(e.role, Some(want), "the requirement is green when you can enter and grey when you can't");
        assert_eq!(e.greyed, !g.opponent_open(id), "{id}");
    }
    if let Some(locked) = g.opponents().into_iter().find(|id| !g.opponent_open(id)) {
        g.run_key(&format!("opp:{locked}"));
        assert_eq!(g.systems.run_screen, Screen::Opponents, "a closed rally can't be raced");
    }
    let open = g.opponents().into_iter().find(|id| g.opponent_open(id)).expect("someone to race");
    g.run_key(&format!("opp:{open}"));
    assert_eq!(g.systems.run_screen, Screen::Cars);
    assert_eq!(keys(&g), vec![format!("car:{starter}")]);
    assert_eq!(g.run_page().unwrap().entries[0].extra, "Stock");
    assert!(g.run_page().unwrap().entries[0].dim_extra, "the parts line is grey, not gold");
    g.run_key(&format!("fit:car:{starter}"));
    assert_eq!(g.systems.run_screen, Screen::Parts);
    g.run_key("back");
    assert_eq!(g.systems.run_screen, Screen::Cars, "back to where the parts were opened from");
}

fn field_with_a_slow_car_below_the_minimum(g: &mut Game) -> (String, String) {
    g.config.set_num("run_entry_below", 0.0).unwrap();
    let opponent = g.opponents().pop().unwrap();
    let slow = g.catalogue_ids().into_iter().find(|id| *id != opponent).unwrap();
    for spec in &mut g.catalogue.cars {
        if spec.get("id").and_then(config::Value::as_str) != Some(slow.as_str()) {
            continue;
        }
        let config::Value::Map(fields) = spec else { continue };
        for (_, mass) in fields.iter_mut().filter(|(key, _)| key == "mass") {
            *mass = config::Value::Float(100_000.0);
        }
    }
    assert!(g.perf_of_car(&slow).unwrap() < g.entry_min(&opponent), "the slow car is below the minimum");
    (slow, opponent)
}

#[test]
fn the_car_pick_greys_out_cars_below_the_minimum_and_wont_start_with_them() {
    let Some(mut g) = game() else { return };
    let (outside, opponent) = field_with_a_slow_car_below_the_minimum(&mut g);
    g.profile.cars = g.catalogue_ids().into_iter().map(|id| json!(id)).collect();
    let min = g.entry_min(&opponent);
    let fits = |g: &Game, id: &str| g.perf_of_car(id).is_some_and(|p| p >= min);
    g.run_menu_boot();
    g.run_key("start");
    g.run_key(&format!("opp:{opponent}"));
    let page = g.run_page().unwrap();
    for e in &page.entries {
        let ok = fits(&g, e.key.trim_start_matches("car:"));
        assert_eq!(e.greyed, !ok, "{}", e.key);
        assert_eq!(e.note, if ok { String::new() } else { format!("MIN. PI {min}") }, "{}", e.key);
    }
    assert!(!page.entries[page.selected].greyed, "the pick opens on a car that can enter");
    assert!(!g.can_enter(&outside, &opponent));
    g.run_key(&format!("car:{outside}"));
    assert_eq!(g.systems.run_screen, Screen::Cars);
    assert!(g.systems.run().is_none());
    g.run_key(&format!("fit:car:{outside}"));
    assert_eq!(g.systems.run_screen, Screen::Parts, "parts can still bring the car up to the minimum");
}

#[test]
fn a_lobby_lets_every_player_bring_any_car() {
    let Some(mut g) = game() else { return };
    let (outside, opponent) = field_with_a_slow_car_below_the_minimum(&mut g);
    g.profile.cars = vec![json!(outside)];
    g.systems.enter_lobby(game::world_systems::run::lobby::Lobby::guest("K7Q2", "g", "h"));
    g.systems.run_opponent = opponent.clone();
    g.systems.run_screen = Screen::Cars;
    assert!(g.run_page().unwrap().entries.iter().all(|e| !e.greyed));
    assert!(g.can_enter(&outside, &opponent), "a guest who has no car good enough still starts with everyone else");
}

#[test]
fn a_won_rally_has_a_gold_trophy_and_still_names_its_reward() {
    let Some(mut g) = game() else { return };
    new_player(&mut g);
    let prize = g.opponents()[0].clone();
    g.profile.cars.push(json!({"model_id": prize}));
    g.config.set("run_entry_below", config::Value::Float(10_000.0)).unwrap();
    g.run_menu_boot();
    g.run_key("start");
    for e in g.run_page().unwrap().entries {
        let id = e.key.trim_start_matches("opp:");
        let won = id == prize;
        assert_eq!(e.icon_role, won.then_some(ui::theme::Role::Gold), "{id}");
        assert!(e.desc.starts_with("Reward: "), "{id}: {}", e.desc);
    }
}

#[test]
fn winning_a_run_hands_over_the_opponents_car_once_and_losing_doesnt() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    let opponent = g.opponents()[0].clone();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.systems.run_mut().unwrap().opponent = opponent.clone();
    g.run_quit();
    assert!(!g.owns(&opponent), "a lost run gives nothing");
    won_last_stage(&mut g, &car, &opponent);
    assert_eq!(g.systems.run_screen, Screen::Victory);
    assert!(g.owns(&opponent));
    assert_eq!(g.run_page().unwrap().gift.map(|x| x.car), Some(opponent.clone()), "the victory screen shows the prize");
    g.run_key("garage");
    assert_eq!(g.systems.run_screen, Screen::Garage);
    g.run_key("back");
    won_last_stage(&mut g, &car, &opponent);
    assert_eq!(keys(&g), vec!["menu".to_string()], "no second prize");
    assert_eq!(g.profile.cars.iter().filter(|c| **c == json!(opponent)).count(), 1);
}

#[test]
fn the_garage_shows_the_owned_cars_the_money_and_how_many_are_left_to_win() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    g.profile.money = 1234;
    g.run_key("garage");
    let page = g.run_page().unwrap();
    assert_eq!(page.header, ["£1.23K"]);
    assert_eq!(page.entries[page.selected].key, format!("car:{car}"));
    let left = g.catalogue.cars.len() - g.profile.cars.len();
    let last = page.entries.last().unwrap();
    assert_eq!((last.title.as_str(), last.greyed), (format!("{left} to win").as_str(), true));
    assert_eq!(page.back_key.as_deref(), Some("back"));
}

#[test]
fn each_garage_card_carries_its_cars_full_figures_with_the_best_of_the_garage_marked() {
    let Some(mut g) = game() else { return };
    let (template, mass) = fastest_car(&g);
    g.catalogue.cars = vec![car_like(&template, "light", mass), car_like(&template, "heavy", mass * 2.0)];
    g.profile.cars = vec![json!("light"), json!("heavy")];
    g.run_menu_boot();
    g.run_key("garage");
    let page = g.run_page().unwrap();
    let card = |g: &game::pages::run::RunPage, id: &str| g.entries.iter().find(|e| e.key == format!("car:{id}")).unwrap().stats.clone();
    let owned = game::fitting::record("light", &[]);
    let sheet = game::world_systems::run::compare::sheet(&g, &owned, &owned);
    let shown: Vec<(String, String)> = card(&page, "light").into_iter().map(|s| (s.name, s.value)).collect();
    let expected: Vec<(String, String)> = sheet.into_iter().filter(|s| s.name != "Performance").map(|s| (s.name, s.before)).collect();
    assert_eq!(shown, expected, "the whole sheet but the PI, which the card shows on its own");
    let best = |id: &str, name: &str| card(&page, id).into_iter().find(|s| s.name == name).unwrap().best;
    assert_eq!((best("light", "Weight"), best("heavy", "Weight")), (true, false), "less weight is better");
    assert_eq!((best("light", "Power"), best("heavy", "Power")), (false, false), "nothing stands out when every car is the same");
    g.profile.cars = vec![json!("light")];
    assert!(card(&g.run_page().unwrap(), "light").iter().all(|s| !s.best), "a lone car has nothing to beat");
}

fn car_like(template: &config::Value, id: &str, mass: f64) -> config::Value {
    let config::Value::Map(mut car) = template.clone() else { panic!("a car is a map") };
    car.retain(|(k, _)| k != "id" && k != "mass");
    car.extend([("id".into(), config::Value::Str(id.into())), ("mass".into(), config::Value::Float(mass))]);
    config::Value::Map(car)
}

fn spread_scores(g: &mut Game) {
    for (k, v) in [("perf_ref_time_s", 40.0), ("perf_ref_pi", 500.0), ("perf_exponent", 1.0)] {
        g.config.set(k, config::Value::Float(v)).unwrap();
    }
}

fn fastest_car(g: &Game) -> (config::Value, f64) {
    let fastest = g.catalogue_ids().into_iter().max_by_key(|id| g.perf_of_car(id)).unwrap();
    let template = config::Catalogue::by_id(&g.catalogue.cars, &fastest).unwrap().clone();
    let mass = template.get("mass").and_then(config::Value::as_f64).unwrap();
    (template, mass)
}

fn listed(g: &Game, prefix: &str) -> (Vec<String>, String) {
    let page = g.run_page().unwrap();
    let cars: Vec<String> = page.entries.iter().filter_map(|e| e.key.strip_prefix(prefix).map(String::from)).collect();
    (cars, page.entries[page.selected].key.clone())
}

#[test]
fn the_garage_lists_cars_by_performance_index_then_id_and_stays_on_the_picked_car() {
    let Some(mut g) = game() else { return };
    spread_scores(&mut g);
    let (template, mass) = fastest_car(&g);
    g.catalogue.cars = vec![car_like(&template, "beta", mass), car_like(&template, "alpha", mass), car_like(&template, "zeta", 100_000.0)];
    g.profile.cars = vec![json!("beta"), json!("alpha"), json!("zeta")];
    assert!(g.perf_of_car("zeta") < g.perf_of_car("alpha"));
    g.run_menu_boot();
    g.run_key("garage");
    assert_eq!(listed(&g, "car:").0, ["zeta", "alpha", "beta"]);
    g.run_key("car:zeta");
    g.catalogue.cars[2] = car_like(&template, "zeta", mass / 2.0);
    g.run_key("back");
    assert_eq!(listed(&g, "car:"), (vec!["alpha".to_string(), "beta".into(), "zeta".into()], "car:zeta".into()));
}

#[test]
fn rally_free_roam_and_car_lists_go_by_performance_index_and_the_fastest_car_is_picked_first() {
    let Some(mut g) = game() else { return };
    spread_scores(&mut g);
    let (template, mass) = fastest_car(&g);
    g.catalogue.cars = [("a", mass), ("d", mass * 1.5), ("b", mass * 1.5), ("c", mass * 3.0)].map(|(id, m)| car_like(&template, id, m)).into();
    g.profile.cars = vec![json!("a"), json!("d"), json!("b"), json!("c")];
    assert!(g.perf_of_car("c") < g.perf_of_car("b") && g.perf_of_car("b") < g.perf_of_car("a"), "{:?}", ["a", "b", "c"].map(|id| g.perf_of_car(id)));
    let order = ["c", "b", "d", "a"];
    assert_eq!(g.opponents(), order);
    g.systems.run_screen = Screen::RoamCars;
    assert_eq!(listed(&g, "car:").0, order);
    g.run_menu_boot();
    g.run_key("start");
    g.run_key("opp:c");
    assert_eq!(listed(&g, "car:"), (order.map(String::from).to_vec(), "car:a".into()));
}

#[test]
fn a_car_holds_three_parts_one_of_each_type_and_keeps_them_to_itself() {
    let Some(mut g) = game() else { return };
    let (a, b) = (g.catalogue_ids()[0].clone(), g.catalogue_ids()[1].clone());
    g.profile.cars = vec![json!(a), json!(b)];
    g.profile.money = i64::MAX / 4;
    let parts: Vec<String> = game::fitting::shop_items(&g.catalogue, &a).into_iter().filter(|p| p != game::fitting::SWAP).collect();
    for p in &parts {
        assert!(g.buy_part(&a, p));
        assert!(!g.buy_part(&a, p), "a part is bought once");
    }
    let fitted = g.fitted_parts(&a);
    assert_eq!(fitted.len(), g.part_slots());
    let mut types: Vec<&str> = fitted.iter().map(|p| game::fitting::part_type(p)).collect();
    types.dedup();
    assert_eq!(types.len(), fitted.len());
    let spare = parts.iter().find(|p| !fitted.contains(p) && game::fitting::kit_mode(p).is_none()).unwrap();
    assert!(!g.toggle_part(&a, spare), "no free slot");
    assert!(g.toggle_part(&a, &fitted[0]), "taking one off is free");
    assert!(g.toggle_part(&a, spare));
    assert!(g.bought_parts(&b).is_empty() && !g.toggle_part(&b, spare), "parts stay with their car");
}

#[test]
fn buying_a_part_asks_first_and_needs_the_money() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    g.profile.money = 0;
    g.run_menu_boot();
    g.run_key("garage");
    g.run_key(&format!("car:{car}"));
    let group = keys(&g)[0].clone();
    g.run_key(&group);
    assert!(g.run_page().unwrap().entries.iter().all(|e| e.greyed), "nothing is affordable");
    let key = keys(&g)[0].clone();
    g.run_key(&key);
    assert!(g.run_page().unwrap().confirm.is_none());
    g.profile.money = i64::MAX / 4;
    g.run_key(&key);
    assert!(g.run_page().unwrap().confirm.is_some());
    g.run_key("run:cancel");
    assert!(g.bought_parts(&car).is_empty());
    g.run_key(&key);
    g.run_key("run:buy");
    assert_eq!(g.bought_parts(&car).len(), 1);
    assert!(g.profile.money < i64::MAX / 4);
}

#[test]
fn the_buy_confirmation_shows_how_the_part_changes_the_performance_index() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    g.profile.money = i64::MAX / 4;
    g.run_menu_boot();
    g.run_key("garage");
    g.run_key(&format!("car:{car}"));
    let group = keys(&g)[0].clone();
    g.run_key(&group);
    let key = keys(&g)[0].clone();
    g.run_key(&key);
    let page = g.run_page().unwrap();
    let stats = page.confirm.unwrap().stats;
    let pi = stats.iter().find(|s| s.name == "Performance").expect("a PI row");
    assert!(pi.before.starts_with("PI ") && pi.after.starts_with("PI "));
}

#[test]
fn the_parts_page_shows_the_points_each_part_adds_and_the_total_over_stock() {
    let Some(mut g) = game() else { return };
    let ids = g.catalogue_ids();
    let car = ids[0].clone();
    g.profile.cars = ids.iter().map(|id| json!(id)).collect();
    g.profile.money = i64::MAX / 4;
    g.run_menu_boot();
    g.run_key("garage");
    g.run_key(&format!("car:{car}"));
    assert_eq!(g.run_page().unwrap().slots_total, "+0 PI", "a stock car");
    assert!(g.buy_part(&car, "turbo") && g.buy_part(&car, game::fitting::SWAP));
    let donor = g.swap_donors(&car)[0].clone();
    assert!(g.fit_engine(&car, &donor));
    let swap = game::fitting::swap_part(&donor);
    let score = |parts: &[&str]| g.perf_of(&game::fitting::record(&car, &parts.iter().map(|p| (p.to_string(), g.part_level(p))).collect::<Vec<_>>())).unwrap();
    let both = score(&["turbo", &swap]);
    let points = |n: i64| format!("{n:+} PI");
    let (stock, turbo, engine) = (score(&[]), points(both - score(&[&swap])), points(both - score(&["turbo"])));
    let with_supercharger = points(score(&["turbo", &swap, "supercharger"]) - both);
    g.run_key("group:Engine");
    let page = g.run_page().unwrap();
    assert_eq!(page.slots_total, points(both - stock));
    assert_eq!(page.slots.iter().map(|s| s.perf.as_str()).collect::<Vec<_>>(), [turbo.as_str(), &engine, ""]);
    let row = |id: &str| page.entries.iter().find(|e| e.key == format!("part:{id}")).unwrap();
    assert_eq!((&row("turbo").perf, &row(game::fitting::SWAP).perf), (&turbo, &engine));
    assert_eq!(row("supercharger").perf, with_supercharger, "a part not fitted counts on top of what is");
    assert!(page.entries.iter().all(|e| e.desc.is_empty()));
}

#[test]
fn an_engine_swap_not_fitted_shows_the_most_an_owned_engine_adds() {
    let Some(mut g) = game() else { return };
    let ids = g.catalogue_ids();
    let car = ids[0].clone();
    g.profile.cars = vec![json!(car)];
    assert_eq!(g.part_gain(&car, game::fitting::SWAP), None, "no other engine to fit");
    g.profile.cars = ids.iter().map(|id| json!(id)).collect();
    let score = |parts: &[(String, i64)]| g.perf_of(&game::fitting::record(&car, parts)).unwrap();
    let best = g.swap_donors(&car).iter().map(|d| score(&[(game::fitting::swap_part(d), 1)])).max().unwrap();
    assert_eq!(g.part_gain(&car, game::fitting::SWAP), Some(best - score(&[])));
}

fn pay_curve(g: &mut Game, reference: f64, doubling: f64) {
    g.config.set("run_money_pi_reference", config::Value::Float(reference)).unwrap();
    g.config.set("run_money_pi_doubling", config::Value::Float(doubling)).unwrap();
}

#[test]
fn a_faster_car_pays_more_to_beat_and_for_the_same_part() {
    let Some(mut g) = game() else { return };
    for (k, v) in [("perf_ref_time_s", 40.0), ("perf_ref_pi", 500.0), ("perf_exponent", 1.0), ("run_part_min_pi", 10_000.0)] {
        g.config.set(k, config::Value::Float(v)).unwrap();
    }
    let ids = g.opponents();
    let (slow, fast) = (ids[0].clone(), ids[ids.len() - 1].clone());
    let score = |g: &Game, id: &str| g.perf_of(&game::fitting::record(id, &[])).unwrap();
    assert!(score(&g, &fast) > score(&g, &slow));
    pay_curve(&mut g, 0.0, 50.0);
    assert!(g.opponent_pay_mult(&fast) > g.opponent_pay_mult(&slow));
    let part = game::fitting::shop_parts(&g.catalogue, &slow)[0].clone();
    assert!(g.part_price(&fast, &part) > g.part_price(&slow, &part));
}

#[test]
fn the_pay_multiplier_doubles_over_its_doubling_distance_and_never_drops_below_one() {
    let Some(mut g) = game() else { return };
    pay_curve(&mut g, 200.0, 50.0);
    let got = [Some(100), Some(200), Some(250), Some(300), None].map(|pi| g.pay_mult(pi));
    assert_eq!(got, [1.0, 1.0, 2.0, 4.0, 1.0]);
}

#[test]
fn a_resumed_run_pays_what_its_rally_card_says() {
    let Some(mut g) = game() else { return };
    pay_curve(&mut g, 0.0, 100.0);
    drafting(&mut g);
    let opponent = g.systems.run().unwrap().opponent.clone();
    g.run_key("save_quit");
    g.run_key("start");
    g.run_key("continue");
    assert!(g.opponent_pay_mult(&opponent) > 1.0);
    assert_eq!(g.systems.run().unwrap().pay_mult, g.opponent_pay_mult(&opponent));
}

#[test]
fn a_draft_offers_only_upgrades_below_the_top_level_whatever_is_fitted() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    g.profile.cars = vec![json!(car)];
    g.profile.money = i64::MAX / 4;
    cleared_run(&mut g, &car);
    let stock = g.run_pool(g.systems.run().unwrap());
    assert!(g.buy_part(&car, "turbo") && g.buy_part(&car, "aero"));
    assert_eq!(g.run_pool(g.systems.run().unwrap()), stock, "parts never crowd the draft");
    assert!(game::fitting::systems(&g.catalogue).iter().all(|s| stock.contains(s)));
    let max = g.systems.run().unwrap().params.level_max;
    g.systems.run_mut().unwrap().taken = vec![("engine".into(), max - 1)];
    assert!(!g.run_pool(g.systems.run().unwrap()).contains(&"engine".to_string()));
}

#[test]
fn a_level_never_makes_the_car_worse() {
    let Some(g) = game() else { return };
    let car = first_car(&g);
    let field = |parts: &[(String, i64)]| game::fitting::field(&g.catalogue, &g.authored, &g.config, &game::fitting::record(&car, parts)).unwrap();
    let max = g.config.f64("run_level_max") as i64;
    let up = ["wheel_friction_slip_front", "brake_torque", "downforce_rear", "nitrous_boost_gain"];
    let down = ["mass", "shift_time"];
    let fitted = game::fitting::shop_parts(&g.catalogue, &car).into_iter().filter(|id| game::fitting::kit_mode(id).is_none());
    for part in fitted.map(Some).chain([None]) {
        for system in game::fitting::systems(&g.catalogue) {
            for level in 1..max {
                let with = |l| field(&part.iter().map(|p| (p.clone(), 1)).chain([(system.clone(), l)]).collect::<Vec<_>>());
                let (a, b) = (with(level), with(level + 1));
                let what = format!("{part:?} {system} {level}");
                assert!(up.iter().all(|f| b.cfg.f64(f) >= a.cfg.f64(f)), "{what}");
                assert!(down.iter().all(|f| b.cfg.f64(f) <= a.cfg.f64(f)), "{what}");
                assert!(game::fitting::power_w(&b.cfg) >= game::fitting::power_w(&a.cfg) && b.max_hp >= a.max_hp, "{what}");
                assert!(a.cfg.f64("nitrous_boost_gain") == 0.0 || b.cfg.f64("nitrous_heat_c_per_s") <= a.cfg.f64("nitrous_heat_c_per_s"), "{what}");
                assert!(b.cfg.f64("drag_coefficient") <= a.cfg.f64("drag_coefficient"), "{what}");
            }
        }
    }
}

#[test]
fn a_part_levels_up_with_its_system_and_the_card_says_so() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    g.profile.cars = vec![json!(car)];
    g.profile.money = i64::MAX / 4;
    for part in game::fitting::shop_parts(&g.catalogue, &car).iter().filter(|p| game::fitting::kit_mode(p).is_none()) {
        let system = game::fitting::follows(&g.catalogue, part).expect("every part levels with a system").to_string();
        assert!(game::fitting::is_system(&g.catalogue, &system), "{part}");
        let field = |l| game::fitting::field(&g.catalogue, &g.authored, &g.config, &game::fitting::record(&car, &[(part.clone(), 1), (system.clone(), l)])).unwrap().cfg;
        let alone = |l| game::fitting::field(&g.catalogue, &g.authored, &g.config, &game::fitting::record(&car, &[(system.clone(), l)])).unwrap().cfg;
        let gain = |l| ["turbo_boost_gain", "supercharger_boost_gain", "nitrous_boost_gain", "downforce_rear", "mass"].map(|f| (field(l).f64(f) - alone(l).f64(f)).abs()).iter().sum::<f64>();
        assert!(gain(2) > gain(1), "{part} grows with {system}");
    }
    assert!(g.buy_part(&car, "turbo"));
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.run_key("damage:upgrade");
    g.systems.run_mut().unwrap().offer = vec!["engine".into()];
    assert!(g.run_page().unwrap().entries[0].subtitle.ends_with(" too"));
}

#[test]
fn a_run_starts_with_the_fitted_parts_at_level_1() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    g.profile.cars = vec![json!(car)];
    g.profile.money = i64::MAX / 4;
    g.buy_part(&car, "turbo");
    assert_eq!(g.run_record(&car)["parts"], json!([{"id": "turbo", "level": 1}]));
}

#[test]
fn a_cleared_stage_opens_the_damage_report_and_repair_skips_the_draft() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Damage);
    assert_eq!(keys(&g), ["damage:repair", "damage:upgrade"]);
    let page = g.run_page().unwrap();
    assert!(page.damage.is_some(), "the report carries the health timeline");
    assert_eq!(page.entries[0].title, "Repair to 100%");
    assert!(page.entries.iter().all(|e| e.desc.is_empty() && !e.note.is_empty()), "each card has one line under its title");
    g.car.damage.hp = g.car.damage.max_hp * 0.5;
    g.car.damage.engine_temp = 100.0;
    let k = g.systems.run().unwrap().k;
    g.run_key("damage:repair");
    assert_eq!(g.car.damage.hp, g.car.damage.max_hp, "Repair mends the car fully");
    assert_eq!(g.car.damage.engine_temp, 0.0, "and cools the engine");
    assert_eq!(g.systems.run().unwrap().k, k + 1, "and goes straight to the next stage");
    assert_ne!(g.systems.run_screen, Screen::Draft, "Repair skips the upgrade screen");
}

#[test]
fn repairing_with_health_above_half_asks_before_skipping_the_upgrade() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.car.damage.hp = g.car.damage.max_hp * 0.75;
    let k = g.systems.run().unwrap().k;
    g.run_key("damage:repair");
    assert_eq!(g.systems.run_screen, Screen::Damage, "the reminder holds the player on the report");
    let popup = g.run_page().unwrap().confirm.expect("a modal reminds them repairing skips the upgrade");
    assert_eq!(popup.actions[popup.default_index].key, "damage:repair", "it opens on Repair");
    assert_eq!(popup.actions[popup.back_index as usize].key, "run:cancel", "and back cancels");
    g.run_key("run:cancel");
    assert!(g.run_page().map_or(true, |p| p.confirm.is_none()), "Cancel dismisses the reminder");
    assert_eq!(g.systems.run_screen, Screen::Damage);
    assert!(g.car.damage.hp < g.car.damage.max_hp, "Cancel leaves the car damaged");
    g.run_key("damage:repair");
    assert!(g.run_page().unwrap().confirm.is_some(), "it asks again");
    g.run_key("damage:repair");
    assert_eq!(g.car.damage.hp, g.car.damage.max_hp, "confirming repairs the car");
    assert_eq!(g.systems.run().unwrap().k, k + 1, "and skips the upgrade");
    assert_ne!(g.systems.run_screen, Screen::Draft);
}

#[test]
fn repairing_at_or_below_half_health_does_not_ask() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.car.damage.hp = g.car.damage.max_hp * 0.5;
    let k = g.systems.run().unwrap().k;
    g.run_key("damage:repair");
    assert_eq!(g.car.damage.hp, g.car.damage.max_hp);
    assert_eq!(g.systems.run().unwrap().k, k + 1);
}

#[test]
fn the_damage_report_shows_the_stage_health_timeline_and_final_percentage() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.systems.run_mut().unwrap().hp_history = vec![1.0, 0.75, 0.5];
    g.car.damage.hp = g.car.damage.max_hp * 0.5;
    g.systems.run_screen = Screen::Damage;
    let report = g.run_page().unwrap().damage.expect("a damage report");
    assert_eq!(report.stage, 1);
    assert_eq!(report.timeline, vec![1.0, 0.75, 0.5]);
    assert_eq!(report.percent(), 50);
    assert_eq!(report.scanned(0.0), 1);
    assert_eq!(report.scanned(1e6), game::pages::damage::BLOCKS);
}

#[test]
fn the_damage_report_never_calls_a_scratched_car_perfect_or_a_running_one_dead() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.systems.run_screen = Screen::Damage;
    for (health, shown, next) in [(1.0, 100, 100), (0.998, 99, 99), (0.5, 50, 50), (0.001, 1, 1), (0.0, 0, 1)] {
        g.car.damage.hp = g.car.damage.max_hp * health;
        let page = g.run_page().unwrap();
        assert_eq!(page.damage.unwrap().percent(), shown);
        assert_eq!(page.entries[1].note, format!("Start stage 2 on {next}% health"), "a wreck that rolled over the line limps into the next stage");
    }
}

#[test]
fn the_damage_report_grades_the_corner_and_radiator_the_car_has_lost() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.car.damage.wheel_toe[3] = g.config.f64("damage_wheel_toe_max");
    g.car.damage.cooling_broken = true;
    g.systems.run_screen = Screen::Damage;
    let report = g.run_page().unwrap().damage.expect("a damage report");
    assert_eq!(report.engine_pos, config::engine_pos(&g.catalogue.cars[0]) as f32);
    assert_eq!(report.tyres[3], game::pages::damage::Grade::Severe);
    assert_eq!(report.radiator, game::pages::damage::Grade::Severe);
}

#[test]
fn moving_to_the_next_stage_after_a_repair_or_pick_without_a_repair_report_captures_the_tape() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let mut run = Run::new(&car, "o", 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(|i| i as f64 * 100.0).collect());
    run.phase = Phase::Driving;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Stage;
    g.tick(&TickInput::default());
    g.car.damage.hp = g.car.damage.max_hp * 0.5;
    for _ in 0..30 {
        g.tick(&TickInput::default());
    }
    g.dev_finish_stage();
    for _ in 0..3 {
        g.tick(&TickInput::default());
    }
    assert_eq!(g.systems.run_screen, Screen::Finish);
    let history = g.systems.run().unwrap().hp_history.clone();
    assert!(history.len() >= 2 && history[0] > 0.9, "the tape's keyframes drive the timeline: {history:?}");
    assert!((history.last().copied().unwrap_or(1.0) - 0.5).abs() < 0.01, "it ends at the stage's final HP: {history:?}");
    g.run_key("continue");
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Cleared);
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Damage);
    assert_eq!(g.run_page().unwrap().damage.unwrap().percent(), 50);
}

#[test]
fn a_pick_raises_exactly_that_item_one_level_without_mending() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.run_key("damage:upgrade");
    assert_eq!(g.systems.run_screen, Screen::Draft);
    g.systems.run_mut().unwrap().offer = vec!["engine".into()];
    let lost = g.car.damage.max_hp * 0.5;
    g.car.damage.hp = g.car.damage.max_hp - lost;
    g.run_key("engine");
    g.run_key("run:take");
    assert!((g.car.damage.max_hp - g.car.damage.hp - lost).abs() < 1e-6, "an upgrade doesn't mend the car");
    assert_eq!(g.profile.owned["parts"], json!([{"id": "engine", "level": 2}]));
}

#[test]
fn quitting_ends_the_run_and_the_result_leads_back_to_the_main_screen() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.systems.run_mut().unwrap().phase = Phase::Driving;
    let money = g.profile.money;
    g.run_quit();
    assert_eq!(g.systems.run_screen, Screen::Over);
    assert_eq!(g.profile.money, money, "money already earned stays");
    assert_eq!(keys(&g), vec!["menu".to_string()]);
    g.run_key("menu");
    assert_eq!(g.systems.run_screen, Screen::Main);
    assert!(g.systems.run().is_none());
}

#[test]
fn the_briefing_can_quit_the_run_and_names_the_stage_the_pause_menu_shows() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    let run = g.systems.run_mut().unwrap();
    run.phase = Phase::Driving;
    run.k = 2;
    let stages = run.params.stages;
    assert_eq!(g.pause_model().note, format!("Stage 3 of {stages}"));
    g.systems.run_screen = Screen::Roadmap;
    assert_eq!(keys(&g), ["go", "quit"]);
    g.run_key("quit");
    assert_eq!(g.systems.run_screen, Screen::Over);
    assert_eq!(g.run_stats().stages, 2, "the stages already cleared count");
}

#[test]
fn quitting_again_on_the_result_screen_does_not_count_the_run_twice() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    let run = g.systems.run_mut().unwrap();
    run.phase = Phase::Driving;
    run.k = 2;
    run.earned = 300;
    g.run_quit();
    let once = g.run_stats();
    assert_eq!(once.stages, 2);
    g.run_quit();
    assert_eq!(g.run_stats(), once);
}

fn wrecked_on_a_stage(g: &mut Game, car: &str, retries: i64) {
    let mut p = Params::from_config(&g.config);
    p.retries = retries;
    let mut run = Run::new(car, "o", 1.0, 3, p);
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.ghost_line = run.stage.as_ref().unwrap().line.clone();
    run.phase = Phase::Driving;
    run.progress = 5;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Stage;
    g.car.damage.hp = 0.0;
    g.car.damage.wheel_toe = [0.1; 4];
    g.car.damage.engine_temp = 100.0;
    g.systems.attempt.wreck_s = Some(g.config.f64("wreck_page_delay_s"));
    g.tick(&TickInput::default());
}

#[test]
fn a_wreck_is_watched_for_a_while_before_the_stage_is_lost_unless_it_rolls_over_the_line() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    game::fitting::switch_to(&mut g, &car);
    g.config.set_num("wreck_page_delay_s", 0.5).unwrap();
    wrecked_on_a_stage(&mut g, &car, 1);
    g.run_key("retry");
    g.systems.run_mut().unwrap().phase = Phase::Driving;
    g.systems.attempt.wreck_s = Some(0.0);
    for _ in 0..20 {
        g.tick(&TickInput::default());
    }
    let run = g.systems.run().unwrap();
    assert_eq!((run.phase, g.systems.run_screen), (Phase::Driving, Screen::Stage));
    assert!(run.elapsed_s > 0.0, "the clock and the ghost keep going");
    for _ in 0..20 {
        g.tick(&TickInput::default());
    }
    assert_eq!(g.systems.run().unwrap().phase, Phase::Over(game::world_systems::run::Reason::Wrecked));

    wrecked_on_a_stage(&mut g, &car, 1);
    g.run_key("retry");
    let run = g.systems.run_mut().unwrap();
    run.phase = Phase::Driving;
    run.progress = run.stage.as_ref().unwrap().line.len() - 2;
    let finish = *run.stage.as_ref().unwrap().line.last().unwrap();
    g.place_car_facing([finish[0] as f64, finish[1] as f64], [1.0, 0.0]);
    g.systems.attempt.wreck_s = Some(0.0);
    for _ in 0..40 {
        g.tick(&TickInput::default());
    }
    assert_eq!((g.systems.run().unwrap().phase, g.systems.run_screen), (Phase::Cleared, Screen::Finish));
    assert!(!g.systems.wrecked(), "no wreck screen over a cleared stage");
}

#[test]
fn a_run_with_no_stage_to_drive_is_not_counted_as_started() {
    let Some(mut g) = game() else { return };
    g.config.set_num("run_entry_below", 1e6).unwrap();
    let car = first_car(&g);
    g.profile.cars = vec![json!(car)];
    let opponent = g.opponents().into_iter().find(|id| g.opponent_open(id)).expect("someone to race");
    let runs = g.run_stats().runs;
    assert!(!g.run_start(&car, &opponent), "there is no level to build a stage on");
    assert_eq!(g.run_stats().runs, runs);
}

#[test]
fn a_wrecked_stage_with_a_retry_left_is_driven_again_from_the_start_fully_repaired() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let runs = g.run_stats().runs;
    wrecked_on_a_stage(&mut g, &car, 1);
    g.systems.attempt.off_road_s = 2.0;
    assert_eq!(g.systems.run_screen, Screen::Failed);
    assert_eq!(keys(&g), vec!["retry".to_string(), "give_up".to_string()]);
    g.run_key("retry");
    assert_eq!(g.systems.run_screen, Screen::Stage);
    let run = g.systems.run().unwrap();
    assert_eq!((run.phase, run.progress, run.retries_left), (Phase::Countdown, 0, 0));
    let d = &g.car.damage;
    assert_eq!((d.hp, d.wheel_toe, d.engine_temp), (d.max_hp, [0.0; 4], 0.0), "damage is all mended");
    assert!(!g.systems.wrecked());
    assert_eq!(g.systems.attempt.off_road_s, 0.0, "the failed try's off-road countdown is gone");
    let o = g.car.vehicle.transform.origin;
    let line = &g.systems.run().unwrap().stage.as_ref().unwrap().line;
    let (a, b) = (line[0], *line.last().unwrap());
    let along = (o.x - a[0]) * (b[0] - a[0]) + (o.z - a[1]) * (b[1] - a[1]);
    assert!(along < 0.0, "a retry waits behind the stage's start, car at {o:?}");
    assert_eq!(g.run_stats().runs, runs, "a retry is the same run");
}

#[test]
fn giving_up_or_running_out_of_retries_ends_the_run() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    wrecked_on_a_stage(&mut g, &car, 1);
    g.run_key("give_up");
    assert_eq!(g.systems.run_screen, Screen::Over);
    assert_eq!(keys(&g), vec!["menu".to_string()]);
    wrecked_on_a_stage(&mut g, &car, 0);
    assert_eq!(g.systems.run_screen, Screen::Over);
}

#[test]
fn a_reset_during_a_stage_goes_back_to_the_last_checkpoint() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let mut p = Params::from_config(&g.config);
    p.checkpoint_m = 30.0;
    let mut run = Run::new(&car, "o", 1.0, 3, p);
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.phase = Phase::Driving;
    run.progress = 8;
    g.systems.start_run(run);
    g.reset_to_road();
    let o = g.car.vehicle.transform.origin;
    assert!((o.x - 60.0).abs() < 0.5 && o.z.abs() < 0.5, "car at {o:?}");
    assert_eq!(g.systems.run().unwrap().progress, 6);
}

#[test]
fn a_manual_reset_costs_what_was_left_of_the_automatic_one() {
    let Some(mut g) = game() else { return };
    g.config.set_num("off_road_reset_timeout_s", 10.0).unwrap();
    g.config.set_num("recovery_timeout_s", 3.0).unwrap();
    let mut cost = |phase, off_road_s, stuck_s| {
        let mut run = Run::new("x", "o", 1.0, 3, Params::from_config(&g.config));
        run.begin_stage(straight(), (0..12).map(f64::from).collect());
        run.phase = phase;
        g.systems.start_run(run);
        g.systems.run_screen = Screen::Stage;
        (g.systems.attempt.off_road_s, g.systems.attempt.stuck_s) = (off_road_s, stuck_s);
        g.reset_to_road();
        g.systems.run().unwrap().penalty_s
    };
    assert_eq!(cost(Phase::Driving, 8.0, 0.0), 2.0, "off the road");
    assert_eq!(cost(Phase::Driving, 0.0, 1.0), 2.0, "stuck");
    assert_eq!(cost(Phase::Driving, 4.0, 2.5), 0.5, "both: the one that would come first");
    assert_eq!(cost(Phase::Driving, 0.0, 0.0), 10.0, "on the road");
    assert_eq!(cost(Phase::Countdown, 0.0, 0.0), 0.0, "before the start");
    let run = g.systems.run_mut().unwrap();
    run.phase = Phase::Driving;
    g.systems.attempt.off_road_s = 8.0;
    g.reset_to_road();
    assert_eq!(g.systems.stunts.message(), Some("+2.0 s reset"));
}

#[test]
fn an_automatic_reset_is_free() {
    let Some(mut g) = game() else { return };
    let mut run = Run::new("x", "o", 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.phase = Phase::Driving;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Stage;
    let ground = g.ground_height(0.0, 0.0);
    g.car.vehicle.transform.origin.y = (ground - 2.0 * g.config.f64("recovery_void_depth_m")) as f32;
    let fallen = g.car.vehicle.transform.origin.y;
    g.tick_road_recovery(false);
    assert!(g.car.vehicle.transform.origin.y > fallen, "it was put back");
    assert_eq!(g.systems.run().unwrap().penalty_s, 0.0);
}

#[test]
fn durability_rises_with_health_and_stays_between_one_and_ten() {
    use game::world_systems::run::compare::durability;
    assert_eq!([0.0, 100.0, 500.0, 1000.0, 9000.0].map(|hp| durability(hp, 100.0)), [1, 1, 5, 10, 10]);
}

#[test]
fn the_damage_and_draft_pages_name_the_next_stages_weather_and_every_run_page_has_the_settings_gear() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let mut run = Run::new(&car, &car, 1.0, 3, Params::from_config(&g.config));
    run.params.weather = ["dry", "fog", "snow"].map(String::from).to_vec();
    run.k = 1;
    g.systems.start_run(run);
    let mut page = |screen| {
        g.systems.run_screen = screen;
        g.run_page().unwrap()
    };
    for screen in [Screen::Damage, Screen::Draft] {
        assert_eq!(page(screen).next_weather, "snow", "{screen:?}");
    }
    assert_eq!(page(Screen::Ready).next_weather, "");
    for screen in [Screen::Roadmap, Screen::Ready, Screen::Finish, Screen::Replay, Screen::Cleared, Screen::Damage, Screen::Draft, Screen::Failed, Screen::Over, Screen::Victory] {
        assert!(page(screen).gear, "{screen:?}");
    }
    for screen in [Screen::Main, Screen::Garage, Screen::Cars, Screen::Opponents] {
        assert!(!page(screen).gear, "{screen:?}");
    }
}

#[test]
fn a_reset_before_the_first_checkpoint_goes_back_behind_the_ghosts_start_not_ahead_to_the_line() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    for phase in [Phase::Countdown, Phase::Driving] {
        let mut p = Params::from_config(&g.config);
        p.checkpoint_m = 30.0;
        let mut run = Run::new(&car, "o", 1.0, 3, p);
        run.begin_stage(straight(), (0..12).map(f64::from).collect());
        run.ghost_line = vec![[-5.0, 0.0], [0.0, 0.0]];
        run.phase = phase;
        g.systems.start_run(run);
        g.reset_to_road();
        let o = g.car.vehicle.transform.origin;
        assert!((-50.0..=-5.0).contains(&o.x) && o.z.abs() < 0.5, "{phase:?}: car at {o:?}");
    }
}

#[test]
fn the_main_screen_offers_quit_game_only_where_the_host_can_close() {
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    assert!(!keys(&g).contains(&"quit_game".to_string()));
    g.run_key("quit_game");
    assert!(!g.systems.quit);
    g.systems.can_quit = true;
    g.run_key("back");
    assert!(keys(&g).contains(&"quit_game".to_string()));
    g.run_key("quit_game");
    assert!(g.systems.quit);
}

#[test]
fn free_roam_offers_any_car_and_its_own_pause_rows_and_leaving_gives_the_car_back() {
    use game::world_systems::run::game::roam::{CHANGE_CAR, LEAVE, UPGRADES};
    let Some(mut g) = game() else { return };
    let all: Vec<String> = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    g.profile.cars = vec![json!(all[0])];
    game::fitting::switch_to(&mut g, &all[0]);
    g.run_menu_boot();
    assert!(keys(&g).contains(&"roam".to_string()));
    assert!(g.pause_model().extras.is_empty() || !g.pause_model().extras.iter().any(|e| e == LEAVE), "the menus' pause has no free-roam rows");
    g.run_key("roam");
    assert!(g.roaming());
    assert_eq!(g.systems.run_screen, Screen::Roam);
    assert!(g.run_page().is_none(), "free roam is driven with no screen up");
    assert_eq!(g.pause_model().extras, [CHANGE_CAR, UPGRADES, LEAVE].map(String::from).to_vec());
    g.run_key(CHANGE_CAR);
    let offered = keys(&g);
    assert!(all.iter().all(|id| offered.contains(&format!("car:{id}"))), "every catalogue car, owned or not");
    let other = all.iter().find(|id| **id != all[0]).unwrap().clone();
    g.run_key(&format!("car:{other}"));
    assert_eq!(game::fitting::car_id(&g), other);
    assert_eq!(g.systems.run_screen, Screen::Roam);
    g.run_key(LEAVE);
    assert!(!g.roaming());
    assert_eq!(g.systems.run_screen, Screen::Main);
    assert_eq!(game::fitting::car_id(&g), all[0], "the car free roam began with");
}

#[test]
fn free_roam_change_car_page_has_a_back_row() {
    use game::world_systems::run::game::roam::CHANGE_CAR;
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    game::fitting::switch_to(&mut g, &car);
    g.run_menu_boot();
    g.run_key("roam");
    g.run_key(CHANGE_CAR);
    assert!(keys(&g).contains(&"back".to_string()), "touch and pad users need a visible way back");
    g.run_key("back");
    assert_eq!(g.systems.run_screen, Screen::Roam);
}

#[test]
fn free_roam_picking_the_car_already_driven_keeps_its_upgrades_and_spot() {
    use game::world_systems::run::game::roam::{CHANGE_CAR, UPGRADES};
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    game::fitting::switch_to(&mut g, &car);
    g.run_menu_boot();
    g.run_key("roam");
    g.run_key(UPGRADES);
    g.run_key("part:turbo:+");
    g.run_key("part:engine:-");
    g.run_key("back");
    let (fitted, at) = (g.profile.owned.clone(), g.car.vehicle.transform.origin);
    g.run_key(CHANGE_CAR);
    let page = g.run_page().unwrap();
    let under_cursor = page.entries[page.selected].key.clone();
    assert_eq!(under_cursor, format!("car:{car}"), "the page opens on the car being driven");
    g.run_key(&under_cursor);
    assert_eq!(g.systems.run_screen, Screen::Roam);
    assert_eq!(g.profile.owned, fitted);
    assert_eq!(g.car.vehicle.transform.origin, at);
}

#[test]
fn the_screen_flashes_red_for_a_crash_but_not_for_a_change_to_a_weaker_car() {
    use game::hud::hud::Hud;
    use game::world_systems::run::game::roam::CHANGE_CAR;
    let Some(mut g) = game() else { return };
    g.config.set("hud_hp_enabled", config::Value::Bool(true)).unwrap();
    g.run_menu_boot();
    g.run_key("roam");
    g.car.damage.field(1e6, 1e6, &[]);
    let mut hud = Hud::default();
    hud.update_health(&g, 0.0);
    let other = g.catalogue_ids().into_iter().find(|c| *c != game::fitting::car_id(&g)).unwrap();
    g.run_key(CHANGE_CAR);
    g.run_key(&format!("car:{other}"));
    assert!(g.car.damage.hp < 1e6);
    hud.update_health(&g, 0.0);
    assert_eq!(hud.impact_flash, 0.0, "the new car is undamaged");
    let dcfg = g.car.dcfg.clone();
    assert!(g.car.damage.register_deceleration(20.0, 1.0 / 60.0, None, &dcfg) > 0.0);
    hud.update_health(&g, 0.0);
    assert!(hud.impact_flash > 0.0);
}

#[test]
fn free_roam_upgrades_step_systems_through_levels_and_parts_on_and_off() {
    use game::world_systems::run::game::roam::UPGRADES;
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    game::fitting::switch_to(&mut g, &car);
    g.run_menu_boot();
    g.run_key("roam");
    g.run_key(UPGRADES);
    let top = g.config.f64("run_level_max") as i64;
    let level = |g: &Game, id: &str| game::fitting::level_on(&g.profile.owned, id);
    g.run_key("part:turbo:+");
    assert_eq!(level(&g, "turbo"), Some(1));
    g.run_key("part:turbo:+");
    assert_eq!(level(&g, "turbo"), None, "a part is off or on");
    g.run_key("part:engine:-");
    assert_eq!(level(&g, "engine"), Some(top), "a system starts at 1 and wraps");
    let groups = g.run_page().unwrap().entries;
    let shown = |g: &mut Game| {
        groups.iter().find_map(|group| {
            g.run_key(&group.key);
            let row = g.run_page().unwrap().entries.into_iter().find(|e| e.key == "part:engine");
            g.run_key("back");
            row.map(|e| e.extra)
        })
    };
    assert_eq!(shown(&mut g).as_deref(), Some("Max"));
    g.run_key("part:engine:-");
    assert_eq!(shown(&mut g), Some(format!("Level {}", top - 2)), "stock is shown as level 0");
    for _ in 2..top {
        g.run_key("part:engine:-");
    }
    assert_eq!((level(&g, "engine"), shown(&mut g).as_deref()), (Some(1), Some("Level 0")));
    g.run_key("clear");
    assert_eq!(g.profile.owned["parts"], json!([]));
    assert_eq!(g.systems.run_screen, Screen::RoamParts, "the page stays up while fitting");
}

#[test]
fn free_roam_upgrades_show_the_points_the_next_level_adds_then_what_the_fitted_ones_add() {
    use game::world_systems::run::game::roam::UPGRADES;
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    game::fitting::switch_to(&mut g, &car);
    g.run_menu_boot();
    g.run_key("roam");
    g.run_key(UPGRADES);
    g.run_key("group:Engine");
    let score = |g: &Game, parts: &[(&str, i64)]| g.perf_of(&game::fitting::record(&car, &parts.iter().map(|(p, l)| (p.to_string(), *l)).collect::<Vec<_>>())).unwrap();
    let shown = |g: &Game, id: &str| g.run_page().unwrap().entries.into_iter().find(|e| e.key == format!("part:{id}")).unwrap().perf;
    let stock = score(&g, &[]);
    for (id, first) in [("turbo", 1), ("engine", 2)] {
        assert_eq!(shown(&g, id), format!("{:+} PI", score(&g, &[(id, first)]) - stock), "{id} not fitted");
    }
    g.run_key("part:engine:+");
    g.run_key("part:engine:+");
    assert_eq!(shown(&g, "engine"), format!("{:+} PI", score(&g, &[("engine", 3)]) - stock), "both levels count");
    assert!(g.run_page().unwrap().entries.iter().all(|e| e.desc.is_empty()));
}

#[test]
fn free_roam_upgrades_swap_in_another_cars_engine_and_take_it_back_out() {
    use game::world_systems::run::game::roam::{CHANGE_CAR, UPGRADES};
    let Some(mut g) = game() else { return };
    let cars: Vec<String> = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    game::fitting::switch_to(&mut g, &cars[0]);
    g.run_menu_boot();
    g.run_key("roam");
    g.run_key(UPGRADES);
    g.run_key("group:Engine swaps");
    let Some(swap) = keys(&g).into_iter().find(|k| k.starts_with("engine:")) else { return };
    assert_ne!(swap, format!("engine:{}", cars[0]), "no row for the engine already in");
    let stock = g.fitted.to_json();
    g.run_key(&swap);
    let donor = |g: &Game| game::fitting::swap_donor(&g.profile.owned).map(String::from);
    assert_eq!(donor(&g).as_deref(), swap.strip_prefix("engine:"));
    assert_ne!(g.fitted.to_json(), stock, "the swapped engine is on the driven car");
    g.run_key(&swap);
    assert!(donor(&g).is_none(), "a second press takes it out");
    g.run_key(&swap);
    g.run_key("clear");
    assert!(donor(&g).is_none(), "Take all off takes the engine out too");
    g.run_key(&swap);
    g.run_key("back");
    assert_eq!(g.systems.run_screen, Screen::RoamParts, "back shows the groups first");
    g.run_key("back");
    assert_eq!(g.systems.run_screen, Screen::Roam);
    g.run_key(CHANGE_CAR);
    g.run_key(&format!("car:{}", cars[1]));
    assert!(donor(&g).is_none(), "a new car comes with its own engine");
}

#[test]
fn free_roam_teleports_the_car_to_the_picked_spot() {
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    g.run_key("roam");
    g.car.damage.hp = 0.0;
    g.car.damage.cooling_broken = true;
    g.teleport_to([30.0, -40.0]);
    let p = g.car.vehicle.transform.origin;
    assert!((p.x - 30.0).abs() < 0.5 && (p.z + 40.0).abs() < 0.5, "the car is there: {p:?}");
    assert!(g.car.damage.hp > 0.0 && !g.car.damage.cooling_broken, "free roam teleport mends the car");
    assert_eq!(g.systems.run_screen, Screen::Roam);
}

#[test]
fn free_roam_mends_the_car_steadily() {
    let Some(mut g) = game() else { return };
    g.run_menu_boot();
    g.run_key("roam");
    assert!(!g.car.drivetrain.engine.config.has_nitrous(), "free roam starts bare: nitrous only when the player fits it");
    g.run_key(game::world_systems::run::game::roam::UPGRADES);
    g.run_key("part:nitrous:+");
    g.run_key("back");
    assert!(g.car.drivetrain.engine.config.has_nitrous());
    g.car.damage.hp = 1.0;
    g.car.damage.damper_wear = [0.5; 4];
    g.car.damage.cooling_broken = true;
    g.tick(&TickInput::default());
    let (hp, max) = (g.car.damage.hp, g.car.damage.max_hp);
    assert!(hp > 1.0 && hp < max, "mending takes time: {hp}");
    assert!(g.car.damage.damper_wear[0] < 0.5);
    g.car.damage.apply_loss(max * 2.0);
    assert_eq!(g.car.damage.hp, 1.0);
    g.car.damage.hp = max * 0.9;
    g.tick(&TickInput::default());
    assert!(g.car.damage.cooling_broken, "part-healed, the radiator is still broken");
    (g.car.damage.hp, g.car.damage.engine_temp) = (max - 0.01, g.car.dcfg.engine_temp_max_c);
    g.tick(&TickInput::default());
    assert!(!g.car.damage.cooling_broken, "healed to full, the radiator works again");
    assert!(!g.systems.wrecked());
    g.run_key(game::world_systems::run::game::roam::LEAVE);
    g.car.damage.hp = 1.0;
    g.tick(&TickInput::default());
    assert!(g.car.damage.hp < g.car.damage.max_hp, "outside free roam damage stays");
}

#[test]
fn every_card_on_offer_says_what_it_changes_on_the_car() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    let pool = game::fitting::systems(&g.catalogue);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.run_key("damage:upgrade");
    g.systems.run_mut().unwrap().offer = pool.clone();
    for e in g.run_page().unwrap().entries {
        assert!(!e.desc.is_empty(), "{} has no line", e.key);
    }
}

#[test]
fn a_car_over_a_tonne_has_its_weight_written_with_a_comma() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    for spec in &mut g.catalogue.cars {
        let config::Value::Map(fields) = spec else { continue };
        for (_, mass) in fields.iter_mut().filter(|(key, _)| key == "mass") {
            *mass = config::Value::Float(1234.0);
        }
    }
    g.systems.run_screen = Screen::Cars;
    let desc = g.run_page().unwrap().entries[0].desc.clone();
    assert!(desc.contains(" 1,234 kg"), "{desc}");
    let owned = game::fitting::record(&car, &[]);
    let sheet = game::world_systems::run::compare::sheet(&g, &owned, &owned);
    assert_eq!(sheet.iter().find(|s| s.name == "Weight").unwrap().before, "1,234 kg");
}

#[test]
fn the_comparison_shows_nitrous_when_either_side_has_it_and_only_then() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    g.catalogue.parts = config::Value::from_json(&json!({"boosts": [{"id": "nitrous", "label": "Nitrous", "blurb": "B", "system": "nitrous", "max": 4}]}));
    g.config.set_num("run_nitrous_gain", 0.5).unwrap();
    g.config.set("run_nitrous_heat_c_per_s", config::Value::List([12.0, 8.0, 5.0].map(config::Value::Float).to_vec())).unwrap();
    let at = |level: i64| game::fitting::record(&car, &[("nitrous".into(), level)]);
    let row = |before: i64, after: i64| game::world_systems::run::compare::sheet(&g, &at(before), &at(after)).into_iter().find(|s| s.name == "Nitrous");
    let first = row(1, 2).expect("the first pick shows the power it adds");
    assert_eq!((first.before.as_str(), first.better), ("-", Some(true)));
    assert!(first.after.starts_with('+') && first.after.contains(" hp for "), "{}", first.after);
    let removed = row(2, 1).expect("losing it shows too");
    assert_eq!((removed.after.as_str(), removed.better), ("-", Some(false)));
    assert!(row(1, 1).is_none(), "a car with no nitrous before or after has no row for it");
    for (before, after) in [(2, 3), (3, 4)] {
        let (up, down) = (row(before, after).unwrap(), row(after, before).unwrap());
        assert_eq!((up.better, down.better), (Some(true), Some(false)), "{} -> {}", up.before, up.after);
    }
}

#[test]
fn the_car_pick_shows_each_cars_figures_with_its_fitted_parts_on() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    for spec in &mut g.catalogue.cars {
        let config::Value::Map(fields) = spec else { continue };
        for (_, mode) in fields.iter_mut().filter(|(key, _)| key == "drive_mode") {
            *mode = config::Value::Int(0);
        }
    }
    g.systems.run_screen = Screen::Cars;
    let desc = |g: &Game| g.run_page().unwrap().entries[0].desc.clone();
    let stock = desc(&g);
    assert!(stock.ends_with("RWD"), "{stock}");
    g.profile.money = i64::MAX / 2;
    assert!(g.buy_part(&car, game::fitting::AWD_KIT));
    let fitted = desc(&g);
    assert!(fitted.ends_with("AWD"), "{fitted}");
    assert!(g.toggle_part(&car, game::fitting::AWD_KIT));
    assert_eq!(desc(&g), stock, "a part taken off no longer counts");
}

#[test]
fn a_change_line_reads_the_difference_between_two_fieldings() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    game::fitting::switch_to(&mut g, &car);
    let owned = g.profile.owned.clone();
    let line = |a: &Value, b: &Value| game::fitting::change_line(&g.catalogue, &g.authored, &g.config, a, b);
    assert_eq!(line(&owned, &owned), "", "the same car changes nothing");
    let tuned = game::fitting::with_part(&owned, "engine", 2);
    let up = line(&owned, &tuned);
    assert!(up.starts_with('+') && up.contains(" hp"), "{up}");
    let down = line(&tuned, &owned);
    assert!(down.starts_with('-') && down.contains(" hp"), "{down}");
}

#[test]
fn the_roadmap_holds_the_countdown_until_the_stage_is_started() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let mut run = Run::new(&car, "o", 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.k = 2;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Roadmap;
    let m = g.run_page().unwrap().roadmap.expect("the roadmap is painted");
    let run = g.systems.run().unwrap();
    assert_eq!((m.done, m.stages), (2, run.params.stages));
    assert_eq!((m.target.as_str(), m.length_m), ("0:11.0", run.stage.as_ref().unwrap().length_m));
    assert_eq!(m.you.car, game::fitting::drawn_car(&g), "your car as it looks in the world");
    assert_eq!((m.opponent.car.as_str(), m.weather.as_str(), m.pay), ("o", run.params.weather_for(2), run.params.stage_pay(1.0, 2)));
    assert_eq!(keys(&g), ["go", "quit"]);
    let left = g.systems.run().unwrap().countdown_s;
    for _ in 0..5 {
        g.tick(&TickInput::default());
    }
    assert_eq!(g.systems.run().unwrap().countdown_s, left, "no countdown behind the roadmap");
    g.run_key("go");
    assert_eq!(g.systems.run_screen, Screen::Ready);
    assert_eq!(keys(&g), ["go", "tune"]);
    g.tick(&TickInput::default());
    assert_eq!(g.systems.run().unwrap().countdown_s, left, "no countdown behind the last screen either");
    g.run_key("go");
    assert_eq!(g.systems.run_screen, Screen::Stage);
    g.tick(&TickInput::default());
    assert!(g.systems.run().unwrap().countdown_s < left);
}

#[test]
fn a_stage_start_sounds_the_countdown_then_go_and_a_split_screen_seat_adds_nothing() {
    for seat in [false, true] {
        let Some(mut g) = game() else { return };
        g.audio = game::audio::Audio::new(&g.config, 0, false, false);
        g.audio.seat = seat;
        let car = first_car(&g);
        let mut run = Run::new(&car, "o", 1.0, 3, Params::from_config(&g.config));
        run.begin_stage(straight(), (0..12).map(f64::from).collect());
        let beeps = run.countdown_s.ceil() as usize;
        g.systems.start_run(run);
        g.systems.run_screen = Screen::Stage;
        g.audio.take_commands();
        let mut heard = Vec::new();
        for _ in 0..(beeps + 1) * 60 {
            g.tick(&TickInput::default());
            heard.extend(g.audio.take_commands().into_iter().filter(|c| matches!(c, synth::mix::Command::Shot(_))));
        }
        assert_eq!(heard.len(), if seat { 0 } else { beeps + 1 });
    }
}

#[test]
fn the_ready_screen_lists_the_garage_slots_and_only_what_this_run_added() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    let systems = game::fitting::systems(&g.catalogue);
    let (bought, drafted) = (systems[0].clone(), systems[1].clone());
    g.profile.set_setting("garage", json!({ car.as_str(): { "bought": [bought], "fitted": [bought] } }), 0.0);
    g.profile.owned = g.run_record(&car);
    let mut run = Run::new(&car, "o", 1.0, 3, Params::from_config(&g.config));
    run.taken = game::fitting::starting_taken(&g.catalogue, &g.profile.owned);
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Ready;
    let sheet = |g: &Game| g.run_page().unwrap().ready.expect("the ready screen is painted");
    let m = sheet(&g);
    assert_eq!(m.slots.len(), g.part_slots());
    assert_eq!(m.slots.iter().flatten().count(), 1, "one part fitted, the rest empty");
    assert!(m.upgrades.is_empty(), "a garage part is not an upgrade of this run");
    let gain = format!("{:+} PI", g.fitted_gain(&car).unwrap());
    assert_eq!((&m.slots[0].as_ref().unwrap().gain, &m.total), (&gain, &gain), "the only part fitted is the whole gain");
    g.systems.run_mut().unwrap().taken.push((drafted.clone(), 1));
    g.profile.owned = game::fitting::with_part(&g.profile.owned, &drafted, 2);
    let m = sheet(&g);
    assert_eq!(m.upgrades.len(), 1);
    assert_eq!((m.upgrades[0].name.clone(), m.upgrades[0].level), (game::fitting::part_label(&g.catalogue, &drafted).0, 2));
    assert!(!m.upgrades[0].change.is_empty());
}

#[test]
fn revving_through_the_countdown_does_not_reset_the_car_at_the_green_light() {
    let throttle = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    for pressed_after in 0..6 {
        let Some(mut g) = game() else { return };
        g.place_car_at(0.0, 20.0, 0.0);
        for _ in 0..120 {
            g.tick(&TickInput::default());
        }
        let mut run = Run::new("car", "o", 1.0, 3, Params::from_config(&g.config));
        run.begin_stage(straight(), (0..12).map(f64::from).collect());
        run.countdown_s = g.config.f64("recovery_timeout_s");
        g.systems.start_run(run);
        g.systems.run_screen = Screen::Stage;
        for _ in 0..pressed_after {
            g.tick(&TickInput::default());
        }
        let mut driving = 0;
        while driving < 30 {
            g.tick(&throttle);
            driving += (g.systems.run().unwrap().phase == Phase::Driving) as i32;
            let z = g.car.vehicle.transform.origin.z;
            assert!((z - 20.0).abs() < 5.0, "throttle from tick {pressed_after}: the car jumped to z {z}, {driving} ticks after the green light");
        }
    }
}

#[test]
fn the_start_clock_counts_down_and_says_go_at_zero() {
    let Some(mut g) = game() else { return };
    assert_eq!(g.start_clock_text(), None, "the baked face stays with no run on");
    let mut run = Run::new("car", "o", 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.countdown_s = 2.5;
    g.systems.start_run(run);
    assert_eq!(g.start_clock_text().as_deref(), Some("00:03"));
    let run = g.systems.run_mut().unwrap();
    let left = run.countdown_s;
    run.tick(left, [0.0; 2], false, || 0);
    assert_eq!(g.start_clock_text().as_deref(), Some("GO"));
}

#[test]
fn a_card_over_repair_with_the_radiator_broken_asks_first() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    game::fitting::switch_to(&mut g, &car);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    g.run_key("damage:upgrade");
    let card = keys(&g).into_iter().find(|k| k != REPAIR).expect("a card on offer");
    g.run_key(&card);
    assert_eq!(g.systems.run_screen, Screen::Draft, "nothing is taken yet");
    let spec = g.run_page().unwrap().confirm.expect("the figures are up");
    assert!(spec.stats.iter().any(|s| s.better.is_some()), "the card changes something");
    assert!(spec.actions.iter().all(|a| a.key != "run:repair"));
    g.run_key("run:cancel");
    g.car.damage.cooling_broken = true;
    g.run_key(&card);
    assert_eq!(g.systems.run_screen, Screen::Draft, "nothing is taken yet");
    let spec = g.run_page().unwrap().confirm.expect("the warning is up");
    assert!(spec.actions.iter().any(|a| a.key == "run:repair"));
    g.run_key("run:cancel");
    assert!(g.run_page().unwrap().confirm.is_none(), "back to the draft");
    g.run_key(&card);
    g.run_key("run:take");
    assert_ne!(g.systems.run_screen, Screen::Draft, "the card was taken");
    assert!(g.run_page().map_or(true, |p| p.confirm.is_none()));
}

#[test]
fn a_coin_picked_up_shows_what_it_pays() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let mut run = Run::new(&car, "o", 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    let at = g.car.vehicle.transform.origin;
    run.set_coins(vec![[at.x as f32, at.z as f32]]);
    run.phase = Phase::Driving;
    let pays = run.coin_value();
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Stage;
    g.tick(&TickInput::default());
    assert_eq!(g.systems.run().unwrap().coins_got, 1);
    assert_eq!(g.systems.stunts.message(), Some(format!("Coin +\u{a3}{pays}").as_str()));
}

#[test]
fn the_dev_weather_menu_offers_every_weather_including_snow() {
    let Some(mut g) = game() else { return };
    assert!(g.dev_weather_ids().iter().any(|id| id == game::world_systems::weather::SNOW));
    g.dev_force_weather(game::world_systems::weather::SNOW);
    g.systems.end_roam();
    g.tick_weather();
    assert_eq!(g.systems.shown, game::world_systems::weather::SNOW);
}

#[test]
fn a_dev_weather_id_the_catalogue_does_not_know_is_ignored() {
    let Some(mut g) = game() else { return };
    g.dev_force_weather("no-such-weather");
    assert_eq!(g.systems.forced_weather, "");
}

#[test]
fn weather_fades_in_slowly_in_free_roam_and_at_once_on_a_stage() {
    let Some(mut g) = game() else { return };
    let ticks = (g.config.f64("level_weather_fade_s") * 60.0).ceil() as usize;
    g.systems.start_roam(String::new());
    g.dev_force_weather("storm");
    g.tick_weather();
    assert!(g.weather_fade() < 0.5, "free roam starts the fade");
    for _ in 0..ticks {
        g.tick_weather();
    }
    assert_eq!(g.weather_fade(), 1.0, "and finishes it");
    g.systems.end_roam();
    g.dev_force_weather("fog");
    g.tick_weather();
    assert_eq!(g.weather_fade(), 1.0, "a stage's weather is there at once");
}

#[test]
fn changing_car_while_the_weather_fades_in_does_not_finish_the_fade() {
    let Some(mut g) = game() else { return };
    g.systems.start_roam(String::new());
    g.dev_force_weather("night");
    g.tick_weather();
    let fade = g.weather_fade();
    assert!(fade < 0.5);
    let setup = g.catalogue.apply_car(&mut g.authored.clone(), &g.authored, 0);
    g.swap_car(&setup);
    assert_eq!(g.weather_fade(), fade);
    assert_eq!((g.car.weather.as_str(), g.car.drivetrain.cfg.weather.as_str()), ("night", "night"), "the new car drives in the new weather");
}

#[test]
fn a_drivetrain_conversion_costs_weight_and_leaves_power_and_brakes() {
    let Some(g) = game() else { return };
    let car = first_car(&g);
    let field = |o: &Value| game::fitting::field(&g.catalogue, &g.authored, &g.config, o).unwrap().cfg;
    let bare = game::fitting::record(&car, &[]);
    let before = field(&bare);
    for kit in game::fitting::shop_parts(&g.catalogue, &car).iter().filter(|p| game::fitting::kit_mode(p).is_some()) {
        let after = field(&game::fitting::with_part(&bare, kit, 1));
        assert_eq!(game::fitting::power_w(&after), game::fitting::power_w(&before), "{kit}");
        assert_eq!(after.f64("brake_torque"), before.f64("brake_torque"), "{kit}");
        assert_ne!(after.f64("mass"), before.f64("mass"), "{kit}");
    }
}

fn drive_stage(g: &mut Game, ticks: usize) -> Vec<(gdcompat::Vec3, f64)> {
    let throttle = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    drive_stage_with(g, ticks, &throttle, false)
}

fn drive_stage_with(g: &mut Game, ticks: usize, input: &TickInput, wheel: bool) -> Vec<(gdcompat::Vec3, f64)> {
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    for _ in 0..120 {
        g.tick(&TickInput::default());
    }
    let mut run = Run::new(&car, "o", 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.phase = Phase::Driving;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Stage;
    g.wheel_driving = wheel;
    (0..ticks)
        .map(|_| {
            g.tick(input);
            (g.car.vehicle.transform.origin, g.car.drivetrain.engine.rpm())
        })
        .collect()
}

#[test]
fn the_replay_drives_the_stage_again_on_a_loop_and_puts_the_car_back_after() {
    let Some(mut g) = game() else { return };
    let driven = drive_stage(&mut g, 120);
    let end = g.car.vehicle.transform.origin;
    assert!((driven[119].0 - driven[0].0).length() > 5.0, "the car went somewhere");
    assert!(g.start_stage_replay());
    assert!(g.view().is_some(), "the director camera is the view");
    for lap in 0..2 {
        for (i, (at, rpm)) in driven.iter().enumerate() {
            g.tick(&TickInput::default());
            let here = g.car.vehicle.transform.origin;
            assert!((here - *at).length() < 0.5, "lap {lap} tick {i}: {here:?} vs {at:?}");
            assert!((g.car.drivetrain.engine.rpm() - rpm).abs() < 0.01 * rpm.max(1000.0), "lap {lap} tick {i}: rpm {} vs {rpm}", g.car.drivetrain.engine.rpm());
        }
    }
    g.stop_stage_replay();
    assert!(!g.replaying());
    assert!((g.car.vehicle.transform.origin - end).length() < 0.01, "the car is back where it finished");
}

#[test]
fn a_nitrous_cue_unread_when_a_keyframe_was_recorded_plays_once_a_lap_in_the_replay() {
    use engine_sim::{config::EngineConfig, engine::Engine};
    use synth::mix::Cue;
    let Some(mut g) = game() else { return };
    let config = EngineConfig { nitrous_boost_gain: 0.3, ..g.car.drivetrain.engine.config.clone() };
    g.car.drivetrain.engine = Engine::new(config);
    let pressed_at = game::stage_replay::KEY_EVERY - 1;
    let ticks = 2 * game::stage_replay::KEY_EVERY;
    drive_stage(&mut g, pressed_at);
    g.update_engine_audio(None);
    let nitrous = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0], &[]);
    g.tick(&nitrous);
    assert!(g.car.drivetrain.engine.nitrous_event, "no frame is drawn before the keyframe tick");
    for _ in pressed_at + 1..ticks {
        g.tick(&nitrous);
    }
    g.update_engine_audio(None);
    g.audio.take_engine_cues();
    assert!(g.start_stage_replay());
    for lap in 0..2 {
        let heard: Vec<usize> = (0..ticks)
            .filter(|_| {
                g.tick(&TickInput::default());
                g.update_engine_audio(None);
                g.audio.take_engine_cues().contains(&Cue::NitrousTrigger)
            })
            .collect();
        assert_eq!(heard, [pressed_at], "lap {lap}");
    }
}

#[test]
fn a_car_damaged_on_the_stage_replays_with_the_same_damage() {
    let Some(mut g) = game() else { return };
    drive_stage(&mut g, 0);
    let throttle = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    let hurt_at = game::stage_replay::KEY_EVERY;
    let driven: Vec<Vec<f32>> = (0..4 * hurt_at)
        .map(|i| {
            if i == hurt_at {
                g.car.damage.hp *= 0.5;
                let struck = physics::dents::Hit { at: gdcompat::Vec3::new(-0.9, 0.0, -1.6), push: gdcompat::Vec3::new(1.0, 0.0, 0.0) };
                let dcfg = g.car.dcfg.clone();
                g.car.damage.dent(struck, dcfg.impact_max_loss, &dcfg);
                assert!(g.car.damage.wheel_toe[0].abs() > 0.02);
            }
            g.tick(&throttle);
            g.car.vehicle.wheels.iter().map(|w| w.steering).collect()
        })
        .collect();
    let hp = g.car.damage.hp;
    assert!(g.start_stage_replay());
    for lap in 0..2 {
        for (i, wheels) in driven.iter().enumerate() {
            g.tick(&TickInput::default());
            for (w, drove) in g.car.vehicle.wheels.iter().zip(wheels) {
                assert!((w.steering - drove).abs() < 0.01, "lap {lap} tick {i}: a wheel at {} vs the {drove} of the drive", w.steering);
            }
            assert_eq!(g.car.damage.hp, if i < hurt_at { hp * 2.0 } else { hp }, "lap {lap} tick {i}");
            assert_eq!(g.car.damage.dents.any(), i >= hurt_at, "lap {lap} tick {i}");
        }
    }
}

#[test]
fn a_tree_the_replayed_car_runs_into_keeps_its_hitbox() {
    use physics::static_world::{TreeParams, Trees};
    let Some(mut g) = game() else { return };
    let driven = drive_stage(&mut g, 120);
    let at = driven[100].0;
    let xf = vec![1.0, 0.0, 0.0, at.x, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, at.z];
    let params = TreeParams { radius: 0.5, height: 6.0, min_hitbox_height: 0.5, full_height: 100.0, collision_m: 50.0 };
    let mut trees = Trees::new(xf, vec![0, 1], 1, 100.0, params);
    trees.update(&mut g.world, &[[at.x, at.z]]);
    g.trees = Some(trees);
    assert!(g.start_stage_replay());
    for _ in 0..driven.len() {
        g.tick(&TickInput::default());
    }
    assert_eq!(g.trees.as_ref().unwrap().standing_near(at.x, at.z, 1.0).len(), 1);
}

#[test]
fn a_replay_of_a_wheel_drive_steers_directly_like_the_drive_did() {
    let Some(mut g) = game() else { return };
    let input = TickInput::pack(&[1.0, 0.0, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    let driven = drive_stage_with(&mut g, 150, &input, true);
    assert!(g.start_stage_replay());
    g.wheel_driving = false;
    let held = 0.25 * g.car.tuning.steer_limit;
    for i in 0..driven.len() {
        g.tick(&TickInput::default());
        assert!((g.car.steering.abs() - held).abs() < 1e-6, "tick {i}: steering {} vs the {held} the wheel held", g.car.steering);
    }
}

#[test]
fn a_replay_steers_like_the_drive_even_after_the_steering_assist_is_switched() {
    let Some(mut g) = game() else { return };
    drive_stage(&mut g, 0);
    let driven: Vec<f64> = (0..120)
        .map(|i| {
            let (left, right) = if i / 30 % 2 == 0 { (0.5, 0.0) } else { (0.0, 0.5) };
            g.tick(&TickInput::pack(&[1.0, 0.0, left, right, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]));
            g.car.steering
        })
        .collect();
    assert!(g.start_stage_replay());
    g.profile.set_setting(game::tick::STEER_ASSIST_KEY, json!(false), 0.0);
    for (i, steering) in driven.iter().enumerate() {
        g.tick(&TickInput::default());
        assert!((g.car.steering - steering).abs() < 0.01, "tick {i}: steering {} vs the {steering} of the drive", g.car.steering);
    }
}

#[test]
fn the_replay_screen_comes_before_the_results_and_continue_leads_to_them() {
    let Some(mut g) = game() else { return };
    drive_stage(&mut g, 30);
    assert!(g.start_stage_replay());
    g.systems.run_mut().unwrap().phase = Phase::Cleared;
    g.systems.run_screen = Screen::Replay;
    let page = g.run_page().unwrap();
    assert!(page.replay);
    assert_eq!(keys(&g), vec!["continue".to_string()]);
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Cleared);
    assert!(!g.replaying());
}

#[test]
fn the_director_cuts_through_every_shot_and_frames_far_cars_with_a_longer_lens() {
    use game::stage_replay::{Director, Shot, SHOT_DWELL_S};
    let mut d = Director::new(&config::Config::defaults(), 0.9);
    let mut seen = vec![d.shot];
    let mut car = gdcompat::Transform3D::IDENTITY;
    for _ in 0..(60.0 * SHOT_DWELL_S * 12.0) as usize {
        car.origin = car.origin + gdcompat::Vec3::new(0.0, 0.0, -0.5);
        d.step(&car, &|_, _| Some(-100.0), 1.0 / 60.0);
        if *seen.last().unwrap() != d.shot {
            seen.push(d.shot);
        }
        assert!(d.fov.is_finite() && d.fov > 1.0);
    }
    for s in [Shot::Orbit, Shot::Flyby, Shot::Wheel, Shot::HighWide, Shot::Roadside] {
        assert!(seen.contains(&s), "{s:?} never shown: {seen:?}");
    }
    d.shot = Shot::Roadside;
    assert!(d.target_fov(200.0) < d.target_fov(20.0), "a far car gets a longer lens");
}

#[test]
fn the_replay_shows_the_whole_car_even_from_the_cockpit() {
    let Some(mut g) = game() else { return };
    let mut cameras = game::camera::CameraManager::new(&g.config, None);
    cameras.set_mode(game::camera::Mode::Cockpit as i64);
    g.cameras = Some(cameras);
    drive_stage(&mut g, 30);
    assert!(g.in_cockpit());
    assert!(g.start_stage_replay());
    assert!(!g.in_cockpit(), "the director films the car, so its body and wheels are drawn and the cockpit is not");
    g.stop_stage_replay();
    assert!(g.in_cockpit(), "back in the seat after the replay");
}

#[test]
fn past_the_line_the_car_brakes_to_a_stop_under_the_margin_and_continue_starts_the_replay() {
    let Some(mut g) = game() else { return };
    drive_stage(&mut g, 120);
    let frames = g.systems.attempt.tape.frames.len();
    assert!(g.car.vehicle.linear_velocity.length() > 3.0, "moving at the line");
    {
        let run = g.systems.run_mut().unwrap();
        run.phase = Phase::Cleared;
        run.target_s = run.elapsed_s + 1.5;
    }
    g.systems.run_screen = Screen::Finish;
    let page = g.run_page().unwrap();
    assert!(page.replay, "the game plays on behind it");
    assert!((page.finish.unwrap().ahead_s().unwrap() - 1.5).abs() < 1e-9);
    assert_eq!(keys(&g), vec!["continue".to_string()]);
    let throttle = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    for _ in 0..600 {
        g.tick(&throttle);
    }
    assert!(g.car.vehicle.linear_velocity.length() < 0.5, "stopped: {}", g.car.vehicle.linear_velocity.length());
    let hp = g.car.damage.hp;
    let _ = g.world.world.set_body_state(g.car.id, [0.0, 3.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, -25.0, 0.0], [0.0; 3]);
    for _ in 0..60 {
        g.tick(&throttle);
    }
    assert_eq!(g.car.damage.hp, hp, "a hard landing past the line costs nothing");
    assert_eq!(g.systems.attempt.tape.frames.len(), frames, "the run-off past the line isn't part of the replay");
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Replay);
    assert!(g.replaying());
}

#[test]
fn a_time_that_rounds_up_to_a_whole_minute_reads_as_the_next_minute() {
    use game::world_systems::run::game::time_text;
    assert_eq!(time_text(59.94), "0:59.9");
    assert_eq!(time_text(59.96), "1:00.0");
    assert_eq!(time_text(125.3), "2:05.3");
    assert_eq!(time_text(-1.0), "0:00.0");
}

#[test]
fn a_stage_lost_by_less_than_the_shown_tenth_still_says_by_how_much() {
    let Some(mut g) = game() else { return };
    drive_stage(&mut g, 120);
    let mut header = |over_s: f64| {
        let run = g.systems.run_mut().unwrap();
        run.phase = Phase::Over(game::world_systems::run::Reason::TooSlow);
        (run.elapsed_s, run.penalty_s, run.target_s) = (48.2 + over_s, 0.0, 48.2);
        g.systems.run_screen = Screen::Failed;
        g.run_page().unwrap().header[0].clone()
    };
    assert_eq!(header(0.04), "Too slow by 0.04 s: 0:48.2   Target 0:48.2");
    assert_eq!(header(0.001), "Too slow by 0.01 s: 0:48.2   Target 0:48.2", "a lost stage is never lost by nothing");
    assert_eq!(header(3.0), "Too slow by 3.00 s: 0:51.2   Target 0:48.2");
}

#[test]
fn a_retried_stage_replays_the_attempt_that_cleared_it() {
    let Some(mut g) = game() else { return };
    drive_stage(&mut g, 90);
    assert_eq!(g.systems.attempt.tape.frames.len(), 90);
    g.systems.run_mut().unwrap().phase = Phase::Over(game::world_systems::run::Reason::Wrecked);
    g.systems.run_screen = Screen::Failed;
    g.run_key("retry");
    assert!(g.systems.attempt.tape.frames.is_empty(), "the failed attempt is dropped");
    let throttle = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    g.systems.run_mut().unwrap().phase = Phase::Driving;
    for _ in 0..40 {
        g.tick(&throttle);
    }
    assert_eq!(g.systems.attempt.tape.frames.len(), 40, "only the retry is on the tape");
}

#[test]
fn the_opponent_screen_says_what_a_stage_pays() {
    use game::world_systems::run::game::stage_pay_text;
    let mut cfg = config::Config::defaults();
    let _ = cfg.set("run_stage_pay_growth", config::Value::Float(1.0));
    let flat = Params::from_config(&cfg);
    assert!(stage_pay_text(&flat, 2.0).ends_with(" per stage") && !stage_pay_text(&flat, 2.0).contains(" to "));
    assert!(stage_pay_text(&flat, 2.0).starts_with(&ui::number::money(flat.stage_pay(2.0, 0))));
    let _ = cfg.set("run_stage_pay_growth", config::Value::Float(1.5));
    assert!(stage_pay_text(&Params::from_config(&cfg), 1.0).contains(" to "));
}

#[test]
fn a_cleared_stage_goes_to_the_damage_report_before_the_draft() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    cleared_run(&mut g, &car);
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Damage);
    g.run_key("damage:upgrade");
    assert_eq!(g.systems.run_screen, Screen::Draft);
}

#[test]
fn every_car_is_geared_to_reach_the_redline_at_its_top_speed_however_it_is_upgraded() {
    let Some(g) = game() else { return };
    for car in g.catalogue_ids() {
        for level in [1, g.config.f64("run_level_max") as i64] {
            let cfg = game::fitting::field(&g.catalogue, &g.authored, &g.config, &game::fitting::record(&car, &[("engine".into(), level)])).unwrap().cfg;
            let top = cfg.get("gear_ratios").and_then(config::Value::as_list).and_then(|l| l.last()).and_then(config::Value::as_f64).unwrap();
            let at_redline = cfg.f64("redline_rpm") * std::f64::consts::TAU / 60.0 / (top * cfg.f64("final_drive")) * cfg.f64("wheel_radius");
            let want = game::fitting::top_speed_mps(&cfg) * cfg.f64("gearing_headroom");
            assert!((at_redline - want).abs() < 0.01, "{car} {level}: {at_redline} against {want}");
        }
    }
}

#[test]
fn a_part_that_leaves_the_gearing_alone_does_not_promise_a_speed_past_the_rev_limiter() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    g.catalogue.parts = config::Value::from_json(&json!({"boosts": [
        {"id": "streamline", "label": "S", "system": "drag", "step": "run_drag_level_step"},
        {"id": "nitrous", "label": "N", "system": "nitrous", "max": 4}
    ]}));
    for (key, v) in [("run_drag_level_step", 0.5), ("run_nitrous_gain", 0.5)] {
        g.config.set_num(key, v).unwrap();
    }
    let stock = game::fitting::record(&car, &[]);
    for part in ["streamline", "nitrous"] {
        let sheet = game::world_systems::run::compare::sheet(&g, &stock, &game::fitting::with_part(&stock, part, 2));
        let top = sheet.iter().find(|s| s.name == "Top speed").unwrap();
        assert_eq!((&top.after, top.better), (&top.before, None), "{part}");
    }
}

#[test]
fn a_one_step_upgrade_goes_straight_to_max_and_is_never_offered_again() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    game::fitting::switch_to(&mut g, &car);
    let usual = g.config.f64("run_level_max") as i64;
    let single: Vec<String> = game::fitting::systems(&g.catalogue).into_iter().filter(|s| game::fitting::max_level(&g.catalogue, s, usual) == 2).collect();
    for id in single {
        cleared_run(&mut g, &car);
        g.run_key("continue");
        g.run_key("damage:upgrade");
        g.systems.run_mut().unwrap().offer = vec![id.clone()];
        assert_eq!(g.run_page().unwrap().entries[0].extra, "Level 0 -> Max", "{id}");
        g.systems.run_mut().unwrap().taken = vec![(id.clone(), 1)];
        assert!(!g.run_pool(g.systems.run().unwrap()).contains(&id), "{id}");
    }
}

#[test]
fn the_gearbox_upgrade_brings_whine_and_quicker_shifts() {
    let Some(g) = game() else { return };
    let car = first_car(&g);
    let field = |id: &str, l| game::fitting::field(&g.catalogue, &g.authored, &g.config, &game::fitting::record(&car, &[(id.into(), l)])).unwrap().cfg;
    assert!(field("gearbox", 2).f64("engine_gear_whine_gain") > field("gearbox", 1).f64("engine_gear_whine_gain"));
    assert!(field("gearbox", 2).f64("shift_time") < field("gearbox", 1).f64("shift_time"));
}

#[test]
fn nitrous_fires_only_while_held_and_a_higher_level_heats_the_engine_less() {
    let heat = |level: i64, held: bool| {
        let mut g = game()?;
        let car = first_car(&g);
        game::fitting::switch_to(&mut g, &car);
        g.profile.owned = game::fitting::with_part(&g.profile.owned, "nitrous", level);
        game::fitting::apply(&mut g);
        g.car.damage.thermal = true;
        let input = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, if held { 1.0 } else { 0.0 }, 0.0, 0.0], if held { &[7] } else { &[] });
        let mut fired = false;
        for _ in 0..120 {
            g.tick(&input);
            fired |= g.car.drivetrain.engine.nitrous_delivering;
        }
        assert_eq!(fired, held && level > 1, "level {level}, held {held}");
        Some(g.car.damage.engine_temp)
    };
    let (Some(none), Some(first), Some(last), Some(up)) = (heat(1, true), heat(2, true), heat(4, true), heat(4, false)) else { return };
    assert!(first > last && last > none, "{first}, {last}, {none}");
    assert_eq!(up, heat(4, false).unwrap());
}

#[test]
fn the_nitrous_time_on_the_card_is_how_long_it_takes_to_overheat_the_engine() {
    let Some(mut g) = game() else { return };
    let c = &mut g.config;
    for (key, v) in [("engine_cooling_retain_per_s", 0.9), ("engine_heat_c_per_s", 5.0), ("overheat_temp_threshold_c", 100.0), ("run_sim_nitrous_rev_share", 0.5)] {
        c.set_num(key, v).unwrap();
    }
    let d = physics::damage::DamageConfig { engine_cooling_retain_per_s: 0.9, engine_heat_c_per_s: 5.0, overheat_temp_threshold_c: 100.0, ..Default::default() };
    for heat in [30.0, 15.0] {
        c.set_num("nitrous_heat_c_per_s", heat).unwrap();
        let mut car = g.car.damage.clone();
        (car.thermal, car.cooling_broken, car.engine_temp) = (true, false, 0.0);
        let dt = 1.0 / 60.0;
        let mut step = |extra: f64| {
            car.engine_temp += extra * dt;
            car.thermal_step(dt, 0.5, d.engine_cooling_ref_mps, 1.0, 1.0, &d);
            car.is_overheating(&d)
        };
        for _ in 0..6000 {
            assert!(!step(0.0), "ordinary driving never overheats it");
        }
        let took = (1..6000).find(|_| step(heat)).unwrap() as f64 * dt;
        let said = game::world_systems::run::game::nitrous_hold_s(c, c);
        assert!((took - said).abs() < 0.1, "{heat}: took {took} s, the card says {said} s");
    }
    c.set_num("nitrous_heat_c_per_s", 1.0).unwrap();
    assert!(game::world_systems::run::game::nitrous_hold_s(c, c).is_infinite(), "too little heat to matter");
}

#[test]
fn a_rally_is_open_when_any_owned_car_reaches_its_minimum() {
    let Some(mut g) = game() else { return };
    let (slow, _) = field_with_a_slow_car_below_the_minimum(&mut g);
    let others: Vec<String> = g.catalogue_ids().into_iter().filter(|id| *id != slow).collect();
    for owned in [vec![], vec![slow.clone()], vec![slow.clone(), others[0].clone()], vec![others[1].clone(), slow.clone(), others[0].clone()]] {
        g.profile.cars = owned.iter().map(|id| json!(id)).collect();
        g.systems.run_screen = Screen::Opponents;
        for e in g.run_page().unwrap().entries {
            let id = e.key.trim_start_matches("opp:");
            let reached = owned.iter().any(|car| g.can_enter(car, id));
            assert_eq!((g.opponent_open(id), e.greyed), (reached, !reached), "{id} with {owned:?}");
        }
    }
}

#[test]
fn the_pickers_open_on_the_next_rally_and_the_best_car() {
    let Some(mut g) = game() else { return };
    let starter = new_player(&mut g);
    spread_scores(&mut g);
    let prize = g.opponents()[0].clone();
    g.profile.cars.push(json!({"model_id": prize}));
    assert_ne!(g.perf_of_car(&prize), g.perf_of_car(&starter));
    let fastest = [&starter, &prize].into_iter().max_by_key(|id| g.perf_of_car(id)).unwrap().clone();
    let _ = g.config.set("run_entry_below", config::Value::Float(10_000.0));
    g.run_menu_boot();
    g.run_key("start");
    let page = g.run_page().unwrap();
    assert_eq!(page.entries[page.selected].key, format!("opp:{}", g.opponents()[1]), "the first rally not won yet");
    g.run_key(&page.entries[page.selected].key);
    let cars = g.run_page().unwrap();
    assert_eq!((cars.selected, &cars.entries[cars.selected].key), (1, &format!("car:{fastest}")), "the fastest car, on the right");
}

#[test]
fn a_draft_offers_awd_only_to_a_car_without_it_and_only_once() {
    let Some(mut g) = game() else { return };
    let kit = game::fitting::AWD_KIT.to_string();
    for car in g.catalogue_ids() {
        g.profile.cars = vec![json!(car)];
        cleared_run(&mut g, &car);
        let offered = g.run_pool(g.systems.run().unwrap()).contains(&kit);
        assert_eq!(offered, game::fitting::kit_mode(&kit) != Some(game::fitting::stock_mode(&g.catalogue, &car)), "{car}");
        g.systems.run_mut().unwrap().taken = vec![(kit.clone(), 1)];
        assert!(!g.run_pool(g.systems.run().unwrap()).contains(&kit), "{car}");
    }
}

#[test]
fn a_drivetrain_conversion_changes_the_drawn_car_so_its_driveshafts_follow_the_driven_wheels() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    game::fitting::switch_to(&mut g, &car);
    let stock = game::fitting::drawn_car(&g);
    g.profile.owned = game::fitting::with_part(&g.profile.owned, game::fitting::AWD_KIT, 1);
    assert_eq!(game::fitting::drawn_car(&g), game::fitting::model_key(&car, false, Some(1)));
    assert_ne!(game::fitting::drawn_car(&g), stock);
}

#[test]
fn the_aero_kit_shows_on_a_car_that_has_an_aero_upgrade_and_never_on_an_opponent() {
    let Some(mut g) = game() else { return };
    let car = new_player(&mut g);
    g.profile.money = i64::MAX / 4;
    game::fitting::switch_to(&mut g, &car);
    assert_eq!(game::fitting::drawn_car(&g), car);
    g.profile.owned = game::fitting::with_part(&g.profile.owned, "downforce", 2);
    assert_ne!(game::fitting::drawn_car(&g), car, "a downforce upgrade");
    assert!(g.buy_part(&car, "aero"));
    let kitted = game::fitting::model_key(&car, true, None);
    assert_eq!(g.garage_model(&car), kitted);
    g.config.set_num("run_entry_below", 10_000.0).unwrap();
    g.run_menu_boot();
    g.run_key("start");
    let rallies = g.run_page().unwrap();
    assert!(rallies.entries.iter().all(|e| !e.car.contains('+')), "opponents are stock");
    g.run_key(&rallies.entries[rallies.selected].key);
    assert!(g.run_page().unwrap().entries.iter().any(|e| e.car == kitted), "the owned car's card");
}

fn drafting(g: &mut Game) -> String {
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    g.profile.cars = vec![json!(car)];
    game::fitting::switch_to(g, &car);
    cleared_run(g, &car);
    g.run_key("continue");
    g.run_key("damage:upgrade");
    assert_eq!(g.systems.run_screen, Screen::Draft);
    car
}

#[test]
fn the_draft_offers_save_and_quit_which_returns_to_the_main_menu_with_the_run_kept() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    assert!(g.run_page().unwrap().actions.iter().any(|a| a.key == "save_quit"));
    g.run_key("save_quit");
    assert_eq!(g.systems.run_screen, Screen::Main);
    assert!(g.systems.run().is_none());
    assert!(g.saved_run().is_some());
}

#[test]
fn race_with_a_saved_run_asks_to_continue_or_start_new() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    g.run_key("save_quit");
    g.run_key("start");
    assert_eq!(g.systems.run_screen, Screen::Resume);
    assert_eq!(keys(&g), ["continue", "new"]);
    g.run_key("back");
    assert_eq!(g.systems.run_screen, Screen::Main);
    g.run_key("start");
    g.run_key("new");
    assert_eq!(g.systems.run_screen, Screen::Opponents);
    assert!(g.saved_run().is_none(), "starting a new run drops the saved one");
    g.run_key("back");
    g.run_key("start");
    assert_eq!(g.systems.run_screen, Screen::Opponents, "nothing saved: Race goes straight to the opponents");
}

#[test]
fn a_saved_run_dropped_for_a_new_one_still_counts_in_the_stats() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    let run = g.systems.run_mut().unwrap();
    run.k = 2;
    run.earned = 1234;
    let before = g.run_stats();
    g.run_key("save_quit");
    assert_eq!(g.run_stats(), before, "a saved run has not ended");
    g.run_key("start");
    g.run_key("new");
    let after = g.run_stats();
    assert_eq!((after.stages - before.stages, after.best_stage, after.earned - before.earned, after.wins), (3, 3, 1234, before.wins));
}

#[test]
fn the_continue_row_counts_the_stages_already_cleared() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    g.systems.run_mut().unwrap().k = 2;
    g.run_key("save_quit");
    g.run_key("start");
    let page = g.run_page().unwrap();
    let cont = page.entries.iter().find(|e| e.key == "continue").expect("a continue row");
    assert!(cont.desc.starts_with("3 stages cleared of "), "a run saved on the draft has cleared stage k too: {}", cont.desc);
}

#[test]
fn the_continue_row_uses_the_singular_after_one_stage() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    g.systems.run_mut().unwrap().k = 0;
    g.run_key("save_quit");
    g.run_key("start");
    let page = g.run_page().unwrap();
    let cont = page.entries.iter().find(|e| e.key == "continue").expect("a continue row");
    assert!(cont.desc.starts_with("1 stage cleared of "), "one cleared stage reads singular: {}", cont.desc);
}

#[test]
fn continuing_a_saved_run_puts_the_same_draft_back_up() {
    let Some(mut g) = game() else { return };
    let car = drafting(&mut g);
    let card = keys(&g).into_iter().find(|k| k != REPAIR).expect("a card on offer");
    {
        let r = g.systems.run_mut().unwrap();
        r.k = 2;
        r.earned = 1234;
        r.retries_left = 1;
        r.taken = vec![("engine".into(), 2)];
        r.offer = vec![card.clone()];
        r.spent = [4usize, 9].into_iter().collect();
    }
    g.car.damage.hp = g.car.damage.max_hp * 0.5;
    let hp = g.car.damage.hp;
    g.run_key("save_quit");
    g.run_key("start");
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Draft);
    assert!(g.saved_run().is_none(), "a resumed run is no longer saved");
    let r = g.systems.run().unwrap();
    assert_eq!((r.car.as_str(), r.k, r.earned, r.retries_left, r.phase), (car.as_str(), 2, 1234, 1, Phase::Draft));
    assert_eq!(r.taken, vec![("engine".to_string(), 2)]);
    assert_eq!(r.offer, vec![card]);
    assert_eq!(r.spent, [4usize, 9].into_iter().collect());
    assert_eq!(g.car.damage.hp, hp);
}

#[test]
fn a_continued_run_shows_the_same_damage_report_as_before_it_was_saved() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    g.systems.run_mut().unwrap().hp_history = vec![1.0, 0.75, 0.5];
    let d = &mut g.car.damage;
    d.hp = d.max_hp * 0.5;
    d.cooling_broken = true;
    d.wheel_toe = [0.0, 0.0, 0.0, -g.config.f64("damage_wheel_toe_max")];
    d.damper_wear = [0.0, g.config.f64("damage_damper_wear_max"), 0.0, 0.0];
    let report = |g: &mut Game| {
        g.run_key("back");
        assert_eq!(g.systems.run_screen, Screen::Damage);
        g.run_page().unwrap().damage.expect("a damage report")
    };
    let before = report(&mut g);
    g.run_key("damage:upgrade");
    g.run_key("save_quit");
    g.run_key("start");
    g.run_key("continue");
    assert_eq!(report(&mut g), before);
}

#[test]
fn a_run_saved_before_its_corners_were_kept_can_still_be_continued() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    g.run_key("save_quit");
    let mut old = g.profile.get_setting("run_saved").unwrap().clone();
    for key in ["wheel_toe", "damper_wear", "hp_history"] {
        old.as_object_mut().unwrap().remove(key);
    }
    g.profile.set_setting("run_saved", old, 0.0);
    g.run_key("start");
    g.run_key("continue");
    assert_eq!(g.systems.run_screen, Screen::Draft);
}

#[test]
fn a_saved_run_survives_a_profile_round_trip() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    g.run_key("save_quit");
    let doc = g.profile.progress_settings();
    assert!(doc.contains_key("run_saved"), "it counts as progress so it syncs");
}

#[test]
fn the_stage_pause_menu_drops_the_map_and_restart_stage_spends_a_retry() {
    let Some(mut g) = game() else { return };
    let car = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let mut run = Run::new(&car, "o", 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.retries_left = 1;
    run.countdown_s = 0.0;
    run.tick(1.0, [0.0; 2], false, || 0);
    run.elapsed_s = 7.0;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Stage;
    let rows = |g: &Game| game::pages::pause::entries(&g.pause_model()).into_iter().map(|e| e.key).collect::<Vec<_>>();
    assert!(!rows(&g).contains(&"Map".to_string()));
    assert!(rows(&g).contains(&"Restart stage".to_string()));
    assert_eq!(g.pause_model().retries, 1);
    g.run_key("Restart stage");
    let r = g.systems.run().unwrap();
    assert_eq!((r.phase, r.retries_left, r.elapsed_s), (Phase::Countdown, 0, 0.0));
    assert!(!rows(&g).contains(&"Restart stage".to_string()), "no retries left, no button");
    g.run_key("Restart stage");
    assert_eq!(g.systems.run().unwrap().retries_left, 0);
}

#[test]
fn an_upgrade_costs_no_horsepower_or_drag() {
    let Some(g) = game() else { return };
    let car = first_car(&g);
    let field = |parts: &[(String, i64)]| game::fitting::field(&g.catalogue, &g.authored, &g.config, &game::fitting::record(&car, parts)).unwrap();
    let stock = field(&[]);
    for part in game::fitting::shop_parts(&g.catalogue, &car) {
        let with = field(&[(part.clone(), 1)]);
        assert!(with.max_hp >= stock.max_hp, "{part} costs no HP");
        assert!(with.cfg.f64("drag_coefficient") <= stock.cfg.f64("drag_coefficient"), "{part} adds no drag");
    }
}

#[test]
fn starting_the_stage_puts_the_engine_back_at_idle_even_if_it_was_revved_on_the_roadmap() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    cleared_run(&mut g, &car);
    g.place_car_facing([0.0, 0.0], [1.0, 0.0]);
    let idle = g.car.drivetrain.engine.rpm();
    g.systems.run_screen = Screen::Roadmap;
    let gas = TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
    for _ in 0..60 {
        g.tick(&gas);
    }
    assert!(g.car.drivetrain.engine.rpm() > idle * 1.5, "the roadmap ticks rev the engine");
    g.run_key("go");
    g.run_key("go");
    assert_eq!(g.car.drivetrain.engine.rpm(), idle);
}

#[test]
fn driving_a_road_off_the_stage_route_is_wrong_way() {
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    let mut run = Run::new(&car, "o", 1.0, 3, Params::from_config(&g.config));
    run.begin_stage(straight(), (0..12).map(f64::from).collect());
    run.phase = Phase::Driving;
    run.tick(0.1, [30.0, 0.0], false, || 0);
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Stage;
    g.place_car_on([30.0, 0.0]);
    g.tick(&TickInput::default());
    assert_eq!(g.wrong_way(), None, "on the route");
    g.place_car_on([30.0, 60.0]);
    g.tick(&TickInput::default());
    assert_eq!(g.wrong_way(), Some(WrongWay::ClosedRoad), "off the route on a road");
    g.surface = None;
    g.systems.run_mut().unwrap().phase = Phase::Countdown;
    assert_eq!(g.wrong_way(), None, "only while driving the stage");
}

#[test]
fn a_saved_run_comes_back_with_the_same_dents_and_bent_wheels() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    let struck = physics::dents::Hit { at: gdcompat::Vec3::new(-0.9, 0.0, -1.6), push: gdcompat::Vec3::new(1.0, 0.0, 0.0) };
    let dcfg = g.car.dcfg.clone();
    g.car.damage.dent(struck, dcfg.impact_max_loss, &dcfg);
    let d = &g.car.damage;
    let before = (d.dents.clone(), d.mounts, d.wheel_toe);
    assert!(before.0.any());
    for key in ["save_quit", "start", "continue"] {
        g.run_key(key);
    }
    let d = &g.car.damage;
    assert_eq!((d.dents.clone(), d.mounts, d.wheel_toe), before);
}

#[test]
fn a_continued_run_keeps_its_damage_when_its_car_model_loads_later() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    let struck = physics::dents::Hit { at: gdcompat::Vec3::new(-0.9, 0.0, -1.6), push: gdcompat::Vec3::new(1.0, 0.0, 0.0) };
    let dcfg = g.car.dcfg.clone();
    g.car.damage.dent(struck, dcfg.impact_max_loss, &dcfg);
    g.car.damage.hp = g.car.damage.max_hp * 0.25;
    g.car.damage.cooling_broken = true;
    g.car.damage.damper_wear = [0.1, 0.2, 0.3, 0.4];
    let hp = g.car.damage.hp;
    for key in ["save_quit", "start", "continue"] {
        g.run_key(key);
    }
    let d = &g.car.damage;
    let before = (d.hp, d.cooling_broken, d.damper_wear, d.dents.to_flat());
    assert_eq!((before.0, before.1), (hp, true));
    let id = game::fitting::car_id(&g);
    let index = g.catalogue.cars.iter().position(|c| c.get("id").and_then(config::Value::as_str) == Some(id.as_str())).unwrap();
    let setup = g.catalogue.apply_car(&mut g.authored.clone(), &g.authored, index);
    g.swap_car(&setup);
    let d = &g.car.damage;
    assert_eq!((d.hp, d.cooling_broken, d.damper_wear, d.dents.to_flat()), before, "the car's own body arriving is not a repair");
}

#[test]
fn a_cars_tuning_is_kept_through_runs_free_roam_and_other_cars() {
    use game::fitting::{set_tuning, switch_to, tuning_default_of, tuning_of};
    use game::world_systems::run::game::roam::{CHANGE_CAR, LEAVE};
    let Some(mut g) = game() else { return };
    let car = first_car(&g);
    let other = g.catalogue_ids().into_iter().find(|id| *id != car).unwrap();
    switch_to(&mut g, &car);
    g.run_menu_boot();
    let brakes = |g: &Game| tuning_of(&g.catalogue, &g.profile.owned)[1];
    g.run_key("roam");
    set_tuning(&mut g, "brake_bias", 0.5);
    g.run_key(CHANGE_CAR);
    g.run_key(&format!("car:{other}"));
    assert_eq!(brakes(&g), tuning_default_of(&g.catalogue, &g.profile.owned)[1], "another car has its own tuning");
    g.run_key(CHANGE_CAR);
    g.run_key(&format!("car:{car}"));
    assert_eq!(brakes(&g), 0.5, "back in the tuned car");
    let tuned = g.car.drivetrain.cfg.brake_bias_front;
    g.run_key(LEAVE);
    assert_eq!(brakes(&g), 0.5, "after leaving free roam");
    set_tuning(&mut g, "brake_bias", -0.5);
    assert!(g.car.drivetrain.cfg.brake_bias_front < tuned);
    g.run_key("roam");
    assert_eq!(brakes(&g), -0.5, "free roam's saved car has the newest tuning");
    g.run_key(LEAVE);
    drafting(&mut g);
    g.run_key("save_quit");
    assert_eq!(brakes(&g), -0.5, "after a run");
    set_tuning(&mut g, "brake_bias", 0.25);
    g.run_key("start");
    g.run_key("continue");
    assert_eq!(brakes(&g), 0.25, "a continued run has the newest tuning");
}

#[test]
fn only_a_newly_rolled_draft_counts_as_a_new_deal_and_its_reel_holds_the_offerable_upgrades() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    let page = g.run_page().unwrap();
    assert!(page.deal > 0);
    let pool = g.run_pool(g.systems.run().unwrap());
    assert_eq!(page.reel.iter().map(|e| e.key.clone()).collect::<Vec<_>>(), pool);
    assert!(page.entries.iter().all(|e| page.reel.iter().any(|r| r.key == e.key && r.desc == e.desc)));
    g.run_key("back");
    g.run_key("damage:upgrade");
    assert_eq!(g.run_page().unwrap().deal, page.deal);
    g.run_key("save_quit");
    g.run_key("start");
    g.run_key("continue");
    assert_eq!(g.run_page().unwrap().deal, page.deal);
}

#[test]
fn a_popup_closes_when_the_page_under_it_changes() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    let card = keys(&g).into_iter().find(|k| k != REPAIR).expect("a card on offer");
    g.run_key(&card);
    assert!(g.run_page().unwrap().confirm.is_some() && g.systems.popup.is_some());
    g.run_quit();
    assert_eq!(g.systems.popup, None, "the card's popup outlived its draft");
}

#[test]
fn a_reroll_deals_a_new_hand_once_per_rally_and_survives_save_and_quit() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    let before = g.run_page().unwrap();
    let reroll = before.reroll.clone().expect("a reroll button");
    assert!(!reroll.greyed);
    g.run_key(&reroll.key);
    let after = g.run_page().unwrap();
    assert_eq!(g.systems.run_screen, Screen::Draft);
    assert!(after.deal > before.deal, "the new hand spins in");
    assert!(after.entries.iter().all(|e| before.entries.iter().all(|b| b.key != e.key)));
    assert!(after.reroll.as_ref().unwrap().greyed);
    let hand = keys(&g);
    g.run_key(&reroll.key);
    assert_eq!((keys(&g), g.run_page().unwrap().deal), (hand.clone(), after.deal), "a spent reroll does nothing");
    g.run_key("save_quit");
    g.run_key("start");
    g.run_key("continue");
    assert_eq!(keys(&g), hand);
    assert!(g.run_page().unwrap().reroll.unwrap().greyed, "saving does not hand the reroll back");
}

#[test]
fn a_run_saved_before_rerolls_existed_still_has_its_reroll() {
    let Some(mut g) = game() else { return };
    drafting(&mut g);
    g.run_key("save_quit");
    let key = game::world_systems::run::game::saved::SAVED_KEY;
    let mut saved = g.profile.get_setting(key).unwrap().clone();
    saved.as_object_mut().unwrap().remove("rerolls_left").expect("the reroll is saved");
    g.profile.set_setting(key, saved, 0.0);
    g.run_key("start");
    g.run_key("continue");
    assert!(!g.run_page().unwrap().reroll.unwrap().greyed);
}
