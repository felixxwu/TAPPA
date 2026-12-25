//! Progress survives a restart through the profile file, and a save written by the Godot version is picked up.

use game::cloud::net::{Poller, Raw, Req, Transport};
use game::cloud::codec::Config;
use game::persist::Persist;
use game::save::{MemStore, Store};
use game::{Game, LevelFiles, Spawn};
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::{car::Car, Shape};
use serde_json::{json, Value};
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
    Some(Game::new(gw, car))
}

fn level_game() -> Option<Game> {
    use assets::testing::repo_file as read;
    let (bake, level, buildings) = (read("tools/levels/hafren_5km.bake.bin")?, read("tools/levels/hafren_5km.json")?, read("tools/levels/hafren_5km.buildings.bin")?);
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0);
    let spawn = Spawn { pos: [0.0, 5.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0] };
    Some(Game::load(&LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &car, spawn, 1).unwrap())
}

fn persist(store: &Rc<MemStore>) -> Persist {
    Persist::new(store.clone(), Rc::new(Offline), Config::new(false, "linux", false))
}

#[test]
fn money_and_cars_come_back_after_a_restart() {
    let (Some(mut a), Some(mut b)) = (game(), game()) else { return };
    let store = Rc::new(MemStore::default());
    let mut p = persist(&store);
    p.start(&mut a, "");
    a.profile.money = 321;
    a.profile.cars.push(json!("car_x"));
    p.frame(&mut a, 10.0);
    p.frame(&mut a, 12.0);

    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    assert_eq!(saved["settings"]["level_money"], 321);

    persist(&store).start(&mut b, "");
    assert_eq!(b.profile.money, 321);
    assert!(b.profile.cars.contains(&json!("car_x")));
}

#[test]
fn a_save_without_progress_keeps_the_games_own_starting_state() {
    let Some(mut g) = game() else { return };
    g.profile.money = 77;
    let store = Rc::new(MemStore::default());
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": {"fps": 30}, "future_key": 1}).to_string()).unwrap();
    let mut p = persist(&store);
    p.start(&mut g, "");
    p.frame(&mut g, 5.0);
    assert_eq!(g.profile.money, 77);
    p.flush(&mut g, 6.0);
    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    assert_eq!(saved["future_key"], 1);
    assert_eq!(saved["settings"]["fps"], 30);
}

fn stand(g: &Game) -> (f32, f32, f32) {
    let t = &g.car.vehicle.transform;
    let z = t.basis.column(2);
    (t.origin.x, t.origin.z, z.x.atan2(z.z))
}

#[test]
fn the_selected_car_comes_back_after_a_restart() {
    let Some(mut a) = game() else { return };
    let store = Rc::new(MemStore::default());
    let mut p = persist(&store);
    p.start(&mut a, "");
    a.config.set("level_car_id", config::Value::Str("car_x".into())).unwrap();
    p.frame(&mut a, 10.0);
    p.flush(&mut a, 12.0);

    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    assert_eq!(saved["settings"]["level_car"]["model_id"], "car_x");
    assert!(saved["settings"].get("level_pose").is_none(), "the parked spot is no longer saved");
    assert_eq!(persist(&store).saved_car().as_deref(), Some("car_x"));
}

#[test]
fn a_car_named_at_launch_is_driven_instead_of_the_saved_one() {
    let cars = config::Catalogue::authored().cars;
    let id = |i: usize| cars[i].get("id").and_then(config::Value::as_str).unwrap().to_string();
    let (saved, named) = (id(0), id(1));
    let store = Rc::new(MemStore::default());
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": {"level_car": {"model_id": saved}}}).to_string()).unwrap();
    for (asked, driven) in [(None, &saved), (Some(named.as_str()), &named)] {
        let mut g = game().unwrap();
        persist(&store).start_in(&mut g, "", asked);
        assert_eq!(&game::fitting::car_id(&g), driven);
        assert_eq!(g.profile.owned["model_id"], **driven);
    }
}

#[test]
fn an_old_save_with_a_parked_spot_still_loads_and_the_spot_is_ignored() {
    let spots = [json!({"level": "res://tools/levels/hafren_5km.json", "x": 60.0, "z": -40.0, "yaw": 1.2}), json!("junk")];
    for spot in spots {
        let mut g = game().unwrap();
        let spawn = stand(&g);
        let store = Rc::new(MemStore::default());
        store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": {"level_money": 321, "level_pose": spot}}).to_string()).unwrap();
        persist(&store).start(&mut g, "");
        g.run_menu_boot();
        assert_eq!(g.profile.money, 321);
        assert_eq!(stand(&g), spawn);
    }
}

#[test]
fn a_free_roam_spot_from_another_level_leaves_the_car_where_it_stands() {
    let mut g = game().unwrap();
    let spawn = stand(&g);
    let model = game::fitting::car_id(&g);
    let store = Rc::new(MemStore::default());
    let roam = json!({"active": true, "level": "res://other.json", "owned": {"model_id": model}, "x": 60.0, "z": -40.0, "yaw": 1.2});
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": {"roam_saved": roam}}).to_string()).unwrap();
    persist(&store).start(&mut g, "");
    g.run_menu_boot();
    assert!(g.roaming());
    assert_eq!(stand(&g), spawn);
}

#[test]
fn a_fresh_profile_starts_in_the_default_car_and_a_saved_one_in_its_own() {
    let store = Rc::new(MemStore::default());
    let known = |id: &str| id == "starter" || id == "saved";
    assert_eq!(persist(&store).starting_car(known, "starter").as_deref(), Some("starter"));
    assert_eq!(persist(&store).starting_car(known, "gone"), None);
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": {"level_car": {"model_id": "saved"}}}).to_string()).unwrap();
    assert_eq!(persist(&store).starting_car(known, "starter").as_deref(), Some("saved"));
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": {"level_car": {"model_id": "removed"}}}).to_string()).unwrap();
    assert_eq!(persist(&store).starting_car(known, "starter").as_deref(), Some("starter"));
}

#[test]
fn a_new_game_forgets_every_kind_of_progress_and_keeps_device_settings() {
    let Some(mut g) = game() else { return };
    let store = Rc::new(MemStore::default());
    let mut p = persist(&store);
    p.start(&mut g, "");
    g.profile.money = 50;
    g.profile.cars.push(json!("car_x"));
    g.profile.set_setting("level_parts", json!({"car_x": ["part_y"]}), 1.0);
    g.profile.set_setting("level_pose", json!({"level": "l", "x": 1.0, "z": 2.0, "yaw": 0.0}), 1.0);
    g.profile.set_setting("level_map_seen", json!({"a": 1}), 1.0);
    g.profile.set_setting("master_volume", json!(0.4), 1.0);
    p.frame(&mut g, 10.0);
    p.frame(&mut g, 12.0);

    let _ = g.config.set("level_start_money", config::Value::Int(1234));
    let _ = p.new_game(&mut g);
    assert!(std::mem::take(&mut p.wiped));
    assert_eq!(g.profile.money, 1234, "a wiped profile gets the same starting cash as a brand-new one");
    assert_eq!(g.profile.cars, vec![json!(g.config.get("level_car_id").and_then(config::Value::as_str).unwrap())], "a new player owns just the default car");

    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    for k in ["level_money", "level_cars", "level_parts", "level_deliveries_done", "level_pose", "level_map_seen"] {
        assert!(saved["settings"].get(k).is_none(), "{k} survived the wipe");
    }
    assert_eq!(saved["settings"]["master_volume"], 0.4);

    let mut after = game().unwrap();
    let _ = after.config.set("level_start_money", config::Value::Int(1234));
    after.profile.money = 1234;
    persist(&store).start(&mut after, "");
    assert_eq!(after.profile.money, 1234);
    assert_eq!(after.profile.cars, g.profile.cars, "a wiped game keeps only the starter car");
}

#[test]
fn a_signed_out_wipe_asks_for_a_reboot_once_the_cover_is_down() {
    use game::pages::{account, menus::Menus};
    let Some(mut g) = game() else { return };
    let store = Rc::new(MemStore::default());
    let mut p = persist(&store);
    p.start(&mut g, "");
    let mut m = Menus::default();
    m.account.cmds.push(account::Cmd::Wipe);
    for _ in 0..5 {
        p.cloud.tick(&mut g.profile, 0.0);
        account::drive(&mut m, &mut g, &mut p);
    }
    assert!(p.reboot);
}

#[derive(Default)]
struct FullStore {
    saved: MemStore,
    full: std::cell::Cell<bool>,
}

impl Store for FullStore {
    fn get(&self, key: &str) -> Option<String> {
        self.saved.get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        if self.full.get() { Err("full".into()) } else { self.saved.set(key, value) }
    }
    fn remove(&self, key: &str) {
        self.saved.remove(key)
    }
}

#[test]
fn a_save_that_cannot_be_written_is_said_once_the_next_time_a_menu_is_open() {
    use game::pages::{account, menus::Menus};
    let mut g = game().unwrap();
    let store = Rc::new(FullStore::default());
    let mut p = Persist::new(store.clone(), Rc::new(Offline), Config::new(false, "linux", false));
    p.start(&mut g, "");
    let mut m = Menus::default();
    let mut now = 0.0;
    let mut earn = |m: &mut Menus| {
        for _ in 0..4 {
            now += 1.0;
            g.profile.money += 1;
            p.frame(&mut g, now);
            account::drive(m, &mut g, &mut p);
        }
    };
    m.open();
    earn(&mut m);
    assert_eq!(m.roots().len(), 1, "saving works, so there is nothing to say");
    m.close();
    store.full.set(true);
    earn(&mut m);
    assert!(!m.is_open(), "driving is not interrupted");
    m.open();
    earn(&mut m);
    assert_eq!(m.roots().len(), 2);
    m.press(ui::nav::Action::Back);
    earn(&mut m);
    assert_eq!(m.roots().len(), 1, "it is not repeated");
    store.full.set(false);
    earn(&mut m);
    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    assert!(saved["settings"]["level_money"].as_i64().unwrap() > 12, "saving carries on once there is room: {saved}");
}

#[test]
fn a_save_that_failed_is_tried_again_even_when_nothing_more_changes() {
    let mut g = game().unwrap();
    let store = Rc::new(FullStore::default());
    let mut p = Persist::new(store.clone(), Rc::new(Offline), Config::new(false, "linux", false));
    p.start(&mut g, "");
    p.frame(&mut g, 1.0);
    store.full.set(true);
    g.profile.money = 777;
    p.frame(&mut g, 10.0);
    p.frame(&mut g, 12.0);
    assert!(g.profile.save_failing);
    store.full.set(false);
    for now in 13..20 {
        p.frame(&mut g, now as f64);
    }
    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    assert_eq!(saved["settings"]["level_money"], 777);
    assert!(!g.profile.save_failing);
}

#[test]
fn the_save_warning_comes_back_when_the_next_run_screen_replaced_it_unread() {
    use game::pages::{account, menus::Menus, run::RunPage};
    let mut g = game().unwrap();
    let store = Rc::new(FullStore::default());
    let mut p = Persist::new(store.clone(), Rc::new(Offline), Config::new(false, "linux", false));
    p.start(&mut g, "");
    store.full.set(true);
    let screen = |id: &str| RunPage { id: id.into(), ..Default::default() };
    let mut m = Menus::default();
    m.open_run(screen("cars"));
    g.profile.save_now(&*store);
    account::drive(&mut m, &mut g, &mut p);
    m.open_run(screen("roadmap"));
    assert_eq!(m.roots().len(), 1, "the screen changed in the frame the save failed");
    account::drive(&mut m, &mut g, &mut p);
    assert_eq!(m.roots().len(), 2);
    m.press(ui::nav::Action::Back);
    account::drive(&mut m, &mut g, &mut p);
    assert_eq!(m.roots().len(), 1, "read once is enough");
}

struct OtherDeviceAhead;

impl Transport for OtherDeviceAhead {
    fn start(&self, req: Req) -> Poller {
        let body = if req.url.contains("securetoken") {
            json!({"id_token": "id", "expires_in": "3600"})
        } else {
            let theirs = json!({"schema_version": game::save::SCHEMA_VERSION, "settings": {"level_cars": ["a", "b", "c"]}});
            game::cloud::sync::to_document(&theirs.to_string(), game::save::SCHEMA_VERSION, 5, "", "web")
        };
        let mut reply = Some(Ok(Raw { status: 200, body: body.to_string().into_bytes() }));
        Box::new(move || reply.take())
    }
}

#[test]
fn a_cloud_conflict_put_off_for_later_can_be_opened_again_from_the_account_page() {
    use game::pages::{account, menus::Menus};
    let mut g = game().unwrap();
    let store = Rc::new(MemStore::default());
    store.set("auth.json", &json!({"uid": "u", "refresh_token": "r", "email": "a@b.co"}).to_string()).unwrap();
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "unsynced": true, "settings": {"level_cars": ["a", "b"]}}).to_string()).unwrap();
    let mut p = Persist::new(store, Rc::new(OtherDeviceAhead), Config::new(false, "linux", false));
    p.start(&mut g, "");
    let mut m = Menus::default();
    let mut step = |m: &mut Menus| {
        for _ in 0..10 {
            p.frame(&mut g, 1.0);
            account::drive(m, &mut g, &mut p);
        }
    };
    step(&mut m);
    assert_eq!(m.roots().len(), 2, "the prompt comes up by itself");
    m.press(ui::nav::Action::Back);
    step(&mut m);
    assert_eq!(m.roots().len(), 1);
    assert!(m.model.account.conflict, "the account page still offers the choice");
    m.account.cmds.push(account::Cmd::ShowConflict);
    step(&mut m);
    assert_eq!(m.roots().len(), 2, "the prompt is back");
    m.press(ui::nav::Action::Back);
    m.account.cmds.push(account::Cmd::SyncNow);
    step(&mut m);
    assert_eq!(m.roots().len(), 2, "Sync now asks again");
    assert_eq!(m.model.account.message, "", "the cloud was reached, so nothing says it was not");
}

#[derive(Default, Clone)]
struct SharedCloud(Rc<std::cell::RefCell<Option<Value>>>);

impl Transport for SharedCloud {
    fn start(&self, req: Req) -> Poller {
        let mut saved = self.0.borrow_mut();
        let (status, body) = if req.url.contains("securetoken") {
            (200, json!({"id_token": "id", "expires_in": "3600"}))
        } else if req.method == "PATCH" {
            *saved = Some(serde_json::from_slice(&req.body.unwrap()).unwrap());
            (200, json!({}))
        } else {
            saved.clone().map_or((404, json!({})), |d| (200, d))
        };
        let mut reply = Some(Ok(Raw { status, body: body.to_string().into_bytes() }));
        Box::new(move || reply.take())
    }
}

fn signed_in_device(cloud: &SharedCloud) -> (Game, Persist) {
    let mut g = game().unwrap();
    let _ = g.config.set("level_start_money", config::Value::Int(1234));
    let store = Rc::new(MemStore::default());
    store.set("auth.json", &json!({"uid": "u", "refresh_token": "r", "email": "a@b.co"}).to_string()).unwrap();
    let mut p = Persist::new(store, Rc::new(cloud.clone()), Config::new(false, "linux", false));
    p.start(&mut g, "");
    (g, p)
}

fn sync(g: &mut Game, p: &mut Persist, now: f64) {
    p.cloud.resume();
    for i in 0..200 {
        p.frame(g, now + i as f64 * 0.1);
    }
}

fn two_devices_with_progress(cloud: &SharedCloud) -> [(Game, Persist); 2] {
    let (mut a, mut pa) = signed_in_device(cloud);
    let ids: Vec<String> = a.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    let driven = ids.iter().find(|id| **id != game::fitting::car_id(&a)).unwrap();
    a.profile.money = 9000;
    a.profile.cars = ids.iter().map(|id| json!(id)).collect();
    game::fitting::switch_to(&mut a, driven);
    sync(&mut a, &mut pa, 100.0);
    let (mut b, mut pb) = signed_in_device(cloud);
    sync(&mut b, &mut pb, 200.0);
    assert_eq!((b.profile.money, b.profile.cars.len(), &game::fitting::car_id(&b)), (9000, ids.len(), driven));
    [(a, pa), (b, pb)]
}

#[test]
fn a_wipe_takes_the_money_and_cars_of_a_running_game_on_another_device() {
    for roaming in [false, true] {
        let cloud = SharedCloud::default();
        let [(mut a, mut pa), (mut b, mut pb)] = two_devices_with_progress(&cloud);
        if roaming {
            a.systems.roam = Some(game::fitting::car_id(&a));
        }
        let wiped = pa.new_game(&mut a);
        for i in 0..50 {
            pa.frame(&mut a, 300.0 + i as f64 * 0.1);
        }
        assert!(wiped.take().unwrap().ok);
        sync(&mut b, &mut pb, 400.0);
        assert_eq!((b.profile.money, &b.profile.cars, game::fitting::car_id(&b)), (1234, &a.profile.cars, game::fitting::car_id(&a)), "roaming: {roaming}");

        pb.flush(&mut b, 500.0);
        sync(&mut b, &mut pb, 500.0);
        sync(&mut a, &mut pa, 600.0);
        assert_eq!((a.profile.money, a.profile.cars.len()), (1234, 1), "the old progress does not come back, roaming: {roaming}");
    }
}

#[test]
fn a_cloud_save_that_is_empty_partial_or_unreadable_leaves_the_running_games_money_and_cars() {
    let blank = json!({"schema_version": game::save::SCHEMA_VERSION}).to_string();
    let no_progress = json!({"schema_version": game::save::SCHEMA_VERSION, "cars": [], "settings": {}}).to_string();
    for blob in ["", "{}", "{\"schema_version\":", &blank, &no_progress] {
        let cloud = SharedCloud::default();
        let [_, (mut b, mut pb)] = two_devices_with_progress(&cloud);
        let owned = b.profile.cars.clone();
        *cloud.0.borrow_mut() = Some(game::cloud::sync::to_document(blob, game::save::SCHEMA_VERSION, 99, "", "web"));
        sync(&mut b, &mut pb, 400.0);
        assert_eq!((b.profile.money, &b.profile.cars), (9000, &owned), "cloud blob: {blob:?}");
    }
}

#[test]
fn the_shown_rally_comes_back_after_a_restart_and_a_wipe_clears_it() {
    let (Some(mut a), Some(mut b)) = (level_game(), level_game()) else { return };
    let store = Rc::new(MemStore::default());
    let mut p = persist(&store);
    p.start(&mut a, "");
    a.set_rally("Pen Rhiw Stages");
    for k in ["run_stats", "garage", "car_tuning", "run_saved", "roam_saved"] {
        a.profile.set_setting(k, serde_json::json!({"x": 1}), 0.0);
    }
    p.frame(&mut a, 10.0);
    p.frame(&mut a, 12.0);
    persist(&store).start(&mut b, "");
    assert_eq!(b.rally, "Pen Rhiw Stages");

    let _ = p.new_game(&mut a);
    assert_eq!(a.rally, "");
    let saved: Value = serde_json::from_str(&store.get("profile.json").unwrap()).unwrap();
    for k in ["level_rally", "run_stats", "garage", "car_tuning", "run_saved", "roam_saved"] {
        assert!(saved["settings"].get(k).is_none(), "{k}");
    }
}

#[test]
fn a_saved_rallys_lines_and_crowds_still_stand_once_the_menu_opens() {
    let Some(mut g) = level_game() else { return };
    let name = game::world::rally_names(&g.level.as_ref().unwrap().json).remove(0);
    let store = Rc::new(MemStore::default());
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": {"level_rally": name}}).to_string()).unwrap();
    let crowds = |g: &Game| g.spectators.as_ref().unwrap().defs.len();
    let level_crowds = crowds(&g);
    persist(&store).start(&mut g, "");
    g.run_menu_boot();
    assert_eq!(g.level.as_ref().unwrap().active.len(), 2);
    assert!(crowds(&g) > level_crowds);

    g.set_rally("");
    assert!(g.level.as_ref().unwrap().active.is_empty());
    assert_eq!(crowds(&g), level_crowds);
}

#[test]
fn a_saved_rally_the_level_does_not_have_is_not_restored() {
    let Some(mut b) = level_game() else { return };
    let store = Rc::new(MemStore::default());
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": {"level_rally": "Gone Stages"}}).to_string()).unwrap();
    persist(&store).start(&mut b, "");
    assert_eq!(b.rally, "");
}

#[test]
fn saved_volumes_and_camera_come_back_after_a_restart() {
    use game::camera::manager::{CameraManager, Mode, SETTING_KEY as CAMERA_KEY};
    let Some(mut g) = game() else { return };
    g.cameras = Some(CameraManager::new(&g.config, None));
    let store = Rc::new(MemStore::default());
    let settings = json!({game::audio::MASTER_VOLUME_KEY: 0.2, game::audio::MUSIC_VOLUME_KEY: 0.7, game::audio::EFFECTS_VOLUME_KEY: 0.3, game::audio::ENGINE_VOLUME_KEY: 0.6, CAMERA_KEY: Mode::Bonnet as i64});
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": settings}).to_string()).unwrap();
    g.audio = game::audio::Audio::new(&g.config, 0, false, false);
    persist(&store).start(&mut g, "");
    assert_eq!(game::persist::saved_volumes(&g), (0.2, 0.7, 0.3, 0.6));
    let engine_db = g.audio.buses.db(synth::mix::Bus::Engine).unwrap();
    assert!((engine_db - 20.0 * game::audio::buses::slider_to_amplitude(0.6).log10()).abs() < 1e-6, "{engine_db}");
    let effects_db = g.audio.buses.db(synth::mix::Bus::Sfx).unwrap();
    assert!((effects_db - 20.0 * game::audio::buses::slider_to_amplitude(0.3).log10()).abs() < 1e-6, "{effects_db}");
    assert_eq!(g.cameras.as_ref().unwrap().mode(), Mode::Bonnet);
}

#[test]
fn saved_volumes_are_clamped_to_the_slider_range() {
    let Some(mut g) = game() else { return };
    let store = Rc::new(MemStore::default());
    let settings = json!({game::audio::MASTER_VOLUME_KEY: 1.5, game::audio::MUSIC_VOLUME_KEY: -0.3, game::audio::EFFECTS_VOLUME_KEY: 2.0, game::audio::ENGINE_VOLUME_KEY: -1.0});
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": settings}).to_string()).unwrap();
    persist(&store).start(&mut g, "");
    assert_eq!(game::persist::saved_volumes(&g), (1.0, 0.0, 1.0, 0.0));
}

#[test]
fn an_effects_volume_never_saved_is_full() {
    let Some(mut g) = game() else { return };
    persist(&Rc::new(MemStore::default())).start(&mut g, "");
    assert_eq!(game::persist::saved_volumes(&g).2, game::audio::DEFAULT_EFFECTS_VOLUME);
}

#[test]
fn an_engine_volume_never_saved_takes_the_default_and_keeps_the_other_volumes() {
    let Some(mut g) = game() else { return };
    let store = Rc::new(MemStore::default());
    let settings = json!({game::audio::MASTER_VOLUME_KEY: 0.2, game::audio::MUSIC_VOLUME_KEY: 0.7, game::audio::EFFECTS_VOLUME_KEY: 0.3});
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "settings": settings}).to_string()).unwrap();
    g.audio = game::audio::Audio::new(&g.config, 0, false, false);
    let unsaved = g.audio.buses.db(synth::mix::Bus::Engine);
    persist(&store).start(&mut g, "");
    assert_eq!(game::persist::saved_volumes(&g), (0.2, 0.7, 0.3, game::audio::DEFAULT_ENGINE_VOLUME));
    assert_eq!(g.audio.buses.db(synth::mix::Bus::Engine), unsaved, "a game that restores nothing hears the same engine");
}

#[test]
fn a_centre_deadzone_saved_while_it_had_a_slider_no_longer_numbs_the_wheel() {
    let Some(mut g) = game() else { return };
    g.profile.set_setting(game::persist::WHEEL_LOCK_KEY, json!(0.5), 0.0);
    g.profile.set_setting(game::persist::WHEEL_LINEARITY_KEY, json!(1.5), 0.0);
    g.profile.set_setting("wheel_deadzone", json!(0.2), 0.0);
    let mut wheel = game::input::wheel::WheelConfig::default();
    let calibrated = wheel.deadzone;
    game::persist::apply_wheel_feel(&g, &mut wheel);
    assert_eq!((wheel.lock_share, wheel.linearity), (0.5, 1.5), "the sliders still on the page apply");
    assert_eq!(wheel.deadzone, calibrated, "no page can change the old value back");
}

fn cloud_save_arrives(p: &mut Persist, g: &mut Game, car: &str, now: f64) {
    cloud_settings_arrive(p, g, &[("level_car", json!({"model_id": car, "tuning": {}, "parts": []})), ("level_cars", json!([car]))], now);
}

fn cloud_settings_arrive(p: &mut Persist, g: &mut Game, settings: &[(&str, Value)], now: f64) {
    p.frame(g, now);
    let mut incoming = g.profile.doc.clone();
    for (key, value) in settings {
        incoming["settings"][key] = value.clone();
    }
    assert!(g.profile.adopt_profile(&incoming));
    p.frame(g, now + 1.0);
}

#[test]
fn a_cloud_save_keeps_the_damage_of_the_car_being_driven_and_gives_none_to_another() {
    let Some(mut g) = game() else { return };
    let ids: Vec<String> = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    let mut p = persist(&Rc::new(MemStore::default()));
    p.start(&mut g, "");
    game::fitting::switch_to(&mut g, &ids[0]);
    let dcfg = g.car.dcfg.clone();
    g.car.damage.dent(physics::dents::Hit { at: gdcompat::Vec3::new(-0.9, 0.0, -1.6), push: gdcompat::Vec3::new(1.0, 0.0, 0.0) }, dcfg.impact_max_loss, &dcfg);
    g.car.damage.hp = g.car.damage.max_hp * 0.25;
    g.car.damage.cooling_broken = true;
    let state = |g: &Game| (g.car.damage.health_fraction(), g.car.damage.cooling_broken, g.car.damage.dents.to_flat());
    let hurt = state(&g);
    assert!(g.car.damage.dents.any());

    cloud_save_arrives(&mut p, &mut g, &ids[0], 10.0);
    assert_eq!(game::fitting::car_id(&g), ids[0]);
    assert_eq!(state(&g), hurt, "the same car is neither mended nor hurt");

    cloud_save_arrives(&mut p, &mut g, &ids[1], 20.0);
    assert_eq!(game::fitting::car_id(&g), ids[1]);
    assert_eq!(state(&g), (1.0, false, vec![]), "another car arrives whole");
    let setup = g.catalogue.apply_car(&mut g.authored.clone(), &g.authored, 1);
    g.swap_car(&setup);
    assert_eq!(state(&g), (1.0, false, vec![]), "and stays whole once its model loads");
}

#[test]
fn a_cloud_save_in_free_roam_changes_the_car_to_go_back_to_and_not_the_one_being_driven() {
    use game::world_systems::run::game::roam::{LEAVE, UPGRADES};
    let mut g = game().unwrap();
    let mut p = persist(&Rc::new(MemStore::default()));
    p.start(&mut g, "");
    g.run_menu_boot();
    let roamed = game::fitting::car_id(&g);
    let chosen = g.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str)).find(|id| *id != roamed).unwrap().to_string();
    for k in ["roam", UPGRADES, "part:turbo:+", "back"] {
        g.run_key(k);
    }
    let fitted = g.profile.owned.clone();
    assert_eq!(game::fitting::level_on(&fitted, "turbo"), Some(1));

    cloud_save_arrives(&mut p, &mut g, &chosen, 10.0);
    assert_eq!((game::fitting::car_id(&g), &g.profile.owned), (roamed, &fitted));

    g.run_key(LEAVE);
    assert_eq!(game::fitting::car_id(&g), chosen);
}

#[test]
fn a_cloud_save_during_a_run_leaves_the_runs_car_and_its_parts_alone() {
    use game::world_systems::run::{Params, Run};
    let mut g = game().unwrap();
    let mut p = persist(&Rc::new(MemStore::default()));
    p.start(&mut g, "");
    let ids: Vec<String> = g.catalogue.cars.iter().take(2).filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    game::fitting::switch_to(&mut g, &ids[0]);
    let fitted = game::fitting::with_part(&g.profile.owned, "turbo", 1);
    game::fitting::drive(&mut g, fitted.clone());
    g.systems.run = Some(Run::new(&ids[0], &ids[1], 1.0, 1, Params::from_config(&g.config)));

    cloud_save_arrives(&mut p, &mut g, &ids[1], 10.0);
    assert_eq!((game::fitting::car_id(&g), &g.profile.owned), (ids[0].clone(), &fitted));
}

#[test]
fn a_run_can_be_saved_and_continued_after_a_cloud_save_without_its_car_arrives() {
    use game::world_systems::run::game::Screen;
    use game::world_systems::run::{Params, Phase, Run};
    let mut g = game().unwrap();
    let mut p = persist(&Rc::new(MemStore::default()));
    p.start(&mut g, "");
    let ids: Vec<String> = g.catalogue.cars.iter().take(2).filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    game::fitting::switch_to(&mut g, &ids[0]);
    let fitted = game::fitting::with_part(&g.profile.owned, "turbo", 1);
    game::fitting::drive(&mut g, fitted.clone());
    let mut run = Run::new(&ids[0], &ids[1], 1.0, 1, Params::from_config(&g.config));
    run.phase = Phase::Draft;
    run.offer = vec!["turbo".into()];
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Draft;

    cloud_save_arrives(&mut p, &mut g, &ids[1], 10.0);
    assert!(!g.owns(&ids[0]));
    for key in ["save_quit", "start", "continue"] {
        g.run_key(key);
    }
    assert_eq!(g.systems.run.as_ref().map(|r| r.car.clone()), Some(ids[0].clone()));
    assert_eq!((game::fitting::car_id(&g), &g.profile.owned), (ids[0].clone(), &fitted));
}

#[test]
fn saving_a_run_counts_the_other_run_a_cloud_save_brought_but_not_an_older_copy_of_itself() {
    use game::world_systems::run::game::{saved::SavedRun, Screen};
    use game::world_systems::run::{Params, Phase, Run};
    for (seed, counted) in [(2, (3, 700)), (1, (0, 0))] {
        let mut g = game().unwrap();
        let mut p = persist(&Rc::new(MemStore::default()));
        p.start(&mut g, "");
        let ids: Vec<String> = g.catalogue.cars.iter().take(2).filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
        let drafting = |seed: u64| {
            let mut run = Run::new(&ids[0], &ids[1], 1.0, seed, Params::from_config(&g.config));
            run.phase = Phase::Draft;
            run.offer = vec!["turbo".into()];
            run
        };
        let mut other = drafting(seed);
        (other.k, other.earned) = (2, 700);
        let other = serde_json::to_value(SavedRun::of(&other, &g.profile.owned, &g.car.damage)).unwrap();
        g.systems.run = Some(drafting(1));
        g.systems.run_screen = Screen::Draft;

        cloud_settings_arrive(&mut p, &mut g, &[("run_saved", other)], 10.0);
        let before = g.run_stats();
        g.run_key("save_quit");
        let after = g.run_stats();
        assert_eq!((after.stages - before.stages, after.earned - before.earned), counted, "seed {seed}");
        assert_eq!(g.saved_run().map(|s| (s.seed, s.k)), Some((1, 0)));
    }
}

#[test]
fn sliders_set_on_another_device_survive_moving_one_here_in_free_roam_or_a_run() {
    use game::world_systems::run::{Params, Run};
    for roaming in [true, false] {
        let mut g = game().unwrap();
        let mut p = persist(&Rc::new(MemStore::default()));
        p.start(&mut g, "");
        let car = game::fitting::car_id(&g);
        game::fitting::switch_to(&mut g, &car);
        game::fitting::set_tuning(&mut g, "brake_bias", 0.25);
        if roaming {
            g.systems.roam = Some(car.clone());
        } else {
            g.systems.run = Some(Run::new(&car, &car, 1.0, 1, Params::from_config(&g.config)));
        }
        cloud_settings_arrive(&mut p, &mut g, &[("car_tuning", json!({&car: {"brake_bias": -0.5}}))], 10.0);
        assert_eq!(g.profile.owned["tuning"]["brake_bias"], -0.5);

        game::fitting::set_tuning(&mut g, "aero_balance", 0.5);
        let kept = &g.profile.get_setting("car_tuning").unwrap()[&car];
        assert_eq!((&kept["brake_bias"], &kept["aero_balance"]), (&json!(-0.5), &json!(0.5)), "roaming: {roaming}");
    }
}

#[test]
fn free_roam_comes_back_after_a_restart_with_its_car_parts_and_spot() {
    use game::world_systems::run::game::roam::{CHANGE_CAR, LEAVE, UPGRADES};
    let (Some(mut a), Some(mut b), Some(mut c)) = (game(), game(), game()) else { return };
    let cars: Vec<String> = a.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    let store = Rc::new(MemStore::default());
    let mut p = persist(&store);
    p.start(&mut a, "");
    a.run_menu_boot();
    let before = game::fitting::car_id(&a);
    let other = cars.iter().find(|id| **id != before).unwrap().clone();
    for k in ["roam", CHANGE_CAR] {
        a.run_key(k);
    }
    a.run_key(&format!("car:{other}"));
    a.run_key(UPGRADES);
    a.run_key("part:turbo:+");
    a.run_key("back");
    a.teleport_to([30.0, -40.0]);
    p.flush(&mut a, 10.0);

    let check = |g: &game::Game| {
        assert!(g.roaming());
        assert_eq!(game::fitting::car_id(g), other);
        assert_eq!(game::fitting::level_on(&g.profile.owned, "turbo"), Some(1));
        let o = g.car.vehicle.transform.origin;
        assert!((o.x - 30.0).abs() < 0.5 && (o.z + 40.0).abs() < 0.5, "{o:?}");
    };
    let mut q = persist(&store);
    q.start(&mut b, "");
    assert_eq!(game::fitting::car_id(&b), before, "the menus keep the car from before free roam");
    b.run_menu_boot();
    check(&b);

    b.run_key(LEAVE);
    q.flush(&mut b, 20.0);
    persist(&store).start(&mut c, "");
    c.run_menu_boot();
    assert!(!c.roaming(), "left free roam, so the game starts at the menu");
    c.run_key("roam");
    check(&c);
}

#[test]
fn tuning_in_a_save_from_before_it_was_kept_per_car_is_not_lost() {
    use game::fitting::{switch_to, tuning_of};
    let Some(mut g) = game() else { return };
    let cars: Vec<String> = g.catalogue.cars.iter().take(3).filter_map(|c| c.get("id").and_then(config::Value::as_str).map(String::from)).collect();
    let record = |car: usize, brakes: f64| json!({"model_id": cars[car], "parts": [], "tuning": {"brake_bias": brakes, "engine_detune": 0.5}});
    let settings = json!({
        "level_car": record(0, 0.5),
        "roam_saved": {"active": false, "owned": record(1, -0.5)},
        "run_saved": {"owned": record(2, 0.25)},
        "car_tuning": {&cars[1]: {"brake_bias": 0.75}},
    });
    let store = Rc::new(MemStore::default());
    store.set("profile.json", &json!({"schema_version": game::save::SCHEMA_VERSION, "unsynced": false, "settings": settings}).to_string()).unwrap();
    persist(&store).start(&mut g, "");
    assert!(!g.profile.has_unsynced(), "reading an old save is not progress, so it cannot raise a cloud conflict");
    for (car, brakes) in [(1, 0.75), (2, 0.25), (0, 0.5)] {
        switch_to(&mut g, &cars[car]);
        assert_eq!(tuning_of(&g.catalogue, &g.profile.owned)[1], brakes, "car {car}");
        assert!(g.profile.owned["tuning"].get("engine_detune").is_none(), "a setting with no slider is not carried on");
    }
}

#[test]
fn a_game_resumed_into_free_roam_boots_with_no_menu_open() {
    let (Some(mut a), Some(mut b)) = (game(), game()) else { return };
    let store = Rc::new(MemStore::default());
    let mut p = persist(&store);
    p.start(&mut a, "");
    a.run_menu_boot();
    a.run_key("roam");
    p.flush(&mut a, 10.0);
    persist(&store).start(&mut b, "");
    b.run_menu_boot();
    assert!(b.roaming());
    assert!(!b.menu_up, "the app's loading page waits for a menu that this boot never opens");
}
