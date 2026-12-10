//! The Godot-free viewer: loads the level's neutral files, and builds and updates what the renderer draws.

use crate::stream::{Keys, Live, Want};
use assets::bake::LevelBake;
use assets::buildings::{self, Building};
use assets::camera::{self, CameraPath};
use assets::scene::Scene;
use assets::texture::Texture;
use glam::{Mat4, Vec3};
use render::batches::SHEET_LEVELS;
use render::car::{CarSource, Shadow, WheelSpec};
use render::params::{self, Look};
use render::post::Grade;
use render::{props, PropsSource};
use render::{Assets, Camera, Config, Gpu, Instance, Material, MeshSource, Pipe, Renderer, TerrainLevel, Vertex};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use game::Game;

/// How see-through the stage's pace ghost is (0 invisible, 1 solid).
const GHOST_ALPHA: f32 = 0.35;
const SPECTATORS_SCENE: &str = "models/spectators/spectators.glb.tapn";
const LEVEL: &str = "hafren_5km";
const LOG_CLEAR_M: f32 = 7.0;
const NEAR_TILE_M: f32 = 24.0;
const CHUNK_M: f32 = 96.0;
const CULL_SLACK_M: f32 = 120.0;
const TREE_DRAW_M: f32 = 1500.0;
const TREE_FADE_M: f32 = 60.0;
const FOG_END_M: f32 = 1500.0;
const FOG_CURVE: f32 = 1.5;
const COVER_REACH_M: [f32; 2] = [120.0, 200.0];
const COVER_CELL_M: f32 = 8.0;
const COVER_CULL_SLACK_M: f64 = COVER_CELL_M as f64 * 1.5;
const BUILDING_BASE_DARK: f32 = 0.35;
const BUILDING_BASE_HEIGHT_M: f32 = 2.5;
const TERRAIN_DROP_M: [f32; 4] = [0.0, 0.4, 1.2, 4.0];
const HORIZON_CELLS: usize = 12;
const HORIZON_REACH_M: f32 = 820.0;
const HORIZON_SINK_M: f32 = 30.0;
const STAR_CARDS: usize = 6;
const GROUND_TEXTURES: [&str; 4] = ["textures/grass.jpg", "textures/gravel-forest.png", "textures/tarmac.png", "textures/snow-ground.jpg"];
const RENDER_HEIGHT: f64 = 720.0;

/// How many new instances a frame builds; a row crossing queues tens of thousands, spread over the next frames.
const LIVE_PER_FRAME: usize = 4000;
/// The scene's overcast noise sky (`tools/bake_sky.gd`), which the weather leaves in place unless it is a night stage.
const SKY: &str = "textures/sky_overcast.png";
const NIGHT_SKY: &str = "textures/sky-night.jpg";
const CAR_SCENE: &str = "car.tscn.tapn";
const SHADOW_ALPHA: f32 = 0.55;
const SHADOW_SOFT_M: f32 = 0.3;
const SHADOW_FADE_M: f32 = 6.0;
const CAR_REACH_M: f64 = 8.0;
const ATLAS: &str = "tools/levels/buildings_atlas.png";

const TERRAIN: u64 = 1 << 60;
const COVER: u64 = 2 << 60;
const TREE: u64 = 3 << 60;
const BUILDING: u64 = 4 << 60;
const LINE: u64 = 5 << 60;
const KIND_MASK: u64 = 0xF << 60;

/// Where the neutral files live: `assets` holds what tools/neutral_*.gd wrote, `levels` the level's bake files.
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

/// Everything read from disk (or the network on web), decoded but not yet on the GPU.
pub struct Inputs {
    bake: LevelBake,
    path: CameraPath,
    buildings: Vec<Building>,
    textures: Vec<Texture>,
    sheets: Vec<Texture>,
    /// The sheet paths `sheets` holds: the bake's tree kinds, then the other version (snowy or plain) of any that has one.
    tree_layers: Vec<String>,
    /// Per bake tree kind, its layer in `sheets` with the snow weather off (0) and on (1).
    tree_layer_of: [Vec<f32>; 2],
    sky: Texture,
    night_sky: Texture,
    car: CarSource,
    props: PropsSource,
    ground_ao: Texture,
    yard: Vec<game::yard::YardCar>,
    /// The level's `coverKinds`: ground-cover recipes by cover id, each a list of layers.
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

/// The 512 px tall sheet to draw; the Welsh species' originals are half that, so they have a second render.
fn sheet_source(kind: &str) -> String {
    match kind.strip_prefix("levels/trees/") {
        Some(name) => format!("tools/levels/trees/512/{name}"),
        None => tree_source(kind),
    }
}

pub async fn load(paths: &Paths) -> Result<Inputs, String> {
    load_car_as(paths, None).await
}

/// Just the drawn car `id`, for swapping into a running `World`.
pub async fn load_car_source(paths: &Paths, id: &str) -> Result<CarSource, String> {
    let scene = platform::load(&format!("{}/{CAR_SCENE}", paths.assets)).await?;
    load_car(&paths.assets, id, &scene).await
}

/// `load` drawing the car `car` (a catalogue id) instead of the one the camera path was recorded with.
pub async fn load_car_as(paths: &Paths, car: Option<&str>) -> Result<Inputs, String> {
    let (a, l) = (paths.assets.as_str(), paths.levels.as_str());
    let paths = [
        format!("{l}/{LEVEL}.bake.bin"),
        format!("{a}/{}", camera::FILE),
        format!("{l}/{LEVEL}.buildings.bin"),
        format!("{l}/{LEVEL}.json"),
        format!("{a}/{SPECTATORS_SCENE}"),
        format!("{a}/{CAR_SCENE}"),
        format!("{a}/{SKY}.tapn"),
        format!("{a}/{ATLAS}.tapn"),
    ]
    .into_iter()
    .chain(GROUND_TEXTURES.iter().map(|t| format!("{a}/{t}.tapn")))
    .collect::<Vec<_>>();
    let mut got = platform::load_many(&paths).await.into_iter();
    let mut next = || got.next().expect("one result per path");
    let (bake_raw, path_raw, buildings_raw, json, crowd_raw, car_scene, sky_raw, atlas_raw) = (next(), next(), next(), next(), next(), next(), next(), next());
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
    // Every tree kind in both versions, so the snow weather swaps species by layer, with no load.
    let mut tree_layers: Vec<String> = bake.tree_kinds.clone();
    for k in &bake.tree_kinds {
        for v in [game::trees::snow_kind(k, false), game::trees::snow_kind(k, true)] {
            if !tree_layers.contains(&v) {
                tree_layers.push(v);
            }
        }
    }
    let layer = |k: &str| tree_layers.iter().position(|l| l == k).unwrap_or(0) as f32;
    let tree_layer_of = [false, true].map(|snow| bake.tree_kinds.iter().map(|k| layer(&game::trees::snow_kind(k, snow))).collect());
    let (scene_bytes, tree_raw) = (car_scene?, {
        let tree_paths: Vec<String> = tree_layers.iter().map(|k| format!("{a}/{}.tapn", sheet_source(k))).collect();
        platform::load_many(&tree_paths).await
    });
    let mut sheets = Vec::new();
    for (kind, raw) in tree_layers.iter().zip(tree_raw) {
        sheets.push(tex(&sheet_source(kind), raw)?);
    }
    let car = load_car(a, car_id, &scene_bytes).await?;
    let mut props = props_from(crowd_raw, &json, &bake_raw);
    props.arrow = arrow_mesh();
    let yard = match json.as_ref().ok().and_then(|j| serde_json::from_slice::<Value>(j).ok()) {
        Some(level_json) => park_yard(a, &scene_bytes, &level_json, &buildings, &level::Bake::new(bake.clone())).await,
        None => (Vec::new(), Vec::new(), Vec::new()),
    };
    props.stock = yard.1;
    props.atlases = yard.2;
    let level_json: Option<Value> = json.as_ref().ok().and_then(|j| serde_json::from_slice(j).ok());
    let ground_ao = ground_ao(&bake, &buildings, level_json.as_ref());
    let (cover_kinds, plots) = level_json.map(|mut j| (j["coverKinds"].take(), j["plots"].take())).unwrap_or_default();
    Ok(Inputs { bake, path, buildings, textures, sheets, tree_layers, tree_layer_of, sky, night_sky, car, props, ground_ao, yard: yard.0, cover_kinds, plots })
}

/// Far-cull distance of a for-sale car (`visibility_range_end`).
const STOCK_DRAW_M: f32 = 200.0;

/// The for-sale cars at every shop (`LevelView.park_stock`): loads each stocked model once, stands them on their yards and merges each car into one world-space mesh, so a car is a single draw.
async fn park_yard(root: &str, scene_bytes: &[u8], level_json: &Value, buildings: &[Building], bake: &level::Bake) -> (Vec<game::yard::YardCar>, Vec<props::PropMesh>, Vec<assets::texture::Texture>) {
    let mut ids: Vec<String> = level_json["shops"].as_array().into_iter().flatten().flat_map(|s| s["stock"].as_array().into_iter().flatten()).filter_map(|i| i["car"].as_str().map(String::from)).collect();
    ids.sort();
    ids.dedup();
    let (mut models, mut atlases, mut sizes) = (BTreeMap::new(), Vec::new(), BTreeMap::new());
    for id in ids {
        match load_car(root, &id, scene_bytes).await {
            Ok(src) => {
                sizes.insert(id.clone(), stock_size(&src));
                let (atlas, tris) = render::car::stock_model(&src);
                atlases.push(atlas);
                models.insert(id, (atlases.len() - 1, tris));
            }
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

/// A car part's vertices in car space: wheels sit at their hub.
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

/// The car's lit, atlas-textured triangles (`render::car::stock_model`) standing at `at`.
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

/// The terrain shader's AO texture (`LevelAO`): trees from the bake, building and shop footprints, and log piles from the save when it is shipped.
fn ground_ao(bake: &LevelBake, buildings: &[Building], save: Option<&Value>) -> Texture {
    let mut ao = level::Ao::new(bake.size, bake.frame_n as usize);
    ao.stamp_trees(&bake.tree_xf, level::TREE_RADIUS_SCALE);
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
            "plot" => continue,
            "farm" => {
                for p in assets::buildings::footprints(h) {
                    let foot = level::Footprint::building(p.x as f32, p.z as f32, p.rot as f32, p.l as f32, p.w as f32);
                    ao.stamp_box(&foot, level::BUILDING_REACH_M, level::BUILDING_STRENGTH);
                }
                continue;
            }
            _ => level::Footprint::building(num(h, "x"), num(h, "z"), num(h, "rot"), num(h, "L"), num(h, "W")),
        };
        ao.stamp_box(&foot, level::BUILDING_REACH_M, level::BUILDING_STRENGTH);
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
            let foot = level::Footprint { centre: at, axis: [axis[0] / len, axis[1] / len], half: [half[0], half[2]] };
            ao.stamp_box(&foot, level::LOG_REACH_M, level::LOG_STRENGTH);
        }
    }
    Texture::rgba8("ground ao", bake.frame_n, bake.frame_n, ao.rgba())
}

/// Fences, hedges and log piles from the level's save; none if the save is not shipped beside the bake.
fn props_from(crowd: Result<Vec<u8>, String>, json: &Result<Vec<u8>, String>, bake: &Result<Vec<u8>, String>) -> PropsSource {
    let crowd = match crowd {
        Ok(bytes) => spectator_meshes(&bytes).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let (Ok(json), Ok(bake)) = (json, bake) else {
        return PropsSource { crowd, ..PropsSource::default() };
    };
    let (Ok(data), Ok(raw)) = (serde_json::from_slice::<Value>(&json), LevelBake::load(&bake)) else {
        return PropsSource { crowd, ..PropsSource::default() };
    };
    PropsSource { crowd, ..build_props(&data, &level::Bake::new(raw)) }
}

/// The ten spectator figures as flat-coloured triangle lists, in node order.
fn spectator_meshes(bytes: &[u8]) -> Result<Vec<Vec<props::PropVertex>>, String> {
    let scene = Scene::load(bytes)?;
    let mut out = Vec::new();
    for node in scene.nodes.iter().filter(|n| n.mesh >= 0) {
        let m = node.mesh as usize;
        let mut mesh = Vec::new();
        for s in 0..scene.meshes[m].len() {
            let (pos, colour, index) = (scene.floats(m, s, "vertex")?, scene.floats(m, s, "color").unwrap_or_default(), scene.indices(m, s)?);
            let normal = scene.floats(m, s, "normal").unwrap_or_default();
            for &i in &index {
                let i = i as usize;
                let c = if colour.len() >= (i + 1) * 4 { [colour[i * 4], colour[i * 4 + 1], colour[i * 4 + 2]] } else { [1.0; 3] };
                // Darkened toward the feet like CrowdPool's _with_base_shade (level_ao_spectator_base 0.4 over 0.7 m).
                let shade = 1.0 - 0.4 * (1.0 - smoothstep(0.0, 0.7, pos[i * 3 + 1]));
                let n = if normal.len() >= (i + 1) * 3 { [normal[i * 3], normal[i * 3 + 1], normal[i * 3 + 2]] } else { [0.0, 1.0, 0.0] };
                mesh.push(props::PropVertex { pos: [pos[i * 3], pos[i * 3 + 1], pos[i * 3 + 2]], uv: [0.0; 2], color: [c[0] * shade, c[1] * shade, c[2] * shade, 1.0], extra: n });
            }
        }
        out.push(mesh);
    }
    Ok(out)
}

/// The sat-nav arrow: `ARROW_MESH` in the route colour (vertex colours are decoded from sRGB by the Plain surface, so encode them first).
fn arrow_mesh() -> Vec<props::PropVertex> {
    let c = game::hud::map::ROUTE;
    let enc = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    let color = [enc(c[0]), enc(c[1]), enc(c[2]), 1.0];
    game::hud::route_arrow::ARROW_MESH.iter().map(|&pos| props::PropVertex { pos, color, ..Default::default() }).collect()
}

/// The crowd's per-model instance rows: standing people turned to their yaw, fallen ones at their ragdoll's pose.
fn crowd_rows(spectators: &game::spectators::Spectators, ground: &dyn Fn(f64, f64) -> f64, gw: &physics::world::GodotWorld) -> Vec<Vec<f32>> {
    let mut rows = vec![Vec::new(); game::spectators::MODEL_COUNT];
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

fn points(list: &Value) -> Vec<[f32; 2]> {
    list.as_array().map_or_else(Vec::new, |a| a.iter().map(|p| [p[0].as_f64().unwrap_or(0.0) as f32, p[1].as_f64().unwrap_or(0.0) as f32]).collect())
}

fn xz(list: &Value) -> Vec<(f32, f32)> {
    list.as_array().map_or_else(Vec::new, |a| a.iter().map(|p| (p["x"].as_f64().unwrap_or(0.0) as f32, p["z"].as_f64().unwrap_or(0.0) as f32)).collect())
}

fn build_props(data: &Value, bake: &level::Bake) -> PropsSource {
    let height = |x: f32, z: f32| bake.height(x as f64, z as f64) as f32;
    let clear = |x: f32, z: f32| {
        let n = bake.road_nearest(x as f64, z as f64);
        props::clear_of_road(n[0], n[2])
    };
    let lines: Vec<(bool, Vec<[f32; 2]>)> =
        data["fences"].as_array().map_or_else(Vec::new, |a| a.iter().map(|f| (f["kind"] == "hedge", points(&f["pts"]))).collect());
    let mut meshes = props::fences(&lines, &height, &clear, TREE_DRAW_M);
    for (i, (x, z)) in xz(&data["logPiles"]).into_iter().enumerate() {
        let i = i as i64;
        let (rows, base, sections) = (4 + i % 3, 7 + i % 4, 1 + i % 2);
        let road = bake.road_pose([x, z], [0.0, 0.0, -1.0], &|x, z| bake.height(x, z));
        let mut at = glam::Vec2::new(x, z);
        let from_road = at - glam::Vec2::new(road.origin[0], road.origin[2]);
        if from_road.length() < LOG_CLEAR_M {
            at = glam::Vec2::new(road.origin[0], road.origin[2]) + from_road.normalize_or_zero() * LOG_CLEAR_M;
        }
        let basis = glam::Mat3::from_cols_array_2d(&road.basis);
        let turned = glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2) * orthonormal(basis);
        let y = height(at.x, at.y) - 0.1;
        let rows3 = [0, 1, 2].map(|r| [turned.col(0)[r], turned.col(1)[r], turned.col(2)[r], [at.x, y, at.y][r]]);
        let pile = |detail| props::log_pile(i + 1, i % 2 == 1, rows as i32, base as i32, 4.0, 0.16, sections as i32, &rows3, detail);
        let mut mesh = props::PropMesh::new(props::Surface::Bark, pile(0), TREE_DRAW_M);
        mesh.lods = (1..props::LOG_DETAIL.len()).map(|d| (props::LOG_DETAIL[d].2, pile(d))).collect();
        meshes.push(mesh);
    }
    PropsSource { meshes, ..PropsSource::default() }
}

fn orthonormal(m: glam::Mat3) -> glam::Mat3 {
    let x = m.x_axis.normalize_or_zero();
    let y = (m.y_axis - x * m.y_axis.dot(x)).normalize_or_zero();
    glam::Mat3::from_cols(x, y, x.cross(y))
}

/// The body node for a car id: the `...Body` top-level node whose name holds the id (beast -> TheBeastBody).
fn body_node<'a>(scene: &'a Scene, id: &str) -> Option<&'a str> {
    let top = |p: &'a str| p.split('/').next().unwrap_or(p);
    scene.nodes.iter().map(|n| top(n.path.as_str())).find(|p| p.ends_with("Body") && p.to_lowercase().contains(id))
}

/// The wheel numbers of catalogue car `id`: where `Car._relocate_wheels` puts the wheels and how far each axle's hub rests below its mount.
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

/// Adds car `id`'s aero kit to its drawn model, as one more untextured part.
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

/// `model` is a catalogue id, with `+aero` after it to wear the aero kit (`fitting::model_key`).
async fn load_car(root: &str, model: &str, scene_bytes: &[u8]) -> Result<CarSource, String> {
    let (id, aero) = model.split_once('+').map_or((model, false), |(id, _)| (id, true));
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

/// The tree sheets share one array texture, so each is stretched to the tallest, padded clear to the widest, and shrunk to every level.
fn padded_sheets(sheets: &[Texture]) -> (Vec<[Texture; SHEET_LEVELS]>, Vec<f32>) {
    let size = |t: &Texture| (t.width as usize, t.height as usize);
    // Multiples of the smallest level's shrink, so every level is exactly half the one above.
    let step = 1 << (SHEET_LEVELS - 1);
    let h = sheets.iter().map(|t| size(t).1).max().unwrap_or(step).next_multiple_of(step);
    let w = sheets.iter().map(|t| size(t).0).max().unwrap_or(step).next_multiple_of(step);
    let out = sheets.iter().map(|t| {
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
    (out.collect(), sheets.iter().map(|t| size(t).0 as f32 / w as f32).collect())
}

/// Averages 2x2 blocks down to `w` x `h`, weighting colour by alpha so clear texels don't darken the edges.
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

/// Trees are cut out at half alpha, so a shrunk sheet makes its most opaque texels solid until as much is covered as at full size.
fn keep_coverage(px: &mut [u8], covered: f32) {
    let mut counts = [0usize; 256];
    px.chunks(4).for_each(|p| counts[p[3] as usize] += 1);
    let wanted = (covered * (px.len() / 4) as f32).round() as usize;
    let (mut cut, mut solid) = (256, 0);
    // Takes the next alpha down only while that lands nearer the wanted count.
    while cut > 1 && solid + counts[cut - 1] / 2 < wanted {
        cut -= 1;
        solid += counts[cut];
    }
    px.chunks_mut(4).for_each(|p| p[3] = if p[3] as usize >= cut { 255 } else { 0 });
}

/// One mesh per ground-cover layer, plus a simpler far one for bushes, built from the level's recipes; keyed as the cover layers are.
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

/// Six crossed cards, as Foliage._alpha_card_mesh: card i shows the i-th sixth of a tree sheet.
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

/// A baked building as LevelBuildings._convert: winding and V flipped for Godot, darkened toward the ground.
fn building_mesh(b: &Building) -> MeshSource {
    building_mesh_on(b, &|_, _| 0.0)
}

/// `building_mesh` for a model whose ground isn't flat: its base is darkened by height above `ground`.
fn building_mesh_on(b: &Building, ground: &dyn Fn(f32, f32) -> f32) -> MeshSource {
    let mut vertices = Vec::new();
    for t in (0..b.p.len() / 3).step_by(3) {
        for k in [t, t + 2, t + 1] {
            let y = b.p[k * 3 + 1];
            let shade = 1.0 - BUILDING_BASE_DARK * (1.0 - smoothstep(0.0, BUILDING_BASE_HEIGHT_M, y - ground(b.p[k * 3], b.p[k * 3 + 2])));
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

/// (road weight, tarmac weight) under a point, read from the nearest road-frame texel as LevelData.surface_at does.
/// The particle field the weather table asks for under condition `id`, if any.
fn weather_particles(game: &Game, id: &str) -> Option<render::effects::Weather> {
    let rows = config::Catalogue::authored().weather;
    let row = config::Catalogue::by_id(&rows, id)?;
    let num = |key: &str| row.get(key).and_then(config::Value::as_str).and_then(|f| game.config.get(f)).and_then(config::Value::as_f64).unwrap_or(0.0);
    let kind = row.get("particles").and_then(config::Value::as_str)?;
    render::effects::Weather::spawn(kind, num("particle_count") as usize, num("wind_dir") as f32, num("particle_speed") as f32)
}

/// What the effects read off the physics car each tick: per-wheel contact state and the car's pose and engine counters.
fn game_effect_inputs(game: &Game) -> (Vec<render::emitters::WheelIn>, render::emitters::CarIn) {
    let car = &game.car;
    let (v, dt) = (&car.vehicle, &car.drivetrain);
    let g = |p: gdcompat::Vec3| Vec3::new(p.x, p.y, p.z);
    let r = game.config.f64("wheel_radius") as f32;
    let xf = v.transform;
    let wheels = (0..v.wheels.len())
        .map(|i| {
            let c = &dt.contacts[i];
            let mut pos = xf.xform(v.wheels[i].position);
            // The effects take the ground to be a radius under the hub, but the drawn hub sits several cm lower than that.
            if v.wheels[i].in_contact {
                pos.y = v.wheels[i].contact_point.y + r;
            }
            let cp = gdcompat::Vec3::new(pos.x, pos.y - r, pos.z);
            let vel = v.linear_velocity + v.angular_velocity.cross(cp - xf.origin);
            let surf = game.surface.as_ref().map_or([1.0, 0.0], |s| s.surface_at(pos.x as f64, pos.z as f64));
            render::emitters::WheelIn {
                contact: c.live,
                pos: g(pos),
                vel: g(vel),
                forward: g(c.fwd),
                omega: dt.wheel_omega(i),
                grip_usage: dt.wheel_grip_usage(i),
                long_grip_usage: dt.wheel_long_grip_usage(i),
                force_n: dt.wheel_force_n(i),
                driven: dt.is_wheel_driven(i),
                front: dt.specs[i].use_as_steering,
                surf,
            }
        })
        .collect();
    let e = &dt.engine;
    let basis = glam::Mat3::from_cols(g(xf.basis.column(0)), g(xf.basis.column(1)), g(xf.basis.column(2)));
    (wheels, render::emitters::CarIn { basis, origin: g(xf.origin), vel: g(v.linear_velocity), misfires: e.misfire_count, limiter_cuts: e.limiter_cut_count, nitrous: e.nitrous_delivering })
}

/// Bilinear on the baked height grid, as LevelBake.height.
fn ground(b: &LevelBake, x: f32, z: f32) -> f32 {
    let (n, size) = (b.n as usize, b.size as f32);
    let cell = size / (n - 1) as f32;
    let at = |ix: usize, iz: usize| {
        let o = (iz * n + ix) * 2;
        b.height_base as f32 + u16::from_le_bytes([b.heights[o], b.heights[o + 1]]) as f32 / 100.0
    };
    let fc = ((x + size / 2.0) / cell).clamp(0.0, n as f32 - 1.0);
    let fr = ((z + size / 2.0) / cell).clamp(0.0, n as f32 - 1.0);
    let (c, r) = ((fc as usize).min(n - 2), (fr as usize).min(n - 2));
    let (u, v) = (fc - c as f32, fr - r as f32);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    lerp(lerp(at(c, r), at(c + 1, r), u), lerp(at(c, r + 1), at(c + 1, r + 1), u), v)
}

type Chunks = HashMap<(u8, [i64; 2]), terrain::Chunk>;

/// The ground chunks within `reach` metres of `at`, finest first.
fn chunks_near(chunks: &Chunks, at: [f64; 2], reach: f64) -> Vec<&terrain::Chunk> {
    let overlaps = |c: &terrain::Chunk| (0..2).all(|k| at[k] + reach >= c.job.origin[k] as f64 && at[k] - reach < c.job.origin[k] as f64 + c.job.size_m);
    let mut near: Vec<_> = chunks.values().filter(|c| c.job.level as u8 <= 2 && overlaps(c)).collect();
    near.sort_by_key(|c| c.job.level as u8);
    near
}

/// Height of the surface the streamer draws (LevelStreamer.height_at): the finest built chunk under the point, else the baked grid. `near` is `chunks_near`.
fn drawn_height(near: Option<&[&terrain::Chunk]>, bake: &LevelBake, x: f32, z: f32) -> f32 {
    let at = [x as f64, z as f64];
    let under = |c: &&&terrain::Chunk| (0..2).all(|k| (0.0..c.job.size_m).contains(&(at[k] - c.job.origin[k] as f64)));
    match near.and_then(|n| n.iter().find(under)) {
        Some(c) => terrain::mesh_height(&c.heights, c.job.stride, c.job.halo, c.job.origin, c.job.size_m, at[0], at[1]) as f32,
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

/// Where a baked building or shop stands: its rows in the world.
fn building_rows(head: &Value, bake: &LevelBake) -> Option<[[f32; 4]; 3]> {
    let f = |k: &str| head[k].as_f64().unwrap_or(0.0) as f32;
    let h = |x: f32, z: f32| ground(bake, x, z);
    match head["kind"].as_str().unwrap_or("") {
        "shop" => Some(yaw_rows(f("yaw"), [f("x"), h(f("x"), f("z")), f("z")])),
        "farm" | "plot" => Some(yaw_rows(0.0, [f("x"), h(f("x"), f("z")), f("z")])),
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
    plots: Vec<PlotSlot>,
    /// A rewritable mesh for each end's start line, the shown lines as (mesh, rows), and the poses they were made from.
    lines: [usize; 2],
    active: Vec<(usize, [[f32; 4]; 3])>,
    active_from: Vec<game::world::LinePose>,
    line_rev: u64,
    /// Each building-like mesh's bounding sphere in its own space, for picking its level of detail.
    spheres: BTreeMap<usize, (Vec3, f32)>,
}

impl Layout {
    /// Where every building and shown start line stands, as `Renderer::set_places` takes it.
    fn places(&self) -> Vec<(usize, [f32; 3], f32)> {
        let place = |&(mesh, rows): &(usize, [[f32; 4]; 3])| {
            let (c, radius) = self.spheres[&mesh];
            let at = rows.map(|r| r[0] * c.x + r[1] * c.y + r[2] * c.z + r[3]);
            (mesh, at, radius)
        };
        self.buildings.iter().chain(&self.active).map(place).collect()
    }

    /// Follows the shown rally; true when its lines changed and the live set needs retargeting.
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

/// Builds the start line standing at `pose` into its mesh, its coarser levels after the full one.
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

/// Room for any start line on any ground: no slope adds vertices to a flat one, and each coarser level is a part of it.
fn line_slot() -> MeshSource {
    let most = game::world::line_seeds().iter().map(|&s| models::start_lines::build(s as u32, &models::start_lines::Options { width: models::start_lines::WIDTH, len: models::start_lines::LEN, ..Default::default() }).mesh.pos.len() / 3).max().unwrap_or(0);
    let n = most * (1 + props::PART_ERRORS_M.len());
    let mut vertices = vec![Vertex::default(); n];
    // Two corners give the slot a bounding sphere that holds any line.
    let (half_w, half_l) = (15.0, models::start_lines::LEN as f32 / 2.0 + 2.0);
    vertices[0].pos = [-half_w, -10.0, -half_l];
    vertices[1].pos = [half_w, 10.0, half_l];
    let coarse = props::PART_ERRORS_M.iter().map(|&e| (e, Vec::new())).collect();
    MeshSource { vertices, lods: vec![(0..n as u32).collect()], pipe: Pipe::Prop, coarse }
}

/// A level plot growing its `crop` as a building mesh: soil and plants following the ground, with its coarser levels.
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

/// A crop plot's one mesh, with room for any crop state, and the state it holds (`None` is the level's own).
struct PlotSlot {
    mesh: usize,
}

/// Puts plot `i` in crop state `look` into its mesh.
fn show_plot(renderer: &mut Renderer, inp: &Inputs, i: usize, mesh: usize, look: Option<&str>) {
    let mut plot = inp.plots[i].clone();
    if let Some(crop) = look {
        plot["crop"] = json!(crop);
    }
    let Some(b) = plot_building(&plot, i as u32 + 1, &inp.bake) else { return };
    let m = building_mesh(&b);
    let coarse: Vec<(f32, u32, u32)> = b.head["lods"].as_array().into_iter().flatten().map(|l| (l[2].as_f64().unwrap_or(0.0) as f32, l[0].as_u64().unwrap_or(0) as u32, l[1].as_u64().unwrap_or(0) as u32)).collect();
    renderer.rewrite_mesh(mesh, &m.vertices, m.lods[0].len() as u32, &coarse);
}

/// How many chunks of each ground level (near to horizon) fit on the GPU at once.
const TERRAIN_SLOTS: [u32; 4] = [210, 85, 309, 90];

/// Vertices along one side of a ground chunk of `level`.
fn ground_n(level: usize) -> usize {
    let s = terrain::Settings::default();
    [s.near_tile_m / s.near_stride_m, s.chunk_m / s.mid_stride_m, s.chunk_m / s.far_stride_m, s.horizon_blocks() as f64][level] as usize + 1
}

fn assemble(inp: &mut Inputs) -> Result<(Assets, Layout), String> {
    let mut a = Assets::default();
    let mut levels = BTreeMap::new();
    // Batches draw in this order: near ground first, so the coarser levels underneath fail the depth test before shading.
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
    for b in &inp.buildings {
        if let Some(rows) = building_rows(&b.head, &inp.bake) {
            a.meshes.push(building_mesh(b));
            placed.push((a.meshes.len() - 1, rows));
        }
    }
    let lines = [0, 1].map(|_| {
        a.meshes.push(line_slot());
        a.meshes.len() - 1
    });

    let mut plots = Vec::new();
    for (i, p) in inp.plots.as_array().into_iter().flatten().enumerate() {
        // Built in every state once, to reserve room for the biggest and a sphere holding them all.
        let mut room: Vec<Vertex> = Vec::new();
        let mut rows = None;
        let mut corners = Vec::new();
        for crop in std::iter::once(None).chain(models::crops::CROPS.map(Some)) {
            let mut state = p.clone();
            if let Some(crop) = crop {
                state["crop"] = json!(crop);
            }
            let b = plot_building(&state, i as u32 + 1, &inp.bake).ok_or("bad crop plot")?;
            rows = building_rows(&b.head, &inp.bake);
            let m = building_mesh(&b);
            let (lo, hi) = m.vertices.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(v.pos.into()), hi.max(v.pos.into())));
            corners.extend([lo, hi]);
            room.resize(room.len().max(m.vertices.len()), Vertex::default());
        }
        for (v, c) in room.iter_mut().zip(corners) {
            v.pos = c.into();
        }
        let n = room.len() as u32;
        plots.push(PlotSlot { mesh: a.meshes.len() });
        placed.push((a.meshes.len(), rows.ok_or("bad crop plot")?));
        let coarse = models::crops::LOD_ERRORS_M.iter().map(|&e| (e as f32, Vec::new())).collect();
        a.meshes.push(MeshSource { vertices: room, lods: vec![(0..n).collect()], pipe: Pipe::Prop, coarse });
    }

    let frame = Texture::rgba8("road frame", inp.bake.frame_n, inp.bake.frame_n, inp.bake.frame.clone());
    let mut textures = std::mem::take(&mut inp.textures);
    let atlas = textures.pop().ok_or("no atlas")?;
    textures.push(frame);
    textures.push(atlas);
    textures.push(inp.ground_ao.clone());
    let (sheets, scales) = padded_sheets(&inp.sheets);
    a.material = Material {
        params: params::table(&Look {
            frame_size_m: inp.bake.size as f32,
            frame_n: inp.bake.frame_n as f32,
            tree_draw_m: TREE_DRAW_M,
            tree_fade_m: TREE_FADE_M,
            fog_end_m: FOG_END_M,
            fog_curve: FOG_CURVE,
            trees: inp.tree_layers.iter().zip(&scales).map(|(k, s)| (tree_tint(k), *s)).collect(),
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
    Ok((a, Layout { spheres, levels, vertex_counts, terrain_ids: Vec::new(), mesh_ids: Vec::new(), tufts, card, buildings: placed, plots, lines, active: Vec::new(), active_from: Vec::new(), line_rev: 0 }))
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

/// Width and length of the car's parts in car space, which is what the shadow quad covers.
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
    pub size: (u32, u32),
    inp: Inputs,
    layout: Layout,
    live: Live,
    params: Vec<[f32; 4]>,
    footprint: [f32; 2],
    /// Fixed camera for shots (`--cam=side|front|three_quarter`), looking at the car instead of using the game camera.
    pub cam: Option<String>,
    /// Free camera for shots (`--eye`): 15 floats (transform, fov, near, far) used instead of the game's.
    pub eye: Option<[f32; 15]>,
    /// A loaded state file's values, drawn in place of the game's.
    pub frozen: Option<crate::state::Frozen>,
    last_camera: [f32; 15],
    wheels: Vec<([f32; 3], f32, f32)>,
    game_fx: Option<(i64, [f32; 12])>,
    fx_swaps: u32,
    ghost_body: game::world_systems::run::ghost::GhostBody,
    ghost_clock: f64,
    ghost_mounts: Vec<render::car::WheelMount>,
    /// Each other player's wheel spin angle, and the clock it was last turned at.
    player_spin: std::collections::HashMap<String, (f64, f32)>,
    felled_rev: u32,
    /// The snow weather as last drawn: a change redraws every tree, tuft and ground chunk in its other look.
    snow: bool,
    cover_rev: u32,
    cover_cell: [i64; 2],
    cover_tiles: usize,
    game_terrain: Keys,
    pub clip: [f32; 2],
    row: i64,
    trees: usize,
}

/// A 16:9 window's frame at `GameConfig.render_height`, narrowed by the horizontal stretch, which is what Godot really renders (the path's own 400-tall logical size is only the project's design height).
fn render_size(path: &CameraPath) -> (u32, u32) {
    let height = path.config["render_height"].as_f64().unwrap_or(RENDER_HEIGHT);
    ((height * 16.0 / 9.0 / path.horizontal_stretch.max(0.01)).round() as u32, height as u32)
}

impl World {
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
        for (i, p) in layout.plots.iter().enumerate() {
            show_plot(&mut renderer, &inp, i, p.mesh, None);
        }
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
        Ok(World { renderer, size: (width, height), inp, layout, live, params: assets.material.params, footprint, cam: None, eye: None, frozen: None, last_camera: [0.0; 15], wheels, game_fx: None, fx_swaps: 0, ghost_body: Default::default(), ghost_clock: 0.0, ghost_mounts: Vec::new(), player_spin: Default::default(), felled_rev: 0, snow: false, cover_rev: u32::MAX, cover_cell: [i64::MIN; 2], cover_tiles: 0, game_terrain: Keys::default(), clip, row: -2, trees: 0 })
    }

    /// Draws `car` from now on instead of the car the world was built with.
    pub fn set_car_source(&mut self, car: CarSource) -> Result<(), String> {
        self.renderer.set_car(&car)?;
        self.footprint = car_footprint(&car);
        self.wheels = render::effects::wheel_layout(&car);
        self.inp.car = car;
        Ok(())
    }

    /// The for-sale cars on the shop yards, in the order their meshes were built.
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

    /// Re-sizes the frame to what a window of this size shows: `render_height` tall, as wide as its aspect allows after the horizontal stretch.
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

    /// For the P overlay: the trees packed into the live set and the ground-cover tiles around the camera.
    pub fn scenery_counts(&self) -> (usize, usize) {
        (self.trees, self.cover_tiles)
    }

    /// The tree visibility row for a camera at `at`; with the game's level bake it uses that bake's indexed road lookup, as `level_trees.gd` does.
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

    /// The row for road sample `n`. A row is seen from its first sample, which for a road's first few samples sits on the previous road, so those use the next row.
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

/// The keys to draw from `eye`, and how many of them are trees.
fn wanted(inp: &Inputs, layout: &Layout, row: i64, ground: Option<&Keys>, game: &Game, eye: [f32; 2], size: usize) -> (Keys, usize) {
    let mut keys = Keys::with_capacity_and_hasher(size, Default::default());
    keys.extend(ground.into_iter().flatten());
    game_cover_keys(layout, &game.cover, eye, &mut keys);
    let trees = inp.bake.decoded_row(row);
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

/// A key for tuft `k` of layer `li` in game cover tile `t`; the flag bit tells it from a key into the level files' cover.
fn game_cover_key(t: [i64; 2], li: usize, k: usize) -> u64 {
    GAME_COVER | ((t[0] + TILE_BIAS) as u64 & 0xFFF) << 44 | ((t[1] + TILE_BIAS) as u64 & 0xFFF) << 32 | (li as u64 & 0xFF) << 24 | k as u64
}

fn game_cover_at(cover: &game::cover::Cover, at: u64) -> Option<(&game::cover::Layer, usize)> {
    let t = [(at >> 44 & 0xFFF) as i64 - TILE_BIAS, (at >> 32 & 0xFFF) as i64 - TILE_BIAS];
    Some((cover.tiles.get(&t)?.get((at >> 24 & 0xFF) as usize)?, (at & 0xFF_FFFF) as usize))
}

/// Adds the tufts of the game's cover tiles that lie within draw range of `eye`.
fn game_cover_keys(layout: &Layout, cover: &game::cover::Cover, eye: [f32; 2], keys: &mut Keys) {
    for (&t, layers) in &cover.tiles {
        for (li, layer) in layers.iter().enumerate() {
            if tuft_of(layout, &layer.key, layer.far).is_none() {
                continue;
            }
            let reach = (COVER_REACH_M[layer.far as usize] as f64 + COVER_CULL_SLACK_M).powi(2);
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
            Want { instance: inst(rows12(at), mesh(m), COVER_REACH_M[far], far as f32 + snow as f32 * 0.25), terrain: None }
        }
        TREE => {
            let id = (at & 0xFF_FFFF) as usize;
            let mut rows = rows12(&bake.tree_xf[id * 12..id * 12 + 12]);
            if let Some(t) = felled.pose(id as u32) {
                rows = std::array::from_fn(|i| [t.basis.rows[i][0], t.basis.rows[i][1], t.basis.rows[i][2], [t.origin.x, t.origin.y, t.origin.z][i]]);
            }
            let snow = ground.is_some_and(|t| t.snow()) as usize;
            let kind = bake.tree_kind[id] as usize;
            let layer = inp.tree_layer_of[snow].get(kind).copied().unwrap_or(kind as f32);
            Want { instance: inst(rows, mesh(layout.card), TREE_DRAW_M, layer), terrain: None }
        }
        LINE => {
            let (m, rows) = layout.active[(at & 0xFFFF) as usize];
            Want { instance: inst(rows, mesh(m), TREE_DRAW_M, 0.0), terrain: None }
        }
        _ => {
            let (m, rows) = layout.buildings[at as usize];
            Want { instance: inst(rows, mesh(m), TREE_DRAW_M, 0.0), terrain: None }
        }
    }
}

const COORD_BIAS: i64 = 1 << 19;

/// `tag` is what makes a changed chunk a new key: a near tile's stitch, a horizon cut's hash, or a coarse chunk's covered tiles.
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

/// The streamer's near, mid and far chunks as live-set keys; a far chunk under a mid one at the same coord is left out.
/// A mid or far chunk wholly under near tiles is left out; one partly under them carries which tiles in its key.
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

/// A byte that changes with the cut, so a re-cut block gets a new live-set key and is uploaded again.
fn cut_tag(cut: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    cut.hash(&mut h);
    if cut.is_empty() { 0 } else { h.finish() & 0xFF }
}

/// Grid vertices of a horizon block whose four cells are all drawn finer: sunk under that finer ground in place of the hole Godot cuts.
fn sunk_vertices(cut: Option<&Vec<u8>>) -> Vec<bool> {
    let Some(cut) = cut.filter(|c| !c.is_empty()) else { return Vec::new() };
    let n = HORIZON_CELLS + 1;
    let cell = |x: i64, z: i64| x < 0 || z < 0 || x >= HORIZON_CELLS as i64 || z >= HORIZON_CELLS as i64 || cut[z as usize * HORIZON_CELLS + x as usize] == 1;
    (0..n * n).map(|i| { let (x, z) = ((i % n) as i64, (i / n) as i64); cell(x - 1, z - 1) && cell(x, z - 1) && cell(x - 1, z) && cell(x, z) }).collect()
}

/// Extra culling radius of a terrain instance: a horizon block is far wider than the slack the others get.
fn terrain_reach(level: i64) -> f32 {
    if level == 3 { HORIZON_REACH_M } else { 0.0 }
}

fn sink(sunk: &[bool], i: usize) -> f32 {
    if sunk.get(i).copied().unwrap_or(false) { HORIZON_SINK_M } else { 0.0 }
}

/// Vertices of a coarse chunk whose surrounding cells all lie under near tiles (`mask`, a bit per tile), skirts following their grid vertex.
/// Cells past the chunk's edge count as covered, so a covered edge hangs no skirt wall up through the near tiles.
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
    // Covered coarse vertices all go to one point under the chunk, so the triangles between them have no area and draw no pixels.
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

/// A camera frame (basis columns then origin) beside the car: `side` is level with it, `front` ahead, anything else three-quarter from the front left.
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
    /// Replaces the sign text standing in the world.
    pub fn set_signs(&mut self, font: &ui::FontMetrics, signs: &[render::Sign]) {
        self.renderer.set_signs(font, signs);
    }

    /// Stands the column of light on the sat nav's destination (`None` hides it).
    pub fn set_beam(&mut self, foot: Option<[f32; 3]>) {
        self.renderer.set_beam(foot);
    }

    /// Draws the racing line along `points` (empty hides it).
    pub fn set_racing_line(&mut self, chevrons: &[render::props::Chevron]) {
        self.renderer.set_racing_line(chevrons);
    }

    /// Stretches tape across the junction roads a stage leaves untaken and stands the stage's coins (empty hides them).
    pub fn set_tape(&mut self, tapes: &[[[f32; 3]; 2]], coins: &[[f32; 3]], seconds: f32) {
        self.renderer.set_tape(tapes, coins, seconds);
    }

    /// Places the sat-nav arrow for the next frame (`None` hides it).
    pub fn set_arrow(&mut self, rows: Option<[f32; 12]>) {
        self.renderer.set_arrow(rows);
    }

    /// Records one frame of what `game` holds: its camera, its car and the ground its streamer has built; the grass comes from `game.cover`; trees and buildings come from the level files around the camera.
    pub fn draw_game(&mut self, game: &Game, seconds: f32, enc: &mut wgpu::CommandEncoder) {
        let Some(view) = game.view() else { return };
        let (b, o) = (&view.transform.basis, view.transform.origin);
        let mut f = [b.column(0).x, b.column(0).y, b.column(0).z, b.column(1).x, b.column(1).y, b.column(1).z, b.column(2).x, b.column(2).y, b.column(2).z, o.x, o.y, o.z, view.fov, self.clip[0], self.clip[1]];
        if let Some(eye) = self.eye {
            f = eye;
        } else if let Some(mode) = &self.cam {
            f[..12].copy_from_slice(&car_cam(&game_pose(&game.car.vehicle.transform), mode));
        }
        self.last_camera = f;
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        let (cam, eye) = camera_at(&f, aspect, self.renderer.batch_count());
        let row = self.tree_row(eye, game.streamer.as_ref().map(|s| &s.terrain.bake));
        let cell = [(eye[0] / COVER_CELL_M).floor() as i64, (eye[2] / COVER_CELL_M).floor() as i64];
        let mut cuts = Cuts::default();
        let ground = game.streamer.as_ref().map(|s| ground_keys(&s.chunks, &s.horizon_cut, &s.holes, &self.layout, &mut cuts));
        let mut changes = Vec::new();
        let snow = game.world_snow();
        if snow != self.snow {
            // Everything streamed in goes, and comes back below in the new look (trees as the other species, snowy tufts, rebuilt ground).
            self.snow = snow;
            changes.extend(self.live.retarget(&Keys::default()));
            self.row = -2;
        }
        let lines_changed = self.layout.sync_lines(&mut self.renderer, &self.inp.bake, game.level.as_ref().map_or(&[], |l| &l.active[..]));
        if lines_changed {
            self.renderer.set_places(self.layout.places());
        }
        if lines_changed || row != self.row || ground.as_ref().is_some_and(|g| *g != self.game_terrain) || game.felled.rev() != self.felled_rev || game.cover.rev() != self.cover_rev || cell != self.cover_cell {
            (self.felled_rev, self.cover_rev, self.cover_cell, self.cover_tiles) = (game.felled.rev(), game.cover.rev(), cell, game.cover.tiles.len());
            let mut keys;
            (keys, self.trees) = wanted(&self.inp, &self.layout, row, ground.as_ref(), game, [eye[0], eye[2]], self.live.len());
            keys.extend((0..self.layout.active.len() as u64).map(|i| LINE | self.layout.line_rev << 16 | i));
            changes = self.live.retarget(&keys);
            self.row = row;
            self.game_terrain = ground.unwrap_or_default();
        }
        let (inp, layout) = (&self.inp, &self.layout);
        let chunks = game.streamer.as_ref().map(|s| &s.chunks);
        let ground_terrain = game.streamer.as_ref().map(|s| &*s.terrain);
        changes.extend(self.live.fill(&mut self.renderer, &mut |k| want(inp, layout, chunks, &game.felled, &game.cover, ground_terrain, &cuts, k), LIVE_PER_FRAME));
        let pose = game_pose(&game.car.vehicle.transform);
        let chunks = game.streamer.as_ref().map(|s| &s.chunks);
        self.set_car_pose(pose, chunks);
        self.pose_wheels(game);
        self.set_lamps(game);
        self.pose_ghost(game);
        self.pose_players(game);
        self.run_game_effects(game);
        if let (Some(sp), Some(streamer)) = (&game.spectators, &game.streamer) {
            let rows = crowd_rows(sp, &|x, z| streamer.terrain.bake.height(x, z) as f64, &game.world);
            self.renderer.set_crowd(&rows);
        }
        self.renderer.set_stock_hidden(&game.systems.yard.hidden());
        if let Some(frozen) = &self.frozen {
            self.renderer.set_crowd(&frozen.crowd);
            self.renderer.set_stock_hidden(&frozen.yard_hidden);
        }
        let cockpit = game.in_cockpit() && self.eye.is_none() && self.cam.is_none();
        if let Some(car) = self.renderer.car_mut() {
            car.body_hidden = game.debug_overlay || cockpit;
            car.wheels_hidden = cockpit;
        }
        let shapes = game.debug_overlay.then(|| {
            let mut lines = game::debug_draw::arrows(&game.car);
            let mut triangles = Vec::new();
            if let Some(streamer) = &game.streamer {
                triangles = game::debug_draw::tile_fills(&game.car, streamer);
                lines.extend(game::debug_draw::tile_borders(&game.car, streamer));
            }
            triangles.extend(game::debug_draw::hull(&game.car));
            (triangles, lines)
        });
        self.renderer.set_debug(shapes.as_ref().map(|(t, l)| (&t[..], &l[..])));
        self.apply_weather(game);
        self.pose_cockpit(game, &view.transform, cockpit);
        params::set_time(&mut self.params, self.frozen.as_ref().map_or(seconds, |f| f.seconds));
        self.renderer.set_params(&self.params);
        self.renderer.frame(&cam, &changes, enc);
    }

    /// The last drawn frame as a state file (see `state.rs`).
    pub fn capture(&self, game: &Game, seconds: f32) -> Value {
        let wheels: Vec<[f32; 6]> = self.renderer.car().map_or_else(Vec::new, |c| c.wheels.iter().map(|w| [w.hub[0], w.hub[1], w.hub[2], w.steer, w.spin, w.lean]).collect());
        let crowd = match (&game.spectators, &game.streamer) {
            (Some(sp), Some(st)) => crowd_rows(sp, &|x, z| st.terrain.bake.height(x, z) as f64, &game.world),
            _ => Vec::new(),
        };
        let felled: Vec<(u32, [f32; 12])> = game.felled.poses().map(|(id, t)| (id, crate::state::xf_to_list(t))).collect();
        serde_json::json!({
            "car": game::fitting::car_id(game),
            "model": game::fitting::drawn_car(game),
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

    /// `--eye=ex,ez,tx,tz[,h,fov]`: looks from `h` m over the ground at (ex, ez) toward (tx, tz) and parks the car 30 m behind the camera, with the crowds placed around it.
    pub fn aim_at_crowd(&mut self, game: &mut Game, spec: &str) -> Result<(), String> {
        let v: Vec<f32> = spec.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if v.len() < 4 {
            return Err("--eye wants ex,ez,tx,tz[,h,fov]".into());
        }
        let ground = |game: &Game, x: f32, z: f32| game.streamer.as_ref().map_or(0.0, |s| s.terrain.bake.height(x as f64, z as f64) as f32);
        let eye = Vec3::new(v[0], ground(game, v[0], v[1]) + v.get(4).copied().unwrap_or(2.0), v[1]);
        let target = Vec3::new(v[2], eye.y - 1.0, v[3]);
        let z = (eye - target).normalize();
        let x = Vec3::Y.cross(z).normalize();
        let mut f = [0.0; 15];
        f[..9].copy_from_slice(&[x, z.cross(x), z].map(|c| c.to_array()).concat());
        f[9..12].copy_from_slice(&eye.to_array());
        f[12] = v.get(5).copied().unwrap_or(66.0);
        f[13] = self.clip[0];
        f[14] = self.clip[1];
        self.eye = Some(f);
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
        let Some(car) = self.renderer.car_mut() else { return };
        car.lamps = render::Lamps {
            head: game.lamps.0.clone(),
            tail: game.lamps.1.clone(),
            head_level: levels.head,
            tail_level: levels.tail,
            look: render::LampLook::from_config(&game.config),
        };
        car.width = width;
        car.cone = render::Cone::new(&game.config, &game_pose(&game.car.vehicle.transform), width, game.headlight_amount());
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

    /// Hands the weather's fog, light, sky, sway and falling particles to the renderer.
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
        match self.game_fx.replace((tick, [0.0; 12])).filter(|_| !fresh) {
            Some((t0, _)) if tick > t0 && tick - t0 <= 8 => {
                let (wheels, car) = game_effect_inputs(game);
                if let Some(fx) = self.renderer.effects_mut() {
                    fx.fx.pipes = game.exhaust.iter().map(|p| glam::Vec4::from(*p)).collect();
                    fx.fx.smoke_local = Vec3::from(game.smoke_local);
                    let wet = game.systems.shown == "storm";
                    fx.fx.tick((tick - t0) as f64 / 60.0, &wheels, &car, wet);
                }
            }
            Some((t0, _)) if tick == t0 => {}
            _ => {
                if let Some(fx) = self.renderer.effects_mut() {
                    fx.fx = render::Effects::new();
                }
            }
        }
    }

    /// Puts the cockpit interior at the camera, lit like the car, with its steering wheel following the front wheels' real angle.
    fn pose_cockpit(&mut self, game: &Game, eye: &gdcompat::Transform3D, shown: bool) {
        let light = self.renderer.car().map(|c| c.light).unwrap_or_default();
        let Some(c) = self.renderer.cockpit_mut() else { return };
        c.visible = shown;
        if !shown {
            return;
        }
        c.pose = game_pose(eye);
        c.light = light;
        c.wheels[0] = render::cockpit::wheel_pose(game.car.steering as f32, game.config.f64("cockpit_steer_ratio") as f32);
    }

    /// Places the pace ghost at its point on the route with its faked suspension, lean and drift, lit like the player's car; hidden outside a stage.
    fn pose_ghost(&mut self, game: &Game) {
        use game::world_systems::run::game::{ghost_motion, ghost_tune};
        let light = self.renderer.car().map(|c| c.light).unwrap_or_default();
        let now = ghost_motion(game);
        let Some(ghost) = self.renderer.ghost_mut() else { return };
        ghost.visible = now.is_some();
        let Some((clock, motion)) = now else { return };
        // A clock that went back or leapt is a new stage: the body starts again at rest.
        let mut dt = clock - self.ghost_clock;
        if !(0.0..0.5).contains(&dt) {
            (self.ghost_body, dt) = (Default::default(), 0.0);
        }
        self.ghost_clock = clock;
        let (min_y, radius) = (ghost.min_y, self.ghost_mounts.first().map_or(0.3, |m| m.radius));
        let hubs: Vec<[f32; 3]> = self.ghost_mounts.iter().map(|m| m.hub).collect();
        let drawn = self.ghost_body.step(dt as f32, motion, &hubs, radius, |x, z| game.ground_height(x as f64, z as f64) as f32, ghost_tune(game));
        ghost.pose = drawn.pose;
        // The model's lowest point sits on the ground.
        ghost.pose[10] -= min_y;
        ghost.light = light;
        for ((w, m), lift) in ghost.wheels.iter_mut().zip(&self.ghost_mounts).zip(drawn.lift) {
            w.hub = [m.hub[0], m.hub[1] + lift, m.hub[2]];
            w.steer = if m.front { drawn.steer } else { 0.0 };
            w.spin = drawn.spin;
        }
    }

    /// Places the other players' ghost cars where their latest poses put them.
    pub fn pose_players(&mut self, game: &Game) {
        let now = platform::now_ms() / 1000.0;
        let light = self.renderer.car().map(|c| c.light).unwrap_or_default();
        for id in self.renderer.player_ids() {
            let pose = game.systems.remote.get(&id).and_then(|t| t.at(now));
            let Some(car) = self.renderer.player_ghost_mut(&id) else { continue };
            car.visible = pose.is_some();
            let Some(p) = pose else {
                self.player_spin.remove(&id);
                continue;
            };
            let r = glam::Mat3::from_quat(glam::Quat::from_xyzw(p.rot[0], p.rot[1], p.rot[2], p.rot[3]).normalize());
            let (x, y, z) = (r.x_axis, r.y_axis, r.z_axis);
            car.pose = [x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z, p.pos[0], p.pos[1], p.pos[2]];
            car.light = light;
            let spin = self.player_spin.entry(id).or_insert((now, 0.0));
            // The tyre reaches the model's lowest point, so that gap is its radius.
            let radius = car.wheels.first().map_or(0.3, |w| w.hub[1] - car.min_y).max(0.1);
            let dt = (now - spin.0).clamp(0.0, 0.5) as f32;
            *spin = (now, (spin.1 - p.speed * dt / radius) % std::f32::consts::TAU);
            for w in &mut car.wheels {
                w.steer = if w.hub[2] < 0.0 { p.steer } else { 0.0 };
                w.spin = spin.1;
            }
        }
    }

    /// Shows another player's car as a see-through ghost under their peer id (`None` removes it).
    pub fn set_player_ghost_source(&mut self, id: &str, car: Option<&CarSource>) -> Result<(), String> {
        self.renderer.set_player_ghost(id, car, GHOST_ALPHA)
    }

    /// Peer ids of the other players' ghost cars now loaded.
    pub fn player_ghost_ids(&self) -> Vec<String> {
        self.renderer.player_ids()
    }

    /// Shows `car` as the see-through pace ghost (`None` removes it).
    pub fn set_ghost_source(&mut self, car: Option<&CarSource>) -> Result<(), String> {
        self.ghost_mounts = car.map(|c| c.wheels.clone()).unwrap_or_default();
        self.ghost_body = Default::default();
        self.renderer.set_ghost(car, GHOST_ALPHA)
    }

    fn set_car_pose(&mut self, pose: [f32; 12], chunks: Option<&Chunks>) {
        let near = chunks.map(|c| chunks_near(c, [pose[9] as f64, pose[11] as f64], CAR_REACH_M));
        let shadow = Shadow::drape(&pose, self.footprint, SHADOW_SOFT_M, SHADOW_ALPHA, SHADOW_FADE_M, |x, z| drawn_height(near.as_deref(), &self.inp.bake, x, z));
        if let Some(car) = self.renderer.car_mut() {
            car.pose = pose;
            car.shadow = shadow;
        }
    }

    /// `settle` for a live game: frames of its current state until every queued upload has landed.
    pub fn settle_game(&mut self, gpu: &Gpu, game: &Game) {
        if let Some(st) = &game.streamer {
            let mut n = [0usize; 4];
            for (l, _) in st.chunks.keys() { n[*l as usize] += 1; }
        }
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

    /// The batches that drew anything in the last frame, by pipeline: the counterpart of the Godot report's per-node list.
    pub async fn breakdown(&self, t_s: f64) -> Value {
        let counts = self.renderer.read_counts().await;
        let mut by_owner = serde_json::Map::new();
        let mut draws = 0;
        for (b, n) in counts.iter().enumerate().filter(|(_, n)| **n > 0) {
            let batch = &self.renderer.batches.list[b];
            let name = match batch.kind {
                render::batches::Kind::Terrain(l) => format!("Terrain.{l}"),
                render::batches::Kind::Mesh => format!("{:?}", batch.pipe),
            };
            let cur = by_owner.get(&name).and_then(Value::as_u64).unwrap_or(0);
            by_owner.insert(name, json!(cur + *n as u64));
            draws += 1;
        }
        json!({ "draws": draws, "t_s": t_s, "by_owner": by_owner })
    }
}

pub struct Options {
    pub fixed: bool,
    pub ticks: usize,
}


pub fn device_info(gpu: &Gpu, web: bool) -> Value {
    json!({ "os": if web { "web" } else { std::env::consts::OS }, "model": gpu.adapter_name, "web": web, "gl": gpu.gl })
}

/// For each drawn wheel mount, the physics wheel it shows: the nearest hardpoint (top view) not already taken, so no two drawn wheels ever share one. Reads only authored positions, never a pose that is rewritten each frame.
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

#[cfg(test)]
mod tests {

    #[test]
    fn ground_keys_round_trip_level_coord_and_a_16_bit_tag() {
        let k = ground_key(2, [-7, 12], 0xBEEF);
        assert_eq!(ground_of(k & !KIND_MASK), (2, [-7, 12]));
        assert_eq!(ground_tag(k & !KIND_MASK), 0xBEEF);
        assert_eq!(k & KIND_MASK, TERRAIN);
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
        let Ok(scene) = std::fs::read(format!("{root}/car.tscn.tapn")) else { return };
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
        let Ok(scene) = std::fs::read(format!("{root}/car.tscn.tapn")) else { return };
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
        if !std::path::Path::new(&paths.assets).join(CAR_SCENE).exists() {
            return;
        }
        for car in &config::Catalogue::authored().cars {
            let id = car.get("id").and_then(config::Value::as_str).unwrap();
            let source = pollster::block_on(load_car_source(&paths, id)).unwrap_or_else(|e| panic!("car {id}: {e}"));
            assert_eq!(source.wheels.len(), 4, "car {id}");
            assert!(source.parts.iter().any(|p| !p.wheel && !p.vertices.is_empty()), "car {id} has no body mesh");
        }
    }

    #[test]
    fn horizon_sinks_only_inside_covered_cells() {
        let mut cut = vec![0u8; HORIZON_CELLS * HORIZON_CELLS];
        for (x, z) in [(5, 5), (6, 5), (5, 6), (6, 6)] {
            cut[z * HORIZON_CELLS + x] = 1;
        }
        let sunk = sunk_vertices(Some(&cut));
        assert_eq!(sunk.iter().filter(|s| **s).count(), 1);
        assert!(sunk[6 * (HORIZON_CELLS + 1) + 6]);
        assert!(sunk_vertices(None).is_empty());
    }

    #[test]
    fn sheets_pad_to_one_size_and_report_their_share() {
        let a = Texture::rgba8("a", 2, 2, vec![255; 16]);
        let b = Texture::rgba8("b", 4, 4, vec![255; 64]);
        let (out, scales) = padded_sheets(&[a, b]);
        assert!(out.iter().all(|t| (0..SHEET_LEVELS).all(|n| (t[n].width, t[n].height) == (32 >> n, 32 >> n))));
        assert_eq!(scales, [2.0 / 32.0, 4.0 / 32.0]);
        assert_eq!(out[0][0].pixels[8..16], [0; 8]);
    }

    #[test]
    fn shrunk_sheets_keep_their_coverage() {
        // Every other column solid: a plain average would be half-clear everywhere.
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
}

#[cfg(test)]
mod slot_tests {
    #[test]
    fn every_near_tile_the_planner_keeps_has_a_gpu_slot() {
        let s = terrain::Settings::default();
        let (tile, reach) = (s.near_tile_m, terrain::planner::NEAR_REACH_M + terrain::planner::NEAR_KEEP_MARGIN_M);
        let span = (reach / tile) as i64 + 2;
        // The car at a few spots inside one tile; a tile counts if its nearest point is in reach.
        for here in [[0.0, 0.0], [tile / 2.0, 0.0], [tile / 2.0, tile / 2.0], [7.0, 3.0]] {
            let gap = |t: i64, p: f64| (p - p.clamp(t as f64 * tile, (t + 1) as f64 * tile)).abs();
            let kept = (-span..span).flat_map(|x| (-span..span).map(move |z| (x, z))).filter(|&(x, z)| gap(x, here[0]).hypot(gap(z, here[1])) <= reach).count();
            assert!(kept <= super::TERRAIN_SLOTS[0] as usize, "{kept} tiles");
        }
    }
}
