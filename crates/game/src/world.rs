//! The level's static solid scenery as physics bodies: buildings, shops, log piles and the wall round the map's edge.
use assets::buildings::Building;
use level::Bake;
use models::start_lines;
use physics::statics::{self, StaticBody};
use serde_json::Value;

pub fn shop_body(h: &Value, height: &dyn Fn(f64, f64) -> f64) -> Result<StaticBody, String> {
    let f = |k: &str| h[k].as_f64().ok_or_else(|| format!("shop has no {k}"));
    let raw = h["box"].as_array().filter(|a| a.len() == 5).ok_or("shop has no 5-value box")?;
    let bx: [f32; 5] = std::array::from_fn(|k| raw[k].as_f64().unwrap_or(0.0) as f32);
    let (x, z, yaw) = (f("x")?, f("z")?, f("yaw")?);
    let mut body = statics::shop(x, z, yaw, bx, height);
    if let Some(list) = pieces(&h["solids"])? {
        body.boxes = statics::pieces([x as f32, height(x, z) as f32, z as f32], yaw as f32, &list);
    }
    Ok(body)
}

fn yard_fence(h: &Value, height: &dyn Fn(f64, f64) -> f64) -> Result<Option<StaticBody>, String> {
    let f = |k: &str| h[k].as_f64().unwrap_or(0.0);
    let (x, z) = (f("x"), f("z"));
    let list = pieces(&h["fence"])?.filter(|l| !l.is_empty());
    Ok(list.map(|l| statics::yard_fence(statics::pieces([x as f32, height(x, z) as f32, z as f32], f("yaw") as f32, &l))))
}

fn pieces(rows: &Value) -> Result<Option<Vec<statics::Piece>>, String> {
    let Some(rows) = rows.as_array() else { return Ok(None) };
    let one = |row: &Value| -> Option<statics::Piece> {
        let v: Vec<f32> = row.as_array()?.iter().map(|v| v.as_f64().map(|v| v as f32)).collect::<Option<_>>()?;
        let [x, z, l, w, bottom, top, yaw] = v[..] else { return None };
        Some(statics::Piece { x, z, l, w, bottom, top, yaw })
    };
    rows.iter().map(|r| one(r).ok_or_else(|| format!("{r} is not a 7-value solid"))).collect::<Result<_, _>>().map(Some)
}

fn building_body(foot: &assets::buildings::Foot, top: f32, solids: &Value, height: &dyn Fn(f64, f64) -> f64) -> Result<StaticBody, String> {
    let mut body = statics::building(foot.x, foot.z, foot.rot, foot.l, foot.w, top, height);
    if let Some(list) = pieces(solids)? {
        let floor = statics::building_floor(foot.x, foot.z, foot.rot, foot.l, foot.w, height);
        body.boxes = statics::pieces([foot.x as f32, floor, foot.z as f32], -foot.rot as f32, &list);
    }
    Ok(body)
}

pub fn building_footprints(buildings: &[Building]) -> Vec<level::Footprint> {
    let mut out = Vec::new();
    for Building { head, .. } in buildings {
        let shop_box = head["box"].as_array().filter(|a| a.len() == 5 && head["kind"] == "shop");
        if let Some(b) = shop_box {
            let f = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
            out.push(level::Footprint::shop(f(&head["x"]), f(&head["z"]), f(&head["yaw"]), std::array::from_fn(|k| f(&b[k]))));
        }
        let feet = assets::buildings::footprints(head);
        out.extend(feet.iter().map(|p| level::Footprint::building(p.x as f32, p.z as f32, p.rot as f32, p.l as f32, p.w as f32)));
    }
    out
}

pub fn scenery(bake: &Bake, level: &Value, buildings: &[Building]) -> Result<Vec<StaticBody>, String> {
    let height = |x: f64, z: f64| bake.height(x, z);
    let mut out = Vec::new();
    for b in buildings {
        let h = &b.head;
        let f = |k: &str| h[k].as_f64().ok_or_else(|| format!("building has no {k}"));
        match h["kind"].as_str().unwrap_or("") {
            "shop" => {
                out.push(shop_body(h, &height)?);
                out.extend(yard_fence(h, &height)?);
            }
            "plot" | "spectator" => {}
            "farm" => {
                for (k, foot) in assets::buildings::footprints(h).iter().enumerate() {
                    out.push(building_body(foot, foot.h as f32, &h["parts"][k]["solids"], &height)?);
                }
            }
            _ => {
                let top = b.p.chunks(3).map(|v| v[1]).fold(0.0f32, f32::max);
                let foot = assets::buildings::Foot { x: f("x")?, z: f("z")?, rot: f("rot")?, l: f("L")?, w: f("W")?, h: 0.0 };
                out.push(building_body(&foot, top, &h["solids"], &height)?);
            }
        }
    }
    out.extend(crate::log_piles::bodies(bake, level));
    out.push(edge_wall(bake));
    Ok(out)
}

fn edge_wall(bake: &Bake) -> StaticBody {
    let last = bake.raw.n - 1;
    let (low, high) = (0..=last)
        .flat_map(|i| [(i, 0), (i, last), (0, i), (last, i)])
        .map(|(ix, iz)| bake.grid_height(ix, iz) as f32)
        .fold((f32::MAX, f32::MIN), |(low, high), h| (low.min(h), high.max(h)));
    statics::edge_wall(bake.raw.size as f32, low, high)
}

pub fn rally_lines(level: &Value, name: &str, seeds: &[i64]) -> Vec<(i64, f64, f64, f64)> {
    let mut out = Vec::new();
    for r in level["rallies"].as_array().into_iter().flatten().filter(|r| r["name"].as_str() == Some(name)) {
        for end in ["start", "finish"] {
            let e = &r[end];
            let (Some(x), Some(z)) = (e["x"].as_f64(), e["z"].as_f64()) else { continue };
            if let Some(seed) = crate::world_systems::rallies::variant_for(name, end, seeds) {
                out.push((seed, x, z, e["yaw"].as_f64().unwrap_or(0.0)));
            }
        }
    }
    out
}

pub fn rally_names(level: &Value) -> Vec<String> {
    level["rallies"].as_array().into_iter().flatten().filter_map(|r| r["name"].as_str().map(String::from)).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinePose {
    pub seed: i64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub stage: Option<usize>,
}

pub fn dress_line(pose: &LinePose, height: &dyn Fn(f64, f64) -> f64) -> start_lines::StartLine {
    let o = start_lines::Options { width: start_lines::WIDTH, len: start_lines::LEN, stage: pose.stage, ..Default::default() };
    let line = start_lines::build_on(pose.seed as u32, &o, &line_ground(pose, height));
    start_lines::StartLine { mesh: line.mesh.lit_at_yaw(pose.yaw), ..line }
}

pub fn line_ground<'a>(pose: &'a LinePose, height: &'a dyn Fn(f64, f64) -> f64) -> impl Fn(f64, f64) -> f64 + 'a {
    let (s, c) = pose.yaw.sin_cos();
    move |x, z| height(pose.x + c * x + s * z, pose.z - s * x + c * z) - pose.y
}

pub fn line_signs(pose: &LinePose, height: &dyn Fn(f64, f64) -> f64) -> Vec<crate::world_systems::rallies::Label> {
    let texts: Vec<Value> = dress_line(pose, height).texts.iter().map(|t| serde_json::json!({ "text": t.text, "color": t.color, "p": t.p, "q": t.q, "w": t.w, "h": t.h })).collect();
    crate::world_systems::rallies::line_labels(&Value::Array(texts), pose.x, pose.y, pose.z, pose.yaw)
}

pub fn line_seeds() -> Vec<i64> {
    start_lines::SEEDS.iter().map(|&s| s as i64).collect()
}

pub fn shop_labels(height: &dyn Fn(f64, f64) -> f64, buildings: &[Building]) -> Result<Vec<crate::world_systems::rallies::Label>, String> {
    let mut out = Vec::new();
    for b in buildings {
        if b.head["kind"].as_str() == Some("shop") {
            let f = |k: &str| b.head[k].as_f64().ok_or_else(|| format!("shop has no {k}"));
            let (x, z) = (f("x")?, f("z")?);
            out.extend(crate::world_systems::rallies::line_labels(&b.head["texts"], x, height(x, z), z, f("yaw")?));
        }
    }
    Ok(out)
}

impl crate::Game {
    pub fn set_rally(&mut self, name: &str) {
        self.rally = name.to_string();
        self.show_rally();
    }

    pub fn show_rally(&mut self) {
        let name = self.rally.clone();
        let Some(level) = self.level.as_ref() else { return };
        let lines = rally_lines(&level.json, &name, &line_seeds());
        let crowd = self.show_lines(&lines, None);
        if let Some(s) = self.spectators.as_mut() {
            s.set_extra(crowd, &mut self.world);
        }
    }

    pub fn show_lines(&mut self, lines: &[(i64, f64, f64, f64)], stage: Option<usize>) -> Vec<crate::spectators::GroupDef> {
        let Some(level) = self.level.as_mut() else { return Vec::new() };
        level.active.clear();
        let terrain = self.streamer.as_ref().map(|s| s.terrain.clone());
        let mut crowd = Vec::new();
        for &(seed, x, z, yaw) in lines {
            crowd.extend(crate::world_systems::rallies::crowd_defs(x, z, yaw));
            let y = terrain.as_ref().map_or(0.0, |t| t.bake.height(x, z));
            level.active.push(LinePose { seed, x, y, z, yaw, stage });
        }
        crowd
    }
}
