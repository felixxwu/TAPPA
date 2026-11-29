//! The menu golden (`goldens/menus.jsonl.gz`): the settings pages and the pause cards laid out by `ui` land where Godot put them.

use game::pages::pause::{self, PauseModel};
use game::pages::settings::{self, SettingsModel, SettingsPage};
use serde_json::Value;
use ui::layout::{Kind, Rect};
use ui::{FontMetrics, Tree};

fn font() -> Option<FontMetrics> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/neutral/fonts/Jersey10.ttf.tapn");
    let bytes = std::fs::read(path).ok()?;
    FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).ok()
}

fn golden() -> Vec<Value> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../goldens/menus.jsonl.gz");
    let out = std::process::Command::new("gzip").arg("-dc").arg(file).output().unwrap().stdout;
    String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn step(g: &[Value], n: i64) -> Vec<(String, [i64; 4])> {
    let row = g.iter().find(|r| r["step"] == n).unwrap();
    row["boxes"].as_array().unwrap().iter().map(|b| (b[0].as_str().unwrap().to_string(), [0, 1, 2, 3].map(|i| b[1][i].as_i64().unwrap()))).collect()
}

fn texts(tree: &Tree, root: usize) -> Vec<(String, [i64; 4])> {
    tree.descendants(root)
        .into_iter()
        .filter(|&i| matches!(&tree.n(i).kind, Kind::Label { text, .. } | Kind::Button { text, .. } if !text.is_empty()))
        .map(|i| {
            let r = tree.n(i).rect;
            (tree.n(i).box_name(), [r.x.round() as i64, r.y.round() as i64, r.w.round() as i64, r.h.round() as i64])
        })
        .collect()
}

fn check_settings(page: SettingsPage, golden_step: i64, dev: bool) {
    let Some(font) = font() else { return };
    let g = golden();
    let mut tree = Tree::new();
    let p = settings::build(&mut tree, page, &SettingsModel { dev, ..Default::default() });
    tree.layout(p.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let want = step(&g, golden_step);
    for t in texts(&tree, p.root) {
        assert!(want.contains(&t), "{page:?}: {t:?} is not in the golden at step {golden_step}");
    }
}

#[test]
fn the_settings_list_lays_out_like_godots() {
    check_settings(SettingsPage::List, 21, true);
}

#[test]
fn the_display_page_lays_out_like_godots() {
    check_settings(SettingsPage::Display, 27, false);
}

#[test]
fn the_camera_page_lays_out_like_godots() {
    check_settings(SettingsPage::Camera, 32, false);
}

#[test]
fn pause_cards_sit_in_the_carousels_columns() {
    let Some(font) = font() else { return };
    let g = golden();
    let mut tree = Tree::new();
    let m = PauseModel { after_resume: vec!["Map".into(), "Garage".into(), "Parts".into(), "Tune car".into()], extras: vec![] };
    let p = pause::build(&mut tree, &m, "Resume");
    tree.layout(p.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let want = step(&g, 2);
    let cards: Vec<_> = texts(&tree, p.root).into_iter().filter(|(n, _)| n != "PAUSED").collect();
    for (name, r) in cards.iter().filter(|(n, _)| ["RESUME", "MAP", "GARAGE", "PARTS", "TUNE CAR", "SETTINGS"].contains(&n.as_str())) {
        let golden = want.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} missing from the golden"));
        assert_eq!((r[0], r[2]), (golden.1[0], golden.1[2]), "{name}: card column");
    }
}

#[test]
fn the_golden_header_is_the_menu_flow_format() {
    let g = golden();
    assert_eq!(g[0]["format"], "menu-flow-1");
    assert_eq!(g[1]["step"], 0);
}
