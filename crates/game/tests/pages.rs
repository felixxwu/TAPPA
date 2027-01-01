//! Menu pages: every registered page is navigable, popups are modal, and the pause, settings, loading and dialogue logic behave.

use game::pages::common::Intent;
use game::pages::confirm::{self, Action, ConfirmSpec};
use game::pages::loading::{self, Loading};
use game::pages::pause::{self, Pause, PauseEffect, PauseInput, PauseModel};
use game::pages::settings::{Settings, SettingsPage};
use game::pages::registry;
use ui::layout::Rect;
use ui::nav::{verify_pages, Action as Nav, Nav as N, Outcome};
use ui::{FontMetrics, Tree};

fn font() -> Option<FontMetrics> {
    let bytes = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn")?;
    Some(FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap())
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
    let page = pause::build(&mut tree, &PauseModel::run(), "Resume");
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("Resume"));
    for (key, to) in [(Nav::Up, "Photo Mode"), (Nav::Down, "Resume"), (Nav::Left, "Settings"), (Nav::Left, "Quit run"), (Nav::Up, "Photo Mode")] {
        let o = N::handle(&mut tree, nav, key);
        assert!(matches!(o, Outcome::Moved(n) if Some(n) == page.node(to)), "{key:?} goes to {to}");
    }
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("Photo Mode".into()));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("Resume".into()));
}

#[test]
fn the_pause_list_keeps_its_rows_and_the_game_shows_behind_it() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = pause::build(&mut tree, &PauseModel::run(), "Resume");
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    for l in ["Resume", "Map", "Reset to road", "Photo Mode", "Tune car", "Quit run", "Settings"] {
        assert!(page.node(l).is_some(), "{l}");
    }
    assert!(page.node("Car").is_none(), "a submenu of one row is that row");
    let mut d = ui::DrawList::default();
    ui::paint(&tree, page.root, &font, &mut d);
    let screen = d.quads.iter().filter(|q| q.rect[2] >= 1280.0 && q.rect[3] >= 720.0).count();
    assert_eq!(screen, 1, "only the dim backdrop covers the screen; no opaque panel hides the game");
}

#[test]
fn pause_state_machine_steps_through_its_pages() {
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
    assert!(s.go_back(false));
    assert!(!s.go_back(false));
    for (key, touch, parent) in [("frame_rate", false, SettingsPage::Display), ("camera", false, SettingsPage::Display), ("schemes", false, SettingsPage::Controls), ("reset", false, SettingsPage::Account)] {
        s.open(key);
        assert!(s.go_back(touch));
        assert_eq!(s.page, parent, "{key}");
        assert!(s.go_back(touch));
        assert_eq!(s.page, SettingsPage::List);
    }
    s.open("schemes");
    assert!(s.go_back(true));
    assert_eq!(s.page, SettingsPage::List, "a phone opens the touch layouts straight from the list");
}

#[test]
fn the_frame_rate_page_holds_the_fps_cap_options() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = game::pages::settings::build(&mut tree, SettingsPage::FrameRate, &Default::default());
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    for (v, _, _) in game::pages::settings::FPS_OPTIONS {
        assert!(page.node(&format!("option:{v}")).is_some(), "{v} FPS option");
    }
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press(format!("option:{}", game::pages::settings::SettingsModel::default().fps)), "opens on the option in use");
}

#[test]
fn an_option_without_a_hint_leaves_no_empty_line_under_its_name() {
    use game::pages::settings::{FPS_OPTIONS, SCHEME_OPTIONS};
    for (page, options) in [(SettingsPage::FrameRate, &FPS_OPTIONS[..]), (SettingsPage::Schemes, &SCHEME_OPTIONS[..])] {
        let mut tree = Tree::new();
        game::pages::settings::build(&mut tree, page, &Default::default());
        for (_, name, hint) in options {
            let label = tree.nodes.iter().find(|n| matches!(&n.kind, ui::layout::Kind::Label { text, .. } if text.eq_ignore_ascii_case(name))).unwrap();
            assert_eq!(tree.n(label.parent.unwrap()).children.len(), if hint.is_empty() { 1 } else { 2 }, "{name}");
        }
    }
}

#[test]
fn a_popup_is_modal_refuses_a_second_and_back_picks_its_back_action() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let spec = ConfirmSpec {
        title: "Quit?".into(),
        body: "Really?".into(),
        stats: Vec::new(),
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
    let mut spec = confirm::wipe_progress("body");
    spec.actions[0].disabled = true;
    let page = confirm::build(&mut tree, &spec);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("wipe"));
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
    let Some((mut tree, page, nav)) = settings_page(SettingsPage::Bindings) else { return };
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
    assert_eq!(tree.focus, page.node("dev_weather"));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("dev_weather".into()));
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

#[test]
fn the_landscape_row_shows_only_where_it_works_and_is_reachable_by_nav() {
    let Some(font) = font() else { return };
    let build = |can| {
        let mut tree = Tree::new();
        let m = game::pages::settings::SettingsModel { can_landscape: can, ..Default::default() };
        let page = game::pages::settings::build(&mut tree, SettingsPage::Display, &m);
        tree.layout(page.root, Rect::new(0.0, 0.0, 400.0, 720.0), &font);
        let nav = N::of(&tree, page.root).unwrap();
        N::update(&mut tree, nav);
        (tree, page, nav)
    };
    assert!(build(false).1.node("landscape").is_none());
    let (mut tree, page, nav) = build(true);
    let button = page.node("landscape");
    assert!(button.is_some());
    for _ in 0..20 {
        if tree.focus == button {
            break;
        }
        N::handle(&mut tree, nav, Nav::Down);
    }
    assert_eq!(tree.focus, button);
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("landscape".into()));
}

#[test]
fn the_display_toggles_are_reachable_by_nav() {
    let Some(font) = font() else { return };
    for key in ["frame_rate", "camera", "racing_line", "mirror", "trap_flash", "steer_assist"] {
        let mut tree = Tree::new();
        let page = game::pages::settings::build(&mut tree, SettingsPage::Display, &Default::default());
        tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
        let nav = N::of(&tree, page.root).unwrap();
        N::update(&mut tree, nav);
        let button = page.node(key);
        assert!(button.is_some(), "{key}");
        for _ in 0..20 {
            if tree.focus == button {
                break;
            }
            N::handle(&mut tree, nav, Nav::Down);
        }
        assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press(key.into()));
    }
}

mod menus {
    use super::*;
    use game::pages::menu_sound::MenuSound;
    use game::pages::menus::{Effect, Menus};
    use game::pages::settings::AccountModel;

    fn laid_out(m: &mut Menus, font: &FontMetrics) {
        m.update();
        for r in m.roots() {
            m.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 720.0), font);
        }
    }

    fn fake_probe() -> Vec<game::pages::settings::DeviceReport> {
        vec![game::pages::settings::DeviceReport { name: "Test wheel".into(), lines: vec!["Axes (1)".into(), "  axis 0:48: Unmapped".into(), "Buttons (0)".into()] }]
    }

    #[test]
    fn input_devices_list_every_device_and_open_a_report_by_keyboard_and_back_steps_out() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.probe = Some(fake_probe);
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "controls");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "devices");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        assert_eq!(m.settings.page, SettingsPage::Devices);
        for key in ["device:0", "device:1", "device:2", "refresh_devices"] {
            assert!(m.page.as_ref().unwrap().node(key).is_some(), "{key} is listed (keyboard, mouse, the probed wheel)");
        }
        focus(&mut m, "device:2");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        assert_eq!(m.settings.page, SettingsPage::Device(2));
        let page = m.page.as_ref().unwrap();
        let rows = page.keys.iter().filter(|(_, k)| k == "info").count();
        assert_eq!(rows, 3, "one row per report line, each reachable by up/down");
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert_eq!(m.settings.page, SettingsPage::Devices);
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert_eq!(m.settings.page, SettingsPage::Controls);
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert_eq!(m.settings.page, SettingsPage::List);
    }

    #[test]
    fn the_racing_line_choices_are_picked_by_keyboard_or_pad_and_back_returns_to_display() {
        use game::world_systems::run::game::RACING_LINES;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        for key in ["Settings", "display", "racing_line"] {
            laid_out(&mut m, &font);
            focus(&mut m, key);
            m.press(Nav::Accept);
        }
        for (choice, name) in RACING_LINES {
            laid_out(&mut m, &font);
            focus(&mut m, &format!("option:{}", choice as i64));
            assert_eq!(m.press(Nav::Accept), vec![Effect::RacingLine(choice as i64)], "{name}");
        }
        laid_out(&mut m, &font);
        m.press(Nav::Back);
        assert_eq!(m.settings.page, SettingsPage::Display);
    }

    #[test]
    fn force_feedback_slider_is_reachable_by_keyboard_and_steps_the_scale() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "controls");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "wheel");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "ffb");
        let before = m.model.ffb;
        let fx = m.press(Nav::Right);
        assert_eq!(fx.len(), 1);
        assert!(matches!(fx[0], game::pages::menus::Effect::FfbScale(v) if v > before));
        assert!(m.model.ffb > before);
    }

    #[test]
    fn the_controls_menu_has_a_submenu_each_for_bindings_wheel_and_devices_and_every_setting_is_keyboard_reachable() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "controls");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        for key in ["bindings", "wheel", "devices", "manual_gearbox"] {
            assert!(m.page.as_ref().unwrap().node(key).is_some(), "{key} is on the Controls menu");
        }
        assert!(m.page.as_ref().unwrap().node("ffb").is_none(), "the wheel sliders live in their own submenu");
        for (sub, keys) in [("bindings", vec!["reset_bindings", "keyboard:accelerate"]), ("wheel", vec!["wheel_setup", "ffb", "ffb_damper", "ffb_rumble", "ffb_invert", "wheel_lock", "pedal_deadzone", "wheel_linearity"]), ("devices", vec!["refresh_devices"])] {
            focus(&mut m, sub);
            m.press(Nav::Accept);
            laid_out(&mut m, &font);
            for key in keys {
                assert!(m.page.as_ref().unwrap().node(key).is_some(), "{key} is in the {sub} submenu");
            }
            m.press(Nav::Back);
            laid_out(&mut m, &font);
            assert!(m.page.as_ref().unwrap().node("bindings").is_some(), "back from {sub} returns to the Controls menu");
        }
        focus(&mut m, "wheel");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        let before = m.model.ffb_invert;
        focus(&mut m, "ffb_invert");
        let fx = m.press(Nav::Accept);
        assert_eq!(fx, vec![Effect::FfbInvert(!before)]);
        for (key, check) in [("wheel_linearity", 1usize), ("wheel_lock", 2), ("pedal_deadzone", 3)] {
            laid_out(&mut m, &font);
            focus(&mut m, key);
            let fx = m.press(if check == 2 { Nav::Left } else { Nav::Right });
            assert_eq!(fx.len(), 1, "{key} steps by keyboard");
            assert!(matches!((check, &fx[0]), (1, Effect::WheelLinearity(_)) | (2, Effect::WheelLock(_)) | (3, Effect::PedalDeadzone(_))));
        }
    }

    #[test]
    fn the_force_feedback_slider_spends_a_third_of_its_travel_below_ten_percent() {
        assert!(game::persist::ffb_scale_of(0.3) < 0.1);
        assert_eq!(game::persist::ffb_scale_of(0.0), 0.0);
        assert_eq!(game::persist::ffb_scale_of(1.0), 1.0);
    }

    #[test]
    fn the_gearbox_toggle_on_the_controls_page_is_keyboard_reachable_and_flips_the_setting() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "controls");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "manual_gearbox");
        assert_eq!(m.press(Nav::Accept), vec![Effect::ManualGearbox(true)]);
        laid_out(&mut m, &font);
        focus(&mut m, "manual_gearbox");
        assert_eq!(m.press(Nav::Accept), vec![Effect::ManualGearbox(false)]);
    }

    #[test]
    fn resetting_the_tune_page_returns_each_slider_to_the_cars_own_default() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.tune_default = [0.05, 0.0, -0.1, 0.0];
        m.tune = [0.5, 0.5, 0.5, 0.2];
        m.open();
        laid_out(&mut m, &font);
        open_tune(&mut m, &font);
        focus(&mut m, "reset");
        let fx = m.press(Nav::Accept);
        assert_eq!(m.tune, [0.05, 0.0, -0.1, 0.0]);
        assert_eq!(fx, vec![Effect::Tune("grip_balance".into(), 0.05), Effect::Tune("brake_bias".into(), 0.0), Effect::Tune("aero_balance".into(), -0.1), Effect::Tune("torque_split".into(), 0.0)]);
    }

    #[test]
    fn an_all_wheel_drive_car_gets_a_torque_split_slider_that_steps_by_keyboard() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.tune_split = game::pages::tune::Split::Open(0.5);
        m.open();
        laid_out(&mut m, &font);
        open_tune(&mut m, &font);
        focus(&mut m, "torque_split");
        let fx = m.press(Nav::Right);
        assert!(matches!(&fx[..], [Effect::Tune(k, v)] if k == "torque_split" && *v > 0.0));
    }

    #[test]
    fn pressing_on_at_the_end_of_a_tune_slider_does_not_refit_the_car_again() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        open_tune(&mut m, &font);
        focus(&mut m, "brake_bias");
        let refits = (0..100).filter(|_| !m.press(Nav::Right).is_empty()).count();
        assert!((1..100).contains(&refits), "{refits} refits in 100 presses");
        assert_eq!(m.press(Nav::Right), vec![]);
    }

    #[test]
    fn a_locked_torque_split_shows_a_hint_instead_of_a_slider() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.tune_split = game::pages::tune::Split::Locked;
        m.open();
        laid_out(&mut m, &font);
        open_tune(&mut m, &font);
        assert!(m.page.as_ref().unwrap().node("torque_split").is_none());
    }

    #[test]
    fn a_car_without_downforce_gets_a_hint_instead_of_the_aero_slider_and_the_focus_skips_it() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.tune = [0.0, 0.0, 0.4, 0.0];
        m.tune_aero = false;
        m.open();
        laid_out(&mut m, &font);
        open_tune(&mut m, &font);
        assert!(m.page.as_ref().unwrap().node("aero_balance").is_none());
        focus(&mut m, "brake_bias");
        m.press(Nav::Down);
        assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node("reset"));
        assert_eq!(m.tune[2], 0.4, "the saved value waits for downforce");
    }

    #[test]
    fn the_pause_menu_opens_the_tune_page_whose_sliders_step_by_keyboard_and_back_returns_to_it() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Tune car");
        assert!(m.press(Nav::Accept).is_empty());
        laid_out(&mut m, &font);
        for key in ["grip_balance", "brake_bias", "aero_balance", "reset"] {
            assert!(m.page.as_ref().unwrap().node(key).is_some(), "{key} is on the tune page");
        }
        assert!(m.page.as_ref().unwrap().node("engine_detune").is_none());
        assert!(m.page.as_ref().unwrap().node("torque_split").is_none(), "the split slider is for all-wheel drive only");
        for key in ["grip_balance", "brake_bias", "aero_balance"] {
            focus(&mut m, key);
            let fx = m.press(Nav::Right);
            assert!(matches!(&fx[..], [Effect::Tune(k, v)] if k == key && *v > 0.0), "{key} steps right by keyboard");
            laid_out(&mut m, &font);
        }
        focus(&mut m, "reset");
        let fx = m.press(Nav::Accept);
        assert_eq!(fx.len(), 4);
        assert!(fx.iter().all(|e| matches!(e, Effect::Tune(_, v) if *v == 0.0)));
        assert_eq!(m.tune, [0.0; 4]);
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert!(m.page.as_ref().unwrap().node("Tune car").is_some_and(|n| m.tree.focus == Some(n)), "back returns to the row that opened it");
        assert!(m.page.as_ref().unwrap().node("Resume").is_some(), "on the pause menu");
        assert!(m.is_open());
    }

    #[test]
    fn tuning_from_the_ready_screen_comes_back_to_it_and_closes_when_the_stage_starts() {
        let mut m = Menus::default();
        let open = |m: &mut Menus| {
            m.open_run(super::ready_page(&super::sample_ready(1)));
            m.press(Nav::Left);
            assert_eq!(m.press(Nav::Accept), vec![]);
            assert!(m.page.as_ref().unwrap().node("grip_balance").is_some(), "the tune page is up");
            assert!(m.painted().is_none(), "the panels are not drawn over it");
            assert!(!m.shows_world(), "the tune page is dimmed and blurred like any menu");
        };
        open(&mut m);
        assert_eq!(m.press(Nav::Back), vec![]);
        assert!(m.painted().is_some() && m.shows_world());
        assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node("tune"));
        open(&mut m);
        m.close_run();
        assert!(!m.is_open(), "the stage started, so the menu goes");
        m.open();
        m.press(Nav::Back);
        assert!(!m.is_open(), "the pause menu is not left thinking it came from the run");
    }

    #[test]
    fn the_world_stays_sharp_under_the_speed_trap_flight() {
        use game::pages::intro::Intro;
        let mut m = Menus::default();
        let intro = Intro::Traps { stage: 1, stages: 5, trap: 1, traps: 3, mph: 80, deal: false };
        m.open_run(game::pages::run::RunPage { intro: Some(intro), entries: vec![game::pages::common::Entry::new("go", "Skip")], ..Default::default() });
        assert!(m.shows_world());
    }

    #[test]
    fn the_car_submenu_holds_tune_change_and_upgrades_and_back_returns_to_pause() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.pause_model = PauseModel { extras: ["Change car", "Upgrades", "Leave free roam"].map(String::from).to_vec(), ..Default::default() };
        m.open();
        laid_out(&mut m, &font);
        let page = m.page.as_ref().unwrap();
        assert!(page.node("Car").is_some());
        for hidden in ["Tune car", "Change car", "Upgrades"] {
            assert!(page.node(hidden).is_none(), "{hidden} moved into the Car submenu");
        }
        assert!(page.node("Map").is_some(), "every pause menu has the Map row");
        focus(&mut m, "Car");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        for row in ["Tune car", "Change car", "Upgrades"] {
            assert!(m.page.as_ref().unwrap().node(row).is_some(), "{row} in the Car submenu");
        }
        focus(&mut m, "Change car");
        assert_eq!(m.press(Nav::Accept), vec![Effect::RunKey("Change car".into())]);
    }

    #[test]
    fn wheel_damping_slider_is_reachable_by_keyboard_and_steps_the_damper() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "controls");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "wheel");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "ffb_damper");
        let before = m.model.ffb_damper;
        let fx = m.press(Nav::Right);
        assert_eq!(fx.len(), 1);
        assert!(matches!(fx[0], game::pages::menus::Effect::FfbDamper(v) if v > before));
        laid_out(&mut m, &font);
        focus(&mut m, "ffb_rumble");
        let before = m.model.ffb_rumble;
        let fx = m.press(Nav::Left);
        assert!(matches!(fx[..], [game::pages::menus::Effect::FfbRumble(v)] if v < before), "the road feel slider steps by keyboard");
    }

    #[test]
    fn a_failed_wheel_open_offers_retry_or_no_wheel_by_keyboard_and_back_drops_the_wheel() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let open = || {
            let mut m = Menus::default();
            assert!(m.show_ffb_failed("Access is denied"));
            laid_out(&mut m, &font);
            m
        };
        let mut m = open();
        assert!(!m.show_ffb_failed("again"), "a second warning does not stack over the first");
        assert_eq!(m.press(Nav::Accept), vec![Effect::FfbRetry], "Retry is focused first");
        assert!(!m.is_open(), "choosing closes the menu");
        let mut m = open();
        assert_eq!(m.press(Nav::Back), vec![Effect::FfbWheelOff]);
    }

    #[test]
    fn a_wheel_that_opens_later_dismisses_its_own_warning_and_only_that() {
        let mut m = Menus::default();
        assert!(m.show_ffb_failed("Access is denied"));
        m.dismiss_ffb_failed();
        assert!(!m.is_open());
        m.show_notice("Not yet");
        m.dismiss_ffb_failed();
        assert!(m.is_open(), "another popup stays");
    }

    #[test]
    fn the_wheel_wizard_runs_in_the_menu_and_hands_back_the_saved_config() {
        use game::input::wheel::{WheelButton, WheelConfig};
        use game::pages::menus::Effect;
        let mut m = Menus::default();
        m.open();
        m.start_wheel_setup();
        assert!(m.wheel_setup_active());
        for (c, v) in [("s", 0.0), ("t", 1.0), ("b", -1.0)] {
            m.wheel_axis(c, v);
        }
        let advance = |m: &mut Menus| m.wheel_key("wheel_next");
        assert!(advance(&mut m).is_empty());
        m.wheel_axis("s", -0.9);
        assert!(advance(&mut m).is_empty());
        m.wheel_axis("s", 0.9);
        assert!(advance(&mut m).is_empty());
        m.wheel_axis("s", 0.0);
        m.wheel_axis("t", -1.0);
        assert!(advance(&mut m).is_empty());
        m.wheel_axis("t", 1.0);
        m.wheel_axis("b", 0.8);
        assert!(advance(&mut m).is_empty());
        assert!(advance(&mut m).is_empty(), "no handbrake pulled: skipped");
        assert!(advance(&mut m).is_empty(), "no clutch pressed: skipped");
        for (i, _) in WheelButton::ALL.iter().enumerate() {
            assert!(m.wheel_setup_active());
            let fx = m.wheel_press(&format!("btn{i}"));
            if i + 1 < WheelButton::ALL.len() {
                assert!(fx.is_empty());
            } else {
                let [Effect::WheelConfig(json)] = &fx[..] else { panic!("the last button finishes: {fx:?}") };
                let c = WheelConfig::from_json(json).unwrap();
                assert_eq!(c.buttons.len(), WheelButton::ALL.len());
                assert!(c.steer.is_some() && c.throttle.is_some() && c.brake.is_some());
            }
        }
        assert!(!m.wheel_setup_active(), "finished");
    }

    #[test]
    fn cancelling_the_wheel_wizard_drops_it_and_a_stray_press_does_nothing() {
        let mut m = Menus::default();
        m.open();
        assert!(m.wheel_press("x").is_empty() && !m.wheel_setup_active());
        m.start_wheel_setup();
        assert!(m.wheel_key("wheel_cancel").is_empty());
        assert!(!m.wheel_setup_active());
        assert!(m.wheel_press("x").is_empty());
    }

    #[test]
    fn the_wheel_wizard_takes_presses_but_lets_go_of_a_button_held_since_before_it_opened() {
        let mut m = Menus::default();
        m.open();
        assert!(!m.wheel_setup_takes_button(true), "without the wizard a press drives the menus");
        m.start_wheel_setup();
        assert!(m.wheel_setup_takes_button(true));
        assert!(!m.wheel_setup_takes_button(false), "the button that opened the wizard must still be released, or it stays held in the car");
    }

    #[test]
    fn the_wheel_wizard_popup_is_keyboard_navigable_next_is_first_and_back_cancels() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        m.start_wheel_setup();
        laid_out(&mut m, &font);
        m.press(Nav::Back);
        assert!(!m.wheel_setup_active(), "Back is Cancel");
        m.start_wheel_setup();
        laid_out(&mut m, &font);
        m.press(Nav::Accept);
        assert!(m.wheel_setup_active(), "Next with nothing reported asks again instead of closing");
    }

    fn heard(m: &mut Menus, a: Nav) -> Vec<MenuSound> {
        m.press(a);
        m.take_sounds()
    }

    fn in_audio_settings() -> Option<(Menus, FontMetrics)> {
        let font = font()?;
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        focus(&mut m, "audio");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        m.take_sounds();
        Some((m, font))
    }

    #[test]
    fn moving_confirming_and_going_back_each_have_a_sound_and_the_ends_of_a_list_are_silent() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.toggle();
        laid_out(&mut m, &font);
        assert_eq!(m.take_sounds(), [MenuSound::Confirm], "opening");
        assert_eq!(heard(&mut m, Nav::Up), [MenuSound::Move]);
        focus(&mut m, "Settings");
        assert_eq!(heard(&mut m, Nav::Accept), [MenuSound::Confirm]);
        laid_out(&mut m, &font);
        assert_eq!(heard(&mut m, Nav::Up), [], "a held key at the top would buzz");
        assert_eq!(heard(&mut m, Nav::Back), [MenuSound::Back]);
        laid_out(&mut m, &font);
        m.toggle();
        assert!(!m.is_open());
        assert_eq!(m.take_sounds(), [MenuSound::Back], "closing");
        assert_eq!(heard(&mut m, Nav::Accept), [], "no menu, no sound");
    }

    #[test]
    fn the_effects_slider_is_reached_and_moved_by_key_or_pad_and_is_blocked_at_its_end() {
        let Some((mut m, font)) = in_audio_settings() else { return };
        let effects = m.page.as_ref().unwrap().node("effects").unwrap();
        for _ in 0..5 {
            if m.tree.focus == Some(effects) {
                break;
            }
            m.press(Nav::Down);
        }
        assert_eq!(m.tree.focus, Some(effects));
        m.take_sounds();
        assert_eq!(heard(&mut m, Nav::Right), [MenuSound::Blocked]);
        let fx = m.press(Nav::Left);
        assert!(matches!(fx[..], [Effect::Effects(v)] if v < 1.0), "{fx:?}");
        assert_eq!(m.take_sounds(), [MenuSound::Slider]);
        laid_out(&mut m, &font);
        assert_eq!(heard(&mut m, Nav::Accept), [MenuSound::Blocked], "a slider has nothing to accept");
    }

    #[test]
    fn the_engine_slider_is_reached_and_moved_by_key_or_pad_between_music_and_effects() {
        let Some((mut m, font)) = in_audio_settings() else { return };
        let node = |m: &Menus, key: &str| m.page.as_ref().unwrap().node(key);
        let engine = node(&m, "engine");
        focus(&mut m, "music");
        m.press(Nav::Down);
        assert_eq!(m.tree.focus, engine);
        let start = m.model.engine;
        let fx = m.press(Nav::Left);
        assert!(matches!(fx[..], [Effect::Engine(v)] if v < start), "{fx:?}");
        laid_out(&mut m, &font);
        let lower = m.model.engine;
        let fx = m.press(Nav::Right);
        assert!(matches!(fx[..], [Effect::Engine(v)] if v > lower), "{fx:?}");
        laid_out(&mut m, &font);
        m.press(Nav::Down);
        assert_eq!(m.tree.focus, node(&m, "effects"));
        m.press(Nav::Up);
        assert_eq!(m.tree.focus, node(&m, "engine"));
        let track = m.tree.n(node(&m, "engine").unwrap()).rect;
        let fx = m.pointer_down([track.x + track.w * 0.25, track.center()[1]]);
        assert!(matches!(fx[..], [Effect::Engine(v)] if v < 0.5), "{fx:?}");
        m.press(Nav::Back);
        assert!(node(&m, "audio").is_some());
    }

    #[test]
    fn audio_reset_to_defaults_is_reached_on_a_phone_and_sets_all_four_sliders_by_key_pad_or_pointer() {
        let Some((mut m, font)) = in_audio_settings() else { return };
        let phone = |m: &mut Menus| {
            m.update();
            for r in m.roots() {
                m.tree.layout(r, Rect::new(0.0, 0.0, 844.0, 390.0), &font);
            }
        };
        let defaults = game::pages::settings::SettingsModel::default();
        let changed = game::pages::settings::SettingsModel { master: 0.9, music: 0.9, engine: 0.9, effects: 0.2, ..defaults.clone() };
        let want = [Effect::Master(defaults.master), Effect::Music(defaults.music), Effect::Engine(defaults.engine), Effect::Effects(defaults.effects)];
        let node = |m: &Menus, key: &str| m.page.as_ref().unwrap().node(key).unwrap();
        let levels = |m: &Menus| [m.model.master, m.model.music, m.model.engine, m.model.effects];
        m.model = changed.clone();
        phone(&mut m);
        for _ in 0..4 {
            m.press(Nav::Down);
            phone(&mut m);
        }
        let reset = node(&m, "reset_audio");
        assert_eq!(m.tree.focus, Some(reset));
        phone(&mut m);
        let button = m.tree.n(reset).rect;
        assert!(button.y >= 0.0 && button.bottom() <= m.tree.n(node(&m, "back")).rect.y, "{button:?} is on screen");
        m.take_sounds();
        assert_eq!(m.press(Nav::Accept), want);
        assert_eq!(m.take_sounds(), [MenuSound::Confirm]);
        assert_eq!(levels(&m), [defaults.master, defaults.music, defaults.engine, defaults.effects]);
        phone(&mut m);
        assert_eq!(m.tree.focus, Some(node(&m, "reset_audio")), "the focus stays on the button");

        m.model = changed;
        let at = m.tree.n(node(&m, "reset_audio")).rect.center();
        let mut fx = m.pointer_down(at);
        fx.extend(m.pointer_up(at));
        assert_eq!(fx, want);
    }

    #[test]
    fn a_pointer_moves_slides_and_confirms_with_the_same_sounds() {
        let Some((mut m, font)) = in_audio_settings() else { return };
        let track = m.tree.n(m.page.as_ref().unwrap().node("music").unwrap()).rect;
        let at = |part: f32| [track.x + track.w * part, track.center()[1]];
        m.pointer_down(at(0.25));
        assert_eq!(m.take_sounds(), [MenuSound::Slider], "one press, one sound");
        laid_out(&mut m, &font);
        m.pointer_move(at(0.75));
        assert_eq!(m.take_sounds(), [MenuSound::Slider]);
        laid_out(&mut m, &font);
        m.pointer_move(at(0.75));
        assert_eq!(m.take_sounds(), [], "holding still");
        m.pointer_up(at(0.75));

        let held = m.tree.n(m.page.as_ref().unwrap().node("effects").unwrap()).rect;
        m.pointer_down([held.right() - 1.0, held.center()[1]]);
        m.pointer_up([held.right() - 1.0, held.center()[1]]);
        assert_eq!(m.take_sounds(), [MenuSound::Move], "a slider already there only takes the focus");
        laid_out(&mut m, &font);
        m.pointer_down([held.right() - 1.0, held.center()[1]]);
        m.pointer_up([held.right() - 1.0, held.center()[1]]);
        assert_eq!(m.take_sounds(), [MenuSound::Move], "pressing the focused slider where it already is");

        m.press(Nav::Back);
        laid_out(&mut m, &font);
        focus(&mut m, "audio");
        m.take_sounds();
        let display = m.tree.n(m.page.as_ref().unwrap().node("display").unwrap()).rect.center();
        m.pointer_down(display);
        m.pointer_up(display);
        assert_eq!(m.take_sounds(), [MenuSound::Confirm], "one tap, one sound");
    }

    #[test]
    fn a_tap_that_only_selects_a_list_row_moves_once_and_the_next_tap_is_heard_as_its_action() {
        let font = ui::text::test_font(8.0);
        let mut m = Menus::default();
        m.open_run(list(rows(3)));
        laid_out(&mut m, &font);
        m.take_sounds();
        let at = m.tree.n(m.page.as_ref().unwrap().node("r1").unwrap()).rect.center();
        m.pointer_down(at);
        assert_eq!(m.take_sounds(), [], "nothing until it is let go");
        m.pointer_up(at);
        assert_eq!(m.take_sounds(), [MenuSound::Move]);
        m.pointer_down(at);
        m.pointer_up(at);
        assert_eq!(m.take_sounds(), [MenuSound::Confirm]);
    }

    #[test]
    fn every_button_that_goes_back_sounds_like_back() {
        let Some((mut m, font)) = in_audio_settings() else { return };
        focus(&mut m, "back");
        assert_eq!(heard(&mut m, Nav::Accept), [MenuSound::Back], "a settings page");
        laid_out(&mut m, &font);

        let mut m = Menus::default();
        m.pause_model = PauseModel { extras: vec!["Upgrades".into()], ..Default::default() };
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, pause::CAR_MENU);
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, pause::CAR_MENU);
        m.take_sounds();
        assert_eq!(heard(&mut m, Nav::Accept), [MenuSound::Back], "the car menu");

        let mut m = Menus::default();
        open_settings(&mut m, &font);
        focus(&mut m, "account");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "reset");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "wipe");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        assert!(m.popup_up());
        m.take_sounds();
        assert_eq!(heard(&mut m, Nav::Accept), [MenuSound::Back], "a popup's cancel");
    }

    #[test]
    fn a_new_key_binding_confirms() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_controls(&mut m, &font);
        focus(&mut m, "keyboard:handbrake");
        m.press(Nav::Accept);
        assert!(m.is_capturing());
        m.take_sounds();
        m.capture(game::input::actions::Ev::Key(76));
        assert_eq!(m.take_sounds(), [MenuSound::Confirm]);
    }

    #[test]
    fn a_join_code_letter_on_the_keypad_moves() {
        let font = ui::text::test_font(8.0);
        let mut m = Menus::default();
        m.open_run(game::pages::join_code::page("", 0));
        laid_out(&mut m, &font);
        for key in ["type:q", "type:back"] {
            focus(&mut m, key);
            m.take_sounds();
            assert_eq!(heard(&mut m, Nav::Accept), [MenuSound::Move], "{key}");
        }
    }

    #[test]
    fn a_card_row_has_speed_only_while_it_slides() {
        let font = ui::text::test_font(8.0);
        let mut m = Menus::default();
        let cards = || ["a", "b"].map(|k| game::pages::common::Entry::new(k, k).icon("generic")).to_vec();
        let page = || game::pages::run::RunPage { id: "Draft".into(), entries: cards(), ..Default::default() };
        m.open_run(page());
        laid_out(&mut m, &font);
        let row = m.page.as_ref().unwrap().carousel.unwrap();
        let tick = |m: &mut Menus| {
            m.glide_tick(0.01);
            laid_out(m, &font);
            m.measure_speeds(0.01);
            m.tree.n(row).speed[0]
        };
        assert_eq!(tick(&mut m), 0.0);
        m.press(ui::nav::Action::Right);
        tick(&mut m);
        assert!(tick(&mut m) < 0.0);
        m.open_run(page());
        assert_eq!(tick(&mut m), 0.0, "a rebuilt page has not moved");
        m.press(ui::nav::Action::Left);
        tick(&mut m);
        assert!(tick(&mut m) > 0.0);
        let rest = (0..100).map(|_| tick(&mut m)).last();
        assert_eq!(rest, Some(0.0));
    }

    #[test]
    fn picking_another_card_moves_and_picking_it_again_confirms() {
        let font = ui::text::test_font(8.0);
        let mut m = Menus::default();
        let cards = ["a", "b"].map(|k| game::pages::common::Entry::new(k, k).icon("generic")).to_vec();
        m.open_run(game::pages::run::RunPage { id: "Draft".into(), entries: cards, ..Default::default() });
        laid_out(&mut m, &font);
        let second = m.page.as_ref().unwrap().node("b").unwrap();
        let at = m.tree.n(second).rect.center();
        m.pointer_down(at);
        m.pointer_up(at);
        assert_eq!(m.take_sounds(), [MenuSound::Move]);
        for _ in 0..100 {
            m.glide_tick(0.01);
            laid_out(&mut m, &font);
        }
        let at = m.tree.n(second).rect.center();
        m.pointer_down(at);
        m.pointer_up(at);
        assert_eq!(m.take_sounds(), [MenuSound::Confirm]);
    }

    #[test]
    fn text_entry_confirms_and_a_step_row_slides_sideways_and_refuses_accept() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        focus(&mut m, "account");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "email");
        m.take_sounds();
        assert_eq!(heard(&mut m, Nav::Accept), [MenuSound::Confirm]);
        assert_eq!(heard(&mut m, Nav::Accept), [MenuSound::Confirm]);

        let mut m = Menus::default();
        m.open_run(list(vec![game::pages::common::Entry::new("part:x", "X").value("Off", ui::theme::Role::Dim).kind(game::pages::common::Row::Step)]));
        laid_out(&mut m, &font);
        focus(&mut m, "part:x");
        assert_eq!(heard(&mut m, Nav::Left), [MenuSound::Slider]);
        assert_eq!(heard(&mut m, Nav::Accept), [MenuSound::Blocked]);
    }

    #[test]
    fn a_repeated_sound_waits_its_gap_and_each_kind_plays_once_a_frame() {
        use game::pages::menu_sound::{Gate, GAPS};
        let mut gate = Gate::default();
        let (mov, blocked) = (MenuSound::Move, MenuSound::Blocked);
        assert_eq!(gate.pass(vec![mov, mov, blocked, blocked], 10.0), [mov, blocked]);
        let soon = 10.0 + GAPS.repeat_s * 0.5;
        assert_eq!(gate.pass(vec![mov, blocked, MenuSound::Back], soon), [MenuSound::Back]);
        let later = 10.0 + GAPS.repeat_s * 1.01;
        assert!(later < 10.0 + GAPS.blocked_s);
        assert_eq!(gate.pass(vec![mov, blocked], later), [mov]);
        assert_eq!(gate.pass(vec![blocked], 10.0 + GAPS.blocked_s * 1.01), [blocked]);
    }

    fn open_tune(m: &mut Menus, font: &FontMetrics) {
        focus(m, "Tune car");
        m.press(Nav::Accept);
        laid_out(m, font);
    }

    fn focus(m: &mut Menus, key: &str) {
        let n = m.page.as_ref().unwrap().node(key).unwrap();
        m.tree.focus = Some(n);
    }

    #[test]
    fn run_screens_send_their_cards_to_the_host_and_only_subscreens_have_a_back() {
        use game::pages::common::Entry;
        use game::pages::run::RunPage;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        let cards = vec![Entry::new("start", "New run"), Entry::new("shop", "Shop")];
        m.open_run(RunPage { title: "Rally".into(), entries: cards.clone(), ..Default::default() });
        laid_out(&mut m, &font);
        assert!(m.run_up());
        assert_eq!(m.press(Nav::Back), vec![], "the main screen can't be backed out of");
        assert!(m.run_up());
        assert_eq!(m.press(Nav::Accept), vec![Effect::RunKey("start".into())]);
        focus(&mut m, "shop");
        assert_eq!(m.press(Nav::Accept), vec![Effect::RunKey("shop".into())]);
        m.open_run(RunPage { title: "Shop".into(), entries: cards, back_key: Some("back".into()), ..Default::default() });
        laid_out(&mut m, &font);
        assert_eq!(m.press(Nav::Back), vec![Effect::RunKey("back".into())]);
    }

    fn list(rows: Vec<game::pages::common::Entry>) -> game::pages::run::RunPage {
        let footer = vec![game::pages::common::Entry::new("back", "Back")];
        game::pages::run::RunPage { id: "Parts".into(), title: "Parts".into(), entries: rows, list: true, footer, back_key: Some("back".into()), ..Default::default() }
    }

    fn rows(n: usize) -> Vec<game::pages::common::Entry> {
        (0..n).map(|i| game::pages::common::Entry::new(&format!("r{i}"), "row")).collect()
    }

    fn at(m: &Menus) -> Option<String> {
        m.page.as_ref().unwrap().keys.iter().find(|(n, _)| Some(*n) == m.tree.focus).map(|(_, k)| k.clone())
    }

    fn in_view(m: &Menus, key: &str) -> bool {
        let n = m.page.as_ref().unwrap().node(key).unwrap();
        let view = m.tree.ancestors(n).find(|&a| matches!(m.tree.n(a).kind, ui::layout::Kind::Scroll { .. })).unwrap();
        m.tree.n(view).rect.contains(m.tree.n(n).rect.center())
    }

    #[test]
    fn a_list_walks_its_rows_into_the_footer_scrolling_and_keeps_its_cursor() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open_run(list(rows(30)));
        laid_out(&mut m, &font);
        assert_eq!(at(&m).as_deref(), Some("r0"));
        for _ in 0..29 {
            m.press(Nav::Down);
            laid_out(&mut m, &font);
        }
        assert_eq!(at(&m).as_deref(), Some("r29"));
        assert!(in_view(&m, "r29") && !in_view(&m, "r0"));
        m.open_run(list(rows(30)));
        laid_out(&mut m, &font);
        assert_eq!(at(&m).as_deref(), Some("r29"), "a rebuild keeps the cursor");
        assert!(in_view(&m, "r29"), "and the scroll");
        m.press(Nav::Down);
        assert_eq!(at(&m).as_deref(), Some("back"));
        m.press(Nav::Up);
        assert_eq!(at(&m).as_deref(), Some("r29"));
        for _ in 0..29 {
            m.press(Nav::Up);
            laid_out(&mut m, &font);
        }
        assert!(in_view(&m, "r0"));
        assert_eq!(m.press(Nav::Back), vec![Effect::RunKey("back".into())]);
    }

    #[test]
    fn a_page_opens_scrolled_to_its_cursor_even_after_a_popup_and_a_rebuild_keeps_the_scroll() {
        use game::pages::confirm::{Action, ConfirmSpec};
        let Some(font) = font() else { return };
        let grid = || {
            let mut p = super::parts_run_page(40);
            p.selected = 25;
            p
        };
        let mut m = Menus::default();
        let mut page = list(rows(30));
        page.selected = 25;
        m.open_run(page);
        laid_out(&mut m, &font);
        assert!(in_view(&m, "r25"), "a list");
        m.close();
        m.open_run(grid());
        laid_out(&mut m, &font);
        assert!(in_view(&m, "part:25"), "a grid");
        let mut asking = grid();
        asking.confirm = Some(ConfirmSpec { title: "Buy?".into(), body: String::new(), stats: vec![], actions: vec![Action::new("Cancel", "run:cancel")], default_index: 0, back_index: 0 });
        m.open_run(asking);
        laid_out(&mut m, &font);
        assert_eq!(m.press(Nav::Accept), vec![Effect::RunKey("run:cancel".into())]);
        m.open_run(grid());
        laid_out(&mut m, &font);
        assert!(at(&m).as_deref() == Some("part:25") && in_view(&m, "part:25"), "back from the popup");
        m.wheel(-100.0);
        laid_out(&mut m, &font);
        assert!(!in_view(&m, "part:25"), "the wheel can leave the cursor behind");
        m.open_run(grid());
        laid_out(&mut m, &font);
        assert!(in_view(&m, "part:0") && !in_view(&m, "part:25"), "a rebuild stays where the player scrolled");
    }

    #[test]
    fn a_list_skips_greyed_and_info_rows_and_steps_values_sideways() {
        use game::pages::common::{Entry, Row};
        let Some(font) = font() else { return };
        let mut r = rows(1);
        r.push(Entry::new("grey", "grey").greyed());
        r.push(Entry::new("info", "info").kind(Row::Info));
        r.push(Entry::new("step", "step").kind(Row::Step));
        let mut m = Menus::default();
        m.open_run(list(r));
        laid_out(&mut m, &font);
        m.press(Nav::Down);
        assert_eq!(at(&m).as_deref(), Some("step"));
        assert_eq!(m.press(Nav::Left), vec![Effect::RunKey("step:-".into())]);
        assert_eq!(m.press(Nav::Right), vec![Effect::RunKey("step:+".into())]);
        assert_eq!(m.press(Nav::Accept), vec![]);
    }

    #[test]
    fn tapping_the_minus_and_plus_of_a_step_row_takes_back_and_buys_at_once() {
        use game::pages::common::{Entry, Row};
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        let row = |id: &str| Entry::new(id, id).kind(Row::Step).value("1 of 4   1 ticket", ui::theme::Role::Ink);
        m.open_run(list(vec![row("engine"), row("tyres")]));
        laid_out(&mut m, &font);
        let tap = |m: &mut Menus, p: [f32; 2]| {
            m.pointer_down(p);
            m.pointer_up(p)
        };
        for key in ["tyres", "engine"] {
            let page = m.page.as_ref().unwrap();
            let n = page.node(key).unwrap();
            let [less, more] = page.steps.iter().find(|s| s.0 == n).unwrap().1.map(|i| m.tree.n(i).rect);
            assert!(less.w >= 44.0 && less.h >= 28.0 && less.right() < more.x, "{less:?} {more:?}");
            assert_eq!(tap(&mut m, less.center()), vec![Effect::RunKey(format!("{key}:-"))]);
            assert_eq!(tap(&mut m, more.center()), vec![Effect::RunKey(format!("{key}:+"))]);
            assert_eq!(at(&m).as_deref(), Some(key));
        }
    }

    #[test]
    fn the_minus_and_plus_boxes_of_every_step_row_line_up() {
        use game::pages::common::{Entry, Row};
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        let values = ["Max", "Repaired", "Not needed", "0 of 1   7 tickets", "10 of 12   1 ticket"];
        m.open_run(list(values.iter().map(|v| Entry::new(v, "Engine").kind(Row::Step).value(v, ui::theme::Role::Ink)).collect()));
        laid_out(&mut m, &font);
        let at: Vec<[f32; 2]> = m.page.as_ref().unwrap().steps.iter().map(|s| s.1.map(|i| m.tree.n(i).rect.x)).collect();
        assert!(at.len() == values.len() && at.iter().all(|x| *x == at[0]), "{at:?}");
    }

    #[test]
    fn a_tap_selects_a_row_a_second_presses_and_a_drag_only_scrolls() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open_run(list(rows(30)));
        laid_out(&mut m, &font);
        let centre = |m: &Menus, k: &str| m.tree.n(m.page.as_ref().unwrap().node(k).unwrap()).rect.center();
        let p = centre(&m, "r2");
        m.pointer_down(p);
        assert_eq!(m.pointer_up(p), vec![]);
        assert_eq!(at(&m).as_deref(), Some("r2"));
        m.pointer_down(p);
        assert_eq!(m.pointer_up(p), vec![Effect::RunKey("r2".into())]);
        m.pointer_down(p);
        m.pointer_move([p[0], p[1] - 200.0]);
        laid_out(&mut m, &font);
        assert_eq!(m.pointer_up([p[0], p[1] - 200.0]), vec![]);
        assert!(centre(&m, "r2")[1] < p[1], "the list moved");
    }

    #[test]
    fn the_button_under_the_cards_acts_on_the_card_last_looked_at() {
        use game::pages::common::Entry;
        use game::pages::run::RunPage;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        let entries = vec![Entry::new("car:a", "A"), Entry::new("car:b", "B")];
        m.open_run(RunPage { id: "Cars".into(), entries, actions: vec![Entry::new("fit", "Fit parts")], back_key: Some("back".into()), ..Default::default() });
        laid_out(&mut m, &font);
        m.press(Nav::Right);
        m.press(Nav::Down);
        m.press(Nav::Right);
        assert_eq!(m.press(Nav::Accept), vec![Effect::RunKey("fit:car:b".into())]);
    }

    #[test]
    fn the_pause_menu_has_a_map_row_that_opens_the_map() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Map");
        assert_eq!(m.press(Nav::Accept), vec![Effect::OpenMap]);
        assert!(!m.is_open(), "the menu gets out of the map's way");
    }

    #[test]
    fn the_dev_settings_toggle_teleport_anywhere() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.model.dev = true;
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Settings");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "dev");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        assert!(m.page.as_ref().unwrap().node("dev_teleport").is_some());
        focus(&mut m, "dev_teleport");
        assert_eq!(m.press(Nav::Accept), vec![Effect::DevTeleportAnywhere(true)]);
        assert!(m.model.dev_teleport_anywhere);
    }

    #[test]
    fn a_refreshed_run_screen_keeps_its_cursor_by_id_not_title() {
        use game::pages::common::Entry;
        use game::pages::run::RunPage;
        let Some(font) = font() else { return };
        let cards = || vec![Entry::new("a", "A"), Entry::new("b", "B"), Entry::new("c", "C")];
        let page = |id: &str| RunPage { id: id.into(), title: "Same".into(), entries: cards(), ..Default::default() };
        let mut m = Menus::default();
        m.open_run(page("one"));
        laid_out(&mut m, &font);
        m.press(Nav::Right);
        let at = m.page.as_ref().unwrap().selected_card(&m.tree);
        m.open_run(page("one"));
        assert_eq!(m.page.as_ref().unwrap().selected_card(&m.tree), at, "same screen keeps the card");
        m.open_run(page("two"));
        assert_eq!(m.page.as_ref().unwrap().selected_card(&m.tree), Some(0), "another screen with the same title starts at the first card");
    }

    #[test]
    fn the_pause_menu_says_which_stage_it_is_and_down_reaches_resume() {
        use ui::layout::Kind;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.pause_model.note = "Stage 3 of 6".into();
        m.open();
        laid_out(&mut m, &font);
        assert!(m.tree.nodes.iter().any(|n| matches!(&n.kind, Kind::Label { text, .. } if text.eq_ignore_ascii_case("Stage 3 of 6"))));
        m.press(Nav::Up);
        let label = |m: &Menus| match &m.tree.n(m.tree.focus.unwrap()).kind {
            Kind::Button { text, .. } => text.to_uppercase(),
            k => format!("{k:?}"),
        };
        for _ in 0..12 {
            if label(&m) == "RESUME" {
                break;
            }
            m.press(Nav::Down);
        }
        assert_eq!(label(&m), "RESUME", "Down reaches the bottom bar");
        m.press(Nav::Accept);
        assert!(!m.is_open());
    }

    #[test]
    fn the_run_pause_menu_quits_the_run() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Quit run");
        assert_eq!(m.press(Nav::Accept), vec![Effect::QuitRun]);
        assert!(!m.is_open());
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
        for key in ["account", "reset"] {
            focus(&mut m, key);
            m.press(Nav::Accept);
            laid_out(&mut m, &font);
        }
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
    fn up_from_the_bottom_bar_goes_back_to_the_card_it_came_from() {
        use game::pages::{common::Entry, run::RunPage};
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        let entries = (0..5).map(|i| Entry::new(&format!("car:{i}"), &format!("Car {i}"))).collect();
        m.open_run(RunPage { title: "Cars".into(), entries, selected: 3, back_key: Some("back".into()), actions: vec![Entry::new("fit", "Fit parts")], ..Default::default() });
        laid_out(&mut m, &font);
        for (sideways, bar) in [(None, "fit"), (Some(Nav::Left), "back")] {
            m.press(Nav::Down);
            if let Some(a) = sideways {
                m.press(a);
            }
            laid_out(&mut m, &font);
            assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node(bar));
            m.press(Nav::Up);
            laid_out(&mut m, &font);
            assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node("car:3"));
        }
    }

    #[test]
    fn garage_cards_with_figures_are_stepped_opened_and_left_with_the_keys() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        let spec = super::garage_cards(0);
        m.open_run(game::pages::run::RunPage { title: spec.title, entries: spec.entries, back_key: spec.back_key, ..Default::default() });
        laid_out(&mut m, &font);
        m.press(Nav::Right);
        laid_out(&mut m, &font);
        assert_eq!(m.press(Nav::Accept), vec![Effect::RunKey("car:1".into())]);
        m.press(Nav::Down);
        laid_out(&mut m, &font);
        assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node("back"));
        m.press(Nav::Up);
        laid_out(&mut m, &font);
        assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node("car:1"), "up returns to the same car");
        assert_eq!(m.press(Nav::Back), vec![Effect::RunKey("back".into())]);
    }

    #[test]
    fn a_bottom_bar_button_is_touched_over_a_whole_row_height() {
        use game::pages::{common::Entry, run::RunPage};
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open_run(RunPage { title: "Cars".into(), entries: vec![Entry::new("car", "Car")], back_key: Some("back".into()), actions: vec![Entry::new("fit", "Fit parts")], ..Default::default() });
        laid_out(&mut m, &font);
        let r = m.tree.n(m.page.as_ref().unwrap().node("fit").unwrap()).rect;
        let reach = ui::theme::MENU_ROW_H as f32 / 2.0 - 0.5;
        for y in [r.center()[1] - reach, r.center()[1] + reach] {
            m.pointer_down([r.center()[0], y]);
            let fx = m.pointer_up([r.center()[0], y]);
            assert!(matches!(fx.as_slice(), [Effect::RunKey(k)] if k.starts_with("fit")), "a tap at {y} on {r:?} gave {fx:?}");
        }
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

    fn diverged_saves() -> game::pages::conflict::Summary {
        game::pages::conflict::Summary { local: "1 car".into(), cloud: "2 cars".into(), cloud_device: "web".into() }
    }

    #[test]
    fn deciding_a_cloud_conflict_later_goes_back_to_the_run_screen_it_popped_up_over() {
        use game::pages::{common::Entry, run::RunPage};
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open_run(RunPage { id: "Main".into(), title: "Rally".into(), entries: vec![Entry::new("race", "Race")], ..Default::default() });
        laid_out(&mut m, &font);
        m.show_conflict(&diverged_saves());
        laid_out(&mut m, &font);
        assert_eq!(m.roots().len(), 2, "the prompt is up");
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert!(m.run_up(), "the run screen is back, not the pause menu");
        assert!(m.page.as_ref().unwrap().node("race").is_some());
    }

    #[test]
    fn deciding_a_cloud_conflict_later_goes_back_to_the_account_page_it_was_opened_from() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        focus(&mut m, "account");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        m.show_conflict(&diverged_saves());
        laid_out(&mut m, &font);
        m.press(Nav::Back);
        assert!(m.page.as_ref().unwrap().node("email").is_some());
    }

    #[test]
    fn answering_a_popup_puts_the_cursor_and_scroll_back_where_they_were() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        m.model.account.signed_in = true;
        focus(&mut m, "account");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        focus(&mut m, "delete");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert_eq!(at(&m).as_deref(), Some("delete"), "a prompt the page opened");
        m.close();

        m.open_run(list(rows(30)));
        laid_out(&mut m, &font);
        for _ in 0..25 {
            m.press(Nav::Down);
            laid_out(&mut m, &font);
        }
        m.show_save_failing();
        laid_out(&mut m, &font);
        m.show_conflict(&diverged_saves());
        laid_out(&mut m, &font);
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert_eq!(at(&m).as_deref(), Some("r25"), "prompts the game raised, one replacing the other");
        assert!(in_view(&m, "r25"));

        m.wheel(-100.0);
        laid_out(&mut m, &font);
        m.show_conflict(&diverged_saves());
        laid_out(&mut m, &font);
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert!(in_view(&m, "r0") && !in_view(&m, "r25"), "the list stays where the player scrolled it");
    }

    #[test]
    fn a_cloud_status_change_leaves_the_account_page_as_the_player_had_it() {
        let Some(font) = font() else { return };
        let status = |signed_in: bool, text: &str| AccountModel { signed_in, status: text.into(), ..Default::default() };
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        focus(&mut m, "account");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);

        focus(&mut m, "email");
        m.press(Nav::Accept);
        m.type_text("a@");
        m.set_account(status(false, "Offline"));
        assert!(m.type_if_editing("b"), "still typing");
        assert_eq!(m.model.account.email, "a@b");

        m.set_account(status(true, "Checking"));
        let small = |m: &mut Menus| {
            m.update();
            for r in m.roots() {
                m.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 240.0), &font);
            }
        };
        let scrolled = |m: &Menus| m.tree.descendants(m.roots()[0]).into_iter().find_map(|i| match m.tree.n(i).kind {
            ui::layout::Kind::Scroll { scroll_y, .. } => Some(scroll_y),
            _ => None,
        }).unwrap();
        small(&mut m);
        m.wheel(1.0);
        small(&mut m);
        let before = scrolled(&m);
        assert!(before > 0.0, "the page is longer than the window");
        m.set_account(status(true, "Saving"));
        small(&mut m);
        assert_eq!(scrolled(&m), before);

        m.show_conflict(&diverged_saves());
        laid_out(&mut m, &font);
        m.press(Nav::Right);
        m.set_account(status(true, "Up to date"));
        laid_out(&mut m, &font);
        m.press(Nav::Accept);
        assert!(matches!(m.account.cmds.as_slice(), [game::pages::account::Cmd::UseCloud]), "the popup's cursor stays on the button it was moved to");
    }

    #[test]
    fn a_cloud_conflict_opens_the_menu_when_nothing_is_up() {
        let mut m = Menus::default();
        m.show_conflict(&diverged_saves());
        assert!(m.is_open());
        assert_eq!(m.roots().len(), 2);
    }

    #[test]
    fn a_run_screen_that_ends_under_a_popup_closes_with_it() {
        use game::pages::{common::Entry, run::RunPage};
        let mut m = Menus::default();
        m.open_run(RunPage { id: "Lobby".into(), title: "Lobby".into(), entries: vec![Entry::new("ready", "Ready")], ..Default::default() });
        m.show_conflict(&diverged_saves());
        m.close_run();
        assert!(!m.is_open());
        m.open();
        m.close_run();
        assert!(m.is_open(), "the pause menu is not a run screen");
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
        m.type_text("\r\nx\ty");
        assert_eq!(m.model.account.email, "a@c xy");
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

    fn tap(m: &mut Menus, font: &FontMetrics, key: &str) {
        laid_out(m, font);
        let at = m.tree.n(m.page.as_ref().unwrap().node(key).unwrap()).rect.center();
        m.pointer_down(at);
        m.pointer_up(at);
        laid_out(m, font);
    }

    fn typing_an_email_by_touch(font: &FontMetrics) -> Menus {
        let mut m = Menus::default();
        m.model.touch = true;
        m.model.account.email = "old@a".into();
        open_settings(&mut m, font);
        focus(&mut m, "account");
        m.press(Nav::Accept);
        tap(&mut m, font, "email");
        m
    }

    #[test]
    fn a_tapped_text_field_opens_its_own_page_above_the_phone_keyboard() {
        let Some(font) = font() else { return };
        let mut m = typing_an_email_by_touch(&font);
        assert!(m.text_page_up() && m.is_typing());
        for key in ["email", "back", "done"] {
            let r = m.tree.n(m.page.as_ref().unwrap().node(key).unwrap()).rect;
            assert!(r.y + r.h < 720.0 * 0.35, "{key} sits under the keyboard: {r:?}");
        }
        tap(&mut m, &font, "email");
        assert!(m.text_page_up() && m.is_typing(), "tapping the field again keeps typing");
    }

    #[test]
    fn done_keeps_the_typed_text_and_cancel_brings_the_old_text_back() {
        let Some(font) = font() else { return };
        let ways: [(&str, fn(&mut Menus, &FontMetrics), &str); 4] = [
            ("done", |m, f| tap(m, f, "done"), "new@b"),
            ("enter", |m, _| drop(m.press(Nav::Accept)), "new@b"),
            ("cancel", |m, f| tap(m, f, "back"), "old@a"),
            ("escape", |m, _| drop(m.toggle()), "old@a"),
        ];
        for (name, leave, kept) in ways {
            let mut m = typing_an_email_by_touch(&font);
            m.set_typed("new@b\n");
            m.set_typed("new@b");
            assert_eq!(m.model.account.email, "new@b", "{name}");
            leave(&mut m, &font);
            assert!(!m.text_page_up() && !m.is_typing() && m.is_open(), "{name}");
            assert_eq!(m.model.account.email, kept, "{name}");
            assert_eq!(m.settings.page, SettingsPage::Account, "{name}");
            assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node("email"), "{name}");
        }
    }

    #[test]
    fn an_unchanged_account_leaves_the_page_laid_out_for_the_next_tap() {
        let Some(font) = font() else { return };
        let mut m = typing_an_email_by_touch(&font);
        m.set_typed("new@b");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        m.set_account(AccountModel::default());
        let email = m.page.as_ref().unwrap().node("email").unwrap();
        assert!(m.tree.n(email).rect.w > 0.0, "nothing changed, so nothing is rebuilt");
        assert_eq!(m.model.account.email, "new@b");
    }

    #[test]
    fn the_text_page_works_with_a_gamepad_and_outlives_a_cloud_change() {
        let Some(font) = font() else { return };
        let mut m = typing_an_email_by_touch(&font);
        m.model.touch = false;
        m.set_account(AccountModel { status: "Offline".into(), ..Default::default() });
        assert!(m.text_page_up() && m.is_typing());
        m.set_typed("pad@b");
        m.press(Nav::Left);
        assert!(m.is_typing(), "nothing to the left, so typing goes on");
        m.press(Nav::Right);
        assert!(!m.is_typing());
        m.press(Nav::Left);
        m.press(Nav::Accept);
        assert!(m.is_typing(), "accept on the field types again");
        m.press(Nav::Right);
        m.press(Nav::Right);
        assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node("done"));
        m.press(Nav::Accept);
        assert_eq!((m.settings.page, m.model.account.email.as_str()), (SettingsPage::Account, "pad@b"));
    }

    #[test]
    fn dragging_a_settings_list_scrolls_it_without_pressing_what_was_under_the_finger() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        let root = m.roots()[0];
        let small = Rect::new(0.0, 0.0, 1280.0, 360.0);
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
    fn a_trackpad_scrolls_a_list_by_how_far_the_fingers_moved() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        let root = m.roots()[0];
        let y = |m: &Menus| m.tree.descendants(root).into_iter().find_map(|i| match m.tree.n(i).kind {
            ui::layout::Kind::Scroll { scroll_y, .. } => Some(scroll_y),
            _ => None,
        }).unwrap();
        m.wheel(1.0);
        let notch = y(&m);
        assert!(notch > 0.0);
        m.wheel(0.0);
        m.wheel(-0.0);
        assert_eq!(y(&m), notch, "a sideways swipe leaves the list alone");
        for _ in 0..4 {
            m.wheel(0.25);
        }
        assert!((y(&m) - 2.0 * notch).abs() < 0.01, "four quarter notches add up to one");
        m.wheel(-0.5);
        assert!((y(&m) - 1.5 * notch).abs() < 0.01);
    }

    #[test]
    fn a_slider_follows_the_pointer_until_release() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.model.master = 0.0;
        open_settings(&mut m, &font);
        focus(&mut m, "audio");
        m.press(Nav::Accept);
        laid_out(&mut m, &font);
        let track = m.tree.n(m.page.as_ref().unwrap().node("master").unwrap()).rect;
        let at = |part: f32| [track.x + track.w * part, track.center()[1]];
        let near = |m: &Menus, part: f32| (m.model.master - part).abs() < 0.03;
        m.pointer_down(at(0.25));
        assert!(near(&m, 0.25));
        assert!(matches!(m.pointer_move(at(0.5))[..], [Effect::Master(_)]), "a second move before the next layout still counts");
        assert!(near(&m, 0.5));
        laid_out(&mut m, &font);
        m.pointer_move(at(0.75));
        assert!(near(&m, 0.75));
        assert_eq!(m.pointer_move(at(0.75)), vec![], "holding still changes nothing");
        m.pointer_up(at(0.75));
        m.pointer_move(at(0.25));
        assert!(near(&m, 0.75), "released");
    }

    #[test]
    fn changing_a_setting_down_a_scrolled_page_leaves_the_page_where_it_was() {
        let Some(font) = font() else { return };
        for (sub, row) in [("wheel", "wheel_linearity"), ("bindings", "reset_bindings"), ("bindings", "controller:pause")] {
            let mut m = Menus::default();
            open_settings(&mut m, &font);
            for key in ["controls", sub] {
                focus(&mut m, key);
                m.press(Nav::Accept);
                laid_out(&mut m, &font);
            }
            while at(&m).as_deref() != Some("back") {
                m.press(Nav::Down);
                laid_out(&mut m, &font);
            }
            let top = |m: &Menus| m.tree.n(m.page.as_ref().unwrap().node(row).unwrap()).rect.y;
            focus(&mut m, row);
            let before = top(&m);
            assert!(in_view(&m, row));
            m.press(Nav::Accept);
            m.press(Nav::Right);
            laid_out(&mut m, &font);
            assert_eq!(top(&m), before, "{row} on {sub}");
            assert!(in_view(&m, row));
        }
    }

    #[test]
    fn walking_back_up_a_long_settings_page_ends_at_its_heading() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        open_settings(&mut m, &font);
        for key in ["controls", "bindings"] {
            focus(&mut m, key);
            m.press(Nav::Accept);
            laid_out(&mut m, &font);
        }
        let scrolled = |m: &Menus| m.tree.descendants(m.roots()[0]).into_iter().find_map(|i| match m.tree.n(i).kind {
            ui::layout::Kind::Scroll { scroll_y, .. } => Some(scroll_y),
            _ => None,
        }).unwrap();
        let mut walk = |way: Nav| {
            for _ in 0..60 {
                m.press(way);
                laid_out(&mut m, &font);
            }
            scrolled(&m)
        };
        assert!(walk(Nav::Down) > 0.0, "the page is longer than the screen");
        assert_eq!(walk(Nav::Up), 0.0);
    }

    #[test]
    fn closing_the_menu_with_a_row_held_down_forgets_the_press() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        let p = m.tree.n(m.page.as_ref().unwrap().node("Map").unwrap()).rect.center();
        m.pointer_down(p);
        m.toggle();
        assert!(!m.is_open());
        assert_eq!(m.pointer_move([p[0], p[1] - 200.0]), vec![]);
        assert_eq!(m.pointer_up(p), vec![]);
    }

    #[test]
    fn the_settings_list_fits_a_window_without_scrolling_and_back_lands_on_the_row_that_was_opened() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.model.dev = true;
        open_settings(&mut m, &font);
        let page = m.page.as_ref().unwrap();
        let bar = m.tree.n(page.node("back").unwrap()).rect.y;
        assert!(page.rows.iter().all(|&r| m.tree.n(r).rect.bottom() <= bar));
        for (group, sub) in [("display", "camera"), ("controls", "schemes"), ("account", "reset")] {
            assert!(m.page.as_ref().unwrap().node(sub).is_none(), "{sub} is inside {group}");
            for key in [group, sub] {
                focus(&mut m, key);
                m.press(Nav::Accept);
                laid_out(&mut m, &font);
            }
            for key in [sub, group] {
                m.press(Nav::Back);
                laid_out(&mut m, &font);
                assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node(key), "back lands on {key}");
                assert!(m.tree.focus.is_some());
            }
        }
    }

    #[test]
    fn progress_can_be_reset_signed_in_or_out_but_not_while_deleting_the_account() {
        let shown = |a: AccountModel| {
            let mut tree = Tree::new();
            let m = game::pages::settings::SettingsModel { account: a, ..Default::default() };
            game::pages::settings::build(&mut tree, SettingsPage::Account, &m).node("reset").is_some()
        };
        assert!(shown(AccountModel::default()));
        assert!(shown(AccountModel { signed_in: true, ..Default::default() }));
        assert!(shown(AccountModel { busy: true, ..Default::default() }), "a slow server never blocks a reset");
        assert!(!shown(AccountModel { signed_in: true, deleting: true, ..Default::default() }));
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
        focus(m, "bindings");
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

    fn main_screen(id: &str) -> game::pages::run::RunPage {
        use game::pages::common::Entry;
        game::pages::run::RunPage { id: id.into(), title: "Rally".into(), entries: vec![Entry::new("start", "Race"), Entry::new("settings", "Settings")], ..Default::default() }
    }

    fn capturing_over_a_run_screen(font: &FontMetrics) -> Menus {
        let mut m = Menus::default();
        m.open_run(main_screen("Main"));
        laid_out(&mut m, font);
        for key in ["settings", "controls", "bindings", "keyboard:accelerate"] {
            focus(&mut m, key);
            m.press(Nav::Accept);
            laid_out(&mut m, font);
        }
        assert!(m.is_capturing());
        m
    }

    #[test]
    fn a_lobby_message_that_refreshes_the_run_screen_leaves_settings_and_tuning_opened_from_it_alone() {
        use game::input::actions::Ev;
        let Some(font) = font() else { return };
        let mut m = capturing_over_a_run_screen(&font);
        let mut fresh = main_screen("Main");
        fresh.entries.push(game::pages::common::Entry::new("late", "Late"));
        m.open_run(fresh);
        assert!(m.is_capturing() && m.page.as_ref().unwrap().node("keyboard:accelerate").is_some());
        assert_eq!(m.capture(Ev::Key(75)).len(), 1);
        for _ in 0..3 {
            laid_out(&mut m, &font);
            m.press(Nav::Back);
        }
        assert!(m.run_up() && m.page.as_ref().unwrap().node("late").is_some(), "Back lands on the refreshed screen");

        let ready = || super::ready_page(&super::sample_ready(1));
        m.open_run(ready());
        laid_out(&mut m, &font);
        focus(&mut m, "tune");
        m.press(Nav::Accept);
        m.open_run(ready());
        assert!(m.page.as_ref().unwrap().node("grip_balance").is_some(), "another player getting ready does not close the tune page");
        m.press(Nav::Back);
        assert!(m.painted().is_some());
    }

    fn geared() -> Vec<(String, game::pages::run::RunPage)> {
        use game::pages::common::{Entry, Row};
        use game::pages::run::RunPage;
        let mut out: Vec<_> = super::painted_pages();
        out.push(("replay".into(), RunPage { replay: true, entries: vec![Entry::new("continue", "Continue")], ..Default::default() }));
        out.push(("cards".into(), RunPage { title: "Pick one".into(), entries: rows(3), selected: 1, next_weather: "fog".into(), ..Default::default() }));
        out.push(("failed".into(), RunPage { title: "Stage 2 failed".into(), list: true, entries: rows(2), ..Default::default() }));
        out.push(("over".into(), RunPage { title: "Run over".into(), list: true, entries: vec![Entry::new("", "Money").kind(Row::Info)], footer: vec![Entry::new("menu", "Main menu")], ..Default::default() }));
        for (name, p) in &mut out {
            (p.id, p.gear) = (name.clone(), true);
        }
        out
    }

    #[test]
    fn every_run_page_reaches_settings_with_up_and_back_lands_where_it_left() {
        let Some(font) = font() else { return };
        for (name, run) in geared() {
            let mut m = Menus::default();
            m.open_run(run);
            laid_out(&mut m, &font);
            let start = at(&m);
            assert_ne!(start.as_deref(), Some("settings"), "{name}: the gear is not where a page opens");
            for _ in 0..4 {
                m.press(Nav::Up);
                laid_out(&mut m, &font);
            }
            assert_eq!(at(&m).as_deref(), Some("settings"), "{name}");
            m.press(Nav::Accept);
            laid_out(&mut m, &font);
            assert!(!m.run_up() && m.page.as_ref().unwrap().node("audio").is_some(), "{name}: settings are up");
            m.press(Nav::Back);
            laid_out(&mut m, &font);
            assert!(m.run_up(), "{name}");
            assert_eq!(at(&m).as_deref(), Some("settings"), "{name}");
            m.press(Nav::Down);
            assert_eq!(at(&m), start, "{name}: down goes back to where the page opened");
        }
    }

    #[test]
    fn settings_from_a_card_page_come_back_to_the_card_it_left() {
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open_run(geared().into_iter().find(|(n, _)| n == "cards").unwrap().1);
        laid_out(&mut m, &font);
        for a in [Nav::Right, Nav::Up, Nav::Accept, Nav::Back, Nav::Down] {
            m.press(a);
            laid_out(&mut m, &font);
        }
        assert_eq!(at(&m).as_deref(), Some("r2"));
    }

    #[test]
    fn a_run_that_moves_on_behind_settings_shows_its_new_page_on_back_but_a_started_stage_closes_them() {
        let Some(font) = font() else { return };
        let page = |name: &str| geared().into_iter().find(|(n, _)| n == name).unwrap().1;
        let mut m = Menus::default();
        m.open_run(page("failed"));
        laid_out(&mut m, &font);
        focus(&mut m, "settings");
        m.press(Nav::Accept);
        m.open_run(page("cards"));
        assert!(!m.run_up() && m.page.as_ref().unwrap().node("audio").is_some(), "settings stay up");
        m.press(Nav::Back);
        assert!(m.run_up() && m.page.as_ref().unwrap().node("r1").is_some());
        laid_out(&mut m, &font);
        focus(&mut m, "settings");
        m.press(Nav::Accept);
        m.close_run();
        assert!(!m.is_open());
    }

    #[test]
    fn a_refreshed_run_screen_keeps_the_cloud_prompt_over_it() {
        let mut m = Menus::default();
        m.open_run(main_screen("Main"));
        m.show_conflict(&diverged_saves());
        m.open_run(main_screen("Main"));
        assert_eq!(m.roots().len(), 2);
        m.press(Nav::Back);
        assert!(m.run_up());
    }

    #[test]
    fn a_rebind_or_wheel_setup_ends_when_the_run_moves_on_or_a_prompt_covers_it() {
        let Some(font) = font() else { return };
        let ends: [fn(&mut Menus); 3] = [|m| m.open_run(main_screen("Other")), |m| m.close_run(), |m| m.show_conflict(&diverged_saves())];
        for end in ends {
            let mut m = capturing_over_a_run_screen(&font);
            end(&mut m);
            assert!(!m.is_capturing() && m.model.capturing.is_none(), "the next key pressed is not taken as a binding");
            let mut m = capturing_over_a_run_screen(&font);
            m.cancel_capture();
            m.start_wheel_setup();
            end(&mut m);
            assert!(!m.wheel_setup_active(), "the wheel's buttons work again");
        }
    }

    #[test]
    fn the_wrecked_page_respawns_on_accept_and_back_without_pausing_the_game() {
        let Some(font) = font() else { return };
        for press in [Nav::Accept, Nav::Back] {
            let mut m = Menus::default();
            m.open_wreck();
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
    fn a_request_that_starts_while_the_cover_is_fading_gets_its_own_minimum_time() {
        let mut m = Menus::default();
        m.model.account.busy = true;
        m.tick_busy(1.0);
        m.model.account.busy = false;
        m.tick_busy(1.1);
        m.model.account.busy = true;
        m.tick_busy(1.2);
        m.model.account.busy = false;
        m.tick_busy(1.3);
        m.tick_busy(1.5);
        assert!(m.busy_visible(), "the new request's cover stays for its own minimum");
        m.tick_busy(1.2 + game::cloud::busy::MIN_COVER_VISIBLE_SEC + 0.01);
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
        let previews: Vec<_> = kinds.iter().filter_map(|k| if let Kind::CarPreview { id, .. } = k { Some(id.as_str()) } else { None }).collect();
        assert_eq!(previews, vec!["x1"]);
        assert_eq!(page.keys.len(), 2);
    }

    #[test]
    fn the_selected_card_sits_in_the_middle_after_a_wider_card() {
        use game::pages::common::CAROUSEL;
        use ui::layout::Rect;
        let font = ui::text::test_font(8.0);
        let mut tree = Tree::default();
        let wide = Entry::new("a", "A").extra(&"W".repeat(60), false);
        let spec = CardSpec { title: "T".into(), entries: vec![wide, Entry::new("b", "B"), Entry::new("c", "C")], selected: 2, ..Default::default() };
        let page = card_page(&mut tree, &spec);
        let row = page.carousel.unwrap();
        let screen = Rect::new(0.0, 0.0, 1280.0, 720.0);
        tree.layout(page.root, screen, &font);
        assert!(tree.n(tree.n(row).children[0]).rect.w > CAROUSEL.card_w + 1.0, "the first card is wider than the rest");
        page.select_card(&mut tree, 2);
        page.sync_carousel(&mut tree);
        tree.layout(page.root, screen, &font);
        let middle = tree.n(tree.n(row).children[2]).rect.center()[0];
        assert!((middle - 640.0).abs() < 0.5, "selected card centred at {middle}");
    }

    #[test]
    fn a_drag_released_with_focus_under_the_cards_settles_on_the_card_nearest_the_row() {
        use ui::layout::Rect;
        let font = ui::text::test_font(8.0);
        let mut tree = Tree::default();
        let spec = CardSpec { title: "T".into(), entries: vec![Entry::new("a", "A"), Entry::new("b", "B"), Entry::new("c", "C")], back: Some("Back".into()), ..Default::default() };
        let page = card_page(&mut tree, &spec);
        let screen = Rect::new(0.0, 0.0, 1280.0, 720.0);
        tree.layout(page.root, screen, &font);
        page.select_card(&mut tree, 1);
        page.sync_carousel(&mut tree);
        let settled_on_card_one = page.row_x(&tree);
        tree.focus = page.node("back");
        page.end_drag(&mut tree, None, settled_on_card_one);
        assert_eq!(page.selected_card(&tree), Some(1), "a release that did not move keeps the nearest card");
    }

    #[test]
    fn a_card_dragged_just_past_the_middle_is_the_one_selected() {
        use ui::layout::Rect;
        let font = ui::text::test_font(8.0);
        for first in ["W", &"W".repeat(60)] {
            let mut tree = Tree::default();
            let entries = vec![Entry::new("a", "A").extra(first, false), Entry::new("b", "B"), Entry::new("c", "C"), Entry::new("d", "D")];
            let page = card_page(&mut tree, &CardSpec { title: "T".into(), entries, ..Default::default() });
            tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
            let centred: Vec<f32> = (0..4)
                .map(|i| {
                    page.select_card(&mut tree, i);
                    page.sync_carousel(&mut tree);
                    page.row_x(&tree)
                })
                .collect();
            for (from, to) in [(0, 1), (0, 2), (3, 2), (3, 1), (1, 0)] {
                let overshoot = 2.0 * (centred[to] - centred[from]).signum();
                page.select_card(&mut tree, from);
                page.end_drag(&mut tree, Some(from), centred[to] + overshoot);
                assert_eq!(page.selected_card(&tree), Some(to), "dragged from card {from} to card {to}");
            }
        }
    }
}

#[test]
fn the_packed_icons_are_the_ones_the_importer_ships() {
    use game::pages::common::CARD_ICONS;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let listed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("assets.json")).unwrap()).unwrap();
    let mut shipped: Vec<&str> = listed.as_object().unwrap().keys().filter_map(|k| k.strip_prefix("icons/cards/")?.strip_suffix(".png")).collect();
    let mut packed = CARD_ICONS.to_vec();
    shipped.sort_unstable();
    packed.sort_unstable();
    assert_eq!(packed, shipped, "CARD_ICONS and the icons/cards lines of assets.json differ");
    for name in packed {
        assert!(root.join(format!("icons/cards/{name}.png")).exists(), "CARD_ICONS names {name} but icons/cards has no such png");
    }
}

fn rust_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let entries = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    entries.flat_map(|p| if p.is_dir() { rust_files(&p) } else { vec![p] }).filter(|p| p.extension().is_some_and(|e| e == "rs")).collect()
}

#[test]
fn every_weather_a_stage_can_have_has_an_icon() {
    let params = game::world_systems::run::Params::from_config(&config::Config::defaults());
    for id in &params.weather {
        assert!(game::pages::common::CARD_ICONS.contains(&game::pages::common::weather_icon(id).as_str()), "{id}");
    }
}

#[test]
fn every_icon_a_page_names_is_packed() {
    use game::pages::common::CARD_ICONS;
    let mut named = 0;
    for file in rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")) {
        let text = std::fs::read_to_string(&file).unwrap();
        for before in [".icon(\"", ".icon = \""] {
            for rest in text.split(before).skip(1) {
                let icon = rest.split('"').next().unwrap();
                assert!(CARD_ICONS.contains(&icon), "{} names icon {icon}, which is not packed, so it would draw blank", file.display());
                named += 1;
            }
        }
    }
    assert!(named > 0, "found no icon names, so the pattern no longer matches the code");
    let cat = config::Catalogue::authored();
    for car in &cat.cars {
        let car = car.get("id").and_then(config::Value::as_str).unwrap();
        for g in game::fitting::groups(&cat, &game::fitting::shop_items(&cat, car)) {
            assert!(CARD_ICONS.contains(&g.icon.as_str()), "part group {} names icon {}, which is not packed", g.name, g.icon);
        }
    }
}

#[test]
fn every_part_icon_is_packed() {
    use game::{fitting, pages::common::CARD_ICONS};
    let cat = config::Catalogue::authored();
    for car in &cat.cars {
        let car = car.get("id").and_then(config::Value::as_str).unwrap();
        for id in fitting::systems(&cat).into_iter().chain(fitting::shop_parts(&cat, car)) {
            let icon = fitting::part_icon(&cat, &id);
            assert!(CARD_ICONS.contains(&icon.as_str()), "part {id} names icon {icon}, which is not packed");
        }
    }
}

#[test]
fn the_camera_settings_offer_every_camera_mode() {
    use game::camera::manager::MODES;
    let Some(font) = font() else { return };
    for (mode, name, _) in MODES {
        let mut tree = Tree::new();
        let model = game::pages::settings::SettingsModel { camera: mode as i64, ..Default::default() };
        let page = game::pages::settings::build(&mut tree, SettingsPage::Camera, &model);
        tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
        for (other, name, _) in MODES {
            assert!(page.node(&format!("option:{}", other as i64)).is_some(), "{name} is offered");
        }
        let nav = N::of(&tree, page.root).unwrap();
        N::update(&mut tree, nav);
        assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press(format!("option:{}", mode as i64)), "opens on {name} when it is in use");
    }
}

#[test]
fn the_replay_page_continues_from_the_keyboard_or_pad() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let p = game::pages::run::RunPage { replay: true, entries: vec![game::pages::common::Entry::new("continue", "Continue")], ..Default::default() };
    let page = game::pages::run::build(&mut tree, &p);
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("continue"));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("continue".into()));
}

#[test]
fn no_menu_elements_overlap_on_any_page() {
    use game::pages::common::{card_page, CardSpec, Entry, Row};
    use ui::layout::NodeId;
    let Some(font) = font() else { return };
    let car = |id: &str, name: &str| Entry::new(id, name).car("x1").desc("42 hp, 780 kg, AWD").perf("PI 250").extra("Stock", false);
    let spec = CardSpec { title: "vs Us Fjord: pick your car".into(), entries: vec![car("car:a", "Honcho Actus"), Entry { greyed: true, note: "Entry is PI 300-480".into(), ..car("car:b", "Fjord P1") }], back: Some("< Back".into()), back_key: Some("back".into()), actions: vec![Entry::new("fit", "Fit parts")], ..Default::default() };
    let mut pages: Vec<(String, Tree, NodeId)> = registry().into_iter().map(|d| {
        let mut tree = Tree::new();
        let root = (d.build)(&mut tree);
        (d.id.to_string(), tree, root)
    }).collect();
    let mut tree = Tree::new();
    let page = card_page(&mut tree, &spec);
    pages.push(("cars".into(), tree, page.root));
    let mut tree = Tree::new();
    let rows = (1..=3).map(|n| Entry::new("", &format!("{n}. Player {n}")).value(&format!("+{n}.50s"), ui::theme::Role::Ink).kind(Row::Info)).collect();
    let page = game::pages::run::build(&mut tree, &game::pages::run::RunPage { id: "Leaderboard".into(), title: "Stage 1 results".into(), header: vec!["Target 1:20.0".into()], list: true, entries: rows, footer: vec![Entry::new("continue", "Continue")], ..Default::default() });
    pages.push(("leaderboard".into(), tree, page.root));
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &parts_run_page(14));
    pages.push(("parts grid".into(), tree, page.root));
    for (w, h) in [(1280.0, 720.0), (500.0, 625.0), (960.0, 540.0)] {
        for (name, tree, root) in &mut pages {
            if let Some(msg) = overlap_in(tree, *root, &font, w, h) {
                panic!("{name} at {w}x{h}: {msg}");
            }
        }
    }
}

fn narrow_overflow(tree: &mut Tree, root: ui::NodeId, font: &FontMetrics, w: f32, h: f32, name: &str) -> Option<String> {
    use ui::layout::Kind;
    let area = Rect::new(0.0, 0.0, w, h);
    for _ in 0..4 {
        tree.layout(root, area, font);
    }
    for i in tree.descendants(root) {
        if !tree.control_visible(i) || tree.in_dying_subtree(i) {
            continue;
        }
        if !matches!(tree.n(i).kind, Kind::Label { .. } | Kind::Button { .. } | Kind::Panel | Kind::Slider { .. } | Kind::TextField { .. } | Kind::Icon { .. } | Kind::CarPreview { .. }) {
            continue;
        }
        let mut r = tree.n(i).rect;
        if let Kind::Label { ref text, mult, wrap: false, center } = tree.n(i).kind {
            if font.width(text, mult) > r.w + 0.5 {
                return Some(format!("{name} at {w}x{h}: {text:?} is cut off or runs over its neighbour in {r:?}"));
            }
            let tw = font.width(text, mult).min(r.w);
            let x = if center { r.x + (r.w - tw) / 2.0 } else { r.x };
            r = Rect::new(x, r.y, tw, r.h);
        }
        for a in tree.ancestors(i) {
            if let Kind::Scroll { .. } = tree.n(a).kind {
                r = r.intersect(&tree.n(a).rect);
            }
        }
        if r.w <= 0.0 || r.h <= 0.0 {
            continue;
        }
        if r.x < -0.5 || r.right() > w + 0.5 {
            return Some(format!("{name} at {w}x{h}: {} {r:?} leaves the screen", tree.n(i).box_name()));
        }
    }
    None
}

#[test]
fn the_before_and_after_popup_fits_every_frame_with_its_columns_lined_up() {
    use game::pages::confirm::{build, Action, ConfirmSpec};
    use game::world_systems::run::compare::Stat;
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    let stat = |name: &str, before: &str, after: &str| Stat { name: name.into(), before: before.into(), after: after.into(), better: Some(true) };
    let mut stats = vec![stat("Durability", "4", "5"), stat("Nitrous", "+20 hp for 5 s", "+30 hp for 12 s")];
    stats.extend((0..8).map(|i| stat(&format!("Grip at {i}0 mph"), "1,000 kg", "1,050 kg")));
    let spec = ConfirmSpec { title: "Wheel force feedback failed".into(), body: "The radiator is damaged: without a repair the engine may overheat.".into(), stats, actions: ["Cancel", "Repair", "Take engine"].map(|a| Action::new(a, a)).to_vec(), default_index: 1, back_index: 0 };
    for (w, h) in FRAMES {
        let mut tree = Tree::new();
        let root = build(&mut tree, &spec).root;
        if let Some(msg) = narrow_overflow(&mut tree, root, &font, w, h, "popup").or_else(|| overlap_in(&mut tree, root, &font, w, h)) {
            panic!("{w}x{h}: {msg}");
        }
        let lefts = |text: &str| -> Vec<f32> { tree.descendants(root).into_iter().filter(|&i| matches!(&tree.n(i).kind, Kind::Label { text: t, .. } if t.eq_ignore_ascii_case(text))).map(|i| tree.n(i).rect.x).collect() };
        let afters = [lefts("5"), lefts("+30 hp for 12 s"), lefts("1,050 kg")].concat();
        assert_eq!(afters.len(), 10);
        assert!(afters.iter().all(|x| *x == afters[0]), "{w}x{h}: the new values start at {afters:?}");
        let outside: Vec<_> = tree.descendants(root).into_iter().filter(|&i| matches!(tree.n(i).kind, Kind::Button { .. })).map(|i| tree.n(i).rect).filter(|r| r.y < 0.0 || r.bottom() > h).collect();
        assert!(outside.is_empty(), "{w}x{h}: buttons outside the screen {outside:?}");
    }
}

#[test]
fn a_list_with_nothing_to_select_scrolls_with_up_and_down() {
    use game::pages::common::{Entry, Row};
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    let entries = (1..=8).map(|n| Entry::new("", &format!("Player {n}")).kind(Row::Info)).collect();
    let run = game::pages::run::RunPage { title: "Results".into(), list: true, entries, footer: vec![Entry::new("continue", "Continue")], ..Default::default() };
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &run);
    let area = Rect::new(0.0, 0.0, 1200.0, 540.0);
    tree.layout(page.root, area, &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    let find = |tree: &Tree, want: &dyn Fn(&Kind) -> bool| tree.descendants(page.root).into_iter().find(|&i| want(&tree.n(i).kind)).unwrap();
    let scroll = find(&tree, &|k| matches!(k, Kind::Scroll { .. }));
    let row = |tree: &Tree, n: usize| find(tree, &|k| matches!(k, Kind::Label { text, .. } if *text == ui::theme::caps(&format!("Player {n}"))));
    let shown = |tree: &Tree, n: usize| {
        let (r, view) = (tree.n(row(tree, n)).rect, tree.n(scroll).rect);
        r.y >= view.y && r.bottom() <= view.bottom()
    };
    assert!(shown(&tree, 1) && !shown(&tree, 8));
    for (action, end) in [(Nav::Down, 8), (Nav::Up, 1)] {
        for _ in 0..8 {
            N::handle(&mut tree, nav, action);
            tree.layout(page.root, area, &font);
            assert_eq!(tree.focus, page.node("continue"), "the way on keeps the cursor");
        }
        assert!(shown(&tree, end), "{action:?} never shows player {end}");
        assert_eq!(N::handle(&mut tree, nav, action), Outcome::Ignored, "nothing further that way");
    }
}

fn overlap_in(tree: &mut Tree, root: ui::NodeId, font: &FontMetrics, w: f32, h: f32) -> Option<String> {
    use ui::layout::{Kind, NodeId};
    let area = Rect::new(0.0, 0.0, w, h);
    for _ in 0..4 {
        tree.layout(root, area, font);
    }
    let mut boxes: Vec<(NodeId, Rect)> = vec![];
    for i in tree.descendants(root) {
        if !tree.control_visible(i) || tree.in_dying_subtree(i) {
            continue;
        }
        if !matches!(tree.n(i).kind, Kind::Label { .. } | Kind::Button { .. } | Kind::Panel | Kind::Slider { .. } | Kind::TextField { .. } | Kind::Icon { .. } | Kind::CarPreview { .. }) {
            continue;
        }
        if matches!(tree.n(i).kind, Kind::Button { ref text, .. } if text.is_empty()) {
            continue;
        }
        let mut r = tree.n(i).rect;
        if let Kind::Label { ref text, mult, wrap: false, center } = tree.n(i).kind {
            let tw = font.width(text, mult).min(r.w);
            let x = if center { r.x + (r.w - tw) / 2.0 } else { r.x };
            r = Rect::new(x, r.y, tw, r.h);
        }
        for a in tree.ancestors(i) {
            if let Kind::Scroll { .. } = tree.n(a).kind {
                r = r.intersect(&tree.n(a).rect);
            }
        }
        if r.w > 0.0 && r.h > 0.0 {
            boxes.push((i, r));
        }
    }
    for a in 0..boxes.len() {
        for b in a + 1..boxes.len() {
            let (na, ra) = boxes[a];
            let (nb, rb) = boxes[b];
            if tree.is_ancestor_of(na, nb) || tree.is_ancestor_of(nb, na) {
                continue;
            }
            let o = ra.intersect(&rb);
            if o.w > 0.5 && o.h > 0.5 {
                return Some(format!("{} {ra:?} overlaps {} {rb:?}", tree.n(na).box_name(), tree.n(nb).box_name()));
            }
        }
    }
    None
}

#[test]
fn an_eight_member_lobby_leaderboard_fits_narrow_windows_without_overlap() {
    use game::world_systems::run::game::Screen;
    use game::world_systems::run::lobby::{Lobby, Msg, PROTOCOL};
    use game::world_systems::run::{Params, Phase, Run};
    use game::Game;
    use physics::car::Car;
    use physics::testing::{baseline_car, synthetic_setup};
    use physics::world::GameWorld;
    use physics::Shape;
    let Some(font) = font() else { return };
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let body = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, body);
    let car = g.catalogue_ids()[0].clone();
    let guests: Vec<String> = (1..8).map(|n| format!("p{n}")).collect();
    let mut l = Lobby::host("K7Q2", "me");
    for id in &guests {
        l.receive(id, Msg::Hello { version: PROTOCOL, bake: String::new() }, 0.0);
    }
    l.propose("rival", 1);
    l.accept("car");
    for id in &guests {
        l.receive(id, Msg::Accept { car: "car".into() }, 0.0);
    }
    l.ready(0);
    for id in &guests {
        l.receive(id, Msg::Ready { stage: 0 }, 0.0);
    }
    l.finished(0, true, 11.0, 5.0);
    for (n, id) in guests.iter().enumerate() {
        l.receive(id, Msg::Finished { id: id.clone(), stage: 0, beat: false, time: 12.0 + n as f64 }, 5.0);
    }
    assert_eq!(l.count(), 8);
    g.systems.enter_lobby(l);
    let mut run = Run::new(&car, "rival", 1.0, 6, Params::from_config(&g.config));
    run.k = 0;
    run.phase = Phase::Cleared;
    run.target_s = 80.0;
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Leaderboard;
    let page = g.run_page().unwrap();
    assert_eq!(page.entries.len(), 8);
    let mut tree = Tree::new();
    let root = game::pages::run::build(&mut tree, &page).root;
    for (w, h) in [(400.0, 640.0), (500.0, 625.0)] {
        if let Some(msg) = narrow_overflow(&mut tree, root, &font, w, h, "leaderboard") {
            panic!("{msg}");
        }
        if let Some(msg) = overlap_in(&mut tree, root, &font, w, h) {
            panic!("leaderboard at {w}x{h}: {msg}");
        }
    }
}

#[test]
fn runtime_menu_pages_fit_narrow_windows() {
    use game::pages::run::RunPage;
    use game::world_systems::run::game::Screen;
    use game::Game;
    use game::world_systems::run::lobby::{Lobby, Msg, PROTOCOL};
    use game::world_systems::run::{Params, Phase, Reason, Run};
    use physics::car::Car;
    use physics::testing::{baseline_car, synthetic_setup};
    use physics::world::GameWorld;
    use physics::Shape;
    let Some(font) = font() else { return };
    let game = || {
        let template = physics::testing::template();
        let setup = synthetic_setup(&baseline_car(), &template);
        let mut gw = GameWorld::new();
        gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        Game::new(gw, car)
    };
    let mut cases: Vec<(String, RunPage)> = vec![];
    let mut group_cases: Vec<(String, RunPage)> = vec![];
    let mut g = game();
    let car_id = g.catalogue.cars[0].get("id").and_then(|v| v.as_str()).unwrap().to_string();
    let other_id = g.catalogue.cars.get(1).and_then(|c| c.get("id")).and_then(|v| v.as_str()).unwrap_or(&car_id).to_string();
    g.systems.can_split = true;
    g.systems.enter_lobby(Lobby::host("K7Q2", "me"));
    if let Some(l) = g.systems.lobby_mut() {
        l.receive("p", Msg::Hello { version: PROTOCOL, bake: String::new() }, 0.0);
        l.propose("rival", 1);
        l.accept("car");
        l.receive("p", Msg::Accept { car: "car".into() }, 0.0);
        l.ready(0);
        l.receive("p", Msg::Ready { stage: 0 }, 0.0);
        l.finished(0, true, 12.5, 5.0);
        l.receive("p", Msg::Finished { id: "p".into(), stage: 0, beat: false, time: 14.25 }, 5.0);
    }
    g.systems.local_slots = vec!["Keyboard".into(), "Controller 2".into()];
    for screen in [Screen::Multiplayer, Screen::JoinCode, Screen::Invite, Screen::Parts, Screen::Engines, Screen::Stats, Screen::RoamParts] {
        g.systems.run_screen = screen;
        g.systems.parts_car = car_id.clone();
        if let Some(page) = g.run_page() {
            let groups: Vec<String> = page.entries.iter().filter(|e| e.key.starts_with("group:")).map(|e| e.key.clone()).collect();
            cases.push((format!("{screen:?}"), page));
            for key in groups {
                g.run_key(&key);
                group_cases.push((format!("{screen:?} {key}"), g.run_page().unwrap()));
                g.run_key("back");
            }
        }
    }
    use game::world_systems::run::game::mp_menu::KeyboardShare;
    (g.systems.run_screen, g.systems.local_join) = (Screen::Multiplayer, true);
    for keyboard in [KeyboardShare::Offered, KeyboardShare::Shared] {
        g.systems.keyboard_share = keyboard;
        cases.push((format!("Local split screen {keyboard:?}"), g.run_page().unwrap()));
    }
    g.systems.local_join = false;
    let mut invited = game::world_systems::run::lobby::Lobby::guest("K7Q2", "me", "h");
    invited.receive("h", game::world_systems::run::lobby::Msg::Propose { opponent: other_id.clone(), seed: 1 }, 0.0);
    let raced = g.systems.leave_lobby().unwrap();
    g.systems.enter_lobby(invited);
    g.systems.run_screen = Screen::Invite;
    cases.push(("Invite offer".into(), g.run_page().unwrap()));
    g.systems.enter_lobby(raced);
    for screen in [Screen::Roadmap, Screen::Ready, Screen::Finish, Screen::Replay, Screen::Cleared, Screen::Leaderboard, Screen::Failed, Screen::Over, Screen::Victory] {
        let mut run = Run::new(&car_id, &other_id, 1.0, 3, Params::from_config(&g.config));
        run.k = 0;
        run.phase = Phase::Over(Reason::TooSlow);
        g.systems.start_run(run);
        g.systems.run_screen = screen;
        g.systems.run_gift = None;
        if let Some(page) = g.run_page() {
            cases.push((format!("{screen:?}"), page));
        }
    }
    let mut run = Run::new(&car_id, &other_id, 1.0, 3, Params::from_config(&g.config));
    run.phase = Phase::Over(Reason::TooSlow);
    g.systems.start_run(run);
    g.systems.run_screen = Screen::Victory;
    g.systems.run_gift = Some(other_id);
    cases.push(("Victory gift".into(), g.run_page().unwrap()));
    assert_eq!(cases.len(), 20, "covered {} runtime screens", cases.len());
    assert!(group_cases.len() >= 2, "both parts screens open their groups");
    cases.extend(group_cases);
    for (w, h) in [(360.0, 800.0), (400.0, 640.0), (500.0, 625.0), (1200.0, 540.0)] {
        for (name, page) in &cases {
            let mut tree = Tree { narrow: w < ui::layout::NARROW_BELOW, ..Tree::new() };
            let built = game::pages::run::build(&mut tree, page);
            tree.layout(built.root, Rect::new(0.0, 0.0, w, h), &font);
            let nav = N::of(&tree, built.root).unwrap();
            assert_eq!(ui::nav::check_navigable(&mut tree, nav), Vec::<String>::new(), "{name} at {w}x{h}");
            if let Some(msg) = narrow_overflow(&mut tree, built.root, &font, w, h, name) {
                panic!("{msg}");
            }
        }
    }
}

#[test]
fn menu_pages_fit_narrow_windows() {
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    for (w, h) in [(360.0, 800.0), (400.0, 640.0), (500.0, 625.0), (1200.0, 540.0)] {
        for d in registry().into_iter().filter(|d| !matches!(d.id, "run" | "wreck")) {
            let mut tree = Tree { narrow: w < ui::layout::NARROW_BELOW, ..Tree::new() };
            let root = (d.build)(&mut tree);
            let area = Rect::new(0.0, 0.0, w, h);
            for _ in 0..4 {
                tree.layout(root, area, &font);
            }
            let nav = N::of(&tree, root).unwrap();
            assert_eq!(ui::nav::check_navigable(&mut tree, nav), Vec::<String>::new(), "{} at {w}x{h}", d.id);
            for i in tree.descendants(root) {
                if !tree.control_visible(i) || tree.in_dying_subtree(i) {
                    continue;
                }
                if !matches!(tree.n(i).kind, Kind::Label { .. } | Kind::Button { .. } | Kind::Panel | Kind::Slider { .. } | Kind::TextField { .. } | Kind::Icon { .. } | Kind::CarPreview { .. }) {
                    continue;
                }
                let mut r = tree.n(i).rect;
                if let Kind::Label { ref text, mult, wrap: false, center } = tree.n(i).kind {
                    let tw = font.width(text, mult).min(r.w);
                    let x = if center { r.x + (r.w - tw) / 2.0 } else { r.x };
                    r = Rect::new(x, r.y, tw, r.h);
                }
                for a in tree.ancestors(i) {
                    if let Kind::Scroll { .. } = tree.n(a).kind {
                        r = r.intersect(&tree.n(a).rect);
                    }
                }
                if r.w <= 0.0 || r.h <= 0.0 {
                    continue;
                }
                assert!(r.x >= -0.5 && r.right() <= w + 0.5, "{} at {w}x{h}: {} {r:?} leaves the screen", d.id, tree.n(i).box_name());
            }
        }
    }
}

#[test]
fn the_car_picker_fits_a_short_window_below_the_hud_corner() {
    use game::pages::common::{card_page, CardSpec, Entry};
    let Some(font) = font() else { return };
    let car = |id: &str, name: &str| Entry::new(id, name).car("x1").desc("42 hp, 780 kg, AWD").perf("PI 250").extra("Stock", false);
    let spec = CardSpec { title: "vs Us Fjord: pick your car".into(), entries: vec![car("car:a", "Honcho Actus"), Entry { greyed: true, note: "Entry is PI 300-480".into(), ..car("car:b", "Fjord P1") }], back: Some("< Back".into()), back_key: Some("back".into()), actions: vec![Entry::new("fit", "Fit parts")], ..Default::default() };
    for (w, h) in [(500.0, 625.0), (960.0, 540.0)] {
        let mut tree = Tree::new();
        tree.corner = [150.0, game::hud::chrome::menu_corner([w, h]).bottom()];
        let page = card_page(&mut tree, &spec);
        for _ in 0..4 {
            tree.layout(page.root, Rect::new(0.0, 0.0, w, h), &font);
        }
        let labels: Vec<(String, Rect)> = tree.descendants(page.root).into_iter().filter_map(|i| match &tree.n(i).kind {
            ui::layout::Kind::Label { text, .. } => Some((text.clone(), tree.n(i).rect)),
            _ => None,
        }).collect();
        let title = labels.iter().find(|(t, _)| t.starts_with("VS")).map(|(_, r)| *r).unwrap();
        assert!(title.y >= 8.0 && title.bottom() <= h - 8.0, "title {title:?} fits at {w}x{h}");
        if w < 700.0 {
            let hud = game::hud::chrome::menu_corner([w, h]);
            assert!(title.y >= hud.bottom() + 8.0, "title {title:?} clears the HUD chips at {w}x{h}");
        }
        for i in tree.descendants(page.root) {
            let r = tree.n(i).rect;
            if r.w > 0.0 && r.h > 0.0 && matches!(tree.n(i).kind, ui::layout::Kind::Label { .. } | ui::layout::Kind::Button { .. }) {
                assert!(r.y >= 8.0 && r.bottom() <= h - 8.0, "{} {r:?} fits at {w}x{h}", tree.n(i).box_name());
            }
        }
    }
}

fn garage_cards(selected: usize) -> game::pages::common::CardSpec {
    use game::pages::common::{CardSpec, CardStat, Entry};
    let stats: Vec<CardStat> = (0..10).map(|i| CardStat { name: if i == 0 { "Grip at 90 mph".into() } else { format!("Figure {i}") }, value: "1,234 kg".into(), best: i == 2 }).collect();
    let car = |n: usize| Entry { stats: stats.clone(), ..Entry::new(&format!("car:{n}"), "Serpent RT/10").car("x1").perf("PI 463").desc("3 parts fitted").sub("440 Magnum V8, 600 Nm") };
    let mut entries: Vec<Entry> = (0..3).map(car).collect();
    entries.push(Entry::new("", "4 to win").icon("trophy").greyed());
    CardSpec { title: "Garage".into(), header: vec!["£1.23K".into()], entries, selected, back: Some("< Back".into()), back_key: Some("back".into()), ..Default::default() }
}

#[test]
fn garage_cards_with_figures_fit_every_window_and_the_selected_one_sits_mid_screen() {
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    for (w, h) in [(1280.0, 720.0), (500.0, 625.0), (960.0, 540.0)] {
        for selected in [0, 2, 3] {
            let mut tree = Tree::new();
            tree.corner = [150.0, game::hud::chrome::menu_corner([w, h]).bottom()];
            let page = game::pages::common::card_page(&mut tree, &garage_cards(selected));
            let nav = ui::nav::Nav::of(&tree, page.root).unwrap();
            ui::nav::Nav::update(&mut tree, nav);
            if let Some(msg) = overlap_in(&mut tree, page.root, &font, w, h) {
                panic!("{msg} at {w}x{h}");
            }
            page.sync_carousel(&mut tree);
            tree.layout(page.root, Rect::new(0.0, 0.0, w, h), &font);
            let card = tree.n(page.carousel.unwrap()).children[selected];
            let c = tree.n(card).rect;
            assert!((c.center()[0] - w / 2.0).abs() <= 1.0 && c.x >= 0.0 && c.right() <= w, "card {selected} {c:?} at {w}x{h}");
            for i in tree.descendants(page.root) {
                let r = tree.n(i).rect;
                if matches!(tree.n(i).kind, Kind::Label { .. } | Kind::Button { .. }) {
                    assert!(r.y >= 8.0 && r.bottom() <= h - 8.0, "{} {r:?} fits at {w}x{h}", tree.n(i).box_name());
                }
            }
            for i in tree.descendants(card) {
                let r = tree.n(i).rect;
                assert!(r.x >= c.x && r.right() <= c.right() && r.bottom() <= c.bottom(), "{} {r:?} stays in its card {c:?}", tree.n(i).box_name());
            }
        }
    }
}

#[test]
fn the_money_and_fullscreen_boxes_sit_in_the_middle_of_the_top_bar() {
    let r = game::hud::chrome::menu_corner([1280.0, 720.0]);
    assert_eq!(r.center()[1], game::pages::common::TOP_BAR_H / 2.0);
}

#[test]
fn the_selected_card_sits_mid_screen_in_any_window_width() {
    use game::pages::common::{card_page, CardSpec, Entry};
    let Some(font) = font() else { return };
    for w in [1280.0, 640.0, 400.0] {
        for selected in [0, 3] {
            let mut tree = Tree::default();
            let spec = CardSpec { title: "Cards".into(), entries: (0..6).map(|i| Entry::new(&format!("k{i}"), "Card")).collect(), selected, ..Default::default() };
            let page = card_page(&mut tree, &spec);
            let area = Rect::new(0.0, 0.0, w, 720.0);
            tree.layout(page.root, area, &font);
            page.sync_carousel(&mut tree);
            tree.layout(page.root, area, &font);
            let card = tree.n(page.carousel.unwrap()).children[selected];
            assert!((tree.n(card).rect.center()[0] - w / 2.0).abs() <= 1.0, "card {selected} at width {w}");
        }
    }
}

#[test]
fn a_centred_card_page_puts_icon_and_title_mid_card_and_the_others_stay_at_the_top() {
    use game::pages::common::Entry;
    let Some(font) = font() else { return };
    let gaps = |cards_centred: bool| {
        let mut tree = Tree::default();
        let entries = vec![Entry::new("a", "Race").icon("race"), Entry::new("b", "Multiplayer").icon("multiplayer")];
        let page = game::pages::run::build(&mut tree, &game::pages::run::RunPage { title: "T".into(), entries, cards_centred, ..Default::default() });
        for _ in 0..3 {
            tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
        }
        tree.n(page.carousel.unwrap()).children.iter().map(|&card| {
            let col = tree.n(card).children[0];
            let (art, title) = (tree.n(col).children[0], tree.n(col).children[1]);
            let icon = tree.n(art).children[0];
            let (card, art, title) = (tree.n(card).rect, tree.n(icon).rect, tree.n(title).rect);
            assert!((title.center()[0] - card.center()[0]).abs() <= 1.0 && (art.center()[0] - card.center()[0]).abs() <= 1.0);
            (art.y - card.y, card.bottom() - title.bottom())
        }).collect::<Vec<_>>()
    };
    for (above, below) in gaps(true) {
        assert!((above - below).abs() <= 1.0, "{above} above, {below} below");
    }
    for (above, below) in gaps(false) {
        assert!(below > above + 40.0, "{above} above, {below} below");
    }
}

#[test]
fn a_card_paints_its_icon_in_the_asked_colour_and_its_pay_in_money_gold() {
    use game::pages::common::{card_page, CardSpec, Entry};
    use ui::layout::Kind;
    use ui::theme;
    let mut tree = Tree::default();
    let mut won = Entry::new("a", "A").icon("trophy");
    (won.icon_role, won.pay) = (Some(theme::Role::Gold), "\u{a3}100 per stage".into());
    let page = card_page(&mut tree, &CardSpec { title: "T".into(), entries: vec![won, Entry::new("b", "B").icon("trophy")], ..Default::default() });
    let nodes = tree.descendants(page.root);
    let icons: Vec<_> = nodes.iter().filter(|&&i| matches!(tree.n(i).kind, Kind::Icon { .. })).map(|&i| tree.n(i).color).collect();
    assert_eq!(icons[0], theme::GOLD);
    assert_ne!(icons[1], theme::GOLD);
    let pay = nodes.iter().find(|&&i| matches!(&tree.n(i).kind, Kind::Label { text, .. } if text.contains("PER STAGE"))).unwrap();
    assert_eq!(tree.n(*pay).color, theme::MONEY);
}

fn sample_roadmap(opponent: &str, traps: usize) -> game::pages::roadmap::Roadmap {
    use game::pages::roadmap::{Opponent, Roadmap, TrapMark};
    let stat = |name: &str, before: &str, after: &str| game::world_systems::run::compare::Stat { name: name.into(), before: before.into(), after: after.into(), better: Some(true) };
    Roadmap {
        stages: 6,
        done: if traps == 0 { 2 } else { 0 },
        races: vec![2, 5],
        retries: 1,
        opponent: Opponent { car: "rival".into(), name: opponent.into(), pi: 1210 },
        duel: if traps == 0 { vec![stat("Performance", "PI 1210", "PI 205"), stat("0-60 mph", "10.2 s", "12.4 s"), stat("Top speed", "140 mph", "138 mph"), stat("Grip at 30 mph", "0.95 g", "0.93 g")] } else { vec![] },
        route: vec![[0.0, 0.0], [300.0, 40.0], [420.0, 500.0]],
        length_m: 5080.0,
        weather: "fog".into(),
        pay: 1_250_000,
        laps: if traps == 0 { 4 } else { 1 },
        traps: (0..traps).map(|i| TrapMark { along: i as f32 / traps as f32, mph: 100 + i as i64 }).collect(),
    }
}

fn sample_ready(upgrades: usize) -> game::pages::ready::Ready {
    use game::pages::ready::{Part, Ready, Upgrade};
    let up = Upgrade { icon: "aero".into(), name: "Downforce".into(), level: 2, top: 4, change: "+157 kg downforce at 100 km/h, +15 kg".into() };
    Ready { stage: 6, stages: 6, slots: vec![Some(Part { icon: "gearbox".into(), name: "Sequential gearbox".into(), gain: "+21 PI".into() }), None, None], total: "+21 PI".into(), upgrades: vec![up; upgrades] }
}

fn ready_page(m: &game::pages::ready::Ready) -> game::pages::run::RunPage {
    use game::pages::common::Entry;
    game::pages::run::RunPage { entries: vec![Entry::new("go", "Start stage 6"), Entry::new("tune", "Tune car")], selected: 0, ready: Some(m.clone()), ..Default::default() }
}

#[test]
fn the_ready_screen_counts_upgrades_and_not_the_stock_level_and_leaves_the_name_room_however_many_there_are() {
    let Some(font) = font() else { return };
    let mut m = sample_ready(1);
    let text = |level: i64, top: i64| game::pages::ready::Upgrade { level, top, ..sample_ready(1).upgrades[0].clone() }.count_text();
    assert_eq!((text(2, 4), text(4, 4)), ("1 of 3".into(), "3 of 3".into()));
    (m.upgrades[0].level, m.upgrades[0].top) = (11, 21);
    for (w, h) in FRAMES {
        let (tree, page) = laid(&ready_page(&m), w, h, &font);
        let panel = game::pages::ready::layout(&m, tree.n(page.area.unwrap()).rect).upgrades;
        let used = font.width("DOWNFORCE", 1) + font.width("10 OF 20", 1);
        assert!(panel.w > used + 116.0, "{w}x{h}: {panel:?}");
    }
}

#[test]
fn a_long_change_keeps_only_the_whole_pieces_that_fit() {
    let Some(font) = font() else { return };
    let fit = |w| game::pages::ready::fit_change("+34 hp, +21 hp for 60 s", w, &font);
    assert_eq!(fit(1e6), "+34 hp, +21 hp for 60 s");
    assert_eq!(fit(font.width("+34 HP,", 1) + 4.0), "+34 hp");
    assert_eq!(fit(1.0), "");
}

#[test]
fn the_pause_menu_keeps_leaving_settings_and_resume_in_the_bottom_bar() {
    let model = |extras: &[&str], no_map: bool, narrow: bool| PauseModel { extras: extras.iter().map(|e| e.to_string()).collect(), no_map, narrow, ..Default::default() };
    let keys = |e: Vec<game::pages::common::Entry>| e.into_iter().map(|e| e.key).collect::<Vec<_>>();
    let stage = model(&["Restart stage", "Quit run"], true, false);
    assert_eq!(keys(pause::entries(&stage)), ["Restart stage", "Reset to road", "Tune car", "Photo Mode"]);
    assert_eq!((pause::leave_entry(&stage).unwrap().key.as_str(), keys(pause::footer(&stage))), ("Quit run", vec!["Settings".into(), "Resume".into()]));
    let roam = model(&["Change car", "Upgrades", "Leave free roam"], false, false);
    assert_eq!(keys(pause::entries(&roam)), ["Reset to road", "Map", "Car", "Photo Mode"]);
    assert_eq!(pause::leave_entry(&roam).unwrap().key, "Leave free roam");
    let phone = model(&["Restart stage", "Quit run"], true, true);
    assert_eq!(keys(pause::entries(&phone)).last().unwrap(), "Settings");
    assert_eq!(keys(pause::footer(&phone)), ["Resume"]);
    assert!(pause::leave_entry(&model(&[], true, false)).is_none(), "a lobby guest cannot leave from here");
}

#[test]
fn restarting_a_stage_shows_the_retries_left_and_asks_before_spending_one() {
    use game::pages::menus::{Effect, Menus};
    let paused = |retries: i64| {
        let mut m = Menus::default();
        m.pause_model = PauseModel { extras: vec!["Restart stage".into(), "Quit run".into()], retries, ..Default::default() };
        m.open_at("Restart stage");
        m
    };
    let focused = |m: &Menus, key: &str| m.page.as_ref().unwrap().node(key).is_some_and(|n| m.tree.focus == Some(n));
    let mut m = paused(3);
    assert_eq!(pause::entries(&m.pause_model)[0].extra, "3 left");
    assert!(focused(&m, "Restart stage"));
    for leave in [Nav::Accept, Nav::Back] {
        assert_eq!(m.press(Nav::Accept), vec![], "nothing is spent yet");
        assert!(m.popup_up() && m.pauses());
        assert_eq!(m.press(leave), vec![], "cancel is the default and the back action");
        assert!(!m.popup_up() && m.pause_up() && focused(&m, "Restart stage"), "back on the row that asked");
    }
    m.press(Nav::Accept);
    m.press(Nav::Right);
    assert_eq!(m.press(Nav::Accept), vec![Effect::RunKey("Restart stage".into())]);
    assert!(!m.is_open());
    assert!(confirm::restart_stage(3).body.contains("one of this stage's 3 free retries"));
    assert!(confirm::restart_stage(1).body.contains("this stage's last free retry"));
}

#[test]
fn the_pause_menu_and_song_title_fit_every_window_without_scrolling() {
    let Some(font) = font() else { return };
    for extras in [vec!["Restart stage", "Quit run"], vec!["Change car", "Upgrades", "Leave free roam"]] {
        for (w, h) in FRAMES {
            let mut m = game::pages::menus::Menus::default();
            m.pause_model = PauseModel { extras: extras.iter().map(|e| e.to_string()).collect(), ..Default::default() };
            m.open();
            m.set_size([w, h]);
            m.update();
            let page = m.page.as_ref().unwrap();
            let root = page.root;
            assert_eq!(m.tree.focus, page.node("Resume"), "{w}x{h}");
            m.tree.layout(root, Rect::new(0.0, 0.0, w, h), &font);
            let song = [font.width("WUFO - Long song title", 1), font.height(1)];
            let at = m.song_spot(song, w).unwrap();
            let song = Rect::new(at[0], at[1], song[0], song[1]);
            let rects: Vec<(String, Rect)> = m.page.as_ref().unwrap().keys.iter().map(|(n, k)| (k.clone(), m.tree.n(*n).rect)).collect();
            for (i, (k, r)) in rects.iter().enumerate() {
                assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{w}x{h}: {k} {r:?}");
                for (other, o) in rects[i + 1..].iter().map(|(k, r)| (k.as_str(), r)).chain([("the song title", &song)]) {
                    let c = r.intersect(o);
                    assert!(c.w <= 0.0 || c.h <= 0.0, "{w}x{h}: {k} touches {other}");
                }
            }
            let bar = m.tree.n(m.page.as_ref().unwrap().node("Resume").unwrap()).rect.y;
            assert!(m.page.as_ref().unwrap().rows.iter().all(|&r| m.tree.n(r).rect.bottom() <= bar), "{w}x{h}: the rows need scrolling");
        }
    }
}

#[test]
fn a_performance_index_is_drawn_blue_on_cards_and_in_the_compare_table() {
    use game::pages::common::{card_page, CardSpec, Entry};
    use ui::layout::Kind;
    let blue = |tree: &Tree| {
        let pis: Vec<_> = tree.nodes.iter().filter(|n| matches!(&n.kind, Kind::Label { text, .. } if text.to_uppercase().starts_with("PI "))).collect();
        assert!(!pis.is_empty());
        pis[0].color == ui::theme::role_color(ui::theme::Role::Accent)
    };
    let mut tree = Tree::new();
    let spec = CardSpec { title: "Cars".into(), entries: vec![Entry::new("car:a", "A").car("x1").perf("PI 250")], ..Default::default() };
    card_page(&mut tree, &spec);
    assert!(blue(&tree), "card");
    let mut tree = Tree::new();
    let stats = vec![game::world_systems::run::compare::Stat { name: "Performance".into(), before: "PI 250".into(), after: "PI 260".into(), better: Some(true) }];
    confirm::open(&mut tree, &ConfirmSpec { title: "t".into(), body: "b".into(), stats, actions: vec![Action::new("Ok", "ok")], default_index: 0, back_index: -1 }, true);
    assert!(blue(&tree), "compare before value");
}


fn parts_run_page(n: usize) -> game::pages::run::RunPage {
    use game::pages::common::Entry;
    use ui::theme::Role;
    let entries = (0..n).map(|i| Entry::new(&format!("part:{i}"), &format!("Part {i}")).icon("tire").perf("+21 PI").value("$4,200", Role::Money)).collect();
    let slots = vec![Entry::new("", "Fitted tyres").icon("tire").perf("+84 PI"), Entry::new("", "Nitrous bottle").icon("nitrous").perf("+21 PI"), Entry::new("", "Empty")];
    game::pages::run::RunPage { id: "Parts".into(), title: "Hatch parts".into(), list: true, slots, slots_total: "+97 PI".into(), entries, footer: vec![Entry::new("back", "Back")], back_key: Some("back".into()), ..Default::default() }
}

#[test]
fn the_parts_list_draws_each_parts_points_and_the_total_in_blue() {
    use ui::layout::Kind;
    let mut run = parts_run_page(1);
    run.entries[0].perf = "+11 PI".into();
    run.slots[0].perf = "+22 PI".into();
    run.slots_total = "+33 PI".into();
    run.slots_pi = "PI 444".into();
    let mut tree = Tree::new();
    game::pages::run::build(&mut tree, &run);
    for want in ["+11 PI", "+22 PI", "+33 PI", "PI 444"] {
        let label = tree.nodes.iter().find(|n| matches!(&n.kind, Kind::Label { text, .. } if text == want)).unwrap_or_else(|| panic!("{want} is not drawn"));
        assert_eq!(label.color, ui::theme::role_color(ui::theme::Role::Accent), "{want}");
    }
}

#[test]
fn the_parts_list_opens_on_the_last_enabled_card_when_the_selected_one_is_greyed() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let mut run = parts_run_page(14);
    run.entries[13].greyed = true;
    run.selected = 13;
    let page = game::pages::run::build(&mut tree, &run);
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("part:12"));
}

#[test]
fn the_parts_list_scrolls_to_keep_the_focused_card_in_view() {
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &parts_run_page(40));
    let area = Rect::new(0.0, 0.0, 1280.0, 720.0);
    tree.layout(page.root, area, &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    let scroll = tree.descendants(page.root).into_iter().find(|&i| matches!(tree.n(i).kind, Kind::Scroll { .. })).unwrap();
    for _ in 0..36 {
        N::handle(&mut tree, nav, Nav::Down);
    }
    for _ in 0..4 {
        tree.layout(page.root, area, &font);
    }
    let card = tree.n(page.node("part:36").unwrap()).rect;
    let view = tree.n(scroll).rect;
    assert!(card.y >= view.y && card.y + card.h <= view.y + view.h + 1.0, "card {card:?} outside {view:?}");
}

#[test]
fn the_engine_list_opens_on_the_fitted_engine_and_moves_with_the_pad() {
    let Some(font) = font() else { return };
    let row = |id: &str| game::pages::common::Entry::new(&format!("engine:{id}"), id).desc("From a car");
    let entries = vec![row("own"), row("big"), row("blown").greyed()];
    let run = game::pages::run::RunPage { id: "Engines".into(), list: true, entries, selected: 1, footer: vec![game::pages::common::Entry::new("back", "Back")], back_key: Some("back".into()), ..Default::default() };
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &run);
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("engine:big"));
    for (a, key) in [(Nav::Up, "engine:own"), (Nav::Down, "engine:big")] {
        let o = N::handle(&mut tree, nav, a);
        assert!(matches!(o, Outcome::Moved(n) if Some(n) == page.node(key)), "{a:?} should land on {key}, got {o:?}");
    }
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("engine:big".into()));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("back".into()));
}

const FRAMES: [(f32, f32); 9] = [(360.0, 800.0), (400.0, 640.0), (400.0, 720.0), (500.0, 625.0), (640.0, 720.0), (800.0, 720.0), (960.0, 540.0), (1280.0, 720.0), (1560.0, 720.0)];

fn painted_pages() -> Vec<(String, game::pages::run::RunPage)> {
    use game::pages::common::Entry;
    use game::pages::run::RunPage;
    use game::pages::{finish::Finish, gift::Gift, results::Results};
    let one = || vec![Entry::new("continue", "Continue")];
    let mut out = vec![];
    for (time_s, penalty_s, pay) in [(Some(612.4), 0.0, 40), (Some(612.4), 12.5, 1_250_000), (None, 12.5, 40)] {
        let r = Results { stage: 6, stages: 6, time_s, penalty_s, target_s: 618.0, lines: vec![("Stage pay", pay), ("Speed bonus", pay), ("Coins", pay), ("Stunts", 0)], purse: 9 * pay, graph: sample_graph(8), tickets: None };
        out.push((format!("cleared {time_s:?} {pay}"), RunPage { results: Some(r), entries: one(), ..Default::default() }));
        let f = Finish { stage: 6, time_s, opponent: "A Rival With A Long Name".into(), target_s: 618.0, penalty_s, stopped: time_s.is_none().then(|| "Out of time".into()), tickets: None, flash: None };
        out.push((format!("finish {time_s:?}"), RunPage { finish: Some(f), replay: true, entries: one(), ..Default::default() }));
    }
    for name in ["Rival", "A Rival With A Long Name"] {
        for traps in [0, 10] {
            out.push((format!("briefing {name} {traps}"), RunPage { roadmap: Some(sample_roadmap(name, traps)), entries: one(), ..Default::default() }));
        }
    }
    {
        use game::pages::intro::{Contender, Intro};
        let skip = || vec![Entry::new("go", "Skip")];
        for deal in [false, true] {
            let traps = Intro::Traps { stage: 1, stages: 5, trap: 10, traps: 10, mph: 188, deal };
            out.push((format!("intro traps {deal}"), RunPage { intro: Some(traps), entries: skip(), back_key: Some("go".into()), ..Default::default() }));
        }
        let car = |id: &str| Contender { car: id.into(), name: "A Rival With A Long Name".into(), pi: 888 };
        for (laps, retries, last) in [(1, 0, false), (3, 2, true)] {
            let versus = Intro::Versus { stage: 5, you: car("mine"), boss: car("rival"), laps, retries, last };
            out.push((format!("intro versus {laps}"), RunPage { intro: Some(versus), entries: one(), back_key: Some("go".into()), ..Default::default() }));
        }
    }
    for n in 0..=5 {
        out.push((format!("ready {n}"), ready_page(&sample_ready(n))));
    }
    let lines = ["Stages cleared", "Earned", "Money"].map(|l| (l.to_string(), "£8.88M".to_string(), ui::theme::INK)).to_vec();
    let gift = Gift { car: "rival".into(), name: "A Rival With A Long Name".into(), beat: "You beat the rival".into(), lines };
    out.push(("victory".into(), RunPage { gift: Some(gift), entries: vec![Entry::new("garage", "Garage"), Entry::new("menu", "Main menu")], ..Default::default() }));
    for (_, p) in &mut out {
        p.gear = true;
    }
    out
}

fn laid(run: &game::pages::run::RunPage, w: f32, h: f32, font: &FontMetrics) -> (Tree, game::pages::common::Page) {
    let mut tree = Tree { narrow: w < ui::layout::NARROW_BELOW, ..Tree::new() };
    let page = game::pages::run::build(&mut tree, run);
    for _ in 0..4 {
        tree.layout(page.root, Rect::new(0.0, 0.0, w, h), font);
    }
    (tree, page)
}

#[test]
fn screens_between_stages_draw_inside_the_room_between_the_bars_at_every_size() {
    let Some(font) = font() else { return };
    for (name, run) in painted_pages() {
        for (w, h) in FRAMES {
            let (tree, page) = laid(&run, w, h, &font);
            let area = tree.n(page.area.unwrap()).rect;
            let mut out = ui::DrawList::default();
            run.paint(10.0, area, &font, &mut out);
            assert!(!out.quads.is_empty(), "{name}");
            let buttons: Vec<Rect> = page.keys.iter().map(|(n, _)| tree.n(*n).rect).collect();
            for q in out.quads.iter().filter(|q| q.uv[0] != -4.0 && q.color[3] > 0.0) {
                let r = Rect::new(q.rect[0], q.rect[1], q.rect[2], q.rect[3]);
                assert!(r.x >= 0.0 && r.right() <= w && r.y >= area.y - 4.0, "{name} at {w}x{h}: {r:?} leaves {area:?}");
                assert!(buttons.iter().all(|b| r.right() <= b.x || r.x >= b.right() || r.bottom() <= b.y || r.y >= b.bottom()), "{name} at {w}x{h}: {r:?} meets a button");
            }
        }
    }
}

#[test]
fn only_a_lap_races_briefing_shows_the_opponents_car_and_a_trap_stages_shows_a_sign_per_trap() {
    let Some(font) = font() else { return };
    for traps in [0, 10] {
        let run = game::pages::run::RunPage { roadmap: Some(sample_roadmap("Rival", traps)), entries: vec![game::pages::common::Entry::new("go", "Continue")], ..Default::default() };
        for (w, h) in FRAMES {
            let (tree, page) = laid(&run, w, h, &font);
            let mut out = ui::DrawList::default();
            out.preview_ready = vec!["rival".into()];
            run.paint(10.0, tree.n(page.area.unwrap()).rect, &font, &mut out);
            let cars: Vec<_> = out.quads.iter().filter(|q| q.uv[0] == -4.0).collect();
            assert_eq!(cars.len(), if traps == 0 { 1 } else { 0 }, "{w}x{h}");
            assert!(cars.iter().all(|q| q.uv[2] == 1.0), "drawn at the size it is shown at {w}x{h}");
        }
    }
}

#[test]
fn every_part_of_the_ready_screen_slides_off_the_nearest_edge() {
    use game::pages::ready::{layout, Leaving, LEAVE_S};
    let Some(font) = font() else { return };
    let run = ready_page(&sample_ready(1));
    for (w, h) in FRAMES {
        let (mut tree, page) = laid(&run, w, h, &font);
        tree.bleed_backdrops(page.root, Rect::new(0.0, 0.0, w, h));
        let mut shown = ui::DrawList::default();
        ui::paint(&tree, page.root, &font, &mut shown);
        let area = tree.n(page.area.unwrap()).rect;
        run.paint(10.0, area, &font, &mut shown);
        let ready = run.ready.as_ref().unwrap();
        let mut leaving = Leaving::new(ready, area, [w, h], shown.quads.clone());
        let at = |l: &Leaving| {
            let mut out = ui::DrawList::default();
            l.paint(&mut out);
            out.quads
        };
        assert_eq!(at(&leaving), shown.quads, "{w}x{h}: it starts where it stood");
        assert!(leaving.step(LEAVE_S * 0.5));
        let lay = layout(ready, area);
        for (a, b) in shown.quads.iter().zip(at(&leaving)) {
            let (cx, cy) = (a.rect[0] + a.rect[2] * 0.5, a.rect[1] + a.rect[3] * 0.5);
            let (dx, dy) = (b.rect[0] - a.rect[0], b.rect[1] - a.rect[1]);
            let right_way = if cy < lay.strip.bottom() { dy < 0.0 && dx == 0.0 } else if cy > area.bottom() { dy > 0.0 && dx == 0.0 } else if lay.parts.contains([cx, cy]) { dx < 0.0 && dy == 0.0 } else { dx > 0.0 && dy == 0.0 };
            assert!(right_way, "{w}x{h}: {a:?} moved by {dx}, {dy}");
        }
        assert!(!leaving.step(LEAVE_S));
        for q in at(&leaving) {
            let [x, y, qw, qh] = q.rect;
            assert!(x + qw <= 0.0 || y + qh <= 0.0 || x >= w || y >= h, "{w}x{h}: {q:?} is still on screen");
        }
    }
}

#[test]
fn the_ready_screen_leaves_the_car_on_the_road_in_clear_view() {
    let Some(font) = font() else { return };
    let run = ready_page(&sample_ready(1));
    for (w, h) in FRAMES {
        let (tree, page) = laid(&run, w, h, &font);
        let mut out = ui::DrawList::default();
        ui::paint(&tree, page.root, &font, &mut out);
        let area = tree.n(page.area.unwrap()).rect;
        run.paint(10.0, area, &font, &mut out);
        let lay = game::pages::ready::layout(run.ready.as_ref().unwrap(), area);
        let c = if lay.parts.y == lay.upgrades.y { [(lay.parts.right() + lay.upgrades.x) * 0.5, lay.parts.center()[1]] } else { [lay.parts.center()[0], (lay.parts.bottom() + lay.upgrades.y) * 0.5] };
        let over = out.quads.iter().find(|q| q.color[3] > 0.0 && q.rect[0] <= c[0] && c[0] <= q.rect[0] + q.rect[2] && q.rect[1] <= c[1] && c[1] <= q.rect[1] + q.rect[3]);
        assert!(over.is_none(), "{w}x{h}: {over:?} covers the road between the panels");
    }
}

#[test]
fn the_route_is_turned_to_fill_its_panel_and_starts_on_the_left() {
    let r = Rect::new(100.0, 50.0, 400.0, 100.0);
    for route in [[[0.0, 0.0], [20.0, 500.0], [0.0, 1000.0]], [[0.0, 1000.0], [20.0, 500.0], [0.0, 0.0]]] {
        let line = game::pages::roadmap::fit_route(&route, r);
        assert!(line.iter().all(|p| p[0] >= r.x - 0.1 && p[0] <= r.right() + 0.1 && p[1] >= r.y - 0.1 && p[1] <= r.bottom() + 0.1), "{line:?}");
        assert!(line[2][0] - line[0][0] > 0.9 * r.w, "a route running up the map lies along the panel: {line:?}");
    }
}

fn sample_graph(players: usize) -> game::pages::stage_graph::StageGraph {
    use game::pages::stage_graph::{Curve, StageGraph};
    let curve = |i: usize| Curve { name: format!("P{i}"), color: ui::theme::PLAYERS[i % 7], points: (0..=20).map(|k| [k as f64 * (30.0 + i as f64), k as f64 * 250.0]).collect() };
    StageGraph { stage_m: 5000.0, curves: (0..players).map(curve).collect() }
}

#[test]
fn the_graph_fills_the_room_under_the_times_and_hides_when_there_is_none() {
    use game::pages::results::{graph_room, layout, paint, Results};
    let Some(font) = font() else { return };
    let page = |penalty_s, players| Results { stage: 1, stages: 3, time_s: Some(50.0), penalty_s, target_s: 55.0, lines: vec![("a", 100), ("b", 50)], purse: 400, graph: sample_graph(players), tickets: None };
    let quads = |r: &Results, area: Rect| {
        let mut out = ui::DrawList::default();
        paint(r, 10.0, area, &font, &mut out);
        out.quads
    };
    let tall = Rect::new(48.0, 100.0, 1184.0, 500.0);
    for (penalty_s, players) in [(0.0, 2), (2.5, 9)] {
        let (with, without) = (quads(&page(penalty_s, players), tall), quads(&page(penalty_s, 0), tall));
        let extra: Vec<_> = with.iter().filter(|q| !without.contains(q)).collect();
        assert_eq!(with.len(), without.len() + extra.len(), "the rest of the page stays where it was");
        let room = graph_room(&page(penalty_s, players), &layout(&page(penalty_s, players), tall), &font).unwrap();
        assert!(extra.len() > 20);
        for q in extra {
            let [x, y, w, h] = q.rect;
            assert!(x >= room.x - 1.0 && y >= room.y - 0.5 && x + w <= room.right() + 1.0 && y + h <= room.bottom() + 0.5, "{:?} outside {room:?}", q.rect);
        }
    }
    for small in [Rect::new(20.0, 80.0, 500.0, 500.0), Rect::new(48.0, 80.0, 800.0, 250.0)] {
        assert_eq!(quads(&page(2.5, 9), small), quads(&page(2.5, 0), small), "{small:?}");
    }
}

#[test]
fn the_stage_pay_counts_in_and_the_money_ends_on_the_purse() {
    let r = game::pages::results::Results { stage: 1, stages: 3, time_s: Some(50.0), penalty_s: 0.0, target_s: 55.0, lines: vec![("a", 100), ("b", 50)], purse: 400, graph: Default::default(), tickets: None };
    assert_eq!((r.purse_at(0.0), r.purse_at(20.0)), (250, 400), "the money must not give the total away early");
    let Some(font) = font() else { return };
    let visible = |t| {
        let mut out = ui::DrawList::default();
        game::pages::results::paint(&r, t, Rect::new(48.0, 100.0, 1184.0, 500.0), &font, &mut out);
        out.quads.iter().filter(|q| q.color[3] > 0.0).count()
    };
    assert!(visible(0.1) < visible(10.0), "lines arrive over time");
    assert!((20..40).any(|i| visible(i as f32 * 0.1) > visible(10.0)), "coins fly once the total lands, then go");
}

#[test]
fn a_frame_keeps_the_way_back_bottom_left_and_the_main_action_bottom_right_and_focused() {
    let Some(font) = font() else { return };
    for (w, h) in FRAMES {
        let (mut tree, page) = laid(&ready_page(&sample_ready(1)), w, h, &font);
        let rect = |k: &str| tree.n(page.node(k).unwrap()).rect;
        let (tune, go) = (rect("tune"), rect("go"));
        assert!(tune.right() <= go.x && go.y == tune.y && go.bottom() <= h, "{w}x{h}");
        assert_eq!(tune.x, w - go.right(), "both sit the same distance in from their side at {w}x{h}");
        let nav = N::of(&tree, page.root).unwrap();
        N::update(&mut tree, nav);
        assert_eq!(tree.focus, page.node("go"));
        assert_eq!(N::handle(&mut tree, nav, Nav::Right), Outcome::Ignored);
        assert_eq!(N::handle(&mut tree, nav, Nav::Left), Outcome::Moved(page.node("tune").unwrap()));
    }
}

#[test]
fn the_parts_list_moves_up_and_down_past_the_fitted_parts_and_ends_on_back() {
    let Some(font) = font() else { return };
    for (w, h) in FRAMES {
        let (mut tree, page) = laid(&parts_run_page(3), w, h, &font);
        let nav = N::of(&tree, page.root).unwrap();
        N::update(&mut tree, nav);
        assert_eq!(tree.focus, page.node("part:0"));
        for key in ["part:1", "part:2", "back"] {
            assert_eq!(N::handle(&mut tree, nav, Nav::Down), Outcome::Moved(page.node(key).unwrap()), "{key} at {w}x{h}");
        }
        assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("back".into()));
        let r = tree.n(page.node("part:0").unwrap()).rect;
        assert!(r.x >= 0.0 && r.right() <= w && r.h >= ui::theme::MENU_ROW_H as f32 && r.bottom() <= h - 86.0, "{w}x{h}: {r:?}");
    }
}

#[test]
fn an_unselected_card_dims_what_it_holds_but_stays_a_solid_panel() {
    use game::pages::common::{card_page, CardSpec, Entry};
    let mut tree = Tree::new();
    let spec = CardSpec { title: "Cars".into(), entries: vec![Entry::new("a", "A"), Entry::new("b", "B")], ..Default::default() };
    let page = card_page(&mut tree, &spec);
    let seen = |tree: &Tree| {
        let cards = tree.n(page.carousel.unwrap()).children.clone();
        cards.iter().map(|&c| (tree.n(c).alpha, tree.n(tree.n(c).children[0]).alpha)).collect::<Vec<_>>()
    };
    let dim = seen(&tree)[1].1;
    assert!(dim < 1.0);
    assert_eq!(seen(&tree), [(1.0, 1.0), (1.0, dim)]);
    let x = page.row_x(&tree) - game::pages::common::CAROUSEL.step;
    page.set_row_x(&mut tree, x);
    assert_eq!(seen(&tree), [(1.0, dim), (1.0, 1.0)], "the dimming follows the row");
}

#[test]
fn every_slider_on_a_page_starts_and_ends_at_the_same_place() {
    use game::pages::tune::Split;
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    for w in [400.0, 960.0, 1280.0] {
        let mut tree = Tree::new();
        let page = game::pages::tune::build(&mut tree, [0.2, -0.3, 0.0, 0.1], Split::Open(0.4), true);
        for _ in 0..4 {
            tree.layout(page.root, Rect::new(0.0, 0.0, w, 720.0), &font);
        }
        let spans: Vec<_> = tree.nodes.iter().filter(|n| matches!(n.kind, Kind::Slider { .. })).map(|n| (n.rect.x, n.rect.w)).collect();
        assert_eq!(spans.len(), 4);
        assert!(spans.iter().all(|s| *s == spans[0]), "{w} wide: {spans:?}");
    }
}

#[test]
fn a_ticket_shows_its_photo_and_a_miss_never_does() {
    use game::pages::tickets::{paint, Tickets};
    use game::world_systems::run::speed_traps::{Passed, Trap};
    let Some(font) = font() else { return };
    let trap = |mph| Trap { sample: 1, at: [0.0; 2], dir: [1.0, 0.0], target_mph: 50, passed: Some(Passed::At(mph)), passed_s: 0.0 };
    let m = Tickets { traps: vec![trap(50), trap(10), trap(50)], to_spend: 0 };
    let photos = |area: Rect| {
        let mut out = ui::DrawList::default();
        out.photos = vec![true, true, false];
        paint(&m, 9.0, area, &font, &mut out);
        out.quads.iter().filter(|q| q.uv[0] == -3.0).map(|q| q.rect).collect::<Vec<_>>()
    };
    let shown = photos(Rect::new(0.0, 0.0, 1184.0, 200.0));
    assert_eq!(shown.len(), 1);
    assert!(shown[0][1] > 0.0 && shown[0][1] + shown[0][3] < 200.0);
    for tile_h in 85..400 {
        let shown = photos(Rect::new(0.0, 0.0, 900.0, tile_h as f32));
        assert_eq!(shown.len(), 1, "a ticket {tile_h} high");
        assert!(shown[0][1] > 0.0 && shown[0][3] >= 24.0 && shown[0][1] + shown[0][3] < tile_h as f32);
    }
    assert!(photos(Rect::new(0.0, 0.0, 900.0, 50.0)).is_empty(), "no room at all");
}

mod upgrade_spin {
    use game::pages::common::Entry;
    use game::pages::menus::{Effect, Menus};
    use game::pages::run::RunPage;
    use game::pages::spin::{Cue, SPIN};
    use ui::layout::Rect;
    use ui::nav::Action;
    use ui::{DrawList, FontMetrics};

    fn card(id: &str) -> Entry {
        Entry::new(id, id).icon("generic").desc("+1% of something").perf("Level 0 -> 1")
    }

    fn draft(deal: u64) -> RunPage {
        RunPage {
            id: "Draft".into(),
            title: "Pick one".into(),
            entries: ["a", "b", "c"].map(card).to_vec(),
            reel: ["a", "b", "c", "d", "e"].map(card).to_vec(),
            deal,
            left_actions: vec![Entry::new("save_quit", "Save & quit")],
            actions: vec![Entry::new("continue", "Continue").main()],
            ..Default::default()
        }
    }

    fn layout(m: &mut Menus, font: &FontMetrics) {
        m.update();
        for r in m.roots() {
            m.tree.layout(r, Rect::new(0.0, 0.0, 1280.0, 720.0), font);
        }
    }

    fn open(page: RunPage) -> (Menus, FontMetrics) {
        let (mut m, font) = (Menus::default(), ui::text::test_font(8.0));
        m.open_run(page);
        layout(&mut m, &font);
        (m, font)
    }

    fn reel_cues(m: &mut Menus) -> Vec<Cue> {
        m.take_sounds().into_iter().filter_map(|s| if let game::pages::menu_sound::MenuSound::Reel(c) = s { Some(c) } else { None }).collect()
    }

    #[test]
    fn a_press_that_lands_the_spin_clunks_and_makes_no_other_sound() {
        use game::pages::menu_sound::MenuSound;
        for a in [Action::Accept, Action::Back, Action::Right, Action::Down] {
            let (mut m, font) = open(draft(1));
            run_for(&mut m, &font, 0.2);
            m.take_sounds();
            m.press(a);
            assert_eq!(m.take_sounds(), [MenuSound::Reel(Cue::Clunk)], "{a:?}");
        }
        let (mut m, font) = open(draft(1));
        run_for(&mut m, &font, 0.2);
        m.take_sounds();
        m.pointer_down([5.0, 5.0]);
        m.pointer_up([5.0, 5.0]);
        assert_eq!(m.take_sounds(), [MenuSound::Reel(Cue::Clunk)]);
    }

    #[test]
    fn a_turning_reel_blurs_its_cards_only_while_it_turns() {
        let (mut m, font) = open(draft(1));
        let blurred = |m: &Menus| {
            let mut out = DrawList::default();
            out.shutter_s = 0.01;
            m.roots().into_iter().for_each(|r| ui::draw::paint(&m.tree, r, &font, &mut out));
            out.quads.iter().filter(|q| q.blur[1] != 0.0).count()
        };
        let tick = |m: &mut Menus| {
            m.spin_tick(0.01);
            layout(m, &font);
            m.measure_speeds(0.01);
        };
        assert_eq!(blurred(&m), 0);
        (0..30).for_each(|_| tick(&mut m));
        assert!(blurred(&m) > 0);
        m.press(ui::nav::Action::Accept);
        tick(&mut m);
        assert_eq!(blurred(&m), 0);
    }

    fn run_for(m: &mut Menus, font: &FontMetrics, secs: f32) {
        for _ in 0..(secs * 100.0).round() as u32 {
            m.glide_tick(0.01);
            m.spin_tick(0.01);
            layout(m, font);
        }
    }

    fn picture(m: &Menus, font: &FontMetrics) -> Vec<([f32; 4], [f32; 4])> {
        let mut out = DrawList::default();
        for r in m.roots() {
            ui::draw::paint(&m.tree, r, font, &mut out);
        }
        out.quads.iter().map(|q| (q.rect, q.color)).collect()
    }

    fn presses(fx: &[Effect]) -> Vec<String> {
        fx.iter().filter_map(|e| if let Effect::RunKey(k) = e { Some(k.clone()) } else { None }).collect()
    }

    #[test]
    fn the_cards_land_one_after_another_from_the_left() {
        let (mut m, font) = open(draft(1));
        assert_eq!(m.spin_landed(), Some(0));
        run_for(&mut m, &font, SPIN.spin_s - 0.05);
        assert_eq!(m.spin_landed(), Some(0));
        run_for(&mut m, &font, 0.1);
        assert_eq!(m.spin_landed(), Some(1));
        run_for(&mut m, &font, SPIN.gap_s);
        assert_eq!(m.spin_landed(), Some(2));
        run_for(&mut m, &font, SPIN.gap_s);
        assert_eq!(m.spin_landed(), None);
    }

    #[test]
    fn a_spin_ticks_while_it_turns_and_clunks_once_for_each_card() {
        let (mut m, font) = open(draft(1));
        run_for(&mut m, &font, SPIN.spin_s + 3.0 * SPIN.gap_s);
        let cues = reel_cues(&mut m);
        assert_eq!(cues.iter().filter(|c| **c == Cue::Clunk).count(), 3);
        assert!(cues.iter().filter(|c| **c == Cue::Tick).count() > 3);
        assert!(m.take_sounds().is_empty());
    }

    #[test]
    fn a_press_during_the_spin_lands_every_card_and_picks_nothing() {
        for a in [Action::Accept, Action::Back, Action::Right, Action::Down] {
            let (mut m, font) = open(draft(1));
            run_for(&mut m, &font, 0.2);
            assert_eq!(presses(&m.press(a)), Vec::<String>::new(), "{a:?}");
            layout(&mut m, &font);
            assert_eq!(m.spin_landed(), None);
            assert_eq!(presses(&m.press(Action::Accept)), ["a"], "{a:?} left the selection on the first card");
        }
    }

    #[test]
    fn a_tap_during_the_spin_lands_every_card_and_picks_nothing() {
        let (mut m, font) = open(draft(1));
        run_for(&mut m, &font, 0.2);
        let row = m.page.as_ref().unwrap().carousel.unwrap();
        let at = m.tree.n(m.tree.n(row).children[0]).rect.center();
        let mut fx = m.pointer_down(at);
        layout(&mut m, &font);
        fx.extend(m.pointer_up(at));
        assert_eq!(presses(&fx), Vec::<String>::new());
        assert_eq!(m.spin_landed(), None);
    }

    #[test]
    fn a_wheel_scroll_during_the_spin_lands_every_card_and_picks_nothing() {
        let (mut m, font) = open(draft(1));
        run_for(&mut m, &font, 0.2);
        m.wheel(1.0);
        layout(&mut m, &font);
        assert_eq!(m.spin_landed(), None);
        assert_eq!(presses(&m.press(Action::Accept)), ["a"]);
    }

    #[test]
    fn after_landing_the_page_looks_like_one_that_never_spun_and_navigates() {
        let (mut m, font) = open(draft(1));
        assert_ne!(picture(&m, &font), picture(&open(draft(0)).0, &font));
        run_for(&mut m, &font, SPIN.spin_s + 3.0 * SPIN.gap_s);
        let (mut still, _) = open(draft(0));
        run_for(&mut still, &font, 0.1);
        assert_eq!(picture(&m, &font), picture(&still, &font));
        m.press(Action::Right);
        layout(&mut m, &font);
        assert_eq!(presses(&m.press(Action::Accept)), ["b"]);
        m.press(Action::Down);
        assert!(["continue", "save_quit"].contains(&presses(&m.press(Action::Accept))[0].as_str()));
    }

    #[test]
    fn a_rebuilt_page_keeps_spinning_and_a_landed_offer_never_spins_again() {
        let (mut m, font) = open(draft(1));
        run_for(&mut m, &font, SPIN.spin_s + 0.05);
        m.open_run(draft(1));
        layout(&mut m, &font);
        assert_eq!(m.spin_landed(), Some(1), "a rebuild mid-spin carries on");
        run_for(&mut m, &font, 2.0 * SPIN.gap_s);
        m.open_run(draft(1));
        assert_eq!(m.spin_landed(), None);
        m.close_run();
        m.open_run(draft(1));
        assert_eq!(m.spin_landed(), None, "going back does not replay");
        m.open_run(draft(2));
        assert_eq!(m.spin_landed(), Some(0), "a new offer spins");
    }

    fn with_reroll(deal: u64) -> RunPage {
        RunPage { under_cards: vec![Entry::new("reroll", "Reroll").icon("dice").value("1 ticket", ui::theme::Role::Gold), Entry::new("repair", "Repair 60%").icon("repair").value("3 tickets", ui::theme::Role::Gold)], ..draft(deal) }
    }

    #[test]
    fn down_from_any_card_reaches_the_row_under_the_cards_then_the_bottom_bar_and_up_returns_to_that_card() {
        for (i, card) in ["a", "b", "c"].into_iter().enumerate() {
            let (mut m, font) = open(with_reroll(0));
            for _ in 0..i {
                m.press(Action::Right);
                layout(&mut m, &font);
            }
            m.press(Action::Down);
            let under = |m: &mut Menus| ["reroll", "repair"].contains(&presses(&m.press(Action::Accept))[0].as_str());
            assert!(under(&mut m), "down from {card}");
            m.press(Action::Down);
            assert!(["continue", "save_quit"].contains(&presses(&m.press(Action::Accept))[0].as_str()));
            m.press(Action::Up);
            assert!(under(&mut m));
            m.press(Action::Up);
            assert_eq!(presses(&m.press(Action::Accept)), [card]);
        }
    }

    #[test]
    fn a_reroll_spins_the_new_cards_with_a_card_selected_and_a_spent_one_is_skipped() {
        let (mut m, font) = open(with_reroll(0));
        m.press(Action::Down);
        let mut spent = with_reroll(2);
        spent.under_cards.iter_mut().for_each(|e| *e = e.clone().greyed());
        m.open_run(spent);
        layout(&mut m, &font);
        assert_eq!(m.spin_landed(), Some(0));
        m.press(Action::Accept);
        layout(&mut m, &font);
        assert_eq!(presses(&m.press(Action::Accept)), ["a"]);
        m.press(Action::Down);
        assert!(["continue", "save_quit"].contains(&presses(&m.press(Action::Accept))[0].as_str()));
    }

    #[test]
    fn a_tap_on_the_reroll_presses_it() {
        let (mut m, font) = open(with_reroll(0));
        let at = m.tree.n(m.page.as_ref().unwrap().node("reroll").unwrap()).rect.center();
        m.pointer_down(at);
        layout(&mut m, &font);
        assert_eq!(presses(&m.pointer_up(at)), ["reroll"]);
    }

    #[test]
    fn the_reroll_and_repair_sit_centred_between_the_cards_and_the_bottom_bar_at_every_size() {
        let Some(font) = super::font() else { return };
        for (w, h) in [(1280.0, 720.0), (1560.0, 600.0), (500.0, 625.0), (400.0, 640.0)] {
            let mut tree = ui::Tree::new();
            tree.corner = [150.0, game::hud::chrome::menu_corner([w, h]).bottom()];
            let strip = Some(game::pages::common::Strip { stages: 6, done: 1, current: None });
            let page = game::pages::run::build(&mut tree, &RunPage { strip, header: vec!["Levels last for this run".into(), "Rival PI 412".into()], ..with_reroll(0) });
            for _ in 0..4 {
                tree.layout(page.root, Rect::new(0.0, 0.0, w, h), &font);
            }
            let b = tree.n(page.node("reroll").unwrap()).rect;
            let card = tree.n(tree.n(page.carousel.unwrap()).children[0]).rect;
            let bar = tree.n(page.node("save_quit").unwrap()).rect;
            let stages = tree.descendants(page.root).into_iter().find(|&i| matches!(&tree.n(i).kind, ui::layout::Kind::Strip { .. })).map(|i| tree.n(i).rect).unwrap();
            let last = tree.n(page.node("repair").unwrap()).rect;
            assert!(((b.x + last.right()) / 2.0 - w / 2.0).abs() <= 1.0 && b.x >= 8.0, "{b:?} {last:?} at {w}x{h}");
            assert!(card.y >= stages.bottom() && b.y >= card.bottom() && last.bottom() <= bar.y && bar.bottom() <= h - 8.0, "strip {stages:?} card {card:?} reroll {b:?} bar {bar:?} at {w}x{h}");
            assert!(tree.descendants(page.root).into_iter().all(|i| tree.n(i).rect.x.fract() == 0.0 || !matches!(tree.n(i).kind, ui::layout::Kind::Label { .. })), "text off whole pixels at {w}x{h}");
        }
    }

    #[test]
    fn an_offer_no_one_rolled_this_session_shows_landed() {
        assert_eq!(open(draft(0)).0.spin_landed(), None);
    }
}

#[test]
fn the_buttons_under_the_cards_sit_side_by_side_at_every_size() {
    use game::pages::common::Entry;
    let Some(font) = font() else { return };
    let run = game::pages::run::RunPage { title: "Upgrades".into(), entries: ["a", "b", "c"].map(|k| Entry::new(k, k)).to_vec(), under_cards: vec![Entry::new("reroll", "Reroll").icon("dice").value("12 tickets", ui::theme::Role::Gold), Entry::new("repair", "Repair 100%").icon("repair").value("Not needed", ui::theme::Role::Muted)], actions: vec![Entry::new("continue", "Continue").main()], left_actions: vec![Entry::new("save_quit", "Save & quit")], ..Default::default() };
    for (w, h) in [(1280.0, 720.0), (900.0, 600.0), (540.0, 960.0), (500.0, 625.0), (400.0, 640.0)] {
        let (mut tree, page) = laid(&run, w, h, &font);
        let [a, b, end] = ["reroll", "repair", "continue"].map(|k| tree.n(page.node(k).unwrap()).rect);
        assert!(a.y == b.y && a.right() < b.x, "{w}x{h}: {a:?} {b:?}");
        for (key, r) in [("reroll", a), ("repair", b)] {
            let words = tree.descendants(page.node(key).unwrap()).into_iter().filter(|&i| matches!(tree.n(i).kind, ui::layout::Kind::Label { .. } | ui::layout::Kind::Icon { .. })).map(|i| tree.n(i).rect).collect::<Vec<_>>();
            assert!(words.windows(2).all(|w| w[0].right() < w[1].x || w[0].bottom() <= w[1].y) && words.iter().all(|w| w.x > r.x && w.right() < r.right() && w.y >= r.y && w.bottom() <= r.bottom()), "{w}x{h}: {key} {r:?} {words:?}");
        }
        assert!(((a.x + b.right()) / 2.0 - w / 2.0).abs() <= 1.0 && a.x >= 0.0 && b.right() <= w && b.bottom() <= end.y, "{w}x{h}: {a:?} {b:?}");
        let nav = N::of(&tree, page.root).unwrap();
        N::update(&mut tree, nav);
        N::handle(&mut tree, nav, Nav::Down);
        assert_eq!(tree.focus, page.node("reroll"), "{w}x{h}");
        assert_eq!(N::handle(&mut tree, nav, Nav::Right), Outcome::Moved(page.node("repair").unwrap()), "{w}x{h}");
        assert_eq!(N::handle(&mut tree, nav, Nav::Left), Outcome::Moved(page.node("reroll").unwrap()), "{w}x{h}");
        N::handle(&mut tree, nav, Nav::Down);
        assert!([page.node("continue"), page.node("save_quit")].contains(&tree.focus), "{w}x{h}");
    }
}

#[test]
fn on_a_phone_on_its_side_the_upgrade_page_keeps_its_bottom_bar_on_screen() {
    use game::pages::common::{Entry, Strip};
    use ui::theme::Role;
    let Some(font) = font() else { return };
    let card = |k: &str| Entry::new(k, "Downforce").desc("+315 kg downforce at 100 km/h (+34 PI)").sub("Turbo, gearbox too").perf("Level 0 -> 1").value("5 tickets", Role::Gold);
    let run = game::pages::run::RunPage {
        title: "Upgrades".into(),
        tickets: Some("4 tickets".into()),
        strip: Some(Strip { stages: 5, done: 1, current: None }),
        gear: true,
        entries: ["a", "b", "c"].map(card).to_vec(),
        under_cards: vec![Entry::new("reroll", "Reroll").icon("dice").value("12 tickets", Role::Gold), Entry::new("repair", "Repair 100%").icon("repair").value("Not needed", Role::Gold)],
        actions: vec![Entry::new("continue", "Continue").main()],
        left_actions: vec![Entry::new("save_quit", "Save & quit")],
        ..Default::default()
    };
    for (w, h) in [(1200.0, 540.0), (1091.0, 540.0), (960.0, 540.0)] {
        let mut m = game::pages::menus::Menus::default();
        m.tree.corner = [150.0, game::hud::chrome::menu_corner([w, h]).bottom()];
        m.open_run(run.clone());
        m.set_size([w, h]);
        let root = m.page.as_ref().unwrap().root;
        for _ in 0..4 {
            m.tree.layout(root, Rect::new(0.0, 0.0, w, h), &font);
        }
        let page = m.page.as_ref().unwrap();
        let bar = ["save_quit", "reroll", "repair", "continue"].map(|k| m.tree.n(page.node(k).unwrap()).rect);
        assert!(bar.iter().all(|r| r.y == bar[0].y && r.bottom() <= h - 8.0), "{w}x{h}: {bar:?}");
        assert!(bar.windows(2).all(|p| p[0].right() < p[1].x) && bar[3].right() <= w, "{w}x{h}: {bar:?}");
        let strip = m.tree.descendants(root).into_iter().find(|&i| matches!(m.tree.n(i).kind, ui::layout::Kind::Strip { .. })).map(|i| m.tree.n(i).rect).unwrap();
        let cards = m.tree.n(page.carousel.unwrap()).children.iter().map(|&c| m.tree.n(c).rect).collect::<Vec<_>>();
        assert!(cards.iter().all(|c| c.y >= strip.bottom() && c.bottom() <= bar[0].y), "{w}x{h}: {strip:?} {cards:?} {bar:?}");
        let nav = N::of(&m.tree, root).unwrap();
        N::update(&mut m.tree, nav);
        let keys = ["save_quit", "reroll", "repair", "continue"].map(|k| m.page.as_ref().unwrap().node(k));
        N::handle(&mut m.tree, nav, Nav::Down);
        assert!(keys.contains(&m.tree.focus), "{w}x{h}");
        for _ in 0..3 {
            N::handle(&mut m.tree, nav, Nav::Left);
        }
        for next in &keys[1..] {
            N::handle(&mut m.tree, nav, Nav::Right);
            assert_eq!(m.tree.focus, *next, "{w}x{h}");
        }
        N::handle(&mut m.tree, nav, Nav::Up);
        assert!(!keys.contains(&m.tree.focus), "{w}x{h}: up goes back to the cards");
    }
}

#[test]
fn the_money_is_left_out_only_where_tickets_are_spent() {
    use game::pages::{common::Entry, run::RunPage};
    for tickets in [None, Some("4 tickets".to_string())] {
        let mut m = game::pages::menus::Menus::default();
        m.open_run(RunPage { title: "Cards".into(), tickets: tickets.clone(), entries: vec![Entry::new("a", "A")], ..Default::default() });
        assert_eq!(m.shows_money(), tickets.is_none());
    }
}

#[test]
fn the_next_stages_block_carries_its_weather() {
    use game::pages::{common::{Entry, Strip}, run::RunPage};
    let Some(mut font) = font() else { return };
    font.add_icon("weather_fog", 20, 20, &[255; 400]);
    for w in [360.0, 1200.0] {
        let icons = |weather: &str| {
            let (tree, page) = laid(&RunPage { title: "Cards".into(), strip: Some(Strip { stages: 5, done: 2, current: None }), next_weather: weather.into(), entries: vec![Entry::new("a", "A").icon("race")], ..Default::default() }, w, 800.0, &font);
            let strip = tree.descendants(page.root).into_iter().find(|&i| matches!(tree.n(i).kind, ui::layout::Kind::Strip { .. })).map(|i| tree.n(i).rect).unwrap();
            let mut out = ui::DrawList::default();
            ui::draw::paint(&tree, page.root, &font, &mut out);
            let uv = font.icon("weather_fog").unwrap();
            (strip, out.quads.iter().filter(|q| q.uv == uv).map(|q| Rect::new(q.rect[0], q.rect[1], q.rect[2], q.rect[3])).collect::<Vec<_>>())
        };
        assert!(icons("").1.is_empty());
        let (strip, found) = icons("fog");
        let block = strip.w / 5.0;
        assert_eq!(found.len(), 1);
        assert!(found[0].x > strip.x + 2.0 * block && found[0].right() < strip.x + 3.0 * block && found[0].y >= strip.y && found[0].bottom() <= strip.bottom(), "{w}: {found:?} in {strip:?}");
    }
}

#[test]
fn the_tickets_to_spend_are_written_as_large_as_the_title() {
    let (tree, page) = {
        let mut tree = Tree::new();
        let page = game::pages::run::build(&mut tree, &game::pages::run::RunPage { title: "Upgrades".into(), tickets: Some("4 tickets".into()), entries: vec![game::pages::common::Entry::new("a", "A")], ..Default::default() });
        (tree, page)
    };
    let size = |said: &str| tree.descendants(page.root).into_iter().find_map(|i| match &tree.n(i).kind {
        ui::layout::Kind::Label { text, mult, .. } if text == said => Some(*mult),
        _ => None,
    });
    assert_eq!(size("4 TICKETS"), size("UPGRADES"));
    assert!(size("4 TICKETS").is_some());
}

#[test]
fn bottom_bar_buttons_look_the_same_until_one_is_selected() {
    use game::pages::common::Entry;
    let mut tree = Tree::new();
    let run = game::pages::run::RunPage { replay: true, entries: vec![Entry::new("go", "Go"), Entry::new("quit", "Quit")], ..Default::default() };
    let page = game::pages::run::build(&mut tree, &run);
    let [go, quit] = ["go", "quit"].map(|k| tree.n(page.node(k).unwrap()));
    assert_eq!((go.style, go.focus_style), (quit.style, quit.focus_style));
    assert_ne!(go.style, go.focus_style);
}
