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
    for l in ["Resume", "Map", "Garage", "Parts", "Tune car", "Reset to road", "Photo Mode", "Settings"] {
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
    fn a_popup_takes_the_presses_until_it_is_answered() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Parts");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        assert!(m.is_open());
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        assert!(m.is_open());
        assert!(m.page.as_ref().unwrap().node("Resume").is_some());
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
}
