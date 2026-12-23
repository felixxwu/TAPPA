//! The viewer: loads the level's neutral files, and builds and updates what the renderer draws.

use crate::stream::{Keys, Live, Want};
use assets::bake::LevelBake;
use assets::buildings::{self, Building};
use assets::camera::{self, CameraPath};
use assets::scene::Scene;
use assets::texture::Texture;
use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use render::batches::SHEET_LEVELS;
use render::car::{CarSource, Shadow, WheelSpec};
use render::params::{self, Look};
use render::post::Grade;
use render::{props, PropsSource};
use render::{Assets, Camera, Config, Gpu, Instance, Material, MeshSource, Pipe, Renderer, TerrainLevel, Vertex};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use game::car_visual::{LampBreaking, LampWear};
use game::Game;

const GHOST_ALPHA: f32 = 0.35;
const LEVEL: &str = "hafren_5km";
const LOG_CLEAR_M: f32 = 7.0;
const NEAR_TILE_M: f32 = 24.0;
const CHUNK_M: f32 = 96.0;
const CULL_SLACK_M: f32 = 120.0;
const COVER_CELL_M: f32 = 8.0;
const COVER_CULL_SLACK_M: f64 = COVER_CELL_M as f64 * 1.5;
const TERRAIN_DROP_M: [f32; 4] = [0.0, 0.4, 1.2, 4.0];
const HORIZON_REACH_M: f32 = 820.0;
const HORIZON_SINK_M: f32 = 30.0;
const STAR_CARDS: usize = 6;
const GROUND_TEXTURES: [&str; 4] = ["textures/grass.jpg", "textures/gravel-forest.png", "textures/tarmac.png", "textures/snow-ground.jpg"];
const RENDER_HEIGHT: f64 = 720.0;

const LIVE_PER_FRAME: usize = 4000;
const TREES_ALWAYS_DRAWN_M: f64 = 100.0;
const SKY: &str = "textures/sky_overcast.png";
const NIGHT_SKY: &str = "textures/sky-night.jpg";
const CAR_SCENE: &str = "car.tscn.tapn";
const CAR_REACH_M: f64 = 8.0;
const ATLAS: &str = "tools/levels/buildings_atlas.png";

struct Tuned {
    tree_draw_m: f32,
    tree_fade_m: f32,
    fog_end_m: f32,
    fog_curve: f32,
    building_base_dark: f32,
    building_base_height_m: f32,
    shadow_alpha: f32,
    shadow_soft_m: f32,
    snow_depth_m: f64,
    shadow_fade_m: f32,
    cover_reach_m: [f32; 2],
    ao_tree_radius_scale: f32,
    ao_building_reach_m: f64,
    ao_building_ground: f64,
    ao_log_reach_m: f64,
    ao_log_ground: f64,
    ao_spectator_base: f32,
    ao_spectator_base_height_m: f32,
}

static TUNED: std::sync::LazyLock<Tuned> = std::sync::LazyLock::new(|| {
    let c = config::Config::defaults();
    let f = |k: &str| c.f64(k) as f32;
    Tuned {
    tree_draw_m: f("level_tree_draw_m"),
    tree_fade_m: f("level_tree_fade_m"),
    fog_end_m: f("level_fog_end_m"),
    fog_curve: f("level_fog_curve"),
    building_base_dark: f("level_ao_building_base"),
    building_base_height_m: f("level_ao_building_base_height_m"),
    shadow_alpha: f("car_shadow_alpha"),
    shadow_soft_m: f("car_shadow_soft_m"),
    snow_depth_m: f("snow_visual_depth_m") as f64,
    shadow_fade_m: f("car_shadow_fade_height_m"),
        cover_reach_m: [f("ground_cover_reach"), f("ground_cover_far_reach")],
        ao_tree_radius_scale: f("level_ao_tree_radius_scale"),
        ao_building_reach_m: c.f64("level_ao_building_reach_m"),
        ao_building_ground: c.f64("level_ao_building_ground"),
        ao_log_reach_m: c.f64("level_ao_log_reach_m"),
        ao_log_ground: c.f64("level_ao_log_ground"),
        ao_spectator_base: f("level_ao_spectator_base"),
        ao_spectator_base_height_m: f("level_ao_spectator_base_height_m"),
    }
});

const TERRAIN: u64 = 1 << 60;
const COVER: u64 = 2 << 60;
const TREE: u64 = 3 << 60;
const BUILDING: u64 = 4 << 60;
const LINE: u64 = 5 << 60;
const KIND_MASK: u64 = 0xF << 60;

#[derive(Clone)]
pub struct Paths {
    pub assets: String,
    pub levels: String,
}

impl Default for Paths {
    fn default() -> Paths {
        Paths { assets: "build/neutral".into(), levels: "tools/levels".into() }
    }
}

pub struct Inputs {
    bake: LevelBake,
    path: CameraPath,
    buildings: Vec<Building>,
    textures: Vec<Texture>,
    sheets: Vec<Texture>,
    tree_layers: Vec<String>,
    tree_layer_of: [Vec<f32>; 2],
    season_layers: [Vec<usize>; 2],
    sky: Texture,
    night_sky: Texture,
    car: CarSource,
    props: PropsSource,
    ground_ao: Texture,
    yard: Vec<game::yard::YardCar>,
    cover_kinds: Value,
    plots: Value,
}

fn tree_source(kind: &str) -> String {
    if kind.contains('/') {
        format!("tools/{kind}")
    } else {
        format!("textures/{kind}")
    }
}

fn sheet_source(kind: &str) -> String {
    match kind.strip_prefix("levels/trees/") {
        Some(name) => format!("tools/levels/trees/512/{name}"),
        None => tree_source(kind),
    }
}

pub async fn load(paths: &Paths) -> Result<Inputs, String> {
    load_car_as(paths, None).await
}

pub async fn load_car_source(paths: &Paths, id: &str) -> Result<CarSource, String> {
    let scene = platform::load(&format!("{}/{CAR_SCENE}", paths.assets)).await?;
    load_car(&paths.assets, id, &scene).await
}

pub async fn load_car_as(paths: &Paths, car: Option<&str>) -> Result<Inputs, String> {
    let (a, l) = (paths.assets.as_str(), paths.levels.as_str());
    let paths = [
        format!("{l}/{LEVEL}.bake.bin"),
        format!("{a}/{}", camera::FILE),
        format!("{l}/{LEVEL}.buildings.bin"),
        format!("{l}/{LEVEL}.json"),
        format!("{a}/{CAR_SCENE}"),
        format!("{a}/{SKY}.tapn"),
        format!("{a}/{ATLAS}.tapn"),
    ]
    .into_iter()
    .chain(GROUND_TEXTURES.iter().map(|t| format!("{a}/{t}.tapn")))
    .collect::<Vec<_>>();
    let mut got = platform::load_many(&paths).await.into_iter();
    let mut next = || got.next().expect("one result per path");
    let (bake_raw, path_raw, buildings_raw, json, car_scene, sky_raw, atlas_raw) = (next(), next(), next(), next(), next(), next(), next());
    let ground_raw: Vec<_> = GROUND_TEXTURES.iter().map(|_| next()).collect();
    let path = CameraPath::load(&path_raw?).map_err(|e| format!("camera path: {e}"))?;
    let bake = LevelBake::load(bake_raw.as_ref().map_err(String::clone)?).map_err(|e| format!("bake: {e}"))?;
    let buildings = buildings::parse_bin(&buildings_raw?)?;
    let tex = |source: &str, raw: Result<Vec<u8>, String>| Texture::load(&raw?).map_err(|e| format!("{source}: {e}"));
    let mut textures = Vec::new();
    for (source, raw) in GROUND_TEXTURES.iter().zip(ground_raw) {
        textures.push(tex(source, raw)?);
    }
    textures.push(tex(ATLAS, atlas_raw)?);
    let sky = tex(SKY, sky_raw)?;
    let night_sky = tex(NIGHT_SKY, platform::load_many(&[format!("{a}/{NIGHT_SKY}.tapn")]).await.remove(0))?;
    let car_id = car.unwrap_or(&path.car);
    let mut tree_layers: Vec<String> = bake.tree_kinds.clone();
    for k in &bake.tree_kinds {
        for v in [game::trees::snow_kind(k, false), game::trees::snow_kind(k, true)] {
            if !tree_layers.contains(&v) {
                tree_layers.push(v);
            }
        }
    }
    let (season_layers, tree_layer_of) = season_sheets(&bake.tree_kinds, &tree_layers);
    let (scene_bytes, tree_raw) = (car_scene?, {
        let tree_paths: Vec<String> = tree_layers.iter().map(|k| format!("{a}/{}.tapn", sheet_source(k))).collect();
        platform::load_many(&tree_paths).await
    });
    let mut sheets = Vec::new();
    for (kind, raw) in tree_layers.iter().zip(tree_raw) {
        sheets.push(tex(&sheet_source(kind), raw)?);
    }
    let car = load_car(a, car_id, &scene_bytes).await?;
    let mut props = props_from(&buildings, &json, &bake_raw);
    props.arrow = arrow_mesh();
    let level_json: Option<Value> = json.as_ref().ok().and_then(|j| serde_json::from_slice(j).ok());
    let yard = match &level_json {
        Some(level_json) => park_yard(a, &scene_bytes, level_json, &buildings, &level::Bake::new(bake.clone())).await,
        None => (Vec::new(), Vec::new(), Vec::new()),
    };
    props.stock = yard.1;
    props.atlases = yard.2;
    let ground_ao = ground_ao(&bake, &buildings, level_json.as_ref());
    let (cover_kinds, plots) = level_json.map(|mut j| (j["coverKinds"].take(), j["plots"].take())).unwrap_or_default();
    Ok(Inputs { bake, path, buildings, textures, sheets, tree_layers, tree_layer_of, sky, night_sky, car, props, ground_ao, yard: yard.0, cover_kinds, plots, season_layers })
}

const STOCK_DRAW_M: f32 = 200.0;

async fn park_yard(root: &str, scene_bytes: &[u8], level_json: &Value, buildings: &[Building], bake: &level::Bake) -> (Vec<game::yard::YardCar>, Vec<props::PropMesh>, Vec<assets::texture::Texture>) {
    let mut ids: Vec<String> = level_json["shops"].as_array().into_iter().flatten().flat_map(|s| s["stock"].as_array().into_iter().flatten()).filter_map(|i| i["car"].as_str().map(String::from)).collect();
    ids.sort();
    ids.dedup();
    let (mut models, mut atlases, mut sizes) = (BTreeMap::new(), Vec::new(), BTreeMap::new());
    for id in ids {
        match load_car(root, &id, scene_bytes).await {
            Ok(src) if src.parts.iter().any(|p| !p.vertices.is_empty()) => {
                sizes.insert(id.clone(), stock_size(&src));
                let (atlas, tris) = render::car::stock_model(&src);
                atlases.push(atlas);
                models.insert(id, (atlases.len() - 1, tris));
            }
            Ok(_) => eprintln!("yard car {id}: no geometry"),
            Err(e) => eprintln!("yard car {id}: {e}"),
        }
    }
    let cars = game::yard::park_stock(level_json, buildings, &sizes, &|x, z| bake.height(x, z));
    let meshes = cars
        .iter()
        .map(|c| {
            let (atlas, tris) = &models[&c.car];
            props::PropMesh { atlas: Some(*atlas), ..props::PropMesh::new(props::Surface::Plain, stock_vertices(tris, c), STOCK_DRAW_M) }
        })
        .collect();
    (cars, meshes, atlases)
}

fn posed(car: &CarSource, p: &render::car::CarPart) -> Vec<Vec3> {
    let local = match car.wheels.get(p.wheel_index).filter(|_| p.wheel) {
        Some(m) => render::car::wheel_matrix(&render::car::WheelPose { hub: m.hub, steer: 0.0, lean: 0.0, spin: 0.0 }),
        None => Mat4::IDENTITY,
    };
    p.vertices.iter().map(|v| local.transform_point3(Vec3::from(v.pos))).collect()
}

fn stock_size(car: &CarSource) -> game::yard::CarSize {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for p in car.parts.iter().flat_map(|p| posed(car, p)) {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    game::yard::CarSize { lo: lo.to_array(), hi: hi.to_array() }
}

fn stock_vertices(model: &[props::PropVertex], at: &game::yard::YardCar) -> Vec<props::PropVertex> {
    let origin = at.to_world([0.0; 3]);
    model
        .iter()
        .map(|v| {
            let n = at.to_world(v.extra);
            props::PropVertex { pos: at.to_world(v.pos), extra: [n[0] - origin[0], n[1] - origin[1], n[2] - origin[2]], ..*v }
        })
        .collect()
}

fn ground_ao(bake: &LevelBake, buildings: &[Building], save: Option<&Value>) -> Texture {
    let mut ao = level::Ao::new(bake.size, bake.frame_n as usize);
    ao.stamp_trees(&bake.tree_xf, TUNED.ao_tree_radius_scale);
    let num = |h: &Value, k: &str| h[k].as_f64().unwrap_or(0.0) as f32;
    for b in buildings {
        let h = &b.head;
        let foot = match h["kind"].as_str().unwrap_or("") {
            "shop" => {
                let bx: Vec<f32> = h["box"].as_array().map_or_else(Vec::new, |a| a.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect());
                if bx.len() != 5 {
                    continue;
                }
                level::Footprint::shop(num(h, "x"), num(h, "z"), num(h, "yaw"), [bx[0], bx[1], bx[2], bx[3], bx[4]])
            }
            "plot" | "spectator" => continue,
            "farm" => {
                for p in assets::buildings::footprints(h) {
                    let foot = level::Footprint::building(p.x as f32, p.z as f32, p.rot as f32, p.l as f32, p.w as f32);
                    ao.stamp_box(&foot, TUNED.ao_building_reach_m, TUNED.ao_building_ground);
                }
                continue;
            }
            _ => level::Footprint::building(num(h, "x"), num(h, "z"), num(h, "rot"), num(h, "L"), num(h, "W")),
        };
        ao.stamp_box(&foot, TUNED.ao_building_reach_m, TUNED.ao_building_ground);
    }
    if let Some(save) = save {
        let level = level::Bake::new(bake.clone());
        let height = |x: f64, z: f64| level.height(x, z);
        for (i, (x, z)) in xz(&save["logPiles"]).into_iter().enumerate() {
            let pose = level.road_pose([x, z], [0.0, 0.0, -1.0], &height);
            let (body, at) = physics::statics::log_pile(i, [x, z], pose.basis, [pose.origin[0], pose.origin[2]], &height);
            let (half, q) = (body.boxes[0].half, body.boxes[0].rot);
            let axis = [1.0 - 2.0 * (q[1] * q[1] + q[2] * q[2]), 2.0 * (q[0] * q[2] - q[3] * q[1])];
            let len = (axis[0] * axis[0] + axis[1] * axis[1]).sqrt().max(1e-6);
            let foot = level::Footprint { centre: at, length_dir: [axis[0] / len, axis[1] / len], half_length_width: [half[0], half[2]] };
            ao.stamp_box(&foot, TUNED.ao_log_reach_m, TUNED.ao_log_ground);
        }
    }
    Texture::rgba8("ground ao", bake.frame_n, bake.frame_n, ao.rgba())
}

fn props_from(buildings: &[Building], json: &Result<Vec<u8>, String>, bake: &Result<Vec<u8>, String>) -> PropsSource {
    let crowd = spectator_meshes(buildings);
    let (Ok(json), Ok(bake)) = (json, bake) else {
        return PropsSource { crowd, ..PropsSource::default() };
    };
    let (Ok(data), Ok(raw)) = (serde_json::from_slice::<Value>(&json), LevelBake::load(&bake)) else {
        return PropsSource { crowd, ..PropsSource::default() };
    };
    PropsSource { crowd, ..build_props(&data, &level::Bake::new(raw)) }
}

fn spectator_meshes(buildings: &[Building]) -> Vec<Vec<props::PropVertex>> {
    buildings
        .iter()
        .filter(|b| b.head["kind"] == "spectator")
        .map(|b| {
            b.p.chunks_exact(3)
                .zip(b.n.chunks_exact(3))
                .zip(b.c.chunks_exact(3))
                .map(|((p, n), c)| {
                    let shade = 1.0 - TUNED.ao_spectator_base * (1.0 - smoothstep(0.0, TUNED.ao_spectator_base_height_m, p[1]));
                    props::PropVertex { pos: [p[0], p[1], p[2]], uv: [0.0; 2], color: [c[0] * shade, c[1] * shade, c[2] * shade, 1.0], extra: [n[0], n[1], n[2]] }
                })
                .collect()
        })
        .collect()
}

fn arrow_mesh() -> Vec<props::PropVertex> {
    let c = game::hud::map::ROUTE;
    let enc = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    let color = [enc(c[0]), enc(c[1]), enc(c[2]), 1.0];
    game::hud::route_arrow::ARROW_MESH.iter().map(|&pos| props::PropVertex { pos, color, ..Default::default() }).collect()
}

fn crowd_rows(spectators: &game::spectators::Spectators, ground: &dyn Fn(f64, f64) -> f64, gw: &physics::world::GameWorld) -> Vec<Vec<f32>> {
    let mut rows = vec![Vec::new(); spectators.models.foot.len()];
    for f in spectators.figures(ground) {
        let (s, c) = f.yaw.sin_cos();
        rows[f.model].extend([c, 0.0, s, f.pos[0], 0.0, 1.0, 0.0, f.pos[1], -s, 0.0, c, f.pos[2]]);
    }
    let m = &spectators.models;
    for (model, p) in spectators.fallen(gw) {
        let r = glam::Mat3::from_quat(glam::Quat::from_xyzw(p.rot[0], p.rot[1], p.rot[2], p.rot[3]));
        let lift = m.foot[model] - m.height * 0.5;
        let at = glam::Vec3::from(p.pos) + r * glam::Vec3::new(0.0, lift, 0.0);
        rows[model].extend([r.x_axis.x, r.y_axis.x, r.z_axis.x, at.x, r.x_axis.y, r.y_axis.y, r.z_axis.y, at.y, r.x_axis.z, r.y_axis.z, r.z_axis.z, at.z]);
    }
    rows
}

fn live_crowd(game: &Game) -> Option<Vec<Vec<f32>>> {
    let (sp, streamer) = (game.spectators.as_ref()?, game.streamer.as_ref()?);
    Some(crowd_rows(sp, &|x, z| streamer.terrain.bake.height(x, z) as f64, &game.world))
}

fn points(list: &Value) -> Vec<[f32; 2]> {
    list.as_array().map_or_else(Vec::new, |a| a.iter().map(|p| [p[0].as_f64().unwrap_or(0.0) as f32, p[1].as_f64().unwrap_or(0.0) as f32]).collect())
}

fn xz(list: &Value) -> Vec<(f32, f32)> {
    list.as_array().map_or_else(Vec::new, |a| a.iter().map(|p| (p["x"].as_f64().unwrap_or(0.0) as f32, p["z"].as_f64().unwrap_or(0.0) as f32)).collect())
}

fn build_props(data: &Value, bake: &level::Bake) -> PropsSource {
    let height = |x: f32, z: f32| bake.height(x as f64, z as f64) as f32;
    let clear = |x: f32, z: f32| bake.road_nearest(x as f64, z as f64).is_none_or(|n| props::clear_of_road(n.dist_m, n.half_width_m));
    let lines: Vec<(bool, Vec<[f32; 2]>)> =
        data["fences"].as_array().map_or_else(Vec::new, |a| a.iter().map(|f| (f["kind"] == "hedge", points(&f["pts"]))).collect());
    let mut meshes = props::fences(&lines, &height, &clear, TUNED.tree_draw_m);
    for (i, (x, z)) in xz(&data["logPiles"]).into_iter().enumerate() {
        let i = i as i64;
        let (rows, base, sections) = (4 + i % 3, 7 + i % 4, 1 + i % 2);
        let road = bake.road_pose([x, z], [0.0, 0.0, -1.0], &|x, z| bake.height(x, z));
        let mut at = glam::Vec2::new(x, z);
        let from_road = at - glam::Vec2::new(road.origin[0], road.origin[2]);
        if from_road.length() < LOG_CLEAR_M {
            at = glam::Vec2::new(road.origin[0], road.origin[2]) + from_road.try_normalize().unwrap_or(glam::Vec2::X) * LOG_CLEAR_M;
        }
        let basis = glam::Mat3::from_cols_array_2d(&road.basis);
        let turned = glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2) * orthonormal(basis);
        let y = height(at.x, at.y) - 0.1;
        let rows3 = [0, 1, 2].map(|r| [turned.col(0)[r], turned.col(1)[r], turned.col(2)[r], [at.x, y, at.y][r]]);
        let pile = |detail| props::log_pile(i + 1, i % 2 == 1, rows as i32, base as i32, 4.0, 0.16, sections as i32, &rows3, detail);
        let mut mesh = props::PropMesh::new(props::Surface::Bark, pile(0), TUNED.tree_draw_m);
        mesh.lods = (1..props::LOG_DETAIL.len()).map(|d| (props::LOG_DETAIL[d].error_m, pile(d))).collect();
        meshes.push(mesh);
    }
    PropsSource { meshes, ..PropsSource::default() }
}

fn orthonormal(m: glam::Mat3) -> glam::Mat3 {
    let x = m.x_axis.normalize_or_zero();
    let y = (m.y_axis - x * m.y_axis.dot(x)).normalize_or_zero();
    glam::Mat3::from_cols(x, y, x.cross(y))
}

fn body_node<'a>(scene: &'a Scene, id: &str) -> Option<&'a str> {
    let top = |p: &'a str| p.split('/').next().unwrap_or(p);
    scene.nodes.iter().map(|n| top(n.path.as_str())).find(|p| p.ends_with("Body") && p.to_lowercase().contains(id))
}

fn wheel_spec(id: &str) -> Result<WheelSpec, String> {
    let catalogue = config::Catalogue::authored();
    let cfg = config::Config::defaults();
    let car = catalogue.cars.iter().find(|c| c.get("id").and_then(config::Value::as_str) == Some(id)).ok_or_else(|| format!("no car '{id}' in the catalogue"))?;
    let num = |k: &str| car.get(k).and_then(config::Value::as_f64).unwrap_or(0.0) as f32;
    let stiffness = car.get("suspension_stiffness").and_then(config::Value::as_f64).unwrap_or_else(|| cfg.f64("suspension_stiffness")) as f32;
    let hidden = cfg.f64("hidden_bump_travel") as f32;
    let drop = |axle: &str| {
        let travel = Some(num(axle)).filter(|t| *t > 0.0).unwrap_or(num("suspension_travel"));
        -travel + (9.81 / (4.0 * stiffness)).min(travel + hidden)
    };
    Ok(WheelSpec { track: num("track"), wheelbase: num("wheelbase"), radius: num("wheel_radius"), width_front: num("wheel_width_front"), width_rear: num("wheel_width_rear"), drop_front: drop("suspension_travel_front"), drop_rear: drop("suspension_travel_rear") })
}

fn fit_aero(car: &mut CarSource, id: &str) {
    let body: Vec<f32> = car.parts.iter().filter(|p| !p.wheel).flat_map(|p| p.indices.iter().flat_map(|&i| p.vertices[i as usize].pos)).collect();
    let vertices: Vec<render::batches::Vertex> = models::aero::build(&models::aero::Body(&body), &models::aero::kit(id))
        .iter()
        .flat_map(|m| {
            (0..m.pos.len() / 3).map(|i| {
                let three = |v: &[f32]| [v[i * 3], v[i * 3 + 1], v[i * 3 + 2]];
                let c = three(&m.col);
                render::batches::Vertex { pos: three(&m.pos), u: 0.0, normal: three(&m.nrm), v: 0.0, color: [c[0], c[1], c[2], 1.0] }
            })
        })
        .collect();
    if !vertices.is_empty() {
        let indices = (0..vertices.len() as u32).collect();
        car.parts.push(render::car::CarPart { vertices, indices, texture: None, color: [1.0; 4], wheel: false, wheel_index: 0 });
    }
}

async fn load_car(root: &str, model: &str, scene_bytes: &[u8]) -> Result<CarSource, String> {
    let mut extras = model.split('+');
    let id = extras.next().unwrap_or(model);
    let extras: Vec<&str> = extras.collect();
    let aero = extras.contains(&"aero");
    let spec = wheel_spec(id)?;
    let scene = Scene::load(scene_bytes).map_err(|e| format!("car scene: {e}"))?;
    let catalogue = config::Catalogue::authored();
    let car = config::Catalogue::by_id(&catalogue.cars, id);
    let wheel_texture = car.and_then(|c| c.get("wheel_texture")).and_then(config::Value::as_str).and_then(|t| t.strip_prefix("res://"));
    let body = body_node(&scene, id).ok_or_else(|| format!("car scene has no body for {id}"))?.to_string();
    let mut wanted = Vec::new();
    render::car::from_scene(&scene, &body, &spec, wheel_texture, |t| {
        wanted.push(t.to_string());
        None
    })?;
    let mut loaded = BTreeMap::new();
    let paths: Vec<String> = wanted.iter().map(|t| format!("{root}/{t}.tapn")).collect();
    for (t, raw) in wanted.into_iter().zip(platform::load_many(&paths).await) {
        if let Some(tex) = raw.ok().and_then(|b| Texture::load(&b).ok()) {
            loaded.insert(t, tex);
        }
    }
    let mut car = render::car::from_scene(&scene, &body, &spec, wheel_texture, |t| loaded.get(t).cloned())?;
    car.rig = config::Catalogue::by_id(&catalogue.cars, id).and_then(|spec| crate::suspension::rig(&car, spec, extras.iter().find_map(|e| e.strip_prefix("drive")?.parse().ok())));
    if aero {
        fit_aero(&mut car, id);
    }
    Ok(car)
}

fn tree_tint(kind: &str) -> [f32; 3] {
    match kind.rsplit('/').next().unwrap_or(kind) {
        "sitka_spruce.png" => [0.3, 0.38, 0.32],
        "young_spruce.png" => [0.34, 0.42, 0.34],
        "birch.png" | "rowan.png" => [0.82, 0.86, 0.72],
        "alder.png" => [0.8, 0.86, 0.72],
        "scrub.png" => [0.8, 0.85, 0.72],
        _ => [0.85, 0.85, 0.85],
    }
}

fn tree_looks(layers: &[String], picked: &[usize], scales: &[f32]) -> Vec<([f32; 3], f32)> {
    picked.iter().zip(scales).map(|(&i, s)| (tree_tint(&layers[i]), *s)).collect()
}

fn season_sheets(kinds: &[String], layers: &[String]) -> ([Vec<usize>; 2], [Vec<f32>; 2]) {
    let mut picked: [Vec<usize>; 2] = Default::default();
    let layer_of = [false, true].map(|snow| {
        let picked = &mut picked[snow as usize];
        kinds.iter().map(|k| {
            let kind = game::trees::snow_kind(k, snow);
            let i = layers.iter().position(|l| *l == kind).unwrap_or(0);
            let at = picked.iter().position(|&p| p == i).unwrap_or_else(|| {
                picked.push(i);
                picked.len() - 1
            });
            at as f32
        }).collect()
    });
    let most = picked[0].len().max(picked[1].len());
    for p in &mut picked {
        if let Some(&last) = p.last() {
            p.resize(most, last);
        }
    }
    (picked, layer_of)
}

fn padded_sheets(sheets: &[Texture], picked: &[usize]) -> (Vec<[Texture; SHEET_LEVELS]>, Vec<f32>) {
    let size = |t: &Texture| (t.width as usize, t.height as usize);
    let step = 1 << (SHEET_LEVELS - 1);
    let h = sheets.iter().map(|t| size(t).1).max().unwrap_or(step).next_multiple_of(step);
    let w = sheets.iter().map(|t| size(t).0).max().unwrap_or(step).next_multiple_of(step);
    let out = picked.iter().map(|&i| {
        let t = &sheets[i];
        let (tw, th) = size(t);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            let src = y * th / h * tw * 4;
            px[y * w * 4..][..tw * 4].copy_from_slice(&t.pixels[src..src + tw * 4]);
        }
        let covered = px.chunks(4).filter(|p| p[3] >= 128).count() as f32 / (w * h) as f32;
        let mut shrunk = px.clone();
        std::array::from_fn(|n| {
            let (w, h) = (w >> n, h >> n);
            if n > 0 {
                shrunk = halved(&shrunk, w, h);
                px = shrunk.clone();
                keep_coverage(&mut px, covered);
            }
            Texture::rgba8(&t.source, w as _, h as _, px.clone())
        })
    });
    (out.collect(), picked.iter().map(|&i| size(&sheets[i]).0 as f32 / w as f32).collect())
}

fn halved(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let at = |dx: usize, dy: usize| &src[((y * 2 + dy) * w * 2 + x * 2 + dx) * 4..][..4];
            let block = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            let alpha: u32 = block.iter().map(|p| p[3] as u32).sum();
            for c in 0..3 {
                out.push((block.iter().map(|p| p[c] as u32 * p[3] as u32).sum::<u32>() / alpha.max(1)) as u8);
            }
            out.push((alpha / 4) as u8);
        }
    }
    out
}

fn keep_coverage(px: &mut [u8], covered: f32) {
    let mut counts = [0usize; 256];
    px.chunks(4).for_each(|p| counts[p[3] as usize] += 1);
    let wanted = (covered * (px.len() / 4) as f32).round() as usize;
    let (mut cut, mut solid) = (256, 0);
    while cut > 1 && solid + counts[cut - 1] / 2 < wanted {
        cut -= 1;
        solid += counts[cut];
    }
    px.chunks_mut(4).for_each(|p| p[3] = if p[3] as usize >= cut { 255 } else { 0 });
}

fn tuft_meshes(kinds: &Value) -> Vec<((String, bool), MeshSource)> {
    let mesh = |m: terrain::placement::Tuft| {
        let vertices = (0..m.pos.len()).map(|k| Vertex { pos: m.pos[k], u: m.uv[k][0], normal: m.nrm[k], v: m.uv[k][1], color: m.col[k] }).collect();
        MeshSource { vertices, lods: vec![m.idx.iter().map(|&i| i as u32).collect()], pipe: Pipe::Cover, coarse: Vec::new() }
    };
    let mut out = Vec::new();
    for (id, layers) in kinds.as_object().into_iter().flatten() {
        for (at, layer) in layers.as_array().into_iter().flatten().enumerate() {
            let recipe = &layer[0];
            out.push(((format!("{id}:{at}"), false), mesh(terrain::placement::build_tuft(1, recipe))));
            if recipe["shape"] == "bush" {
                out.push(((format!("{id}:{at}"), true), mesh(terrain::placement::build_far_bush(recipe))));
            }
        }
    }
    out
}

fn star_card() -> MeshSource {
    let corners = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut vertices = Vec::new();
    for i in 0..STAR_CARDS {
        let theta = (i as f32 * 60.0).to_radians();
        let right = [theta.cos(), -theta.sin()];
        let normal = [theta.sin(), 0.0, theta.cos()];
        for c in corners {
            vertices.push(Vertex {
                pos: [right[0] * (c[0] - 0.5), 1.0 - c[1], right[1] * (c[0] - 0.5)],
                u: (i as f32 + c[0]) / STAR_CARDS as f32,
                normal,
                v: c[1],
                color: [1.0; 4],
            });
        }
    }
    let n = vertices.len() as u32;
    MeshSource { vertices, lods: vec![(0..n).collect()], pipe: Pipe::Tree, coarse: Vec::new() }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn building_mesh(b: &Building) -> MeshSource {
    building_mesh_on(b, &|_, _| 0.0)
}

fn building_mesh_on(b: &Building, ground: &dyn Fn(f32, f32) -> f32) -> MeshSource {
    let mut vertices = Vec::new();
    for t in (0..b.p.len() / 3).step_by(3) {
        for k in [t, t + 2, t + 1] {
            let y = b.p[k * 3 + 1];
            let shade = 1.0 - TUNED.building_base_dark * (1.0 - smoothstep(0.0, TUNED.building_base_height_m, y - ground(b.p[k * 3], b.p[k * 3 + 2])));
            vertices.push(Vertex {
                pos: [b.p[k * 3], y, b.p[k * 3 + 2]],
                u: b.uv[k * 2],
                normal: [b.n[k * 3], b.n[k * 3 + 1], b.n[k * 3 + 2]],
                v: 1.0 - b.uv[k * 2 + 1],
                color: [b.c[k * 3] * shade, b.c[k * 3 + 1] * shade, b.c[k * 3 + 2] * shade, 1.0],
            });
        }
    }
    let n = vertices.len() as u32;
    let pos: Vec<[f32; 3]> = vertices.iter().map(|v| v.pos).collect();
    if let Some(levels) = b.head["lods"].as_array() {
        let at = |l: &Value, i: usize| l[i].as_f64().unwrap_or(0.0);
        let finest = at(&levels[0], 0) as u32;
        let coarse = levels.iter().map(|l| (at(l, 2) as f32, (at(l, 0) as u32..(at(l, 0) + at(l, 1)) as u32).collect())).collect();
        return MeshSource { vertices, lods: vec![(0..finest).collect()], pipe: Pipe::Prop, coarse };
    }
    let coarse = props::PART_ERRORS_M.iter().map(|&e| (e, props::big_parts(&pos, e))).collect();
    MeshSource { vertices, lods: vec![(0..n).collect()], pipe: Pipe::Prop, coarse }
}

fn weather_particles(game: &Game, id: &str) -> Option<render::effects::Weather> {
    let rows = config::Catalogue::authored().weather;
    let row = config::Catalogue::by_id(&rows, id)?;
    let num = |key: &str| row.get(key).and_then(config::Value::as_str).and_then(|f| game.config.get(f)).and_then(config::Value::as_f64).unwrap_or(0.0);
    let kind = row.get("particles").and_then(config::Value::as_str)?;
    render::effects::Weather::spawn(kind, num("particle_count") as usize, num("wind_dir") as f32, num("particle_speed") as f32)
}

#[derive(Clone)]
struct CarVisual {
    head: Vec<[f32; 3]>,
    tail: Vec<[f32; 3]>,
    pipes: Vec<[f32; 4]>,
    smoke_local: [f32; 3],
    ratios: Vec<f64>,
    final_drive: f64,
    wheel_radius: f64,
    redline_rpm: f64,
}

fn car_visual(game: &Game, model: &str) -> CarVisual {
    let base = model.split('+').next().unwrap_or(model);
    let row = config::Catalogue::by_id(&game.catalogue.cars, base);
    let f = |key: &str| row.and_then(|r| r.get(key)).and_then(config::Value::as_f64);
    let wheelbase = f("wheelbase").unwrap_or(2.5);
    let engine_pos = f("engine_pos").or_else(|| f("weight_front")).unwrap_or(0.5);
    let (head, tail) = game::car_visual::lamp_locals(&game.config, base);
    let pipes = game::car_visual::exhaust_locals(&game.config, base, wheelbase);
    let smoke_local = game::car_visual::smoke_local(&game.config, wheelbase, engine_pos);
    let engine = game.engine_config_for_model(base);
    let engine_f = |key: &str| engine.as_ref().map_or(0.0, |c| c.f64(key));
    let ratios = engine.as_ref().and_then(|c| c.get("gear_ratios")).and_then(config::Value::as_list).map(|l| l.iter().filter_map(config::Value::as_f64).collect()).unwrap_or_default();
    CarVisual { head, tail, pipes, smoke_local, ratios, final_drive: engine_f("final_drive"), wheel_radius: engine_f("wheel_radius"), redline_rpm: engine_f("redline_rpm") }
}

fn ghost_lamps(game: &Game, vis: &CarVisual, brake: f32, dents: &physics::dents::Dents, wear: &mut LampWear, now_s: f64) -> render::Lamps {
    let shown = wear.show((&vis.head, &vis.tail), dents, &LampBreaking::from_config(&game.config), now_s);
    let levels = game::car_visual::lamp_levels(game.headlight_amount(), brake, game.config.f64("lamp_tail_running") as f32);
    render::Lamps { head: shown.head, tail: shown.tail, head_level: levels.head, tail_level: levels.tail, look: render::LampLook::from_config(&game.config) }
}

fn snowy(game: &Game) -> bool {
    game.config.f64("deep_snow_depth_m") > 0.0
}

fn wheel_ice(game: &Game, x: f32, z: f32, road: f32) -> f32 {
    let c = &game.config;
    engine_sim::surface::ice_weight(snowy(game), road, x as f64, z as f64, c.f64("ice_noise_freq_per_m"), c.f64("ice_noise_cutoff")) as f32
}

fn ghost_wheel_inputs(game: &Game, basis: Mat3, origin: Vec3, mounts: &[render::car::WheelMount], speed: f32) -> Vec<render::emitters::WheelIn> {
    let fwd = (-basis.z_axis).normalize_or_zero();
    let vel = fwd * speed;
    mounts
        .iter()
        .map(|m| {
            let pos = origin + basis * Vec3::from(m.hub);
            let radius = m.radius.max(0.05) as f64;
            let surf = game.surface.as_ref().map_or(level::SurfaceMix::GRAVEL, |s| s.surface_at(pos.x as f64, pos.z as f64));
            render::emitters::WheelIn {
                contact: true,
                radius,
                pos,
                vel,
                forward: fwd,
                omega: speed as f64 / radius,
                grip_usage: 0.0,
                long_grip_usage: 0.0,
                force_n: 0.0,
                driven: false,
                front: m.front,
                road_weight: surf.road,
                tarmac_weight: surf.tarmac,
                ice_weight: wheel_ice(game, pos.x, pos.z, surf.road),
                snowy: snowy(game),
            }
        })
        .collect()
}

fn game_effect_inputs(game: &Game) -> (Vec<render::emitters::WheelIn>, render::emitters::CarIn) {
    let car = &game.car;
    let (v, dt) = (&car.vehicle, &car.drivetrain);
    let g = |p: gdcompat::Vec3| Vec3::new(p.x, p.y, p.z);
    let radius = game.fitted.f64("wheel_radius");
    let r = radius as f32;
    let xf = v.transform;
    let wheels = (0..v.wheels.len())
        .map(|i| {
            let c = &dt.contacts[i];
            let mut pos = xf.xform(v.wheels[i].position);
            if v.wheels[i].in_contact {
                pos.y = v.wheels[i].contact_point.y + r;
            }
            let cp = gdcompat::Vec3::new(pos.x, pos.y - r, pos.z);
            let vel = v.linear_velocity + v.angular_velocity.cross(cp - xf.origin);
            let surf = game.surface.as_ref().map_or(level::SurfaceMix::GRAVEL, |s| s.surface_at(pos.x as f64, pos.z as f64));
            render::emitters::WheelIn {
                contact: c.live,
                radius,
                pos: g(pos),
                vel: g(vel),
                forward: g(c.fwd),
                omega: dt.wheel_omega(i),
                grip_usage: dt.wheel_grip_usage(i),
                long_grip_usage: dt.wheel_long_grip_usage(i),
                force_n: dt.wheel_force_n(i),
                driven: dt.is_wheel_driven(i),
                front: dt.specs[i].use_as_steering,
                road_weight: surf.road,
                tarmac_weight: surf.tarmac,
                ice_weight: wheel_ice(game, pos.x as f32, pos.z as f32, surf.road),
                snowy: snowy(game),
            }
        })
        .collect();
    let e = &dt.engine;
    let basis = glam::Mat3::from_cols(g(xf.basis.column(0)), g(xf.basis.column(1)), g(xf.basis.column(2)));
    (wheels, render::emitters::CarIn { basis, origin: g(xf.origin), vel: g(v.linear_velocity), misfires: e.misfire_count, limiter_cuts: e.limiter_cut_count, nitrous: e.nitrous_delivering })
}

fn ground(b: &LevelBake, x: f32, z: f32) -> f32 {
    b.height(x as f64, z as f64) as f32
}

type Chunks = HashMap<(u8, [i64; 2]), terrain::Chunk>;

fn chunks_near(chunks: &Chunks, at: [f64; 2], reach: f64) -> Vec<&terrain::Chunk> {
    let overlaps = |c: &terrain::Chunk| (0..2).all(|k| at[k] + reach >= c.job.origin[k] as f64 && at[k] - reach < c.job.origin[k] as f64 + c.job.size_m);
    let mut near: Vec<_> = chunks.values().filter(|c| c.job.level as u8 <= 2 && overlaps(c)).collect();
    near.sort_by_key(|c| c.job.level as u8);
    near
}

fn drawn_height(near: Option<&[&terrain::Chunk]>, bake: &LevelBake, x: f32, z: f32) -> f32 {
    let at = [x as f64, z as f64];
    let under = |c: &&&terrain::Chunk| (0..2).all(|k| (0.0..c.job.size_m).contains(&(at[k] - c.job.origin[k] as f64)));
    match near.and_then(|n| n.iter().find(under)) {
        Some(c) => c.drawn_height(TUNED.snow_depth_m, at[0], at[1]) as f32,
        None => ground(bake, x, z),
    }
}

fn yaw_rows(angle: f32, at: [f32; 3]) -> [[f32; 4]; 3] {
    let (s, c) = angle.sin_cos();
    [[c, 0.0, s, at[0]], [0.0, 1.0, 0.0, at[1]], [-s, 0.0, c, at[2]]]
}

fn translation(at: [f32; 3]) -> [[f32; 4]; 3] {
    yaw_rows(0.0, at)
}

fn building_rows(head: &Value, bake: &LevelBake) -> Option<[[f32; 4]; 3]> {
    let f = |k: &str| head[k].as_f64().unwrap_or(0.0) as f32;
    let h = |x: f32, z: f32| ground(bake, x, z);
    match head["kind"].as_str().unwrap_or("") {
        "shop" => Some(yaw_rows(f("yaw"), [f("x"), h(f("x"), f("z")), f("z")])),
        "farm" | "plot" => Some(yaw_rows(0.0, [f("x"), h(f("x"), f("z")), f("z")])),
        "spectator" => None,
        _ => {
            let (rot, half_l, half_w) = (f("rot"), f("L") / 2.0, f("W") / 2.0);
            let (s, c) = rot.sin_cos();
            let mut ground = f32::INFINITY;
            for (kx, kz) in [(0.0, 0.0), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                let (ox, oz) = (kx * half_l, kz * half_w);
                ground = ground.min(h(f("x") + ox * c - oz * s, f("z") + ox * s + oz * c));
            }
            Some(yaw_rows(-rot, [f("x"), ground - 0.1, f("z")]))
        }
    }
}

struct Layout {
    levels: BTreeMap<i64, usize>,
    vertex_counts: Vec<usize>,
    terrain_ids: Vec<u32>,
    mesh_ids: Vec<u32>,
    tufts: HashMap<(String, bool), usize>,
    card: usize,
    buildings: Vec<(usize, [[f32; 4]; 3])>,
    lines: [usize; 2],
    active: Vec<(usize, [[f32; 4]; 3])>,
    active_from: Vec<game::world::LinePose>,
    line_rev: u64,
    spheres: BTreeMap<usize, (Vec3, f32)>,
}

impl Layout {
    fn places(&self) -> Vec<(usize, [f32; 3], f32)> {
        let place = |&(mesh, rows): &(usize, [[f32; 4]; 3])| {
            let (c, radius) = self.spheres[&mesh];
            let at = rows.map(|r| r[0] * c.x + r[1] * c.y + r[2] * c.z + r[3]);
            (mesh, at, radius)
        };
        self.buildings.iter().chain(&self.active).map(place).collect()
    }

    fn sync_lines(&mut self, renderer: &mut Renderer, bake: &LevelBake, poses: &[game::world::LinePose]) -> bool {
        if self.active_from == poses {
            return false;
        }
        self.active = self.lines.iter().zip(poses).map(|(&mesh, p)| {
            show_line(renderer, bake, mesh, p);
            (mesh, yaw_rows(p.yaw as f32, [p.x as f32, p.y as f32, p.z as f32]))
        }).collect();
        self.active_from = poses.to_vec();
        self.line_rev += 1;
        true
    }
}

fn show_line(renderer: &mut Renderer, bake: &LevelBake, mesh: usize, pose: &game::world::LinePose) {
    let height = |x: f64, z: f64| ground(bake, x as f32, z as f32) as f64;
    let m = game::world::dress_line(pose, &height).mesh;
    let local = game::world::line_ground(pose, &height);
    let b = Building { head: Value::Null, p: m.pos, n: m.nrm, uv: m.uv, c: m.col };
    let m = building_mesh_on(&b, &|x, z| local(x as f64, z as f64) as f32);
    let full = m.vertices.len() as u32;
    let mut vertices = m.vertices.clone();
    let coarse: Vec<(f32, u32, u32)> = m.coarse.iter().map(|(e, ids)| {
        let from = vertices.len() as u32;
        vertices.extend(ids.iter().map(|&i| m.vertices[i as usize]));
        (*e, from, ids.len() as u32)
    }).collect();
    renderer.rewrite_mesh(mesh, &vertices, full, &coarse);
}

fn line_slot() -> MeshSource {
    let most = game::world::line_seeds().iter().map(|&s| models::start_lines::build(s as u32, &models::start_lines::Options { width: models::start_lines::WIDTH, len: models::start_lines::LEN, ..Default::default() }).mesh.pos.len() / 3).max().unwrap_or(0);
    let n = most * (1 + props::PART_ERRORS_M.len());
    let mut vertices = vec![Vertex::default(); n];
    let (half_w, half_l) = (15.0, models::start_lines::LEN as f32 / 2.0 + 2.0);
    vertices[0].pos = [-half_w, -10.0, -half_l];
    vertices[1].pos = [half_w, 10.0, half_l];
    let coarse = props::PART_ERRORS_M.iter().map(|&e| (e, Vec::new())).collect();
    MeshSource { vertices, lods: vec![(0..n as u32).collect()], pipe: Pipe::Prop, coarse }
}

fn plot_building(plot: &Value, seed: u32, bake: &LevelBake) -> Option<Building> {
    let crop = plot["crop"].as_str().unwrap_or(models::crops::CROPS[0]);
    let pts: Vec<(f64, f64)> = plot["pts"].as_array()?.iter().filter_map(|q| Some((q["x"].as_f64()?, q["z"].as_f64()?))).collect();
    let n = pts.len() as f64;
    let (cx, cz) = (pts.iter().map(|q| q.0).sum::<f64>() / n, pts.iter().map(|q| q.1).sum::<f64>() / n);
    let height = |x: f64, z: f64| ground(bake, x as f32, z as f32) as f64;
    let mid = height(cx, cz);
    let (m, lods) = models::crops::build_with_lods(crop, seed, &pts, plot["rows"].as_f64().unwrap_or(0.0), &|x, z| height(cx + x, cz + z) - mid)?;
    Some(Building { head: json!({ "kind": "plot", "x": cx, "z": cz, "lods": lods }), p: m.pos, n: m.nrm, uv: m.uv, c: m.col })
}

fn placed_buildings(buildings: &[Building], plots: &Value, bake: &LevelBake) -> Result<Vec<(MeshSource, [[f32; 4]; 3])>, String> {
    let plots = plots.as_array().into_iter().flatten().enumerate().map(|(i, p)| plot_building(p, i as u32 + 1, bake).ok_or("bad crop plot")).collect::<Result<Vec<_>, _>>()?;
    Ok(buildings.iter().chain(&plots).filter_map(|b| building_rows(&b.head, bake).map(|rows| (building_mesh(b), rows))).collect())
}

const TERRAIN_SLOTS: [u32; 4] = [210, 85, 309, 90];

fn ground_n(level: usize) -> usize {
    let s = terrain::Settings::default();
    [s.near_tile_m / s.near_stride_m, s.chunk_m / s.mid_stride_m, s.chunk_m / s.far_stride_m, s.horizon_blocks() as f64][level] as usize + 1
}

fn assemble(inp: &mut Inputs) -> Result<(Assets, Layout), String> {
    let mut a = Assets::default();
    let mut levels = BTreeMap::new();
    for (level, slots) in TERRAIN_SLOTS.into_iter().enumerate() {
        let (n, level) = (ground_n(level), level as i64);
        let count = (n * n + terrain::perimeter(n).len()) as u32;
        levels.insert(level, a.terrain.len());
        a.terrain.push(TerrainLevel { vertex_count: count, vertex_bytes: count * render::TERRAIN_VERTEX_BYTES, indices: terrain::indices_for(n).into_iter().map(|i| i as u32).collect(), slots });
    }
    let mut tufts = HashMap::new();
    for (key, m) in tuft_meshes(&inp.cover_kinds) {
        tufts.insert(key, a.meshes.len());
        a.meshes.push(m);
    }
    a.meshes.push(star_card());
    let card = a.meshes.len() - 1;
    let mut placed = Vec::new();
    for (mesh, rows) in placed_buildings(&inp.buildings, &inp.plots, &inp.bake)? {
        placed.push((a.meshes.len(), rows));
        a.meshes.push(mesh);
    }
    let lines = [0, 1].map(|_| {
        a.meshes.push(line_slot());
        a.meshes.len() - 1
    });

    let frame = Texture::rgba8("road frame", inp.bake.frame_n, inp.bake.frame_n, inp.bake.frame.clone());
    let mut textures = std::mem::take(&mut inp.textures);
    let atlas = textures.pop().ok_or("no atlas")?;
    textures.push(frame);
    textures.push(atlas);
    textures.push(inp.ground_ao.clone());
    let (sheets, scales) = padded_sheets(&inp.sheets, &inp.season_layers[0]);
    a.material = Material {
        params: params::table(&Look {
            frame_size_m: inp.bake.size as f32,
            frame_n: inp.bake.frame_n as f32,
            tree_draw_m: TUNED.tree_draw_m,
            tree_fade_m: TUNED.tree_fade_m,
            fog_end_m: TUNED.fog_end_m,
            fog_curve: TUNED.fog_curve,
            trees: tree_looks(&inp.tree_layers, &inp.season_layers[0], &scales),
        }),
        slots: [Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6)],
        layers: sheets,
    };
    a.textures = textures;
    let vertex_counts = a.terrain.iter().map(|t| t.vertex_count as usize).collect();
    let spheres = placed.iter().map(|p| p.0).chain(lines).map(|m| {
        let (lo, hi) = a.meshes[m].vertices.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(v.pos.into()), hi.max(v.pos.into())));
        (m, ((lo + hi) / 2.0, (hi - lo).length() / 2.0))
    }).collect();
    a.instance_limits = placed.iter().map(|p| p.0).chain(lines).map(|m| (m, 1)).collect();
    Ok((a, Layout { spheres, levels, vertex_counts, terrain_ids: Vec::new(), mesh_ids: Vec::new(), tufts, card, buildings: placed, lines, active: Vec::new(), active_from: Vec::new(), line_rev: 0 }))
}

fn camera_at(f: &[f32], aspect: f32, batches: u32) -> (Camera, [f32; 3]) {
    let col = |i: usize, w: f32| Vec3::new(f[i], f[i + 1], f[i + 2]).extend(w);
    let eye = Vec3::new(f[9], f[10], f[11]);
    let view = Mat4::from_cols(col(0, 0.0), col(3, 0.0), col(6, 0.0), col(9, 1.0)).inverse();
    let vp = Mat4::perspective_rh(f[12].to_radians(), aspect, f[14], f[13]) * view;
    let (r0, r1, r2, r3) = (vp.row(0), vp.row(1), vp.row(2), vp.row(3));
    let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2].map(|p| (p / p.truncate().length()).to_array());
    let cam = Camera { planes, pos_radius: [eye.x, eye.y, eye.z, CULL_SLACK_M], view_proj: vp.to_cols_array_2d(), info: [0, batches, 0, 0] };
    (cam, eye.to_array())
}

fn rear_camera(pose: &[f32; 12], half_length: f32, cfg: &render::mirror::Config, clip: [f32; 2], batches: u32) -> Camera {
    let (up, rear) = (Vec3::new(pose[3], pose[4], pose[5]), Vec3::new(pose[6], pose[7], pose[8]));
    let origin = Vec3::new(pose[9], pose[10], pose[11]);
    let (up, rear) = (up.normalize_or_zero(), rear.normalize_or_zero());
    let eye = origin + up * cfg.eye_height_m + rear * (half_length + cfg.eye_back_m);
    let pitch = cfg.pitch_down_deg.to_radians();
    let dir = (rear * pitch.cos() - up * pitch.sin()).normalize();
    let view = Mat4::look_at_rh(eye, eye + dir, up);
    let vp = Mat4::perspective_rh(cfg.fov_deg.to_radians(), cfg.aspect, clip[1], clip[0]) * view;
    let (r0, r1, r2, r3) = (vp.row(0), vp.row(1), vp.row(2), vp.row(3));
    let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2].map(|p| (p / p.truncate().length()).to_array());
    Camera { planes, pos_radius: [eye.x, eye.y, eye.z, CULL_SLACK_M], view_proj: vp.to_cols_array_2d(), info: [0, batches, 0, 0] }
}

fn car_footprint(car: &CarSource) -> [f32; 2] {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for v in car.parts.iter().flat_map(|p| p.vertices.iter()) {
        lo = [lo[0].min(v.pos[0]), lo[1].min(v.pos[2])];
        hi = [hi[0].max(v.pos[0]), hi[1].max(v.pos[2])];
    }
    [(hi[0] - lo[0]).max(0.0), (hi[1] - lo[1]).max(0.0)]
}

pub struct World {
    pub renderer: Renderer,
    pub alpha: f32,
    smooth: crate::smooth::Smooth,
    pub size: (u32, u32),
    inp: Inputs,
    layout: Layout,
    live: Live,
    params: Vec<[f32; 4]>,
    footprint: [f32; 2],
    pub cam: Option<String>,
    pub eye: Option<[f32; 15]>,
    pub eye_seated: bool,
    pub frozen: Option<crate::state::Frozen>,
    last_camera: [f32; 15],
    wheels: Vec<([f32; 3], f32, f32)>,
    game_fx: Option<(i64, [f32; 12])>,
    fx_swaps: u32,
    ghost_body: game::world_systems::run::ghost::GhostBody,
    ghost_clock: f64,
    ghost_mounts: Vec<render::car::WheelMount>,
    pace_visual: Option<(String, CarVisual)>,
    player_visuals: HashMap<String, (String, CarVisual)>,
    player_mounts: HashMap<String, Vec<render::car::WheelMount>>,
    pace_limiter: i64,
    pace_fx: Option<render::effects::OtherCar>,
    player_fx: Vec<render::effects::OtherCar>,
    player_spin: std::collections::HashMap<String, (f64, f32)>,
    shown_dents: Option<physics::dents::Dents>,
    lamp_wear: LampWear,
    lamp_swaps: u32,
    player_lamp_wear: HashMap<String, LampWear>,
    shown_player_dents: std::collections::HashMap<String, physics::dents::Dents>,
    felled_rev: u32,
    snow: bool,
    cover_rev: u32,
    cover_cell: [i64; 2],
    cover_tiles: usize,
    game_terrain: Keys,
    pub clip: [f32; 2],
    row: i64,
    road_trees: RoadTrees,
    trees: usize,
}

fn render_size(path: &CameraPath) -> (u32, u32) {
    let height = path.config["render_height"].as_f64().unwrap_or(RENDER_HEIGHT);
    ((height * 16.0 / 9.0 / path.horizontal_stretch.max(0.01)).round() as u32, height as u32)
}

impl World {
    fn show_season(&mut self, snow: bool) {
        let picked = &self.inp.season_layers[snow as usize];
        let (sheets, scales) = padded_sheets(&self.inp.sheets, picked);
        for (layer, sheet) in sheets.iter().enumerate() {
            self.renderer.set_tree_sheet(layer as u32, sheet);
        }
        for (dst, (tint, scale)) in self.params.iter_mut().skip(params::TREE_TINTS).zip(tree_looks(&self.inp.tree_layers, picked, &scales)) {
            *dst = [tint[0], tint[1], tint[2], scale];
        }
    }

    pub fn new(gpu: &Gpu, mut inp: Inputs, width: u32, height: u32) -> Result<World, String> {
        let (width, height) = if width == 0 || height == 0 { render_size(&inp.path) } else { (width, height) };
        let (assets, mut layout) = assemble(&mut inp)?;
        let renderer = Renderer::with_config(&gpu.device, &gpu.queue, &assets, Config { width, height, gl: gpu.gl, ..Config::default() })?;
        layout.terrain_ids = (0..assets.terrain.len()).map(|l| renderer.batches.terrain_id(l)).collect();
        layout.mesh_ids = (0..assets.meshes.len()).map(|m| renderer.batches.mesh_id(m)).collect();
        let mut renderer = renderer;
        renderer.set_sky(&inp.sky)?;
        renderer.set_night_sky(&inp.night_sky)?;
        renderer.set_props(&inp.props)?;
        renderer.set_places(layout.places());
        renderer.set_car(&inp.car)?;
        renderer.set_cockpit()?;
        let vr = &inp.path.config["virtual_resolution"];
        let virtual_resolution = [vr[0].as_f64().unwrap_or(480.0) as f32, vr[1].as_f64().unwrap_or(360.0) as f32];
        renderer.set_post(virtual_resolution, &Grade::default());
        let footprint = car_footprint(&inp.car);
        let wheels = render::effects::wheel_layout(&inp.car);
        renderer.set_effects();
        let live = Live::new(renderer.instance_capacity());
        let path = &inp.path.camera;
        let clip = [path.get(13).copied().unwrap_or(0.1), path.get(14).copied().unwrap_or(4000.0)];
        Ok(World { renderer, alpha: 1.0, smooth: Default::default(), size: (width, height), inp, layout, live, params: assets.material.params, footprint, cam: None, eye: None, eye_seated: false, frozen: None, last_camera: [0.0; 15], wheels, game_fx: None, fx_swaps: 0, ghost_body: Default::default(), ghost_clock: 0.0, ghost_mounts: Vec::new(), pace_visual: None, player_visuals: Default::default(), player_mounts: Default::default(), pace_limiter: 0, pace_fx: None, player_fx: Vec::new(), player_spin: Default::default(), shown_dents: None, lamp_wear: Default::default(), lamp_swaps: 0, player_lamp_wear: Default::default(), shown_player_dents: Default::default(), felled_rev: 0, snow: false, cover_rev: u32::MAX, cover_cell: [i64::MIN; 2], cover_tiles: 0, game_terrain: Keys::default(), clip, row: -2, road_trees: RoadTrees::default(), trees: 0 })
    }

    pub fn set_car_source(&mut self, car: CarSource) -> Result<(), String> {
        self.renderer.set_car(&car)?;
        self.shown_dents = None;
        self.footprint = car_footprint(&car);
        self.wheels = render::effects::wheel_layout(&car);
        self.inp.car = car;
        Ok(())
    }

    pub fn yard(&self) -> &[game::yard::YardCar] {
        &self.inp.yard
    }

    pub fn ticks(&self) -> usize {
        self.inp.path.ticks as usize
    }

    pub fn hz(&self) -> f64 {
        self.inp.path.hz as f64
    }

    pub fn logical_size(&self) -> (u32, u32) {
        render_size(&self.inp.path)
    }

    pub fn fit_window(&mut self, window: (u32, u32)) {
        let path = &self.inp.path;
        let height = path.config["render_height"].as_f64().unwrap_or(RENDER_HEIGHT);
        let size = render::post::logical_size(window, path.horizontal_stretch as f32, height as f32);
        self.size = size;
        self.renderer.resize(size);
    }

    pub fn dropped(&self) -> u32 {
        self.live.dropped
    }

    pub fn scenery_counts(&self) -> (usize, usize) {
        (self.trees, self.cover_tiles)
    }

    fn tree_row(&self, at: [f32; 3], indexed: Option<&level::Bake>) -> i64 {
        let b = &self.inp.bake;
        if b.vis_row_count() == 0 {
            return -1;
        }
        if let Some(lb) = indexed {
            return self.row_of(lb.nearest_sample(at[0] as f64, at[2] as f64));
        }
        let d = |i: usize| (b.sx[i] - at[0]).powi(2) + (b.sz[i] - at[2]).powi(2);
        let nearest = (0..b.sx.len()).min_by(|&x, &y| d(x).total_cmp(&d(y))).unwrap_or(0);
        self.row_of(nearest)
    }

    fn row_of(&self, n: usize) -> i64 {
        let b = &self.inp.bake;
        let every = b.vis_every.max(1) as usize;
        let start = n / every * every;
        let row = (n / every) as i64;
        if b.sc.get(start) != b.sc.get(n) && (row + 1) < b.vis_row_count() {
            return row + 1;
        }
        row
    }
}

fn tuft_of(layout: &Layout, layer: &str, far: bool) -> Option<usize> {
    layout.tufts.get(&(layer.to_string(), far)).copied()
}

#[derive(Default)]
struct RoadTrees {
    row: Option<i64>,
    ids: Vec<i32>,
}

impl RoadTrees {
    fn seen_from(&mut self, bake: &LevelBake, row: i64) -> &[i32] {
        if self.row != Some(row) {
            self.ids = bake.decoded_row(row);
            self.row = Some(row);
        }
        &self.ids
    }
}

fn drawn_trees(bake: &LevelBake, from_road: &[i32], eye: [f32; 2]) -> Vec<i32> {
    let mut trees = from_road.to_vec();
    for id in bake.trees_near(eye[0], eye[1], TREES_ALWAYS_DRAWN_M) {
        if from_road.binary_search(&id).is_err() {
            trees.push(id);
        }
    }
    trees
}

fn wanted(inp: &Inputs, layout: &Layout, from_road: &[i32], ground: Option<&Keys>, game: &Game, eye: [f32; 2], size: usize) -> (Keys, usize) {
    let mut keys = Keys::with_capacity_and_hasher(size, Default::default());
    keys.extend(ground.into_iter().flatten());
    game_cover_keys(layout, &game.cover, eye, &mut keys);
    let trees = drawn_trees(&inp.bake, from_road, eye);
    keys.extend(trees.iter().map(|&id| match game.felled.is_fallen(id as u32) {
        true => TREE | (game.felled.rev() as u64 & 0xFFFF) << 24 | id as u64,
        false => TREE | id as u64,
    }));
    for i in 0..layout.buildings.len() {
        keys.insert(BUILDING | i as u64);
    }
    (keys, trees.len())
}

const GAME_COVER: u64 = COVER | 1 << 59;
const TILE_BIAS: i64 = 2048;

fn game_cover_key(t: [i64; 2], li: usize, k: usize) -> u64 {
    GAME_COVER | ((t[0] + TILE_BIAS) as u64 & 0xFFF) << 44 | ((t[1] + TILE_BIAS) as u64 & 0xFFF) << 32 | (li as u64 & 0xFF) << 24 | k as u64
}

fn game_cover_at(cover: &game::cover::Cover, at: u64) -> Option<(&game::cover::Layer, usize)> {
    let t = [(at >> 44 & 0xFFF) as i64 - TILE_BIAS, (at >> 32 & 0xFFF) as i64 - TILE_BIAS];
    Some((cover.tiles.get(&t)?.get((at >> 24 & 0xFF) as usize)?, (at & 0xFF_FFFF) as usize))
}

fn game_cover_keys(layout: &Layout, cover: &game::cover::Cover, eye: [f32; 2], keys: &mut Keys) {
    for (&t, layers) in &cover.tiles {
        for (li, layer) in layers.iter().enumerate() {
            if tuft_of(layout, &layer.key, layer.far).is_none() {
                continue;
            }
            let reach = (TUNED.cover_reach_m[layer.far as usize] as f64 + COVER_CULL_SLACK_M).powi(2);
            for (k, at) in layer.data.chunks_exact(12).enumerate() {
                let (dx, dz) = (at[3] as f64 - eye[0] as f64, at[11] as f64 - eye[1] as f64);
                if dx * dx + dz * dz <= reach {
                    keys.insert(game_cover_key(t, li, k));
                }
            }
        }
    }
}

fn want(inp: &Inputs, layout: &Layout, chunks: Option<&HashMap<(u8, [i64; 2]), terrain::Chunk>>, felled: &game::trees::Felled, cover: &game::cover::Cover, ground: Option<&terrain::Terrain>, cuts: &Cuts, key: u64) -> Want {
    let bake = &inp.bake;
    let at = key & !KIND_MASK;
    let mesh = |m: usize| layout.mesh_ids[m];
    let rows12 = |f: &[f32]| [[f[0], f[1], f[2], f[3]], [f[4], f[5], f[6], f[7]], [f[8], f[9], f[10], f[11]]];
    let inst = |rows, mesh_id, draw_distance, custom| Instance { rows, mesh_id, draw_distance, lod_range: 0.0, custom };
    match key & KIND_MASK {
        TERRAIN => chunks.and_then(|c| game_terrain(layout, c, cuts.get(&key), at)).unwrap_or_else(|| Want { instance: bytemuck::Zeroable::zeroed(), terrain: None }),
        COVER => {
            let (layer, k) = game_cover_at(cover, at & !(1 << 59)).expect("a cover key outlived its tile");
            let m = tuft_of(layout, &layer.key, layer.far).unwrap_or(0);
            let far = layer.far as usize;
            let at = &layer.data[k * 12..k * 12 + 12];
            let snow = ground.map_or(0.0, |t| t.snow_at(at[3] as f64, at[11] as f64));
            Want { instance: inst(rows12(at), mesh(m), TUNED.cover_reach_m[far], far as f32 + snow as f32 * 0.25), terrain: None }
        }
        TREE => {
            let id = (at & 0xFF_FFFF) as usize;
            let mut rows = rows12(&bake.tree_xf[id * 12..id * 12 + 12]);
            if let Some(t) = felled.pose(id as u32) {
                rows = std::array::from_fn(|i| [t.basis.rows[i][0], t.basis.rows[i][1], t.basis.rows[i][2], [t.origin.x, t.origin.y, t.origin.z][i]]);
            }
            let snow = ground.is_some_and(|t| t.snow()) as usize;
            let kind = bake.tree_kind[id] as usize;
            let layer = inp.tree_layer_of[snow].get(kind).copied().unwrap_or(0.0);
            Want { instance: inst(rows, mesh(layout.card), TUNED.tree_draw_m, layer), terrain: None }
        }
        LINE => {
            let (m, rows) = layout.active[(at & 0xFFFF) as usize];
            Want { instance: inst(rows, mesh(m), TUNED.tree_draw_m, 0.0), terrain: None }
        }
        _ => {
            let (m, rows) = layout.buildings[at as usize];
            Want { instance: inst(rows, mesh(m), TUNED.tree_draw_m, 0.0), terrain: None }
        }
    }
}

const COORD_BIAS: i64 = 1 << 19;

fn ground_key(level: u8, coord: [i64; 2], tag: i64) -> u64 {
    TERRAIN | (level as u64) << 56 | ((tag & 0xFFFF) as u64) << 40 | ((coord[0] + COORD_BIAS) as u64 & 0xFFFFF) << 20 | ((coord[1] + COORD_BIAS) as u64 & 0xFFFFF)
}

fn ground_of(at: u64) -> (u8, [i64; 2]) {
    let c = |shift: u32| (at >> shift & 0xFFFFF) as i64 - COORD_BIAS;
    ((at >> 56 & 0x3) as u8, [c(20), c(0)])
}

fn ground_tag(at: u64) -> i64 {
    (at >> 40 & 0xFFFF) as i64
}

const TILES_PER_CHUNK: usize = (CHUNK_M / NEAR_TILE_M) as usize;
const ALL_TILES: i64 = (1 << (TILES_PER_CHUNK * TILES_PER_CHUNK)) - 1;

fn ground_keys(chunks: &HashMap<(u8, [i64; 2]), terrain::Chunk>, horizon_cut: &BTreeMap<[i64; 2], Vec<u8>>, holes: &BTreeMap<[i64; 2], i64>, layout: &Layout, cuts: &mut Cuts) -> Keys {
    let covered = |level: u8, coord: &[i64; 2]| if level == 1 || level == 2 { holes.get(coord).copied().unwrap_or(0) } else { 0 };
    chunks
        .iter()
        .filter(|((level, coord), _)| layout.levels.contains_key(&(*level as i64)) && !(*level == 2 && chunks.contains_key(&(1, *coord))) && covered(*level, coord) != ALL_TILES)
        .map(|((level, coord), c)| {
            if *level != 3 {
                return ground_key(*level, *coord, if *level == 0 { c.stitch } else { covered(*level, coord) });
            }
            let cut = horizon_cut.get(coord).cloned().unwrap_or_default();
            let key = ground_key(3, *coord, cut_tag(&cut) as i64);
            cuts.insert(key, cut);
            key
        })
        .collect()
}

type Cuts = HashMap<u64, Vec<u8>, foldhash::fast::FixedState>;

fn cut_tag(cut: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    cut.hash(&mut h);
    if cut.is_empty() { 0 } else { h.finish() & 0xFFFF }
}

fn horizon_cells() -> usize {
    terrain::Settings::default().horizon_blocks() as usize
}

fn sunk_vertices(cut: Option<&Vec<u8>>) -> Vec<bool> {
    let Some(cut) = cut.filter(|c| !c.is_empty()) else { return Vec::new() };
    let h = horizon_cells();
    let n = h + 1;
    let cell = |x: i64, z: i64| x < 0 || z < 0 || x >= h as i64 || z >= h as i64 || cut[z as usize * h + x as usize] == 1;
    (0..n * n).map(|i| { let (x, z) = ((i % n) as i64, (i / n) as i64); cell(x - 1, z - 1) && cell(x, z - 1) && cell(x - 1, z) && cell(x, z) }).collect()
}

fn terrain_reach(level: i64) -> f32 {
    if level == 3 { HORIZON_REACH_M } else { 0.0 }
}

fn sink(sunk: &[bool], i: usize) -> f32 {
    if sunk.get(i).copied().unwrap_or(false) { HORIZON_SINK_M } else { 0.0 }
}

fn covered_vertices(mask: i64, n: usize, cells_per_tile: usize) -> Vec<bool> {
    if mask == 0 {
        return Vec::new();
    }
    let cell = |x: i64, z: i64| {
        let last = n as i64 - 2;
        x < 0 || z < 0 || x > last || z > last || terrain::covered(mask, x as usize, z as usize, cells_per_tile, TILES_PER_CHUNK)
    };
    let mut out: Vec<bool> = (0..n * n).map(|i| { let (x, z) = ((i % n) as i64, (i / n) as i64); cell(x - 1, z - 1) && cell(x, z - 1) && cell(x - 1, z) && cell(x, z) }).collect();
    let skirts: Vec<bool> = terrain::perimeter(n).iter().map(|&v| out[v as usize]).collect();
    out.extend(skirts);
    out
}

fn game_terrain(layout: &Layout, chunks: &HashMap<(u8, [i64; 2]), terrain::Chunk>, cut: Option<&Vec<u8>>, at: u64) -> Option<Want> {
    let (level, coord) = ground_of(at);
    let c = chunks.get(&(level, coord))?;
    let n = (CHUNK_M as f64 / c.job.stride).round() as usize + 1;
    let (sunk, collapse) = if level == 1 || level == 2 { (covered_vertices(ground_tag(at), n, (NEAR_TILE_M as f64 / c.job.stride).round() as usize), true) } else { (sunk_vertices(cut), false) };
    let l = *layout.levels.get(&(level as i64))?;
    let a = &c.arrays;
    if a.verts.len() != layout.vertex_counts[l] {
        return None;
    }
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for v in &a.verts {
        lo = [lo[0].min(v[0]), lo[1].min(v[2])];
        hi = [hi[0].max(v[0]), hi[1].max(v[2])];
    }
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let mut out: Vec<[f32; 4]> = Vec::with_capacity(a.verts.len() * 3);
    let floor = a.verts.iter().map(|v| v[1]).fold(f32::MAX, f32::min) - HORIZON_SINK_M;
    for i in 0..a.verts.len() {
        let (v, uv, uv2) = (a.verts[i], a.uvs[i], a.uv2s[i]);
        if collapse && sunk.get(i).copied().unwrap_or(false) {
            out.push([0.0, floor, 0.0, uv[0]]);
        } else {
            out.push([v[0] - mid[0], v[1] - sink(&sunk, i), v[2] - mid[1], uv[0]]);
        }
        out.push(a.colors[i]);
        out.push([uv[1], uv2[0], uv2[1], 0.0]);
    }
    let rows = translation([c.job.origin[0] + mid[0], -TERRAIN_DROP_M[level as usize], c.job.origin[1] + mid[1]]);
    let instance = Instance { rows, mesh_id: layout.terrain_ids[l], draw_distance: 1.0e6, lod_range: terrain_reach(level as i64), custom: 0.0 };
    Some(Want { instance, terrain: Some((l, bytemuck::cast_slice(&out).to_vec())) })
}

fn car_cam(pose: &[f32; 12], mode: &str) -> [f32; 12] {
    let (x, z) = (Vec3::new(pose[0], pose[1], pose[2]), Vec3::new(pose[6], pose[7], pose[8]));
    let target = Vec3::new(pose[9], pose[10], pose[11]) + Vec3::Y * 0.5;
    let dir = match mode {
        "side" => x,
        "front" => -z,
        "rear" => z,
        _ => (x - z).normalize(),
    };
    let eye = target + dir * 5.5 + Vec3::Y * 1.0;
    let back = (eye - target).normalize();
    let right = Vec3::Y.cross(back).normalize();
    let up = back.cross(right);
    [right.x, right.y, right.z, up.x, up.y, up.z, back.x, back.y, back.z, eye.x, eye.y, eye.z]
}

fn game_pose(t: &gdcompat::Transform3D) -> [f32; 12] {
    let (x, y, z) = (t.basis.column(0), t.basis.column(1), t.basis.column(2));
    [x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z, t.origin.x, t.origin.y, t.origin.z]
}

impl World {
    pub fn set_signs(&mut self, font: &ui::FontMetrics, signs: &[render::Sign]) {
        self.renderer.set_signs(font, signs);
    }

    pub fn set_beam(&mut self, foot: Option<[f32; 3]>) {
        self.renderer.set_beam(foot);
    }

    pub fn set_racing_line(&mut self, chevrons: &[render::props::Chevron]) {
        self.renderer.set_racing_line(chevrons);
    }

    pub fn set_tape(&mut self, tapes: &[[[f32; 3]; 2]], coins: &[[f32; 3]], seconds: f32) {
        self.renderer.set_tape(tapes, coins, seconds);
    }

    pub fn set_arrow(&mut self, rows: Option<[f32; 12]>) {
        self.renderer.set_arrow(rows);
    }

    pub fn draw_game(&mut self, game: &Game, seconds: f32, enc: &mut wgpu::CommandEncoder) {
        let Some(view) = game.view() else { return };
        let (b, o) = (&view.transform.basis, view.transform.origin);
        let mut f = [b.column(0).x, b.column(0).y, b.column(0).z, b.column(1).x, b.column(1).y, b.column(1).z, b.column(2).x, b.column(2).y, b.column(2).z, o.x, o.y, o.z, view.fov, self.clip[0], self.clip[1]];
        if let Some(eye) = self.eye {
            f = eye;
        } else if let Some(mode) = &self.cam {
            f[..12].copy_from_slice(&car_cam(&game_pose(&game.car.vehicle.transform), mode));
        }
        let car_raw = game_pose(&game.car.vehicle.transform);
        self.smooth.push(game.tick_no as u64, car_raw, std::array::from_fn(|i| f[i]), game.car.steering as f32);
        let blend = self.alpha < 1.0 && self.eye.is_none() && self.cam.is_none();
        let view12 = if blend { self.smooth.view(self.alpha) } else { std::array::from_fn(|i| f[i]) };
        f[..12].copy_from_slice(&view12);
        self.last_camera = f;
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        let (cam, eye) = camera_at(&f, aspect, self.renderer.batch_count());
        let row = self.tree_row(eye, game.streamer.as_ref().map(|s| &*s.terrain.bake));
        let cell = [(eye[0] / COVER_CELL_M).floor() as i64, (eye[2] / COVER_CELL_M).floor() as i64];
        let mut cuts = Cuts::default();
        let ground = game.streamer.as_ref().map(|s| ground_keys(&s.chunks, &s.horizon_cut, &s.holes, &self.layout, &mut cuts));
        let mut changes = Vec::new();
        let snow = game.world_snow();
        if snow != self.snow {
            self.snow = snow;
            self.show_season(snow);
            self.live.restock();
            self.row = -2;
        }
        let lines_changed = self.layout.sync_lines(&mut self.renderer, &self.inp.bake, game.level.as_ref().map_or(&[], |l| &l.active[..]));
        if lines_changed {
            self.renderer.set_places(self.layout.places());
        }
        if lines_changed || row != self.row || ground.as_ref().is_some_and(|g| *g != self.game_terrain) || game.felled.rev() != self.felled_rev || game.cover.rev() != self.cover_rev || cell != self.cover_cell {
            (self.felled_rev, self.cover_rev, self.cover_cell, self.cover_tiles) = (game.felled.rev(), game.cover.rev(), cell, game.cover.tiles.len());
            let mut keys;
            let from_road = self.road_trees.seen_from(&self.inp.bake, row);
            (keys, self.trees) = wanted(&self.inp, &self.layout, from_road, ground.as_ref(), game, [eye[0], eye[2]], self.live.len());
            keys.extend((0..self.layout.active.len() as u64).map(|i| LINE | self.layout.line_rev << 16 | i));
            changes = self.live.retarget(&keys);
            self.row = row;
            self.game_terrain = ground.unwrap_or_default();
        }
        let (inp, layout) = (&self.inp, &self.layout);
        let chunks = game.streamer.as_ref().map(|s| &s.chunks);
        let ground_terrain = game.streamer.as_ref().map(|s| &*s.terrain);
        changes.extend(self.live.fill(&mut self.renderer, &mut |k| want(inp, layout, chunks, &game.felled, &game.cover, ground_terrain, &cuts, k), LIVE_PER_FRAME));
        let pose = if blend { self.smooth.car(self.alpha) } else { car_raw };
        let chunks = game.streamer.as_ref().map(|s| &s.chunks);
        self.set_car_pose(pose, chunks);
        self.pose_wheels(game);
        self.show_dents(game);
        if let Some(car) = self.renderer.car_mut() {
            self.smooth.set_wheels(car.wheels.iter().map(|w| [w.hub[0], w.hub[1], w.hub[2], w.steer, w.lean, w.spin]).collect());
            if blend {
                for (w, b) in car.wheels.iter_mut().zip(self.smooth.wheels(self.alpha)) {
                    (w.hub, w.steer, w.lean, w.spin) = ([b[0], b[1], b[2]], b[3], b[4], b[5]);
                }
            }
        }
        self.set_lamps(game);
        self.pose_ghost(game);
        self.pose_players(game);
        self.run_game_effects(game);
        if let Some(rows) = live_crowd(game) {
            self.renderer.set_crowd(&rows);
        }
        self.renderer.set_stock_hidden(&game.systems.yard.hidden());
        if let Some(frozen) = &self.frozen {
            self.renderer.set_crowd(&frozen.crowd);
            self.renderer.set_stock_hidden(&frozen.yard_hidden);
        }
        let cockpit = game.in_cockpit() && (self.eye.is_none() || self.eye_seated) && self.cam.is_none();
        if let Some(car) = self.renderer.car_mut() {
            car.body_hidden = game.debug_overlay != game::DebugOverlay::Off || cockpit;
            car.wheels_hidden = cockpit;
        }
        let shapes = (game.debug_overlay != game::DebugOverlay::Off).then(|| {
            let mut lines = game::debug_draw::arrows(&game.car);
            let mut triangles = Vec::new();
            if let (game::DebugOverlay::ReadoutsAndTiles, Some(streamer)) = (game.debug_overlay, &game.streamer) {
                triangles = game::debug_draw::tile_fills(&game.car, streamer);
                lines.extend(game::debug_draw::tile_borders(&game.car, streamer));
            }
            triangles.extend(game::debug_draw::hull(&game.car));
            (triangles, lines)
        });
        self.renderer.set_debug(shapes.as_ref().map(|(t, l)| (&t[..], &l[..])));
        self.apply_weather(game);
        let steering = if blend { self.smooth.steering(self.alpha) } else { game.car.steering as f32 };
        self.pose_cockpit(game, view12, steering, cockpit);
        params::set_time(&mut self.params, self.frozen.as_ref().map_or(seconds, |f| f.seconds));
        self.renderer.set_params(&self.params);
        let mirror_cfg = render::mirror::Config::from_config(&game.config);
        let mirror = (game::hud::live::mirror_shown(game) && self.eye.is_none() && self.cam.is_none())
            .then(|| rear_camera(&pose, game.half_length, &mirror_cfg, self.clip, self.renderer.batch_count()));
        self.renderer.set_mirror(mirror, mirror_cfg);
        self.renderer.frame(&cam, &changes, enc);
    }

    pub fn capture(&self, game: &Game, seconds: f32) -> Value {
        let wheels: Vec<[f32; 6]> = self.renderer.car().map_or_else(Vec::new, |c| c.wheels.iter().map(|w| [w.hub[0], w.hub[1], w.hub[2], w.steer, w.spin, w.lean]).collect());
        let crowd = live_crowd(game).unwrap_or_default();
        let felled: Vec<(u32, [f32; 12])> = game.felled.poses().map(|(id, t)| (id, crate::state::xf_to_list(t))).collect();
        serde_json::json!({
            "car": game::fitting::car_id(game),
            "model": game::fitting::drawn_car(game),
            "dents": game.car.damage.dents.to_flat(),
            "car_pose": crate::state::xf_to_list(&game.car.vehicle.transform),
            "wheels": wheels,
            "camera": self.last_camera,
            "tick": game.tick_no,
            "seconds": seconds,
            "weather": game.systems.shown,
            "brake": game.car.brake_lamp,
            "crowd": crowd,
            "yard_hidden": game.systems.yard.hidden(),
            "felled": felled,
        })
    }

    pub fn aim_at_crowd(&mut self, game: &mut Game, spec: &str) -> Result<(), String> {
        let v: Vec<f32> = number_list("--eye", spec)?;
        if v.len() < 4 {
            return Err("--eye wants ex,ez,tx,tz[,h,fov[,ty]]".into());
        }
        let ground = |game: &Game, x: f32, z: f32| game.streamer.as_ref().map_or(0.0, |s| s.terrain.bake.height(x as f64, z as f64) as f32);
        let eye = Vec3::new(v[0], ground(game, v[0], v[1]) + v.get(4).copied().unwrap_or(2.0), v[1]);
        let target = Vec3::new(v[2], v.get(6).copied().unwrap_or(eye.y - 1.0), v[3]);
        let z = (eye - target).normalize();
        let x = Vec3::Y.cross(z).normalize();
        let mut f = [0.0; 15];
        f[..9].copy_from_slice(&[x, z.cross(x), z].map(|c| c.to_array()).concat());
        f[9..12].copy_from_slice(&eye.to_array());
        f[12] = v.get(5).copied().unwrap_or(66.0);
        f[13] = self.clip[0];
        f[14] = self.clip[1];
        self.eye = Some(f);
        if v.len() > 6 {
            return Ok(());
        }
        let parked = eye + (eye - target).with_y(0.0).normalize_or_zero() * 30.0;
        let at = gdcompat::Vec3::new(parked.x, ground(game, parked.x, parked.z) + 1.0, parked.z);
        game.replay = None;
        game.pose_feed = false;
        game.car.reset_to(&mut game.world, gdcompat::Transform3D { origin: at, ..gdcompat::Transform3D::IDENTITY });
        for _ in 0..180 {
            game.tick(&game::TickInput::default());
        }
        let pose = game::spectators::CarPose::of(&game.car);
        let streamer = game.streamer.as_ref().ok_or("no streamer")?;
        if let Some(s) = game.spectators.as_mut() {
            s.restart(&pose, &game.config, &streamer.terrain.bake, &mut game.world);
        }
        Ok(())
    }

    fn set_lamps(&mut self, game: &Game) {
        let levels = game.lamp_levels();
        let width = self.footprint[0];
        let dents = &game.car.damage.dents;
        if std::mem::replace(&mut self.lamp_swaps, game.car_swaps) != game.car_swaps {
            self.lamp_wear = Default::default();
        }
        let shown = self.lamp_wear.show((&game.lamps.0, &game.lamps.1), dents, &LampBreaking::from_config(&game.config), game.tick_no as f64 / 60.0);
        let Some(car) = self.renderer.car_mut() else { return };
        car.lamps = render::Lamps {
            head: shown.head,
            tail: shown.tail,
            head_level: levels.head,
            tail_level: levels.tail,
            look: render::LampLook::from_config(&game.config),
        };
        car.width = width;
        car.cone = render::Cone::new(&game.config, &car.pose, width, game.headlight_amount()).map(|c| render::Cone { sides: shown.beam_sides, ..c });
    }

    fn show_dents(&mut self, game: &Game) {
        let dents = &game.car.damage.dents;
        let same = self.shown_dents.as_ref().map_or(!dents.any(), |shown| shown == dents);
        if same {
            return;
        }
        let hardpoints: Vec<[f32; 3]> = game.car.vehicle.params.iter().map(|p| physics::vehicle::arr(p.hardpoint)).collect();
        let hubs: Vec<[f32; 3]> = self.inp.car.wheels.iter().map(|m| m.hub).collect();
        let moved = |w: Option<usize>| w.and_then(|w| physics::damage::WHEEL_NAMES.iter().position(|n| *n == game.car.vehicle.params[w].name)).map_or(Vec3::ZERO, |i| physics::vehicle::arr(game.car.damage.mounts[i].moved).into());
        let wheels: Vec<_> = self.inp.car.wheels.iter().copied().zip(match_wheels(&hubs, &hardpoints).into_iter().map(moved)).collect();
        let push = |p: Vec3| dent_at(dents, p);
        self.renderer.set_car_dents(&wheels, dents.any().then_some(&push as &dyn Fn(Vec3) -> Vec3));
        self.shown_dents = Some(dents.clone());
    }

    fn pose_wheels(&mut self, game: &Game) {
        let poses = game::car_visual::wheel_poses(&game.car, game.config.f64("hidden_bump_travel"));
        let hardpoints: Vec<[f32; 3]> = game.car.vehicle.params.iter().map(|p| [p.hardpoint.x, p.hardpoint.y, p.hardpoint.z]).collect();
        let frozen = self.frozen.as_ref();
        let Some(car) = self.renderer.car_mut() else { return };
        if let Some(frozen) = frozen {
            for (pose, w) in car.wheels.iter_mut().zip(&frozen.wheels) {
                (pose.hub, pose.steer, pose.spin, pose.lean) = *w;
            }
            return;
        }
        let mounts: Vec<[f32; 3]> = self.inp.car.wheels.iter().map(|m| m.hub).collect();
        for (pose, w) in car.wheels.iter_mut().zip(match_wheels(&mounts, &hardpoints)) {
            if let Some(p) = w.and_then(|w| poses.get(w)) {
                (pose.hub, pose.steer, pose.spin, pose.lean) = (p.hub, p.steer, p.spin, p.lean);
            }
        }
    }

    fn apply_weather(&mut self, game: &Game) {
        let look = game.weather_look();
        params::set_weather(&mut self.params, look.fog, look.fog_end, look.light, look.sway, &game.config);
        self.renderer.set_sky_look(look.night_sky, [look.fog[0], look.fog[1], look.fog[2], look.sky_affect]);
        if let Some(car) = self.renderer.car_mut() {
            car.light.world = [look.light; 3];
        }
        let id = game.systems.shown.as_str();
        if let Some(fx) = self.renderer.effects_mut() {
            if fx.fx.weather_id != id {
                fx.fx.weather_id = id.to_string();
                fx.fx.set_weather(weather_particles(game, id));
            }
        }
    }

    fn run_game_effects(&mut self, game: &Game) {
        let tick = game.tick_no;
        let fresh = std::mem::replace(&mut self.fx_swaps, game.car_swaps) != game.car_swaps;
        let active: Vec<String> = self.pace_fx.iter().chain(self.player_fx.iter()).map(|c| c.id.clone()).collect();
        if let Some(fx) = self.renderer.effects_mut() {
            fx.fx.retain_others(&active);
        }
        match self.game_fx.replace((tick, [0.0; 12])).filter(|_| !fresh) {
            Some((t0, _)) if tick > t0 && tick - t0 <= 8 => {
                let (wheels, car) = game_effect_inputs(game);
                let mut others: Vec<render::effects::OtherCar> = self.pace_fx.iter().cloned().collect();
                others.extend(self.player_fx.iter().cloned());
                if let Some(fx) = self.renderer.effects_mut() {
                    fx.fx.pipes = game::car_visual::dented_pipes(&game.exhaust, &game.car.damage.dents).into_iter().map(Vec4::from).collect();
                    fx.fx.smoke_local = Vec3::from(game.smoke_local);
                    let wet = game.weather_is_wet();
                    let dt = (tick - t0) as f64 / 60.0;
                    fx.fx.tick(dt, &wheels, &car, wet);
                    fx.fx.tick_others(dt, &others, wet);
                }
            }
            Some((t0, _)) if tick == t0 => {}
            _ => {
                if let Some(fx) = self.renderer.effects_mut() {
                    fx.fx = render::Effects::with(render::emitters::Params::from_config(&game.fitted), game.config.i64("track_seed"));
                }
            }
        }
    }

    fn pose_cockpit(&mut self, game: &Game, eye: [f32; 12], steering: f32, shown: bool) {
        let light = self.renderer.car().map(|c| c.light).unwrap_or_default();
        let Some(c) = self.renderer.cockpit_mut() else { return };
        c.visible = shown;
        if !shown {
            return;
        }
        c.pose = eye;
        c.light = light;
        c.wheels[0] = render::cockpit::wheel_pose(steering, game.config.f64("cockpit_steer_ratio") as f32);
    }

    fn pace_visual_for(&mut self, game: &Game, model: &str) -> CarVisual {
        match &self.pace_visual {
            Some((m, v)) if m == model => v.clone(),
            _ => {
                let v = car_visual(game, model);
                self.pace_visual = Some((model.to_string(), v.clone()));
                v
            }
        }
    }

    fn player_visual_for(&mut self, game: &Game, id: &str, model: &str) -> CarVisual {
        match self.player_visuals.get(id) {
            Some((m, v)) if m == model => v.clone(),
            _ => {
                let v = car_visual(game, model);
                self.player_visuals.insert(id.to_string(), (model.to_string(), v.clone()));
                v
            }
        }
    }

    fn pose_ghost(&mut self, game: &Game) {
        use game::world_systems::run::game::{ghost_car, ghost_motion, ghost_tune};
        let light = self.renderer.car().map(|c| c.light).unwrap_or_default();
        let now = ghost_motion(game);
        let Some((clock, motion)) = now else {
            if let Some(ghost) = self.renderer.ghost_mut() {
                ghost.visible = false;
            }
            self.pace_fx = None;
            return;
        };
        let mut dt = clock - self.ghost_clock;
        if !(0.0..0.5).contains(&dt) {
            (self.ghost_body, dt) = (Default::default(), 0.0);
        }
        self.ghost_clock = clock;
        let (min_y, radius) = (self.renderer.ghost_mut().map_or(0.0, |g| g.min_y), self.ghost_mounts.first().map_or(0.3, |m| m.radius));
        let hubs: Vec<[f32; 3]> = self.ghost_mounts.iter().map(|m| m.hub).collect();
        let drawn = self.ghost_body.step(dt as f32, motion, &hubs, radius, |x, z| game.ground_height(x as f64, z as f64) as f32, ghost_tune(game));
        let model = ghost_car(game).unwrap_or("");
        let vis = self.pace_visual_for(game, model);
        let brake = (-motion.accel * 0.2).clamp(0.0, 1.0);
        let lamps = ghost_lamps(game, &vis, brake, &Default::default(), &mut Default::default(), clock);
        let mut pose = drawn.pose;
        pose[10] -= min_y;
        if let Some(ghost) = self.renderer.ghost_mut() {
            ghost.visible = true;
            ghost.pose = pose;
            ghost.light = light;
            ghost.lamps = lamps;
            for ((w, m), lift) in ghost.wheels.iter_mut().zip(&self.ghost_mounts).zip(drawn.lift) {
                w.hub = [m.hub[0], m.hub[1] + lift, m.hub[2]];
                w.steer = if m.front { drawn.steer } else { 0.0 };
                w.spin = drawn.spin;
            }
        }
        let basis = Mat3::from_cols(Vec3::new(pose[0], pose[1], pose[2]), Vec3::new(pose[3], pose[4], pose[5]), Vec3::new(pose[6], pose[7], pose[8]));
        let origin = Vec3::new(pose[9], pose[10], pose[11]);
        let mut limiter = self.pace_limiter;
        if !vis.ratios.is_empty() && vis.redline_rpm > 0.0 {
            let (gear, rpm) = render::emitters::gear_rpm(motion.speed as f64, &vis.ratios, vis.final_drive, vis.wheel_radius.max(1e-4), vis.redline_rpm);
            if gear + 1 == vis.ratios.len() && rpm >= vis.redline_rpm * 0.995 {
                limiter += 1;
            }
        }
        self.pace_limiter = limiter;
        let wheels = ghost_wheel_inputs(game, basis, origin, &self.ghost_mounts, motion.speed);
        let car = render::emitters::CarIn { basis, origin, vel: -basis.z_axis * motion.speed, misfires: 0, limiter_cuts: limiter, nitrous: false };
        self.pace_fx = Some(render::effects::OtherCar {
            id: "pace".into(),
            wheels,
            car,
            pipes: vis.pipes.iter().map(|p| Vec4::from(*p)).collect(),
            smoke_local: Vec3::from(vis.smoke_local),
        });
    }

    pub fn pose_players(&mut self, game: &Game) {
        let now = platform::now_ms() / 1000.0;
        let light = self.renderer.car().map(|c| c.light).unwrap_or_default();
        let ids = self.renderer.player_ids();
        self.player_fx.clear();
        self.player_visuals.retain(|id, _| ids.iter().any(|i| i == id));
        for id in ids {
            let pose = game.systems.remote.get(&id).and_then(|t| t.at(now));
            let Some(p) = pose else {
                if let Some(car) = self.renderer.player_ghost_mut(&id) {
                    car.visible = false;
                }
                self.player_spin.remove(&id);
                continue;
            };
            let model = p.car.split('+').next().unwrap_or(&p.car).to_string();
            let vis = self.player_visual_for(game, &id, &model);
            let dents = &game.systems.remote[&id].dents;
            let lamps = ghost_lamps(game, &vis, p.brake, dents, self.player_lamp_wear.entry(id.clone()).or_default(), now);
            let mounts = self.player_mounts.get(&id).cloned().unwrap_or_default();
            let bent: Vec<_> = mounts.iter().map(|m| bend_wheel(dents, m, &game.car.dcfg)).collect();
            if self.shown_player_dents.get(&id).map_or(dents.any(), |shown| shown != dents) {
                let wheels: Vec<_> = mounts.iter().copied().zip(bent.iter().map(|(_, m)| physics::vehicle::arr(m.moved).into())).collect();
                let push = |p: Vec3| dent_at(dents, p);
                self.renderer.set_player_dents(&id, &wheels, dents.any().then_some(&push as &dyn Fn(Vec3) -> Vec3));
                self.shown_player_dents.insert(id.clone(), dents.clone());
            }
            let r = Mat3::from_quat(Quat::from_xyzw(p.rot[0], p.rot[1], p.rot[2], p.rot[3]).normalize());
            let (x, y, z) = (r.x_axis, r.y_axis, r.z_axis);
            if let Some(car) = self.renderer.player_ghost_mut(&id) {
                car.visible = true;
                car.pose = [x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z, p.pos[0], p.pos[1], p.pos[2]];
                car.light = light;
                car.lamps = lamps;
                let spin = self.player_spin.entry(id.clone()).or_insert((now, 0.0));
                let radius = mounts.first().map_or(0.3, |m| m.radius).max(0.1);
                let dt = (now - spin.0).clamp(0.0, 0.5) as f32;
                *spin = (now, (spin.1 - p.speed * dt / radius) % std::f32::consts::TAU);
                for ((w, m), (toe, mount)) in car.wheels.iter_mut().zip(&mounts).zip(&bent) {
                    w.hub = (Vec3::from(m.hub) + Vec3::from(physics::vehicle::arr(mount.moved))).to_array();
                    w.steer = if m.front { p.steer } else { 0.0 } + *toe as f32;
                    w.lean = -mount.lean();
                    w.spin = spin.1;
                }
            }
            let basis = Mat3::from_cols(x, y, z);
            let origin = Vec3::from(p.pos);
            let wheels = ghost_wheel_inputs(game, basis, origin, &mounts, p.speed);
            let car = render::emitters::CarIn { basis, origin, vel: -basis.z_axis * p.speed, misfires: p.misfires, limiter_cuts: p.limiter_cuts, nitrous: p.nitrous };
            self.player_fx.push(render::effects::OtherCar {
                id: id.clone(),
                wheels,
                car,
                pipes: game::car_visual::dented_pipes(&vis.pipes, dents).into_iter().map(Vec4::from).collect(),
                smoke_local: Vec3::from(vis.smoke_local),
            });
        }
    }

    pub fn set_player_ghost_source(&mut self, id: &str, car: Option<&CarSource>) -> Result<(), String> {
        self.shown_player_dents.remove(id);
        self.player_lamp_wear.remove(id);
        match car {
            Some(c) => {
                self.player_mounts.insert(id.to_string(), c.wheels.clone());
            }
            None => {
                self.player_mounts.remove(id);
                self.player_visuals.remove(id);
            }
        }
        self.renderer.set_player_ghost(id, car, GHOST_ALPHA)
    }

    pub fn show_own_car_as_player(&mut self, id: &str) -> Result<(), String> {
        self.player_mounts.insert(id.to_string(), self.inp.car.wheels.clone());
        self.renderer.set_player_ghost(id, Some(&self.inp.car), GHOST_ALPHA)
    }

    pub fn player_ghost_ids(&self) -> Vec<String> {
        self.renderer.player_ids()
    }

    pub fn set_ghost_source(&mut self, car: Option<&CarSource>) -> Result<(), String> {
        self.ghost_mounts = car.map(|c| c.wheels.clone()).unwrap_or_default();
        self.ghost_body = Default::default();
        self.pace_fx = None;
        self.renderer.set_ghost(car, GHOST_ALPHA)
    }

    fn set_car_pose(&mut self, pose: [f32; 12], chunks: Option<&Chunks>) {
        let near = chunks.map(|c| chunks_near(c, [pose[9] as f64, pose[11] as f64], CAR_REACH_M));
        let shadow = Shadow::drape(&pose, self.footprint, TUNED.shadow_soft_m, TUNED.shadow_alpha, TUNED.shadow_fade_m, |x, z| drawn_height(near.as_deref(), &self.inp.bake, x, z));
        if let Some(car) = self.renderer.car_mut() {
            car.pose = pose;
            car.shadow = shadow;
        }
    }

    pub fn settle_game(&mut self, gpu: &Gpu, game: &Game) {
        for _ in 0..10_000 {
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            self.draw_game(game, 0.0, &mut enc);
            gpu.queue.submit([enc.finish()]);
            if self.renderer.pending() == 0 && self.live.backlog() == 0 {
                break;
            }
        }
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.draw_game(game, 0.0, &mut enc);
        gpu.queue.submit([enc.finish()]);
    }

    pub async fn breakdown(&self, t_s: f64) -> Value {
        let counts = self.renderer.read_counts().await;
        draws_by_owner(&self.renderer.batches.list, &counts, t_s)
    }
}

fn draws_by_owner(batches: &[render::batches::Batch], visible: &[u32], t_s: f64) -> Value {
    let mut by_owner = BTreeMap::<String, u64>::new();
    for (batch, _) in batches.iter().zip(visible).filter(|(_, n)| **n > 0) {
        let name = match batch.kind {
            render::batches::Kind::Terrain(l) => format!("Terrain.{l}"),
            render::batches::Kind::Mesh => format!("{:?}", batch.pipe),
        };
        *by_owner.entry(name).or_default() += 1;
    }
    json!({ "draws": by_owner.values().sum::<u64>(), "t_s": t_s, "by_owner": by_owner })
}

pub struct Options {
    pub fixed: bool,
    pub ticks: usize,
}

pub fn device_info(gpu: &Gpu, web: bool) -> Value {
    json!({ "os": if web { "web" } else { std::env::consts::OS }, "model": gpu.adapter_name, "web": web, "gl": gpu.gl })
}

fn dent_at(dents: &physics::dents::Dents, p: Vec3) -> Vec3 {
    physics::vehicle::arr(dents.sample(gdcompat::Vec3::new(p.x, p.y, p.z))).into()
}

fn bend_wheel(dents: &physics::dents::Dents, m: &render::car::WheelMount, cfg: &physics::damage::DamageConfig) -> (f64, physics::dents::Mount) {
    let hub = physics::dents::Hub { at: gdcompat::Vec3::new(m.hub[0], m.hub[1], m.hub[2]), radius: m.radius };
    dents.bend(hub, cfg.damage_wheel_toe_max as f32, cfg.damage_wheel_move_max_m as f32)
}

fn match_wheels(mounts: &[[f32; 3]], hardpoints: &[[f32; 3]]) -> Vec<Option<usize>> {
    let mut taken = vec![false; hardpoints.len()];
    mounts
        .iter()
        .map(|m| {
            let dist = |h: &[f32; 3]| (h[0] - m[0]).powi(2) + (h[2] - m[2]).powi(2);
            let best = (0..hardpoints.len()).filter(|&i| !taken[i]).min_by(|&a, &b| dist(&hardpoints[a]).total_cmp(&dist(&hardpoints[b])))?;
            taken[best] = true;
            Some(best)
        })
        .collect()
}

pub fn number_list<T: std::str::FromStr>(option: &str, list: &str) -> Result<Vec<T>, String> {
    list.split(',').map(|n| n.trim().parse().map_err(|_| format!("{option}: \"{n}\" is not a valid number"))).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_mistyped_number_in_a_list_is_an_error_and_does_not_shift_the_rest() {
        assert_eq!(number_list::<f32>("--eye", "10, 20,-30.5"), Ok(vec![10.0, 20.0, -30.5]));
        let err = number_list::<f32>("--eye", "10,2o,30,40,5").unwrap_err();
        assert!(err.contains("--eye") && err.contains("2o"), "{err}");
        assert!(number_list::<usize>("--game-shot", "").is_err());
    }

    #[test]
    fn the_breakdown_counts_draw_calls_not_the_instances_in_them() {
        use render::batches::{Batch, Kind};
        let batch = |kind, pipe| Batch { kind, pipe, first_index: 0, index_count: 3, base_vertex: 0 };
        let batches = [batch(Kind::Mesh, Pipe::Tree), batch(Kind::Mesh, Pipe::Tree), batch(Kind::Mesh, Pipe::Cover), batch(Kind::Terrain(2), Pipe::Terrain)];
        let got = draws_by_owner(&batches, &[4000, 250, 0, 9], 1.5);
        assert_eq!(got, json!({ "draws": 3, "t_s": 1.5, "by_owner": { "Tree": 2, "Terrain.2": 1 } }));
    }

    #[test]
    fn a_crop_plot_takes_only_the_room_its_own_crop_needs() {
        let bake = LevelBake { size: 100.0, step: 100.0, n: 2, heights: vec![0; 8], ..Default::default() };
        let plot = |crop: &str| json!({ "crop": crop, "rows": 0, "pts": [{ "x": 10, "z": 5 }, { "x": 30, "z": 5 }, { "x": 30, "z": 25 }, { "x": 10, "z": 25 }] });
        let placed = placed_buildings(&[], &json!([plot("Empty"), plot("Maize")]), &bake).unwrap();
        let [(bare, at), (grown, _)] = &placed[..] else { panic!("two plots, two meshes") };
        assert!(bare.vertices.len() * 2 < grown.vertices.len(), "bare soil holds no room for plants: {} {}", bare.vertices.len(), grown.vertices.len());
        assert!(!grown.coarse.is_empty() && grown.coarse.iter().all(|(_, ids)| !ids.is_empty()));
        assert_eq!([at[0][3], at[2][3]], [20.0, 15.0]);
        assert!(placed_buildings(&[], &json!([plot("Turnips")]), &bake).is_err());
    }

    #[test]
    fn a_tree_beside_the_camera_is_drawn_even_if_the_road_never_sees_it() {
        let mut bake = LevelBake { size: 1000.0, tree_tile_n: 10, vis_every: 1, vis_add_start: vec![0, 1], vis_add: vec![0], vis_rem_start: vec![0, 0], ..Default::default() };
        for [x, z] in [[-450.0f32, -450.0], [450.0, 450.0]] {
            bake.tree_xf.extend([1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, z]);
        }
        bake.tree_tile_first = std::iter::once(0).chain(std::iter::repeat_n(1, 99)).chain([2]).collect();
        assert_eq!(drawn_trees(&bake, &bake.decoded_row(0), [0.0, 0.0]), [0], "only what the road sees");
        assert_eq!(drawn_trees(&bake, &bake.decoded_row(0), [440.0, 450.0]), [0, 1], "the hidden tree beside the camera too");
        assert_eq!(drawn_trees(&bake, &bake.decoded_row(0), [-440.0, -450.0]), [0], "a tree in both lists once");
    }

    #[test]
    fn the_trees_seen_from_the_road_are_decoded_again_only_on_a_new_row() {
        let two_rows = LevelBake { vis_add: vec![4, 9], vis_add_start: vec![0, 1, 2], vis_rem_start: vec![0, 0, 0], ..Default::default() };
        let mut road = RoadTrees::default();
        assert_eq!(road.seen_from(&two_rows, 0), [4]);
        assert_eq!(road.seen_from(&LevelBake::default(), 0), [4], "the same row is kept, not decoded");
        assert_eq!(road.seen_from(&two_rows, 1), [4, 9]);
        assert!(road.seen_from(&two_rows, -1).is_empty(), "off the road's rows");
    }

    #[test]
    fn ground_keys_round_trip_level_coord_and_a_16_bit_tag() {
        let k = ground_key(2, [-7, 12], 0xBEEF);
        assert_eq!(ground_of(k & !KIND_MASK), (2, [-7, 12]));
        assert_eq!(ground_tag(k & !KIND_MASK), 0xBEEF);
        assert_eq!(k & KIND_MASK, TERRAIN);
    }

    #[test]
    fn horizon_blocks_cut_at_different_cells_get_different_keys() {
        let cells = horizon_cells() * horizon_cells();
        let key = |cut: &[u8]| ground_key(3, [0, 0], cut_tag(cut) as i64);
        let mut keys: Vec<u64> = (0..cells).map(|i| key(&(0..cells).map(|c| (c == i) as u8).collect::<Vec<_>>())).collect();
        keys.push(key(&[]));
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), cells + 1);
    }

    #[test]
    fn only_vertices_wholly_inside_covered_tiles_collapse() {
        let (n, per) = (9, 2);
        assert!(covered_vertices(0, n, per).is_empty());
        let one = covered_vertices(1, n, per);
        assert_eq!(one.len(), n * n + terrain::perimeter(n).len());
        assert!(one[n + 1], "inside the covered tile");
        assert!(one[0], "the chunk corner: its outside cells count as covered");
        assert!(!one[2 * n + 2], "the tile's inner corner is shared with uncovered cells");
        assert!(!one[4 * n + 4]);
        let skirt_of_corner = n * n;
        assert!(one[skirt_of_corner], "a skirt follows its grid vertex");
    }

    #[test]
    fn every_car_with_a_wheel_texture_gets_it_on_all_its_wheels() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/neutral");
        let Some(scene) = assets::testing::repo_file("build/neutral/car.tscn.tapn") else { return };
        for car in &config::Catalogue::authored().cars {
            let text = |k: &str| car.get(k).and_then(config::Value::as_str);
            let (Some(id), Some(_)) = (text("id"), text("wheel_texture")) else { continue };
            let source = pollster::block_on(load_car(root, id, &scene)).unwrap();
            assert!(source.parts.iter().filter(|p| p.wheel).all(|p| p.texture.is_some()), "{id} has a bare wheel");
        }
    }

    #[test]
    fn a_car_wearing_its_aero_kit_has_one_more_part() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/neutral");
        let Some(scene) = assets::testing::repo_file("build/neutral/car.tscn.tapn") else { return };
        for car in &config::Catalogue::authored().cars {
            let id = car.get("id").and_then(config::Value::as_str).unwrap();
            let parts = |model: &str| pollster::block_on(load_car(root, model, &scene)).unwrap().parts.len();
            assert_eq!(parts(&format!("{id}+aero")), parts(id) + usize::from(!models::aero::kit(id).is_null()), "{id}");
        }
    }

    #[test]
    fn each_drawn_wheel_gets_its_own_physics_wheel_in_any_order() {
        let mounts = [[-0.8, 0.3, -1.3], [0.8, 0.3, -1.3], [-0.8, 0.3, 1.3], [0.8, 0.3, 1.3]];
        let hardpoints = [[0.85, 0.0, 1.25], [-0.85, 0.0, -1.25], [0.85, 0.0, -1.25], [-0.85, 0.0, 1.25]];
        assert_eq!(match_wheels(&mounts, &hardpoints), vec![Some(1), Some(2), Some(3), Some(0)]);
    }

    #[test]
    fn centred_or_duplicate_mounts_never_share_a_physics_wheel() {
        let hardpoints = [[-1.0, 0.0, -1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, 1.0]];
        let mounts = [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]];
        let mut got: Vec<usize> = match_wheels(&mounts, &hardpoints).into_iter().flatten().collect();
        got.sort();
        assert_eq!(got, vec![0, 1, 2, 3]);
        assert_eq!(match_wheels(&mounts, &hardpoints[..2]).iter().filter(|w| w.is_none()).count(), 2);
    }

    use super::*;

    #[test]
    fn every_catalogue_car_has_a_body_and_four_wheels_in_the_imported_car_scene() {
        let paths = Paths { assets: format!("{}/../../build/neutral", env!("CARGO_MANIFEST_DIR")), levels: String::new() };
        let Some(_) = assets::testing::or_skip(std::fs::metadata(format!("{}/{CAR_SCENE}", paths.assets))) else { return };
        for car in &config::Catalogue::authored().cars {
            let id = car.get("id").and_then(config::Value::as_str).unwrap();
            let source = pollster::block_on(load_car_source(&paths, id)).unwrap_or_else(|e| panic!("car {id}: {e}"));
            assert_eq!(source.wheels.len(), 4, "car {id}");
            assert!(source.parts.iter().any(|p| !p.wheel && !p.vertices.is_empty()), "car {id} has no body mesh");
            assert!(source.rig.is_some(), "car {id} has no visible suspension");
        }
    }

    #[test]
    fn horizon_sinks_only_inside_covered_cells() {
        let h = horizon_cells();
        let mut cut = vec![0u8; h * h];
        for (x, z) in [(5, 5), (6, 5), (5, 6), (6, 6)] {
            cut[z * h + x] = 1;
        }
        let sunk = sunk_vertices(Some(&cut));
        assert_eq!(sunk.iter().filter(|s| **s).count(), 1);
        assert!(sunk[6 * (h + 1) + 6]);
        assert!(sunk_vertices(None).is_empty());
    }

    #[test]
    fn sheets_pad_to_one_size_and_report_their_share() {
        let a = Texture::rgba8("a", 2, 2, vec![255; 16]);
        let b = Texture::rgba8("b", 4, 4, vec![255; 64]);
        let (out, scales) = padded_sheets(&[a, b], &[0, 1]);
        assert!(out.iter().all(|t| (0..SHEET_LEVELS).all(|n| (t[n].width, t[n].height) == (32 >> n, 32 >> n))));
        assert_eq!(scales, [2.0 / 32.0, 4.0 / 32.0]);
        assert_eq!(out[0][0].pixels[8..16], [0; 8]);
    }

    #[test]
    fn one_picked_sheet_is_still_padded_to_the_widest() {
        let a = Texture::rgba8("a", 2, 2, vec![255; 16]);
        let b = Texture::rgba8("b", 64, 4, vec![255; 1024]);
        let (out, scales) = padded_sheets(&[a, b], &[0]);
        assert_eq!((out.len(), out[0][0].width), (1, 64));
        assert_eq!(scales, [2.0 / 64.0]);
    }

    #[test]
    fn each_season_holds_only_its_own_tree_sheets() {
        let layers = ["birch.png", "snow_bowed_birch.png", "tree.png"].map(String::from);
        let kinds = [layers[0].clone(), layers[2].clone()];
        let (picked, layer_of) = season_sheets(&kinds, &layers);
        assert_eq!(picked, [vec![0, 2], vec![1, 2]]);
        assert_eq!(layer_of, [vec![0.0, 1.0], vec![0.0, 1.0]]);
    }

    #[test]
    fn shrunk_sheets_keep_their_coverage() {
        let px: Vec<u8> = (0..64 * 64).flat_map(|i| [9, 9, 9, if i % 2 == 0 { 255 } else { 0 }]).collect();
        let mut small = halved(&px, 32, 32);
        small.chunks_mut(4).enumerate().for_each(|(i, p)| p[3] = (i % 100) as u8);
        keep_coverage(&mut small, 0.5);
        let covered = small.chunks(4).filter(|p| p[3] == 255).count() as f32 / (32.0 * 32.0);
        assert!((covered - 0.5).abs() < 0.02, "{covered}");
        assert_eq!(small[0..3], [9, 9, 9]);
    }

    #[test]
    fn star_card_is_six_quads_across_the_sheet() {
        let m = star_card();
        assert_eq!(m.vertices.len(), STAR_CARDS * 6);
        assert!(m.vertices.iter().all(|v| (0.0..=1.0).contains(&v.u)));
    }

    #[test]
    fn identity_camera_looks_down_minus_z() {
        let f = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 60.0, 0.1, 100.0];
        let (cam, eye) = camera_at(&f, 1.0, 3);
        assert_eq!(eye, [0.0; 3]);
        let front = cam.planes.iter().map(|p| p[2] * -10.0 + p[3]).fold(f32::MAX, f32::min);
        assert!(front >= 0.0);
    }

    struct RoadEdge;

    impl engine_sim::surface::Surface for RoadEdge {
        fn surface_at(&self, _: f64, _: f64) -> level::SurfaceMix {
            level::SurfaceMix { road: 0.7, tarmac: 0.0 }
        }
    }

    #[test]
    fn wheel_effects_start_at_the_contact_point_of_the_fitted_tyre() {
        use physics::testing::{baseline_car, synthetic_setup, template};
        let mut gw = physics::world::GameWorld::new();
        let car = physics::car::Car::spawn(&mut gw, &synthetic_setup(&baseline_car(), &template()), [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut game = Game::new(gw, car);
        game.config.set_num("wheel_radius", 0.35).unwrap();
        game.fitted.set_num("wheel_radius", 0.25).unwrap();
        for w in &mut game.car.vehicle.wheels {
            w.in_contact = true;
            w.contact_point.y = 2.0;
        }
        for w in game_effect_inputs(&game).0 {
            assert_eq!(w.radius, 0.25);
            assert!((w.pos.y as f64 - w.radius - 2.0).abs() < 1e-6, "{w:?}");
        }
    }

    #[test]
    fn road_edge_dust_turns_white_when_snow_falls_and_brown_again_when_it_goes() {
        use physics::testing::{baseline_car, synthetic_setup, template};
        let mut gw = physics::world::GameWorld::new();
        gw.add_static(&physics::Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let car = physics::car::Car::spawn(&mut gw, &synthetic_setup(&baseline_car(), &template()), [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut game = Game::new(gw, car);
        game.surface = Some(Box::new(RoadEdge));
        let _ = game.config.set_num("ice_noise_cutoff", 2.0);
        let mut params = render::emitters::Params::from_config(&game.fitted);
        (params.dust_color, params.dust_snow_color, params.dust_jitter) = ([0.5, 0.25, 0.0, 1.0], [1.0; 4], 0.0);
        let mut dust = render::emitters::Dust::new(&params, 0);
        let mut colour = |snow: f64| {
            game.set_snow(snow);
            let (mut wheels, _) = game_effect_inputs(&game);
            for w in &mut wheels {
                (w.contact, w.vel) = (true, Vec3::new(0.0, 0.0, -20.0));
            }
            let born = dust.tick(&params, 0.5, &wheels);
            dust.pool.items[*born.last().expect("a moving wheel on the road raises dust")].color
        };
        let brown = Vec3::new(0.5, 0.25, 0.0);
        assert_eq!([colour(0.0), colour(1.0), colour(0.0)], [brown, Vec3::ONE, brown]);
    }
}

#[cfg(test)]
mod slot_tests {
    #[test]
    fn every_near_tile_the_planner_keeps_has_a_gpu_slot() {
        let s = terrain::Settings::default();
        let (tile, reach) = (s.near_tile_m, terrain::planner::NEAR_REACH_M + terrain::planner::NEAR_KEEP_MARGIN_M);
        let span = (reach / tile) as i64 + 2;
        for here in [[0.0, 0.0], [tile / 2.0, 0.0], [tile / 2.0, tile / 2.0], [7.0, 3.0]] {
            let gap = |t: i64, p: f64| (p - p.clamp(t as f64 * tile, (t + 1) as f64 * tile)).abs();
            let kept = (-span..span).flat_map(|x| (-span..span).map(move |z| (x, z))).filter(|&(x, z)| gap(x, here[0]).hypot(gap(z, here[1])) <= reach).count();
            assert!(kept <= super::TERRAIN_SLOTS[0] as usize, "{kept} tiles");
        }
    }
}
