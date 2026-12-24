//! The level's roadside crowds: which groups exist near the car, where their members stand, who is knocked into a ragdoll.
use crate::crowd::{self, cell_key, point_grid, CarSpine, Group, Params, PointGrid, RoadCells, V2};
use assets::buildings::Building;
use config::Config;
use gdcompat::streams::hash01;
use gdcompat::{smoothstep, Rng, Transform3D, Vec3};
use level::Bake;
use physics::car::{Car, STORM_WEATHER};
use physics::ragdoll::{RagdollPose, RagdollSpec, Ragdolls};
use physics::world::GameWorld;
use serde_json::Value;

const CHECK_S: f64 = 0.5;
const PLACE_TRIES: usize = 30;
const INTERIOR_STEP_M: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupDef {
    pub x: f64,
    pub z: f64,
    pub r: f64,
    pub n: usize,
    pub on_road: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Models {
    pub foot: Vec<f32>,
    pub height: f32,
    pub radius: f32,
}

impl Models {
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

    pub fn from_buildings(buildings: &[Building]) -> Result<Models, String> {
        let mut boxes = Vec::new();
        for b in buildings {
            if b.head["kind"] == "spectator" {
                let v: Vec<f32> = b.head["box"].as_array().ok_or("spectator has no box")?.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
                boxes.push(<[f32; 6]>::try_from(v).map_err(|_| "spectator box isn't six numbers")?);
            }
        }
        if boxes.is_empty() {
            return Err("buildings bin has no spectator figures; re-bake it with bake_buildings".into());
        }
        Ok(Models::from_aabbs(&boxes))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CarPose {
    pub id: u32,
    pub origin: Vec3,
    pub forward: Vec3,
    pub velocity: Vec3,
    pub spine_half_m: f32,
}

impl CarPose {
    pub fn of(car: &Car, half_length: f32, half_width: f32) -> CarPose {
        CarPose::at(car.id, &car.vehicle.transform, car.vehicle.linear_velocity, half_length, half_width)
    }

    pub fn at(id: u32, transform: &Transform3D, velocity: Vec3, half_length: f32, half_width: f32) -> CarPose {
        let f = transform.basis.column(2);
        CarPose { id, origin: transform.origin, forward: Vec3::new(-f.x, -f.y, -f.z), velocity, spine_half_m: (half_length - half_width).max(0.0) }
    }

    fn xz(&self) -> V2 {
        V2::new(self.origin.x, self.origin.z)
    }

    fn spine(&self) -> CarSpine {
        CarSpine { centre: self.xz(), to_nose: V2::new(self.forward.x, self.forward.z).mul(self.spine_half_m as f64) }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub member: usize,
    pub id: u32,
}

pub struct Live {
    pub group: Group,
    pub model: Vec<usize>,
    pub bodies: Vec<Body>,
    params: Params,
}

#[derive(Clone, Copy, Debug)]
pub struct Figure {
    pub model: usize,
    pub pos: [f32; 3],
    pub yaw: f32,
}

pub struct Spectators {
    pub defs: Vec<GroupDef>,
    pub live: Vec<(usize, Option<Live>)>,
    pub models: Models,
    own: Option<usize>,
    since: f64,
    footprint: Vec<V2>,
    ragdolls: Ragdolls,
    umbrella: bool,
}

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

pub fn edge_homes(members: &[V2], cells: &[(i32, i32)], road: &RoadCells, blocked: &dyn Fn(V2) -> bool, gap: f64, spacing: f64) -> Vec<V2> {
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
                if road.contains(&crowd::cell_of(p)) || blocked(p) {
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

pub fn umbrella_weather(weather: &str) -> bool {
    weather == STORM_WEATHER
}

pub fn assign_models(n: usize, models: usize, seed: i64, umbrella: bool) -> Vec<usize> {
    if models <= 1 {
        return vec![0; n];
    }
    let half = models / 2;
    let (start, count) = if umbrella { (half, models - half) } else { (0, half) };
    (0..n).map(|i| start + ((hash01(i as i64, 0, seed, 73) * count as f64) as usize % count)).collect()
}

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

pub fn road_weight_ignoring_gravel_pads(bake: &Bake, x: f64, z: f64) -> f32 {
    bake.road_nearest(x, z).map_or(0.0, |n| {
        let half = n.half_width_m as f64;
        (1.0 - smoothstep(half - 0.5, half + 0.5, n.dist_m as f64)) as f32
    })
}

pub fn tree_points_near(bake: &Bake, centre: V2, reach: f64) -> Vec<V2> {
    let at = |id| bake.raw.tree_at(id);
    bake.raw.trees_near(centre.x, centre.y, reach).into_iter().map(|id| V2::new(at(id)[0], at(id)[1])).collect()
}

pub fn footprint_points(footprints: &[level::Footprint]) -> Vec<V2> {
    let mut out = Vec::new();
    for foot in footprints {
        let centre = V2::new(foot.centre[0], foot.centre[1]);
        let half = V2::new(foot.half_length_width[0], foot.half_length_width[1]);
        let [c, s] = foot.length_dir;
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
        let across = |half: f32| {
            let inner = (half - INTERIOR_STEP_M).max(0.0);
            let steps = (2.0 * inner / INTERIOR_STEP_M).ceil().max(1.0) as i32;
            (0..=steps).map(move |i| inner * (2.0 * i as f32 / steps as f32 - 1.0))
        };
        if half.x > INTERIOR_STEP_M && half.y > INTERIOR_STEP_M {
            out.extend(across(half.x).flat_map(|x| across(half.y).map(move |y| V2::new(x, y))).map(|v| centre.add(turn(v))));
        }
    }
    out
}

pub fn defs_from_json(level: &Value) -> Vec<GroupDef> {
    let f = |g: &Value, k: &str| g[k].as_f64().unwrap_or(0.0);
    level["spectators"].as_array().into_iter().flatten().map(|g| GroupDef { x: f(g, "x"), z: f(g, "z"), r: f(g, "r"), n: f(g, "n") as usize, on_road: false }).collect()
}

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
        despawn_behind_m: f("despawn_behind_m"),
        seed: 0,
    }
}

impl Spectators {
    pub fn new(defs: Vec<GroupDef>, footprint: Vec<V2>, models: Models, cfg: &Config) -> Spectators {
        let ragdolls = Spectators::capsule(&models, cfg);
        Spectators { defs, live: Vec::new(), models, own: None, since: 0.0, footprint, ragdolls, umbrella: false }
    }

    pub fn set_weather(&mut self, weather: &str) {
        let umbrella = umbrella_weather(weather);
        if umbrella == self.umbrella {
            return;
        }
        self.umbrella = umbrella;
        let total = self.models.foot.len().max(1);
        for (_, l) in &mut self.live {
            if let Some(l) = l {
                l.model = assign_models(l.group.pos.len(), total, l.params.seed, umbrella);
            }
        }
    }

    fn capsule(models: &Models, cfg: &Config) -> Ragdolls {
        Ragdolls::new(RagdollSpec::new(models.radius, models.height, cfg.f64("spectator_ragdoll_mass_kg") as f32))
    }

    pub fn set_extra(&mut self, extra: Vec<GroupDef>, gw: &mut GameWorld) {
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

    fn drop_bodies(&self, l: &Live, gw: &mut GameWorld) {
        for b in &l.bodies {
            self.ragdolls.remove(gw, b.id);
        }
    }

    pub fn group(&self, i: usize) -> Option<&Live> {
        self.live.iter().find(|(k, _)| *k == i).and_then(|(_, l)| l.as_ref())
    }

    pub fn restart(&mut self, car: &CarPose, cfg: &Config, bake: &Bake, gw: &mut GameWorld) {
        for (_, l) in std::mem::take(&mut self.live) {
            if let Some(l) = l {
                self.drop_bodies(&l, gw);
            }
        }
        self.since = 0.0;
        self.refresh(car.xz(), cfg, bake, gw);
    }

    pub fn tick(&mut self, dt: f64, car: &CarPose, cfg: &Config, bake: &Bake, gw: &mut GameWorld) -> usize {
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

    pub fn refresh(&mut self, car_xz: V2, cfg: &Config, bake: &Bake, gw: &mut GameWorld) {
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
        let (cells, road) = if g.on_road { (Vec::new(), RoadCells::new()) } else { road_cells_near(centre, reach, &|x, z| road_weight_ignoring_gravel_pads(bake, x, z)) };
        let road_box_corner_m = reach * std::f64::consts::SQRT_2;
        let obstacle_reach = road_box_corner_m + p.tree_avoid_m;
        let mut obstacles = tree_points_near(bake, centre, obstacle_reach);
        obstacles.extend(self.footprint.iter().filter(|q| q.distance_to(centre) as f64 <= obstacle_reach));
        let grid = point_grid(&obstacles, p.tree_cell_m);
        let seed = (hash01(i as i64, 0, 0, 71) * 1_000_000.0) as i64;
        let members = place(centre, g.r, g.n, cfg.f64("spectator_separation_m"), &road, &grid, p.tree_cell_m, p.tree_avoid_m, seed);
        if members.is_empty() {
            return None;
        }
        let homes = edge_homes(&members, &cells, &road, &|q| near_point(q, &grid, p.tree_cell_m, p.tree_avoid_m), cfg.f64("level_spectator_edge_gap_m"), cfg.f64("spectator_separation_m") * 1.5);
        p.road_probe_m = cfg.f64("level_spectator_road_probe_m");
        p.w_anchor = cfg.f64("level_spectator_walk_mps");
        p.seed = seed;
        let model = assign_models(members.len(), self.models.foot.len().max(1), seed, self.umbrella);
        let mut group = Group::new(members, Some(homes), p.clone(), road, grid);
        group.face_car = true;
        for k in 0..group.pos.len() {
            group.yaw[k] = crowd::face_yaw(group.pos[k], car_xz) as f32;
        }
        Some(Live { group, model, bodies: Vec::new(), params: p })
    }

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

    pub fn fallen(&self, gw: &GameWorld) -> Vec<(usize, RagdollPose)> {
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

fn step_group(l: &mut Live, ragdolls: &Ragdolls, dt: f64, car: &CarPose, bake: &Bake, gw: &mut GameWorld) -> usize {
    let overhead = car.origin.y > ragdolls.head_y(bake.height(car.origin.x as f64, car.origin.z as f64) as f32);
    let knocked = l.group.step(dt, car.spine(), overhead);
    let forward = [car.forward.x, car.forward.y, car.forward.z];
    for k in &knocked {
        let (lin, ang) = crowd::knock_launch([car.velocity.x, car.velocity.y, car.velocity.z], forward, &l.params, &mut l.group.rng);
        let ground = bake.height(k.at.x as f64, k.at.y as f64) as f32;
        let id = ragdolls.spawn(gw, [k.at.x, ragdolls.body_y(ground), k.at.y], l.group.yaw[k.member], lin, ang);
        l.bodies.push(Body { member: k.member, id });
    }
    age_ragdolls(l, ragdolls, car, gw);
    knocked.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::bake::LevelBake;

    #[test]
    fn changing_the_weather_swaps_a_live_group_between_the_model_sets() {
        let cfg = Config::defaults();
        let models = Models { foot: vec![0.0; 40], height: 1.6, radius: 0.3 };
        let mut s = Spectators::new(Vec::new(), Vec::new(), models, &cfg);
        let mut p = params_from(&cfg);
        p.seed = 77;
        let members: Vec<V2> = (0..8).map(|i| V2::new(i as f32 * 2.0, 0.0)).collect();
        let group = Group::new(members.clone(), Some(members), p.clone(), RoadCells::new(), PointGrid::default());
        let dry = assign_models(8, 40, 77, false);
        s.live.push((0, Some(Live { group, model: dry.clone(), bodies: Vec::new(), params: p })));
        s.set_weather("dry");
        assert_eq!(s.live[0].1.as_ref().unwrap().model, dry);
        s.set_weather("storm");
        let wet = s.live[0].1.as_ref().unwrap().model.clone();
        assert!(wet.iter().all(|m| (20..40).contains(m)), "{wet:?}");
        assert_eq!(wet, assign_models(8, 40, 77, true));
        s.set_weather("snow");
        assert_eq!(s.live[0].1.as_ref().unwrap().model, dry);
    }

    #[test]
    fn a_knocked_member_starts_its_fall_facing_the_way_it_stood() {
        let n = 11usize;
        let raw = LevelBake { size: 100.0, step: 10.0, n: n as i64, heights: vec![0; n * n * 2], ..Default::default() };
        let mut gw = GameWorld::new();
        let p = params_from(&Config::defaults());
        let mut group = Group::new(vec![V2::ZERO], None, p.clone(), RoadCells::new(), PointGrid::default());
        let yaw = 2.0f32;
        group.yaw[0] = yaw;
        let mut l = Live { group, model: vec![0], bodies: Vec::new(), params: p };
        let ragdolls = Ragdolls::new(RagdollSpec::new(0.3, 1.6, 65.0));
        let car = CarPose { id: 0, origin: Vec3::new(0.0, 0.0, 0.0), forward: Vec3::new(0.0, 0.0, -1.0), velocity: Vec3::new(0.0, 0.0, -10.0), spine_half_m: 0.0 };
        assert_eq!(step_group(&mut l, &ragdolls, 1.0 / 60.0, &car, &Bake::new(raw), &mut gw), 1);
        let [x, y, z, w] = ragdolls.pose(&gw, l.bodies[0].id).rot;
        let facing = [2.0 * (x * z + w * y), 1.0 - 2.0 * (x * x + y * y)];
        assert!((facing[0] - yaw.sin()).abs() < 1e-4 && (facing[1] - yaw.cos()).abs() < 1e-4, "{facing:?}");
    }

    #[test]
    fn a_car_flying_over_a_crowd_knocks_nobody_until_it_comes_down_on_them() {
        let n = 11usize;
        let ground = 50.0f32;
        let raw = LevelBake { size: 100.0, step: 10.0, n: n as i64, heights: vec![0; n * n * 2], height_base: ground as f64, ..Default::default() };
        let bake = Bake::new(raw);
        assert_eq!(bake.height(0.0, 0.0) as f32, ground);
        let mut gw = GameWorld::new();
        let p = params_from(&Config::defaults());
        let group = Group::new(vec![V2::ZERO], None, p.clone(), RoadCells::new(), PointGrid::default());
        let mut l = Live { group, model: vec![0], bodies: Vec::new(), params: p };
        let ragdolls = Ragdolls::new(RagdollSpec::new(0.3, 1.6, 65.0));
        let car = |above: f32| CarPose { id: 0, origin: Vec3::new(0.0, ground + above, 0.0), forward: Vec3::new(0.0, 0.0, -1.0), velocity: Vec3::new(0.0, 0.0, -20.0), spine_half_m: 1.5 };
        assert_eq!(step_group(&mut l, &ragdolls, 1.0 / 60.0, &car(4.0), &bake, &mut gw), 0);
        assert!(l.group.upright[0] && l.bodies.is_empty());
        assert_eq!(step_group(&mut l, &ragdolls, 1.0 / 60.0, &car(0.5), &bake, &mut gw), 1);
    }

    fn bin_of(entries: &[(Value, usize)]) -> Vec<u8> {
        let heads: Vec<Value> = entries
            .iter()
            .map(|(h, np)| {
                let mut h = h.clone();
                h["np"] = serde_json::json!(np);
                h
            })
            .collect();
        let head = serde_json::to_vec(&heads).unwrap();
        let mut out = (head.len() as u32).to_le_bytes().to_vec();
        out.extend(head);
        for (_, np) in entries {
            out.extend(vec![0u8; (np * 3 + np / 3 * 2) * 4]);
        }
        out
    }

    #[test]
    fn nobody_is_placed_inside_a_building_however_large() {
        let (rot, l, w) = (0.5f64, 30.0, 14.0);
        let walls = footprint_points(&[level::Footprint::building(100.0, -40.0, rot as f32, l as f32, w as f32)]);
        let inside = |p: &V2| {
            let (dx, dz) = (p.x as f64 - 100.0, p.y as f64 + 40.0);
            let (s, c) = rot.sin_cos();
            (dx * c + dz * s).abs() < l / 2.0 && (dz * c - dx * s).abs() < w / 2.0
        };
        let people = place(V2::new(100.0, -40.0), 25.0, 60, 0.5, &RoadCells::new(), &point_grid(&walls, 1.5), 1.5, 1.5, 7);
        assert_eq!(people.len(), 60);
        assert_eq!(people.iter().filter(|p| inside(p)).count(), 0);
    }

    #[test]
    fn nobody_is_placed_inside_a_shop() {
        let (yaw, x0, x1, z0, z1) = (0.5f64, -10.0, 16.0, -5.0, 9.0);
        let walls = footprint_points(&crate::world::building_footprints(&assets::buildings::parse_bin(&bin_of(&[(serde_json::json!({"kind": "shop", "x": 100, "z": -40, "yaw": yaw, "box": [x0, x1, z0, z1, 4]}), 9)])).unwrap()));
        let inside = |p: &V2| {
            let (dx, dz) = (p.x as f64 - 100.0, p.y as f64 + 40.0);
            let (s, c) = yaw.sin_cos();
            let (x, z) = (dx * c - dz * s, dx * s + dz * c);
            x > x0 && x < x1 && z > z0 && z < z1
        };
        let people = place(V2::new(100.0, -40.0), 25.0, 60, 0.5, &RoadCells::new(), &point_grid(&walls, 1.5), 1.5, 1.5, 7);
        assert_eq!(people.len(), 60);
        assert_eq!(people.iter().filter(|p| inside(p)).count(), 0);
    }

    #[test]
    fn spectator_models_are_the_spectator_boxes_of_the_buildings_bin_in_order() {
        let spectator = |b: [f32; 6]| (serde_json::json!({"kind": "spectator", "box": b}), 9);
        let bytes = bin_of(&[
            (serde_json::json!({"kind": "shop"}), 9),
            spectator([-0.25, -0.1, -0.25, 0.5, 1.9, 0.5]),
            spectator([-0.2, -0.2, -0.2, 0.4, 1.5, 0.4]),
        ]);
        assert!(Models::from_buildings(&assets::buildings::parse_bin(&bin_of(&[(serde_json::json!({"kind": "shop"}), 9)])).unwrap()).is_err());
        let m = Models::from_buildings(&assets::buildings::parse_bin(&bytes).unwrap()).unwrap();
        assert_eq!(m.foot.len(), 2);
        assert!((m.foot[0] - 0.1).abs() < 1e-6 && (m.foot[1] - 0.2).abs() < 1e-6, "{:?}", m.foot);
        assert!((m.height - 1.9).abs() < 1e-6);
        assert!((m.radius - 0.25).abs() < 1e-6);
    }
}

fn age_ragdolls(l: &mut Live, ragdolls: &Ragdolls, car: &CarPose, gw: &mut GameWorld) {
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
