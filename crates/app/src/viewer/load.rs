//! Reads the level's and the car's files into `Inputs`, ready to go on the GPU.

use super::layout::smoothstep;
use super::tree_sheets::{season_sheets, sheet_source};
use super::TUNED;
use assets::bake::LevelBake;
use assets::buildings::{self, Building};
use assets::camera::{self, CameraPath};
use assets::scene::Scene;
use assets::texture::Texture;
use glam::{Mat4, Vec3};
use render::car::{CarSource, WheelSpec};
use render::{props, PropsSource};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

const LEVEL: &str = "hafren_5km";
const GROUND_TEXTURES: [&str; 4] = ["textures/grass.jpg", "textures/gravel-forest.png", "textures/tarmac.png", "textures/snow-ground.jpg"];
const SKY: &str = "textures/sky_overcast.png";
const NIGHT_SKY: &str = "textures/sky-night.jpg";
const CAR_SCENE: &str = "car.tscn.tapn";
const ATLAS: &str = "tools/levels/buildings_atlas.png";
const STOCK_DRAW_M: f32 = 200.0;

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
    pub(super) kept: Kept,
    pub(super) upload: Upload,
}

pub(super) struct Kept {
    pub(super) bake: Arc<level::Bake>,
    pub(super) path: CameraPath,
    pub(super) sheets: Vec<Texture>,
    pub(super) tree_layers: Vec<String>,
    pub(super) tree_layer_of: [Vec<f32>; 2],
    pub(super) season_layers: [Vec<usize>; 2],
    pub(super) car: CarSource,
    pub(super) yard: Vec<game::yard::YardCar>,
}

pub(super) struct Upload {
    pub(super) level: LevelSource,
    pub(super) sky: Texture,
    pub(super) night_sky: Texture,
    pub(super) props: PropsSource,
}

pub(super) struct LevelSource {
    pub(super) buildings: Vec<Building>,
    pub(super) textures: Vec<Texture>,
    pub(super) ground_ao: Texture,
    pub(super) cover_kinds: Value,
    pub(super) plots: Value,
}

pub async fn load(paths: &Paths) -> Result<Inputs, String> {
    load_car_as(paths, None).await
}

pub async fn load_car_source(paths: &Paths, id: &str) -> Result<CarSource, String> {
    let scene = platform::load(&format!("{}/{CAR_SCENE}", paths.assets)).await?;
    load_car(&paths.assets, id, &scene).await
}

pub async fn load_car_as(paths: &Paths, car: Option<&str>) -> Result<Inputs, String> {
    load_car_on(paths, car, None).await
}

pub async fn load_car_on(paths: &Paths, car: Option<&str>, bake: Option<Arc<level::Bake>>) -> Result<Inputs, String> {
    let (a, l) = (paths.assets.as_str(), paths.levels.as_str());
    let paths = [
        format!("{a}/{}", camera::FILE),
        format!("{l}/{LEVEL}.buildings.bin"),
        format!("{l}/{LEVEL}.json"),
        format!("{a}/{CAR_SCENE}"),
        format!("{a}/{SKY}.tapn"),
        format!("{a}/{ATLAS}.tapn"),
    ]
    .into_iter()
    .chain(GROUND_TEXTURES.iter().map(|t| format!("{a}/{t}.tapn")))
    .chain(bake.is_none().then(|| format!("{l}/{LEVEL}.bake.bin")))
    .collect::<Vec<_>>();
    let mut got = platform::load_many(&paths).await.into_iter();
    let mut next = || got.next().expect("one result per path");
    let (path_raw, buildings_raw, json, car_scene, sky_raw, atlas_raw) = (next(), next(), next(), next(), next(), next());
    let ground_raw: Vec<_> = GROUND_TEXTURES.iter().map(|_| next()).collect();
    let level = match bake {
        Some(bake) => bake,
        None => Arc::new(level::Bake::new(LevelBake::load(&next()?).map_err(|e| format!("bake: {e}"))?)),
    };
    let path = CameraPath::load(&path_raw?).map_err(|e| format!("camera path: {e}"))?;
    let buildings = buildings::parse_bin(&buildings_raw?)?;
    let mut textures = Vec::new();
    for (source, raw) in GROUND_TEXTURES.iter().zip(ground_raw) {
        textures.push(decode_texture(source, raw)?);
    }
    textures.push(decode_texture(ATLAS, atlas_raw)?);
    let sky = decode_texture(SKY, sky_raw)?;
    let night_sky = decode_texture(NIGHT_SKY, platform::load_many(&[format!("{a}/{NIGHT_SKY}.tapn")]).await.remove(0))?;
    let car_id = car.unwrap_or(&path.car);
    let mut tree_layers: Vec<String> = level.raw.tree_kinds.clone();
    for k in &level.raw.tree_kinds {
        for v in [game::trees::snow_kind(k, false), game::trees::snow_kind(k, true)] {
            if !tree_layers.contains(&v) {
                tree_layers.push(v);
            }
        }
    }
    let (season_layers, tree_layer_of) = season_sheets(&level.raw.tree_kinds, &tree_layers);
    let (scene_bytes, tree_raw) = (car_scene?, {
        let tree_paths: Vec<String> = tree_layers.iter().map(|k| format!("{a}/{}.tapn", sheet_source(k))).collect();
        platform::load_many(&tree_paths).await
    });
    let mut sheets = Vec::new();
    for (kind, raw) in tree_layers.iter().zip(tree_raw) {
        sheets.push(decode_texture(&sheet_source(kind), raw)?);
    }
    let car = load_car(a, car_id, &scene_bytes).await?;
    let level_json: Option<Value> = json
        .and_then(|j| serde_json::from_slice(&j).map_err(|e| format!("{LEVEL}.json: {e}")))
        .map_err(|e| platform::warn(&format!("level drawn without its crowd, parked cars and plots: {e}")))
        .ok();
    let mut props = level_json.as_ref().map(|j| build_props(j, &level)).transpose()?.unwrap_or_default();
    props.crowd = spectator_meshes(&buildings);
    props.arrow = arrow_mesh();
    let yard = match &level_json {
        Some(level_json) => park_yard(a, &scene_bytes, level_json, &buildings, &level).await,
        None => (Vec::new(), Vec::new(), Vec::new()),
    };
    props.stock = yard.1;
    props.atlases = yard.2;
    let ground_ao = ground_ao(&level, &buildings, level_json.as_ref())?;
    let (cover_kinds, plots) = level_json.map(|mut j| (j["coverKinds"].take(), j["plots"].take())).unwrap_or_default();
    Ok(Inputs {
        kept: Kept { bake: level, path, sheets, tree_layers, tree_layer_of, season_layers, car, yard: yard.0 },
        upload: Upload { level: LevelSource { buildings, textures, ground_ao, cover_kinds, plots }, sky, night_sky, props },
    })
}

fn decode_texture(source: &str, raw: Result<Vec<u8>, String>) -> Result<Texture, String> {
    Texture::load(&raw?).map_err(|e| format!("{source}: {e}"))
}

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
            Ok(_) => platform::warn(&format!("yard car {id}: no geometry")),
            Err(e) => platform::warn(&format!("yard car {id}: {e}")),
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

fn ground_ao(level: &level::Bake, buildings: &[Building], save: Option<&Value>) -> Result<Texture, String> {
    let bake = &level.raw;
    let mut ao = level::Ao::new(bake.size, bake.frame_n as usize);
    ao.stamp_trees(&bake.tree_xf, TUNED.ao_tree_radius_scale);
    for foot in game::world::building_footprints(buildings) {
        ao.stamp_box(&foot, TUNED.ao_building_reach_m, TUNED.ao_building_ground);
    }
    if let Some(save) = save {
        for pile in game::log_piles::piles(level, save)? {
            let ([width, _, length], [across, ..]) = (pile.size(), pile.columns);
            let foot = level::Footprint { centre: [pile.foot[0], pile.foot[2]], length_dir: [across[0], across[2]], half_length_width: [width / 2.0, length / 2.0] };
            ao.stamp_box(&foot, TUNED.ao_log_reach_m, TUNED.ao_log_ground);
        }
    }
    Ok(Texture::rgba8("ground ao", bake.frame_n, bake.frame_n, ao.rgba()))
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

fn points(list: &Value) -> Vec<[f32; 2]> {
    list.as_array().map_or_else(Vec::new, |a| a.iter().map(|p| [p[0].as_f64().unwrap_or(0.0) as f32, p[1].as_f64().unwrap_or(0.0) as f32]).collect())
}

fn build_props(data: &Value, bake: &level::Bake) -> Result<PropsSource, String> {
    let height = |x: f32, z: f32| bake.height(x as f64, z as f64) as f32;
    let clear = |x: f32, z: f32| bake.road_nearest(x as f64, z as f64).is_none_or(|n| props::clear_of_road(n.dist_m, n.half_width_m));
    let lines: Vec<(bool, Vec<[f32; 2]>)> =
        data["fences"].as_array().map_or_else(Vec::new, |a| a.iter().map(|f| (f["kind"] == "hedge", points(&f["pts"]))).collect());
    let mut meshes = props::fences(&lines, &height, &clear, TUNED.tree_draw_m);
    for pile in game::log_piles::piles(bake, data)? {
        let mut mesh = props::PropMesh::new(props::Surface::Bark, pile.mesh(0), TUNED.tree_draw_m);
        mesh.lods = (1..props::LOG_DETAIL.len()).map(|d| (props::LOG_DETAIL[d].error_m, pile.mesh(d))).collect();
        meshes.push(mesh);
    }
    Ok(PropsSource { meshes, ..PropsSource::default() })
}

fn body_node<'a>(scene: &'a Scene, id: &str) -> Option<&'a str> {
    let top = |p: &'a str| p.split('/').next().unwrap_or(p);
    scene.nodes.iter().map(|n| top(n.path.as_str())).find(|p| p.ends_with("Body") && p.to_lowercase().contains(id))
}

fn wheel_spec(id: &str) -> Result<WheelSpec, String> {
    let catalogue = config::Catalogue::authored();
    let cfg = config::Config::defaults();
    let car = catalogue.cars.iter().find(|c| c.get("id").and_then(config::Value::as_str) == Some(id)).ok_or_else(|| format!("no car '{id}' in the catalogue"))?;
    let optional = |k: &str| car.get(k).and_then(config::Value::as_f64).map(|v| v as f32);
    let num = |k: &str| optional(k).ok_or_else(|| format!("car '{id}' has no number for {k}"));
    let travel = num("suspension_travel")?;
    let stiffness = car.get("suspension_stiffness").and_then(config::Value::as_f64).unwrap_or_else(|| cfg.f64("suspension_stiffness")) as f32;
    let hidden = cfg.f64("hidden_bump_travel") as f32;
    let drop = |axle: &str| {
        let travel = optional(axle).filter(|t| *t > 0.0).unwrap_or(travel);
        -travel + (9.81 / (4.0 * stiffness)).min(travel + hidden)
    };
    Ok(WheelSpec { track: num("track")?, wheelbase: num("wheelbase")?, radius: num("wheel_radius")?, width_front: num("wheel_width_front")?, width_rear: num("wheel_width_rear")?, drop_front: drop("suspension_travel_front"), drop_rear: drop("suspension_travel_rear") })
}

fn fit_arches(car: &mut CarSource) {
    let body = crate::suspension::body_triangles(car);
    for w in &mut car.wheels {
        w.room = models::arch::room(&models::aero::Body(&body), &models::arch::Tyre { hub: w.hub, radius: w.radius, width: w.width });
    }
}

fn fit_aero(car: &mut CarSource, id: &str) {
    let body = crate::suspension::body_triangles(car);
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
    let mut wanted = std::collections::BTreeSet::new();
    render::car::from_scene(&scene, &body, &spec, wheel_texture, |t| {
        wanted.insert(t.to_string());
        None
    })?;
    let mut loaded = BTreeMap::new();
    let paths: Vec<String> = wanted.iter().map(|t| format!("{root}/{t}.tapn")).collect();
    for (t, raw) in wanted.into_iter().zip(platform::load_many(&paths).await) {
        let texture = decode_texture(&t, raw)?;
        loaded.insert(t, texture);
    }
    let mut car = render::car::from_scene(&scene, &body, &spec, wheel_texture, |t| loaded.get(t).cloned())?;
    fit_arches(&mut car);
    car.rig = config::Catalogue::by_id(&catalogue.cars, id).and_then(|spec| crate::suspension::rig(&car, spec, extras.iter().find_map(|e| e.strip_prefix("drive")?.parse().ok())));
    if aero {
        fit_aero(&mut car, id);
    }
    Ok(car)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_car_whose_texture_is_missing_fails_to_load_and_names_the_file() {
        let Some(scene) = assets::testing::repo_file("build/neutral/car.tscn.tapn") else { return };
        let cars = &config::Catalogue::authored().cars;
        let id = cars.iter().find(|c| c.get("wheel_texture").is_some()).and_then(|c| c.get("id")).and_then(config::Value::as_str).unwrap();
        let error = pollster::block_on(load_car("no-such-folder", id, &scene)).err().expect("the car loads without its textures");
        assert!(error.contains("no-such-folder/") && error.contains(".tapn"), "{error}");
    }

    #[test]
    fn a_texture_that_does_not_decode_is_an_error_naming_its_source() {
        let error = decode_texture("car/body.png", Ok(b"<html>".to_vec())).err().expect("it is not a texture");
        assert!(error.starts_with("car/body.png: "), "{error}");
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
    fn every_catalogue_car_has_a_body_and_four_wheels_in_the_imported_car_scene() {
        let paths = Paths { assets: format!("{}/../../build/neutral", env!("CARGO_MANIFEST_DIR")), levels: String::new() };
        let Some(_) = assets::testing::or_skip(std::fs::metadata(format!("{}/{CAR_SCENE}", paths.assets))) else { return };
        for car in &config::Catalogue::authored().cars {
            let id = car.get("id").and_then(config::Value::as_str).unwrap();
            let source = pollster::block_on(load_car_source(&paths, id)).unwrap_or_else(|e| panic!("car {id}: {e}"));
            assert_eq!(source.wheels.len(), 4, "car {id}");
            assert!(source.wheels.iter().all(|w| w.room.is_finite()), "car {id} has a wheel with no arch over it");
            assert!(source.parts.iter().any(|p| !p.wheel && !p.vertices.is_empty()), "car {id} has no body mesh");
            let rig = source.rig.unwrap_or_else(|| panic!("car {id} has no visible suspension"));
            let pieces = rig.vertices.iter().map(|v| v.v as usize + 1).max().unwrap();
            assert!(pieces <= render::car::MAX_RIG_PIECES, "car {id} has {pieces} suspension pieces");
        }
    }
}
