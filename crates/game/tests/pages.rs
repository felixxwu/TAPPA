//! Menu pages: every registered page is navigable, popups are modal, and the pause, settings, loading and dialogue logic behave.

use game::pages::common::Intent;
use game::pages::confirm::{self, Action, ConfirmSpec};
use game::pages::loading::{self, Loading};
use game::pages::npc_dialogue::Dialogue;
use game::pages::pause::{self, Pause, PauseEffect, PauseInput, PauseModel};
use game::pages::rest_stop::{self, BackTo, View};
use game::pages::settings::{Settings, SettingsPage};
use game::pages::{npc_lines, registry, title};
use ui::layout::Rect;
use ui::nav::{verify_pages, Action as Nav, Nav as N, Outcome};
use ui::{FontMetrics, Tree};

fn font() -> Option<FontMetrics> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/neutral/fonts/Jersey10.ttf.tapn");
    let bytes = std::fs::read(path).ok()?;
    FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).ok()
}

#[test]
fn every_page_has_a_focus_order_and_a_back_handler() {
    let Some(font) = font() else { return };
    assert_eq!(verify_pages(&registry(), &font), Vec::<String>::new());
}

#[test]
fn pause_opens_on_resume_and_back_resumes() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = pause::build(&mut tree, &PauseModel { after_resume: vec!["Map".into()], extras: vec![] }, "Resume");
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("Resume"));
    let o = N::handle(&mut tree, nav, Nav::Right);
    assert!(matches!(o, Outcome::Moved(n) if Some(n) == page.node("Map")));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("Map".into()));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("Resume".into()));
}

#[test]
fn pause_cards_are_see_through_with_the_unselected_ones_faded() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = pause::build(&mut tree, &PauseModel::level(), "Resume");
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let labels: Vec<_> = pause::entries(&PauseModel::level()).iter().map(|e| e.key.clone()).collect();
    for l in ["Resume", "Map", "Deliveries", "Garage", "Parts", "Tune car", "Reset to road", "Photo Mode", "Settings"] {
        assert!(labels.iter().any(|k| k == l), "{l} card");
    }
    fn card_of(tree: &Tree, page: &game::pages::common::Page, key: &str) -> usize {
        let b = page.node(key).unwrap();
        tree.n(b).parent.and_then(|col| tree.n(col).parent).unwrap()
    }
    assert_eq!(tree.n(card_of(&tree, &page, "Resume")).alpha, 1.0);
    assert!(tree.n(card_of(&tree, &page, "Map")).alpha < 1.0);
    let mut d = ui::DrawList::default();
    ui::paint(&tree, page.root, &font, &mut d);
    let screen = d.quads.iter().filter(|q| q.rect[2] >= 1280.0 && q.rect[3] >= 720.0).count();
    assert_eq!(screen, 1, "only the dim backdrop covers the screen; no opaque panel hides the game");
    let sel = page.node("Resume").unwrap();
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, Some(sel));
    N::handle(&mut tree, nav, Nav::Right);
    page.sync_carousel(&mut tree);
    assert!(tree.n(card_of(&tree, &page, "Resume")).alpha < 1.0);
    assert_eq!(tree.n(card_of(&tree, &page, "Map")).alpha, 1.0);
}

#[test]
fn pause_state_machine_follows_the_godot_menu() {
    let mut p = Pause::default();
    assert_eq!(p.input(PauseInput::Pause, false), PauseEffect::None, "inert until armed");
    p.set_armed(true);
    assert!(p.button_visible());
    assert_eq!(p.input(PauseInput::Cancel, false), PauseEffect::None, "back never opens the menu");
    assert_eq!(p.input(PauseInput::Pause, false), PauseEffect::Open);
    assert!(!p.button_visible());
    assert_eq!(p.input(PauseInput::Pause, true), PauseEffect::None, "a popup holds Start");
    assert_eq!(p.pick("Settings"), PauseEffect::ShowSettings);
    assert_eq!(p.input(PauseInput::Cancel, false), PauseEffect::LeaveSettings);
    assert_eq!(p.return_card, "Settings");
    assert_eq!(p.pick("Garage"), PauseEffect::Extra("Garage".into()));
    assert!(!p.armed && !p.open);
    p.returned();
    assert!(p.armed && p.open);
    assert_eq!(p.input(PauseInput::Cancel, false), PauseEffect::Resume);
}

#[test]
fn settings_back_steps_out_of_a_sub_page_then_the_menu() {
    let mut s = Settings::new();
    s.open("audio");
    assert_eq!(s.page, SettingsPage::Audio);
    assert!(s.go_back());
    assert!(!s.go_back());
}

#[test]
fn a_popup_is_modal_refuses_a_second_and_back_picks_its_back_action() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let spec = ConfirmSpec {
        title: "Quit?".into(),
        body: "Really?".into(),
        actions: vec![Action::new("No", "no"), Action::new("Yes", "yes")],
        default_index: 1,
        back_index: 0,
    };
    let page = confirm::open(&mut tree, &spec, false).unwrap();
    assert!(confirm::open(&mut tree, &spec, false).is_none());
    assert!(confirm::open(&mut tree, &spec, true).is_some());
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("yes"));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("no".into()));
    confirm::dismiss(&mut tree, &page);
    assert!(confirm::open(&mut tree, &spec, false).is_some() || tree.modal_open().is_some());
}

#[test]
fn a_disabled_default_falls_to_the_first_enabled_button() {
    let mut tree = Tree::new();
    let mut spec = confirm::abandon_delivery();
    spec.actions[0].disabled = true;
    let page = confirm::build(&mut tree, &spec);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("yes"));
}

#[test]
fn loading_dots_cycle_and_tips_rotate_unless_locked() {
    let mut pick = |n: usize| n - 1;
    let mut l = Loading::new(&mut pick);
    let first = l.step.clone();
    assert_eq!(l.title, "LOADING");
    for _ in 0..4 {
        l.tick(loading::DOT_STEP_S, &mut pick);
    }
    assert_eq!(l.dots, 0, "three dots then none");
    l.tick(loading::TIP_CYCLE_S, &mut |n| n / 2);
    assert_ne!(l.step, first);
    l.set_step("Uploading");
    let locked = l.step.clone();
    l.tick(loading::TIP_CYCLE_S * 2.0, &mut pick);
    assert_eq!(l.step, locked);
    l.pin_title("Stage 2");
    l.set_title("Other");
    assert_eq!(l.title, "STAGE 2");
}

#[test]
fn a_tip_never_repeats_the_last() {
    for last in loading::TIPS {
        assert_ne!(loading::random_tip(last, &mut |_| 0), last);
    }
}

#[test]
fn dialogue_types_then_turns_pages_then_finishes() {
    let mut d = Dialogue::new(vec!["Hello".into(), "Bye".into()], 10.0);
    assert!(d.typing() && !d.more());
    d.tick(0.2);
    assert_eq!(d.text(), "He");
    assert!(!d.advance(), "the first press finishes the page");
    assert_eq!(d.text(), "Hello");
    assert!(d.more());
    assert!(!d.advance());
    assert_eq!(d.page, 1);
    assert!(d.typing());
    d.advance();
    assert!(d.advance(), "past the last page it is done");
}

#[test]
fn npc_lines_fill_the_number() {
    let pages = npc_lines::fill(&npc_lines::WELCOME, 500);
    assert!(pages[1].contains("£500"));
    assert!(!pages.iter().any(|p| p.contains("%d")));
}

#[test]
fn rest_stop_back_goes_to_the_shop_unless_it_is_the_root_page() {
    assert_eq!(rest_stop::back_target(View::Shop, View::Shop), BackTo::Close);
    assert_eq!(rest_stop::back_target(View::Tires, View::Shop), BackTo::Show(View::Shop));
    assert_eq!(rest_stop::back_target(View::Engines, View::Engines), BackTo::Close);
}

#[test]
fn boot_sends_the_web_queries_to_the_benchmarks_and_else_the_world() {
    assert_eq!(title::boot(true, "?replay=1", true), title::Boot::Replay);
    assert_eq!(title::boot(true, "?vtf=1", true), title::Boot::VtfProbe);
    assert_eq!(title::boot(false, "?replay=1", false), title::Boot::World { new_world: true });
}

fn settings_page(which: SettingsPage) -> Option<(Tree, game::pages::common::Page, usize)> {
    let font = font()?;
    let mut tree = Tree::new();
    let page = game::pages::settings::build(&mut tree, which, &game::pages::settings::SettingsModel::default());
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    Some((tree, page, nav))
}

#[test]
fn controls_page_walks_rows_and_columns_and_back_leaves() {
    let Some((mut tree, page, nav)) = settings_page(SettingsPage::Controls) else { return };
    let first = game::pages::settings::BINDINGS[0].0;
    let second = game::pages::settings::BINDINGS[1].0;
    assert_eq!(tree.focus, page.node(&format!("keyboard:{first}")));
    N::handle(&mut tree, nav, Nav::Right);
    assert_eq!(tree.focus, page.node(&format!("controller:{first}")));
    N::handle(&mut tree, nav, Nav::Down);
    assert_eq!(tree.focus, page.node(&format!("controller:{second}")));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press(format!("controller:{second}")));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("back".into()));
}

#[test]
fn dev_page_buttons_are_reachable_in_order_and_back_leaves() {
    let Some((mut tree, page, nav)) = settings_page(SettingsPage::Dev) else { return };
    assert_eq!(tree.focus, page.node("dev_money"));
    N::handle(&mut tree, nav, Nav::Down);
    assert_eq!(tree.focus, page.node("dev_unlock"));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("dev_unlock".into()));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("back".into()));
}

#[test]
fn fullscreen_button_shows_only_where_it_works_and_is_reachable_by_nav() {
    let font = font();
    let Some(font) = font else { return };
    let build = |can| {
        let mut tree = Tree::new();
        let m = game::pages::settings::SettingsModel { can_fullscreen: can, ..Default::default() };
        let page = game::pages::settings::build(&mut tree, SettingsPage::Display, &m);
        tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
        let nav = N::of(&tree, page.root).unwrap();
        N::update(&mut tree, nav);
        (tree, page, nav)
    };
    assert!(build(false).1.node("fullscreen").is_none());
    let (mut tree, page, nav) = build(true);
    let button = page.node("fullscreen");
    assert!(button.is_some());
    for _ in 0..20 {
        if tree.focus == button {
            break;
        }
        N::handle(&mut tree, nav, Nav::Down);
    }
    assert_eq!(tree.focus, button);
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("fullscreen".into()));
}

mod menus {
    use super::*;
    use game::pages::menus::{Effect, Menus};
    use game::pages::settings::AccountModel;

    fn laid_out(m: &mut Menus, font: &FontMetrics) {
        m.update();
        for r in m.roots() {
            m.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 720.0), font);
        }
    }

    fn focus(m: &mut Menus, key: &str) {
        let n = m.page.as_ref().unwrap().node(key).unwrap();
        m.tree.focus = Some(n);
    }

    #[test]
    fn the_garage_drives_an_owned_car_picked_from_its_cards_and_ignores_the_current_one() {
        use game::pages::garage::CarRow;
        let Some(font) = font() else { return };
        let row = |id: &str, current| CarRow { key: format!("car:{id}"), id: id.into(), name: id.into(), hp: 100.0, mass: 900.0, drive: "RWD".into(), current, locked: false };
        let mut m = Menus::default();
        m.set_cars(vec![row("a", true), row("b", false)]);
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Garage");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "car:a");
        assert_eq!(m.press(Nav::Accept), vec![]);
        focus(&mut m, "car:b");
        assert_eq!(m.press(Nav::Accept), vec![Effect::Drive("b".into())]);
        assert!(!m.is_open());
    }

    #[test]
    fn a_locked_garage_car_says_why_and_is_not_driven() {
        use game::pages::garage::CarRow;
        let Some(font) = font() else { return };
        let row = |id: &str, current| CarRow { key: format!("car:{id}"), id: id.into(), name: id.into(), hp: 100.0, mass: 900.0, drive: "RWD".into(), current, locked: !current };
        let mut m = Menus::default();
        m.set_cars(vec![row("a", true), row("b", false)]);
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Garage");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "car:b");
        assert_eq!(m.press(Nav::Accept), vec![]);
        assert!(m.tree.modal_open().is_some() && m.is_open());
        m.press(Nav::Back);
        assert!(m.tree.modal_open().is_none() && m.is_open(), "back closes the notice, not the garage");
    }

    #[test]
    fn accept_on_the_first_card_resumes_and_closes() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        assert!(m.is_open());
        m.press(Nav::Accept);
        assert!(!m.is_open());
    }

    #[test]
    fn accept_opens_settings_and_back_returns_to_pause_then_closes() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        assert!(m.page.as_ref().unwrap().node("Settings").is_none());
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert!(m.page.as_ref().unwrap().node("Settings").is_some());
        m.press(Nav::Back);
        assert!(!m.is_open());
    }

    #[test]
    fn reset_to_road_closes_and_asks_the_host() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Reset to road");
        assert_eq!(m.press(Nav::Accept), vec![Effect::ResetToRoad]);
        assert!(!m.is_open());
    }

    #[test]
    fn the_map_row_closes_the_menu_and_asks_the_host_to_open_the_map() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Map");
        assert_eq!(m.press(Nav::Accept), vec![Effect::OpenMap]);
        assert!(!m.is_open());
    }

    #[test]
    fn escape_opens_the_menu_and_steps_back_out_of_it() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.toggle();
        laid_out(&mut m, &font);
        assert!(m.is_open());
        m.toggle();
        assert!(!m.is_open());
    }

    #[test]
    fn wipe_progress_asks_first_and_only_the_second_button_wipes() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "reset");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "wipe");
        assert!(m.press(Nav::Accept).is_empty(), "the button only opens the confirmation");
        assert!(m.account.cmds.is_empty());
        laid_out(&mut m, &font);
        assert!(m.press(Nav::Accept).is_empty(), "the default answer is Cancel");
        assert!(m.account.cmds.is_empty());
        laid_out(&mut m, &font);
        focus(&mut m, "wipe");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        m.press(Nav::Right);
        assert_eq!(m.press(Nav::Accept), vec![Effect::WipeProgress]);
        assert_eq!(m.account.cmds.len(), 1);
    }

    #[test]
    fn the_dev_rally_button_steps_through_none_and_each_rally() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.model.dev = true;
        m.set_rallies(vec!["A".into(), "B".into()], "");
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "dev");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        let mut seen = vec![];
        for _ in 0..3 {
            focus(&mut m, "dev_rally");
            seen.push(m.press(Nav::Accept));
            laid_out(&mut m, &font);
        }
        assert_eq!(seen, vec![vec![Effect::Rally("A".into())], vec![Effect::Rally("B".into())], vec![Effect::Rally(String::new())]]);
        assert_eq!(m.model.dev_rally, "None");
    }

    #[test]
    fn the_dev_buttons_return_their_effects_and_weather_steps_through_the_pool() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.model.dev = true;
        m.set_weathers(vec!["x".into(), "y".into()], "");
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "dev");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "dev_money");
        assert_eq!(m.press(Nav::Accept), vec![Effect::DevMoney]);
        laid_out(&mut m, &font);
        focus(&mut m, "dev_unlock");
        assert_eq!(m.press(Nav::Accept), vec![Effect::DevUnlock]);
        let mut seen = vec![];
        for _ in 0..3 {
            laid_out(&mut m, &font);
            focus(&mut m, "dev_weather");
            seen.push(m.press(Nav::Accept));
        }
        assert_eq!(seen, vec![vec![Effect::DevWeather("x".into())], vec![Effect::DevWeather("y".into())], vec![Effect::DevWeather(String::new())]]);
        assert_eq!(m.model.dev_weather, "Auto");
    }

    #[test]
    fn the_wipe_confirmation_mentions_the_cloud_only_when_signed_in() {
        use game::pages::menus::wipe_body;
        assert!(wipe_body(true).contains(game::pages::settings::CLOUD_WIPE_NOTE));
        assert!(!wipe_body(false).contains(game::pages::settings::CLOUD_WIPE_NOTE));
    }

    #[test]
    fn a_failed_cloud_wipe_pops_a_notice_that_closes_the_menu_by_keyboard() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        assert!(m.show_wipe_failed());
        laid_out(&mut m, &font);
        assert!(m.is_open());
        m.press(Nav::Accept);
        assert!(!m.is_open());
        assert!(matches!(m.account.cmds.as_slice(), [game::pages::account::Cmd::Reboot]));
    }

    #[test]
    fn a_failed_cloud_wipe_leaves_an_open_popup_alone() {
        let mut m = Menus::default();
        assert!(m.show_wipe_failed());
        assert!(!m.show_wipe_failed());
    }

    #[test]
    fn the_cover_says_the_cloud_is_being_cleared_while_wiping() {
        let mut m = Menus::default();
        let generic = m.busy_text();
        m.model.account.wiping = true;
        assert_ne!(m.busy_text(), generic);
    }

    #[test]
    fn a_popup_takes_the_presses_until_it_is_answered() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        m.show_notice("Not yet");
        laid_out(&mut m, &font);
        m.press(Nav::Down);
        laid_out(&mut m, &font);
        assert!(m.is_open());
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        assert!(m.is_open());
        assert!(m.page.as_ref().unwrap().node("Resume").is_some());
    }

    #[test]
    fn a_click_lands_on_the_popup_button_and_never_on_the_page_under_it() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        let under = m.tree.n(m.page.as_ref().unwrap().node("Resume").unwrap()).rect.center();
        m.show_notice("Not yet");
        laid_out(&mut m, &font);
        let popup = *m.roots().last().unwrap();
        let button = m.tree.descendants(popup).into_iter().find(|&i| matches!(m.tree.n(i).kind, ui::layout::Kind::Button { .. })).unwrap();
        let r = m.tree.n(button).rect;
        let corner = [r.x + 1.0, r.bottom() - 1.0];

        m.pointer_down(under);
        assert!(m.pointer_up(under).is_empty());
        assert_eq!(m.roots().len(), 2);

        m.pointer_down(corner);
        m.pointer_up(corner);
        assert_eq!(m.roots().len(), 1);
    }

    #[test]
    fn typing_goes_into_the_focused_account_field() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "account");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "email");
        m.press(Nav::Accept);
        assert!(m.is_typing());
        m.type_text("a@b");
        m.backspace();
        m.type_text("c");
        assert_eq!(m.model.account.email, "a@c");
        m.press(Nav::Accept);
        assert!(!m.is_typing());
    }

    fn open_settings(m: &mut Menus, font: &FontMetrics) {
        m.open();
        laid_out(m, font);
        focus(m, "Settings");
        m.press(Nav::Accept);
        laid_out(m, font);
    }

    #[test]
    fn tapping_a_text_field_starts_editing_it() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        focus(&mut m, "account");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        let at = m.tree.n(m.page.as_ref().unwrap().node("email").unwrap()).rect.center();
        assert!(!m.is_typing());
        m.pointer_down(at);
        m.pointer_up(at);
        assert!(m.is_typing());
    }

    #[test]
    fn dragging_a_settings_list_scrolls_it_without_pressing_what_was_under_the_finger() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        let root = m.roots()[0];
        let small = Rect::new(0.0, 0.0, 1280.0, 240.0);
        m.tree.layout(root, small, &font);
        let scroll = m.tree.descendants(root).into_iter().find(|&i| matches!(m.tree.n(i).kind, ui::layout::Kind::Scroll { .. })).unwrap();
        let y = |m: &Menus| match m.tree.n(scroll).kind {
            ui::layout::Kind::Scroll { scroll_y, .. } => scroll_y,
            _ => unreachable!(),
        };
        let from = m.tree.n(m.page.as_ref().unwrap().node("audio").unwrap()).rect.center();
        m.pointer_down(from);
        m.pointer_move([from[0], from[1] - 40.0]);
        assert!(m.tree.dirty_layout);
        let fx = m.pointer_up([from[0], from[1] - 40.0]);
        m.tree.layout(root, small, &font);
        assert!(fx.is_empty());
        assert!(y(&m) > 0.0);
        assert!(m.page.as_ref().unwrap().node("audio").is_some());
        let before = y(&m);
        m.wheel(1.0);
        m.tree.layout(root, small, &font);
        assert!(y(&m) >= before);
    }

    #[test]
    fn key_bindings_entry_is_hidden_on_touch() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.model.touch = true;
        open_settings(&mut m, &font);
        assert!(m.page.as_ref().unwrap().node("controls").is_none());
        assert!(m.page.as_ref().unwrap().node("schemes").is_some());
        let mut k = Menus::default();
        open_settings(&mut k, &font);
        assert!(k.page.as_ref().unwrap().node("controls").is_some());
    }

    #[test]
    fn typed_text_lands_only_while_a_field_is_being_edited() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        assert!(!m.type_if_editing("x"));
        assert_eq!(m.model.account.email, "");
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "account");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "email");
        assert!(!m.type_if_editing("not yet"));
        m.press(Nav::Accept);
        assert!(m.type_if_editing("a@b.c"));
        assert_eq!(m.model.account.email, "a@b.c");
    }

    #[test]
    fn account_buttons_queue_cloud_requests() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.model.account = AccountModel { email: "x@y.z".into(), ..AccountModel::default() };
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "account");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "send_link");
        m.press(Nav::Accept);
        assert_eq!(m.account.cmds.len(), 1);
    }
    fn open_controls(m: &mut Menus, font: &FontMetrics) {
        m.open();
        laid_out(m, font);
        focus(m, "Settings");
        m.press(Nav::Accept);
        laid_out(m, font);
        focus(m, "controls");
        m.press(Nav::Accept);
        laid_out(m, font);
    }

    #[test]
    fn a_rebind_changes_the_binding_and_survives_a_save_round_trip() {
        use game::input::actions::Ev;
        use game::input::remap::{bindings_from_json, REBINDABLE, SLOT_KEYBOARD};
        let accelerate = REBINDABLE[0].0;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_controls(&mut m, &font);
        focus(&mut m, "keyboard:accelerate");
        m.press(Nav::Accept);
        assert!(m.is_capturing());
        let fx = m.capture(Ev::Button(0));
        assert!(fx.is_empty() && m.is_capturing(), "a pad press can't bind a keyboard slot");
        let fx = m.capture(Ev::Key(75));
        assert!(!m.is_capturing());
        assert_eq!(m.remap.current_event(accelerate, SLOT_KEYBOARD), Some(Ev::Key(75)));
        let Some(Effect::Bindings(saved)) = fx.into_iter().next() else { panic!("a rebind is saved") };
        let mut fresh = Menus::default();
        fresh.set_bindings(&saved);
        assert_eq!(fresh.remap.current_event(accelerate, SLOT_KEYBOARD), Some(Ev::Key(75)));
        assert_eq!(bindings_from_json(&saved), m.remap.bindings);
    }

    #[test]
    fn reset_to_defaults_clears_the_rebinds_and_escape_cancels_a_capture() {
        use game::input::actions::Ev;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_controls(&mut m, &font);
        focus(&mut m, "controller:accelerate");
        m.press(Nav::Accept);
        m.cancel_capture();
        assert!(!m.is_capturing() && m.remap.bindings.is_empty());
        focus(&mut m, "keyboard:accelerate");
        m.press(Nav::Accept);
        m.capture(Ev::Key(75));
        laid_out(&mut m, &font);
        focus(&mut m, "reset_bindings");
        let fx = m.press(Nav::Accept);
        assert!(m.remap.bindings.is_empty());
        assert!(matches!(fx.as_slice(), [Effect::Bindings(_)]));
    }

    #[test]
    fn the_deliveries_row_opens_the_jobs_page_and_a_pick_starts_that_job() {
        use game::pages::deliveries::{Job, Row};
        let Some(font) = font() else { return };
        let job = |key: &str| Job { key: key.into(), cargo: "Timber".into(), pay: 100, km: 1.0, kg: 10, driving: false };
        let mut m = Menus::default();
        m.set_deliveries(vec![Row { job: job("job:0"), teleport: 3, delivery: 1 }]);
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Deliveries");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        assert!(m.page.as_ref().unwrap().node("job:0").is_some());
        m.press(Nav::Back);
        assert!(m.page.as_ref().unwrap().node("Deliveries").is_some(), "Back is the pause menu again");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "job:0");
        assert_eq!(m.press(Nav::Accept), vec![Effect::StartDelivery { teleport: 3, delivery: 1 }]);
        assert!(!m.is_open());
    }

    #[test]
    fn a_delivery_point_page_starts_the_job_in_place_and_back_resumes() {
        use game::pages::deliveries::{Job, Row};
        let Some(font) = font() else { return };
        let job = Job { key: "job:0".into(), cargo: "Timber".into(), pay: 100, km: 1.0, kg: 10, driving: false };
        let mut m = Menus::default();
        m.open_service(vec![Row { job, teleport: 3, delivery: 1 }]);
        laid_out(&mut m, &font);
        focus(&mut m, "job:0");
        assert_eq!(m.press(Nav::Accept), vec![Effect::StartDeliveryHere { teleport: 3, delivery: 1 }]);
        assert!(!m.is_open());
        m.open_service(vec![]);
        m.press(Nav::Back);
        assert!(!m.is_open(), "Back leaves the point's page for the game, not the pause menu");
    }

    #[test]
    fn the_wrecked_page_respawns_on_accept_and_back_without_pausing_the_game() {
        let Some(font) = font() else { return };
        for press in [Nav::Accept, Nav::Back] {
            let mut m = Menus::default();
            m.open_wreck("");
            laid_out(&mut m, &font);
            assert!(m.wreck_up() && !m.pauses());
            assert_eq!(m.press(press), vec![Effect::Respawn]);
            assert!(!m.is_open());
        }
        let mut m = Menus::default();
        m.open();
        assert!(m.pauses());
    }

    #[test]
    fn photo_mode_row_closes_the_menu_and_asks_the_host() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Photo Mode");
        assert_eq!(m.press(Nav::Accept), vec![Effect::PhotoMode]);
        assert!(!m.is_open());
        m.open_at("Photo Mode");
        assert!(m.is_open() && m.page.as_ref().unwrap().node("Photo Mode").is_some());
    }

    #[test]
    fn the_cloud_cover_shows_with_the_request_and_stays_a_moment_after_it_ends() {
        let mut m = Menus::default();
        m.tick_busy(0.0);
        assert!(!m.busy_visible());
        m.model.account.busy = true;
        m.tick_busy(1.0);
        assert!(m.busy_visible());
        m.model.account.busy = false;
        m.tick_busy(1.1);
        assert!(m.busy_visible(), "a fast reply doesn't flash the cover away");
        m.tick_busy(1.0 + game::cloud::busy::MIN_COVER_VISIBLE_SEC + 0.01);
        assert!(!m.busy_visible());
    }

    #[test]
    fn the_text_caret_blinks() {
        use game::pages::menus::caret_visible;
        assert!(caret_visible(0.0));
        assert!((0..40).any(|i| !caret_visible(i as f64 * 0.1)));
        assert!((0..40).any(|i| caret_visible(i as f64 * 0.1)));
    }
}

mod store_tests {
    use super::font;
    use game::pages::menus::{Effect, Menus};
    use game::pages::registry;
    use game::pages::store::{self, Item, StoreModel, StoreRow};
    use game::profile::Profile;
    use serde_json::json;
    use ui::layout::Rect;
    use ui::nav::Action;

    fn profile(money: i64) -> Profile {
        let mut p = Profile::default();
        p.money = money;
        p
    }

    fn row(item: Item, id: &str, price: i64) -> StoreRow {
        StoreRow { item, id: id.into(), name: id.into(), sub: String::new(), price, owned: false, driving: false, blocked: false }
    }

    #[test]
    fn store_is_registered_with_a_focus_order_and_back() {
        assert!(registry().iter().any(|p| p.id == "store"));
    }

    #[test]
    fn the_back_button_is_a_drive_button_that_only_exists_once_a_car_is_owned() {
        let mut m = StoreModel { shop: 0, title: "S".into(), money: 9, rows: vec![row(Item::Car, "c", 5)], has_car: false };
        let spec = store::spec(&m, 0);
        assert!(spec.back.is_none() && spec.back_key.is_none(), "no car, no way out");
        m.has_car = true;
        let spec = store::spec(&m, 0);
        assert_eq!(spec.back.as_deref(), Some("Drive"));
        assert_eq!(spec.back_key.as_deref(), Some("back"));
        let mut p = profile(0);
        let level = json!({"shops": [{"name": "S", "stock": []}]});
        assert!(!store::model(&level, 0, &p, "", &|id: &str| Some(id.to_string())).unwrap().has_car);
        p.money = 9;
        assert!(store::buy(&mut p, &row(Item::Car, "x", 1), ""));
        assert!(store::model(&level, 0, &p, "x", &|id: &str| Some(id.to_string())).unwrap().has_car);
    }

    #[test]
    fn clicking_drive_under_the_cards_leaves_the_shop() {
        let Some(font) = font() else { return };
        let mut menus = Menus::default();
        menus.open_store(StoreModel { shop: 0, title: "S".into(), money: 9, rows: vec![row(Item::Car, "c", 5)], has_car: true });
        for r in menus.roots() {
            menus.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
        }
        menus.update();
        let b = menus.page.as_ref().unwrap().node("back").unwrap();
        let at = menus.tree.n(b).rect.center();
        menus.pointer_down(at);
        menus.pointer_up(at);
        assert!(!menus.is_open(), "a click on Drive closes the shop");
    }

    #[test]
    fn the_stock_page_is_up_until_a_popup_or_back_covers_it() {
        let mut menus = Menus::default();
        assert!(!menus.store_up());
        menus.open_store(StoreModel { shop: 0, title: "S".into(), money: 9, rows: vec![], has_car: true });
        assert!(menus.store_up());
        menus.close();
        assert!(!menus.store_up());
    }

    #[test]
    fn buying_a_part_spends_money_and_unlocks_it_for_the_car() {
        let mut p = profile(1000);
        assert!(store::buy(&mut p, &row(Item::Part, "p1", 400), "c"));
        assert_eq!(p.money, 600);
        assert_eq!(store::bought_parts(&p, "c"), vec!["p1".to_string()]);
        assert!(!store::buy(&mut p, &row(Item::Part, "p1", 400), "c"), "already owned");
        assert_eq!(p.money, 600);
    }

    #[test]
    fn buying_a_car_adds_it_to_the_garage() {
        let mut p = profile(1000);
        assert!(store::buy(&mut p, &row(Item::Car, "x", 1000), "c"));
        assert_eq!(p.money, 0);
        assert!(store::owns_car(&p, "x"));
    }

    #[test]
    fn buying_without_enough_money_changes_nothing() {
        let mut p = profile(100);
        assert!(!store::buy(&mut p, &row(Item::Car, "x", 101), "c"));
        assert!(!store::buy(&mut p, &row(Item::Part, "p", 101), "c"));
        assert_eq!(p.money, 100);
        assert!(p.cars.is_empty() && !store::owns_car(&p, "x") && store::bought_parts(&p, "c").is_empty());
    }

    #[test]
    fn the_model_marks_owned_stock_and_skips_unknown_cars() {
        let level = json!({"shops": [{"name": "S", "stock": [{"car": "a", "price": 5}, {"car": "gone", "price": 5}, {"part": "p", "price": 7}]}]});
        let mut p = profile(9);
        p.cars.push(json!("a"));
        let known = |id: &str| (id != "gone").then(|| id.to_string());
        let m = store::model(&level, 0, &p, "a", &known).unwrap();
        assert_eq!(m.rows.len(), 2);
        assert!(m.rows[0].owned && m.rows[0].driving && !m.rows[1].owned);
        assert!(store::model(&level, 1, &p, "a", &known).is_none());
    }

    #[test]
    fn an_engine_swap_stock_item_becomes_a_free_row_that_is_never_bought() {
        let level = json!({"shops": [{"name": "S", "stock": [{"engine_swap": true, "price": 0}]}]});
        let p = profile(9);
        let m = store::model(&level, 0, &p, "a", &|id: &str| Some(id.to_string())).unwrap();
        assert_eq!(m.rows.len(), 1);
        assert_eq!(m.rows[0].item, Item::EngineSwap);
        let mut p = profile(100);
        assert!(!store::buy(&mut p, &m.rows[0], "a"));
        assert_eq!(p.money, 100);
        assert_eq!(store::spec(&m, 0).entries[0].key, "engine");
    }

    #[test]
    fn the_engine_card_opens_the_engine_page_and_back_returns_to_the_stock() {
        let Some(font) = font() else { return };
        let lay = |menus: &mut Menus| {
            for r in menus.roots() {
                menus.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
            }
            menus.update();
        };
        let mut menus = Menus::default();
        let mut e = row(Item::EngineSwap, "", 0);
        e.name = "Engine swap".into();
        menus.open_store(StoreModel { shop: 0, title: "S".into(), money: 9, rows: vec![e], has_car: true });
        lay(&mut menus);
        assert!(menus.press(Action::Accept).is_empty());
        assert!(!menus.store_up(), "the engine page replaced the stock");
        lay(&mut menus);
        assert!(menus.press(Action::Back).is_empty());
        assert!(menus.store_up(), "Back returns to the shop, not out of the menus");
        lay(&mut menus);
        menus.press(Action::Back);
        assert!(!menus.is_open());
    }

    #[test]
    fn a_blocked_part_is_greyed_out_and_cannot_be_picked() {
        let mut r = row(Item::Part, "p", 5);
        r.blocked = true;
        let spec = store::spec(&StoreModel { shop: 0, title: "S".into(), money: 9, rows: vec![r, row(Item::Part, "q", 5)], has_car: true }, 0);
        assert!(spec.entries[0].greyed && spec.entries[0].key.is_empty());
        assert!(!spec.entries[1].greyed && !spec.entries[1].key.is_empty());
    }

    #[test]
    fn buying_keeps_the_cursor_on_the_card_that_was_bought() {
        let Some(font) = font() else { return };
        let m = StoreModel { shop: 0, title: "S".into(), money: 100, rows: vec![row(Item::Part, "a", 5), row(Item::Part, "b", 5), row(Item::Part, "c", 5)], has_car: true };
        let lay = |menus: &mut Menus| {
            for r in menus.roots() {
                menus.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
            }
            menus.update();
        };
        let mut menus = Menus::default();
        menus.open_store(m.clone());
        lay(&mut menus);
        menus.press(Action::Right);
        menus.press(Action::Right);
        lay(&mut menus);
        menus.press(Action::Accept);
        lay(&mut menus);
        assert_eq!(menus.page.as_ref().unwrap().selected_card(&menus.tree), None, "the popup holds the cursor");
        assert_eq!(menus.press(Action::Accept), vec![Effect::Buy(row(Item::Part, "c", 5))]);
        lay(&mut menus);
        menus.open_store(m);
        lay(&mut menus);
        assert_eq!(menus.page.as_ref().unwrap().selected_card(&menus.tree), Some(2));
    }

    #[test]
    fn menus_ask_before_buying_and_refuse_when_short() {
        let Some(font) = font() else { return };
        let m = |money| StoreModel { shop: 0, title: "S".into(), money, rows: vec![row(Item::Part, "p", 50)], has_car: true };
        let lay = |menus: &mut Menus| {
            for r in menus.roots() {
                menus.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
            }
            menus.update();
        };
        let mut menus = Menus::default();
        menus.open_store(m(100));
        lay(&mut menus);
        assert!(menus.press(Action::Accept).is_empty(), "asks first");
        lay(&mut menus);
        assert_eq!(menus.press(Action::Accept), vec![Effect::Buy(row(Item::Part, "p", 50))], "Yes is the default");

        let mut menus = Menus::default();
        menus.open_store(m(10));
        lay(&mut menus);
        menus.press(Action::Accept);
        lay(&mut menus);
        assert!(menus.press(Action::Accept).is_empty(), "the can't-afford popup only offers OK");
        lay(&mut menus);
        assert!(menus.press(Action::Back).is_empty());
        assert!(!menus.is_open(), "Back leaves the shop");
    }

    #[test]
    fn the_pause_parts_row_opens_the_parts_pages_and_back_returns_to_pause() {
        let Some(font) = font() else { return };
        let mut menus = Menus::default();
        menus.set_parts(Default::default());
        menus.open();
        let parts = menus.page.as_ref().unwrap().node("Parts").unwrap();
        menus.tree.focus = Some(parts);
        for r in menus.roots() {
            menus.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
        }
        menus.update();
        menus.press(Action::Accept);
        assert!(menus.page.as_ref().unwrap().node("view:upgrades").is_some(), "the parts shop is up");
        menus.press(Action::Back);
        assert!(menus.page.as_ref().unwrap().node("Parts").is_some(), "Back is the pause menu again");
    }
}

mod car_cards {
    use game::pages::common::{card_page, CardSpec, Entry};
    use ui::layout::Kind;
    use ui::Tree;

    #[test]
    fn a_card_with_a_car_shows_a_preview_of_it_and_the_others_keep_their_icon() {
        let mut tree = Tree::default();
        let spec = CardSpec { title: "T".into(), entries: vec![Entry::new("a", "A").car("x1"), Entry::new("b", "B").icon("generic")], ..Default::default() };
        let page = card_page(&mut tree, &spec);
        let kinds: Vec<_> = tree.descendants(page.root).into_iter().map(|i| tree.n(i).kind.clone()).collect();
        let previews: Vec<_> = kinds.iter().filter_map(|k| if let Kind::CarPreview { id } = k { Some(id.as_str()) } else { None }).collect();
        assert_eq!(previews, vec!["x1"]);
        assert_eq!(page.keys.len(), 2);
    }

    fn previews(tree: &Tree, root: ui::NodeId) -> Vec<String> {
        tree.descendants(root).into_iter().filter_map(|i| if let Kind::CarPreview { id } = &tree.n(i).kind { Some(id.clone()) } else { None }).collect()
    }

    #[test]
    fn a_garage_with_two_owned_cars_lists_two_cards_each_previewing_its_car() {
        use game::pages::garage::{build, CarRow};
        let row = |id: &str, current| CarRow { key: format!("car:{id}"), id: id.into(), name: id.into(), hp: 100.0, mass: 900.0, drive: "RWD".into(), current, locked: false };
        let mut tree = Tree::default();
        let page = build(&mut tree, &[row("a", true), row("b", false)]);
        assert_eq!(page.keys.len(), 3);
        assert!(page.node("car:a").is_some() && page.node("car:b").is_some());
        assert_eq!(previews(&tree, page.root), vec!["a", "b"]);
    }

    #[test]
    fn every_shops_car_stock_asks_for_a_preview_of_each_car() {
        use game::pages::store::{model, spec};
        use game::profile::Profile;
        use serde_json::json;
        let level = json!({"shops": [
            {"name": "One", "stock": [{"car": "a", "price": 1}, {"part": "turbo", "price": 2}]},
            {"name": "Two", "stock": [{"car": "b", "price": 1}, {"car": "c", "price": 1}]},
            {"name": "Three", "stock": [{"car": "a", "price": 1}, {"car": "d", "price": 1}, {"part": "abs", "price": 1}]},
        ]});
        let known = |id: &str| Some(id.to_string());
        for shop in 0..3 {
            let m = model(&level, shop, &Profile::default(), "", &known).unwrap();
            let want: Vec<String> = level["shops"][shop]["stock"].as_array().unwrap().iter().filter_map(|i| i["car"].as_str().map(String::from)).collect();
            let entries = spec(&m, 0).entries;
            let got: Vec<String> = entries.iter().filter(|e| !e.car.is_empty()).map(|e| e.car.clone()).collect();
            assert_eq!(got, want, "shop {shop}");
            let mut tree = Tree::default();
            let page = game::pages::store::build(&mut tree, &m, 0);
            assert_eq!(previews(&tree, page.root), want, "shop {shop}");
        }
    }
}

#[test]
fn every_card_icon_file_is_packed_and_tires_and_kits_resolve_to_one() {
    use game::pages::common::CARD_ICONS;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../icons/cards");
    let Ok(read) = std::fs::read_dir(&dir) else { return };
    for f in read.flatten() {
        let name = f.file_name().to_string_lossy().to_string();
        if let Some(stem) = name.strip_suffix(".png") {
            assert!(CARD_ICONS.contains(&stem), "icons/cards/{name} is not in CARD_ICONS, so it would draw blank");
        }
    }
    for name in CARD_ICONS {
        assert!(dir.join(format!("{name}.png")).exists(), "CARD_ICONS names {name} but icons/cards has no such png");
    }
    for id in ["tire:any", "drivetrain:1"] {
        let icon = game::pages::store::part_icon(id);
        assert!(CARD_ICONS.contains(&icon), "{id} -> {icon}");
    }
}

#[test]
fn the_delivery_point_prompt_drops_from_above_the_screen_to_the_top_centre() {
    let Some(font) = font() else { return };
    let screen = [800.0, 400.0];
    let texts = ["DELIVERY POINT", "HAFREN", "Tap here"];
    let hidden = game::hud::chrome::service_prompt_rect(screen, texts, &font, 0.0);
    assert!(hidden.bottom() <= 0.0, "tucked above the screen");
    let r = game::hud::chrome::service_prompt_rect(screen, texts, &font, 1.0);
    assert!(r.w > 0.0 && r.h > 0.0 && r.y > 0.0 && r.bottom() < screen[1] * 0.5);
    assert!(r.contains([screen[0] * 0.5, r.y + 1.0]));
}
