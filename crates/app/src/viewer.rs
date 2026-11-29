//! The Godot-free viewer: loads the level's neutral files, builds what the renderer draws, and flies the recorded camera path.

use crate::perf::Perf;
use crate::stream::{Live, Want};
use assets::bake::LevelBake;
use assets::buildings::{self, Building};
use assets::camera::{self, CameraPath};
use assets::geometry::{self, Chunk, Geometry};
use assets::scene::Scene;
use assets::texture::Texture;
use glam::{Mat4, Vec3};
use render::car::{CarSource, Shadow};
use render::params::{self, Look};
use render::post::Grade;
use render::{props, Beacons, PropsSource};
use render::{Assets, Camera, Config, Gpu, Instance, Material, MeshSource, Pipe, Renderer, TerrainLevel, Vertex};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use game::Game;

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
const BUILDING_BASE_DARK: f32 = 0.35;
const BUILDING_BASE_HEIGHT_M: f32 = 2.5;
const TERRAIN_DROP_M: [f32; 3] = [0.0, 0.4, 1.2];
const STAR_CARDS: usize = 6;
const GROUND_TEXTURES: [&str; 4] = ["textures/grass.jpg", "textures/gravel-forest.png", "textures/tarmac.png", "textures/snow-ground.jpg"];
const SKY: &str = "textures/sky_field.png";
const CAR_SCENE: &str = "car.tscn.tapn";
const SHADOW_ALPHA: f32 = 0.55;
const SHADOW_SOFT_M: f32 = 0.3;
const SHADOW_FADE_M: f32 = 6.0;
const PRIME_TICKS: usize = 240;
const WHEEL_GRIP_SLIDE_MPS: f32 = 2.0;
// The drawn road sits about half a metre above the baked height grid, so effects are lifted to match.
const ROAD_SURFACE_LIFT_M: f32 = 0.5;
const GRAVEL_RUT_STRENGTH: f32 = 0.6;
const FRAME_RANGE_M: f32 = 16.0;
const ATLAS: &str = "tools/levels/buildings_atlas.png";

const TERRAIN: u64 = 1 << 60;
const COVER: u64 = 2 << 60;
const TREE: u64 = 3 << 60;
const BUILDING: u64 = 4 << 60;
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
}

async fn read(root: &str, file: &str) -> Result<Vec<u8>, String> {
    platform::load(&format!("{root}/{file}")).await
}

async fn texture(root: &str, source: &str) -> Result<Texture, String> {
    Texture::load(&read(root, &format!("{source}.tapn")).await?).map_err(|e| format!("{source}: {e}"))
}

fn tree_source(kind: &str) -> String {
    if kind.contains('/') {
        format!("tools/{kind}")
    } else {
        format!("textures/{kind}")
    }
}

pub async fn load(paths: &Paths) -> Result<Inputs, String> {
    let (a, l) = (paths.assets.as_str(), paths.levels.as_str());
    let path = CameraPath::load(&read(a, camera::FILE).await?).map_err(|e| format!("camera path: {e}"))?;
    let geo = Geometry::load(&read(a, geometry::FILE).await?).map_err(|e| format!("geometry: {e}"))?;
    let bake = LevelBake::load(&read(l, &format!("{LEVEL}.bake.bin")).await?).map_err(|e| format!("bake: {e}"))?;
    let buildings = buildings::parse_bin(&read(l, &format!("{LEVEL}.buildings.bin")).await?)?;
    let mut textures = Vec::new();
    for source in GROUND_TEXTURES {
        textures.push(texture(a, source).await?);
    }
    textures.push(texture(a, ATLAS).await?);
    let mut sheets = Vec::new();
    for kind in &bake.tree_kinds {
        sheets.push(texture(a, &tree_source(kind)).await?);
    }
    let sky = texture(a, SKY).await?;
    let car = load_car(a, &path.car).await?;
    let props = load_props(l).await;
    Ok(Inputs { geo, bake, path, buildings, textures, sheets, sky, car, props })
}

/// Fences, hedges, log piles and beacons from the level's save; none if the save is not shipped beside the bake.
async fn load_props(levels: &str) -> PropsSource {
    let (Ok(json), Ok(bake)) = (read(levels, &format!("{LEVEL}.json")).await, read(levels, &format!("{LEVEL}.bake.bin")).await) else {
        return PropsSource::default();
    };
    let (Ok(data), Ok(raw)) = (serde_json::from_slice::<Value>(&json), LevelBake::load(&bake)) else {
        return PropsSource::default();
    };
    build_props(&data, &level::Bake::new(raw))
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
    PropsSource { meshes, beacons }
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

async fn load_car(root: &str, id: &str) -> Result<CarSource, String> {
    let scene = Scene::load(&read(root, CAR_SCENE).await?).map_err(|e| format!("car scene: {e}"))?;
    let body = body_node(&scene, id).ok_or_else(|| format!("car scene has no body for {id}"))?.to_string();
    let mut wanted = Vec::new();
    render::car::from_scene(&scene, &body, |t| {
        wanted.push(t.to_string());
        None
    })?;
    let mut loaded = BTreeMap::new();
    for t in wanted {
        if let Ok(tex) = texture(root, &t).await {
            loaded.insert(t, tex);
        }
    }
    render::car::from_scene(&scene, &body, |t| loaded.get(t).cloned())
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
}

fn assemble(inp: &mut Inputs) -> Result<(Assets, Layout), String> {
    let geo = &inp.geo;
    let mut a = Assets::default();
    let mut levels = BTreeMap::new();
    for c in geo.chunks.iter().filter(|c| c.level <= 2) {
        if levels.contains_key(&c.level) {
            continue;
        }
        let count = c.vertex.len() / 3;
        let index = geo.indices.get(&c.n).ok_or("a chunk has no index list")?;
        levels.insert(c.level, a.terrain.len());
        a.terrain.push(TerrainLevel { vertex_count: count as u32, vertex_bytes: count as u32 * render::TERRAIN_VERTEX_BYTES, indices: index.iter().map(|&i| i as u32).collect(), slots: 0 });
    }
    for c in geo.chunks.iter().filter(|c| c.level <= 2) {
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
    for b in &inp.buildings {
        if let Some(rows) = building_rows(&b.head, &inp.bake) {
            a.meshes.push(building_mesh(b));
            placed.push((a.meshes.len() - 1, rows));
        }
    }

    let frame = Texture::rgba8("road frame", inp.bake.frame_n, inp.bake.frame_n, inp.bake.frame.clone());
    let mut textures = std::mem::take(&mut inp.textures);
    let atlas = textures.pop().ok_or("no atlas")?;
    textures.push(frame);
    textures.push(atlas);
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
        slots: [Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)],
        layers: (first_sheet..textures.len()).collect(),
    };
    a.textures = textures;
    let vertex_counts = a.terrain.iter().map(|t| t.vertex_count as usize).collect();
    Ok((a, Layout { levels, vertex_counts, terrain_ids: Vec::new(), mesh_ids: Vec::new(), tufts, card, buildings: placed }))
}

fn chunk_origin(c: &Chunk) -> [f32; 2] {
    let size = if c.level == 0 { NEAR_TILE_M } else { CHUNK_M };
    [c.coord[0] as f32 * size, c.coord[1] as f32 * size]
}

/// A chunk's vertices as the terrain shader reads them, centred on the chunk's own middle; also returns that centre in the world.
fn pack_chunk(c: &Chunk) -> (Vec<u8>, [f32; 2]) {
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
        out.push([v[0] - mid[0], v[1], v[2] - mid[1], uv[0]]);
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
    wheels: Vec<([f32; 3], f32, f32)>,
    fx_tick: Option<usize>,
    game_fx: Option<(i64, [f32; 12])>,
    game_terrain: HashSet<u64>,
    clip: [f32; 2],
    sample: usize,
    row: i64,
}

impl World {
    pub fn new(gpu: &Gpu, mut inp: Inputs, width: u32, height: u32) -> Result<World, String> {
        let logical = inp.path.logical_size;
        let (width, height) = if width == 0 || height == 0 { (logical[0] as u32, logical[1] as u32) } else { (width, height) };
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
        Ok(World { renderer, size: (width, height), inp, layout, live, params: assets.material.params, footprint, wheels, fx_tick: None, game_fx: None, game_terrain: HashSet::new(), clip, sample: usize::MAX, row: -2 })
    }

    pub fn ticks(&self) -> usize {
        self.inp.path.ticks as usize
    }

    pub fn hz(&self) -> f64 {
        self.inp.path.hz as f64
    }

    pub fn logical_size(&self) -> (u32, u32) {
        let s = self.inp.path.logical_size;
        (s[0] as u32, s[1] as u32)
    }

    /// "x,z,tx,tz" of the camera at `tick`: the pose format tools/level_view_capture.gd takes in CAP_POSES.
    pub fn pose(&self, tick: usize) -> String {
        let f = &self.inp.path.camera[tick.min(self.ticks() - 1) * 15..][..15];
        format!("{},{},{},{}", f[9], f[11], f[9] - f[6] * 50.0, f[11] - f[8] * 50.0)
    }

    pub fn dropped(&self) -> u32 {
        self.live.dropped
    }

    fn nearest_sample(&self, at: [f32; 3]) -> usize {
        let d = |p: &[f64; 3]| (p[0] - at[0] as f64).powi(2) + (p[2] - at[2] as f64).powi(2);
        let samples = &self.inp.geo.samples;
        (0..samples.len()).min_by(|&a, &b| d(&samples[a].pos).total_cmp(&d(&samples[b].pos))).unwrap_or(0)
    }

    fn tree_row(&self, at: [f32; 3]) -> i64 {
        let b = &self.inp.bake;
        if b.vis_row_count() == 0 {
            return -1;
        }
        let d = |i: usize| (b.sx[i] - at[0]).powi(2) + (b.sz[i] - at[2]).powi(2);
        let nearest = (0..b.sx.len()).min_by(|&x, &y| d(x).total_cmp(&d(y))).unwrap_or(0);
        nearest as i64 / b.vis_every.max(1)
    }
}

fn tuft_of(inp: &Inputs, layout: &Layout, layer: &str, far: bool) -> Option<usize> {
    let i = inp.geo.tufts.iter().position(|t| t.layer == layer && t.far == far)?;
    layout.tufts[i]
}

fn wanted(inp: &Inputs, layout: &Layout, sample: usize, row: i64, ground: Option<&HashSet<u64>>) -> HashSet<u64> {
    let geo = &inp.geo;
    let mut keys = HashSet::new();
    let live = &geo.samples[sample];
    let mids: HashSet<[i64; 2]> = live.chunks.iter().map(|&i| &geo.chunks[i]).filter(|c| c.level == 1).map(|c| c.coord).collect();
    match ground {
        Some(g) => keys.extend(g),
        None => {
            for &i in &live.chunks {
                let c = &geo.chunks[i];
                if c.level <= 2 && !(c.level == 2 && mids.contains(&c.coord)) {
                    keys.insert(TERRAIN | i as u64);
                }
            }
        }
    }
    for &i in &live.cover {
        let cover = &geo.cover[i];
        if tuft_of(inp, layout, &cover.layer, cover.far).is_some() {
            for k in 0..cover.count as u64 {
                keys.insert(COVER | (i as u64) << 24 | k);
            }
        }
    }
    for id in inp.bake.decoded_row(row) {
        keys.insert(TREE | id as u64);
    }
    for i in 0..layout.buildings.len() {
        keys.insert(BUILDING | i as u64);
    }
    keys
}

fn want(inp: &Inputs, layout: &Layout, chunks: Option<&HashMap<(u8, [i64; 2]), terrain::Chunk>>, key: u64) -> Want {
    let (geo, bake) = (&inp.geo, &inp.bake);
    let at = key & !KIND_MASK;
    let mesh = |m: usize| layout.mesh_ids[m];
    let rows12 = |f: &[f32]| [[f[0], f[1], f[2], f[3]], [f[4], f[5], f[6], f[7]], [f[8], f[9], f[10], f[11]]];
    let inst = |rows, mesh_id, draw_distance, custom| Instance { rows, mesh_id, draw_distance, lod_range: 0.0, custom };
    match key & KIND_MASK {
        TERRAIN if chunks.is_some() => chunks.and_then(|c| game_terrain(layout, c, at)).unwrap_or_else(|| Want { instance: bytemuck::Zeroable::zeroed(), terrain: None }),
        TERRAIN => {
            let c = &geo.chunks[at as usize];
            let level = layout.levels[&c.level];
            let (bytes, mid) = pack_chunk(c);
            let rows = translation([mid[0], -TERRAIN_DROP_M[c.level as usize], mid[1]]);
            Want { instance: inst(rows, layout.terrain_ids[level], 1.0e6, 0.0), terrain: Some((level, bytes)) }
        }
        COVER => {
            let (layer, k) = ((at >> 24) as usize, (at & 0xFF_FFFF) as usize);
            let cover = &geo.cover[layer];
            let m = tuft_of(inp, layout, &cover.layer, cover.far).unwrap_or(0);
            let far = cover.far as usize;
            Want { instance: inst(rows12(&cover.data[k * 12..k * 12 + 12]), mesh(m), COVER_REACH_M[far], far as f32), terrain: None }
        }
        TREE => {
            let id = at as usize;
            Want { instance: inst(rows12(&bake.tree_xf[id * 12..id * 12 + 12]), mesh(layout.card), TREE_DRAW_M, bake.tree_kind[id] as f32), terrain: None }
        }
        _ => {
            let (m, rows) = layout.buildings[at as usize];
            Want { instance: inst(rows, mesh(m), TREE_DRAW_M, 0.0), terrain: None }
        }
    }
}

const COORD_BIAS: i64 = 1 << 19;

fn ground_key(level: u8, coord: [i64; 2], stitch: i64) -> u64 {
    TERRAIN | (level as u64) << 48 | ((stitch & 0xFF) as u64) << 40 | ((coord[0] + COORD_BIAS) as u64 & 0xFFFFF) << 20 | ((coord[1] + COORD_BIAS) as u64 & 0xFFFFF)
}

fn ground_of(at: u64) -> (u8, [i64; 2]) {
    let c = |shift: u32| (at >> shift & 0xFFFFF) as i64 - COORD_BIAS;
    ((at >> 48 & 0x3) as u8, [c(20), c(0)])
}

/// The streamer's near, mid and far chunks as live-set keys; a far chunk under a mid one at the same coord is left out, as in the recorded set.
fn ground_keys(chunks: &HashMap<(u8, [i64; 2]), terrain::Chunk>, layout: &Layout) -> HashSet<u64> {
    chunks
        .iter()
        .filter(|((level, coord), _)| layout.levels.contains_key(&(*level as i64)) && !(*level == 2 && chunks.contains_key(&(1, *coord))))
        .map(|((level, coord), c)| ground_key(*level, *coord, c.stitch))
        .collect()
}

fn game_terrain(layout: &Layout, chunks: &HashMap<(u8, [i64; 2]), terrain::Chunk>, at: u64) -> Option<Want> {
    let (level, coord) = ground_of(at);
    let c = chunks.get(&(level, coord))?;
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
    for i in 0..a.verts.len() {
        let (v, uv, uv2) = (a.verts[i], a.uvs[i], a.uv2s[i]);
        out.push([v[0] - mid[0], v[1], v[2] - mid[1], uv[0]]);
        out.push(a.colors[i]);
        out.push([uv[1], uv2[0], uv2[1], 0.0]);
    }
    let rows = translation([c.job.origin[0] + mid[0], -TERRAIN_DROP_M[level as usize], c.job.origin[1] + mid[1]]);
    let instance = Instance { rows, mesh_id: layout.terrain_ids[l], draw_distance: 1.0e6, lod_range: 0.0, custom: 0.0 };
    Some(Want { instance, terrain: Some((l, bytemuck::cast_slice(&out).to_vec())) })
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
        let (sample, row) = (self.nearest_sample(eye), self.tree_row(eye));
        let mut changes = Vec::new();
        if sample != self.sample || row != self.row {
            let keys = wanted(&self.inp, &self.layout, sample, row, None);
            let (inp, layout) = (&self.inp, &self.layout);
            changes = self.live.update(&mut self.renderer, &keys, &mut |k| want(inp, layout, None, k));
            (self.sample, self.row) = (sample, row);
        }
        self.pose_car(tick);
        self.run_effects(tick);
        params::set_time(&mut self.params, seconds);
        self.renderer.set_params(&self.params);
        self.renderer.frame(&cam, &changes, enc);
    }

    /// Records one frame of what `game` holds: its camera, its car and the ground its streamer has built; the grass, trees and buildings come from the level files around the camera.
    pub fn draw_game(&mut self, game: &Game, seconds: f32, enc: &mut wgpu::CommandEncoder) {
        let Some(view) = game.view() else { return self.draw_tick(game.tick_no as usize, seconds, enc) };
        let (b, o) = (&view.transform.basis, view.transform.origin);
        let f = [b.column(0).x, b.column(0).y, b.column(0).z, b.column(1).x, b.column(1).y, b.column(1).z, b.column(2).x, b.column(2).y, b.column(2).z, o.x, o.y, o.z, view.fov, self.clip[0], self.clip[1]];
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        let (cam, eye) = camera_at(&f, aspect, self.renderer.batch_count());
        let (sample, row) = (self.nearest_sample(eye), self.tree_row(eye));
        let ground = game.streamer.as_ref().map(|s| ground_keys(&s.chunks, &self.layout));
        let mut changes = Vec::new();
        if sample != self.sample || row != self.row || ground.as_ref().is_some_and(|g| *g != self.game_terrain) {
            let keys = wanted(&self.inp, &self.layout, sample, row, ground.as_ref());
            let (inp, layout) = (&self.inp, &self.layout);
            let chunks = game.streamer.as_ref().map(|s| &s.chunks);
            changes = self.live.update(&mut self.renderer, &keys, &mut |k| want(inp, layout, chunks, k));
            (self.sample, self.row) = (sample, row);
            self.game_terrain = ground.unwrap_or_default();
        }
        let pose = game_pose(&game.car.vehicle.transform);
        self.set_car_pose(pose);
        self.run_game_effects(game.tick_no, pose);
        params::set_time(&mut self.params, seconds);
        self.renderer.set_params(&self.params);
        self.renderer.frame(&cam, &changes, enc);
    }

    fn run_game_effects(&mut self, tick: i64, pose: [f32; 12]) {
        match self.game_fx.replace((tick, pose)) {
            Some((t0, before)) if tick > t0 && tick - t0 <= 8 => {
                let dt = (tick - t0) as f32 / 60.0;
                let wheels = self.wheels_between(&pose, &before, dt);
                if let Some(fx) = self.renderer.effects_mut() {
                    fx.fx.update(dt, &wheels, false);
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
        self.set_car_pose(pose);
    }

    fn set_car_pose(&mut self, pose: [f32; 12]) {
        let hit = [pose[9], ground(&self.inp.bake, pose[9], pose[11]), pose[11]];
        let shadow = Shadow::under(&pose, hit, [0.0, 1.0, 0.0], self.footprint, SHADOW_SOFT_M, SHADOW_ALPHA, SHADOW_FADE_M);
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
        self.wheels_between(&self.car_pose_at(tick), &self.car_pose_at(tick.saturating_sub(1)), dt)
    }

    /// The wheel records for the car at `now`, with velocities from where it was `dt` seconds before at `before`.
    fn wheels_between(&self, now: &[f32; 12], before: &[f32; 12], dt: f32) -> Vec<render::Wheel> {
        let (m, m0) = (render::car::pose_matrix(now), render::car::pose_matrix(before));
        let right = m.transform_vector3(Vec3::X);
        self.wheels
            .iter()
            .map(|&(local, radius, width)| {
                let (c, c0) = (m.transform_point3(Vec3::from(local)), m0.transform_point3(Vec3::from(local)));
                let v = (c - c0) / dt;
                let (road, tarmac) = surface(&self.inp.bake, c.x, c.z);
                let slide = (v.dot(right) / WHEEL_GRIP_SLIDE_MPS).abs();
                render::Wheel { centre: [c.x, ground(&self.inp.bake, c.x, c.z) + ROAD_SURFACE_LIFT_M + radius, c.z], radius, width, velocity: v.to_array(), in_contact: true, road, tarmac, grip_usage: slide, gravel_force: GRAVEL_RUT_STRENGTH }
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
        for _ in 0..10_000 {
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            self.draw_game(game, 0.0, &mut enc);
            gpu.queue.submit([enc.finish()]);
            if self.renderer.pending() == 0 {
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
            p.draw(&mut enc, &t.texture.create_view(&Default::default()));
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

#[cfg(test)]
mod tests {
    use super::*;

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
