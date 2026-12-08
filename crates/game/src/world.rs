//! The level's static solid scenery as physics bodies: buildings, shops, log piles and the wall round the map's edge.
use level::Bake;
use models::start_lines;
use physics::statics::{self, StaticBody};
use serde_json::Value;

/// Everything solid that isn't trees, fences or bushes, in the order the Godot level adds it (buildings and shops, then piles, then the edge wall). `buildings_bin` is the level's `.buildings.bin`.
pub fn scenery(bake: &Bake, level: &Value, buildings_bin: &[u8]) -> Result<Vec<StaticBody>, String> {
    let height = |x: f64, z: f64| bake.height(x, z);
    let mut out = Vec::new();
    for b in assets::buildings::parse_bin(buildings_bin)? {
        let h = &b.head;
        let f = |k: &str| h[k].as_f64().ok_or_else(|| format!("building has no {k}"));
        match h["kind"].as_str().unwrap_or("") {
            "shop" => {
                let bx: Vec<f32> = h["box"].as_array().ok_or("shop has no box")?.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect();
                out.push(statics::shop(f("x")?, f("z")?, f("yaw")?, [bx[0], bx[1], bx[2], bx[3], bx[4]], &height));
            }
            "plot" => {} // crops have no collider
            "farm" => {
                for foot in assets::buildings::footprints(h) {
                    out.push(statics::building(foot.x, foot.z, foot.rot, foot.l, foot.w, foot.h as f32, &height));
                }
            }
            _ => {
                let top = b.p.chunks(3).map(|v| v[1]).fold(0.0f32, f32::max);
                out.push(statics::building(f("x")?, f("z")?, f("rot")?, f("L")?, f("W")?, top, &height));
            }
        }
    }
    out.extend(crate::log_piles::bodies(bake, level));
    out.push(statics::edge_wall(bake.raw.size as f32));
    Ok(out)
}

/// Adds a start line's collider standing at `(x, ground, z)` with its -z turned to `yaw` (`LevelRallies.line_model`); returns the body id.
pub fn place_start_line(gw: &mut physics::world::GodotWorld, shape: &physics::Shape, x: f64, ground: f64, z: f64, yaw: f64) -> u32 {
    let h = yaw as f32 / 2.0;
    let turned = shape.transformed([0.0; 3], [0.0, h.sin(), 0.0, h.cos()]);
    let id = gw.add_static(&turned, [x as f32, ground as f32, z as f32], 1, 1);
    gw.set_name(id, "Collider");
    id
}

/// Where each end of rally `name` (the level JSON's `rallies`) stands and which baked variant it draws: `(seed, x, z, yaw)`, start then finish. Empty for an unknown name or no variants.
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

/// The names of the level JSON's `rallies`, in order (`LevelRallies.names`).
pub fn rally_names(level: &Value) -> Vec<String> {
    level["rallies"].as_array().into_iter().flatten().filter_map(|r| r["name"].as_str().map(String::from)).collect()
}

/// One end of the shown rally: which baked variant stands at `(x, y, z)` (y is the ground) with its -z turned to `yaw`.
#[derive(Clone, Debug, PartialEq)]
pub struct LinePose {
    pub seed: i64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
}

/// The start line standing at `pose`, each of its objects set on the ground under it; `height` is the world's ground.
pub fn dress_line(pose: &LinePose, height: &dyn Fn(f64, f64) -> f64) -> start_lines::StartLine {
    let o = start_lines::Options { width: start_lines::WIDTH, len: start_lines::LEN, ..Default::default() };
    start_lines::build_on(pose.seed as u32, &o, &line_ground(pose, height))
}

/// The ground under a point of the line at `pose`, in the line's own space.
pub fn line_ground<'a>(pose: &'a LinePose, height: &'a dyn Fn(f64, f64) -> f64) -> impl Fn(f64, f64) -> f64 + 'a {
    let (s, c) = pose.yaw.sin_cos();
    move |x, z| height(pose.x + c * x + s * z, pose.z - s * x + c * z) - pose.y
}

/// The sign text of the line at `pose`, in world space.
pub fn line_signs(pose: &LinePose, height: &dyn Fn(f64, f64) -> f64) -> Vec<crate::world_systems::rallies::Label> {
    let texts: Vec<Value> = dress_line(pose, height).texts.iter().map(|t| serde_json::json!({ "text": t.text, "color": t.color, "p": t.p, "q": t.q, "w": t.w, "h": t.h })).collect();
    crate::world_systems::rallies::line_labels(&Value::Array(texts), pose.x, pose.y, pose.z, pose.yaw)
}

/// The seeds of the start-line variants there are to draw from.
pub fn line_seeds() -> Vec<i64> {
    start_lines::SEEDS.iter().map(|&s| s as i64).collect()
}

/// Every shop's sign text in world space, standing on the ground at the shop's origin like `LevelBuildings._shop`'s `Label3D`s.
pub fn shop_labels(height: &dyn Fn(f64, f64) -> f64, buildings_bin: &[u8]) -> Result<Vec<crate::world_systems::rallies::Label>, String> {
    let mut out = Vec::new();
    for b in assets::buildings::parse_bin(buildings_bin)? {
        if b.head["kind"].as_str() == Some("shop") {
            let f = |k: &str| b.head[k].as_f64().ok_or_else(|| format!("shop has no {k}"));
            let (x, z) = (f("x")?, f("z")?);
            out.extend(crate::world_systems::rallies::line_labels(&b.head["texts"], x, height(x, z), z, f("yaw")?));
        }
    }
    Ok(out)
}

impl crate::Game {
    /// Picks the rally whose lines show and stand solid and whose crowds line the road (`LevelRallies.active`); "" or an unknown name leaves none.
    pub fn set_rally(&mut self, name: &str) {
        self.trace_state.rally = name.to_string();
        self.show_rally();
    }

    /// Rebuilds the active rally's line colliders, poses (for drawing) and spectator crowds from `trace_state.rally` (`LevelRallies.show_active`).
    pub fn show_rally(&mut self) {
        let name = self.trace_state.rally.clone();
        let Some(level) = self.level.as_ref() else { return };
        let lines = rally_lines(&level.json, &name, &line_seeds());
        let crowd = self.show_lines(&lines);
        if let Some(s) = self.spectators.as_mut() {
            s.set_extra(crowd, &mut self.world);
        }
    }

    /// Stands start lines `(seed, x, z, yaw)` in the world, solid and drawn, in place of any shown before; returns the crowds that line them.
    pub fn show_lines(&mut self, lines: &[(i64, f64, f64, f64)]) -> Vec<crate::spectators::GroupDef> {
        let Some(level) = self.level.as_mut() else { return Vec::new() };
        for id in level.line_bodies.drain(..) {
            self.world.remove(id);
        }
        level.active.clear();
        let terrain = self.streamer.as_ref().map(|s| s.terrain.clone());
        let mut crowd = Vec::new();
        for &(seed, x, z, yaw) in lines {
            crowd.extend(crate::world_systems::rallies::crowd_defs(x, z, yaw));
            let y = terrain.as_ref().map_or(0.0, |t| t.bake.height(x, z));
            let pose = LinePose { seed, x, y, z, yaw };
            if let Some(t) = terrain.as_ref() {
                let height = |x: f64, z: f64| t.bake.height(x, z);
                let ground = line_ground(&pose, &height);
                let faces = statics::start_line_faces(&dress_line(&pose, &height).mesh.pos, &|x, z| ground(x as f64, z as f64) as f32);
                if let Some(shape) = physics::Shape::triangle_mesh(&faces) {
                    level.line_bodies.push(place_start_line(&mut self.world, &shape, x, y, z, yaw));
                }
            }
            level.active.push(pose);
        }
        crowd
    }
}
