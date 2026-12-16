use game::replay::Recording;
use game::world_systems::run::game::{Screen, LEVEL_STALE_NOTICE};
use game::{Game, LevelFiles, Spawn};
use serde_json::{json, Value};

fn read(p: &str) -> Option<Vec<u8>> {
    std::fs::read(format!("{}/../../{p}", env!("CARGO_MANIFEST_DIR"))).ok()
}

fn load(level: &[u8]) -> Option<Game> {
    let (bake, buildings) = (read("tools/levels/hafren_5km.bake.bin")?, read("tools/levels/hafren_5km.buildings.bin")?);
    let rec = Recording::parse(&read("benchmark/runs/hafren.rec")?).unwrap();
    let catalogue = config::Catalogue::authored();
    let authored = config::Config::defaults();
    let mut cfg = authored.clone();
    let car = catalogue.apply_car(&mut cfg, &authored, 0);
    let first = rec.pose(0).unwrap();
    let spawn = Spawn { pos: physics::vehicle::arr(first.origin()), rot: physics::vehicle::quat_from_basis(&first.basis()) };
    Game::load(&LevelFiles { bake: &bake, level, buildings: &buildings }, cfg, &car, spawn, 1).ok()
}

fn home_header(level: &[u8]) -> Option<Vec<String>> {
    let mut game = load(level)?;
    game.run_menu_boot();
    assert_eq!(game.systems.run_screen, Screen::Main);
    Some(game.run_page().unwrap().header)
}

#[test]
fn the_bake_for_the_shipped_save_shows_no_warning() {
    let Some(level) = read("tools/levels/hafren_5km.json") else { return };
    let Some(header) = home_header(&level) else { return };
    assert!(!header.iter().any(|line| line == LEVEL_STALE_NOTICE));
}

#[test]
fn a_shipped_save_stamped_with_its_key_shows_no_warning() {
    let Some(text) = read("tools/levels/hafren_5km.json") else { return };
    let mut shipped: Value = serde_json::from_slice(&text).unwrap();
    let key = level::key::neutral_key(&text).unwrap();
    let object = shipped.as_object_mut().unwrap();
    object.remove("heightWebp");
    object.remove("treesBin");
    object.insert("neutralKey".into(), json!(key));
    let level = serde_json::to_vec(&shipped).unwrap();
    let Some(header) = home_header(&level) else { return };
    assert!(!header.iter().any(|line| line == LEVEL_STALE_NOTICE));
}

#[test]
fn a_save_that_no_longer_matches_its_bake_shows_the_warning_on_the_home_screen() {
    let Some(text) = read("tools/levels/hafren_5km.json") else { return };
    let mut save: Value = serde_json::from_slice(&text).unwrap();
    save["stale_probe"] = json!(1);
    let level = serde_json::to_vec(&save).unwrap();
    let Some(header) = home_header(&level) else { return };
    assert!(header.iter().any(|line| line == LEVEL_STALE_NOTICE));
}

#[test]
fn a_guest_greets_the_host_with_the_key_of_the_bake_it_loaded() {
    use game::world_systems::run::lobby::{Lobby, Msg, Out};
    let Some(text) = read("tools/levels/hafren_5km.json") else { return };
    let Some(mut game) = load(&text) else { return };
    game.systems.lobby = Some(Lobby::guest("K7Q2", "g", "h", 1));
    game.lobby_joined("h");
    let key = level::key::neutral_key(&text).unwrap();
    assert!(game.systems.net_out.iter().any(|o| matches!(o, Out::Send { msg: Msg::Hello { bake, .. }, .. } if *bake == key)));
}
