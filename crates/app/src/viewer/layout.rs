//! The meshes the level is drawn with, and where its buildings, crop plots and start lines stand.

use super::load::{Kept, LevelSource};
use super::tree_sheets::{padded_sheets, tree_looks};
use super::{ground, TUNED};
use assets::bake::LevelBake;
use assets::buildings::Building;
use assets::texture::Texture;
use glam::Vec3;
use render::params::{self, Look};
use render::{props, Assets, Material, MeshSource, Pipe, Renderer, TerrainLevel, Vertex};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

const STAR_CARDS: usize = 6;
const TERRAIN_SLOTS: [u32; 4] = [210, 85, 441, 90];

pub(super) type Tufts = HashMap<String, [Option<usize>; 2]>;

pub(super) struct Layout {
    pub(super) levels: BTreeMap<i64, usize>,
    pub(super) vertex_counts: Vec<usize>,
    pub(super) terrain_ids: Vec<u32>,
    pub(super) mesh_ids: Vec<u32>,
    pub(super) tufts: Tufts,
    pub(super) card: usize,
    pub(super) buildings: Vec<(usize, [[f32; 4]; 3])>,
    pub(super) lines: [usize; 2],
    pub(super) active: Vec<(usize, [[f32; 4]; 3])>,
    pub(super) active_from: Vec<game::world::LinePose>,
    pub(super) line_rev: u64,
    pub(super) spheres: BTreeMap<usize, (Vec3, f32)>,
}

impl Layout {
    pub(super) fn places(&self) -> Vec<(usize, [f32; 3], f32)> {
        let place = |&(mesh, rows): &(usize, [[f32; 4]; 3])| {
            let (c, radius) = self.spheres[&mesh];
            let at = rows.map(|r| r[0] * c.x + r[1] * c.y + r[2] * c.z + r[3]);
            (mesh, at, radius)
        };
        self.buildings.iter().chain(&self.active).map(place).collect()
    }

    pub(super) fn sync_lines(&mut self, renderer: &mut Renderer, bake: &LevelBake, poses: &[game::world::LinePose]) -> bool {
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

pub(super) fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn building_mesh(b: &Building, rows: &[[f32; 4]; 3], bake: &LevelBake) -> MeshSource {
    let [fx, fy, fz] = rows.map(|r| r[3]);
    match b.head["kind"].as_str() {
        Some("farm") => building_mesh_on(b, &|x, z| ground(bake, fx + x, fz + z) - fy),
        _ => building_mesh_on(b, &|_, _| 0.0),
    }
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
        let finest = levels.first().map_or(n, |l| at(l, 0) as u32);
        let coarse = levels.iter().map(|l| (at(l, 2) as f32, (at(l, 0) as u32..(at(l, 0) + at(l, 1)) as u32).collect())).collect();
        return MeshSource { vertices, lods: vec![(0..finest).collect()], pipe: Pipe::Prop, coarse };
    }
    let coarse = props::PART_ERRORS_M.iter().map(|&e| (e, props::big_parts(&pos, e))).collect();
    MeshSource { vertices, lods: vec![(0..n).collect()], pipe: Pipe::Prop, coarse }
}

fn yaw_rows(angle: f32, at: [f32; 3]) -> [[f32; 4]; 3] {
    let (s, c) = angle.sin_cos();
    [[c, 0.0, s, at[0]], [0.0, 1.0, 0.0, at[1]], [-s, 0.0, c, at[2]]]
}

pub(super) fn translation(at: [f32; 3]) -> [[f32; 4]; 3] {
    yaw_rows(0.0, at)
}

fn building_rows(head: &Value, bake: &LevelBake) -> Option<[[f32; 4]; 3]> {
    let f = |k: &str| assets::buildings::number(head, k) as f32;
    let h = |x: f32, z: f32| ground(bake, x, z);
    match head["kind"].as_str().unwrap_or("") {
        "shop" => Some(yaw_rows(f("yaw"), [f("x"), h(f("x"), f("z")), f("z")])),
        "farm" => Some(yaw_rows(0.0, [f("x"), h(f("x"), f("z")), f("z")])),
        "spectator" => None,
        _ => {
            let d = |k: &str| f(k) as f64;
            let floor = physics::statics::building_floor(d("x"), d("z"), d("rot"), d("L"), d("W"), &|x, z| h(x as f32, z as f32) as f64);
            Some(yaw_rows(-f("rot"), [f("x"), floor, f("z")]))
        }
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

fn plot_building(plot: &Value, seed: u32, bake: &LevelBake) -> Option<(MeshSource, [[f32; 4]; 3])> {
    let crop = plot["crop"].as_str().unwrap_or(models::crops::CROPS[0]);
    let pts: Vec<(f64, f64)> = plot["pts"].as_array()?.iter().filter_map(|q| Some((q["x"].as_f64()?, q["z"].as_f64()?))).collect();
    let n = pts.len() as f64;
    let (cx, cz) = (pts.iter().map(|q| q.0).sum::<f64>() / n, pts.iter().map(|q| q.1).sum::<f64>() / n);
    let height = |x: f64, z: f64| ground(bake, x as f32, z as f32) as f64;
    let mid = height(cx, cz);
    let local = |x: f64, z: f64| height(cx + x, cz + z) - mid;
    let (m, lods) = models::crops::build_with_lods(crop, seed, &pts, plot["rows"].as_f64().unwrap_or(0.0), &local)?;
    let b = Building { head: json!({ "lods": lods }), p: m.pos, n: m.nrm, uv: m.uv, c: m.col };
    Some((building_mesh_on(&b, &|x, z| local(x as f64, z as f64) as f32), translation([cx as f32, mid as f32, cz as f32])))
}

fn placed_buildings(buildings: &[Building], plots: &Value, bake: &LevelBake) -> Result<Vec<(MeshSource, [[f32; 4]; 3])>, String> {
    let plots = plots.as_array().into_iter().flatten().enumerate().map(|(i, p)| plot_building(p, i as u32 + 1, bake).ok_or("bad crop plot")).collect::<Result<Vec<_>, _>>()?;
    Ok(buildings.iter().filter_map(|b| building_rows(&b.head, bake).map(|rows| (building_mesh(b, &rows, bake), rows))).chain(plots).collect())
}

fn ground_n(level: usize) -> usize {
    let s = terrain::Settings::default();
    [s.near_tile_m / s.near_stride_m, s.chunk_m / s.mid_stride_m, s.chunk_m / s.far_stride_m, s.horizon_blocks() as f64][level] as usize + 1
}

pub(super) fn assemble(inp: &Kept, level: LevelSource) -> Result<(Assets, Layout), String> {
    let mut a = Assets::default();
    let mut levels = BTreeMap::new();
    for (ring, slots) in TERRAIN_SLOTS.into_iter().enumerate() {
        let n = ground_n(ring);
        let count = (n * n + terrain::perimeter(n).len()) as u32;
        levels.insert(ring as i64, a.terrain.len());
        a.terrain.push(TerrainLevel { vertex_count: count, vertex_bytes: count * render::TERRAIN_VERTEX_BYTES, indices: terrain::indices_for(n).into_iter().map(|i| i as u32).collect(), slots });
    }
    let mut tufts = Tufts::new();
    for ((key, far), m) in tuft_meshes(&level.cover_kinds) {
        tufts.entry(key).or_default()[far as usize] = Some(a.meshes.len());
        a.meshes.push(m);
    }
    a.meshes.push(star_card());
    let card = a.meshes.len() - 1;
    let mut placed = Vec::new();
    for (mesh, rows) in placed_buildings(&level.buildings, &level.plots, &inp.bake.raw)? {
        placed.push((a.meshes.len(), rows));
        a.meshes.push(mesh);
    }
    let lines = [0, 1].map(|_| {
        a.meshes.push(line_slot());
        a.meshes.len() - 1
    });

    let frame = Texture::rgba8("road frame", inp.bake.raw.frame_n, inp.bake.raw.frame_n, inp.bake.raw.frame.clone());
    let mut textures = level.textures;
    let atlas = textures.pop().ok_or("no atlas")?;
    textures.push(frame);
    textures.push(atlas);
    textures.push(level.ground_ao);
    let (sheets, scales) = padded_sheets(&inp.sheets, &inp.season_layers[0]);
    a.material = Material {
        params: params::table(&Look {
            frame_size_m: inp.bake.raw.size as f32,
            frame_n: inp.bake.raw.frame_n as f32,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_building_on_a_slope_stands_on_its_lowest_corner() {
        let bake = LevelBake { size: 100.0, step: 100.0, n: 2, heights: [0u16, 1000, 0, 1000].iter().flat_map(|h| h.to_le_bytes()).collect(), ..Default::default() };
        let near = |got: [[f32; 4]; 3], want: [f32; 3]| assert!(got.iter().zip(want).all(|(r, w)| (r[3] - w).abs() < 1e-3), "{got:?}");
        let house = building_rows(&json!({ "kind": "house", "x": 10, "z": 20, "rot": 0, "L": 8, "W": 6 }), &bake).unwrap();
        near(house, [10.0, 5.6 - 0.1, 20.0]);
        let shop = building_rows(&json!({ "kind": "shop", "x": 10, "z": 20, "yaw": 0 }), &bake).unwrap();
        near(shop, [10.0, 6.0, 20.0]);
        assert!(building_rows(&json!({ "kind": "spectator" }), &bake).is_none(), "the crowd is drawn elsewhere");
    }

    #[test]
    fn a_turned_building_on_a_slope_is_drawn_where_its_solid_box_stands() {
        let bake = LevelBake { size: 100.0, step: 100.0, n: 2, heights: [0u16, 1000, 400, 2000].iter().flat_map(|h| h.to_le_bytes()).collect(), ..Default::default() };
        let rows = building_rows(&json!({ "x": 10, "z": 20, "rot": 0.6, "L": 20, "W": 6 }), &bake).unwrap();
        let solid = physics::statics::building(10.0, 20.0, 0.6, 20.0, 6.0, 5.0, &|x, z| ground(&bake, x as f32, z as f32) as f64).boxes[0];
        let bottom = solid.center[1] - solid.half[1];
        assert!((rows[1][3] - bottom).abs() < 1e-4, "drawn floor {} against solid floor {bottom}", rows[1][3]);
        let along = glam::Quat::from_array(solid.rot) * Vec3::X;
        assert!((along - Vec3::new(rows[0][0], rows[1][0], rows[2][0])).length() < 1e-5, "the ridge and the box point the same way");
    }

    #[test]
    fn a_shop_and_its_yard_fence_on_a_slope_are_solid_at_the_height_they_are_drawn() {
        let raw = LevelBake { size: 100.0, step: 100.0, n: 2, heights: [0u16, 1000, 400, 2000].iter().flat_map(|h| h.to_le_bytes()).collect(), ..Default::default() };
        let head = json!({ "kind": "shop", "shop": 0, "x": 10, "z": 20, "yaw": 0.6, "box": [-5, 5, -3, 3, 4], "fence": [[0.0, 9.0, 8.0, 0.1, 0.0, 1.2, 0.0]] });
        let rows = building_rows(&head, &raw).unwrap();
        let bodies = game::world::scenery(&level::Bake::new(raw), &json!({}), &[Building { head, p: vec![], n: vec![], uv: vec![], c: vec![] }]).unwrap();
        let of = |kind| bodies.iter().find(|b| b.kind == kind).unwrap().boxes[0];
        for part in [of(physics::statics::Kind::Shop), of(physics::statics::Kind::YardFence)] {
            assert!((part.center[1] - part.half[1] - rows[1][3]).abs() < 1e-3, "solid foot at {}, drawn at {}", part.center[1] - part.half[1], rows[1][3]);
        }
    }

    #[test]
    fn a_crop_plot_takes_only_the_room_its_own_crop_needs() {
        let bake = LevelBake { size: 100.0, step: 100.0, n: 2, heights: vec![0; 8], ..Default::default() };
        let plot = |crop: &str| json!({ "crop": crop, "rows": 0, "pts": [{ "x": 10, "z": 5 }, { "x": 30, "z": 5 }, { "x": 30, "z": 25 }, { "x": 10, "z": 25 }] });
        let placed = placed_buildings(&[], &json!([plot("Empty"), plot("Maize")]), &bake).unwrap();
        let [(bare, at), (grown, _)] = &placed[..] else { panic!("two plots, two meshes") };
        assert!(bare.vertices.len() * 2 < grown.vertices.len(), "bare soil holds no room for plants: {} {}", bare.vertices.len(), grown.vertices.len());
        assert!(bare.coarse.is_empty() && bare.lods[0].len() == bare.vertices.len(), "bare soil has one level, all of it drawn");
        assert!(!grown.coarse.is_empty() && grown.coarse.iter().all(|(_, ids)| !ids.is_empty()));
        assert_eq!([at[0][3], at[2][3]], [20.0, 15.0]);
        assert!(placed_buildings(&[], &json!([plot("Turnips")]), &bake).is_err());
    }

    #[test]
    fn a_crop_plot_on_a_slope_is_no_darker_downhill() {
        let bake = LevelBake { size: 100.0, step: 100.0, n: 2, heights: [0u16, 1000, 0, 1000].iter().flat_map(|h| h.to_le_bytes()).collect(), ..Default::default() };
        let plot = json!([{ "crop": "Empty", "rows": 0, "pts": [{ "x": 10, "z": 5 }, { "x": 30, "z": 5 }, { "x": 30, "z": 25 }, { "x": 10, "z": 25 }] }]);
        let (mesh, _) = &placed_buildings(&[], &plot, &bake).unwrap()[0];
        let reds = || mesh.vertices.iter().map(|v| v.color[0]);
        let (dark, bright) = (reds().fold(f32::MAX, f32::min), reds().fold(f32::MIN, f32::max));
        assert!(bright - dark < 0.01 * bright, "bare soil on an even slope is one shade: {dark} to {bright}");
    }

    #[test]
    fn a_farm_on_a_slope_darkens_each_building_from_its_own_foot() {
        let bake = LevelBake { size: 100.0, step: 100.0, n: 2, heights: [0u16, 1000, 0, 1000].iter().flat_map(|h| h.to_le_bytes()).collect(), ..Default::default() };
        let (origin, high, top) = (ground(&bake, 0.0, 0.0), ground(&bake, 20.0, 0.0), TUNED.building_base_height_m);
        let foot = high - origin;
        assert!(foot > 1.0);
        let farm = Building {
            head: json!({ "kind": "farm", "x": 0, "z": 0 }),
            p: vec![20.0, foot, 0.0, 20.0, foot + top, 0.0, -20.0, -foot + top, 0.0],
            n: vec![0.0; 9],
            uv: vec![0.0; 6],
            c: vec![1.0; 9],
        };
        let (mesh, _) = &placed_buildings(&[farm], &Value::Null, &bake).unwrap()[0];
        let red = |x: f32, y: f32| mesh.vertices.iter().find(|v| v.pos[0] == x && v.pos[1] == y).unwrap().color[0];
        assert!((red(20.0, foot) - (1.0 - TUNED.building_base_dark)).abs() < 1e-3, "the uphill wall is darkest at its foot");
        assert!((red(20.0, foot + top) - 1.0).abs() < 1e-3);
        assert!((red(-20.0, -foot + top) - 1.0).abs() < 1e-3, "the downhill wall is clear of the shade at the same height above its foot");
    }

    #[test]
    fn star_card_is_six_quads_across_the_sheet() {
        let m = star_card();
        assert_eq!(m.vertices.len(), STAR_CARDS * 6);
        assert!(m.vertices.iter().all(|v| (0.0..=1.0).contains(&v.u)));
    }

    #[test]
    fn every_near_tile_the_planner_keeps_has_a_gpu_slot() {
        let s = terrain::Settings::default();
        let (tile, reach) = (s.near_tile_m, terrain::planner::NEAR_REACH_M + terrain::planner::NEAR_KEEP_MARGIN_M);
        let span = (reach / tile) as i64 + 2;
        for here in [[0.0, 0.0], [tile / 2.0, 0.0], [tile / 2.0, tile / 2.0], [7.0, 3.0]] {
            let gap = |t: i64, p: f64| (p - p.clamp(t as f64 * tile, (t + 1) as f64 * tile)).abs();
            let kept = (-span..span).flat_map(|x| (-span..span).map(move |z| (x, z))).filter(|&(x, z)| gap(x, here[0]).hypot(gap(z, here[1])) <= reach).count();
            assert!(kept <= TERRAIN_SLOTS[0] as usize, "{kept} tiles");
        }
    }

    #[test]
    fn every_far_chunk_the_planner_keeps_has_a_gpu_slot() {
        let kept = (2 * (terrain::planner::PlanSettings::default().far_radius + 2) + 1).pow(2);
        assert!(kept <= TERRAIN_SLOTS[2] as i64, "{kept} chunks");
    }
}
