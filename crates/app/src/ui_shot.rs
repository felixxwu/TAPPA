//! Renders one UI page or HUD state onto a flat background and returns its pixels (`viewer --ui-shot=<name>`).

use game::hud::banner::Banner;
use game::hud::chrome;
use game::hud::live::{self, TopItem};
use game::hud::minimap::{self, Minimap, MinimapCfg};
use game::hud::minimap_paint::{self, Lens, MapData};
use game::hud::dial::{self, Dial};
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

const PAGES: [&str; 63] = [
    "map", "touch_buttons", "touch_slider",
    "pause_car", "tune", "loading", "finish_behind", "finish_dnf", "replay",
    "stats", "leaderboard", "damage",
    "settings_controls", "settings_dev", "confirm", "results", "results_settled", "results_dnf", "results_multiplayer", "finish", "draft", "draft_confirm", "roadmap", "ready", "gift", "opponents", "list",
    "settings_account", "settings_text", "settings_display", "settings_framerate", "settings_camera", "settings_racing_line", "settings_schemes", "pause_resume", "pause_stage", "restart_confirm", "pause_roam", "pause_reset", "pause_photo", "pause_settings", "settings_list", "settings_audio", "wreck",
    "multiplayer", "local_players", "local_players_shared", "join_code", "main_in_lobby", "parts", "parts_group", "engines", "garage",
    "settings_bindings", "settings_wheel", "settings_devices",
    "resume", "failed", "lobby_wait_host", "lobby_offer", "lobby_wait_cars", "lobby_ready", "lobby_failed",
];
const MONEY: i64 = 3000;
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
    !name.starts_with("hud") && !name.starts_with("touch") && !matches!(name, "map" | "wreck" | "loading" | "replay") && !name.starts_with("finish")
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

fn paint_hud(frame: [f32; 2], redline: f32, st: &HudState, font: &ui::FontMetrics, list: &mut DrawList) {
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
    let items: Vec<TopItem> = st.gap.map(TopItem::Gap).into_iter().chain(labels).collect();
    let mirror = st.mirror.then(|| {
        let c = config::Config::defaults();
        let [x, y, w, h] = live::mirror_rect(frame, &c, c.f64("horizontal_stretch") as f32);
        ui::Rect::new(x, y, w, h)
    });
    if let Some(m) = mirror {
        list.solid(m, ui::theme::MUTED);
    }
    let top = live::paint_top_labels(frame, mirror, &items, font, list);
    banner.paint(frame, top, font, list);
    hud.paint_dial(dial::home_rect(frame, HUD_GAP), font, 0.0, list);
}

fn page_for(name: &str, tree: &mut Tree) -> Option<Page> {
    if let Some((p, _)) = painted_sample(name) {
        return Some(game::pages::run::build(tree, &p));
    }
    if let Some(p) = game_page(name) {
        return Some(game::pages::run::build(tree, &p));
    }
    let pause = |tree: &mut Tree, key: &str| pause::build(tree, &PauseModel { note: "Stage 3 of 6".into(), ..PauseModel::run() }, key);
    Some(match name {
        "pause_resume" => pause(tree, "Resume"),
        "pause_stage" => pause::build(tree, &PauseModel { note: "Stage 3 of 6".into(), extras: vec!["Restart stage".into(), "Quit run".into()], retries: 3, no_map: true, ..Default::default() }, "Restart stage"),
        "restart_confirm" => game::pages::confirm::build(tree, &game::pages::confirm::restart_stage(3)),
        "pause_roam" => pause::build(tree, &PauseModel { extras: ["Change car", "Upgrades", "Leave free roam"].map(String::from).to_vec(), ..Default::default() }, "Resume"),
        "pause_car" => pause::build_car(tree, &PauseModel { extras: vec!["Change car".into(), "Upgrades".into()], ..Default::default() }, "Tune car"),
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
        "opponents" => {
            let entry = |n: u32, id: &str, name: &str, pay: i64, min: i64, open: bool, won: bool| {
                let mut e = game::pages::common::Entry::new(&format!("opp:{id}"), &format!("Rally {n}")).desc(&format!("Reward: {name}"));
                e.pay = format!("{} per stage", ui::number::money(pay));
                e.extra = format!("MIN. PI {min}");
                e.greyed = !open;
                e.role = Some(if open { ui::theme::Role::Green } else { ui::theme::Role::Muted });
                if open {
                    e.icon = "trophy".into();
                    e.icon_role = won.then_some(ui::theme::Role::Gold);
                } else {
                    e.note = "Your cars are too slow".into();
                    e.icon = "lock".into();
                }
                e
            };
            game::pages::run::build(tree, &game::pages::run::RunPage { title: "Pick a rally".into(), header: vec!["Beat all 6 stages to win their car".into()], entries: vec![entry(1, "miata", "Miot Roadster", 1_000, 100, true, true), entry(2, "twingo", "Rondel Twist", 8_500, 230, true, false), entry(3, "viper", "Serpent RT/10", 23_500, 350, false, false)], selected: 1, back_key: Some("back".into()), ..Default::default() })
        }
        "stats" => {
            use game::pages::common::{Entry, Row};
            use ui::theme::Role;
            let rows = [("Racing", "Rallies won", "4", Role::Ink), ("Racing", "Coins collected", "312", Role::Ink), ("Driving", "Top speed", "131 mph", Role::Ink), ("Drifting", "Drifts", "86", Role::Ink), ("Drifting", "Longest drift", "412 m, 9.8 s", Role::Ink), ("Drifting", "Best drift", "\u{a3}98", Role::Money), ("Jumping", "Jumps", "23", Role::Ink), ("Jumping", "Longest jump", "64 m, 2.1 s", Role::Ink), ("Money", "Earned from stunts", "\u{a3}5.12K", Role::Money)];
            let entries = rows.iter().map(|(sec, name, v, role)| Entry::new("", name).value(v, *role).section(sec).kind(Row::Press)).collect();
            game::pages::run::build(tree, &game::pages::run::RunPage { title: "Stats".into(), list: true, entries, footer: vec![Entry::new("back", "Back")], back_key: Some("back".into()), ..Default::default() })
        }
        "parts" | "parts_group" => {
            use game::pages::common::Entry;
            use ui::theme::Role;
            let cat = config::Catalogue::authored();
            let groups = game::fitting::groups(&cat, &game::fitting::shop_items(&cat, ""));
            let state = |i: usize| match i {
                0 | 3 => ("Fitted".to_string(), Role::Green),
                1 => ("Owned".to_string(), Role::Ink),
                _ => (ui::number::money(3000 + 840 * i as i64), Role::Money),
            };
            let cards = || groups.iter().map(game::world_systems::run::game::group_entry).enumerate().map(|(i, e)| if i == 0 { e.value("2 fitted", Role::Green) } else { e }).collect();
            let parts = || groups[0].parts.iter().enumerate().map(|(i, id)| {
                let label = game::fitting::shop_label(&cat, id).0;
                let (v, role) = state(i);
                Entry::new(&format!("part:{id}"), &label).icon(&game::fitting::part_icon(&cat, id)).perf(&format!("{:+} PI", 12 + 9 * i)).value(&v, role)
            }).collect();
            let (title, entries) = if name == "parts" { ("Rally Hatch", cards()) } else { ("Rally Hatch", parts()) };
            let slots = vec![Entry::new("", "2.0 Skyactiv-G i4").icon("engine_swap").perf("+84 PI"), Entry::new("", "Sequential gearbox").icon("gearbox").perf("+21 PI"), Entry::new("", "Empty slot")];
            game::pages::run::build(tree, &game::pages::run::RunPage { id: "Parts".into(), title: title.into(), list: true, header: vec![if name == "parts" { "Parts" } else { "Engine parts" }.into()], slots, slots_total: "+97 PI".into(), entries, selected: 1, footer: vec![Entry::new("back", "Back")], back_key: Some("back".into()), ..Default::default() })
        }
        "engines" => {
            use game::pages::common::Entry;
            let cat = config::Catalogue::authored();
            let name = |id: &str| config::Catalogue::by_id(&cat.cars, id).and_then(|c| c.get("name")).and_then(|n| n.as_str()).unwrap_or(id).to_string();
            let card = |id: &str, title: &str, change: &str, pi: i64| {
                let e = Entry::new(&format!("engine:{id}"), title).car(id).sub(&game::fitting::engine_text(&cat, id)).perf(&format!("PI {pi}"));
                if change.is_empty() { e.value("Fitted", ui::theme::Role::Green) } else { e.desc(change) }
            };
            let entries = vec![card("acty", "Own engine", "-250 hp, slower shifts, -165 kg", 100), card("xjs", &name("xjs"), "", 480), card("beast", &name("beast"), "+420 hp, +510 kg", 640)];
            game::pages::run::build(tree, &game::pages::run::RunPage { id: "Engines".into(), title: format!("{} engine", name("acty")), header: vec!["Engines from your cars, which keep theirs".into()], entries, selected: 1, back_key: Some("back".into()), ..Default::default() })
        }
        "list" => game::pages::common::list_page(tree, &game::pages::common::sample_list()),
        "draft" => {
            let card = |id: &str, name: &str, icon: &str, change: &str, too: &str| {
                let mut e = game::pages::common::Entry::new(id, name).icon(icon).desc(change);
                (e.subtitle, e.extra) = (too.into(), if id == "gearbox" { "Level 0 -> Max" } else { "Level 0 -> 1" }.into());
                e
            };
            let entries = vec![card("engine", "Engine", "engine_swap", "+34 hp, +21 hp on nitrous", "Turbo, Supercharger, Nitrous too"), card("downforce", "Downforce", "aero", "+157 kg downforce at 100 km/h", "Aero kit too"), card("gearbox", "Gearbox", "gearbox", "Near-instant shifts", "")];
            game::pages::run::build(tree, &game::pages::run::RunPage { gear: true, next_weather: "fog".into(), title: "Pick one".into(), strip: Some(game::pages::common::Strip { stages: 6, done: 1, current: None }), header: vec!["Levels last for this run".into(), "Rival PI 412".into()], entries, selected: 1, back_key: Some("back".into()), actions: vec![game::pages::common::Entry::new("save_quit", "Save & quit")], reroll: Some(game::pages::common::Entry::new("run:reroll", "Reroll").icon("dice").value("1 left this rally", ui::theme::Role::Gold)), ..Default::default() })
        }
        "draft_confirm" => {
            let stat = |name: &str, before: &str, after: &str, better: Option<bool>| game::world_systems::run::compare::Stat { name: name.into(), before: before.into(), after: after.into(), better };
            let stats = vec![stat("Power", "100 hp", "150 hp", Some(true)), stat("Weight", "950 kg", "950 kg", None), stat("Top speed", "104 mph", "119 mph", Some(true)), stat("0-60 mph", "12.4 s", "8.9 s", Some(true)), stat("60-0 braking", "42 m", "42 m", None), stat("Grip at 30 mph", "0.98 g", "0.98 g", None), stat("Grip at 90 mph", "0.99 g", "0.99 g", None), stat("Durability", "5", "5", None), stat("Gear change", "200 ms", "200 ms", None), stat("Nitrous", "+20 hp", "+30 hp", Some(true))];
            let actions = ["Cancel", "Repair", "Take engine"].map(|a| game::pages::confirm::Action::new(a, a)).to_vec();
            game::pages::confirm::build(tree, &game::pages::confirm::ConfirmSpec { title: "Take engine?".into(), body: "Radiator damaged: without a repair the engine may overheat before the end of the next stage.".into(), stats, actions, default_index: 1, back_index: 0 })
        }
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
    let opponents: &[_] = if with_route { &[([12.0, -60.0], [0.0, -1.0]), ([-5000.0, 0.0], [0.6, -0.8])] } else { &[] };
    Ok(MinimapShot { rgba: Lens::new(&cfg, d).warp(&pic, &cfg, &frame, [0.0, -1.0], opponents), side: d, left_m })
}

fn paint_corner(frame: [f32; 2], lobby: Option<(&str, usize)>, font: &ui::FontMetrics, list: &mut DrawList) {
    chrome::paint_fullscreen_button(chrome::menu_corner(frame), list);
    chrome::paint_money(frame, MONEY, lobby, font, list);
}

pub async fn render(gpu: &Gpu, assets: &str, levels: &str, name: &str, (w, h): (u32, u32)) -> Result<Vec<u8>, String> {
    let frame = [w as f32, h as f32];
    let font = crate::shell::load_font(assets).await?;
    let mut list = DrawList::default();
    list.time = 1.2;
    let mut tree = Tree::new();
    tree.corner = [150.0, chrome::menu_corner(frame).bottom()];
    let mut minimap = None;
    let mut preview_strip: Option<render::CarPreview> = None;
    if name.starts_with("hud") {
        let spec = hud_spec();
        let st = spec.states.get(name).ok_or_else(|| format!("--ui-shot={name} has no HUD state"))?;
        paint_hud(frame, spec.redline, st, &font, &mut list);
        if name == "hud_yaw" {
            let y = physics::car::YawReadout { wants: 9_000.0, requested: 6_500.0, tyres: 4_200.0, assist: -1_100.0, scale: 12_000.0 };
            chrome::paint_yaw(frame, 0.0, &y, &font, &mut list);
            let tyre = |grip_n, slip_peak, slip: f64| Some(chrome::TyreCurve { slip_peak, slide_ratio: 0.72, fall_span: 1.5, grip_n, slip, slip_angle_rad: slip.min(0.9).asin() });
            let tyres = [tyre(2600.0, 0.13, 0.06), tyre(5200.0, 0.16, 0.155), tyre(2000.0, 0.14, 0.34), None];
            chrome::paint_tyre_curves([8.0, 130.0], 8000.0, &tyres, &font, &mut list);
        }
        let shot = spawn_minimap(frame, levels, st.route, st.snow).await?;
        chrome::paint_pause_button(frame, &mut list);
        chrome::paint_minimap(frame, &mut list);
        if let Some(left) = shot.left_m {
            chrome::paint_minimap_readout(frame, 0.0, &chrome::distance_text(left), ui::theme::INK, &font, &mut list);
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
            "roadmap" => vec![sample_roadmap().you.car, sample_roadmap().opponent.car],
            "garage" => game_page(name).into_iter().flat_map(|p| p.entries).map(|e| e.car).filter(|c| !c.is_empty()).collect(),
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
        let money_under_popup = name == "draft_confirm";
        if money_under_popup {
            paint_corner(frame, None, &font, &mut list);
        }
        paint(&tree, page.root, &font, &mut list);
        if let (Some((p, t)), Some(area)) = (painted_sample(name), page.area) {
            p.paint(t, tree.n(area).rect, &font, &mut list);
        }
        if name == "confirm" {
            let c = game::pages::confirm::build(&mut tree, &game::pages::confirm::wipe_progress(game::pages::settings::RESET_WARNING));
            tree.layout(c.root, Rect::new(0.0, 0.0, frame[0], frame[1]), &font);
            if let Some(n) = Nav::of(&tree, c.root) {
                Nav::update(&mut tree, n);
            }
            tree.layout(c.root, Rect::new(0.0, 0.0, frame[0], frame[1]), &font);
            list.quads.clear();
            paint(&tree, page.root, &font, &mut list);
            paint_corner(frame, None, &font, &mut list);
            paint(&tree, c.root, &font, &mut list);
        }
        if has_money(name) && name != "confirm" && !money_under_popup {
            paint_corner(frame, (name == "main_in_lobby" || name.starts_with("lobby")).then_some(LOBBY), &font, &mut list);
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

pub fn damage_page() -> game::pages::run::RunPage {
    use game::pages::common::{Entry, Strip};
    let choice = |key: &str, name: &str, icon: &str, cost: &str| {
        let mut e = Entry::new(key, name).icon(icon);
        e.note = cost.into();
        e
    };
    game::pages::run::RunPage {
        id: "Damage".into(),
        damage: Some(sample_damage()),
        next_weather: "storm".into(),
        strip: Some(Strip { stages: 6, done: 3, current: None }),
        selected: 1,
        entries: vec![choice("damage:repair", "Repair to 100%", "repair", "No upgrade this stage"), choice("damage:upgrade", "Upgrade car", "engine_swap", "Start stage 4 on 20% health")],
        ..Default::default()
    }
}

fn garage_cars(ids: &[String]) -> Vec<String> {
    ids.iter().take(6).cloned().collect()
}

pub fn game_page(name: &str) -> Option<game::pages::run::RunPage> {
    use game::world_systems::run::game::Screen;
    use game::world_systems::run::lobby::{Lobby, Msg};
    use game::world_systems::run::{Params, Phase, Reason, Run};
    let screen = match name {
        "garage" => Screen::Garage,
        "resume" => Screen::Draft,
        "failed" | "lobby_failed" => Screen::Failed,
        "lobby_wait_host" | "lobby_offer" => Screen::Invite,
        "lobby_wait_cars" => Screen::WaitStart,
        "lobby_ready" => Screen::Ready,
        _ => return None,
    };
    let mut g = crate::play::test_game();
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
    if name == "resume" {
        run.phase = Phase::Draft;
        run.offer = vec!["engine".into()];
        g.systems.start_run(run);
        g.run_key("save_quit");
        g.run_key("start");
    } else {
        g.systems.start_run(run);
    }
    g.run_page()
}

fn painted_sample(name: &str) -> Option<(game::pages::run::RunPage, f32)> {
    use game::pages::common::Entry;
    use game::pages::run::RunPage;
    let one = |key: &str, label: &str| vec![Entry::new(key, label)];
    let finish = |time_s: Option<f64>, penalty_s: f64, stopped: Option<&str>| game::pages::finish::Finish { stage: 3, time_s, opponent: "Rondel Twist".into(), target_s: 118.0, penalty_s, stopped: stopped.map(String::from) };
    let results = |time_s| game::pages::results::Results { time_s, ..sample_results() };
    let done = |r| RunPage { results: Some(r), entries: one("continue", "Continue"), ..Default::default() };
    let board = |f| RunPage { finish: Some(f), replay: true, entries: one("continue", "Continue"), ..Default::default() };
    let (page, t) = match name {
        "damage" => (damage_page(), 3.0),
        "results" => (done(sample_results()), 2.95),
        "results_settled" => (done(sample_results()), 5.2),
        "results_dnf" => (done(results(None)), 5.2),
        "results_multiplayer" => (done(game::pages::results::Results { graph: sample_graph(7), ..sample_results() }), 5.2),
        "roadmap" => (RunPage { roadmap: Some(sample_roadmap()), entries: vec![Entry::new("go", "Continue"), Entry::new("quit", "Quit run")], ..Default::default() }, 2.0),
        "ready" => (ready_page(), 2.0),
        "gift" => (RunPage { gift: Some(sample_gift()), entries: ["Garage", "Main menu"].map(|l| Entry::new(l, l)).into(), ..Default::default() }, 2.0),
        "finish" => (board(finish(Some(114.58), 0.0, None)), 3.0),
        "finish_behind" => (board(finish(Some(120.4), 2.5, None)), 3.0),
        "finish_dnf" => (board(finish(None, 0.0, Some("Stopped"))), 3.0),
        "replay" => (RunPage { replay: true, entries: one("continue", "Continue"), ..Default::default() }, 0.0),
        "lobby_ready" => (game_page(name)?, 2.0),
        _ => return None,
    };
    Some((RunPage { gear: true, ..page }, t))
}

fn sample_damage() -> game::pages::damage::DamageReport {
    use game::pages::damage::Grade::{Heavy, Light, Ok as Fine, Severe};
    game::pages::damage::DamageReport { stage: 3, timeline: vec![1.0, 0.8, 0.5, 0.2], health: 0.2, engine_pos: 0.85, radiator: Severe, tyres: [Light, Fine, Heavy, Severe], nose_left: [false, false, true, true], dampers: [Fine, Light, Heavy, Severe] }
}

fn sample_standings() -> Vec<game::pages::common::Entry> {
    use game::pages::common::{Entry, Row};
    (1..=8).map(|n| Entry::new("", &format!("{n}. Player {n}")).value(&format!("+{:.2}s", n as f64 * 0.9), ui::theme::Role::Ink).kind(Row::Info)).collect()
}

fn sample_results() -> game::pages::results::Results {
    game::pages::results::Results { stage: 3, stages: 6, time_s: Some(112.4), penalty_s: 2.5, target_s: 118.0, lines: vec![("Stage pay", 2250), ("Speed bonus", 560), ("Coins", 150), ("Stunts", 40)], purse: 8200, graph: sample_graph(0) }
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

fn sample_roadmap() -> game::pages::roadmap::Roadmap {
    game::pages::roadmap::Roadmap { stages: 6, done: 2, retries: 3, you: game::pages::roadmap::Side { car: "mx5".into(), name: "Miot Roadster".into(), perf: "PI 148".into(), gain: String::new() }, opponent: game::pages::roadmap::Side { car: "twingo".into(), name: "Rondel Twist".into(), perf: "PI 155".into(), gain: "Increased by 12".into() }, route: (0..60).map(|i| { let a = i as f32 * 0.1; [a.sin() * 300.0 + 40.0 * i as f32, (a * 1.7).cos() * 220.0] }).collect(), target: "0:48.2".into(), length_m: 1080.0, weather: "fog".into(), pay: 2000 }
}

fn sample_gift() -> game::pages::gift::Gift {
    game::pages::gift::Gift { car: "mx5".into(), name: "Miot Roadster".into(), beat: "You beat the Miot Roadster".into(), lines: vec![("Stages cleared".into(), "6 of 6".into(), ui::theme::INK), ("Earned".into(), "£292K".into(), ui::theme::GOLD), ("Money".into(), "£831K".into(), ui::theme::GOLD)] }
}
