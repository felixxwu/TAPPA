//! The level's roadside crowds (`level_spectators.gd` plus the per-group state of `spectator_group.gd`): which groups exist near the car, where their members stand, who is knocked into a ragdoll.
//! The steering itself is `crowd::Group`; this file places the groups, spawns and drops them with distance, and turns each knocked member into a Jolt capsule from `physics::ragdoll`.
use crate::crowd::{self, cell_key, point_grid, Group, Params, PointGrid, RoadCells, V2};
use config::Config;
use gdcompat::streams::hash01;
use gdcompat::{smoothstep, Rng, Vec3};
use level::Bake;
use physics::car::Car;
use physics::ragdoll::{RagdollPose, RagdollSpec, Ragdolls};
use physics::world::GodotWorld;
use serde_json::Value;

const CHECK_S: f64 = 0.5;
const PLACE_TRIES: usize = 30;
const TREE_TILE_M: f64 = 100.0;
pub const MODEL_COUNT: usize = 10;

/// One entry of the save's `spectators`: a disc of `n` people.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupDef {
    pub x: f64,
    pub z: f64,
    pub r: f64,
    pub n: usize,
    /// They may stand on the road (a road closed to the car behind tape).
    pub on_road: bool,
}

/// The ten baked figures: how far each one's feet sit above its origin, and the ragdoll capsule that fits the largest.
#[derive(Clone, Debug, PartialEq)]
pub struct Models {
    pub foot: Vec<f32>,
    pub height: f32,
    pub radius: f32,
}

impl Default for Models {
    fn default() -> Models {
        Models { foot: vec![0.0; MODEL_COUNT], height: 1.6, radius: 0.3 }
    }
}

impl Models {
    /// From each figure's mesh bounds `[x, y, z, size x, size y, z]` in node order, as `SpectatorGroup.setup` reads them.
    pub fn from_aabbs(aabbs: &[[f32; 6]]) -> Models {
        let mut m = Models { foot: Vec::new(), height: 1.6, radius: 0.3 };
        for (i, a) in aabbs.iter().enumerate() {
            m.foot.push(-a[1]);
            let (sx, sy, sz) = (a[3], a[4], a[5]);
            m.height = if i == 0 { sy.max(0.2) } else { m.height.max(sy) };
            m.radius = (if i > 0 { m.radius } else { 0.1 }).max(sx.max(sz) * 0.5);
        }
        m
    }

    /// From the neutral `spectators.glb.tapn` scene.
    pub fn from_neutral(bytes: &[u8]) -> Result<Models, String> {
        let (h, _) = assets::neutral::open(bytes, "scene")?;
        let mut out = Vec::new();
        for n in h["nodes"].as_array().ok_or("scene has no nodes")? {
            let mesh = n["mesh"].as_u64().ok_or("node has no mesh")? as usize;
            let a = h["meshes"][mesh]["surfaces"][0]["aabb"].as_array().ok_or("surface has no aabb")?;
            let v: Vec<f32> = a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            out.push([v[0], v[1], v[2], v[3], v[4], v[5]]);
        }
        Ok(Models::from_aabbs(&out))
    }
}

/// Where a car is, as the crowds see it at the start of a tick.
#[derive(Clone, Copy, Debug)]
pub struct CarPose {
    pub id: u32,
    pub origin: Vec3,
    pub forward: Vec3,
    pub velocity: Vec3,
}

impl CarPose {
    pub fn of(car: &Car) -> CarPose {
        let f = car.vehicle.transform.basis.column(2);
        CarPose { id: car.id, origin: car.vehicle.transform.origin, forward: Vec3::new(-f.x, -f.y, -f.z), velocity: car.vehicle.linear_velocity }
    }

    fn xz(&self) -> V2 {
        V2::new(self.origin.x, self.origin.z)
    }
}

/// A knocked-over member: its ragdoll body in the physics world.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub member: usize,
    pub id: u32,
}

/// A group that exists because the car is near.
pub struct Live {
    pub group: Group,
    pub model: Vec<usize>,
    pub bodies: Vec<Body>,
    params: Params,
}

/// A standing person to draw.
#[derive(Clone, Copy, Debug)]
pub struct Figure {
    pub model: usize,
    pub pos: [f32; 3],
    pub yaw: f32,
}

pub struct Spectators {
    pub defs: Vec<GroupDef>,
    /// In the order Godot's `_live` dictionary holds them; `None` is a group that placed nobody (kept, so it isn't rebuilt every check).
    pub live: Vec<(usize, Option<Live>)>,
    pub models: Models,
    own: Option<usize>,
    since: f64,
    footprint: Vec<V2>,
    ragdolls: Ragdolls,
}

/// `LevelSpectators.wants_alive`: a group appears inside `spawn_m` and stays until the car is past `despawn_m`.
pub fn wants_alive(alive: bool, dist: f64, spawn_m: f64, despawn_m: f64) -> bool {
    dist <= if alive { despawn_m } else { spawn_m }
}

pub fn near_point(p: V2, grid: &PointGrid, cell: f64, radius: f64) -> bool {
    if grid.is_empty() || cell <= 0.0 || radius <= 0.0 {
        return false;
    }
    let r2 = radius * radius;
    let base = cell_key(p, cell);
    for ox in -1..=1 {
        for oz in -1..=1 {
            if let Some(points) = grid.get(&(base.0 + ox, base.1 + oz)) {
                if points.iter().any(|q| p.distance_squared_to(*q) as f64 <= r2) {
                    return true;
                }
            }
        }
    }
    false
}

/// `LevelSpectators.place`: up to `count` seeded standing spots inside the disc, off the road, clear of obstacles and `separation` apart.
pub fn place(centre: V2, radius: f64, count: usize, separation: f64, road: &RoadCells, obstacles: &PointGrid, cell: f64, avoid: f64, seed: i64) -> Vec<V2> {
    let mut rng = Rng::new(0);
    rng.seed(seed as u64);
    let mut out: Vec<V2> = Vec::new();
    for _ in 0..count * PLACE_TRIES {
        if out.len() >= count {
            break;
        }
        let angle = (rng.randf() as f64 * std::f64::consts::TAU) as f32;
        let dir = V2::new(angle.cos(), angle.sin());
        let p = centre.add(dir.mul(radius).mul((rng.randf() as f64).sqrt()));
        if road.contains(&crowd::cell_of(p)) || near_point(p, obstacles, cell, avoid) {
            continue;
        }
        if out.iter().all(|q| q.distance_squared_to(p) as f64 >= separation * separation) {
            out.push(p);
        }
    }
    out
}

/// `LevelSpectators.edge_homes`: each member's spot just off the road's edge when there is room, else where it stands.
/// `cells` is the road in the order it was rasterised, which is the order Godot's dictionary kept.
pub fn edge_homes(members: &[V2], cells: &[(i32, i32)], road: &RoadCells, gap: f64, spacing: f64) -> Vec<V2> {
    let mut homes = members.to_vec();
    let mut edge = Vec::new();
    for c in cells {
        if [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|o| !road.contains(&(c.0 + o.0, c.1 + o.1))) {
            edge.push(V2::new(c.0 as f32, c.1 as f32).add(V2::new(0.5, 0.5)).mul(crowd::CELL_M));
        }
    }
    if edge.is_empty() {
        return homes;
    }
    let mut near = Vec::new();
    let mut near_d = Vec::new();
    for m in members {
        let mut best = edge[0];
        for q in &edge {
            if q.distance_squared_to(*m) < best.distance_squared_to(*m) {
                best = *q;
            }
        }
        near.push(best);
        near_d.push(best.distance_to(*m));
    }
    let mut order: Vec<usize> = (0..members.len()).collect();
    order.sort_by(|a, b| near_d[*a].partial_cmp(&near_d[*b]).unwrap_or(std::cmp::Ordering::Equal));
    let mut taken: Vec<V2> = Vec::new();
    for i in order {
        let orig = members[i];
        let reach = crowd::CELL_M * 0.5 + gap;
        let target = near[i].add(orig.sub(near[i]).normalized().mul(reach));
        let mut pick = orig;
        if near_d[i] as f64 > reach {
            let back = orig.sub(target);
            let steps = (back.length() as f64 / spacing) as i64;
            for k in 0..=steps {
                let p = target.add(back.normalized().mul(k as f64).mul(spacing));
                if k == steps && k as f64 * spacing >= back.length() as f64 {
                    break;
                }
                if road.contains(&crowd::cell_of(p)) {
                    continue;
                }
                if taken.iter().all(|t| t.distance_to(p) as f64 >= spacing) {
                    pick = p;
                    break;
                }
            }
        }
        homes[i] = pick;
        taken.push(pick);
    }
    homes
}

/// `LevelSpectators.assign_models`: a model index per member, seeded so a respawned group looks the same.
pub fn assign_models(n: usize, models: usize, seed: i64) -> Vec<usize> {
    if models <= 1 {
        return vec![0; n];
    }
    (0..n).map(|i| (hash01(i as i64, 0, seed, 73) * models as f64) as usize % models).collect()
}

/// `LevelSpectators.road_cells_near`: the road cells in the box round `centre`, in raster order, where `surface` gives the road weight.
pub fn road_cells_near(centre: V2, reach: f64, surface: &dyn Fn(f64, f64) -> f32) -> (Vec<(i32, i32)>, RoadCells) {
    let r = V2::new(reach as f32, reach as f32);
    let lo = crowd::cell_of(centre.sub(r));
    let hi = crowd::cell_of(centre.add(r));
    let (mut cells, mut set) = (Vec::new(), RoadCells::new());
    for cx in lo.0..=hi.0 {
        for cz in lo.1..=hi.1 {
            if surface((cx as f64 + 0.5) * crowd::CELL_M, (cz as f64 + 0.5) * crowd::CELL_M) > 0.5 {
                cells.push((cx, cz));
                set.insert((cx, cz));
            }
        }
    }
    (cells, set)
}

/// `LevelSpectators.road_only`: the road weight without the gravel pads round buildings, which spectators may stand on.
pub fn road_only(bake: &Bake, x: f64, z: f64) -> f32 {
    let near = bake.road_nearest(x, z);
    (1.0 - smoothstep(near[2] as f64 - 0.5, near[2] as f64 + 0.5, near[0] as f64)) as f32
}

/// `LevelSpectators.tree_points_near`: baked tree positions within `reach` of `centre`.
pub fn tree_points_near(bake: &Bake, centre: V2, reach: f64) -> Vec<V2> {
    let raw = &bake.raw;
    let n = raw.tree_tile_n;
    let mut out = Vec::new();
    if n <= 0 {
        return out;
    }
    let tile = |x: f64, z: f64| {
        let t = |v: f64| (((v + raw.size / 2.0) / TREE_TILE_M).floor() as i64).clamp(0, n - 1);
        t(z) * n + t(x)
    };
    let a = tile(centre.x as f64 - reach, centre.y as f64 - reach);
    let b = tile(centre.x as f64 + reach, centre.y as f64 + reach);
    for tz in (a as f64 / n as f64).floor() as i64..=(b as f64 / n as f64).floor() as i64 {
        for tx in a % n..=b % n {
            let t = (tz * n + tx) as usize;
            let (Some(first), Some(end)) = (raw.tree_tile_first.get(t), raw.tree_tile_first.get(t + 1)) else { continue };
            for k in *first as usize..*end as usize {
                let at = V2::new(raw.tree_xf[k * 12 + 3], raw.tree_xf[k * 12 + 11]);
                if at.distance_to(centre) as f64 <= reach {
                    out.push(at);
                }
            }
        }
    }
    out
}

/// `LevelBuildings.footprint_points`: points round each plain building's footprint, for crowds to steer clear of.
pub fn footprint_points(buildings_bin: &[u8]) -> Result<Vec<V2>, String> {
    let mut out = Vec::new();
    for b in assets::buildings::parse_bin(buildings_bin)? {
        for foot in assets::buildings::footprints(&b.head) {
            let centre = V2::new(foot.x as f32, foot.z as f32);
            let rot = foot.rot as f32;
            let half = V2::new(foot.l as f32, foot.w as f32).div(2.0);
            let (s, c) = rot.sin_cos();
            let turn = |v: V2| V2::new(v.x * c - v.y * s, v.x * s + v.y * c);
            for k in -(half.x as i32)..=(half.x as i32) {
                for sy in [-half.y, half.y] {
                    out.push(centre.add(turn(V2::new(k as f32, sy))));
                }
            }
            for k in -(half.y as i32)..=(half.y as i32) {
                for sx in [-half.x, half.x] {
                    out.push(centre.add(turn(V2::new(sx, k as f32))));
                }
            }
        }
    }
    Ok(out)
}

/// The save's `spectators` list: each `{x, z, r, n}`.
pub fn defs_from_json(level: &Value) -> Vec<GroupDef> {
    let f = |g: &Value, k: &str| g[k].as_f64().unwrap_or(0.0);
    level["spectators"].as_array().into_iter().flatten().map(|g| GroupDef { x: f(g, "x"), z: f(g, "z"), r: f(g, "r"), n: f(g, "n") as usize, on_road: false }).collect()
}

/// `GameConfig.spectator_params()` as `Params`.
pub fn params_from(cfg: &Config) -> Params {
    let f = |k: &str| cfg.f64(&format!("spectator_{k}"));
    Params {
        separation_m: f("separation_m"),
        tree_avoid_m: f("tree_avoid_m"),
        tree_cell_m: f("tree_avoid_m").max(0.5),
        flee_radius_m: f("flee_radius_m"),
        knock_radius_m: f("knock_radius_m"),
        max_speed_mps: f("max_speed_mps"),
        accel_mps2: f("accel_mps2"),
        active_radius_m: f("active_radius_m"),
        sim_interval: cfg.i64("spectator_sim_interval"),
        road_probe_m: f("road_probe_m"),
        anchor_dead_zone_m: f("separation_m"),
        w_separation: f("w_separation"),
        w_flee: f("w_flee"),
        w_road: f("w_road"),
        w_obstacle: f("w_obstacle"),
        w_anchor: f("w_anchor"),
        knock_speed_factor: f("knock_speed_factor"),
        knock_speed_min: f("knock_speed_min"),
        knock_speed_max: f("knock_speed_max"),
        knock_lift_ratio: f("knock_lift_ratio"),
        knock_spin: f("knock_spin"),
        ragdoll_mass_kg: f("ragdoll_mass_kg"),
        despawn_behind_m: f("despawn_behind_m"),
        drag_strength: f("drag_strength"),
        seed: 0,
    }
}

impl Spectators {
    pub fn new(defs: Vec<GroupDef>, footprint: Vec<V2>, models: Models, cfg: &Config) -> Spectators {
        let ragdolls = Spectators::capsule(&models, cfg);
        Spectators { defs, live: Vec::new(), models, own: None, since: 0.0, footprint, ragdolls }
    }

    fn capsule(models: &Models, cfg: &Config) -> Ragdolls {
        Ragdolls::new(RagdollSpec::new(models.radius, models.height, cfg.f64("spectator_ragdoll_mass_kg") as f32))
    }

    pub fn set_models(&mut self, models: Models, cfg: &Config) {
        self.ragdolls = Spectators::capsule(&models, cfg);
        self.models = models;
    }

    /// `LevelSpectators.set_extra`: replaces the groups added on top of the save's own, dropping any of the old ones alive.
    pub fn set_extra(&mut self, extra: Vec<GroupDef>, gw: &mut GodotWorld) {
        let own = *self.own.get_or_insert(self.defs.len());
        let mut keep = Vec::new();
        for (i, l) in std::mem::take(&mut self.live) {
            match l {
                Some(l) if i >= own => self.drop_bodies(&l, gw),
                _ if i >= own => {}
                l => keep.push((i, l)),
            }
        }
        self.live = keep;
        self.defs.truncate(own);
        self.defs.extend(extra);
    }

    fn drop_bodies(&self, l: &Live, gw: &mut GodotWorld) {
        for b in &l.bodies {
            self.ragdolls.remove(gw, b.id);
        }
    }

    pub fn live_count(&self) -> usize {
        self.live.iter().filter(|(_, l)| l.is_some()).count()
    }

    pub fn group(&self, i: usize) -> Option<&Live> {
        self.live.iter().find(|(k, _)| *k == i).and_then(|(_, l)| l.as_ref())
    }

    /// `LevelSpectators.restart`: drops every crowd and places the ones near `car` afresh.
    pub fn restart(&mut self, car: &CarPose, cfg: &Config, bake: &Bake, gw: &mut GodotWorld) {
        for (_, l) in std::mem::take(&mut self.live) {
            if let Some(l) = l {
                self.drop_bodies(&l, gw);
            }
        }
        self.since = 0.0;
        self.refresh(car.xz(), cfg, bake, gw);
    }

    /// One physics tick of `LevelSpectators` and then of each live group, as Godot orders its nodes. Returns how many members the car knocked down.
    pub fn tick(&mut self, dt: f64, car: &CarPose, cfg: &Config, bake: &Bake, gw: &mut GodotWorld) -> usize {
        gw.world.ragdolls_ignore(car.id);
        self.since += dt;
        if self.since >= CHECK_S {
            self.since = 0.0;
            self.refresh(car.xz(), cfg, bake, gw);
        }
        let mut knocks = 0;
        let ragdolls = &self.ragdolls;
        for (_, l) in self.live.iter_mut() {
            if let Some(l) = l {
                knocks += step_group(l, ragdolls, dt, car, bake, gw);
            }
        }
        knocks
    }

    /// `LevelSpectators.refresh`: spawns the groups the car has come near and frees the ones it has left.
    pub fn refresh(&mut self, car_xz: V2, cfg: &Config, bake: &Bake, gw: &mut GodotWorld) {
        let (spawn_m, despawn_m) = (cfg.f64("level_spectator_spawn_m"), cfg.f64("level_spectator_despawn_m"));
        for i in 0..self.defs.len() {
            let g = self.defs[i];
            let d = car_xz.distance_to(V2::new(g.x as f32, g.z as f32)) as f64;
            let at = self.live.iter().position(|(k, _)| *k == i);
            let alive = at.is_some();
            if wants_alive(alive, d, spawn_m, despawn_m) == alive {
                continue;
            }
            match at {
                Some(p) => {
                    if let Some(l) = self.live.remove(p).1 {
                        self.drop_bodies(&l, gw);
                    }
                }
                None => {
                    let l = self.spawn(i, g, car_xz, cfg, bake);
                    self.live.push((i, l));
                }
            }
        }
    }

    fn spawn(&self, i: usize, g: GroupDef, car_xz: V2, cfg: &Config, bake: &Bake) -> Option<Live> {
        if !cfg.bool("spectators_enabled") {
            return None;
        }
        let mut p = params_from(cfg);
        let centre = V2::new(g.x as f32, g.z as f32);
        let reach = g.r + p.road_probe_m + 2.0;
        let (cells, road) = if g.on_road { (Vec::new(), RoadCells::new()) } else { road_cells_near(centre, reach, &|x, z| road_only(bake, x, z)) };
        let mut obstacles = tree_points_near(bake, centre, reach + p.tree_avoid_m);
        obstacles.extend(self.footprint.iter().filter(|q| q.distance_to(centre) as f64 <= reach + p.tree_avoid_m));
        let grid = point_grid(&obstacles, p.tree_cell_m);
        let seed = (hash01(i as i64, 0, 0, 71) * 1_000_000.0) as i64;
        let members = place(centre, g.r, g.n, cfg.f64("spectator_separation_m"), &road, &grid, p.tree_cell_m, p.tree_avoid_m, seed);
        if members.is_empty() {
            return None;
        }
        let homes = edge_homes(&members, &cells, &road, cfg.f64("level_spectator_edge_gap_m"), cfg.f64("spectator_separation_m") * 1.5);
        p.road_probe_m = cfg.f64("level_spectator_road_probe_m");
        p.w_anchor = cfg.f64("level_spectator_walk_mps");
        p.seed = seed;
        let model = assign_models(members.len(), self.models.foot.len().max(1), seed);
        let mut group = Group::new(members, Some(homes), p.clone(), road, grid);
        group.face_car = true;
        for k in 0..group.pos.len() {
            group.yaw[k] = crowd::face_yaw(group.pos[k], car_xz) as f32;
        }
        Some(Live { group, model, bodies: Vec::new(), params: p })
    }

    /// The people still standing, feet on `ground(x, z)`.
    pub fn figures(&self, ground: &dyn Fn(f64, f64) -> f64) -> Vec<Figure> {
        let mut out = Vec::new();
        for (_, l) in &self.live {
            let Some(l) = l else { continue };
            for k in 0..l.group.pos.len() {
                if l.group.upright[k] {
                    let (x, z) = (l.group.pos[k].x, l.group.pos[k].y);
                    let y = ground(x as f64, z as f64) + self.models.foot[l.model[k]] as f64;
                    out.push(Figure { model: l.model[k], pos: [x, y as f32, z], yaw: l.group.yaw[k] });
                }
            }
        }
        out
    }

    /// The knocked-over people: model and the ragdoll's pose.
    pub fn fallen(&self, gw: &GodotWorld) -> Vec<(usize, RagdollPose)> {
        let mut out = Vec::new();
        for (_, l) in &self.live {
            let Some(l) = l else { continue };
            for b in &l.bodies {
                out.push((l.model[b.member], self.ragdolls.pose(gw, b.id)));
            }
        }
        out
    }
}

/// `SpectatorGroup._physics_process` for one group: knock whoever the car reached, steer the rest, retire ragdolls left behind.
fn step_group(l: &mut Live, ragdolls: &Ragdolls, dt: f64, car: &CarPose, bake: &Bake, gw: &mut GodotWorld) -> usize {
    let knocked = l.group.step(dt, car.xz());
    let forward = [car.forward.x, car.forward.y, car.forward.z];
    for k in &knocked {
        let (lin, ang) = crowd::knock_launch([car.velocity.x, car.velocity.y, car.velocity.z], forward, &l.params, &mut l.group.rng);
        let ground = bake.height(k.at.x as f64, k.at.y as f64) as f32;
        let id = ragdolls.spawn(gw, [k.at.x, ragdolls.body_y(ground), k.at.y], lin, ang);
        l.bodies.push(Body { member: k.member, id });
    }
    age_ragdolls(l, ragdolls, car, gw);
    knocked.len()
}

fn age_ragdolls(l: &mut Live, ragdolls: &Ragdolls, car: &CarPose, gw: &mut GodotWorld) {
    let behind = l.params.despawn_behind_m;
    l.bodies.retain(|b| {
        let p = ragdolls.pose(gw, b.id).pos;
        let to = Vec3::new(p[0], p[1], p[2]) - car.origin;
        let gone = to.dot(car.forward) < 0.0 && to.length() as f64 > behind;
        if gone {
            ragdolls.remove(gw, b.id);
        }
        !gone
    });
}
