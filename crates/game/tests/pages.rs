//! Menu pages: every registered page is navigable, popups are modal, and the pause, settings, loading and dialogue logic behave.

use game::pages::common::Intent;
use game::pages::confirm::{self, Action, ConfirmSpec};
use game::pages::loading::{self, Loading};
use game::pages::pause::{self, Pause, PauseEffect, PauseInput, PauseModel};
use game::pages::settings::{Settings, SettingsPage};
use game::pages::{registry, title};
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
    let o = N::handle(&mut tree, nav, Nav::Down);
    assert!(matches!(o, Outcome::Moved(n) if Some(n) == page.node("Reset to road")));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("Reset to road".into()));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("Resume".into()));
}

#[test]
fn the_pause_list_keeps_its_rows_and_the_game_shows_behind_it() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = pause::build(&mut tree, &PauseModel::run(), "Resume");
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    for l in ["Resume", "Map", "Reset to road", "Photo Mode", "Car", "Quit run", "Settings"] {
        assert!(page.node(l).is_some(), "{l} row");
    }
    assert!(page.node("Tune car").is_none(), "car actions live in the Car submenu");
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
    assert!(s.go_back());
    assert!(!s.go_back());
    s.open("frame_rate");
    assert_eq!(s.page, SettingsPage::FrameRate);
    assert!(s.go_back());
    assert_eq!(s.page, SettingsPage::Display);
    assert!(s.go_back());
    assert_eq!(s.page, SettingsPage::List);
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
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press(format!("option:{}", game::pages::settings::FPS_OPTIONS[0].0)));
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
fn the_display_toggles_are_reachable_by_nav() {
    let Some(font) = font() else { return };
    for key in ["frame_rate", "racing_line", "mirror", "steer_assist"] {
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

#[test]
fn the_stage_pay_counts_in_and_the_coins_burst_then_go() {
    use game::pages::results::{paint, Results};
    let Some(font) = font() else { return };
    let r = Results { stage: 1, stages: 3, time_s: Some(50.0), penalty_s: 0.0, target_s: 55.0, lines: vec![("a", 100), ("b", 50)], purse: 400 };
    assert_eq!(r.total(), 150);
    let quads = |t| {
        let mut out = ui::DrawList::default();
        paint(&r, t, Rect::new(0.0, 0.0, 1280.0, 720.0), &font, &mut out);
        out.quads
    };
    let visible = |t| quads(t).iter().filter(|q| q.color[3] > 0.0).count();
    let (early, settled, burst) = (visible(0.1), visible(10.0), visible(2.5));
    assert!(early < settled, "lines arrive over time");
    assert!(quads(0.05)[0].rect[1] < quads(10.0)[0].rect[1], "the title drops in");
    assert!(burst > settled, "coins fly once the total lands, then go");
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
    fn the_pause_menu_opens_the_tune_page_whose_sliders_step_by_keyboard_and_back_returns_to_it() {
        use game::pages::menus::Effect;
        let Some(font) = font() else { return };
        let mut m = Menus::default();
        m.open();
        laid_out(&mut m, &font);
        focus(&mut m, "Car");
        assert!(m.press(Nav::Accept).is_empty());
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
        assert!(m.page.as_ref().unwrap().node("Tune car").is_some(), "back returns to the Car submenu");
        m.press(Nav::Back);
        laid_out(&mut m, &font);
        assert!(m.page.as_ref().unwrap().node("Car").is_some(), "back again returns to the pause menu");
        assert!(m.is_open());
    }

    #[test]
    fn tuning_from_the_ready_screen_comes_back_to_it_and_closes_when_the_stage_starts() {
        let mut m = Menus::default();
        let open = |m: &mut Menus| {
            m.open_run(super::ready_page(&super::sample_ready(1)));
            m.press(Nav::Right);
            assert_eq!(m.press(Nav::Accept), vec![]);
            assert!(m.page.as_ref().unwrap().node("grip_balance").is_some(), "the tune page is up");
            assert!(m.ready().is_none(), "the panels are not drawn over it");
        };
        open(&mut m);
        assert_eq!(m.press(Nav::Back), vec![]);
        assert!(m.ready().is_some());
        assert_eq!(m.tree.focus, m.page.as_ref().unwrap().node("tune"));
        open(&mut m);
        m.close_run();
        assert!(!m.is_open(), "the stage started, so the menu goes");
        m.open();
        m.press(Nav::Back);
        assert!(!m.is_open(), "the pause menu is not left thinking it came from the run");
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

    fn open_tune(m: &mut Menus, font: &FontMetrics) {
        focus(m, "Car");
        m.press(Nav::Accept);
        laid_out(m, font);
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
            let mut p = super::grid_run_page(40);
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
        assert!(m.ready().is_some());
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
        let previews: Vec<_> = kinds.iter().filter_map(|k| if let Kind::CarPreview { id } = k { Some(id.as_str()) } else { None }).collect();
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

}

#[test]
fn every_card_icon_file_is_packed() {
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
    use game::pages::settings::CAMERA_OPTIONS;
    let offered: Vec<(i64, &str)> = CAMERA_OPTIONS.iter().map(|o| (o.0, o.1)).collect();
    let modes: Vec<(i64, &str)> = MODES.iter().map(|m| (m.0 as i64, m.1)).collect();
    assert_eq!(offered, modes);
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
    let spec = CardSpec { title: "vs Us Fjord: pick your car".into(), header: vec!["Your cars with the parts fitted".into()], entries: vec![car("car:a", "Honcho Actus"), Entry { greyed: true, note: "Entry is PI 300-480".into(), ..car("car:b", "Fjord P1") }], back: Some("< Back".into()), back_key: Some("back".into()), actions: vec![Entry::new("fit", "Fit parts")], backdrop: true, ..Default::default() };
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
    let page = game::pages::run::build(&mut tree, &game::pages::run::RunPage { id: "Damage".into(), damage: Some(game::pages::damage::DamageReport { stage: 1, timeline: vec![1.0, 0.5], health: 0.5, radiator: game::pages::damage::Grade::Ok, tyres: [game::pages::damage::Grade::Ok; 4], dampers: [game::pages::damage::Grade::Light; 4] }), entries: vec![Entry::new("damage:upgrade", "Upgrade car"), Entry::new("damage:repair", "Repair")], ..Default::default() });
    pages.push(("damage".into(), tree, page.root));
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &grid_run_page(14));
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
    g.systems.lobby = Some(l);
    let mut run = Run::new(&car, "rival", 1.0, 6, Params::from_config(&g.config));
    run.k = 0;
    run.phase = Phase::Cleared;
    run.target_s = 80.0;
    g.systems.run = Some(run);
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
    g.systems.lobby = Some(Lobby::host("K7Q2", "me"));
    if let Some(l) = g.systems.lobby.as_mut() {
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
    g.systems.lobby_offer = Some((other_id.clone(), 1));
    if let Some(page) = g.run_page() {
        cases.push(("Invite offer".into(), page));
    }
    for screen in [Screen::Roadmap, Screen::Ready, Screen::Finish, Screen::Replay, Screen::Cleared, Screen::Leaderboard, Screen::Damage, Screen::Failed, Screen::Over, Screen::Victory] {
        let mut run = Run::new(&car_id, &other_id, 1.0, 3, Params::from_config(&g.config));
        run.k = 0;
        run.phase = Phase::Over(Reason::TooSlow);
        g.systems.run = Some(run);
        g.systems.run_screen = screen;
        g.systems.run_gift = None;
        if let Some(page) = g.run_page() {
            cases.push((format!("{screen:?}"), page));
        }
    }
    let mut run = Run::new(&car_id, &other_id, 1.0, 3, Params::from_config(&g.config));
    run.phase = Phase::Over(Reason::TooSlow);
    g.systems.run = Some(run);
    g.systems.run_screen = Screen::Victory;
    g.systems.run_gift = Some(other_id);
    cases.push(("Victory gift".into(), g.run_page().unwrap()));
    assert_eq!(cases.len(), 19, "covered {} runtime screens", cases.len());
    assert!(group_cases.len() >= 2, "both parts screens open their groups");
    cases.extend(group_cases);
    for (w, h) in [(400.0, 640.0), (500.0, 625.0)] {
        for (name, page) in &cases {
            let mut tree = Tree::new();
            let built = game::pages::run::build(&mut tree, page);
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
    for (w, h) in [(400.0, 640.0), (500.0, 625.0)] {
        for d in registry().into_iter().filter(|d| !matches!(d.id, "run" | "wreck")) {
            let mut tree = Tree::new();
            let root = (d.build)(&mut tree);
            let area = Rect::new(0.0, 0.0, w, h);
            for _ in 0..4 {
                tree.layout(root, area, &font);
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
    let spec = CardSpec { title: "vs Us Fjord: pick your car".into(), header: vec!["Your cars with the parts fitted".into()], entries: vec![car("car:a", "Honcho Actus"), Entry { greyed: true, note: "Entry is PI 300-480".into(), ..car("car:b", "Fjord P1") }], back: Some("< Back".into()), back_key: Some("back".into()), actions: vec![Entry::new("fit", "Fit parts")], backdrop: true, ..Default::default() };
    for (w, h) in [(500.0, 625.0), (960.0, 540.0)] {
        let mut tree = Tree::new();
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
            let hud = game::hud::chrome::pause_button([w, h]);
            assert!(title.y >= hud.bottom() + 8.0, "title {title:?} clears the HUD chips at {w}x{h}");
        }
        for i in tree.descendants(page.root) {
            let r = tree.n(i).rect;
            if r.w > 0.0 && r.h > 0.0 && !(r.w == w && r.h == h) {
                assert!(r.y >= 8.0 && r.bottom() <= h - 8.0, "{} {r:?} fits at {w}x{h}", tree.n(i).box_name());
            }
        }
    }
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

fn sample_roadmap(opponent: &str) -> game::pages::roadmap::Roadmap {
    game::pages::roadmap::Roadmap { stages: 6, done: 0, retries: 3, car: "rival".into(), opponent: opponent.into(), target: "0:48.2".into(), length_m: 1080.0, weather: "fog".into(), pay: 2000 }
}

#[test]
fn the_stage_results_fit_between_the_title_and_the_continue_button() {
    use game::pages::results::{self, Results};
    let Some(font) = font() else { return };
    let mut stacked = Vec::new();
    for (w, h) in [(400.0, 640.0), (500.0, 625.0), (640.0, 720.0), (800.0, 720.0), (1280.0, 720.0)] {
        for (time_s, penalty_s, pay) in [(Some(612.4), 0.0, 40), (Some(612.4), 12.5, 1_250_000), (None, 12.5, 40)] {
            let r = Results { stage: 6, stages: 6, time_s, penalty_s, target_s: 618.0, lines: vec![("Stage pay", pay), ("Speed bonus", pay), ("Coins", pay), ("Stunts", 0)], purse: 9 * pay };
            let area = Rect::new(0.0, 0.0, w, h);
            let mut tree = Tree::new();
            let page = game::pages::run::build(&mut tree, &game::pages::run::RunPage { entries: vec![game::pages::common::Entry::new("continue", "Continue")], results: Some(r.clone()), ..Default::default() });
            tree.layout(page.root, area, &font);
            let button = tree.n(page.node("continue").unwrap()).rect;
            let lay = results::layout(&r, area, &font);
            assert!(lay.title_y >= 0.0 && lay.panel.bottom() < button.y, "{w}x{h}: {:?} meets {button:?}", lay.panel);
            assert!(if lay.stacked { lay.time.bottom() < lay.pay.y } else { lay.time.right() < lay.pay.x }, "{w}x{h}: the columns meet");
            stacked.push((w, lay.stacked));
            let mut out = ui::DrawList::default();
            results::paint(&r, 10.0, area, &font, &mut out);
            let shadow = ui::theme::shadow_offset();
            for q in &out.quads {
                let [x, y, qw, qh] = q.rect;
                assert!(x >= 0.0 && x + qw <= w && y >= 0.0 && y + qh <= lay.panel.bottom() + shadow, "{w}x{h}: {:?}", q.rect);
            }
        }
    }
    assert!(stacked.contains(&(1280.0, false)) && stacked.contains(&(400.0, true)), "{stacked:?}");
}

#[test]
fn the_stage_briefing_fits_between_the_title_and_the_start_button() {
    use game::pages::roadmap;
    let Some(font) = font() else { return };
    let mut car_shown = Vec::new();
    for (w, h) in [(400.0, 640.0), (500.0, 625.0), (640.0, 720.0), (800.0, 720.0), (1280.0, 720.0)] {
        for name in ["Rival", "A Rival With A Long Name"] {
            let m = sample_roadmap(name);
            let area = Rect::new(0.0, 0.0, w, h);
            let mut tree = Tree::new();
            let page = game::pages::run::build(&mut tree, &game::pages::run::RunPage { entries: vec![game::pages::common::Entry::new("go", "Start stage 1")], roadmap: Some(m.clone()), ..Default::default() });
            tree.layout(page.root, area, &font);
            let button = tree.n(page.node("go").unwrap()).rect;
            let lay = roadmap::layout(&m, area, &font);
            assert!(lay.title_y >= 0.0 && lay.panel.bottom() < button.y, "{name} at {w}x{h}: {:?} meets {button:?}", lay.panel);
            assert!(lay.car.is_none_or(|c| c.right() < lay.details.x), "{name} at {w}x{h}");
            car_shown.push((w, name, lay.car.is_some()));
            let mut out = ui::DrawList::default();
            out.preview_ready = vec![m.car.clone()];
            roadmap::paint(&m, 10.0, area, &font, &mut out);
            assert_eq!(out.preview_cells.len(), lay.car.is_some() as usize);
            let shadow = ui::theme::shadow_offset();
            for q in out.quads.iter().filter(|q| q.uv[0] != -4.0) {
                let [x, y, qw, qh] = q.rect;
                assert!(x >= 0.0 && x + qw <= w && y >= 0.0 && y + qh <= lay.panel.bottom() + shadow, "{name} at {w}x{h}: {:?}", q.rect);
            }
        }
    }
    assert!(car_shown.contains(&(640.0, "Rival", true)) && car_shown.contains(&(400.0, "Rival", false)), "{car_shown:?}");
}

fn sample_ready(upgrades: usize) -> game::pages::ready::Ready {
    use game::pages::ready::{Part, Ready, Upgrade};
    let up = Upgrade { icon: "aero".into(), name: "Downforce".into(), level: 2, top: 4, change: "+157 kg downforce at 100 km/h, +15 kg".into() };
    Ready { stage: 6, stages: 6, slots: vec![Some(Part { icon: "gearbox".into(), name: "Sequential gearbox".into() }), None, None], upgrades: vec![up; upgrades] }
}

fn ready_page(m: &game::pages::ready::Ready) -> game::pages::run::RunPage {
    use game::pages::common::Entry;
    game::pages::run::RunPage { entries: vec![Entry::new("go", "Start stage 6"), Entry::new("tune", "Tune car")], selected: 0, ready: Some(m.clone()), ..Default::default() }
}

#[test]
fn the_ready_panels_fit_between_the_title_and_the_buttons_without_touching() {
    use game::pages::ready;
    let Some(font) = font() else { return };
    for (w, h) in [(400.0, 720.0), (500.0, 720.0), (640.0, 720.0), (800.0, 720.0), (1280.0, 720.0)] {
        for n in 0..=5 {
            let m = sample_ready(n);
            let area = Rect::new(0.0, 0.0, w, h);
            let mut tree = Tree::new();
            let page = game::pages::run::build(&mut tree, &ready_page(&m));
            tree.layout(page.root, area, &font);
            let button = tree.n(page.node("go").unwrap()).rect;
            let lay = ready::layout(&m, area, &font);
            assert!(lay.parts.right() <= lay.upgrades.x || lay.parts.bottom() <= lay.upgrades.y, "{n} at {w}x{h}");
            let mut out = ui::DrawList::default();
            ready::paint(&m, 10.0, area, &font, &mut out);
            for q in &out.quads {
                let [x, y, qw, qh] = q.rect;
                assert!(x >= 0.0 && x + qw <= w && y >= 0.0 && y + qh <= button.y, "{n} at {w}x{h}: {:?} meets {button:?}", q.rect);
            }
        }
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
fn the_ready_screen_does_not_dim_the_world_and_starts_on_the_start_button() {
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &ready_page(&sample_ready(1)));
    assert!(!tree.descendants(page.root).into_iter().any(|n| matches!(tree.n(n).kind, ui::layout::Kind::ColorRect)));
    let nav = ui::nav::Nav::of(&tree, page.root).unwrap();
    ui::nav::Nav::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("go"));
    assert_eq!(ui::nav::Nav::handle(&mut tree, nav, ui::nav::Action::Left), Outcome::Ignored);
    ui::nav::Nav::handle(&mut tree, nav, ui::nav::Action::Right);
    assert_eq!(tree.focus, page.node("tune"));
}

#[test]
fn bottom_buttons_are_raised_further_than_the_side_margin() {
    let Some(font) = font() else { return };
    let side = 24.0;
    let mut tree = Tree::new();
    let roadmap = sample_roadmap("Rival");
    let page = game::pages::run::build(&mut tree, &game::pages::run::RunPage { entries: vec![game::pages::common::Entry::new("go", "Start stage 1")], roadmap: Some(roadmap), ..Default::default() });
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let r = tree.n(page.node("go").unwrap()).rect;
    assert!(720.0 - (r.y + r.h) > side, "Start stage");
    let mut tree = Tree::new();
    let page = game::pages::tune::build(&mut tree, [0.0; 4], game::pages::tune::Split::Hidden);
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let r = tree.n(page.node("back").unwrap()).rect;
    assert!(720.0 - (r.y + r.h) > side, "Back");
}

#[test]
fn pause_rows_go_from_the_stage_to_the_car_to_settings_with_leaving_last() {
    let keys = |extras: &[&str], on_stage: bool| pause::entries(&PauseModel { extras: extras.iter().map(|e| e.to_string()).collect(), on_stage }).into_iter().map(|e| e.key).collect::<Vec<_>>();
    assert_eq!(keys(&["Restart stage", "Quit run"], true), ["Resume", "Restart stage", "Reset to road", "Car", "Photo Mode", "Settings", "Quit run"]);
    assert_eq!(keys(&["Change car", "Upgrades", "Leave free roam"], false), ["Resume", "Reset to road", "Map", "Car", "Photo Mode", "Settings", "Leave free roam"]);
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


fn grid_run_page(n: usize) -> game::pages::run::RunPage {
    use game::pages::common::Entry;
    use ui::theme::Role;
    let entries = (0..n).map(|i| Entry::new(&format!("part:{i}"), &format!("Part {i}")).icon("tire").desc("Near-instant gear changes and a limited-slip diff.").value("$4,200", Role::Money)).collect();
    let slots = vec![Entry::new("", "Fitted tyres").icon("tire"), Entry::new("", "Nitrous bottle").icon("nitrous"), Entry::new("", "Empty")];
    game::pages::run::RunPage { id: "Parts".into(), title: "Hatch parts".into(), grid: true, slots, entries, footer: vec![Entry::new("back", "Back")], back_key: Some("back".into()), ..Default::default() }
}

#[test]
fn the_parts_grid_moves_by_row_and_column_with_the_pad_and_ends_on_back() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &grid_run_page(14));
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("part:0"));
    let go = |tree: &mut Tree, a: Nav, key: &str| {
        let o = N::handle(tree, nav, a);
        assert!(matches!(o, Outcome::Moved(n) if Some(n) == page.node(key)), "{a:?} should land on {key}, got {o:?}");
    };
    go(&mut tree, Nav::Right, "part:1");
    go(&mut tree, Nav::Down, "part:5");
    go(&mut tree, Nav::Down, "part:9");
    go(&mut tree, Nav::Down, "part:13");
    go(&mut tree, Nav::Down, "back");
    go(&mut tree, Nav::Up, "part:12");
    go(&mut tree, Nav::Right, "part:13");
    assert_eq!(N::handle(&mut tree, nav, Nav::Right), Outcome::Ignored, "a short last row stops at its end");
    go(&mut tree, Nav::Left, "part:12");
    assert_eq!(N::handle(&mut tree, nav, Nav::Left), Outcome::Ignored, "the row's left end stops");
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("part:12".into()));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("back".into()));
}

#[test]
fn the_garage_groups_move_with_the_pad_and_open_on_accept() {
    let Some(font) = font() else { return };
    let mut run = grid_run_page(4);
    for (i, e) in run.entries.iter_mut().enumerate() {
        e.key = format!("group:{i}");
    }
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &run);
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    for (key, to) in [(Nav::Right, "group:1"), (Nav::Down, "back"), (Nav::Up, "group:0"), (Nav::Right, "group:1")] {
        let o = N::handle(&mut tree, nav, key);
        assert!(matches!(o, Outcome::Moved(n) if Some(n) == page.node(to)), "{key:?} should land on {to}, got {o:?}");
    }
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("group:1".into()));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("back".into()));
}

#[test]
fn a_parts_grid_with_room_to_spare_is_centred_and_so_is_each_card() {
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    let area = Rect::new(0.0, 0.0, 1280.0, 900.0);
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &grid_run_page(3));
    for _ in 0..4 {
        tree.layout(page.root, area, &font);
    }
    let even = |what: &str, before: f32, after: f32| assert!((before - after).abs() <= 2.0, "{what}: {before} before, {after} after");
    let label = |text: &str| tree.descendants(page.root).into_iter().find(|&i| matches!(&tree.n(i).kind, Kind::Label { text: t, .. } if t.eq_ignore_ascii_case(text))).unwrap();
    even("page", tree.n(label("Hatch parts")).rect.y, area.h - tree.n(page.node("back").unwrap()).rect.bottom());
    let card = |key: &str| tree.ancestors(page.node(key).unwrap()).into_iter().find(|&a| matches!(tree.n(a).kind, Kind::Panel)).unwrap();
    let (first, last) = (tree.n(card("part:0")).rect, tree.n(card("part:2")).rect);
    even("row", first.x, area.w - (last.x + last.w));
    let inside = |f: &dyn Fn(&Kind) -> bool| tree.n(tree.descendants(card("part:0")).into_iter().find(|&i| f(&tree.n(i).kind)).unwrap()).rect;
    let (icon, price) = (inside(&|k| matches!(k, Kind::Icon { .. })), inside(&|k| matches!(k, Kind::Label { text, .. } if text == "$4,200")));
    even("card", icon.y - first.y, first.bottom() - price.bottom());
    let scroll = tree.descendants(page.root).into_iter().find(|&i| matches!(tree.n(i).kind, Kind::Scroll { .. })).unwrap();
    assert!(tree.n(scroll).rect.bottom() >= first.bottom(), "nothing is cut off");
}

#[test]
fn the_parts_grid_opens_on_the_last_enabled_card_when_the_selected_one_is_greyed() {
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let mut run = grid_run_page(14);
    run.entries[13].greyed = true;
    run.selected = 13;
    let page = game::pages::run::build(&mut tree, &run);
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("part:12"));
}

#[test]
fn the_parts_grid_scrolls_to_keep_the_focused_card_in_view() {
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &grid_run_page(40));
    let area = Rect::new(0.0, 0.0, 1280.0, 720.0);
    tree.layout(page.root, area, &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    let scroll = tree.descendants(page.root).into_iter().find(|&i| matches!(tree.n(i).kind, Kind::Scroll { .. })).unwrap();
    for _ in 0..9 {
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
fn the_parts_grid_has_four_cards_to_a_row_and_its_slot_tiles_are_not_buttons() {
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &grid_run_page(14));
    for _ in 0..4 {
        tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    }
    let ys: Vec<i32> = (0..8).map(|i| tree.n(page.node(&format!("part:{i}")).unwrap()).rect.y.round() as i32).collect();
    assert!(ys[..4].iter().all(|y| *y == ys[0]) && ys[4..].iter().all(|y| *y == ys[4]) && ys[4] > ys[0], "{ys:?}");
    let buttons = tree.descendants(page.root).into_iter().filter(|&i| matches!(tree.n(i).kind, Kind::Button { .. })).count();
    assert_eq!(buttons, 14 + 1, "only the cards and Back take focus");
}

#[test]
fn the_parts_grid_slot_tiles_share_one_width_with_the_icon_above_the_name() {
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &grid_run_page(14));
    for _ in 0..4 {
        tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    }
    let label = |tree: &Tree, text: &str| tree.descendants(page.root).into_iter().find(|&i| matches!(&tree.n(i).kind, Kind::Label { text: t, .. } if t.eq_ignore_ascii_case(text))).unwrap();
    let tile = |tree: &Tree, text: &str| {
        let l = label(tree, text);
        tree.ancestors(l).into_iter().find(|&a| matches!(tree.n(a).kind, Kind::Panel)).unwrap()
    };
    let widths: Vec<i32> = ["Fitted tyres", "Nitrous bottle", "Empty"].iter().map(|t| tree.n(tile(&tree, t)).rect.w.round() as i32).collect();
    assert!(widths.iter().all(|w| *w == widths[0]), "{widths:?}");
    let tyres = tile(&tree, "Fitted tyres");
    let icon = tree.descendants(tyres).into_iter().find(|&i| matches!(tree.n(i).kind, Kind::Icon { .. })).unwrap();
    assert!(tree.n(icon).rect.y + tree.n(icon).rect.h <= tree.n(label(&tree, "Fitted tyres")).rect.y + 1.0, "icon above the name");
}

#[test]
fn the_parts_grid_slot_tile_contents_are_centred_in_the_tile() {
    use ui::layout::Kind;
    let Some(font) = font() else { return };
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &grid_run_page(14));
    for _ in 0..4 {
        tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    }
    let find = |tree: &Tree, root: ui::NodeId, f: &dyn Fn(&Kind) -> bool| tree.descendants(root).into_iter().find(|&i| f(&tree.n(i).kind)).unwrap();
    let name = find(&tree, page.root, &|k| matches!(k, Kind::Label { text, .. } if text.eq_ignore_ascii_case("Fitted tyres")));
    let tile = tree.ancestors(name).into_iter().find(|&a| matches!(tree.n(a).kind, Kind::Panel)).unwrap();
    let icon = find(&tree, tile, &|k| matches!(k, Kind::Icon { .. }));
    let (t, i, n) = (tree.n(tile).rect, tree.n(icon).rect, tree.n(name).rect);
    let (above, below) = (i.y - t.y, t.y + t.h - (n.y + n.h));
    assert!((above - below).abs() <= 2.0, "space above {above}, below {below}");
    let (left, right) = (n.x - t.x, t.x + t.w - (n.x + n.w));
    assert!((left - right).abs() <= 2.0, "label offset left {left}, right {right}");
    let (il, ir) = (i.x - t.x, t.x + t.w - (i.x + i.w));
    assert!((il - ir).abs() <= 2.0, "icon offset left {il}, right {ir}");
}

#[test]
fn the_victory_gift_text_stays_above_its_buttons() {
    let Some(font) = font() else { return };
    let lines = ["Stages cleared 6 of 6", "Earned £149,350", "Money £201,435"].map(|l| (l.to_string(), ui::theme::INK)).to_vec();
    let gift = game::pages::gift::Gift { car: "mx5".into(), name: "Miot Roadster".into(), beat: "You beat the Miot Roadster".into(), lines };
    let entries = vec![game::pages::common::Entry::new("garage", "Garage"), game::pages::common::Entry::new("menu", "Main menu")];
    let page = game::pages::run::RunPage { gift: Some(gift.clone()), entries, ..Default::default() };
    for (w, h) in [(1280.0, 720.0), (1204.0, 540.0), (960.0, 480.0)] {
        let mut tree = Tree::new();
        let built = game::pages::run::build(&mut tree, &page);
        let area = Rect::new(0.0, 0.0, w, h);
        for _ in 0..4 {
            tree.layout(built.root, area, &font);
        }
        let buttons = tree.descendants(built.root).into_iter().filter(|&i| matches!(tree.n(i).kind, ui::layout::Kind::Button { .. })).map(|i| tree.n(i).rect.y).fold(h, f32::min);
        let mut out = ui::DrawList::default();
        game::pages::gift::paint(&gift, 10.0, area, &font, &mut out);
        let text = out.quads.iter().filter(|q| q.uv[0] >= 0.0).map(|q| q.rect[1] + q.rect[3]).fold(0.0, f32::max);
        assert!(text > 0.0 && text <= buttons, "{w}x{h}: text reaches {text}, buttons start at {buttons}");
    }
}

#[test]
fn the_engine_cards_open_on_the_fitted_engine_and_move_with_the_pad() {
    let Some(font) = font() else { return };
    let card = |id: &str| game::pages::common::Entry::new(&format!("engine:{id}"), id).car(id);
    let run = game::pages::run::RunPage { id: "Engines".into(), entries: ["own", "big", "blown"].map(card).into(), selected: 1, back_key: Some("back".into()), ..Default::default() };
    let mut tree = Tree::new();
    let page = game::pages::run::build(&mut tree, &run);
    tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let nav = N::of(&tree, page.root).unwrap();
    N::update(&mut tree, nav);
    assert_eq!(tree.focus, page.node("engine:big"));
    for (a, key) in [(Nav::Right, "engine:blown"), (Nav::Left, "engine:big"), (Nav::Left, "engine:own"), (Nav::Down, "back"), (Nav::Up, "engine:own")] {
        let o = N::handle(&mut tree, nav, a);
        assert!(matches!(o, Outcome::Moved(n) if Some(n) == page.node(key)), "{a:?} should land on {key}, got {o:?}");
    }
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Accept)), Intent::Press("engine:own".into()));
    assert_eq!(page.intent(N::handle(&mut tree, nav, Nav::Back)), Intent::Press("back".into()));
}

fn damage_run_page() -> game::pages::run::RunPage {
    use game::pages::common::Entry;
    use game::pages::damage::{DamageReport, Grade};
    let report = DamageReport { stage: 1, timeline: vec![1.0, 0.5], health: 0.5, radiator: Grade::Ok, tyres: [Grade::Ok; 4], dampers: [Grade::Light; 4] };
    game::pages::run::RunPage { id: "Damage".into(), damage: Some(report), entries: vec![Entry::new("damage:upgrade", "Upgrade car").icon("turbo"), Entry::new("damage:repair", "Repair").icon("repair")], ..Default::default() }
}

#[test]
fn the_damage_and_ready_buttons_are_tiles_that_take_keys_and_pointer() {
    use game::pages::common::{TILE_H, TILE_W};
    let Some(font) = font() else { return };
    let screens = [("damage", damage_run_page(), ["damage:upgrade", "damage:repair"], 0), ("ready", ready_page(&sample_ready(1)), ["go", "tune"], 0)];
    for (name, run, keys, start) in screens {
        for (w, h) in [(1280.0, 720.0), (960.0, 540.0)] {
            let mut tree = Tree::new();
            let page = game::pages::run::build(&mut tree, &run);
            tree.layout(page.root, Rect::new(0.0, 0.0, w, h), &font);
            let tiles: Vec<ui::layout::Rect> = keys.iter().map(|k| tree.n(page.node(k).unwrap()).rect).collect();
            for r in &tiles {
                assert_eq!((r.w, r.h), (TILE_W, TILE_H), "{name} at {w}x{h}");
                assert!(r.x >= 0.0 && r.right() <= w && r.bottom() <= h, "{name} at {w}x{h}: {r:?}");
            }
            assert!(tiles.iter().all(|r| r.y == tiles[0].y), "{name} at {w}x{h}: tiles are not one row");
            for (k, r) in keys.iter().zip(&tiles) {
                let hit = tree.descendants(page.root).into_iter().rev().find(|&i| ui::nav::is_focusable(&tree, i) && tree.n(i).rect.contains(r.center()));
                assert_eq!(hit, page.node(k), "{name} at {w}x{h}: pointer at the centre of {k}");
            }
            let nav = N::of(&tree, page.root).unwrap();
            N::update(&mut tree, nav);
            assert_eq!(tree.focus, page.node(keys[start]), "{name} starts on {}", keys[start]);
            let other = 1 - start;
            let moved = if start == 0 { Nav::Right } else { Nav::Left };
            assert_eq!(N::handle(&mut tree, nav, moved), Outcome::Moved(page.node(keys[other]).unwrap()), "{name}");
            assert_eq!(N::handle(&mut tree, nav, if start == 0 { Nav::Left } else { Nav::Right }), Outcome::Moved(page.node(keys[start]).unwrap()), "{name}");
            assert_eq!(N::handle(&mut tree, nav, Nav::Accept), Outcome::Activated(page.node(keys[start]).unwrap()), "{name}");
        }
    }
}

fn tile_label(tree: &Tree, tile: ui::layout::NodeId) -> ui::layout::NodeId {
    tree.descendants(tile).into_iter().find(|&d| matches!(tree.n(d).kind, ui::layout::Kind::Label { .. })).unwrap()
}

fn tile_screens() -> [(&'static str, game::pages::run::RunPage, [&'static str; 2]); 2] {
    [("damage", damage_run_page(), ["damage:upgrade", "damage:repair"]), ("ready", ready_page(&sample_ready(1)), ["go", "tune"])]
}

#[test]
fn the_damage_and_ready_tile_pair_is_centred_and_its_labels_stay_on_one_line_at_720p() {
    use game::pages::common::TILE_W;
    let Some(font) = font() else { return };
    for (name, run, keys) in tile_screens() {
        let mut tree = Tree::new();
        let page = game::pages::run::build(&mut tree, &run);
        tree.layout(page.root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
        let tiles: Vec<Rect> = keys.iter().map(|k| tree.n(page.node(k).unwrap()).rect).collect();
        assert!(tiles.iter().all(|r| r.w == TILE_W), "{name}: {tiles:?}");
        assert_eq!(tiles[1].x - tiles[0].right(), ui::theme::GAP as f32, "{name} gap");
        assert!((tiles[0].x - (1280.0 - tiles[1].right())).abs() <= 1.0, "{name} centred: {tiles:?}");
        for k in keys {
            let label = tree.n(tile_label(&tree, page.node(k).unwrap()));
            let ui::layout::Kind::Label { text, mult, .. } = &label.kind else { unreachable!() };
            assert_eq!(*mult, ui::theme::TITLE, "{name} {k} label size");
            assert_eq!(font.wrap(text, *mult, label.rect.w).len(), 1, "{name} {k} label wraps at 1280");
        }
    }
}

#[test]
fn the_damage_and_ready_tile_labels_fit_their_tiles_at_narrow_widths() {
    let Some(font) = font() else { return };
    for (name, run, keys) in tile_screens() {
        for w in [400.0, 500.0] {
            let mut tree = Tree::new();
            let page = game::pages::run::build(&mut tree, &run);
            tree.layout(page.root, Rect::new(0.0, 0.0, w, 720.0), &font);
            tree.layout(page.root, Rect::new(0.0, 0.0, w, 720.0), &font);
            let tiles: Vec<Rect> = keys.iter().map(|k| tree.n(page.node(k).unwrap()).rect).collect();
            assert!(tiles[0].right() <= tiles[1].x, "{name} at {w}: tiles overlap {tiles:?}");
            for (k, tile) in keys.iter().zip(&tiles) {
                assert!(tile.x >= 0.0 && tile.right() <= w && tile.bottom() <= 720.0, "{name} at {w}: {k} {tile:?}");
                let label_id = tile_label(&tree, page.node(k).unwrap());
                let label = tree.n(label_id);
                let ui::layout::Kind::Label { text, mult, .. } = &label.kind else { unreachable!() };
                assert!(label.rect.x >= tile.x && label.rect.right() <= tile.right() && label.rect.y >= tile.y && label.rect.bottom() <= tile.bottom(), "{name} at {w}: {k} label {:?} leaves {tile:?}", label.rect);
                for word in text.split_whitespace() {
                    assert!(font.width(word, *mult) <= label.rect.w, "{name} at {w}: {word} overflows {:?}", label.rect);
                }
                let lines = font.wrap(text, *mult, label.rect.w).len();
                let used = lines as f32 * font.height(*mult) + lines.saturating_sub(1) as f32 * ui::theme::LINE_SPACING;
                assert!(used <= label.rect.h, "{name} at {w}: {k} wraps to {lines} lines ({used}) in {:?}", label.rect);
            }
        }
    }
}

#[test]
fn the_damage_and_ready_open_on_the_leftmost_enabled_tile() {
    for (name, run, keys) in tile_screens() {
        let mut tree = Tree::new();
        let page = game::pages::run::build(&mut tree, &run);
        let nav = N::of(&tree, page.root).unwrap();
        N::update(&mut tree, nav);
        assert_eq!(tree.focus, page.node(keys[0]), "{name} opens on the left tile");
        assert_eq!(N::handle(&mut tree, nav, Nav::Accept), Outcome::Activated(page.node(keys[0]).unwrap()), "{name}");
    }
    for (name, mut run, keys) in tile_screens() {
        run.entries[0].greyed = true;
        let mut tree = Tree::new();
        let page = game::pages::run::build(&mut tree, &run);
        let nav = N::of(&tree, page.root).unwrap();
        N::update(&mut tree, nav);
        assert_eq!(tree.focus, page.node(keys[1]), "{name} skips the disabled left tile");
    }
}

#[test]
fn the_damage_and_ready_cards_stay_above_the_tiles_at_every_test_size() {
    let Some(font) = font() else { return };
    for (w, h) in [(400.0, 720.0), (500.0, 720.0), (400.0, 640.0), (500.0, 625.0), (640.0, 720.0), (800.0, 720.0), (1280.0, 720.0), (960.0, 540.0)] {
        let area = Rect::new(0.0, 0.0, w, h);
        let ready = sample_ready(3);
        for (name, run, key) in [("damage", damage_run_page(), "damage:upgrade"), ("ready", ready_page(&ready), "go")] {
            let mut out = ui::DrawList::default();
            match &run.damage {
                Some(report) => game::pages::damage::paint(report, 10.0, area, &font, &mut out),
                None => game::pages::ready::paint(&ready, 10.0, area, &font, &mut out),
            }
            let mut tree = Tree::new();
            let page = game::pages::run::build(&mut tree, &run);
            tree.layout(page.root, area, &font);
            let tile_top = tree.n(page.node(key).unwrap()).rect.y;
            for q in &out.quads {
                let [x, y, qw, qh] = q.rect;
                assert!(x >= 0.0 && x + qw <= w && y >= 0.0 && y + qh <= tile_top, "{name} at {w}x{h}: {:?} meets tiles at {tile_top}", q.rect);
            }
        }
    }
}

#[test]
fn the_damage_and_ready_tiles_share_one_row_inside_the_frame_at_narrow_widths() {
    use game::pages::common::TILE_H;
    let Some(font) = font() else { return };
    let screens = [("damage", damage_run_page(), ["damage:upgrade", "damage:repair"]), ("ready", ready_page(&sample_ready(1)), ["go", "tune"])];
    for (name, run, keys) in screens {
        for w in [400.0, 500.0, 1280.0] {
            let mut tree = Tree::new();
            let page = game::pages::run::build(&mut tree, &run);
            tree.layout(page.root, Rect::new(0.0, 0.0, w, 720.0), &font);
            let tiles: Vec<ui::layout::Rect> = keys.iter().map(|k| tree.n(page.node(k).unwrap()).rect).collect();
            for (k, r) in keys.iter().zip(&tiles) {
                assert!(r.w <= game::pages::common::TILE_W && r.h == TILE_H, "{name} at {w}: {k} is {r:?}");
                assert!(r.x >= 0.0 && r.right() <= w && r.bottom() <= 720.0, "{name} at {w}: {k} leaves the frame: {r:?}");
                let page_node = page.node(k).unwrap();
                for d in tree.descendants(page_node) {
                    if matches!(tree.n(d).kind, ui::layout::Kind::Label { .. } | ui::layout::Kind::Icon { .. }) {
                        let c = tree.n(d).rect;
                        assert!(c.w > 0.0 && c.x >= r.x && c.right() <= r.right() && c.y >= r.y && c.bottom() <= r.bottom(), "{name} at {w}: {k} child {c:?} leaves {r:?}");
                    }
                }
            }
            assert!(tiles[0].right() <= tiles[1].x && tiles.iter().all(|r| r.y == tiles[0].y), "{name} at {w}: tiles overlap or split: {tiles:?}");
        }
    }
}
