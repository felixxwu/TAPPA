//! Phone portrait: a tall, 360-wide frame keeps every menu and driving control on screen and reachable.

use config::Config;
use game::pages::common::{list_page, Entry, ListSpec, Page};
use game::pages::menus::Menus;
use game::pages::pause::{self, PauseModel};
use game::pages::run::RunPage;
use game::pages::settings::{self, SettingsModel, SettingsPage, TextKey};
use game::touch::{self, Region};
use ui::layout::{Kind, NodeId, Rect};
use ui::nav::{Action as Nav, Nav as N};
use ui::{DrawList, FontMetrics, Tree};

const PHONE: [f32; 2] = [360.0, 800.0];

fn font() -> Option<FontMetrics> {
    let bytes = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn")?;
    Some(FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap())
}

fn phone_tree() -> Tree {
    Tree { narrow: true, ..Tree::new() }
}

fn settle(tree: &mut Tree, page: &Page, font: &FontMetrics) {
    for _ in 0..4 {
        tree.layout(page.root, Rect::new(0.0, 0.0, PHONE[0], PHONE[1]), font);
    }
}

fn rect(tree: &Tree, page: &Page, key: &str) -> Rect {
    tree.n(page.node(key).unwrap_or_else(|| panic!("no {key}"))).rect
}

fn on_screen(tree: &Tree, page: &Page, font: &FontMetrics) {
    for i in tree.descendants(page.root) {
        if !tree.control_visible(i) || !matches!(tree.n(i).kind, Kind::Button { .. } | Kind::Panel | Kind::Slider { .. } | Kind::TextField { .. } | Kind::Label { .. }) {
            continue;
        }
        let r = tree.n(i).rect;
        assert!(r.x >= -0.5 && r.right() <= PHONE[0] + 0.5, "{} {r:?} leaves the phone", tree.n(i).box_name());
        if let Kind::Label { ref text, mult, wrap: false, .. } = tree.n(i).kind {
            assert!(font.width(text, mult) <= r.w + 0.5, "{text:?} is cut off in {r:?}");
        }
    }
}

fn walk(tree: &mut Tree, page: &Page, action: Nav) -> Option<String> {
    let nav = N::of(tree, page.root).unwrap();
    N::update(tree, nav);
    N::handle(tree, nav, action);
    let f = tree.focus?;
    page.keys.iter().find(|(n, _)| *n == f).map(|(_, k)| k.clone())
}

#[test]
fn the_pause_menu_stacks_resume_over_the_way_out() {
    let Some(font) = font() else { return };
    let mut tree = phone_tree();
    let page = pause::build(&mut tree, &PauseModel { narrow: true, note: "Stage 3 of 6".into(), ..PauseModel::run() }, "Resume");
    settle(&mut tree, &page, &font);
    on_screen(&tree, &page, &font);
    let (resume, quit) = (rect(&tree, &page, "Resume"), rect(&tree, &page, "Quit run"));
    assert!(resume.bottom() <= quit.y && resume.w > PHONE[0] * 0.8 && quit.w > PHONE[0] * 0.8, "{resume:?} {quit:?}");
    assert!(quit.bottom() <= PHONE[1]);
    assert_eq!(walk(&mut tree, &page, Nav::Down).as_deref(), Some("Quit run"));
    assert_eq!(walk(&mut tree, &page, Nav::Up).as_deref(), Some("Resume"));
}

#[test]
fn the_email_field_has_its_own_line_above_its_buttons() {
    let Some(font) = font() else { return };
    let mut tree = phone_tree();
    let page = settings::build(&mut tree, SettingsPage::Text(TextKey::Email), &SettingsModel::default());
    settle(&mut tree, &page, &font);
    on_screen(&tree, &page, &font);
    let (field, back, done) = (rect(&tree, &page, TextKey::Email.key()), rect(&tree, &page, "back"), rect(&tree, &page, "done"));
    assert!(field.w > PHONE[0] * 0.8, "{field:?}");
    assert!(field.bottom() <= back.y && back.y == done.y && back.right() <= done.x, "{field:?} {back:?} {done:?}");
    assert_eq!(walk(&mut tree, &page, Nav::Down).as_deref(), Some("back"));
}

#[test]
fn a_binding_puts_its_two_buttons_side_by_side_under_its_name() {
    let Some(font) = font() else { return };
    let mut tree = phone_tree();
    let page = settings::build(&mut tree, SettingsPage::Bindings, &SettingsModel::default());
    settle(&mut tree, &page, &font);
    on_screen(&tree, &page, &font);
    let (key, pad) = page.keys.iter().filter_map(|(_, k)| k.strip_prefix("keyboard:")).map(|a| (rect(&tree, &page, &format!("keyboard:{a}")), rect(&tree, &page, &format!("controller:{a}")))).next().unwrap();
    assert!(key.y == pad.y && key.right() <= pad.x && key.w > PHONE[0] * 0.4 && pad.w > PHONE[0] * 0.4, "{key:?} {pad:?}");
}

#[test]
fn a_phone_keypad_is_the_alphabet_in_rows_of_seven() {
    let Some(font) = font() else { return };
    let mut tree = phone_tree();
    let run = game::pages::join_code::page("QWS ", 3);
    let page = game::pages::run::build(&mut tree, &run);
    settle(&mut tree, &page, &font);
    on_screen(&tree, &page, &font);
    let letters: Vec<(char, Rect)> = ('A'..='Z').map(|c| {
        let key = run.keypad.iter().flatten().find(|e| e.title == c.to_string()).unwrap().key.clone();
        (c, rect(&tree, &page, &key))
    }).collect();
    for (i, (c, r)) in letters.iter().enumerate() {
        assert_eq!(r.y, letters[i - i % 7].1.y, "{c} is off its row");
        assert!(i % 7 == 0 || r.x > letters[i - 1].1.right() - 0.5, "{c} is out of order");
        assert!(r.w >= 36.0, "{c} is too thin to tap: {r:?}");
    }
}

#[test]
fn a_header_note_with_two_lines_takes_two_lines_of_room() {
    let Some(font) = font() else { return };
    let mut tree = phone_tree();
    let header = vec![("Your PI 402\nRallies 10, 11, 12".to_string(), ui::theme::Role::Ink), ("Boss PI 399".to_string(), ui::theme::Role::Red)];
    let page = list_page(&mut tree, &ListSpec { title: "Upgrades".into(), header: header.clone(), rows: vec![Entry::new("a", "A")], ..Default::default() });
    let mut tree2 = phone_tree();
    let card = game::pages::common::card_page(&mut tree2, &game::pages::common::CardSpec { title: "Upgrades".into(), header: header.iter().map(|h| h.0.clone()).collect(), entries: vec![Entry::new("a", "A")], ..Default::default() });
    settle(&mut tree2, &card, &font);
    settle(&mut tree, &page, &font);
    let label = |t: &str| tree2.descendants(card.root).into_iter().find(|&i| matches!(&tree2.n(i).kind, Kind::Label { text, .. } if text.starts_with(t))).map(|i| tree2.n(i).rect).unwrap();
    let (two, after) = (label("YOUR PI"), label("BOSS PI"));
    assert!(two.h >= 2.0 * font.height(1), "{two:?}");
    let o = two.intersect(&after);
    assert!(o.w <= 0.5 || o.h <= 0.5, "{two:?} runs into {after:?}");
}

#[test]
fn the_car_picker_names_the_rival_under_a_short_title() {
    let Some(font) = font() else { return };
    let mut tree = phone_tree();
    let run = RunPage { title: "vs Owdi A-Six: pick your car".into(), narrow_heading: Some(("Pick your car".into(), "vs Owdi A-Six".into())), entries: vec![Entry::new("a", "A")], ..Default::default() };
    let page = game::pages::run::build(&mut tree, &run);
    settle(&mut tree, &page, &font);
    on_screen(&tree, &page, &font);
    let texts: Vec<String> = tree.descendants(page.root).into_iter().filter_map(|i: NodeId| match &tree.n(i).kind { Kind::Label { text, .. } => Some(text.clone()), _ => None }).collect();
    assert!(texts.contains(&"PICK YOUR CAR".to_string()) && texts.contains(&"VS OWDI A-SIX".to_string()), "{texts:?}");
    let mut wide = Tree::new();
    let page = game::pages::run::build(&mut wide, &run);
    assert!(wide.descendants(page.root).into_iter().any(|i| matches!(&wide.n(i).kind, Kind::Label { text, .. } if text == "VS OWDI A-SIX: PICK YOUR CAR")));
}

#[test]
fn turning_the_phone_rebuilds_the_open_page() {
    let mut m = Menus::default();
    m.open();
    assert!(!m.tree.narrow);
    m.set_width(PHONE[0]);
    assert!(m.tree.narrow);
    m.set_width(1280.0);
    assert!(!m.tree.narrow);
}

#[test]
fn the_boss_cards_stack_on_a_phone() {
    use game::pages::intro::{paint, Contender, Intro};
    let Some(font) = font() else { return };
    let c = |car: &str| Contender { car: car.into(), name: "Some Car".into(), pi: 251 };
    let m = Intro::Versus { stage: 3, you: c("a"), boss: c("b"), laps: 5, retries: 1, last: false };
    let area = Rect::new(16.0, 90.0, PHONE[0] - 32.0, PHONE[1] - 200.0);
    let mut out = DrawList::default();
    out.preview_ready = vec!["a".into(), "b".into()];
    paint(&m, 2.0, area, &font, &mut out);
    assert!(out.preview_px >= 240.0, "the cars are drawn {} wide", out.preview_px);
}

#[test]
fn a_long_banner_wraps_instead_of_leaving_the_phone() {
    use game::hud::banner::Banner;
    let Some(font) = font() else { return };
    let mut banner = Banner::default();
    banner.show("Wrong way", "This road is closed");
    banner.tick(1.0);
    let mut out = DrawList::default();
    banner.paint([260.0, PHONE[1]], 0.0, &font, &mut out);
    assert!(out.quads.iter().all(|q| q.rect[0] >= -1.5 && q.rect[0] + q.rect[2] <= 261.5), "a glyph leaves the screen");
}

#[test]
fn portrait_touch_buttons_share_one_bottom_band() {
    let params = touch::Params::from_config(&Config::defaults());
    for scheme in 0..touch::SCHEME_COUNT {
        let l = touch::compute_layout(scheme, PHONE, true, &params);
        let rects = l.button_rects();
        for (i, a) in rects.iter().enumerate() {
            assert!(a.x >= 0.0 && a.y >= 0.0 && a.right() <= PHONE[0] + 0.01 && a.bottom() <= PHONE[1] + 0.01);
            assert!(a.y >= PHONE[1] * 0.7, "scheme {scheme}: {a:?} climbs up the screen");
            assert!(rects[i + 1..].iter().all(|b| { let o = a.intersect(b); o.w <= 0.01 || o.h <= 0.01 }), "scheme {scheme}");
        }
        if let (Some(gas), Some(brake)) = (l.rect(Region::Gas), l.rect(Region::Brake)) {
            assert!(gas.y == brake.y && brake.right() <= gas.x + 0.01, "scheme {scheme}: {brake:?} {gas:?}");
        }
    }
}

#[test]
fn a_portrait_dial_sits_over_the_controls_and_the_map_in_the_top_corner() {
    use game::hud::{dial, minimap};
    let params = touch::Params::from_config(&Config::defaults());
    let l = touch::compute_layout(touch::SCHEME_BUTTONS_GAS_BRAKE, PHONE, true, &params);
    let lift = touch::bottom_band_lift(&l.button_rects(), PHONE, 18.0);
    let d = dial::home_rect(PHONE, 18.0);
    assert!((d[0] + d[2] * 0.5 - PHONE[0] * 0.5).abs() <= 1.0, "{d:?}");
    assert!(d[1] + lift > PHONE[1] * 0.5, "the dial is up in the road view: {}", d[1] + lift);
    let m = minimap::home_rect(PHONE, 0.2, 18.0);
    let at = |labels| m[1] + minimap::lift(PHONE, lift, labels);
    assert_eq!((m[0], at(0.0)), (18.0, 18.0));
    assert!(at(250.0) >= 250.0, "the map covers the labels");
    assert!(minimap::clear_of(PHONE, 0.2, at(250.0), 18.0) >= 18.0 + at(250.0) + m[3], "a banner would cover the map");
    assert_eq!(minimap::clear_of([1280.0, PHONE[1] - 80.0], 0.2, 0.0, 18.0), 0.0, "in landscape the map is out of the way");
}
