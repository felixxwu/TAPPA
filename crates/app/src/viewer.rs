//! The Godot-free viewer: loads the level's neutral files, builds what the renderer draws, and flies the recorded camera path.

use crate::perf::Perf;
use crate::stream::{Keys, Live, Want};
use assets::bake::LevelBake;
use assets::buildings::{self, Building};
use assets::camera::{self, CameraPath};
use assets::geometry::{self, Chunk, Geometry};
use assets::scene::Scene;
use assets::texture::Texture;
use glam::{Mat4, Vec3};
use render::car::{CarSource, Shadow, WheelSpec};
use render::params::{self, Look};
use render::post::Grade;
use render::{props, Beacons, PropsSource};
use render::{Assets, Camera, Config, Gpu, Instance, Material, MeshSource, Pipe, Renderer, TerrainLevel, Vertex};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use game::Game;

const SPECTATORS_SCENE: &str = "models/spectators/spectators.glb.tapn";
const LEVEL: &str = "hafren_5km";
const LOG_CLEAR_M: f32 = 7.0;
const TELEPORT_TINT: [f32; 3] = [1.0, 0.8269, 0.2127];
const SHOP_TINT: [f32; 3] = [0.45, 0.12, 0.5];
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
const CAR_SCENE: &str = "car.tscn.tapn";
const SHADOW_ALPHA: f32 = 0.55;
const SHADOW_SOFT_M: f32 = 0.3;
const SHADOW_FADE_M: f32 = 6.0;
const PRIME_TICKS: usize = 240;
const WHEEL_GRIP_SLIDE_MPS: f32 = 2.0;
const GRAVEL_RUT_STRENGTH: f32 = 0.6;
const FRAME_RANGE_M: f32 = 16.0;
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
    geo: Geometry,
    bake: LevelBake,
    path: CameraPath,
    buildings: Vec<Building>,
    textures: Vec<Texture>,
    sheets: Vec<Texture>,
    sky: Texture,
    car: CarSource,
    props: PropsSource,
    ground_ao: Texture,
    yard: Vec<game::yard::YardCar>,
}

fn tree_source(kind: &str) -> String {
    if kind.contains('/') {
        format!("tools/{kind}")
    } else {
        format!("textures/{kind}")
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
        format!("{a}/{}", geometry::FILE),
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
    let (bake_raw, geo_raw, path_raw, buildings_raw, json, crowd_raw, car_scene, sky_raw, atlas_raw) = (next(), next(), next(), next(), next(), next(), next(), next(), next());
    let ground_raw: Vec<_> = GROUND_TEXTURES.iter().map(|_| next()).collect();
    let path = CameraPath::load(&path_raw?).map_err(|e| format!("camera path: {e}"))?;
    let geo = Geometry::load(&geo_raw?).map_err(|e| format!("geometry: {e}"))?;
    let bake = LevelBake::load(bake_raw.as_ref().map_err(String::clone)?).map_err(|e| format!("bake: {e}"))?;
    let buildings = buildings::parse_bin(&buildings_raw?)?;
    let tex = |source: &str, raw: Result<Vec<u8>, String>| Texture::load(&raw?).map_err(|e| format!("{source}: {e}"));
    let mut textures = Vec::new();
    for (source, raw) in GROUND_TEXTURES.iter().zip(ground_raw) {
        textures.push(tex(source, raw)?);
    }
    textures.push(tex(ATLAS, atlas_raw)?);
    let sky = tex(SKY, sky_raw)?;
    let car_id = car.unwrap_or(&path.car);
    let (scene_bytes, tree_raw) = (car_scene?, {
        let tree_paths: Vec<String> = bake.tree_kinds.iter().map(|k| format!("{a}/{}.tapn", tree_source(k))).collect();
        platform::load_many(&tree_paths).await
    });
    let mut sheets = Vec::new();
    for (kind, raw) in bake.tree_kinds.iter().zip(tree_raw) {
        sheets.push(tex(&tree_source(kind), raw)?);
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
    let ground_ao = ground_ao(&bake, &buildings, json.as_ref().ok().and_then(|j| serde_json::from_slice(j).ok()).as_ref());
    Ok(Inputs { geo, bake, path, buildings, textures, sheets, sky, car, props, ground_ao, yard: yard.0 })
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
        Some(m) => render::car::wheel_matrix(&render::car::WheelPose { hub: m.hub, steer: 0.0, spin: 0.0 }),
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
            "start_line" => continue,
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

/// Fences, hedges, log piles and beacons from the level's save; none if the save is not shipped beside the bake.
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
        let mesh = props::log_pile(i + 1, i % 2 == 1, rows as i32, base as i32, 4.0, 0.16, sections as i32, &rows3);
        meshes.push(props::PropMesh::new(props::Surface::Bark, mesh, TREE_DRAW_M));
    }
    let spots = |key: &str| xz(&data[key]).into_iter().map(|(x, z)| props::beacon_spot(x, height(x, z), z)).collect();
    let beacons = vec![Beacons { tint: TELEPORT_TINT, spots: spots("teleports") }, Beacons { tint: SHOP_TINT, spots: spots("shops") }];
    PropsSource { meshes, beacons, ..PropsSource::default() }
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

async fn load_car(root: &str, id: &str, scene_bytes: &[u8]) -> Result<CarSource, String> {
    let spec = wheel_spec(id)?;
    let scene = Scene::load(scene_bytes).map_err(|e| format!("car scene: {e}"))?;
    let body = body_node(&scene, id).ok_or_else(|| format!("car scene has no body for {id}"))?.to_string();
    let mut wanted = Vec::new();
    render::car::from_scene(&scene, &body, &spec, |t| {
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
    render::car::from_scene(&scene, &body, &spec, |t| loaded.get(t).cloned())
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

/// The tree sheets share one array texture, so each is stretched to the tallest and padded clear to the widest.
fn padded_sheets(sheets: &[Texture]) -> (Vec<Texture>, Vec<f32>) {
    let w = sheets.iter().map(|t| t.width).max().unwrap_or(1).max(1);
    let h = sheets.iter().map(|t| t.height).max().unwrap_or(1).max(1);
    let mut out = Vec::new();
    let mut scales = Vec::new();
    for t in sheets {
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            let sy = y * t.height / h;
            let src = (sy * t.width * 4) as usize;
            let dst = (y * w * 4) as usize;
            let n = (t.width * 4) as usize;
            px[dst..dst + n].copy_from_slice(&t.pixels[src..src + n]);
        }
        out.push(Texture::rgba8(&t.source, w, h, px));
        scales.push(t.width as f32 / w as f32);
    }
    (out, scales)
}

fn tuft_mesh(geo: &Geometry, i: usize) -> Option<MeshSource> {
    let pos = geo.tuft_floats(i, "vertex");
    let count = pos.len() / 3;
    if count == 0 {
        return None;
    }
    let (normal, color, uv) = (geo.tuft_floats(i, "normal"), geo.tuft_floats(i, "color"), geo.tuft_floats(i, "uv"));
    let vertices = (0..count)
        .map(|k| Vertex {
            pos: [pos[k * 3], pos[k * 3 + 1], pos[k * 3 + 2]],
            u: uv.get(k * 2).copied().unwrap_or(0.0),
            normal: if normal.len() >= count * 3 { [normal[k * 3], normal[k * 3 + 1], normal[k * 3 + 2]] } else { [0.0, 1.0, 0.0] },
            v: uv.get(k * 2 + 1).copied().unwrap_or(0.0),
            color: if color.len() >= count * 4 { [color[k * 4], color[k * 4 + 1], color[k * 4 + 2], color[k * 4 + 3]] } else { [1.0; 4] },
        })
        .collect();
    let index: Vec<u32> = geo.tuft_indices(i).into_iter().map(|v| v as u32).collect();
    let index = if index.is_empty() { (0..count as u32).collect() } else { index };
    Some(MeshSource { vertices, lods: vec![index], pipe: Pipe::Cover })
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
    MeshSource { vertices, lods: vec![(0..n).collect()], pipe: Pipe::Tree }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A baked building as LevelBuildings._convert: winding and V flipped for Godot, darkened toward the ground.
fn building_mesh(b: &Building) -> MeshSource {
    let mut vertices = Vec::new();
    for t in (0..b.p.len() / 3).step_by(3) {
        for k in [t, t + 2, t + 1] {
            let y = b.p[k * 3 + 1];
            let shade = 1.0 - BUILDING_BASE_DARK * (1.0 - smoothstep(0.0, BUILDING_BASE_HEIGHT_M, y));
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
    MeshSource { vertices, lods: vec![(0..n).collect()], pipe: Pipe::Prop }
}

/// (road weight, tarmac weight) under a point, read from the nearest road-frame texel as LevelData.surface_at does.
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
            let pos = xf.xform(v.wheels[i].position);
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

fn surface(b: &LevelBake, x: f32, z: f32) -> (f32, f32) {
    let n = b.frame_n as usize;
    let cell = b.size as f32 / (n - 1) as f32;
    let at = |v: f32| ((v + b.size as f32 / 2.0) / cell).round().clamp(0.0, n as f32 - 1.0) as usize;
    let o = (at(z) * n + at(x)) * 4;
    let t = &b.frame[o..o + 4];
    let across = (t[0] as f32 / 255.0 * 2.0 - 1.0) * FRAME_RANGE_M;
    let half = t[1] as f32 / 255.0 * FRAME_RANGE_M;
    (1.0 - smoothstep(half - 0.5, half + 0.5, across.abs()), (t[3] >> 4) as f32 / 15.0)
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

/// Height of the surface the streamer draws (LevelStreamer.height_at): the finest built chunk under the point, else the baked grid.
fn drawn_height(chunks: Option<&Chunks>, bake: &LevelBake, x: f32, z: f32) -> f32 {
    let Some(chunks) = chunks else { return ground(bake, x, z) };
    let (xd, zd) = (x as f64, z as f64);
    let found = [0u8, 1, 2].into_iter().find_map(|level| {
        chunks.values().find(|c| {
            let j = &c.job;
            j.level as u8 == level
                && (xd - j.origin[0] as f64) >= 0.0
                && (xd - j.origin[0] as f64) < j.size_m
                && (zd - j.origin[1] as f64) >= 0.0
                && (zd - j.origin[1] as f64) < j.size_m
        })
    });
    match found {
        Some(c) => terrain::mesh_height(&c.heights, c.job.stride, c.job.halo, c.job.origin, c.job.size_m, xd, zd) as f32,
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

/// Where a baked building or shop stands: its rows in the world, or none for a start line.
fn building_rows(head: &Value, bake: &LevelBake) -> Option<[[f32; 4]; 3]> {
    let f = |k: &str| head[k].as_f64().unwrap_or(0.0) as f32;
    let h = |x: f32, z: f32| ground(bake, x, z);
    match head["kind"].as_str().unwrap_or("") {
        "start_line" => None,
        "shop" => Some(yaw_rows(f("yaw"), [f("x"), h(f("x"), f("z")), f("z")])),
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
    tufts: Vec<Option<usize>>,
    card: usize,
    buildings: Vec<(usize, [[f32; 4]; 3])>,
    /// Mesh index of each baked start-line variant by seed, the shown rally's lines as (mesh, rows), and the poses they were made from.
    lines: BTreeMap<i64, usize>,
    active: Vec<(usize, [[f32; 4]; 3])>,
    active_from: Vec<game::world::LinePose>,
    line_rev: u64,
}

impl Layout {
    /// Follows the shown rally; true when its lines changed and the live set needs retargeting.
    fn sync_lines(&mut self, poses: &[game::world::LinePose]) -> bool {
        if self.active_from == poses {
            return false;
        }
        self.active = poses.iter().filter_map(|p| Some((*self.lines.get(&p.seed)?, yaw_rows(p.yaw as f32, [p.x as f32, p.y as f32, p.z as f32])))).collect();
        self.active_from = poses.to_vec();
        self.line_rev += 1;
        true
    }
}

fn assemble(inp: &mut Inputs) -> Result<(Assets, Layout), String> {
    let geo = &inp.geo;
    let mut a = Assets::default();
    let mut levels = BTreeMap::new();
    let mut first = BTreeMap::new();
    for c in geo.chunks.iter().filter(|c| c.level <= 3) {
        first.entry(c.level).or_insert(c);
    }
    // Batches draw in this order: near ground first, so the coarser levels underneath fail the depth test before shading.
    for c in first.into_values() {
        let count = c.vertex.len() / 3;
        let index = geo.indices.get(&c.n).ok_or("a chunk has no index list")?;
        levels.insert(c.level, a.terrain.len());
        a.terrain.push(TerrainLevel { vertex_count: count as u32, vertex_bytes: count as u32 * render::TERRAIN_VERTEX_BYTES, indices: index.iter().map(|&i| i as u32).collect(), slots: 0 });
    }
    for c in geo.chunks.iter().filter(|c| c.level <= 3) {
        if c.vertex.len() / 3 != a.terrain[levels[&c.level]].vertex_count as usize {
            return Err("chunks of one level differ in vertex count".into());
        }
    }
    for s in &geo.samples {
        let mut per = vec![0u32; a.terrain.len()];
        for &i in &s.chunks {
            if let Some(&l) = levels.get(&geo.chunks[i].level) {
                per[l] += 1;
            }
        }
        for (t, n) in a.terrain.iter_mut().zip(per) {
            t.slots = t.slots.max(n + 2);
        }
    }
    let tufts: Vec<Option<usize>> = (0..geo.tufts.len())
        .map(|i| {
            tuft_mesh(geo, i).map(|m| {
                a.meshes.push(m);
                a.meshes.len() - 1
            })
        })
        .collect();
    a.meshes.push(star_card());
    let card = a.meshes.len() - 1;
    let mut placed = Vec::new();
    let mut lines = BTreeMap::new();
    for b in &inp.buildings {
        if let Some(rows) = building_rows(&b.head, &inp.bake) {
            a.meshes.push(building_mesh(b));
            placed.push((a.meshes.len() - 1, rows));
        } else if let Some(seed) = b.head["seed"].as_i64().filter(|_| b.head["kind"].as_str() == Some("start_line")) {
            a.meshes.push(building_mesh(b));
            lines.insert(seed, a.meshes.len() - 1);
        }
    }

    let frame = Texture::rgba8("road frame", inp.bake.frame_n, inp.bake.frame_n, inp.bake.frame.clone());
    let mut textures = std::mem::take(&mut inp.textures);
    let atlas = textures.pop().ok_or("no atlas")?;
    textures.push(frame);
    textures.push(atlas);
    textures.push(inp.ground_ao.clone());
    let first_sheet = textures.len();
    let (sheets, scales) = padded_sheets(&inp.sheets);
    textures.extend(sheets);
    a.material = Material {
        params: params::table(&Look {
            frame_size_m: inp.bake.size as f32,
            frame_n: inp.bake.frame_n as f32,
            tree_draw_m: TREE_DRAW_M,
            tree_fade_m: TREE_FADE_M,
            fog_end_m: FOG_END_M,
            fog_curve: FOG_CURVE,
            trees: inp.bake.tree_kinds.iter().zip(&scales).map(|(k, s)| (tree_tint(k), *s)).collect(),
        }),
        slots: [Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6)],
        layers: (first_sheet..textures.len()).collect(),
    };
    a.textures = textures;
    let vertex_counts = a.terrain.iter().map(|t| t.vertex_count as usize).collect();
    Ok((a, Layout { levels, vertex_counts, terrain_ids: Vec::new(), mesh_ids: Vec::new(), tufts, card, buildings: placed, lines, active: Vec::new(), active_from: Vec::new(), line_rev: 0 }))
}

fn chunk_origin(c: &Chunk) -> [f32; 2] {
    let size = if c.level == 0 { NEAR_TILE_M } else { CHUNK_M };
    [c.coord[0] as f32 * size, c.coord[1] as f32 * size]
}

/// A chunk's vertices as the terrain shader reads them, centred on the chunk's own middle; also returns that centre in the world.
fn pack_chunk(c: &Chunk, cut: Option<&Vec<u8>>) -> (Vec<u8>, [f32; 2]) {
    let sunk = sunk_vertices(cut);
    let count = c.vertex.len() / 3;
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for v in c.vertex.chunks_exact(3) {
        lo = [lo[0].min(v[0]), lo[1].min(v[2])];
        hi = [hi[0].max(v[0]), hi[1].max(v[2])];
    }
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let stride = (c.color.len() / count.max(1)).max(3);
    let mut out: Vec<[f32; 4]> = Vec::with_capacity(count * 3);
    for i in 0..count {
        let (v, uv, uv2) = (&c.vertex[i * 3..i * 3 + 3], &c.uv[i * 2..i * 2 + 2], &c.uv2[i * 2..i * 2 + 2]);
        out.push([v[0] - mid[0], v[1] - sink(&sunk, i), v[2] - mid[1], uv[0]]);
        out.push([c.color[i * stride], c.color[i * stride + 1], c.color[i * stride + 2], if stride > 3 { c.color[i * stride + 3] } else { 1.0 }]);
        out.push([uv[1], uv2[0], uv2[1], 0.0]);
    }
    let o = chunk_origin(c);
    (bytemuck::cast_slice(&out).to_vec(), [o[0] + mid[0], o[1] + mid[1]])
}

fn camera_at(f: &[f32], aspect: f32, batches: u32) -> (Camera, [f32; 3]) {
    let col = |i: usize, w: f32| Vec3::new(f[i], f[i + 1], f[i + 2]).extend(w);
    let eye = Vec3::new(f[9], f[10], f[11]);
    let view = Mat4::from_cols(col(0, 0.0), col(3, 0.0), col(6, 0.0), col(9, 1.0)).inverse();
    let vp = Mat4::perspective_rh(f[12].to_radians(), aspect, f[13], f[14]) * view;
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
    /// Free camera for shots (`--eye`): a camera-path row of 15 floats used instead of the game's.
    pub eye: Option<[f32; 15]>,
    wheels: Vec<([f32; 3], f32, f32)>,
    fx_tick: Option<usize>,
    game_fx: Option<(i64, [f32; 12])>,
    fx_swaps: u32,
    felled_rev: u32,
    cover_rev: u32,
    cover_cell: [i64; 2],
    cover_tiles: usize,
    game_terrain: Keys,
    pub clip: [f32; 2],
    sample: usize,
    row: i64,
    trees: usize,
    cargo_id: String,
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
        let renderer = Renderer::with_config(&gpu.device, &gpu.queue, &assets, Config { width, height, ..Config::default() })?;
        layout.terrain_ids = (0..assets.terrain.len()).map(|l| renderer.batches.terrain_id(l)).collect();
        layout.mesh_ids = (0..assets.meshes.len()).map(|m| renderer.batches.mesh_id(m)).collect();
        let mut renderer = renderer;
        renderer.set_sky(&inp.sky)?;
        renderer.set_props(&inp.props)?;
        renderer.set_car(&inp.car)?;
        let vr = &inp.path.config["virtual_resolution"];
        let virtual_resolution = [vr[0].as_f64().unwrap_or(480.0) as f32, vr[1].as_f64().unwrap_or(360.0) as f32];
        renderer.set_post(virtual_resolution, &Grade::default());
        let footprint = car_footprint(&inp.car);
        let wheels = render::effects::wheel_layout(&inp.car);
        renderer.set_effects();
        let live = Live::new(renderer.instance_capacity());
        let path = &inp.path.camera;
        let clip = [path.get(13).copied().unwrap_or(0.1), path.get(14).copied().unwrap_or(4000.0)];
        Ok(World { renderer, size: (width, height), inp, layout, live, params: assets.material.params, footprint, cam: None, eye: None, wheels, fx_tick: None, game_fx: None, fx_swaps: 0, felled_rev: 0, cover_rev: u32::MAX, cover_cell: [i64::MIN; 2], cover_tiles: 0, game_terrain: Keys::default(), clip, sample: usize::MAX, row: -2, trees: 0, cargo_id: String::new() })
    }

    /// Draws `car` from now on instead of the car the world was built with.
    pub fn set_car_source(&mut self, car: CarSource) -> Result<(), String> {
        self.renderer.set_car(&car)?;
        self.cargo_id.clear();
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

    /// "x,z,tx,tz" of the camera at `tick`: the pose format tools/level_view_capture.gd takes in CAP_POSES.
    pub fn pose(&self, tick: usize) -> String {
        let f = &self.inp.path.camera[tick.min(self.ticks() - 1) * 15..][..15];
        format!("{},{},{},{}", f[9], f[11], f[9] - f[6] * 50.0, f[11] - f[8] * 50.0)
    }

    pub fn dropped(&self) -> u32 {
        self.live.dropped
    }

    /// For the P overlay: the trees packed into the live set and the ground-cover tiles around the camera.
    pub fn scenery_counts(&self) -> (usize, usize) {
        (self.trees, if self.cover_rev != u32::MAX { self.cover_tiles } else { self.inp.geo.samples.get(self.sample).map_or(0, |s| s.cover.len()) })
    }

    fn nearest_sample(&self, at: [f32; 3]) -> usize {
        let d = |p: &[f64; 3]| (p[0] - at[0] as f64).powi(2) + (p[2] - at[2] as f64).powi(2);
        let samples = &self.inp.geo.samples;
        (0..samples.len()).min_by(|&a, &b| d(&samples[a].pos).total_cmp(&d(&samples[b].pos))).unwrap_or(0)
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

fn tuft_of(inp: &Inputs, layout: &Layout, layer: &str, far: bool) -> Option<usize> {
    let i = inp.geo.tufts.iter().position(|t| t.layer == layer && t.far == far)?;
    layout.tufts[i]
}

/// The keys to draw around `sample`, and how many of them are trees.
fn wanted(inp: &Inputs, layout: &Layout, sample: usize, row: i64, ground: Option<&Keys>, felled: Option<&game::trees::Felled>, cover: Option<(&game::cover::Cover, [f32; 2])>, cuts: &mut Cuts, size: usize) -> (Keys, usize) {
    let geo = &inp.geo;
    let mut keys = Keys::with_capacity_and_hasher(size, Default::default());
    let live = &geo.samples[sample];
    let mids: HashSet<[i64; 2]> = live.chunks.iter().map(|&i| &geo.chunks[i]).filter(|c| c.level == 1).map(|c| c.coord).collect();
    match ground {
        Some(g) => keys.extend(g),
        None => {
            let covered: HashSet<[i64; 2]> = live.chunks.iter().map(|&i| &geo.chunks[i]).filter(|c| c.level == 1 || c.level == 2).map(|c| c.coord).collect();
            for &i in &live.chunks {
                let c = &geo.chunks[i];
                if c.level == 3 {
                    let cut = horizon_cut(c.coord, |at| covered.contains(&at));
                    let key = TERRAIN | cut_tag(&cut) << 40 | i as u64;
                    cuts.insert(key, cut);
                    keys.insert(key);
                } else if c.level <= 2 && !(c.level == 2 && mids.contains(&c.coord)) {
                    keys.insert(TERRAIN | i as u64);
                }
            }
        }
    }
    if let Some((game_cover, eye)) = cover {
        game_cover_keys(inp, layout, game_cover, eye, &mut keys);
    }
    for &i in live.cover.iter().filter(|_| cover.is_none()) {
        let cover = &geo.cover[i];
        if tuft_of(inp, layout, &cover.layer, cover.far).is_some() {
            let reach = (COVER_REACH_M[cover.far as usize] as f64 + geo.sample_m).powi(2);
            for k in 0..cover.count as u64 {
                let at = &cover.data[k as usize * 12..];
                let (dx, dz) = (at[3] as f64 - live.pos[0], at[11] as f64 - live.pos[2]);
                if dx * dx + dz * dz <= reach {
                    keys.insert(COVER | (i as u64) << 24 | k);
                }
            }
        }
    }
    let trees = inp.bake.decoded_row(row);
    keys.extend(trees.iter().map(|&id| match felled {
        Some(f) if f.is_fallen(id as u32) => TREE | (f.rev() as u64 & 0xFFFF) << 24 | id as u64,
        _ => TREE | id as u64,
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
fn game_cover_keys(inp: &Inputs, layout: &Layout, cover: &game::cover::Cover, eye: [f32; 2], keys: &mut Keys) {
    for (&t, layers) in &cover.tiles {
        for (li, layer) in layers.iter().enumerate() {
            if tuft_of(inp, layout, &layer.key, layer.far).is_none() {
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

fn want(inp: &Inputs, layout: &Layout, chunks: Option<&HashMap<(u8, [i64; 2]), terrain::Chunk>>, felled: Option<&game::trees::Felled>, cover: Option<&game::cover::Cover>, cuts: &Cuts, key: u64) -> Want {
    let (geo, bake) = (&inp.geo, &inp.bake);
    let at = key & !KIND_MASK;
    let mesh = |m: usize| layout.mesh_ids[m];
    let rows12 = |f: &[f32]| [[f[0], f[1], f[2], f[3]], [f[4], f[5], f[6], f[7]], [f[8], f[9], f[10], f[11]]];
    let inst = |rows, mesh_id, draw_distance, custom| Instance { rows, mesh_id, draw_distance, lod_range: 0.0, custom };
    match key & KIND_MASK {
        TERRAIN if chunks.is_some() => chunks.and_then(|c| game_terrain(layout, c, cuts.get(&key), at)).unwrap_or_else(|| Want { instance: bytemuck::Zeroable::zeroed(), terrain: None }),
        TERRAIN => {
            let c = &geo.chunks[(at & 0xFF_FFFF_FFFF) as usize];
            let level = layout.levels[&c.level];
            let (bytes, mid) = pack_chunk(c, cuts.get(&key));
            let rows = translation([mid[0], -TERRAIN_DROP_M[c.level as usize], mid[1]]);
            Want { instance: Instance { lod_range: terrain_reach(c.level), ..inst(rows, layout.terrain_ids[level], 1.0e6, 0.0) }, terrain: Some((level, bytes)) }
        }
        COVER if key & GAME_COVER == GAME_COVER => {
            let (layer, k) = cover.and_then(|c| game_cover_at(c, at & !(1 << 59))).expect("a cover key outlived its tile");
            let m = tuft_of(inp, layout, &layer.key, layer.far).unwrap_or(0);
            let far = layer.far as usize;
            Want { instance: inst(rows12(&layer.data[k * 12..k * 12 + 12]), mesh(m), COVER_REACH_M[far], far as f32), terrain: None }
        }
        COVER => {
            let (layer, k) = ((at >> 24) as usize, (at & 0xFF_FFFF) as usize);
            let cover = &geo.cover[layer];
            let m = tuft_of(inp, layout, &cover.layer, cover.far).unwrap_or(0);
            let far = cover.far as usize;
            Want { instance: inst(rows12(&cover.data[k * 12..k * 12 + 12]), mesh(m), COVER_REACH_M[far], far as f32), terrain: None }
        }
        TREE => {
            let id = (at & 0xFF_FFFF) as usize;
            let mut rows = rows12(&bake.tree_xf[id * 12..id * 12 + 12]);
            if let Some(t) = felled.and_then(|f| f.pose(id as u32)) {
                rows = std::array::from_fn(|i| [t.basis.rows[i][0], t.basis.rows[i][1], t.basis.rows[i][2], [t.origin.x, t.origin.y, t.origin.z][i]]);
            }
            Want { instance: inst(rows, mesh(layout.card), TREE_DRAW_M, bake.tree_kind[id] as f32), terrain: None }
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

/// The streamer's near, mid and far chunks as live-set keys; a far chunk under a mid one at the same coord is left out, as in the recorded set.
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

/// Horizon cells (one per chunk, 1 = a finer mesh draws that chunk), from the chunk coords that have a mid or far mesh.
fn horizon_cut(block: [i64; 2], has_finer: impl Fn([i64; 2]) -> bool) -> Vec<u8> {
    let n = HORIZON_CELLS as i64;
    let cut: Vec<u8> = (0..n * n).map(|i| has_finer([block[0] * n + i % n, block[1] * n + i / n]) as u8).collect();
    if cut.contains(&1) { cut } else { Vec::new() }
}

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
    /// Records one frame of the camera at `tick`, bringing the live set to what the recording had there; `seconds` drives the sway.
    pub fn draw_tick(&mut self, tick: usize, seconds: f32, enc: &mut wgpu::CommandEncoder) {
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        let (cam, eye) = camera_at(&self.inp.path.camera[tick.min(self.ticks() - 1) * 15..][..15], aspect, self.renderer.batch_count());
        let (sample, row) = (self.nearest_sample(eye), self.tree_row(eye, None));
        let mut changes = Vec::new();
        if sample != self.sample || row != self.row {
            let mut cuts = Cuts::default();
            let keys;
            (keys, self.trees) = wanted(&self.inp, &self.layout, sample, row, None, None, None, &mut cuts, self.live.len());
            let (inp, layout) = (&self.inp, &self.layout);
            changes = self.live.update(&mut self.renderer, &keys, &mut |k| want(inp, layout, None, None, None, &cuts, k));
            (self.sample, self.row) = (sample, row);
        }
        self.pose_car(tick);
        self.run_effects(tick);
        params::set_time(&mut self.params, seconds);
        self.renderer.set_params(&self.params);
        self.renderer.frame(&cam, &changes, enc);
    }

    /// Replaces the sign text standing in the world.
    pub fn set_signs(&mut self, font: &ui::FontMetrics, signs: &[render::Sign]) {
        self.renderer.set_signs(font, signs);
    }

    /// Places the sat-nav arrow for the next frame (`None` hides it).
    pub fn set_arrow(&mut self, rows: Option<[f32; 12]>) {
        self.renderer.set_arrow(rows);
    }

    /// Records one frame of what `game` holds: its camera, its car and the ground its streamer has built; the grass comes from `game.cover`; trees and buildings come from the level files around the camera.
    pub fn draw_game(&mut self, game: &Game, seconds: f32, enc: &mut wgpu::CommandEncoder) {
        let Some(view) = game.view() else { return self.draw_tick(game.tick_no as usize, seconds, enc) };
        let (b, o) = (&view.transform.basis, view.transform.origin);
        let mut f = [b.column(0).x, b.column(0).y, b.column(0).z, b.column(1).x, b.column(1).y, b.column(1).z, b.column(2).x, b.column(2).y, b.column(2).z, o.x, o.y, o.z, view.fov, self.clip[0], self.clip[1]];
        if let Some(eye) = self.eye {
            f = eye;
        } else if let Some(mode) = &self.cam {
            f[..12].copy_from_slice(&car_cam(&game_pose(&game.car.vehicle.transform), mode));
        }
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        let (cam, eye) = camera_at(&f, aspect, self.renderer.batch_count());
        let (sample, row) = (self.nearest_sample(eye), self.tree_row(eye, game.streamer.as_ref().map(|s| &s.terrain.bake)));
        let cell = [(eye[0] / COVER_CELL_M).floor() as i64, (eye[2] / COVER_CELL_M).floor() as i64];
        let mut cuts = Cuts::default();
        let ground = game.streamer.as_ref().map(|s| ground_keys(&s.chunks, &s.horizon_cut, &s.holes, &self.layout, &mut cuts));
        let mut changes = Vec::new();
        let lines_changed = self.layout.sync_lines(game.level.as_ref().map_or(&[], |l| &l.active[..]));
        if lines_changed || sample != self.sample || row != self.row || ground.as_ref().is_some_and(|g| *g != self.game_terrain) || game.felled.rev() != self.felled_rev || game.cover.rev() != self.cover_rev || cell != self.cover_cell {
            (self.felled_rev, self.cover_rev, self.cover_cell, self.cover_tiles) = (game.felled.rev(), game.cover.rev(), cell, game.cover.tiles.len());
            let keys;
            (keys, self.trees) = wanted(&self.inp, &self.layout, sample, row, ground.as_ref(), Some(&game.felled), Some((&game.cover, [eye[0], eye[2]])), &mut cuts, self.live.len());
            let mut keys = keys;
            keys.extend((0..self.layout.active.len() as u64).map(|i| LINE | self.layout.line_rev << 16 | i));
            changes = self.live.retarget(&keys);
            (self.sample, self.row) = (sample, row);
            self.game_terrain = ground.unwrap_or_default();
        }
        let (inp, layout) = (&self.inp, &self.layout);
        let chunks = game.streamer.as_ref().map(|s| &s.chunks);
        changes.extend(self.live.fill(&mut self.renderer, &mut |k| want(inp, layout, chunks, Some(&game.felled), Some(&game.cover), &cuts, k), LIVE_PER_FRAME));
        let pose = game_pose(&game.car.vehicle.transform);
        let chunks = game.streamer.as_ref().map(|s| &s.chunks);
        self.set_car_pose(pose, chunks);
        self.pose_wheels(game);
        self.set_lamps(game);
        self.run_game_effects(game);
        if let (Some(sp), Some(streamer)) = (&game.spectators, &game.streamer) {
            let rows = crowd_rows(sp, &|x, z| streamer.terrain.bake.height(x, z) as f64, &game.world);
            self.renderer.set_crowd(&rows);
        }
        self.renderer.set_stock_hidden(&game.systems.yard.hidden());
        params::set_time(&mut self.params, seconds);
        self.renderer.set_params(&self.params);
        self.renderer.frame(&cam, &changes, enc);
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
        let id = game::fitting::car_id(game);
        if id != self.cargo_id {
            if let Err(e) = self.renderer.set_car_cargo(render::cargo::part(&id).as_ref()) {
                eprintln!("cargo {id}: {e}");
            }
            self.cargo_id = id;
        }
        let Some(car) = self.renderer.car_mut() else { return };
        car.cargo_visible = game.cargo_aboard();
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
        let Some(car) = self.renderer.car_mut() else { return };
        let mounts: Vec<[f32; 3]> = self.inp.car.wheels.iter().map(|m| m.hub).collect();
        for (pose, w) in car.wheels.iter_mut().zip(match_wheels(&mounts, &hardpoints)) {
            if let Some(p) = w.and_then(|w| poses.get(w)) {
                (pose.hub, pose.steer, pose.spin) = (p.hub, p.steer, p.spin);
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
                    fx.fx.tick((tick - t0) as f64 / 60.0, &wheels, &car, false);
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

    fn pose_car(&mut self, tick: usize) {
        let pose: [f32; 12] = self.inp.path.car_pose[tick.min(self.ticks() - 1) * 12..][..12].try_into().unwrap();
        self.set_car_pose(pose, None);
    }

    fn set_car_pose(&mut self, pose: [f32; 12], chunks: Option<&Chunks>) {
        let (hit, normal) = Shadow::ground_plane(&pose, self.footprint, SHADOW_SOFT_M, |x, z| drawn_height(chunks, &self.inp.bake, x, z));
        let shadow = Shadow::under(&pose, hit, normal, self.footprint, SHADOW_SOFT_M, SHADOW_ALPHA, SHADOW_FADE_M);
        if let Some(car) = self.renderer.car_mut() {
            car.pose = pose;
            car.shadow = shadow;
        }
    }

    fn car_pose_at(&self, tick: usize) -> [f32; 12] {
        self.inp.path.car_pose[tick.min(self.ticks() - 1) * 12..][..12].try_into().unwrap()
    }

    fn wheels_at(&self, tick: usize) -> Vec<render::Wheel> {
        let dt = 1.0 / self.hz() as f32;
        self.wheels_between(&self.car_pose_at(tick), &self.car_pose_at(tick.saturating_sub(1)), dt, None)
    }

    /// The wheel records for the car at `now`, with velocities from where it was `dt` seconds before at `before`.
    fn wheels_between(&self, now: &[f32; 12], before: &[f32; 12], dt: f32, chunks: Option<&Chunks>) -> Vec<render::Wheel> {
        let (m, m0) = (render::car::pose_matrix(now), render::car::pose_matrix(before));
        let right = m.transform_vector3(Vec3::X);
        self.wheels
            .iter()
            .map(|&(local, radius, width)| {
                let (c, c0) = (m.transform_point3(Vec3::from(local)), m0.transform_point3(Vec3::from(local)));
                let v = (c - c0) / dt;
                let (road, tarmac) = surface(&self.inp.bake, c.x, c.z);
                let slide = (v.dot(right) / WHEEL_GRIP_SLIDE_MPS).abs();
                render::Wheel { centre: [c.x, drawn_height(chunks, &self.inp.bake, c.x, c.z) + radius, c.z], radius, width, velocity: v.to_array(), in_contact: true, road, tarmac, grip_usage: slide, gravel_force: GRAVEL_RUT_STRENGTH }
            })
            .collect()
    }

    /// Steps the effects to `tick`; a jump replays the ticks before it so a still shot already has its trail.
    fn run_effects(&mut self, tick: usize) {
        let tick = tick.min(self.ticks() - 1);
        let from = match self.fx_tick {
            Some(t) if t == tick => return,
            Some(t) if t + 1 == tick => tick,
            _ => {
                if let Some(fx) = self.renderer.effects_mut() {
                    fx.fx = render::Effects::new();
                }
                tick.saturating_sub(PRIME_TICKS)
            }
        };
        let dt = 1.0 / self.hz() as f32;
        for t in from..=tick {
            let wheels = self.wheels_at(t);
            if let Some(fx) = self.renderer.effects_mut() {
                fx.fx.update(dt, &wheels, false);
            }
        }
        self.fx_tick = Some(tick);
    }

    /// Frames of `tick` until every queued upload has landed, so a still shows the whole scene.
    pub fn settle(&mut self, gpu: &Gpu, tick: usize) {
        for _ in 0..10_000 {
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            self.draw_tick(tick, 0.0, &mut enc);
            gpu.queue.submit([enc.finish()]);
            if self.renderer.pending() == 0 {
                break;
            }
        }
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.draw_tick(tick, 0.0, &mut enc);
        gpu.queue.submit([enc.finish()]);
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

const WARMUP_FRAMES: usize = 60;

/// Flies the camera path, timing each frame after 60 unsampled warm-up frames held at tick 0, as `LevelReplay.WARMUP_FRAMES`. `present` copies the frame to a canvas; without it the GPU is waited on instead.
pub async fn replay(gpu: &Gpu, world: &mut World, present: Option<(&render::present::Present, &wgpu::Surface<'_>)>, opts: &Options) -> Perf {
    let total = if opts.ticks == 0 { world.ticks() } else { opts.ticks.min(world.ticks()) };
    let mut perf = Perf::default();
    let mut t0 = platform::now_ms();
    let mut prev_end = t0;
    let mut frame = 0usize;
    let mut warm = WARMUP_FRAMES;
    let mut best_draws = 0u64;
    loop {
        let start = platform::now_ms();
        let tick = if warm > 0 { 0 } else if opts.fixed { frame } else { ((start - t0) / 1000.0 * world.hz()) as usize };
        if tick >= total {
            break;
        }
        let t_s = tick as f64 / world.hz();
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let drawn = platform::now_ms();
        world.draw_tick(tick, t_s as f32, &mut enc);
        let draw_ms = platform::now_ms() - drawn;
        let shown = present.and_then(|(p, s)| s.get_current_texture().ok().map(|t| (p, t)));
        if let Some((p, t)) = &shown {
            p.draw(&mut enc, &t.texture.create_view(&Default::default()), &mut |_| {});
        }
        gpu.queue.submit([enc.finish()]);
        if let Some((_, t)) = shown {
            t.present();
        }
        let busy = platform::now_ms() - start;
        #[cfg(not(target_arch = "wasm32"))]
        let _ = gpu.device.poll(wgpu::PollType::Wait);
        platform::next_frame().await;
        let end = platform::now_ms();
        if warm > 0 {
            warm -= 1;
            if warm == 0 {
                t0 = end;
            }
            prev_end = end;
            continue;
        }
        perf.frame_ms.push(end - prev_end);
        perf.busy_ms.push(busy);
        perf.draw_phase_ms.push(draw_ms);
        perf.t_s.push((end - t0) / 1000.0);
        frame += 1;
        if frame % 30 == 0 {
            let b = world.breakdown(t_s).await;
            let draws = b["draws"].as_u64().unwrap_or(0);
            if draws > best_draws {
                (best_draws, perf.peak) = (draws, Some(b));
            }
        }
        prev_end = platform::now_ms();
    }
    perf
}

pub fn device_info(gpu: &Gpu, web: bool) -> Value {
    json!({ "os": if web { "web" } else { std::env::consts::OS }, "model": gpu.adapter_name, "web": web })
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
        let cut = horizon_cut([0, 0], |c| c == [5, 5] || c == [6, 5] || c == [5, 6] || c == [6, 6]);
        let sunk = sunk_vertices(Some(&cut));
        assert_eq!(sunk.iter().filter(|s| **s).count(), 1);
        assert!(sunk[6 * (HORIZON_CELLS + 1) + 6]);
        assert!(horizon_cut([0, 0], |_| false).is_empty());
        assert!(sunk_vertices(None).is_empty());
    }

    #[test]
    fn sheets_pad_to_one_size_and_report_their_share() {
        let a = Texture::rgba8("a", 2, 2, vec![255; 16]);
        let b = Texture::rgba8("b", 4, 4, vec![255; 64]);
        let (out, scales) = padded_sheets(&[a, b]);
        assert!(out.iter().all(|t| (t.width, t.height) == (4, 4) && t.pixels.len() == 64));
        assert_eq!(scales, [0.5, 1.0]);
        assert_eq!(out[0].pixels[8..16], [0; 8]);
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
