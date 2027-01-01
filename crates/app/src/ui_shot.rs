//! Renders one UI page or HUD state onto a flat background and returns its pixels (`viewer --ui-shot=<name>`).

use game::hud::banner::Banner;
use game::hud::chrome;
use game::hud::live::{self, TopItem};
use game::hud::minimap::{self, Minimap, MinimapCfg};
use game::hud::minimap_paint::{self, Lens, MapData};
use game::hud::dial::{self, Dial};
use ui::theme;
use game::hud::hud::{gauge_color, gear_text, Damage, Hud, HP_HUE_FULL};
use game::hud::nav::route_left;
use game::pages::common::Page;
use game::pages::pause::{self, PauseModel};
use game::pages::settings::{self, SettingsModel, SettingsPage, TextKey};
use game::pages::wreck;
use render::{Gpu, TextureTarget, UiPass};
use serde::Deserialize;
use std::collections::BTreeMap;
use ui::nav::Nav;
use ui::{paint, DrawList, Rect, Tree};

pub const BACKGROUND: [u8; 3] = [64, 77, 89];
pub const FRAME: (u32, u32) = (1280, 720);
const HUD_GAP: f32 = 18.0;

const PAGES: [&str; 94] = [
    "main_menu", "intro_traps", "intro_versus", "over", "victory", "roam_cars", "roam_parts", "stats_full", "settings_device", "popup_conflict", "popup_delete", "popup_save_failing", "popup_wipe_failed", "popup_wheel_step", "popup_wheel_done", "popup_ffb_failed", "popup_notice", "drive_buttons", "drive_slider", "drive_busy", "drive_wrong_way", "drive_trap", "drive_hot", "drive_boost",
    "results_tickets", "finish_tickets", "roadmap_traps", "upgrades", "upgrades_spin", "upgrades_buy", "upgrades_broke",
    "map", "touch_buttons", "touch_slider",
    "pause_car", "tune", "loading", "finish_behind", "finish_dnf", "replay",
    "stats", "leaderboard",
    "settings_controls", "settings_dev", "confirm", "results", "results_settled", "results_dnf", "results_multiplayer", "finish", "roadmap", "ready", "gift", "opponents", "cars", "list",
    "settings_account", "settings_text", "settings_display", "settings_framerate", "settings_camera", "settings_racing_line", "settings_schemes", "pause_resume", "pause_stage", "restart_confirm", "pause_roam", "pause_reset", "pause_photo", "pause_settings", "settings_list", "settings_audio", "wreck",
    "multiplayer", "local_players", "local_players_shared", "join_code", "main_in_lobby", "parts", "parts_group", "parts_buy", "engines", "engines_buy", "garage",
    "settings_bindings", "settings_wheel", "settings_devices",
    "resume", "failed", "lobby_wait_host", "lobby_offer", "lobby_wait_cars", "lobby_ready", "lobby_failed",
];
const MONEY: i64 = 30_000;
const FLAT_ROUTE_REF_PI: f64 = 249.0;
const SPIN_SHOT_FRAMES: usize = 45;
const LOBBY: (&str, usize) = ("K7Q2", 3);
const HUD_STATES: &str = include_str!("../../../benchmark/flows/hud_states.json");

pub fn names() -> Vec<String> {
    let mut v: Vec<String> = hud_spec().states.into_keys().collect();
    v.extend(PAGES.map(String::from));
    v
}

pub fn names_for(arg: &str) -> Result<Vec<String>, String> {
    let all = names();
    if arg == "all" {
        return Ok(all);
    }
    if !all.iter().any(|n| n == arg) {
        return Err(format!("unknown --ui-shot={arg}, try all or one of {all:?}"));
    }
    Ok(vec![arg.to_string()])
}

fn has_money(name: &str) -> bool {
    !name.starts_with("hud") && !name.starts_with("drive") && !name.starts_with("touch") && !matches!(name, "map" | "wreck" | "loading" | "replay") && !name.starts_with("finish")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HudSpec {
    redline: f32,
    states: BTreeMap<String, HudState>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HudState {
    rpm: f32,
    gear: i32,
    hp: f32,
    temp: Option<f32>,
    #[serde(default)]
    cooling_broken: bool,
    #[serde(default)]
    overheating: bool,
    boost: Option<f32>,
    #[serde(default)]
    flash: f32,
    gap: Option<f64>,
    trap: Option<[i64; 2]>,
    #[serde(default)]
    top: Vec<TopText>,
    #[serde(default)]
    mirror: bool,
    banner: Option<[String; 2]>,
    #[serde(default)]
    route: bool,
    #[serde(default)]
    snow: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TopText {
    Note(String),
    Warning(String),
}

const IDLE: &str = r#"{"rpm": 1000, "gear": 1, "hp": 1.0}"#;

fn hud_spec() -> HudSpec {
    let mut spec: HudSpec = serde_json::from_str(HUD_STATES).expect("hud_states.json");
    for name in ["hud", "hud_yaw"] {
        spec.states.insert(name.into(), serde_json::from_str(IDLE).expect("idle state"));
    }
    spec
}

fn drive_state(name: &str) -> Option<(&'static str, i64)> {
    use game::touch::{SCHEME_BUTTONS_GAS_BRAKE as BUTTONS, SCHEME_SLIDER_GAS_BRAKE as SLIDER};
    Some(match name {
        "drive_buttons" => ("hud", BUTTONS),
        "drive_slider" => ("hud_route", SLIDER),
        "drive_trap" => ("hud_trap", BUTTONS),
        "drive_hot" => ("hud_hot", BUTTONS),
        "drive_boost" => ("hud_boost", SLIDER),
        "drive_busy" => ("hud_top_full", BUTTONS),
        "drive_wrong_way" => ("hud_banner", BUTTONS),
        _ => return None,
    })
}

fn paint_hud(frame: [f32; 2], redline: f32, st: &HudState, font: &ui::FontMetrics, list: &mut DrawList, lift: f32, deck: Option<ui::Rect>) {
    let mut hud = Hud::default();
    let damage = Damage { hp: st.hp, max_hp: 1.0, impact_loss_total: 0.0, thermal: st.temp.is_some(), cooling_broken: st.cooling_broken, temp_fraction: st.temp.unwrap_or(0.0), overheating: st.overheating };
    hud.update_damage(Some(damage), true, config::Config::defaults().f64("hud_low_hp_warn_frac") as f32, 0.0);
    hud.dial = Dial {
        rpm: st.rpm,
        scale_rpm: dial::scale_for(redline),
        redline_rpm: redline,
        gear_text: gear_text(st.gear),
        boost: st.boost.unwrap_or(-1.0),
        abs: Some(false),
        ..hud.dial
    };
    hud.impact_flash = st.flash;
    hud.paint_flash(frame, list);
    let mut banner = Banner::default();
    if let Some([title, sub]) = &st.banner {
        banner.show(title, sub);
        banner.tick(1.0);
    }
    let labels = st.top.iter().cloned().map(|t| match t {
        TopText::Note(t) => TopItem::Note(t),
        TopText::Warning(t) => TopItem::Warning(t),
    });
    let warning = (deck.is_some() && !hud.cooling_text.is_empty()).then(|| TopItem::Warning(hud.cooling_text.clone()));
    let items: Vec<TopItem> = st.gap.map(TopItem::Gap).into_iter().chain(st.trap.map(|t| TopItem::Trap(sample_trap(t)))).chain(labels).chain(warning).collect();
    let mirror = st.mirror.then(|| {
        let c = config::Config::defaults();
        let [x, y, w, h] = live::mirror_rect(frame, &c, c.f64("horizontal_stretch") as f32);
        ui::Rect::new(x, y, w, h)
    });
    if let Some(m) = mirror {
        list.solid(m, ui::theme::MUTED);
    }
    let top = live::paint_top_labels(frame, mirror, &items, font, list);
    let clear = game::hud::minimap::clear_of(frame, game::hud::minimap::MinimapCfg::default().size_frac, HUD_GAP);
    banner.paint(frame, top.max(clear), font, list);
    let mut r = dial::home_rect(frame, HUD_GAP);
    r[1] += lift;
    match deck {
        Some(d) => game::hud::dash::paint(d, frame, &hud.dial, font, 0.0, list),
        None => hud.paint_dial(r, font, 0.0, list),
    }
}

fn page_for(name: &str, tree: &mut Tree) -> Option<Page> {
    if let Some((p, _)) = painted_sample(name) {
        return Some(game::pages::run::build(tree, &p));
    }
    if let Some(p) = game_page(name) {
        if name == "upgrades_spin" {
            let mut spin = game::pages::spin::Spin::new(p.deal, &p.entries, &p.reel);
            (0..SPIN_SHOT_FRAMES).for_each(|_| drop(spin.step(1.0 / 60.0)));
            let page = game::pages::run::build_reels(tree, &p, spin.reels.clone());
            spin.turn(tree, &page.reels);
            return Some(page);
        }
        return Some(game::pages::run::build(tree, &p));
    }
    let narrow = tree.narrow;
    let pause = |tree: &mut Tree, key: &str| pause::build(tree, &PauseModel { note: "Stage 3 of 6".into(), narrow, ..PauseModel::run() }, key);
    Some(match name {
        "pause_resume" => pause(tree, "Resume"),
        "pause_stage" => pause::build(tree, &PauseModel { note: "Stage 3 of 6".into(), extras: vec!["Restart stage".into(), "Quit run".into()], retries: 3, no_map: true, narrow, ..Default::default() }, "Restart stage"),
        "restart_confirm" => game::pages::confirm::build(tree, &game::pages::confirm::restart_stage(3)),
        "pause_roam" => pause::build(tree, &PauseModel { extras: ["Change car", "Upgrades", "Leave free roam"].map(String::from).to_vec(), narrow, ..Default::default() }, "Resume"),
        "pause_car" => pause::build_car(tree, &PauseModel { extras: vec!["Change car".into(), "Upgrades".into()], narrow, ..Default::default() }, "Tune car"),
        "tune" => game::pages::tune::build(tree, [0.2, -0.3, 0.0, 0.0], game::pages::tune::Split::Locked, false),
        "loading" => {
            let mut l = game::pages::loading::Loading::new(&mut |_| 9);
            l.dots = 1;
            game::pages::loading::build(tree, &l).page
        }
        "pause_reset" => pause(tree, "Reset to road"),
        "pause_photo" => pause(tree, "Photo Mode"),
        "pause_settings" => pause(tree, "Settings"),
        "settings_list" => settings::build(tree, SettingsPage::List, &SettingsModel::default()),
        "stats" => {
            use game::pages::common::{Entry, Row};
            use ui::theme::Role;
            let rows = [("Racing", "Rallies won", "4", Role::Ink), ("Racing", "Coins collected", "312", Role::Ink), ("Driving", "Top speed", "131 mph", Role::Ink), ("Drifting", "Drifts", "86", Role::Ink), ("Drifting", "Longest drift", "412 m, 9.8 s", Role::Ink), ("Drifting", "Best drift", "\u{a3}98", Role::Money), ("Jumping", "Jumps", "23", Role::Ink), ("Jumping", "Longest jump", "64 m, 2.1 s", Role::Ink), ("Money", "Earned from stunts", "\u{a3}5.12K", Role::Money)];
            let entries = rows.iter().map(|(sec, name, v, role)| Entry::new("", name).value(v, *role).section(sec).kind(Row::Press)).collect();
            game::pages::run::build(tree, &game::pages::run::RunPage { title: "Stats".into(), list: true, entries, footer: vec![Entry::new("back", "Back")], back_key: Some("back".into()), ..Default::default() })
        }
        "list" => game::pages::common::list_page(tree, &game::pages::common::sample_list()),
        "leaderboard" => game::pages::run::build(tree, &game::pages::run::RunPage { gear: true, id: "Leaderboard".into(), title: "Stage 3 results".into(), header: vec!["Target 1:58.0".into()], list: true, entries: sample_standings(), footer: vec![game::pages::common::Entry::new("continue", "Continue")], ..Default::default() }),
        "settings_audio" => settings::build(tree, SettingsPage::Audio, &SettingsModel { master: 0.5, music: 0.4, ..SettingsModel::default() }),
        "settings_account" => settings::build(tree, SettingsPage::Account, &SettingsModel::default()),
        "settings_text" => {
            let page = settings::build(tree, SettingsPage::Text(TextKey::Email), &SettingsModel { account: settings::AccountModel { email: "driver@example.com".into(), ..Default::default() }, ..SettingsModel::default() });
            tree.editing = true;
            page
        }
        "settings_display" => settings::build(tree, SettingsPage::Display, &SettingsModel { fps: game::shell::fps::UNCAPPED, ..SettingsModel::default() }),
        "settings_framerate" => settings::build(tree, SettingsPage::FrameRate, &SettingsModel { fps: game::shell::fps::UNCAPPED, ..SettingsModel::default() }),
        "settings_racing_line" => settings::build(tree, SettingsPage::RacingLine, &SettingsModel::default()),
        "settings_camera" => settings::build(tree, SettingsPage::Camera, &SettingsModel::default()),
        "settings_bindings" => settings::build(tree, SettingsPage::Bindings, &SettingsModel::default()),
        "settings_wheel" => settings::build(tree, SettingsPage::Wheel, &SettingsModel::default()),
        "settings_devices" => settings::build(tree, SettingsPage::Devices, &SettingsModel::default()),
        "settings_controls" => settings::build(tree, SettingsPage::Controls, &SettingsModel::default()),
        "settings_dev" => settings::build(tree, SettingsPage::Dev, &SettingsModel { dev: true, ..SettingsModel::default() }),
        "confirm" => settings::build(tree, SettingsPage::Reset, &SettingsModel::default()),
        "settings_schemes" => settings::build(tree, SettingsPage::Schemes, &SettingsModel::default()),
        "settings_device" => settings::build(tree, SettingsPage::Device(0), &SettingsModel { devices: vec![settings::DeviceReport { name: "Xbox Wireless Controller".into(), lines: vec!["Left stick X: 0.00".into(), "Right trigger: 0.00".into(), "Buttons: none".into()] }], ..SettingsModel::default() }),
        n if n.starts_with("popup_") => settings::build(tree, SettingsPage::List, &SettingsModel::default()),
        "wreck" => wreck::build(tree),
        "multiplayer" => game::pages::run::build(tree, &game::world_systems::run::game::mp_menu::multiplayer_page(Some(LOBBY), &game::world_systems::run::game::mp_menu::Seats { can_add: true, slots: vec!["Keyboard".into(), "Controller 1".into()], joining: false, keyboard: Default::default() })),
        "local_players" | "local_players_shared" => {
            use game::world_systems::run::game::mp_menu::{multiplayer_page, KeyboardShare, Seats};
            let (slots, keyboard) = if name == "local_players" { (vec!["Keyboard".into()], KeyboardShare::Offered) } else { (vec!["Keyboard (right)".into(), "Keyboard (left)".into()], KeyboardShare::Shared) };
            game::pages::run::build(tree, &multiplayer_page(Some(LOBBY), &Seats { can_add: true, slots, joining: true, keyboard }))
        }
        "join_code" => game::pages::run::build(tree, &game::pages::join_code::page("QWS ", 3)),
        "main_in_lobby" => {
            use game::pages::common::Entry;
            let entries = vec![Entry::new("start", "Race").icon("race"), Entry::new("garage", "Garage").icon("garage"), Entry::new("mp", "Multiplayer").icon("multiplayer"), Entry::new("settings", "Settings").icon("settings")];
            game::pages::run::build(tree, &game::pages::run::RunPage { title: "TAPPA".into(), entries, cards_centred: true, selected: 2, ..Default::default() })
        }
        _ => return None,
    })
}

async fn level_map_data(levels: &str) -> Result<(MapData, serde_json::Value), String> {
    let level = "hafren_5km";
    let raw = assets::bake::LevelBake::load(&platform::load(&format!("{levels}/{level}.bake.bin")).await?)?;
    let json: serde_json::Value = serde_json::from_slice(&platform::load(&format!("{levels}/{level}.json")).await?).map_err(|e| e.to_string())?;
    let cover = std::sync::Arc::new(terrain::cover::decode_cover(&json)?);
    let buildings = assets::buildings::parse_bin(&platform::load(&format!("{levels}/{level}.buildings.bin")).await?)?;
    Ok((MapData::new(&raw, &json, cover, &game::world::building_footprints(&buildings)), json))
}

struct MinimapShot {
    rgba: Vec<u8>,
    side: usize,
    left_m: Option<f32>,
}

async fn spawn_minimap(screen: [f32; 2], levels: &str, with_route: bool, snow: bool) -> Result<MinimapShot, String> {
    let (mut data, json) = level_map_data(levels).await?;
    data.snow = snow;
    let node = |i: usize| [json["roads"][31][i]["x"].as_f64().unwrap_or(0.0) as f32, json["roads"][31][i]["z"].as_f64().unwrap_or(0.0) as f32];
    let (pos, to) = (node(4), node(3));
    let len = (to[0] - pos[0]).hypot(to[1] - pos[1]).max(1e-6);
    let fwd = [(to[0] - pos[0]) / len, (to[1] - pos[1]) / len];
    let cfg = MinimapCfg::default();
    let d = minimap::home_rect(screen, cfg.size_frac, HUD_GAP)[2] as usize;
    let frame = Minimap::default().refresh(&cfg, pos, fwd, false);
    let route: Vec<[f32; 2]> = if with_route {
        let nodes: Vec<_> = (0..=4).rev().map(node).collect();
        let between = nodes.windows(2).flat_map(|w| (0..50).map(|i| i as f32 / 50.0).map(|t| [0, 1].map(|a| w[0][a] + (w[1][a] - w[0][a]) * t)));
        let mut on_road: Vec<_> = between.map(|p| data.snap_road(p)).collect();
        on_road.dedup();
        on_road
    } else {
        vec![]
    };
    let pic = minimap_paint::paint_picture(&data, &cfg, &frame, pos, d as f32, &route);
    let left_m = route.last().map(|&end| route_left(pos, &route, end));
    let traps: &[_] = if with_route { &[([4.0, -40.0], theme::RED), ([14.0, -95.0], theme::RED), ([-3.0, 12.0], theme::GREEN)] } else { &[] };
    let opponents: &[_] = if with_route { &[([12.0, -60.0], [0.0, -1.0]), ([-5000.0, 0.0], [0.6, -0.8])] } else { &[] };
    Ok(MinimapShot { rgba: Lens::new(&cfg, d, minimap::shape(screen)).warp(&pic, &cfg, &frame, [0.0, -1.0], traps, opponents), side: d, left_m })
}

fn paint_corner(frame: [f32; 2], money: bool, lobby: Option<(&str, usize)>, font: &ui::FontMetrics, list: &mut DrawList) {
    chrome::paint_fullscreen_button(chrome::menu_corner(frame), list);
    let mut corner = chrome::menu_corner(frame);
    if game::hud::minimap::upright(frame) {
        corner = chrome::landscape_button(frame, true);
        chrome::paint_landscape_button(corner, list);
    }
    chrome::paint_money(corner, money.then_some(MONEY), lobby, font, list);
}

pub async fn render(gpu: &Gpu, assets: &str, levels: &str, name: &str, (w, h): (u32, u32)) -> Result<Vec<u8>, String> {
    let frame = [w as f32, h as f32];
    let font = crate::shell::load_font(assets).await?;
    let mut list = DrawList::default();
    list.time = 1.2;
    let mut tree = Tree { narrow: frame[0] < ui::layout::NARROW_BELOW, short: ui::layout::is_short(frame), ..Tree::new() };
    tree.corner = [150.0, chrome::menu_corner(frame).bottom()];
    let mut minimap = None;
    let mut preview_strip: Option<render::CarPreview> = None;
    if let Some((state, scheme)) = drive_state(name).map(|(s, c)| (s, Some(c))).or_else(|| name.starts_with("hud").then_some((name, None))) {
        let spec = hud_spec();
        let st = spec.states.get(state).ok_or_else(|| format!("--ui-shot={name} has no HUD state"))?;
        let touch = scheme.map(|scheme| {
            let params = game::touch::Params::from_config(&config::Config::defaults());
            let mut t = game::touch::Controls::new(params);
            t.active = true;
            t.configure(scheme, frame, true, params);
            t.update(None);
            t
        });
        let lift = touch.as_ref().map_or(0.0, |t| game::touch::bottom_band_lift(&t.layout().button_rects(), frame, HUD_GAP));
        paint_hud(frame, spec.redline, st, &font, &mut list, lift, touch.as_ref().and_then(|t| t.deck()));
        if name == "hud_yaw" {
            let y = physics::car::YawReadout { input: 0.75, asked: 6_500.0, tyres: 4_200.0, assist: -1_100.0, scale: 12_000.0 };
            chrome::paint_yaw(frame, 0.0, &y, &font, &mut list);
            let tyre = |grip_n, slip_peak, slip: f64| Some(chrome::TyreCurve { slip_peak, slide_ratio: 0.72, fall_span: 1.5, grip_n, slip, slip_angle_rad: slip.min(0.9).asin() });
            let tyres = [tyre(2600.0, 0.13, 0.06), tyre(5200.0, 0.16, 0.155), tyre(2000.0, 0.14, 0.34), None];
            chrome::paint_tyre_curves([8.0, 130.0], 8000.0, &tyres, &font, &mut list);
        }
        let shot = spawn_minimap(frame, levels, st.route, st.snow).await?;
        chrome::paint_pause_button(frame, &mut list);
        if game::hud::minimap::upright(frame) {
            chrome::paint_fullscreen_button(chrome::fullscreen_button(frame), &mut list);
            chrome::paint_landscape_button(chrome::landscape_button(frame, false), &mut list);
        }
        let map_lift = game::hud::minimap::lift(frame, lift);
        chrome::paint_minimap_lifted(frame, map_lift, &mut list);
        if let Some(left) = shot.left_m {
            chrome::paint_minimap_readout(frame, map_lift, &chrome::distance_text(left), ui::theme::INK, &font, &mut list);
        }
        if let Some(t) = &touch {
            t.paint(&font, &mut list);
        }
        minimap = Some(shot);
    } else if name.starts_with("touch") {
        let mut touch = game::touch::Controls::new(game::touch::Params::from_config(&config::Config::defaults()));
        touch.active = true;
        touch.configure(if name == "touch_slider" { game::touch::SCHEME_SLIDER_GAS_BRAKE } else { game::touch::SCHEME_BUTTONS_GAS_BRAKE }, frame, true, game::touch::Params::from_config(&config::Config::defaults()));
        if let Some(gas) = touch.layout().rect(game::touch::Region::Gas) {
            touch.press(1, gas.center());
        }
        touch.update(None);
        touch.paint(&font, &mut list);
    } else if name == "map" {
        let (data, json) = level_map_data(levels).await?;
        let mut hud = live::LiveHud::with_data(data);
        let at = |key: &str| json["roads"][31][4][key].as_f64().unwrap_or(0.0) as f32;
        let car = [at("x"), at("z")];
        hud.open_at(car, frame);
        hud.paint_map((car, [0.0, -1.0]), frame, &font, &mut list);
        chrome::paint_fullscreen_button(chrome::menu_corner(frame), &mut list);
        minimap = hud.image.take().map(|(rgba, side)| MinimapShot { rgba, side: side as usize, left_m: None });
    } else {
        if name == "wreck" {
            let d = Dial { rpm: 1000.0, scale_rpm: 8000.0, redline_rpm: 7000.0, gear_text: "1".into(), hp: 1.0, hp_color: gauge_color(HP_HUE_FULL), abs: Some(true), ..Dial::default() };
            minimap = Some(spawn_minimap(frame, levels, false, false).await?);
            chrome::paint_minimap(frame, &mut list);
            let r = dial::home_rect(frame, HUD_GAP);
            d.paint([r[0], r[1]], r[2], &font, 0.0, &mut list);
        }
        let page = page_for(name, &mut tree).ok_or_else(|| format!("--ui-shot={name} has no page builder"))?;
        if let Some(n) = Nav::of(&tree, page.root) {
            Nav::update(&mut tree, n);
        }
        for _ in 0..2 {
            tree.layout(page.root, Rect::new(0.0, 0.0, frame[0], frame[1]), &font);
            page.sync_carousel(&mut tree);
        }
        tree.layout(page.root, Rect::new(0.0, 0.0, frame[0], frame[1]), &font);
        let cars: Vec<String> = match name {
            "gift" => vec![sample_gift().car],
            "intro_versus" => vec!["mx5".into(), "twingo".into()],
            "roadmap" => vec![sample_roadmap(0).opponent.car],
            "garage" | "cars" | "roam_cars" => game_page(name).into_iter().flat_map(|p| p.entries).map(|e| e.car).filter(|c| !c.is_empty()).take(12).collect(),
            _ => vec![],
        };
        if !cars.is_empty() {
            let paths = crate::viewer::Paths { assets: assets.to_string(), levels: levels.to_string() };
            let mut strip = render::CarPreview::new(&gpu.device, (ui::PREVIEW_SHEET[0] as u32, ui::PREVIEW_SHEET[1] as u32));
            for id in &cars {
                strip.add(&gpu.device, &gpu.queue, id, &crate::viewer::load_car_source(&paths, id).await?)?;
            }
            list.preview_ready = strip.ids();
            preview_strip = Some(strip);
        }
        paint(&tree, page.root, &font, &mut list);
        if let (Some((p, t)), Some(area)) = (painted_sample(name), page.area) {
            p.paint(t, tree.n(area).rect, &font, &mut list);
        }
        let popup = popup_for(name);
        if let Some(spec) = &popup {
            let c = game::pages::confirm::build(&mut tree, spec);
            tree.layout(c.root, Rect::new(0.0, 0.0, frame[0], frame[1]), &font);
            if let Some(n) = Nav::of(&tree, c.root) {
                Nav::update(&mut tree, n);
            }
            tree.layout(c.root, Rect::new(0.0, 0.0, frame[0], frame[1]), &font);
            list.quads.clear();
            paint(&tree, page.root, &font, &mut list);
            paint_corner(frame, !name.starts_with("upgrades"), None, &font, &mut list);
            paint(&tree, c.root, &font, &mut list);
        }
        if has_money(name) && popup.is_none() {
            paint_corner(frame, !name.starts_with("upgrades"), (name == "main_in_lobby" || name.starts_with("lobby")).then_some(LOBBY), &font, &mut list);
        }
        if let Some(strip) = preview_strip.as_mut() {
            let c = config::Config::defaults();
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            strip.render(&gpu.queue, &mut enc, &list.preview_cells, &list.preview_spots(), list.preview_px, 0.6, c.f64("card_carousel_car_preview_fov_deg") as f32, c.f64(if painted_sample(name).is_some() { "panel_car_preview_frame_margin" } else { "card_carousel_car_preview_frame_margin" }) as f32);
            gpu.queue.submit([enc.finish()]);
        }
    }
    let a = &font.atlas;
    let mut pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, a.width, a.height, &a.coverage);
    if let Some(m) = &minimap {
        pass.set_image(&gpu.device, &gpu.queue, m.side as u32, m.side as u32, &m.rgba);
    }
    if let Some(strip) = &preview_strip {
        pass.set_preview(&gpu.device, strip.view());
    }
    pass.prepare(&gpu.device, &gpu.queue, &list.quads, frame);
    let (scene, target) = (TextureTarget::new(&gpu.device, (w, h)), TextureTarget::new(&gpu.device, (w, h)));
    let present = render::present::Present::new(&gpu.device, scene.view(), (w, h), wgpu::TextureFormat::Rgba8Unorm);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    let [r, g, b] = BACKGROUND.map(|c| c as f64 / 255.0);
    drop(scene.pass(&mut enc, Some(wgpu::Color { r, g, b, a: 1.0 })));
    present.draw(&mut enc, target.view(), &mut |p| pass.draw(p));
    gpu.queue.submit([enc.finish()]);
    Ok(target.read(&gpu.device, &gpu.queue).await)
}

pub fn ready_page() -> game::pages::run::RunPage {
    use game::pages::common::Entry;
    game::pages::run::RunPage { ready: Some(sample_ready()), entries: vec![Entry::new("go", "Start stage 4"), Entry::new(game::pages::ready::TUNE, "Tune car")], ..Default::default() }
}

pub fn tickets_page(tickets: game::pages::tickets::Tickets) -> game::pages::run::RunPage {
    let results = game::pages::results::Results { tickets: Some(tickets), ..sample_results() };
    game::pages::run::RunPage { results: Some(results), entries: vec![game::pages::common::Entry::new("continue", "Continue")], ..Default::default() }
}

fn garage_cars(ids: &[String]) -> Vec<String> {
    ids.iter().take(6).cloned().collect()
}

pub fn game_page(name: &str) -> Option<game::pages::run::RunPage> {
    if let Some(p) = menu_screen(name) {
        return Some(p);
    }
    use game::world_systems::run::game::Screen;
    use game::world_systems::run::lobby::{Lobby, Msg};
    use game::world_systems::run::{Params, Phase, Reason, Run};
    let screen = match name {
        "garage" => Screen::Garage,
        "resume" => Screen::Upgrades,
        "opponents" => Screen::Opponents,
        "cars" => Screen::Cars,
        "parts" | "parts_group" | "parts_buy" => Screen::Parts,
        "engines" | "engines_buy" => Screen::Engines,
        _ if name.starts_with("upgrades") => Screen::Cleared,
        "failed" | "lobby_failed" => Screen::Failed,
        "lobby_wait_host" | "lobby_offer" => Screen::Invite,
        "lobby_wait_cars" => Screen::WaitStart,
        "lobby_ready" => Screen::Ready,
        _ => return None,
    };
    let mut g = crate::play::test_game();
    g.config.set_num("perf_ref_pi", FLAT_ROUTE_REF_PI).ok()?;
    let ids = g.catalogue_ids();
    let (mine, rival) = (ids.first()?.clone(), ids.last()?.clone());
    g.profile.cars = vec![serde_json::json!(mine)];
    if name == "garage" {
        g.profile.cars = garage_cars(&ids).into_iter().map(serde_json::Value::from).collect();
        g.profile.set_setting("garage", serde_json::json!({ mine.as_str(): { "bought": ["turbo"], "fitted": ["turbo"] } }), 0.0);
        g.systems.run_screen = screen;
        g.systems.parts_car = mine;
        return g.run_page();
    }
    if matches!(screen, Screen::Opponents | Screen::Cars | Screen::Parts | Screen::Engines) {
        let rival = g.opponents().get(5)?.clone();
        g.profile.cars = ["acty", "clio", "yaris", "focus", "mx5"].map(|id| serde_json::json!(id)).to_vec();
        g.profile.money = MONEY;
        g.profile.set_setting("garage", serde_json::json!({ "focus": { "bought": ["turbo"], "fitted": ["turbo"] } }), 0.0);
        g.systems.run_opponent = rival;
        g.systems.run_screen = screen;
        g.systems.parts_car = "focus".into();
        if name != "parts" && screen == Screen::Parts {
            let group = g.run_page()?.entries.first()?.key.clone();
            g.run_key(&group);
        }
        if screen == Screen::Engines {
            let donor = g.swap_donors("focus").into_iter().next()?;
            g.buy_part("focus", &game::fitting::swap_part(&donor));
            g.fit_engine("focus", "focus");
            g.profile.money = MONEY;
        }
        if name == "engines_buy" {
            let row = g.run_page()?.entries.into_iter().find(|e| !e.greyed && e.role == Some(ui::theme::Role::Money))?.key;
            g.run_key(&row);
        }
        if name == "parts_buy" {
            let part = g.run_page()?.entries.into_iter().find(|e| !e.greyed && e.key != "part:turbo")?.key;
            g.run_key(&part);
        }
        return g.run_page();
    }
    let mut run = Run::new(&mine, &rival, 1.0, 3, Params::from_config(&g.config));
    run.k = 2;
    run.phase = Phase::Over(Reason::Wrecked);
    if name.starts_with("lobby") {
        let mut lobby = Lobby::guest(LOBBY.0, "guest", "host");
        if name == "lobby_offer" || name == "lobby_ready" {
            lobby.receive("host", Msg::Propose { opponent: rival, seed: 3 }, 0.0);
        }
        if name == "lobby_ready" {
            lobby.receive("host", Msg::Start, 0.0);
            lobby.ready(run.k);
        }
        g.systems.enter_lobby(lobby);
    }
    g.systems.run_screen = screen;
    if name.starts_with("upgrades") {
        run.phase = Phase::Cleared;
        run.tickets = if name == "upgrades_broke" { 2 } else { 12 };
        g.profile.owned = game::fitting::record(&mine, &[]);
        g.systems.start_run(run);
        g.car.damage.hp = g.car.damage.max_hp * 0.6;
        g.run_key("continue");
        let card = g.run_page()?.entries.get(2)?.key.clone();
        if matches!(name, "upgrades" | "upgrades_buy") {
            g.run_key(&card);
        }
        if name == "upgrades" {
            g.run_key("run:buy");
        }
    } else if name == "resume" {
        run.phase = Phase::Upgrades;
        run.tickets = 4;
        g.systems.start_run(run);
        g.run_key("save_quit");
        g.run_key("start");
    } else {
        g.systems.start_run(run);
    }
    g.run_page()
}

fn popup_for(name: &str) -> Option<game::pages::confirm::ConfirmSpec> {
    use game::pages::{account, confirm, conflict};
    Some(match name {
        "confirm" => confirm::wipe_progress(game::pages::settings::RESET_WARNING),
        "popup_conflict" => conflict::spec(&conflict::Summary { local: "\u{a3}831K, 7 cars".into(), cloud: "\u{a3}292K, 4 cars".into(), cloud_device: "Windows PC".into() }),
        "popup_delete" => account::delete_confirm(),
        "popup_save_failing" => account::save_failing(),
        "popup_wipe_failed" => account::wipe_failed(),
        "popup_wheel_step" => confirm::wheel_step(game::input::wheel::Step::Rest, ""),
        "popup_wheel_done" => confirm::wheel_done(),
        "popup_ffb_failed" => confirm::ffb_failed("The wheel did not respond"),
        "popup_notice" => confirm::ConfirmSpec { title: "Not available yet".into(), body: "Cloud save needs an account.".into(), stats: vec![], actions: vec![confirm::Action::new("OK", "ok")], default_index: 0, back_index: 0 },
        _ => return game_page(name).and_then(|p| p.confirm),
    })
}

fn menu_screen(name: &str) -> Option<game::pages::run::RunPage> {
    use game::world_systems::run::game::Screen;
    use game::world_systems::run::{Params, Phase, Reason, Run};
    let screen = match name {
        "main_menu" => Screen::Main,
        "over" => Screen::Over,
        "victory" => Screen::Victory,
        "roam_cars" => Screen::RoamCars,
        "roam_parts" => Screen::RoamParts,
        "stats_full" => Screen::Stats,
        _ => return None,
    };
    let mut g = crate::play::test_game();
    g.config.set_num("perf_ref_pi", FLAT_ROUTE_REF_PI).ok()?;
    g.profile.cars = vec![serde_json::json!("mx5")];
    g.profile.money = MONEY;
    g.systems.can_multiplayer = true;
    g.systems.can_quit = true;
    let mut run = Run::new("mx5", "twingo", 1.0, 3, Params::from_config(&g.config));
    run.k = 2;
    run.phase = if name == "victory" { Phase::Cleared } else { Phase::Over(Reason::Wrecked) };
    g.systems.start_run(run);
    g.systems.run_screen = screen;
    g.run_page()
}

fn painted_sample(name: &str) -> Option<(game::pages::run::RunPage, f32)> {
    use game::pages::common::Entry;
    use game::pages::run::RunPage;
    let one = |key: &str, label: &str| vec![Entry::new(key, label)];
    let finish = |time_s: Option<f64>, penalty_s: f64, stopped: Option<&str>| game::pages::finish::Finish { stage: 3, time_s, opponent: "Rondel Twist".into(), target_s: 118.0, penalty_s, stopped: stopped.map(String::from), tickets: None, flash: None };
    let results = |time_s| game::pages::results::Results { time_s, ..sample_results() };
    let done = |r| RunPage { results: Some(r), entries: one("continue", "Continue"), ..Default::default() };
    let board = |f| RunPage { finish: Some(f), replay: true, entries: one("continue", "Continue"), ..Default::default() };
    let (page, t) = match name {
        "results" => (done(sample_results()), 2.95),
        "results_settled" => (done(sample_results()), 5.2),
        "results_dnf" => (done(results(None)), 5.2),
        "results_multiplayer" => (done(game::pages::results::Results { graph: sample_graph(7), ..sample_results() }), 5.2),
        "results_tickets" => (done(game::pages::results::Results { tickets: Some(sample_tickets()), ..sample_results() }), 5.2),
        "finish_tickets" => (board(game::pages::finish::Finish { tickets: Some([7, 10]), ..finish(Some(114.58), 0.0, None) }), 3.0),
        "roadmap_traps" => (RunPage { roadmap: Some(sample_roadmap(10)), entries: vec![Entry::new("go", "Continue"), Entry::new("quit", "Quit run")], ..Default::default() }, 2.0),
        "roadmap" => (RunPage { roadmap: Some(sample_roadmap(0)), entries: vec![Entry::new("go", "Continue"), Entry::new("quit", "Quit run")], ..Default::default() }, 2.0),
        "ready" => (ready_page(), 2.0),
        "gift" => (RunPage { gift: Some(sample_gift()), entries: ["Garage", "Main menu"].map(|l| Entry::new(l, l)).into(), ..Default::default() }, 2.0),
        "finish" => (board(finish(Some(114.58), 0.0, None)), 3.0),
        "finish_behind" => (board(finish(Some(120.4), 2.5, None)), 3.0),
        "finish_dnf" => (board(finish(None, 0.0, Some("Stopped"))), 3.0),
        "replay" => (RunPage { replay: true, entries: one("continue", "Continue"), ..Default::default() }, 0.0),
        "lobby_ready" => (game_page(name)?, 2.0),
        "intro_traps" => (RunPage { intro: Some(game::pages::intro::Intro::Traps { stage: 1, stages: 6, trap: 1, traps: 10, mph: 48, deal: true }), entries: one("go", "Skip"), ..Default::default() }, 2.0),
        "intro_versus" => {
            let c = |car: &str, name: &str, pi| game::pages::intro::Contender { car: car.into(), name: name.into(), pi };
            (RunPage { intro: Some(game::pages::intro::Intro::Versus { stage: 3, you: c("mx5", "Miot Roadster", 251), boss: c("twingo", "Rondel Twist", 266), laps: 5, retries: 1, last: false }), entries: one("go", "Continue"), ..Default::default() }, 2.0)
        }
        _ => return None,
    };
    Some((RunPage { gear: true, ..page }, t))
}

fn sample_trap([target_mph, passed_mph]: [i64; 2]) -> game::hud::trap::TrapPanel {
    use game::hud::trap::{Mark, TrapPanel};
    use game::world_systems::run::speed_traps::Passed;
    let mut marks = vec![Mark::Beaten, Mark::Beaten, Mark::Lost];
    marks.resize(10, Mark::Ahead);
    let passed = (passed_mph > 0).then_some(Passed::At(passed_mph));
    if passed.is_some() {
        marks[3] = if passed_mph >= target_mph { Mark::Beaten } else { Mark::Lost };
    }
    TrapPanel { shown: 3, target_mph, speed_mph: 48, passed, left_m: 120.0, marks }
}

fn sample_tickets() -> game::pages::tickets::Tickets {
    use game::world_systems::run::speed_traps::{Passed, Trap};
    let traps = [(44, 49), (52, 55), (61, 58), (57, 61), (39, 42), (66, 63), (48, 48), (71, 74), (55, 0), (63, 67)];
    let trap = |(target_mph, mph)| Trap { sample: 0, at: [0.0; 2], dir: [1.0, 0.0], target_mph, passed: Some(if mph > 0 { Passed::At(mph) } else { Passed::Skipped }), passed_s: 0.0 };
    game::pages::tickets::Tickets { traps: traps.map(trap).into(), to_spend: 14 }
}


fn sample_standings() -> Vec<game::pages::common::Entry> {
    use game::pages::common::{Entry, Row};
    (1..=8).map(|n| Entry::new("", &format!("{n}. Player {n}")).value(&format!("+{:.2}s", n as f64 * 0.9), ui::theme::Role::Ink).kind(Row::Info)).collect()
}

fn sample_results() -> game::pages::results::Results {
    game::pages::results::Results { stage: 3, stages: 6, time_s: Some(112.4), penalty_s: 2.5, target_s: 118.0, lines: vec![("Stage pay", 2250), ("Speed bonus", 560), ("Coins", 150), ("Stunts", 40)], purse: 8200, graph: sample_graph(0), tickets: None }
}

fn sample_graph(others: usize) -> game::pages::stage_graph::StageGraph {
    use game::pages::stage_graph::{Curve, StageGraph};
    use ui::theme;
    let stage_m = 2600.0;
    let along = |k: f64| k + 0.035 * (k * 19.0).sin() + 0.02 * (k * 41.0).sin() * (1.0 - k);
    let curve = |name: &str, color, end_s: f64, last: usize| Curve { name: name.into(), color, points: (0..=last).map(|i| i as f64 / 220.0).map(|k| [k * end_s, along(k).clamp(0.0, 1.0) * stage_m]).collect() };
    let ends = [(113.1, 220), (113.9, 220), (111.2, 120), (115.0, 220), (116.4, 220), (117.2, 220), (110.8, 220)];
    let rivals = ends.iter().zip(theme::PLAYERS).take(others).enumerate().map(|(i, (&(end_s, last), color))| curve(&format!("P{}", i + 2), color, end_s, last));
    let dim = { let m = theme::MUTED; [m[0], m[1], m[2], 0.6] };
    StageGraph { stage_m, curves: std::iter::once(curve("You", theme::GREEN, 112.4, 220)).chain(rivals).chain([curve("Target", dim, 118.0, 220)]).collect() }
}

fn sample_ready() -> game::pages::ready::Ready {
    use game::pages::ready::{Part, Ready, Upgrade};
    let part = |icon: &str, name: &str, gain: &str| Some(Part { icon: icon.into(), name: name.into(), gain: gain.into() });
    let up = |icon: &str, name: &str, level, change: &str| Upgrade { icon: icon.into(), name: name.into(), level, top: 3, change: change.into() };
    Ready { stage: 4, stages: 6, slots: vec![part("turbo", "Turbo", "+84 PI"), part("gearbox", "Sequential gearbox", "+21 PI"), None], total: "+97 PI".into(), upgrades: vec![up("engine_swap", "Engine", 3, "+68 hp"), up("tire", "Tyres", 2, "+12% grip")] }
}

fn sample_roadmap(traps: usize) -> game::pages::roadmap::Roadmap {
    use game::pages::roadmap::{Opponent, Roadmap, TrapMark};
    let race = traps == 0;
    let stat = |name: &str, before: &str, after: &str, better| game::world_systems::run::compare::Stat { name: name.into(), before: before.into(), after: after.into(), better: Some(better) };
    let open = |i: usize| { let a = i as f32 * 0.1; [a.sin() * 300.0 + 40.0 * i as f32, (a * 1.7).cos() * 220.0] };
    let looped = |i: usize| { let a = i as f32 / 59.0 * std::f32::consts::TAU; let r = 200.0 + 50.0 * (a * 3.0).sin(); [a.sin() * r * 1.5, a.cos() * r] };
    Roadmap {
        stages: 6,
        done: if race { 2 } else { 1 },
        races: vec![2, 5],
        retries: 1,
        opponent: Opponent { car: "twingo".into(), name: "Rondel Twist".into(), pi: 266 },
        duel: if race { vec![stat("Performance", "PI 266", "PI 251", false), stat("0-60 mph", "10.4 s", "9.8 s", true), stat("Top speed", "112 mph", "108 mph", false), stat("Grip at 30 mph", "0.94 g", "1.02 g", true)] } else { vec![] },
        route: (0..60).map(if race { looped } else { open }).collect(),
        length_m: if race { 7705.0 } else { 3120.0 },
        weather: "fog".into(),
        pay: 2000,
        laps: if race { 5 } else { 1 },
        traps: (0..traps).map(|i| TrapMark { along: 0.07 + i as f32 * 0.09, mph: 48 + (i as i64 * 7) % 31 }).collect(),
    }
}

fn sample_gift() -> game::pages::gift::Gift {
    game::pages::gift::Gift { car: "mx5".into(), name: "Miot Roadster".into(), beat: "You beat the Miot Roadster".into(), lines: vec![("Stages cleared".into(), "6 of 6".into(), ui::theme::INK), ("Earned".into(), "£292K".into(), ui::theme::GOLD), ("Money".into(), "£831K".into(), ui::theme::GOLD)] }
}
