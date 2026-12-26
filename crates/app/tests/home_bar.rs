//! Nothing tappable on any menu page may sit under the iOS home bar.

use game::pages::common::Entry;
use game::pages::{registry, roadmap::{Roadmap, Side}, run};
use ui::nav::is_focusable;
use ui::{FontMetrics, Rect, Tree};

const WINDOW_PX: [u32; 2] = [2532, 1170];
const DEVICE_SCALE: f64 = 3.0;
const LANDSCAPE_INSETS_CSS: [f64; 4] = [0.0, 47.0, 21.0, 47.0];

fn font() -> Option<FontMetrics> {
    let bytes = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn")?;
    Some(FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap())
}

#[test]
fn css_insets_become_the_window_pixels_left_usable() {
    assert_eq!(platform::window::safe_from_css_insets(WINDOW_PX, DEVICE_SCALE, LANDSCAPE_INSETS_CSS), [141, 0, 2250, 1107]);
    assert_eq!(platform::window::safe_from_css_insets(WINDOW_PX, DEVICE_SCALE, [0.0; 4]), [0, 0, 2532, 1170]);
}

#[test]
fn the_web_page_asks_ios_for_its_safe_area_insets() {
    assert!(include_str!("../../../web/game/index.html").contains("viewport-fit=cover"));
}

#[test]
fn every_button_on_every_page_sits_above_the_home_bar() {
    let Some(font) = font() else { return };
    let (screen, _, _) = ui::stretch::pixel_frame(WINDOW_PX, 720.0);
    let safe_px = platform::window::safe_from_css_insets(WINDOW_PX, DEVICE_SCALE, LANDSCAPE_INSETS_CSS);
    let [start, end] = ui::stretch::safe_insets(WINDOW_PX.map(|v| v as i32), safe_px, screen.map(|v| v as i32));
    assert!(end[1] > 0.0);
    let area = Rect::new(start[0], start[1], screen[0] - start[0] - end[0], screen[1] - start[1] - end[1]);
    let bar_top = screen[1] - end[1];
    let mut pages: Vec<(String, Tree, _)> = registry()
        .into_iter()
        .map(|d| {
            let mut t = Tree::new();
            let root = (d.build)(&mut t);
            (d.id.to_string(), t, root)
        })
        .collect();
    let mut t = Tree::new();
    let stage = run::build(&mut t, &run::RunPage { entries: vec![Entry::new("go", "Start stage 1")], roadmap: Some(Roadmap { stages: 6, done: 0, retries: 3, you: Side { car: "mine".into(), name: "Mine".into(), perf: "PI 290".into(), gain: String::new() }, opponent: Side { car: "rival".into(), name: "Rival".into(), perf: "PI 300".into(), gain: String::new() }, route: vec![], target: "0:48.2".into(), length_m: 1080.0, weather: "fog".into(), pay: 2000 }), ..Default::default() });
    pages.push(("roadmap".into(), t, stage.root));
    let mut bad = Vec::new();
    for (id, mut tree, root) in pages {
        tree.layout(root, area, &font);
        for n in tree.descendants(root) {
            if !is_focusable(&tree, n) {
                continue;
            }
            tree.reveal(n);
            tree.layout(root, area, &font);
            let r = tree.n(n).rect;
            if r.y + r.h > bar_top {
                bad.push(format!("{id}: a button ends at {} but the home bar starts at {bar_top}", r.y + r.h));
            }
        }
    }
    assert_eq!(bad, Vec::<String>::new());
}

#[test]
fn web_insets_move_the_menus_and_leave_the_hud_and_touch_controls_alone() {
    let web = platform::window::safe_from_css_insets(WINDOW_PX, DEVICE_SCALE, LANDSCAPE_INSETS_CSS);
    let a = platform::window::safe_areas([0; 4], Some(web));
    assert_eq!((a.hud, a.menu), ([0; 4], web));
    let native = [10, 20, 300, 200];
    let a = platform::window::safe_areas(native, None);
    assert_eq!((a.hud, a.menu), (native, native));
}
