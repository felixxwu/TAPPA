//! Parts and slots on the driven car, against a synthetic parts table so no authored entry or tuned value matters.

use game::cloud::codec::Config as CloudConfig;
use game::cloud::net::{Poller, Req, Transport};
use game::fitting;
use game::persist::Persist;
use game::save::MemStore;
use game::world_systems::run::game::Screen;
use game::Game;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::{car::Car, Shape};
use serde_json::json;
use std::rc::Rc;

struct Offline;

impl Transport for Offline {
    fn start(&self, _: Req) -> Poller {
        Box::new(|| Some(Err("offline".into())))
    }
}

fn game() -> Option<Game> {
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    let _ = g.config.set("run_boss_every", config::Value::Int(1));
    g.config.set("run_money_pi_doubling", config::Value::Float(1e9)).unwrap();
    let parts = json!({
        "boosts": [
            {"id": "t", "label": "T", "enable": "turbo_enabled", "levelled": {"turbo_boost_gain": "run_boost_turbo_boost_gain"}},
            {"id": "lw", "label": "LW", "levelled": {"mass_saved": "run_boost_mass_saved"}},
            {"id": "gearbox", "label": "Gearbox", "system": "gearbox", "step": "run_gearbox_shift_s", "max": 2},
            {"id": "eng", "label": "Engine", "system": "power", "step": "run_engine_level_step"}
        ],
        "kits": [{"mode": 0, "mass_kg": 0}, {"mode": 1, "mass_kg": 0}]
    });
    g.catalogue.parts = config::Value::from_json(&parts);
    let id = g.catalogue.cars[0].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let _ = g.config.set("level_car_id", config::Value::Str(id));
    Some(g)
}

fn drive(g: &mut Game, parts: &[&str]) {
    let id = fitting::car_id(g);
    g.profile.cars.push(json!(id));
    fitting::switch_to(g, &id);
    for part in parts {
        g.profile.owned = fitting::with_part(&g.profile.owned, part, 1);
    }
    fitting::apply(g);
}

#[test]
fn stock_systems_are_sold_in_the_garage_and_take_a_part_slot() {
    let Some(mut g) = game() else { return };
    let id = fitting::car_id(&g);
    g.profile.money = i64::MAX / 4;
    let items = fitting::shop_items(&g.catalogue, &id);
    assert!(fitting::systems(&g.catalogue).iter().all(|s| items.contains(s)), "every stock system is sold");
    assert!(items.contains(&"t".to_string()), "and the bought parts still are");
    assert!(!g.buy_part(&id, "eng") && g.bought_parts(&id).is_empty(), "an unowned car buys nothing");
    g.profile.cars = vec![json!(id)];
    let before = g.profile.money;
    assert!(g.buy_part(&id, "eng"));
    assert!(g.profile.money < before, "a system costs money");
    assert!(g.fitted_parts(&id).contains(&"eng".to_string()), "and is fitted when there is room");
    assert!(!g.buy_part(&id, "eng"), "a system is bought once");
    assert!(g.toggle_part(&id, "eng") && !g.fitted_parts(&id).contains(&"eng".to_string()), "taking it off is free");
    assert!(g.toggle_part(&id, "eng"));
    for p in ["gearbox", "t", "lw"] {
        assert!(g.buy_part(&id, p), "{p}");
    }
    assert_eq!(g.fitted_parts(&id).len(), g.part_slots());
    assert!(g.bought_parts(&id).contains(&"lw".to_string()), "bought even with no free slot");
    assert!(!g.fitted_parts(&id).contains(&"lw".to_string()));
    assert!(!g.toggle_part(&id, "lw"), "no free slot");
    let off = g.fitted_parts(&id)[0].clone();
    assert!(g.toggle_part(&id, &off));
    assert!(g.toggle_part(&id, "lw"), "fits once a slot is free");
}

#[test]
fn a_bought_system_enters_a_run_at_its_first_upgrade_and_can_be_levelled_further() {
    let Some(mut g) = game() else { return };
    let id = fitting::car_id(&g);
    g.profile.cars = vec![json!(id)];
    g.profile.money = i64::MAX / 4;
    assert!(g.buy_part(&id, "eng") && g.buy_part(&id, "gearbox"));
    let record = g.run_record(&id);
    assert_eq!(fitting::level_on(&record, "eng"), Some(2), "the first upgrade step");
    assert_eq!(fitting::level_on(&record, "gearbox"), Some(2));
    let stock = fitting::record(&id, &[]);
    let torque = |owned: &serde_json::Value| fitting::field(&g.catalogue, &g.authored, &g.config, owned).unwrap().cfg.f64("peak_torque");
    assert!(torque(&record) > torque(&stock), "the bought system reaches the car");
    let next = fitting::with_part(&record, "eng", 3);
    assert!(torque(&next) > torque(&record), "an upgrade bought in the run levels it further");
}

#[test]
fn bought_parts_survive_a_restart() {
    let (Some(mut a), Some(mut b)) = (game(), game()) else { return };
    let store = Rc::new(MemStore::default());
    let persist = || Persist::new(store.clone(), Rc::new(Offline), CloudConfig::new(false, "linux", false));
    let mut p = persist();
    p.start(&mut a, "");
    let id = fitting::car_id(&a);
    a.profile.cars = vec![json!(id)];
    a.profile.money = i64::MAX / 4;
    assert!(a.buy_part(&id, "t"));
    p.frame(&mut a, 10.0);
    p.frame(&mut a, 12.0);
    persist().start(&mut b, "");
    assert_eq!(b.fitted_parts(&id), vec!["t".to_string()]);
}

#[test]
fn parts_change_the_driven_car() {
    let (Some(mut bare), Some(mut g)) = (game(), game()) else { return };
    drive(&mut bare, &[]);
    drive(&mut g, &["lw", "t"]);
    assert!(g.car.vehicle.mass < bare.car.vehicle.mass);
    assert!(g.fitted.bool("turbo_enabled"));
}

#[test]
fn a_part_that_sheds_weight_makes_the_simulated_body_lighter() {
    let Some(mut g) = game() else { return };
    let share_of_fitted = |g: &Game| 1.0 / g.world.world.mass_state(g.car.id).inv_mass as f64 / g.fitted.f64("mass");
    let spin = |g: &Game| g.world.world.mass_state(g.car.id).inv_inertia_local[1];
    drive(&mut g, &[]);
    let (stock_kg, stock_spin) = (g.fitted.f64("mass"), spin(&g));
    drive(&mut g, &["lw"]);
    assert!(g.fitted.f64("mass") < stock_kg);
    assert!((share_of_fitted(&g) - 1.0).abs() < 1e-3, "the body weighs {} of the fitted mass", share_of_fitted(&g));
    assert!(spin(&g) > stock_spin, "a lighter car turns more easily");
}

#[test]
fn swapping_the_car_keeps_it_in_place_and_replaces_the_body() {
    let Some(mut g) = game() else { return };
    let template = physics::testing::template();
    let setup = config::CarSetup { id: fitting::car_id(&g), wheelbase: 2.5, engine_pos: 0.5, name: "x".into(), max_hp: None, drive_mode: 0, config: config::Config::defaults(), weather_grip: vec![], wheels: template["wheels"].clone(), body: template["body"].clone() };
    let (old_id, at) = (g.car.id, g.car.vehicle.transform.origin);
    g.swap_car(&setup);
    assert_ne!(g.car.id, old_id);
    assert!((g.car.vehicle.transform.origin - at).length() < 1e-3);
    assert!(g.car.vehicle.mass > 0.0);
}

#[test]
fn a_car_switched_to_never_takes_the_last_cars_damage() {
    let Some(mut g) = game() else { return };
    let ids: Vec<String> = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    fitting::switch_to(&mut g, &ids[0]);
    let dcfg = g.car.dcfg.clone();
    g.car.damage.dent(physics::dents::Hit { at: gdcompat::Vec3::new(-0.9, 0.0, -1.6), push: gdcompat::Vec3::new(1.0, 0.0, 0.0) }, dcfg.impact_max_loss, &dcfg);
    g.car.damage.hp = g.car.damage.max_hp * 0.25;
    g.car.damage.cooling_broken = true;
    g.car.damage.damper_wear = [0.3; 4];
    assert!(g.car.damage.dents.any());
    fitting::switch_to(&mut g, &ids[1]);
    let whole = |g: &Game| {
        let d = &g.car.damage;
        assert_eq!((d.hp, d.cooling_broken, d.damper_wear, d.wheel_toe, d.dents.any()), (d.max_hp, false, [0.0; 4], [0.0; 4], false));
    };
    whole(&g);
    let setup = g.catalogue.apply_car(&mut g.authored.clone(), &g.authored, 1);
    g.swap_car(&setup);
    whole(&g);
}

#[test]
fn fitting_another_engine_gives_the_audio_its_voice() {
    use game::audio::engine_feed::synth_config;
    let Some(mut g) = game() else { return };
    fitting::start(&mut g);
    assert!(fitting::apply(&mut g));
    let first = synth_config(&g.fitted);
    let mix = first.engine_low_octave_mix + 0.25;
    for e in &mut g.catalogue.engines {
        let config::Value::Map(fields) = e else { panic!() };
        fields.retain(|(k, _)| k != "low_octave_mix");
        fields.push(("low_octave_mix".into(), config::Value::Float(mix)));
    }
    assert!(fitting::apply(&mut g));
    assert_eq!(synth_config(&g.fitted).engine_low_octave_mix, mix);
}

#[test]
fn a_supercharger_adds_pull_to_every_car() {
    let (cat, cfg) = (config::Catalogue::authored(), config::Config::defaults());
    for car in &cat.cars {
        let id = car.get("id").and_then(config::Value::as_str).unwrap();
        let pull = |parts: &[(String, i64)]| {
            let c = fitting::field(&cat, &cfg, &cfg, &fitting::record(id, parts)).unwrap().cfg;
            fitting::crank_nm(&c, c.f64("redline_rpm") * 0.999)
        };
        assert!(pull(&[("supercharger".to_string(), 1)]) > pull(&[]), "{id}");
    }
}

#[test]
fn an_engine_level_adds_the_same_share_of_power_with_or_without_a_turbo() {
    let Some(mut g) = game() else { return };
    let parts = json!({
        "boosts": [
            {"id": "engine", "label": "E", "system": "power", "step": "run_engine_level_step"},
            {"id": "t", "label": "T", "enable": "turbo_enabled", "levelled": {"turbo_boost_gain": "run_boost_turbo_boost_gain"}, "follows": "engine"}
        ]
    });
    g.catalogue.parts = config::Value::from_json(&parts);
    let id = fitting::car_id(&g);
    let power = |parts: &[(&str, i64)]| {
        let parts: Vec<(String, i64)> = parts.iter().map(|(p, l)| (p.to_string(), *l)).collect();
        fitting::power_w(&fitting::field(&g.catalogue, &g.authored, &g.config, &fitting::record(&id, &parts)).unwrap().cfg)
    };
    let bare = power(&[("engine", 2)]) / power(&[("engine", 1)]);
    let turbo = power(&[("engine", 2), ("t", 1)]) / power(&[("engine", 1), ("t", 1)]);
    assert!(bare > 1.0);
    assert!((turbo - bare).abs() < 1e-9, "bare {bare}, turbo {turbo}");
}

#[test]
fn the_indestructible_upgrade_stops_all_damage() {
    let Some(mut g) = game() else { return };
    let parts = json!({"boosts": [{"id": "armour", "label": "A", "system": "hp", "max": 2}]});
    g.catalogue.parts = config::Value::from_json(&parts);
    let id = fitting::car_id(&g);
    g.profile.cars.push(json!(id));
    fitting::switch_to(&mut g, &id);
    g.profile.owned = fitting::record(&id, &[("armour".into(), 1)]);
    fitting::apply(&mut g);
    assert!(!g.car.damage.invulnerable);
    g.car.damage.apply_loss(g.car.damage.max_hp * 0.75);
    g.car.damage.cooling_broken = true;
    g.profile.owned = fitting::record(&id, &[("armour".into(), 2)]);
    fitting::apply(&mut g);
    let hp = g.car.damage.max_hp;
    assert_eq!(g.car.damage.hp, hp, "taking it mends a hurt car");
    assert!(!g.car.damage.cooling_broken);
    g.car.damage.carry_hp(1.0);
    g.car.damage.apply_loss(hp * 0.5);
    assert_eq!(g.car.damage.hp, hp);
}

#[test]
fn the_gearbox_adds_a_gear_and_spaces_them_closer_towards_top_and_streamlining_keeps_the_gearing() {
    let Some(mut g) = game() else { return };
    let parts = json!({"boosts": [
        {"id": "gearbox", "label": "G", "system": "gearbox", "step": "run_gearbox_shift_s", "max": 2},
        {"id": "streamline", "label": "S", "system": "drag", "step": "run_drag_level_step"}
    ]});
    g.catalogue.parts = config::Value::from_json(&parts);
    g.config.set_num("run_gearbox_first_share", 0.1).unwrap();
    g.config.set_num("run_gearbox_step_shrink", 0.75).unwrap();
    let id = fitting::car_id(&g);
    let cfg = |parts: &[(&str, i64)]| {
        let parts: Vec<(String, i64)> = parts.iter().map(|(p, l)| (p.to_string(), *l)).collect();
        fitting::field(&g.catalogue, &g.authored, &g.config, &fitting::record(&id, &parts)).unwrap().cfg
    };
    let ratios = |c: &config::Config| c.get("gear_ratios").and_then(config::Value::as_list).unwrap().iter().filter_map(config::Value::as_f64).collect::<Vec<_>>();
    let (stock, close) = (ratios(&cfg(&[])), ratios(&cfg(&[("gearbox", 2)])));
    assert_eq!(close.len(), stock.len() + 1);
    let top = stock[stock.len() - 1];
    assert!((close[close.len() - 1] - top).abs() < 1e-9);
    assert!((top / close[0] - 0.1).abs() < 1e-9, "first gear tops out at its share of top speed");
    let steps: Vec<f64> = close.windows(2).map(|w| (w[0] / w[1]).ln()).collect();
    assert!(steps.windows(2).all(|s| (s[1] / s[0] - 0.75).abs() < 1e-9), "each gap is the same share of the one before: {steps:?}");
    let slick = cfg(&[("streamline", 2)]);
    assert!(slick.f64("drag_coefficient") < cfg(&[]).f64("drag_coefficient"));
    assert_eq!(slick.f64("final_drive"), cfg(&[]).f64("final_drive"));
    g.config.set_num("run_gearbox_first_share", 0.9).unwrap();
    let long = fitting::field(&g.catalogue, &g.authored, &g.config, &fitting::record(&id, &[("gearbox".into(), 2)])).unwrap().cfg;
    assert!((ratios(&long)[0] - stock[0]).abs() < 1e-9, "first gear never gets longer than stock");
}

fn set_field(row: &mut config::Value, key: &str, v: f64) {
    let config::Value::Map(fields) = row else { panic!("catalogue row is not a map") };
    fields.retain(|(k, _)| k != key);
    fields.push((key.into(), config::Value::Float(v)));
}

#[test]
fn an_engine_swap_rebuilds_the_body_with_the_new_weight_split() {
    let Some(mut g) = game() else { return };
    let engine_of = |g: &Game, i: usize| g.catalogue.cars[i].get("engine").and_then(config::Value::as_str).unwrap().to_string();
    let stock = engine_of(&g, 0);
    let Some(donor) = (1..g.catalogue.cars.len()).find(|&i| engine_of(&g, i) != stock) else { return };
    let (donor_id, donor_engine) = (g.catalogue.cars[donor].get("id").and_then(config::Value::as_str).unwrap().to_string(), engine_of(&g, donor));
    set_field(&mut g.catalogue.cars[0], "weight_front", 0.5);
    set_field(&mut g.catalogue.cars[0], "engine_pos", 0.9);
    for e in &mut g.catalogue.engines {
        let id = e.get("id").and_then(config::Value::as_str).unwrap_or("").to_string();
        set_field(e, "mass", if id == donor_engine { 400.0 } else { 100.0 });
    }
    drive(&mut g, &[]);
    g.body_layout = Some((fitting::car_id(&g), g.fitted.f64("weight_front")));
    let struck = physics::dents::Hit { at: gdcompat::Vec3::new(-0.9, 0.0, -1.6), push: gdcompat::Vec3::new(1.0, 0.0, 0.0) };
    let dcfg = g.car.dcfg.clone();
    g.car.damage.dent(struck, dcfg.impact_max_loss, &dcfg);
    let dents = g.car.damage.dents.clone();
    let body = g.car.id;
    g.profile.owned = fitting::with_part(&g.profile.owned, &fitting::swap_part(&donor_id), 1);
    fitting::apply(&mut g);
    assert_ne!(g.car.id, body);
    assert!(dents.any());
    assert_eq!(g.car.damage.dents.to_flat(), dents.to_flat(), "new parts don't knock the dents out");
    assert!(g.fitted.f64("weight_front") > 0.5);
    assert_eq!(g.body_layout.as_ref().map(|l| l.1), Some(g.fitted.f64("weight_front")));
    let stock_setup = g.catalogue.apply_car(&mut g.authored.clone(), &g.authored, 0);
    let stands = gdcompat::Transform3D { origin: gdcompat::Vec3::new(120.0, 0.8, -40.0), ..g.car.vehicle.transform };
    g.car.reset_to(&mut g.world, stands);
    g.swap_car(&stock_setup);
    assert_eq!(g.body_layout.as_ref().map(|l| l.1), Some(g.fitted.f64("weight_front")));
    let at = g.car.vehicle.transform.origin;
    assert!((at.x - 120.0).abs() < 0.01 && (at.z + 40.0).abs() < 0.01, "loading a car with another engine leaves it where the last one stood, not at {at:?}");
}

#[test]
fn the_wheel_force_scale_follows_the_car_as_fitted_not_the_one_the_level_loaded() {
    let Some(mut g) = game() else { return };
    let scale = game::input::wheel::fitted_grip_scale;
    g.fitted = g.config.clone();
    let heavy = g.fitted.f64("mass") * 2.0;
    let before = scale(&g);
    g.fitted.set_num("mass", heavy).unwrap();
    assert!(scale(&g) < before, "a car with more front grip gets a smaller multiplier: {} vs {before}", scale(&g));
}

#[test]
fn tuning_a_driven_car_changes_its_handling_and_is_kept_on_the_record() {
    let (Some(mut neutral), Some(mut g)) = (game(), game()) else { return };
    drive(&mut neutral, &[]);
    drive(&mut g, &[]);
    assert_eq!(fitting::tuning_of(&g.catalogue, &g.profile.owned), fitting::tuning_default_of(&g.catalogue, &g.profile.owned));
    let before = g.car.drivetrain.cfg.brake_bias_front;
    fitting::set_tuning(&mut g, "brake_bias", 1.0);
    assert!(g.car.drivetrain.cfg.brake_bias_front > before);
    g.config.set_num("tuning_brake_authority", 5.0).unwrap();
    for (slider, front_share) in [(1.0, 1.0), (-1.0, 0.0)] {
        fitting::set_tuning(&mut g, "brake_bias", slider);
        assert_eq!(g.car.drivetrain.cfg.brake_bias_front, front_share, "neither axle can get less than no brakes");
    }
    fitting::set_tuning(&mut g, "brake_bias", 1.0);
    assert_eq!(fitting::tuning_of(&g.catalogue, &g.profile.owned)[1], 1.0);
    fitting::set_tuning(&mut g, "brake_bias", 0.0);
    assert_eq!(g.car.drivetrain.cfg.brake_bias_front, neutral.car.drivetrain.cfg.brake_bias_front);
}

#[test]
fn the_brake_bias_never_changes_how_hard_the_pace_model_brakes_but_stronger_brakes_do() {
    let Some(mut g) = game() else { return };
    drive(&mut g, &[]);
    let braking = |g: &Game| game::world_systems::run::game::sim_fielded(&g.config, &g.fitted).brake_n;
    let untuned = braking(&g);
    for slider in [-1.0, 1.0] {
        fitting::set_tuning(&mut g, "brake_bias", slider);
        assert_eq!(braking(&g), untuned, "bias at {slider}");
    }
    let stronger = g.fitted.f64("brake_torque") * 2.0;
    g.fitted.set_num("brake_torque", stronger).unwrap();
    assert_eq!(braking(&g), untuned * 2.0);
}

#[test]
fn tuning_mid_stage_does_not_mend_the_car() {
    let Some(mut g) = game() else { return };
    drive(&mut g, &["t"]);
    let hurt = g.car.damage.max_hp * 0.4;
    g.car.damage.hp = hurt;
    g.car.damage.engine_temp = 90.0;
    let engine = &mut g.car.drivetrain.engine;
    engine.boost = 0.5;
    let grip = g.car.drivetrain.cfg.wheel_friction_slip_front;
    fitting::set_tuning(&mut g, "grip_balance", 0.2);
    assert!(g.car.drivetrain.cfg.wheel_friction_slip_front > grip, "the slider still reaches the car");
    assert_eq!((g.car.damage.hp, g.car.damage.engine_temp), (hurt, 90.0));
    let engine = &g.car.drivetrain.engine;
    assert_eq!(engine.boost, 0.5);
}

#[test]
fn tuning_is_clamped_and_unknown_axes_are_ignored() {
    let Some(mut g) = game() else { return };
    drive(&mut g, &[]);
    fitting::set_tuning(&mut g, "grip_balance", 5.0);
    assert_eq!(fitting::tuning_of(&g.catalogue, &g.profile.owned)[0], fitting::tune_reach("grip_balance").unwrap() as f32);
    let before = g.profile.owned.clone();
    fitting::set_tuning(&mut g, "engine_detune", 0.2);
    assert_eq!(g.profile.owned, before);
}

#[test]
fn a_saved_tuning_past_the_end_of_its_slider_drives_like_the_end_of_the_slider() {
    let Some(mut g) = game() else { return };
    drive(&mut g, &[]);
    let axes = ["grip_balance", "brake_bias", "aero_balance"];
    let handling = |g: &Game| {
        let c = &g.car.drivetrain.cfg;
        (c.wheel_friction_slip_front, c.wheel_friction_slip_rear, c.brake_bias_front, g.fitted.f64("downforce_front"), g.fitted.f64("downforce_rear"))
    };
    for side in [-1.0, 1.0] {
        for key in axes {
            g.profile.owned["tuning"][key] = json!(side * fitting::tune_reach(key).unwrap());
        }
        fitting::apply(&mut g);
        let at_the_end = handling(&g);
        for key in axes {
            g.profile.owned["tuning"][key] = json!(side * 5.0);
        }
        fitting::apply(&mut g);
        assert_eq!(handling(&g), at_the_end);
    }
}

#[test]
fn a_car_without_saved_tuning_starts_from_its_own_default_and_a_saved_value_wins() {
    let (Some(mut plain), Some(mut g)) = (game(), game()) else { return };
    let mut spec = g.catalogue.cars[0].to_json();
    spec["tuning"] = json!({"grip_balance": 0.125});
    g.catalogue.cars[0] = config::Value::from_json(&spec);
    drive(&mut plain, &[]);
    fitting::set_tuning(&mut plain, "grip_balance", 0.0);
    drive(&mut g, &[]);
    assert_eq!(fitting::tuning_default_of(&g.catalogue, &g.profile.owned), [0.125, 0.0, 0.0, 0.0]);
    assert_eq!(fitting::tuning_of(&g.catalogue, &g.profile.owned), [0.125, 0.0, 0.0, 0.0]);
    let front = |gm: &Game| gm.car.drivetrain.cfg.wheel_friction_slip_front;
    assert!(front(&g) > front(&plain), "a default towards oversteer gives the front more grip than neutral");
    fitting::set_tuning(&mut g, "grip_balance", 0.0);
    assert_eq!(fitting::tuning_of(&g.catalogue, &g.profile.owned)[0], 0.0);
    assert_eq!(front(&g), front(&plain));
}

#[test]
fn in_manual_mode_a_shift_press_changes_gear_and_in_automatic_it_does_not() {
    use game::tick::{MANUAL_GEARBOX_KEY, TICK_SHIFT_DOWN, TICK_SHIFT_UP};
    use game::TickInput;
    let Some(mut g) = game() else { return };
    drive(&mut g, &[]);
    let press = |bit: usize| TickInput::pack(&[0.0; 10], &[bit]);
    let idle = TickInput::pack(&[0.0; 10], &[]);
    g.tick(&press(TICK_SHIFT_UP));
    assert_eq!(g.car.drivetrain.engine.gear, 1, "automatic ignores the shift buttons");
    g.profile.set_setting(MANUAL_GEARBOX_KEY, true.into(), 0.0);
    g.tick(&idle);
    let start = g.car.drivetrain.engine.gear;
    g.tick(&press(TICK_SHIFT_UP));
    assert_eq!(g.car.drivetrain.engine.gear, start + 1);
    for _ in 0..60 {
        g.tick(&idle);
    }
    g.tick(&press(TICK_SHIFT_DOWN));
    assert_eq!(g.car.drivetrain.engine.gear, start);
}

#[test]
fn a_manual_gearbox_shifts_itself_while_the_car_is_driven_by_touch_which_has_no_shift_buttons() {
    let Some(mut g) = game() else { return };
    drive(&mut g, &[]);
    g.profile.set_setting(game::tick::MANUAL_GEARBOX_KEY, true.into(), 0.0);
    for touch in [true, false] {
        g.touch_driving = touch;
        g.tick(&game::TickInput::default());
        assert_eq!(g.car.drivetrain.engine.auto, touch);
    }
}

fn set_diffs(g: &mut Game, mode: i64, axle: Option<f64>, centre: Option<f64>) {
    let mut spec = g.catalogue.cars[0].to_json();
    spec["drive_mode"] = json!(mode);
    for (key, lock) in [("diff_lock_axle", axle), ("diff_lock_center", centre)] {
        spec.as_object_mut().unwrap().remove(key);
        if let Some(lock) = lock {
            spec[key] = json!(lock);
        }
    }
    g.catalogue.cars[0] = config::Value::from_json(&spec);
}

fn diff_locks(g: &Game) -> (f64, f64) {
    (g.car.drivetrain.cfg.diff_lock_axle, g.car.drivetrain.cfg.diff_lock_center)
}

#[test]
fn a_car_without_stock_diffs_is_open_and_the_gearbox_upgrade_locks_them_by_drivetrain() {
    for (mode, axle, centre) in [(0, "diff_lock_rwd", None), (2, "diff_lock_fwd", None), (1, "diff_lock_awd", Some("diff_lock_awd_centre"))] {
        let Some(mut g) = game() else { return };
        set_diffs(&mut g, mode, None, None);
        drive(&mut g, &[]);
        assert_eq!(diff_locks(&g), (0.0, 0.0), "mode {mode}");
        g.profile.owned = fitting::with_part(&g.profile.owned, "gearbox", 2);
        fitting::apply(&mut g);
        assert_eq!(diff_locks(&g), (g.config.f64(axle), centre.map_or(0.0, |k| g.config.f64(k))), "mode {mode}");
    }
}

#[test]
fn a_car_keeps_its_own_stock_diffs_and_the_gearbox_upgrade_only_ever_tightens_them() {
    for stock in [0.01, 0.99] {
        let Some(mut g) = game() else { return };
        set_diffs(&mut g, 1, Some(stock), Some(stock));
        drive(&mut g, &[]);
        assert_eq!(diff_locks(&g), (stock, stock));
        g.profile.owned = fitting::with_part(&g.profile.owned, "gearbox", 2);
        fitting::apply(&mut g);
        assert_eq!(diff_locks(&g), (stock.max(g.config.f64("diff_lock_awd")), stock.max(g.config.f64("diff_lock_awd_centre"))));
    }
}

#[test]
fn the_gearbox_card_promises_a_limited_slip_diff_only_to_a_car_without_one() {
    for (stock, says) in [(None, "limited-slip diff"), (Some(0.01), "tighter limited-slip diff")] {
        let Some(mut g) = game() else { return };
        set_diffs(&mut g, 0, stock, None);
        let id = fitting::car_id(&g);
        let line = fitting::change_line(&g.catalogue, &g.authored, &g.config, &fitting::record(&id, &[]), &fitting::record(&id, &[("gearbox".into(), 2)]));
        assert!(line.to_lowercase().split(", ").any(|part| part == says), "{line}");
    }
}

const NITROUS_HEATS: [f64; 3] = [12.0, 8.0, 5.0];

fn with_nitrous_heats(g: &mut game::Game) {
    g.config.set_num("run_nitrous_gain", 0.5).unwrap();
    g.config.set("run_nitrous_heat_c_per_s", config::Value::List(NITROUS_HEATS.map(config::Value::Float).to_vec())).unwrap();
}

#[test]
fn each_nitrous_pick_heats_the_engine_less_and_the_card_says_so() {
    let Some(mut g) = game() else { return };
    g.catalogue.parts = config::Value::from_json(&json!({"boosts": [{"id": "nitrous", "label": "Nitrous", "blurb": "B", "system": "nitrous", "max": 4}]}));
    with_nitrous_heats(&mut g);
    let id = fitting::car_id(&g);
    let at = |level: i64| fitting::record(&id, &[("nitrous".into(), level)]);
    let heat = |level: i64| fitting::field(&g.catalogue, &g.authored, &g.config, &at(level)).unwrap().cfg.f64("nitrous_heat_c_per_s");
    assert_eq!([2, 3, 4].map(heat), NITROUS_HEATS);
    let first = g.part_change("nitrous", &at(1), &at(2));
    assert!(first.starts_with('+') && first.ends_with(" hp, heats the engine"), "{first}");
    assert_eq!(g.part_change("nitrous", &at(2), &at(3)), "Less nitrous heat");
    assert_eq!(g.part_change("nitrous", &at(3), &at(2)), "More nitrous heat");
}

#[test]
fn an_engine_pick_says_which_of_its_power_figures_is_the_nitrous() {
    let Some(mut g) = game() else { return };
    g.catalogue.parts = config::Value::from_json(&json!({"boosts": [
        {"id": "nitrous", "label": "Nitrous", "system": "nitrous", "max": 4},
        {"id": "engine", "label": "Engine", "system": "power", "step": "run_engine_level_step"}
    ]}));
    with_nitrous_heats(&mut g);
    g.config.set_num("run_engine_level_step", 0.5).unwrap();
    let id = fitting::car_id(&g);
    let at = |engine: i64| fitting::record(&id, &[("nitrous".into(), 2), ("engine".into(), engine)]);
    let line = g.part_change("engine", &at(1), &at(2));
    let (engine, burst) = line.split_once(", ").unwrap();
    assert!(engine.ends_with(" hp") && burst.ends_with(" hp on nitrous"), "{line}");
}

fn font() -> Option<ui::FontMetrics> {
    let bytes = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn")?;
    Some(ui::FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap())
}

#[test]
fn a_nitrous_change_keeps_every_piece_on_the_narrowest_roomy_card() {
    let (Some(font), Some(mut g)) = (font(), game()) else { return };
    g.catalogue.parts = config::Value::from_json(&json!({"boosts": [{"id": "nitrous", "label": "Nitrous", "blurb": "B", "system": "nitrous", "max": 4}]}));
    with_nitrous_heats(&mut g);
    let id = fitting::car_id(&g);
    let at = |level: i64| fitting::record(&id, &[("nitrous".into(), level)]);
    const ICON_W: f32 = 40.0;
    for (from, to) in [(1, 2), (2, 3)] {
        let text = g.part_change("nitrous", &at(from), &at(to));
        for panel in [290.0_f32, 360.0] {
            let width = panel - 2.0 * ui::theme::PANEL_PAD as f32 - ICON_W - ui::theme::GAP as f32;
            assert_eq!(game::pages::ready::fit_change(&text, width, &font), text, "{text} at a {width} px card");
        }
    }
}

#[test]
fn the_torque_split_tuning_moves_an_all_wheel_drive_cars_centre_split_and_leaves_other_cars_alone() {
    for (mode, moves) in [(1, true), (0, false)] {
        let Some(mut g) = game() else { return };
        drive(&mut g, &[]);
        let mut spec = g.catalogue.cars[0].to_json();
        spec["drive_mode"] = json!(mode);
        g.catalogue.cars[0] = config::Value::from_json(&spec);
        fitting::apply(&mut g);
        let before = g.car.drivetrain.cfg.diff_center_split_front;
        fitting::set_tuning(&mut g, "torque_split", 0.2);
        assert_eq!(g.car.drivetrain.cfg.diff_center_split_front, before, "locked without the gearbox upgrade");
        g.profile.owned = fitting::with_part(&g.profile.owned, "gearbox", 2);
        fitting::set_tuning(&mut g, "torque_split", 0.0);
        let before = g.car.drivetrain.cfg.diff_center_split_front;
        if moves {
            assert_eq!(before, g.config.f64("diff_center_split_front"), "an upgraded AWD car starts from the upgraded split");
        }
        fitting::set_tuning(&mut g, "torque_split", 0.2);
        let after = g.car.drivetrain.cfg.diff_center_split_front;
        if moves {
            assert!((after - (before + 0.2)).abs() < 1e-9, "split {before} -> {after}");
        } else {
            assert_eq!(after, before);
        }
    }
}

fn with_rows(g: &mut Game, rows: serde_json::Value) {
    g.catalogue.parts = config::Value::from_json(&json!({"boosts": rows, "kits": [{"mode": 0, "mass_kg": 0}, {"mode": 1, "mass_kg": 0}]}));
}

#[test]
fn the_shop_names_a_part_by_its_shop_label_while_a_run_keeps_the_card_label() {
    let Some(mut g) = game() else { return };
    with_rows(&mut g, json!([
        {"id": "tyres", "label": "Tyres", "blurb": "More grip.", "shop_label": "Rally tyres", "shop_blurb": "Stickier rubber.", "system": "grip", "step": "run_tyre_level_step"},
        {"id": "brakes", "label": "Brakes", "blurb": "Stronger braking.", "system": "brake", "step": "run_brake_level_step"}
    ]));
    assert_eq!(fitting::part_label(&g.catalogue, "tyres"), ("Tyres".to_string(), "More grip.".to_string()));
    assert_eq!(fitting::shop_label(&g.catalogue, "tyres"), ("Rally tyres".to_string(), "Stickier rubber.".to_string()));
    assert_eq!(fitting::shop_label(&g.catalogue, "brakes"), ("Brakes".to_string(), "Stronger braking.".to_string()), "no shop name falls back to the card's");
}

#[test]
fn parts_are_grouped_by_category_and_strays_go_last() {
    let Some(mut g) = game() else { return };
    with_rows(&mut g, json!([
        {"id": "a", "category": "Body"},
        {"id": "b"},
        {"id": "c", "category": "Engine"},
        {"id": "d", "category": "Body"}
    ]));
    let ids = ["a", "b", "c", "d"].map(String::from);
    let groups: Vec<_> = fitting::groups(&g.catalogue, &ids).into_iter().map(|g| (g.name, g.parts.join(" "))).collect();
    assert_eq!(groups, [("Engine", "c"), ("Body", "a d"), ("Other", "b")].map(|(n, p)| (n.to_string(), p.to_string())));
}

#[test]
fn the_garage_opens_a_group_to_show_its_parts_and_back_returns_to_that_group() {
    use game::world_systems::run::game::Screen;
    let Some(mut g) = swap_game() else { return };
    g.systems.parts_car = "own".into();
    g.systems.run_screen = Screen::Parts;
    let top = g.run_page().unwrap();
    assert!(top.entries.iter().all(|e| e.key.starts_with("group:")), "only groups at first");
    let last = top.entries.last().unwrap().key.clone();
    g.run_key(&last);
    let inside = g.run_page().unwrap();
    assert!(!inside.entries.is_empty() && inside.entries.iter().all(|e| e.key.starts_with("part:")));
    assert_ne!(inside.id, top.id, "a new page, so focus starts afresh");
    g.run_key("back");
    let page = g.run_page().unwrap();
    assert_eq!((g.systems.run_screen, page.entries[page.selected].key.as_str()), (Screen::Parts, last.as_str()));
    g.run_key("back");
    assert_ne!(g.systems.run_screen, Screen::Parts);
}

#[test]
fn a_system_not_sold_is_still_levelled_in_a_run_but_is_not_in_the_garage() {
    let Some(mut g) = game() else { return };
    with_rows(&mut g, json!([
        {"id": "eng", "label": "Engine", "system": "power", "step": "run_engine_level_step", "sold": false},
        {"id": "tyres", "label": "Tyres", "system": "grip", "step": "run_tyre_level_step"}
    ]));
    let id = fitting::car_id(&g);
    assert!(fitting::systems(&g.catalogue).contains(&"eng".to_string()), "still levelled in a run");
    let items = fitting::shop_items(&g.catalogue, &id);
    assert!(!items.contains(&"eng".to_string()) && items.contains(&"tyres".to_string()));
    g.profile.money = i64::MAX / 4;
    g.profile.cars = vec![json!(id)];
    assert!(!g.buy_part(&id, "eng"), "it cannot be bought");
    assert!(g.buy_part(&id, "tyres"));
}

fn parts_confirm_body(g: &mut Game, id: &str, part: &str) -> String {
    use game::world_systems::run::game::Screen;
    g.systems.parts_car = id.to_string();
    g.systems.run_screen = Screen::Parts;
    g.run_key(&format!("part:{part}"));
    g.run_page().unwrap().confirm.unwrap().body
}

#[test]
fn the_buy_confirm_warns_when_the_part_will_not_be_fitted() {
    let Some(mut g) = game() else { return };
    let id = fitting::car_id(&g);
    g.profile.cars.push(json!(id));
    fitting::switch_to(&mut g, &id);
    g.profile.money = 1_000_000;
    let free = parts_confirm_body(&mut g, &id, "eng");
    assert!(!free.contains("No free slot"), "a car with a free slot says nothing: {free}");
    for p in ["gearbox", "t", "lw"] {
        assert!(g.buy_part(&id, p), "{p}");
    }
    let full = parts_confirm_body(&mut g, &id, "eng");
    assert!(full.contains("No free slot"), "a full car warns the part stays unfitted: {full}");
}

#[test]
fn the_buy_popup_keeps_the_capitals_of_awd_rwd_and_fwd() {
    let Some(mut g) = game() else { return };
    let id = fitting::car_id(&g);
    g.profile.cars = vec![json!(id)];
    g.profile.money = 1_000_000;
    fitting::switch_to(&mut g, &id);
    let kits: Vec<String> = fitting::shop_parts(&g.catalogue, &id).into_iter().filter(|p| fitting::kit_mode(p).is_some()).collect();
    assert!(!kits.is_empty());
    for kit in &kits {
        let drive = fitting::drive_text(fitting::kit_mode(kit).unwrap());
        parts_confirm_body(&mut g, &id, kit);
        assert_eq!(g.run_page().unwrap().confirm.unwrap().title, format!("Buy {drive} conversion?"));
        g.run_key("run:cancel");
    }
    parts_confirm_body(&mut g, &id, "eng");
    assert_eq!(g.run_page().unwrap().confirm.unwrap().title, "Buy engine?");
}

const SWAP_CARS: [&str; 4] = ["own", "twin", "big", "blown"];

fn swap_game() -> Option<Game> {
    let mut g = game()?;
    let (car, engine) = (g.catalogue.cars[0].clone(), g.catalogue.engines[0].clone());
    let named = |row: &config::Value, fields: &[(&str, config::Value)]| {
        let config::Value::Map(mut m) = row.clone() else { panic!("catalogue row is not a map") };
        for (k, v) in fields {
            m.retain(|(have, _)| have != k);
            m.push((k.to_string(), v.clone()));
        }
        config::Value::Map(m)
    };
    let text = |s: &str| config::Value::Str(s.into());
    let num = config::Value::Float;
    let engines = [("small", 100.0, false), ("large", 400.0, false), ("turboed", 150.0, true)];
    g.catalogue.engines = engines.iter().map(|(id, torque, turbo)| named(&engine, &[("id", text(id)), ("name", text(&format!("The {id}"))), ("peak_torque", num(*torque)), ("mass", num(*torque)), ("turbo_enabled", config::Value::Bool(*turbo)), ("turbo_boost_gain", num(if *turbo { 0.5 } else { 0.0 })), ("supercharger_enabled", config::Value::Bool(false))])).collect();
    g.catalogue.cars = SWAP_CARS.iter().zip(["small", "small", "large", "turboed"]).map(|(id, e)| named(&car, &[("id", text(id)), ("name", text(&format!("Car {id}"))), ("engine", text(e)), ("mass", num(1000.0))])).collect();
    let config::Value::Map(mut parts) = g.catalogue.parts.clone() else { panic!("parts is not a map") };
    parts.push(("swap".into(), config::Value::from_json(&json!({"label": "Engine swap", "blurb": "Another car's engine.", "icon": "engine_swap"}))));
    g.catalogue.parts = config::Value::Map(parts);
    let _ = g.config.set("level_car_id", text("own"));
    g.profile.cars = SWAP_CARS.iter().map(|c| json!(c)).collect();
    g.profile.money = 1_000_000;
    fitting::switch_to(&mut g, "own");
    Some(g)
}

fn fielded(g: &Game, owned: &serde_json::Value) -> fitting::Fielded {
    fitting::field(&g.catalogue, &g.authored, &g.config, owned).unwrap()
}

#[test]
fn a_swapped_engine_is_a_part_that_changes_power_and_weight_and_takes_other_parts_on_top() {
    let Some(g) = swap_game() else { return };
    let with = |parts: &[&str]| fielded(&g, &fitting::record("own", &parts.iter().map(|p| (p.to_string(), 1)).collect::<Vec<_>>()));
    let (stock, big) = (with(&[]), with(&["swap:big"]));
    assert_eq!((stock.engine.as_str(), big.engine.as_str()), ("small", "large"));
    assert!(fitting::power_w(&big.cfg) > fitting::power_w(&stock.cfg) && big.cfg.f64("mass") > stock.cfg.f64("mass"));
    assert_eq!(big.drive_mode, stock.drive_mode, "the driven wheels stay the car's own");
    assert!(fitting::power_w(&with(&["swap:big", "t"]).cfg) > fitting::power_w(&big.cfg), "a bought turbo boosts the swapped engine");
    assert!(fitting::power_w(&with(&["t", "swap:blown"]).cfg) > fitting::power_w(&with(&["swap:blown"]).cfg), "and adds to a factory one, in any order");
    assert_eq!(with(&["swap:nobody"]).engine, "small", "an unknown donor leaves the car's own engine");
    let two = fitting::with_part(&fitting::record("own", &[("swap:big".into(), 1)]), "swap:blown", 1);
    assert_eq!(two["parts"].as_array().unwrap().len(), 1, "one engine at a time");
    assert_eq!(fielded(&g, &two).engine, "turboed");
}

#[test]
fn only_the_gearbox_upgrade_promises_near_instant_shifts_and_a_swap_says_which_way_its_gearbox_goes() {
    let Some(mut g) = swap_game() else { return };
    let quick = g.config.f64("run_gearbox_shift_s");
    for (engine, times) in g.catalogue.engines.iter_mut().zip([20.0, 10.0, 30.0]) {
        set_field(engine, "shift_time", quick * times);
    }
    let shifts = |from: &[(&str, i64)], to: &[(&str, i64)]| {
        let car = |parts: &[(&str, i64)]| fitting::record("own", &parts.iter().map(|(p, l)| (p.to_string(), *l)).collect::<Vec<_>>());
        let line = fitting::change_line(&g.catalogue, &g.authored, &g.config, &car(from), &car(to)).to_lowercase();
        line.split(", ").find(|part| part.ends_with("shifts")).map(String::from)
    };
    assert_eq!(shifts(&[], &[("swap:big", 1)]).as_deref(), Some("quicker shifts"));
    assert_eq!(shifts(&[], &[("swap:blown", 1)]).as_deref(), Some("slower shifts"));
    assert_eq!(shifts(&[], &[("gearbox", 2)]).as_deref(), Some("near-instant shifts"));
    assert_eq!(shifts(&[("gearbox", 2)], &[("gearbox", 2), ("swap:blown", 1)]), None, "the upgrade shifts as fast on any engine");
}

#[test]
fn each_engine_is_bought_once_and_then_changed_for_free() {
    let Some(mut g) = swap_game() else { return };
    assert_eq!(g.swap_donors("own"), ["big", "blown"], "a car with the same engine is no donor");
    assert!(!g.fit_engine("own", "big"), "not before it is bought");
    assert!(!g.buy_part("own", "swap") && !g.buy_part("own", "swap:twin") && !g.buy_part("own", "swap:nobody"), "only another engine from your cars is sold");
    let (money, price) = (g.profile.money, g.part_price("own", "swap:big"));
    assert!(g.buy_part("own", "swap:big") && !g.buy_part("own", "swap:big"));
    assert_eq!(g.profile.money, money - price);
    assert_eq!(g.fitted_parts("own"), ["swap:big"], "bought engines go straight in");
    assert!(!g.fit_engine("own", "blown"), "the other engine has its own price");
    assert!(g.buy_part("own", "swap:blown"));
    let paid = g.profile.money;
    assert!(g.fit_engine("own", "big") && g.fit_engine("own", "blown"));
    assert_eq!(g.fitted_parts("own"), ["swap:blown"]);
    assert_eq!(fielded(&g, &g.run_record("own")).engine, "turboed", "a run gets the engine");
    assert_eq!(fielded(&g, &g.run_record("blown")).engine, "turboed", "the donor keeps its engine");
    assert!(!g.fit_engine("own", "twin") && !g.fit_engine("own", "nobody"));
    g.profile.cars.retain(|c| c != "big");
    assert!(!g.fit_engine("own", "big"), "only a car you own gives its engine");
    assert!(g.fit_engine("own", "own") && g.fitted_parts("own").is_empty(), "its own engine frees the slot");
    assert_eq!(g.profile.money, paid);
}

#[test]
fn an_engine_swap_takes_one_of_the_shared_slots() {
    let Some(mut g) = swap_game() else { return };
    for p in ["t", "lw", "gearbox", "swap:big"] {
        assert!(g.buy_part("own", p), "{p}");
    }
    assert_eq!(g.fitted_parts("own").len(), g.part_slots());
    assert!(!g.fitted_parts("own").contains(&"swap:big".to_string()) && !g.fit_engine("own", "big"), "no free slot");
    assert!(g.toggle_part("own", "t") && g.fit_engine("own", "big"));
    assert!(!g.toggle_part("own", "t"), "the engine fills the slot");
    assert!(g.buy_part("own", "swap:blown") && g.fit_engine("own", "blown"), "changing engine needs no spare slot");
    assert_eq!(g.fitted_parts("own").len(), g.part_slots());
}

fn open_parts(g: &mut Game) {
    use game::world_systems::run::game::Screen;
    g.systems.parts_car = "own".into();
    g.systems.run_screen = Screen::Parts;
    let ids = fitting::shop_items(&g.catalogue, "own");
    let group = fitting::groups(&g.catalogue, &ids).into_iter().find(|g| g.parts.iter().any(|p| p == "swap")).unwrap();
    g.run_key(&format!("group:{}", group.name));
}

fn swap_card(g: &Game) -> game::pages::common::Entry {
    g.run_page().unwrap().entries.into_iter().find(|e| e.key == "part:swap").unwrap()
}

#[test]
fn the_engine_swap_row_opens_a_list_of_engines_each_with_its_own_price() {
    use game::world_systems::run::game::Screen;
    let Some(mut g) = swap_game() else { return };
    open_parts(&mut g);
    g.run_key("part:swap");
    assert_eq!(g.systems.run_screen, Screen::Engines);
    assert!(g.run_page().unwrap().confirm.is_none(), "choosing is free");
    let page = g.run_page().unwrap();
    assert!(page.list);
    let mut donors = ["big", "blown"];
    donors.sort_by_key(|id| (g.part_price("own", &fitting::swap_part(id)), g.perf_of(&fitting::record(id, &[])), id.to_string()));
    let keys: Vec<_> = page.entries.iter().map(|e| e.key.clone()).collect();
    assert_eq!(keys, ["own", donors[0], donors[1]].map(|d| format!("engine:{d}")), "cheapest first");
    assert_eq!((page.entries[0].title.as_str(), page.entries[0].extra.as_str(), page.selected), ("The small", "Fitted", 0));
    let big = |g: &Game| g.run_page().unwrap().entries.into_iter().find(|e| e.key == "engine:big").unwrap();
    let row = big(&g);
    assert_eq!((row.title.as_str(), row.desc.as_str()), ("The large", "From the Car big"));
    assert_eq!(row.extra, ui::number::money(g.part_price("own", "swap:big")));
    assert!(row.perf.starts_with("PI "));
    g.run_key("engine:big");
    assert!(g.run_page().unwrap().confirm.is_some());
    g.run_key("run:cancel");
    let page = g.run_page().unwrap();
    assert!(page.confirm.is_none());
    assert_eq!(page.entries[page.selected].key, "engine:big", "focus stays on the row");
    assert!(g.fitted_parts("own").is_empty());
    g.run_key("engine:big");
    g.run_key("run:buy");
    assert_eq!((g.systems.run_screen, g.fitted_parts("own")), (Screen::Parts, vec!["swap:big".to_string()]));
    let parts = g.run_page().unwrap();
    assert_eq!(parts.entries[parts.selected].key, "part:swap", "focus returns to the swap row");
    assert_eq!((parts.slots[0].title.as_str(), swap_card(&g).extra.as_str()), ("The large", "Fitted"));
    g.run_key("part:swap");
    let money = g.profile.money;
    g.run_key("engine:own");
    assert!(g.fitted_parts("own").is_empty());
    g.run_key("part:swap");
    assert_eq!(big(&g).extra, "Owned");
    g.run_key("engine:big");
    assert_eq!((g.fitted_parts("own"), g.profile.money), (vec!["swap:big".to_string()], money), "switching back is free");
    g.run_key("part:swap");
    g.run_key("back");
    assert_eq!(g.systems.run_screen, Screen::Parts);
}

#[test]
fn cars_sharing_an_engine_give_one_row_and_one_purchase() {
    let Some(mut g) = swap_game() else { return };
    let small = g.catalogue.cars[0].clone();
    let config::Value::Map(mut m) = g.catalogue.cars[2].clone() else { panic!("car row is not a map") };
    m.retain(|(k, _)| k != "id");
    m.push(("id".into(), config::Value::Str("big2".into())));
    g.catalogue.cars.push(config::Value::Map(m));
    assert_ne!(small, g.catalogue.cars[4]);
    g.profile.cars.push(json!("big2"));
    open_parts(&mut g);
    g.run_key("part:swap");
    assert_eq!(g.run_page().unwrap().entries.len(), 3);
    assert!(g.buy_part("own", "swap:big2"));
    assert!(!g.buy_part("own", "swap:big"), "the same engine is already paid for");
    assert!(g.fit_engine("own", "own") && g.fit_engine("own", "big"));
}

#[test]
fn engines_from_cars_you_dont_have_are_listed_but_disabled() {
    use game::world_systems::run::game::Screen;
    let Some(mut g) = swap_game() else { return };
    g.profile.cars = vec![json!("own"), json!("big")];
    open_parts(&mut g);
    g.run_key("part:swap");
    let rows = g.run_page().unwrap().entries;
    assert_eq!(rows.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["engine:own", "engine:big", "engine:blown"], "locked engines come last, though this one is cheaper");
    assert!(!g.run_page().unwrap().header.iter().any(|h| h.contains('\u{a3}')), "the money badge already says it");
    let locked = rows.iter().find(|e| e.key == "engine:blown").unwrap();
    assert!(locked.greyed && locked.extra == "Locked");
    assert_eq!((locked.title.as_str(), locked.desc.as_str()), ("The turboed", "From the Car blown"));
    g.run_key("engine:blown");
    assert!(g.run_page().unwrap().confirm.is_none() && !g.buy_part("own", "swap:blown"));
    g.profile.cars = vec![json!("own")];
    g.run_key("back");
    assert!(!swap_card(&g).greyed, "the list can be browsed with no other car");
    g.run_key("part:swap");
    assert_eq!(g.systems.run_screen, Screen::Engines);
}

#[test]
fn a_bought_engine_stays_unfitted_with_no_free_slot() {
    use game::world_systems::run::game::Screen;
    let Some(mut g) = swap_game() else { return };
    for p in ["t", "lw", "gearbox"] {
        assert!(g.buy_part("own", p), "{p}");
    }
    open_parts(&mut g);
    g.run_key("part:swap");
    g.run_key("engine:big");
    g.run_key("run:buy");
    assert_eq!(g.systems.run_screen, Screen::Engines);
    let page = g.run_page().unwrap();
    let row = page.entries.iter().find(|e| e.key == "engine:big").unwrap();
    assert!(row.greyed && row.extra == "Owned, no free slot");
}

#[test]
fn an_old_saves_one_off_swap_becomes_the_engine_it_had_fitted_or_is_refunded() {
    let store = Rc::new(MemStore::default());
    let persist = || Persist::new(store.clone(), Rc::new(Offline), CloudConfig::new(false, "linux", false));
    let mut old = game().unwrap();
    let mut p = persist();
    p.start(&mut old, "");
    let ids = old.catalogue_ids();
    let donor = old.swap_donors(&ids[0])[..].first().cloned();
    old.profile.cars = ids.iter().map(|id| json!(id)).collect();
    let donor = donor.unwrap_or_else(|| old.swap_donors(&ids[0])[0].clone());
    let fitted = fitting::swap_part(&donor);
    old.profile.set_setting("garage", json!({ ids[0].as_str(): {"bought": ["swap"], "fitted": [fitted]}, ids[1].as_str(): {"bought": ["swap"], "fitted": []} }), 0.0);
    let before = old.profile.money;
    p.flush(&mut old, 10.0);
    let mut g = game().unwrap();
    let mut p = persist();
    p.start(&mut g, "");
    assert_eq!(g.bought_parts(&ids[0]), [fitted.clone()]);
    assert_eq!(g.fitted_parts(&ids[0]), [fitted]);
    assert!(g.bought_parts(&ids[1]).is_empty());
    assert!(g.profile.money > before);
}

#[test]
fn a_part_costs_its_gain_over_the_stock_car_scaled_by_the_cars_stock_pi() {
    let mut g = game().unwrap();
    with_rows(&mut g, json!([
        {"id": "eng", "label": "Engine", "system": "power", "step": "run_engine_level_step"},
        {"id": "armour", "label": "Armour", "system": "hp"},
        {"id": "valued", "label": "Valued", "system": "hp", "price_pi": 40}
    ]));
    for (k, v) in [("run_part_price_per_pi", 5000.0), ("run_part_min_pi", 1.0), ("run_money_pi_reference", 1000.0), ("run_money_pi_doubling", 500.0), ("run_engine_level_step", 0.5), ("perf_ref_time_s", 40.0), ("perf_ref_pi", 500.0), ("perf_exponent", 1.0)] {
        g.config.set(k, config::Value::Float(v)).unwrap();
    }
    let id = fitting::car_id(&g);
    let pi = |parts: &[(String, i64)]| g.perf_of(&fitting::record(&id, parts)).unwrap();
    let gain = pi(&[("eng".into(), 2)]) - pi(&[]);
    assert!(gain > 1, "the engine upgrade is worth something");
    let per_point = 5000.0 * ((pi(&[]) as f64 - 1000.0) / 500.0).exp2();
    assert!(per_point < 5000.0, "a car below the reference pays less than the base");
    let near = |part: &str, points: f64| {
        let price = g.part_price(&id, part);
        price.to_string().chars().skip(3).all(|c| c == '0') && (price as f64 - points * per_point).abs() <= points * per_point * 0.005 + 0.5
    };
    assert!(near("eng", gain as f64));
    assert!(near("armour", 1.0), "a part the score can't see still costs the least gain");
    assert!(near("valued", 40.0), "a part can name the points it is priced at");
    let others = |g: &Game| [g.part_price(&id, "armour"), g.part_price(&id, "valued"), g.part_price(&id, "eng")];
    let before = others(&g);
    g.profile.cars = vec![json!(id)];
    g.profile.money = i64::MAX / 4;
    g.systems.parts_car = id.clone();
    g.systems.run_screen = Screen::Parts;
    let group = fitting::groups(&g.catalogue, &fitting::shop_items(&g.catalogue, &id)).into_iter().find(|group| group.parts.iter().any(|p| p == "eng")).unwrap().name;
    g.run_key(&format!("group:{group}"));
    let shown = g.run_page().unwrap().entries.into_iter().find(|e| e.key == "part:eng").unwrap().extra;
    let money = g.profile.money;
    g.run_key("part:eng");
    g.run_key("run:buy");
    assert_eq!(shown, ui::number::money(money - g.profile.money), "the charge is the shown price");
    assert_eq!(others(&g), before, "what is fitted doesn't move a price");
    for (per_pi, price) in [(5000.0 * 777.0 / per_point, 777), (0.0, 1)] {
        g.config.set("run_part_price_per_pi", config::Value::Float(per_pi)).unwrap();
        assert_eq!(g.part_price(&id, "armour"), price);
    }
}

#[test]
fn an_engine_costs_more_the_faster_the_car_it_comes_from_whatever_takes_it() {
    let mut g = swap_game().unwrap();
    for (k, v) in [("perf_ref_time_s", 40.0), ("perf_ref_pi", 500.0), ("perf_exponent", 1.0), ("run_swap_price", 5000.0), ("run_money_pi_reference", 500.0), ("run_money_pi_doubling", 300.0)] {
        g.config.set(k, config::Value::Float(v)).unwrap();
    }
    for donor in ["big", "blown"] {
        let stock = g.perf_of(&fitting::record(donor, &[])).unwrap() as f64;
        let want = 5000.0 * ((stock - 500.0) / 300.0).exp2();
        let price = g.part_price("own", &fitting::swap_part(donor));
        assert!((price as f64 - want).abs() <= want * 0.005 + 0.5, "{donor}: {price} {want}");
        assert_eq!(g.part_price("big", &fitting::swap_part(donor)), price, "the car it goes into doesn't matter");
    }
}

#[test]
fn a_part_the_garage_stopped_selling_is_taken_off_and_refunded_when_the_save_loads() {
    let rows = |sold: bool| json!([
        {"id": "eng", "label": "Engine", "system": "power", "step": "run_engine_level_step", "sold": sold},
        {"id": "tyres", "label": "Tyres", "system": "grip", "step": "run_tyre_level_step"}
    ]);
    let store = Rc::new(MemStore::default());
    let persist = || Persist::new(store.clone(), Rc::new(Offline), CloudConfig::new(false, "linux", false));
    let mut old = game().unwrap();
    with_rows(&mut old, rows(true));
    let mut p = persist();
    p.start(&mut old, "");
    let id = fitting::car_id(&old);
    old.profile.cars = vec![json!(id)];
    old.profile.money = 1_000_000;
    let price = old.part_price(&id, "eng");
    assert!(price > 0 && old.buy_part(&id, "eng") && old.buy_part(&id, "tyres"));
    let mut garage = old.profile.get_setting("garage").unwrap().clone();
    garage[&id]["bought"].as_array_mut().unwrap().push(json!("from_a_newer_build"));
    old.profile.set_setting("garage", garage, 0.0);
    let before = old.profile.money;
    p.flush(&mut old, 10.0);
    for load in ["the first load refunds", "a second load has nothing left to refund"] {
        let mut g = game().unwrap();
        with_rows(&mut g, rows(false));
        let mut p = persist();
        p.start(&mut g, "");
        assert_eq!(g.profile.money, before + price, "{load}");
        assert_eq!(g.fitted_parts(&id), ["tyres"], "{load}");
        assert_eq!(g.bought_parts(&id), ["tyres", "from_a_newer_build"], "only a part known to be off sale goes");
        p.frame(&mut g, 20.0);
        p.frame(&mut g, 40.0);
    }
}

#[test]
fn a_plain_part_can_be_off_sale_too() {
    let mut g = game().unwrap();
    with_rows(&mut g, json!([
        {"id": "gone", "label": "Gone", "levelled": {"mass_saved": "run_boost_mass_saved"}, "sold": false},
        {"id": "kept", "label": "Kept", "levelled": {"mass_saved": "run_boost_mass_saved"}}
    ]));
    let id = fitting::car_id(&g);
    for list in [fitting::shop_parts(&g.catalogue, &id), fitting::shop_items(&g.catalogue, &id)] {
        assert!(!list.contains(&"gone".to_string()) && list.contains(&"kept".to_string()), "{list:?}");
    }
}

#[test]
fn downforce_on_either_axle_is_enough_to_have_some_to_balance() {
    let mut bare = config::Config::defaults();
    for k in ["downforce_front", "downforce_rear"] {
        bare.set_num(k, 0.0).unwrap();
    }
    assert!(!fitting::makes_downforce(&bare));
    bare.set_num("downforce_rear", 0.5).unwrap();
    assert!(fitting::makes_downforce(&bare));
}
