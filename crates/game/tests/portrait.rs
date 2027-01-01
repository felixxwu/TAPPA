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
use ui::{theme, DrawList, FontMetrics, Tree};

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
    m.set_size(PHONE);
    assert!(m.tree.narrow);
    m.set_size([1280.0, 720.0]);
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
            assert!(gas.bottom() == brake.bottom() && brake.right() <= gas.x + 0.01, "scheme {scheme}: {brake:?} {gas:?}");
        }
    }
}

#[test]
fn portrait_buttons_fill_the_foot_of_the_screen_under_the_gauge_strip() {
    let params = touch::Params::from_config(&Config::defaults());
    for scheme in (0..touch::SCHEME_COUNT).filter(|s| *s != touch::SCHEME_SIMPLE_LR_AUTO) {
        for nitrous in [false, true] {
            let l = touch::compute_layout(scheme, PHONE, nitrous, &params);
            let deck = l.deck.expect("a gauge strip");
            let rects = l.button_rects();
            let area: f32 = rects.iter().map(|r| r.w * r.h).sum();
            assert!((area - PHONE[0] * (PHONE[1] - deck.bottom())).abs() < 1.0, "scheme {scheme}, nitrous {nitrous}: buttons leave holes");
            assert!(rects.iter().all(|r| r.y >= deck.bottom()), "scheme {scheme}: a button is over the gauges");
            assert_eq!(l.rect(Region::Nitrous).is_some(), nitrous);
        }
    }
    let l = touch::compute_layout(touch::SCHEME_BUTTONS_GAS_BRAKE, [800.0, 360.0], true, &params);
    assert!(l.deck.is_none(), "landscape keeps the dial");
}

#[test]
fn the_simple_scheme_has_its_gauge_strip_at_the_very_bottom() {
    let params = touch::Params::from_config(&Config::defaults());
    let l = touch::compute_layout(touch::SCHEME_SIMPLE_LR_AUTO, PHONE, true, &params);
    assert_eq!(l.deck.unwrap().bottom(), PHONE[1]);
}

#[test]
fn the_portrait_gauges_and_their_black_ground_stay_off_the_road_view() {
    use game::hud::{dash, dial::Dial};
    let Some(font) = font() else { return };
    let strip = Rect::new(0.0, 640.0, PHONE[0], dash::STRIP_H);
    for (overheating, boost) in [(false, -1.0), (true, 0.5)] {
        let d = Dial { rpm: 7500.0, scale_rpm: 8000.0, redline_rpm: 7000.0, gear_text: "6".into(), speed_mph: 188.0, hp: 0.5, hp_color: theme::GREEN, temp: 1.0, overheating, boost, boost_color: theme::GOLD, abs: Some(true) };
        let mut out = DrawList::default();
        dash::paint(strip, PHONE, &d, &font, 0.0, &mut out);
        assert!(out.quads.iter().all(|q| q.rect[1] >= strip.y), "something is over the road");
        let glyphs: Vec<_> = out.quads.iter().filter(|q| q.uv[0] >= 0.0).collect();
        assert!(!glyphs.is_empty());
        assert!(glyphs.iter().all(|q| q.rect[0] >= 0.0 && q.rect[0] + q.rect[2] <= PHONE[0] && q.rect[1] + q.rect[3] <= strip.bottom()));
        assert!(out.quads.iter().any(|q| q.color == theme::RED), "revs past the redline are red");
        assert!(out.quads.iter().any(|q| q.rect[1] + q.rect[3] >= PHONE[1] && q.color == theme::BLACK), "the ground reaches the bottom edge");
    }
}

#[test]
fn the_portrait_header_keeps_map_readout_and_buttons_apart() {
    use game::hud::live::{paint_top_labels, TopItem};
    use game::hud::minimap::{self, MinimapCfg};
    use game::hud::{chrome, header};
    let Some(font) = font() else { return };
    let frac = MinimapCfg::default().size_frac;
    let m = minimap::home_rect(PHONE, frac, 18.0);
    let map = Rect::new(m[0], m[1], m[2], m[3]);
    let (pause, full) = (chrome::pause_button(PHONE), chrome::fullscreen_button(PHONE));
    let apart = |a: &Rect, b: &Rect| { let o = a.intersect(b); o.w <= 0.0 || o.h <= 0.0 };
    assert!(apart(&pause, &full) && full.right() <= PHONE[0]);
    let block = header::block(PHONE, None);
    let turn = chrome::landscape_button(PHONE, false);
    assert!(apart(&turn, &full) && apart(&turn, &block) && turn.right() <= PHONE[0]);
    assert!(header::corners_bottom(PHONE, true) >= turn.bottom());
    let (menu_full, menu_turn) = (chrome::menu_corner(PHONE), chrome::landscape_button(PHONE, true));
    assert!(apart(&menu_turn, &menu_full) && menu_turn.x >= 0.0);
    for delta in [-2.38, 11.47, -123.45] {
        let mut out = DrawList::default();
        paint_top_labels(PHONE, None, &[TopItem::Gap(delta)], &font, &mut out);
        for q in &out.quads {
            let r = Rect::new(q.rect[0], q.rect[1], q.rect[2], q.rect[3]);
            assert!([map, pause, full].iter().all(|b| apart(b, &r)), "{delta}: {r:?}");
            assert!(q.uv[0] < 0.0 || (r.x >= block.x && r.right() <= block.right()), "{delta}: {r:?} spills out");
        }
    }
    let mut last = 0.0;
    let mut items = vec![TopItem::Gap(1.47)];
    for text in ["Time penalty: +1.20s", "Off road - reset in 6.2", "Player 2 wrecked", "A player finished, 0:42 left"] {
        let mut before = DrawList::default();
        paint_top_labels(PHONE, None, &items, &font, &mut before);
        items.push(TopItem::Note(text.into()));
        let mut out = DrawList::default();
        let next = paint_top_labels(PHONE, None, &items, &font, &mut out);
        for q in &out.quads[before.quads.len()..] {
            let r = Rect::new(q.rect[0], q.rect[1], q.rect[2], q.rect[3]);
            assert!([map, pause, full, block].iter().all(|b| apart(b, &r)) && r.y + 0.01 >= last, "{text}: {r:?}");
        }
        assert!(next > last);
        last = next;
    }
    let mut out = DrawList::default();
    let bottom = paint_top_labels(PHONE, None, &[TopItem::Warning("Overheating - losing health".into())], &font, &mut out);
    assert!(out.quads.iter().filter(|q| q.uv[0] == -1.0).all(|q| q.rect[1] >= map.bottom()), "a warning covers the map");
    assert!(bottom > map.bottom() && minimap::clear_of(PHONE, frac, 18.0) >= map.bottom(), "a banner would cover the map");
    let mirror = Rect::new(115.0, 20.0, 130.0, 43.0);
    assert!(header::block(PHONE, Some(mirror)).y >= mirror.bottom());
}

#[test]
fn without_touch_a_tall_window_keeps_the_dial_centred() {
    use game::hud::{dial, minimap};
    let d = dial::home_rect(PHONE, 18.0);
    assert!((d[0] + d[2] * 0.5 - PHONE[0] * 0.5).abs() <= 1.0, "{d:?}");
    assert_eq!(minimap::clear_of([1280.0, 720.0], 0.2, 18.0), 0.0, "in landscape the map is out of the way");
}
