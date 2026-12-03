//! Renders one UI page or HUD state onto a flat background and returns its pixels, for the Godot pixel-parity check (`viewer --ui-shot=<name>`).

use game::hud::banner::Banner;
use game::hud::chrome;
use game::hud::discovery::Discovery;
use game::hud::minimap::{self, Minimap, MinimapCfg};
use game::hud::minimap_paint::{self, MapData};
use game::hud::map;
use game::hud::dial::{self, Dial};
use game::hud::hud::{gauge_color, gear_text, Hud, HP_HUE_FULL};
use game::pages::common::Page;
use game::pages::garage;
use game::pages::pause::{self, PauseModel};
use game::pages::settings::{self, SettingsModel, SettingsPage};
use game::pages::rest_stop::{self, RestStopModel, View};
use game::pages::{tuning, wreck};
use render::{Gpu, UiPass};
use ui::nav::Nav;
use ui::{paint, DrawList, Rect, Tree};

/// The flat colour Godot's capture clears to (`benchmark/menu_flow.gd` `_shot`), as 8-bit RGB.
pub const BACKGROUND: [u8; 3] = [64, 77, 89];
const FRAME: [f32; 2] = [1280.0, 720.0];
const HUD_GAP: f32 = 18.0;

const PAGES: [&str; 20] = [
    "settings_controls", "settings_dev", "confirm",
    "settings_display", "settings_camera", "settings_schemes", "rest_shop", "pause_resume", "pause_map", "pause_garage", "pause_parts", "pause_tune", "pause_reset", "pause_photo", "pause_settings", "garage", "tune", "settings_list", "settings_audio", "wreck",
];
const MONEY: i64 = 3000;
const HUD_STATES: &str = include_str!("../../../benchmark/flows/hud_states.json");

/// Every name `render` accepts: the idle HUD, the HUD states of `benchmark/flows/hud_states.json` (the Godot side poses the same ones) and the pages.
pub fn names() -> Vec<String> {
    let mut v = vec!["hud".to_string()];
    v.extend(hud_states().into_iter().map(|(n, _)| n));
    v.extend(PAGES.map(String::from));
    v
}

/// The money box shows on the pause menu's pages (which includes settings), not on the garage, tune or wreck pages.
fn has_money(name: &str) -> bool {
    name.starts_with("pause_") || name.starts_with("settings_") || name == "confirm"
}

fn hud_states() -> Vec<(String, serde_json::Value)> {
    let spec: serde_json::Value = serde_json::from_str(HUD_STATES).expect("hud_states.json");
    spec["states"].as_object().expect("states").iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn paint_hud(name: &str, font: &ui::FontMetrics, list: &mut DrawList) {
    let spec: serde_json::Value = serde_json::from_str(HUD_STATES).expect("hud_states.json");
    let redline = spec["redline"].as_f64().unwrap() as f32;
    let st = if name == "hud" { serde_json::json!({"rpm": 1000, "gear": 1, "hp": 1.0}) } else { spec["states"][name].clone() };
    let f = |k: &str, d: f64| st.get(k).and_then(|v| v.as_f64()).unwrap_or(d) as f32;
    let gear = f("gear", 0.0) as i32;
    let hp = f("hp", 1.0);
    let mut hud = Hud::default();
    hud.dial = Dial {
        rpm: f("rpm", 0.0),
        scale_rpm: dial::scale_for(redline),
        redline_rpm: redline,
        gear_text: gear_text(gear),
        hp,
        hp_color: gauge_color(hp * HP_HUE_FULL),
        temp: f("temp", -1.0),
        overheating: st["overheating"].as_bool().unwrap_or(false),
        boost: f("boost", -1.0),
        nitrous: f("nitrous", -1.0),
        nitrous_on: st["nitrous_on"].as_bool().unwrap_or(false),
        ..hud.dial
    };
    hud.impact_flash = f("flash", 0.0);
    if let Some(t) = st["cooling"].as_str() {
        hud.cooling_text = t.to_string();
    }
    let mut banner = Banner::default();
    if let Some([t, s]) = st["banner"].as_array().map(|a| [a[0].as_str().unwrap_or(""), a[1].as_str().unwrap_or("")]) {
        banner.show(t, s);
        banner.tick(1.0);
    }
    let r = dial::home_rect(FRAME, HUD_GAP);
    hud.dial.paint([r[0], r[1]], font, 0.0, list);
    if hud.impact_flash > 0.0 {
        list.solid(Rect::new(0.0, 0.0, FRAME[0], FRAME[1]), [1.0, 0.15, 0.1, hud.impact_flash]);
    }
    if !hud.cooling_text.is_empty() {
        let w = font.width(&hud.cooling_text, 1);
        list.shadowed_text(font, &hud.cooling_text, (r[0] + dial::SIZE - w).round(), r[1] - font.height(1), 1, [1.0, 0.35, 0.25, 1.0]);
    }
    banner.paint(FRAME, font, list);
}

fn page_for(name: &str, tree: &mut Tree) -> Option<Page> {
    let pause = |tree: &mut Tree, key: &str| pause::build(tree, &PauseModel::level(), key);
    Some(match name {
        "pause_resume" => pause(tree, "Resume"),
        "pause_map" => pause(tree, "Map"),
        "pause_garage" => pause(tree, "Garage"),
        "pause_parts" => pause(tree, "Parts"),
        "pause_tune" => pause(tree, "Tune car"),
        "pause_reset" => pause(tree, "Reset to road"),
        "pause_photo" => pause(tree, "Photo Mode"),
        "pause_settings" => pause(tree, "Settings"),
        "garage" => garage::build(tree, &[]),
        "tune" => tuning::build(tree, [0.0; 3]),
        "settings_list" => settings::build(tree, SettingsPage::List, &SettingsModel::default()),
        "settings_audio" => settings::build(tree, SettingsPage::Audio, &SettingsModel { master: 0.5, music: 0.4, ..SettingsModel::default() }),
        "settings_display" => settings::build(tree, SettingsPage::Display, &SettingsModel { fps: game::shell::fps::UNCAPPED, ..SettingsModel::default() }),
        "settings_camera" => settings::build(tree, SettingsPage::Camera, &SettingsModel::default()),
        "settings_controls" => settings::build(tree, SettingsPage::Controls, &SettingsModel::default()),
        "settings_dev" => settings::build(tree, SettingsPage::Dev, &SettingsModel { dev: true, ..SettingsModel::default() }),
        "confirm" => settings::build(tree, SettingsPage::Reset, &SettingsModel::default()),
        "settings_schemes" => settings::build(tree, SettingsPage::Schemes, &SettingsModel::default()),
        "rest_shop" => rest_stop::build(tree, View::Shop, &RestStopModel { header: "Honcho Actus · 780 kg · 46 hp · AWD · 950 health".into(), ..Default::default() }, 0),
        "wreck" => wreck::build(tree, "Clywedog car park"),
        _ => return None,
    })
}

/// The minimap as Godot shows it on the level's first frame: the car at the spawn point, ground shown within the reveal radius.
async fn spawn_minimap(levels: &str, at_teleport: bool, route_to: Option<&str>) -> Result<(Vec<u8>, usize), String> {
    let level = "hafren_5km";
    let raw = assets::bake::LevelBake::load(&platform::load(&format!("{levels}/{level}.bake.bin")).await?)?;
    let json: serde_json::Value = serde_json::from_slice(&platform::load(&format!("{levels}/{level}.json")).await?).map_err(|e| e.to_string())?;
    let cover = terrain::cover::decode_cover(&json);
    let data = MapData::new(&raw, &json, &cover);
    // The benchmark's start (`level_spawn` = road 31, node 4, facing node 3).
    let node = |i: usize| [json["roads"][31][i]["x"].as_f64().unwrap_or(0.0) as f32, json["roads"][31][i]["z"].as_f64().unwrap_or(0.0) as f32];
    let (mut pos, to) = (node(4), node(3));
    let len = (to[0] - pos[0]).hypot(to[1] - pos[1]).max(1e-6);
    let mut fwd = [(to[0] - pos[0]) / len, (to[1] - pos[1]) / len];
    if at_teleport {
        let t = &json["teleports"][0];
        pos = [t["x"].as_f64().unwrap_or(0.0) as f32, t["z"].as_f64().unwrap_or(0.0) as f32];
        let h = (t["heading"].as_f64().unwrap_or(0.0) as f32).to_radians();
        fwd = [h.sin(), -h.cos()];
    }
    let mut disc = Discovery::new(data.size_m as f64, map::REVEAL_CELL_M);
    disc.stamp(pos, map::REVEAL_RADIUS_M, map::REVEAL_FEATHER_M);
    let cfg = MinimapCfg::default();
    let d = minimap::home_rect(FRAME, cfg.size_frac, HUD_GAP)[2] as usize;
    let frame = Minimap::default().refresh(&cfg, pos, fwd, false);
    let route = match route_to.and_then(|n| json["teleports"].as_array()?.iter().find(|t| t["name"] == n)) {
        Some(t) => {
            let roads = level::Bake::new(raw.clone()).roads;
            let to = [t["x"].as_f64().unwrap_or(0.0) as f32, t["z"].as_f64().unwrap_or(0.0) as f32];
            game::world_systems::deliveries::route(&roads, &game::world_systems::deliveries::graph(&roads), pos, to)
        }
        None => Vec::new(),
    };
    let pic = minimap_paint::paint_picture(&data, Some(&disc), &cfg, &frame, pos, d as f32, &route);
    Ok((minimap_paint::warp(&pic, &cfg, &frame, d, [0.0, -1.0]), d))
}

/// `assets` holds `fonts/Jersey10.ttf.tapn`, `levels` the level files; returns `FRAME` RGBA pixels.
pub async fn render(gpu: &Gpu, assets: &str, levels: &str, name: &str) -> Result<Vec<u8>, String> {
    let font = crate::shell::load_font(assets).await?;
    let mut list = DrawList::default();
    let mut tree = Tree::new();
    let mut minimap_rgba = None;
    if name.starts_with("hud") {
        paint_hud(name, &font, &mut list);
        minimap_rgba = Some(spawn_minimap(levels, false, hud_states().into_iter().find(|(n, _)| n == name).and_then(|(_, v)| v["route_to"].as_str().map(String::from)).as_deref()).await?);
        chrome::paint_minimap(FRAME, &mut list);
        chrome::paint_pause_button(FRAME, &mut list);
        if let Some(to) = hud_states().into_iter().find(|(n, _)| n == name).and_then(|(_, v)| v["route_to"].as_str().map(String::from)) {
            chrome::paint_delivery_label(FRAME, &format!("Drive to {to}"), &font, &mut list);
        }
    } else {
        if name == "wreck" {
            let d = Dial { rpm: 1000.0, scale_rpm: 8000.0, redline_rpm: 7000.0, gear_text: "1".into(), hp: 1.0, hp_color: gauge_color(HP_HUE_FULL), ..Dial::default() };
            minimap_rgba = Some(spawn_minimap(levels, true, None).await?);
            chrome::paint_minimap(FRAME, &mut list);
            let r = dial::home_rect(FRAME, HUD_GAP);
            d.paint([r[0], r[1]], &font, 0.0, &mut list);
        }
        if has_money(name) {
            chrome::paint_pause_button(FRAME, &mut list);
        }
        let page = page_for(name, &mut tree).ok_or_else(|| format!("unknown --ui-shot={name}, try {:?}", names()))?;
        if let Some(n) = Nav::of(&tree, page.root) {
            Nav::update(&mut tree, n);
        }
        tree.layout(page.root, Rect::new(0.0, 0.0, FRAME[0], FRAME[1]), &font);
        paint(&tree, page.root, &font, &mut list);
        if name == "confirm" {
            let c = game::pages::confirm::build(&mut tree, &game::pages::confirm::wipe_progress(game::pages::settings::RESET_WARNING));
            tree.layout(c.root, Rect::new(0.0, 0.0, FRAME[0], FRAME[1]), &font);
            if let Some(n) = Nav::of(&tree, c.root) {
                Nav::update(&mut tree, n);
            }
            tree.layout(c.root, Rect::new(0.0, 0.0, FRAME[0], FRAME[1]), &font);
            list.quads.clear();
            chrome::paint_pause_button(FRAME, &mut list);
            paint(&tree, page.root, &font, &mut list);
            chrome::paint_money(FRAME, MONEY, &font, &mut list);
            paint(&tree, c.root, &font, &mut list);
        }
        if has_money(name) && name != "confirm" {
            chrome::paint_money(FRAME, MONEY, &font, &mut list);
        }
    }
    let (w, h) = (FRAME[0] as u32, FRAME[1] as u32);
    let a = &font.atlas;
    let mut pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, a.width, a.height, &a.coverage);
    if let Some((rgba, d)) = &minimap_rgba {
        pass.set_image(&gpu.device, &gpu.queue, *d as u32, *d as u32, rgba);
    }
    pass.prepare(&gpu.device, &gpu.queue, &list.quads, FRAME);
    let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ui shot"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    {
        let [r, g, b] = BACKGROUND.map(|c| c as f64 / 255.0);
        let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui shot"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }), store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.draw(&mut p);
    }
    let row = (w * 4).next_multiple_of(256);
    let read = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([enc.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device.poll(wgpu::PollType::Wait).map_err(|e| format!("{e:?}"))?;
    rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let data = read.slice(..).get_mapped_range();
    Ok((0..h as usize).flat_map(|y| data[y * row as usize..y * row as usize + w as usize * 4].iter().copied()).collect())
}
