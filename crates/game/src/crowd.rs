//! Roadside spectator crowds: each group steers its members away from the car, the road, trees and each other, and knocks over whoever the car reaches.
use gdcompat::Rng;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const CELL_M: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

impl V2 {
    pub const ZERO: V2 = V2 { x: 0.0, y: 0.0 };
    pub const fn new(x: f32, y: f32) -> V2 {
        V2 { x, y }
    }
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y
    }
    pub fn normalized(self) -> V2 {
        let l = self.x * self.x + self.y * self.y;
        if l != 0.0 {
            let l = l.sqrt();
            V2::new(self.x / l, self.y / l)
        } else {
            self
        }
    }
    pub fn distance_squared_to(self, o: V2) -> f32 {
        (self.x - o.x) * (self.x - o.x) + (self.y - o.y) * (self.y - o.y)
    }
    pub fn distance_to(self, o: V2) -> f32 {
        self.distance_squared_to(o).sqrt()
    }
    pub fn add(self, o: V2) -> V2 {
        V2::new(self.x + o.x, self.y + o.y)
    }
    pub fn sub(self, o: V2) -> V2 {
        V2::new(self.x - o.x, self.y - o.y)
    }
    pub fn mul(self, k: f64) -> V2 {
        let k = k as f32;
        V2::new(self.x * k, self.y * k)
    }
    pub fn div(self, k: f64) -> V2 {
        let k = k as f32;
        V2::new(self.x / k, self.y / k)
    }
    pub fn move_toward(self, to: V2, delta: f64) -> V2 {
        let vd = to.sub(self);
        let len = vd.length();
        let delta = delta as f32;
        if len <= delta || len < 0.00001 {
            to
        } else {
            self.add(vd.div(len as f64).mul(delta as f64))
        }
    }
}

pub fn cell_of(p: V2) -> (i32, i32) {
    ((p.x as f64 / CELL_M).floor() as i32, (p.y as f64 / CELL_M).floor() as i32)
}

pub fn cell_key(p: V2, cell: f64) -> (i32, i32) {
    ((p.x as f64 / cell).floor() as i32, (p.y as f64 / cell).floor() as i32)
}

pub type RoadCells = HashSet<(i32, i32)>;
pub type PointGrid = HashMap<(i32, i32), Vec<V2>>;
pub type IndexGrid = HashMap<(i32, i32), Vec<usize>>;

pub fn point_grid(points: &[V2], cell: f64) -> PointGrid {
    let mut grid = PointGrid::new();
    if cell > 0.0 {
        for &p in points {
            grid.entry(cell_key(p, cell)).or_default().push(p);
        }
    }
    grid
}

#[derive(Clone, Debug)]
pub struct Params {
    pub separation_m: f64,
    pub tree_avoid_m: f64,
    pub tree_cell_m: f64,
    pub flee_radius_m: f64,
    pub knock_radius_m: f64,
    pub max_speed_mps: f64,
    pub accel_mps2: f64,
    pub active_radius_m: f64,
    pub sim_interval: i64,
    pub road_probe_m: f64,
    pub anchor_dead_zone_m: f64,
    pub w_separation: f64,
    pub w_flee: f64,
    pub w_road: f64,
    pub w_obstacle: f64,
    pub w_anchor: f64,
    pub knock_speed_factor: f64,
    pub knock_speed_min: f64,
    pub knock_speed_max: f64,
    pub knock_lift_ratio: f64,
    pub knock_spin: f64,
    pub ragdoll_mass_kg: f64,
    pub despawn_behind_m: f64,
    pub drag_strength: f64,
    pub seed: i64,
}

impl Params {
    pub fn from_json(v: &Value) -> Params {
        let f = |k: &str| v[k].as_f64().unwrap_or_else(|| panic!("spectator param {k} is missing"));
        Params {
            separation_m: f("separation_m"),
            tree_avoid_m: f("tree_avoid_m"),
            tree_cell_m: f("tree_cell_m"),
            flee_radius_m: f("flee_radius_m"),
            knock_radius_m: f("knock_radius_m"),
            max_speed_mps: f("max_speed_mps"),
            accel_mps2: f("accel_mps2"),
            active_radius_m: f("active_radius_m"),
            sim_interval: v["sim_interval"].as_i64().unwrap_or(1),
            road_probe_m: f("road_probe_m"),
            anchor_dead_zone_m: f("anchor_dead_zone_m"),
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
            drag_strength: v["drag_strength"].as_f64().unwrap_or(0.0),
            seed: v["seed"].as_i64().unwrap_or(0),
        }
    }
}

pub fn separation_force(i: usize, pos: &[V2], upright: &[bool], radius: f64, grid: &IndexGrid, cell: f64) -> V2 {
    let mut force = V2::ZERO;
    if radius <= 0.0 {
        return force;
    }
    let here = pos[i];
    let push = |j: usize, force: &mut V2| {
        if j == i || !upright[j] {
            return;
        }
        let d = here.distance_to(pos[j]) as f64;
        if d > 0.0001 && d < radius {
            *force = force.add(here.sub(pos[j]).div(d).mul(1.0 - d / radius));
        }
    };
    if grid.is_empty() || cell <= 0.0 {
        for j in 0..pos.len() {
            push(j, &mut force);
        }
        return force;
    }
    let reach = (radius / cell).ceil() as i32;
    let base = cell_key(here, cell);
    for ox in -reach..=reach {
        for oz in -reach..=reach {
            if let Some(idxs) = grid.get(&(base.0 + ox, base.1 + oz)) {
                for &j in idxs {
                    push(j, &mut force);
                }
            }
        }
    }
    force
}

pub fn build_separation_grid(pos: &[V2], upright: &[bool], cell: f64) -> IndexGrid {
    let mut grid = IndexGrid::new();
    if cell > 0.0 {
        for (i, &p) in pos.iter().enumerate() {
            if upright[i] {
                grid.entry(cell_key(p, cell)).or_default().push(i);
            }
        }
    }
    grid
}

pub fn flee_force(pos: V2, car: V2, radius: f64) -> V2 {
    if radius <= 0.0 {
        return V2::ZERO;
    }
    let away = pos.sub(car);
    let d = away.length() as f64;
    if d >= radius || d <= 0.0001 {
        return V2::ZERO;
    }
    let t = 1.0 - d / radius;
    away.div(d).mul(t * t)
}

const DIRS: [V2; 8] = [
    V2::new(1.0, 0.0),
    V2::new(-1.0, 0.0),
    V2::new(0.0, 1.0),
    V2::new(0.0, -1.0),
    V2::new(0.707, 0.707),
    V2::new(-0.707, 0.707),
    V2::new(0.707, -0.707),
    V2::new(-0.707, -0.707),
];
const ROAD_STEPS: i32 = 10;

pub fn road_force(pos: V2, road: &RoadCells, probe: f64) -> V2 {
    if road.is_empty() || probe <= 0.0 {
        return V2::ZERO;
    }
    let mut force = V2::ZERO;
    for d in DIRS {
        for s in 1..=ROAD_STEPS {
            let dist = probe * s as f64 / ROAD_STEPS as f64;
            if road.contains(&cell_of(pos.add(d.mul(dist)))) {
                force = force.sub(d.mul(1.0 - dist / probe));
                break;
            }
        }
    }
    force
}

pub fn obstacle_force(pos: V2, grid: &PointGrid, cell: f64, radius: f64) -> V2 {
    let mut force = V2::ZERO;
    if grid.is_empty() || cell <= 0.0 || radius <= 0.0 {
        return force;
    }
    let reach = (radius / cell).ceil() as i32;
    let base = cell_key(pos, cell);
    for ox in -reach..=reach {
        for oz in -reach..=reach {
            if let Some(arr) = grid.get(&(base.0 + ox, base.1 + oz)) {
                for &q in arr {
                    let d = pos.distance_to(q) as f64;
                    if d > 0.0001 && d < radius {
                        force = force.add(pos.sub(q).div(d).mul(1.0 - d / radius));
                    }
                }
            }
        }
    }
    force
}

const ANCHOR_EASE_M: f64 = 0.5;

pub fn anchor_force(pos: V2, home: V2, dead_zone: f64) -> V2 {
    let to_home = home.sub(pos);
    let past_zone = to_home.length() as f64 - dead_zone;
    if past_zone <= 0.0 {
        return V2::ZERO;
    }
    to_home.normalized().mul((past_zone / ANCHOR_EASE_M).min(1.0))
}

pub fn face_yaw(pos: V2, target: V2) -> f64 {
    let d = target.sub(pos);
    if d.length_squared() as f64 > 1e-8 {
        (d.x as f64).atan2(d.y as f64)
    } else {
        0.0
    }
}

pub fn clamp_speed(v: V2, max_speed: f64) -> V2 {
    if v.length() as f64 > max_speed {
        v.normalized().mul(max_speed)
    } else {
        v
    }
}

fn add_priority(v: V2, extra: V2, max_speed: f64) -> V2 {
    let remaining = max_speed - v.length() as f64;
    if remaining <= 0.0 {
        return v;
    }
    let extra = if extra.length() as f64 > remaining { extra.normalized().mul(remaining) } else { extra };
    v.add(extra)
}

pub fn combine(flee: V2, avoid: V2, separation: V2, anchor: V2, max_speed: f64) -> V2 {
    let v = clamp_speed(flee.add(separation), max_speed);
    let v = add_priority(v, avoid, max_speed);
    add_priority(v, anchor, max_speed)
}

pub fn knock_launch_velocity(dir: [f32; 3], speed: f64, factor: f64, speed_min: f64, speed_max: f64, lift_ratio: f64) -> [f32; 3] {
    let launch = (speed * factor).clamp(speed_min, speed_max);
    let l = lift_ratio as f32;
    let u = level::normalized([dir[0], dir[1] + l, dir[2]]);
    let k = launch as f32;
    [u[0] * k, u[1] * k, u[2] * k]
}

pub fn knock_spin_scale(speed: f64, factor: f64, speed_max: f64) -> f64 {
    (speed * factor / speed_max.max(0.001)).clamp(0.0, 1.0)
}

pub fn knock_launch(car_velocity: [f32; 3], forward: [f32; 3], p: &Params, rng: &mut Rng) -> ([f32; 3], [f32; 3]) {
    let v = car_velocity;
    let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() as f64;
    let dir = if speed > 0.1 { [v[0] / speed as f32, v[1] / speed as f32, v[2] / speed as f32] } else { forward };
    let lin = knock_launch_velocity(dir, speed, p.knock_speed_factor, p.knock_speed_min, p.knock_speed_max, p.knock_lift_ratio);
    let r = [rng.randf_range(-1.0, 1.0), rng.randf_range(-1.0, 1.0), rng.randf_range(-1.0, 1.0)];
    let k = (p.knock_spin * knock_spin_scale(speed, p.knock_speed_factor, p.knock_speed_max)) as f32;
    let u = level::normalized(r);
    let ang = [u[0] * k, u[1] * k, u[2] * k];
    (lin, ang)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarSpine {
    pub centre: V2,
    pub to_nose: V2,
}

impl CarSpine {
    pub fn nearest(&self, p: V2) -> V2 {
        let len2 = self.to_nose.length_squared();
        if len2 <= 0.0 {
            return self.centre;
        }
        let d = p.sub(self.centre);
        let along = (d.x * self.to_nose.x + d.y * self.to_nose.y) / len2;
        self.centre.add(self.to_nose.mul(along.clamp(-1.0, 1.0) as f64))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knocked {
    pub member: usize,
    pub at: V2,
}

pub struct Group {
    pub pos: Vec<V2>,
    pub vel: Vec<V2>,
    pub home: Vec<V2>,
    pub upright: Vec<bool>,
    pub yaw: Vec<f32>,
    pub face_car: bool,
    pub wide: bool,
    pub avoid_samples: usize,
    pub rng: Rng,
    p: Params,
    road: RoadCells,
    trees: PointGrid,
    avoid: Vec<V2>,
    avoid_at: Vec<V2>,
    avoid_ok: Vec<bool>,
    center: V2,
    sim_accum: f64,
    sim_stagger: i64,
    ticks: i64,
}

impl Group {
    pub fn new(members: Vec<V2>, homes: Option<Vec<V2>>, p: Params, road: RoadCells, trees: PointGrid) -> Group {
        let n = members.len();
        let mut center = V2::ZERO;
        for m in &members {
            center = center.add(*m);
        }
        if n > 0 {
            center = center.div(n as f64);
        }
        let home = match homes {
            Some(h) if h.len() == n => h,
            _ => members.clone(),
        };
        let mut rng = Rng::new(0);
        rng.seed(p.seed as u64);
        Group {
            vel: vec![V2::ZERO; n],
            home,
            upright: vec![true; n],
            yaw: vec![0.0; n],
            face_car: false,
            wide: false,
            avoid_samples: 0,
            rng,
            road,
            trees,
            avoid: vec![V2::ZERO; n],
            avoid_at: vec![V2::ZERO; n],
            avoid_ok: vec![false; n],
            sim_stagger: (center.x as i64 + (center.y as i64) * 7).abs(),
            center,
            sim_accum: 0.0,
            ticks: 0,
            p,
            pos: members,
        }
    }

    pub fn upright_count(&self) -> usize {
        self.upright.iter().filter(|u| **u).count()
    }

    pub fn live_avoid_force(&mut self, pos: V2) -> V2 {
        self.avoid_samples += 1;
        self.sample_avoid(pos)
    }

    pub fn cached_avoid(&self, i: usize) -> V2 {
        self.avoid[i]
    }

    fn sample_avoid(&self, pos: V2) -> V2 {
        road_force(pos, &self.road, self.p.road_probe_m).mul(self.p.w_road).add(obstacle_force(pos, &self.trees, self.p.tree_cell_m, self.p.tree_avoid_m).mul(self.p.w_obstacle))
    }

    fn cached_avoid_force(&mut self, i: usize) -> V2 {
        let here = self.pos[i];
        if self.avoid_ok[i] && (self.avoid_at[i].distance_squared_to(here) as f64) < CELL_M * CELL_M {
            return self.avoid[i];
        }
        let f = self.sample_avoid(here);
        self.avoid[i] = f;
        self.avoid_at[i] = here;
        self.avoid_ok[i] = true;
        self.avoid_samples += 1;
        f
    }

    pub fn step(&mut self, delta: f64, car: CarSpine, overhead: bool) -> Vec<Knocked> {
        let mut knocked = Vec::new();
        if self.pos.is_empty() || self.center.distance_to(car.centre) as f64 > self.p.active_radius_m {
            return knocked;
        }
        let r2 = self.p.knock_radius_m * self.p.knock_radius_m;
        for i in 0..self.pos.len() {
            if !overhead && self.upright[i] && (car.nearest(self.pos[i]).distance_squared_to(self.pos[i]) as f64) < r2 {
                knocked.push(Knocked { member: i, at: self.pos[i] });
            }
        }
        for k in &knocked {
            self.upright[k.member] = false;
        }
        let interval = self.p.sim_interval.max(1);
        self.sim_accum += delta;
        self.ticks += 1;
        if interval > 1 && (self.ticks + self.sim_stagger) % interval != 0 {
            return knocked;
        }
        let step = self.sim_accum;
        self.sim_accum = 0.0;
        let sep_radius = self.p.separation_m;
        let grid = build_separation_grid(&self.pos, &self.upright, sep_radius);
        if self.wide {
            let n = self.pos.len();
            let mut nvel = vec![V2::ZERO; n];
            for i in 0..n {
                if self.upright[i] {
                    nvel[i] = self.desired_velocity(i, car, step, &grid);
                }
            }
            for i in 0..n {
                if self.upright[i] {
                    self.vel[i] = nvel[i];
                    self.pos[i] = self.pos[i].add(self.vel[i].mul(step));
                    self.after_move(i, car.centre);
                }
            }
        } else {
            for i in 0..self.pos.len() {
                if !self.upright[i] {
                    continue;
                }
                self.vel[i] = self.desired_velocity(i, car, step, &grid);
                self.pos[i] = self.pos[i].add(self.vel[i].mul(step));
                self.after_move(i, car.centre);
            }
        }
        knocked
    }

    fn desired_velocity(&mut self, i: usize, car: CarSpine, step: f64, grid: &IndexGrid) -> V2 {
        let p = self.p.clone();
        let flee = flee_force(self.pos[i], car.nearest(self.pos[i]), p.flee_radius_m).mul(p.w_flee);
        let avoid = self.cached_avoid_force(i);
        let sep = separation_force(i, &self.pos, &self.upright, p.separation_m, grid, p.separation_m).mul(p.w_separation);
        let anchor = anchor_force(self.pos[i], self.home[i], p.anchor_dead_zone_m).mul(p.w_anchor);
        let desired = combine(flee, avoid, sep, anchor, p.max_speed_mps);
        clamp_speed(self.vel[i].move_toward(desired, p.accel_mps2 * step), p.max_speed_mps)
    }

    fn after_move(&mut self, i: usize, car: V2) {
        if self.face_car {
            self.yaw[i] = face_yaw(self.pos[i], car) as f32;
        } else if self.vel[i].length_squared() > 0.0004 {
            self.yaw[i] = (self.vel[i].x as f64).atan2(self.vel[i].y as f64) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> Params {
        Params::from_json(&serde_json::json!({
            "separation_m": 0.5, "tree_avoid_m": 1.5, "tree_cell_m": 1.5, "flee_radius_m": 10.0, "knock_radius_m": 1.2,
            "max_speed_mps": 6.5, "accel_mps2": 18.0, "active_radius_m": 90.0, "sim_interval": 1, "road_probe_m": 3.5,
            "anchor_dead_zone_m": 0.5, "w_separation": 1.5, "w_flee": 4.0, "w_road": 3.0, "w_obstacle": 2.0, "w_anchor": 0.6,
            "knock_speed_factor": 0.8, "knock_speed_min": 1.0, "knock_speed_max": 22.0, "knock_lift_ratio": 0.3, "knock_spin": 9.0,
            "ragdoll_mass_kg": 65.0, "despawn_behind_m": 70.0, "drag_strength": 0.08, "seed": 1
        }))
    }

    fn group(members: &[(f32, f32)]) -> Group {
        Group::new(members.iter().map(|m| V2::new(m.0, m.1)).collect(), None, params(), RoadCells::new(), PointGrid::new())
    }

    fn spot(centre: V2) -> CarSpine {
        CarSpine { centre, to_nose: V2::ZERO }
    }

    #[test]
    fn separation_pushes_away_from_a_close_neighbour_and_ignores_far_or_knocked_ones() {
        let pos = [V2::new(0.0, 0.0), V2::new(0.3, 0.0)];
        assert!(separation_force(0, &pos, &[true, true], 0.5, &IndexGrid::new(), 0.0).x < 0.0);
        assert_eq!(separation_force(0, &pos, &[true, false], 0.5, &IndexGrid::new(), 0.0), V2::ZERO);
        let far = [V2::new(0.0, 0.0), V2::new(5.0, 0.0)];
        assert_eq!(separation_force(0, &far, &[true, true], 0.5, &IndexGrid::new(), 0.0), V2::ZERO);
    }

    #[test]
    fn binned_separation_matches_the_full_scan() {
        let pos = [V2::new(0.0, 0.0), V2::new(0.3, 0.1), V2::new(-0.4, 0.2), V2::new(5.0, 5.0), V2::new(0.2, -0.3), V2::new(-3.0, 4.0)];
        let up = [true, true, true, true, false, true];
        let grid = build_separation_grid(&pos, &up, 0.6);
        for i in 0..pos.len() {
            let full = separation_force(i, &pos, &up, 0.6, &IndexGrid::new(), 0.0);
            let binned = separation_force(i, &pos, &up, 0.6, &grid, 0.6);
            assert!((full.x - binned.x).abs() < 1e-5 && (full.y - binned.y).abs() < 1e-5, "member {i}");
        }
    }

    #[test]
    fn flee_pushes_away_inside_the_radius_and_grows_closer() {
        let f = flee_force(V2::new(3.0, 0.0), V2::ZERO, 5.0);
        assert!(f.x > 0.0);
        assert_eq!(flee_force(V2::new(6.0, 0.0), V2::ZERO, 5.0), V2::ZERO);
        assert!(flee_force(V2::new(1.0, 0.0), V2::ZERO, 5.0).length() > f.length());
    }

    #[test]
    fn road_force_pushes_off_the_carriageway_and_fades_with_distance() {
        let road: RoadCells = (-20..20).flat_map(|x| (-1..1).map(move |z| (x, z))).collect();
        let near = road_force(V2::new(0.0, 1.0), &road, 3.5);
        assert!(near.y > 0.0, "{near:?}");
        let far = road_force(V2::new(0.0, 3.0), &road, 3.5);
        assert!(far.length() < near.length());
        assert_eq!(road_force(V2::new(0.0, 30.0), &road, 3.5), V2::ZERO);
        assert_eq!(road_force(V2::ZERO, &RoadCells::new(), 3.5), V2::ZERO);
    }

    #[test]
    fn obstacle_force_pushes_away_from_a_tree() {
        let grid = point_grid(&[V2::new(1.0, 0.0)], 1.5);
        assert!(obstacle_force(V2::new(0.5, 0.0), &grid, 1.5, 1.5).x < 0.0);
    }

    #[test]
    fn obstacle_force_reaches_its_full_radius_beyond_one_grid_cell() {
        let grid = point_grid(&[V2::new(1.2, 0.0)], 0.5);
        assert!(obstacle_force(V2::ZERO, &grid, 0.5, 1.5).x < 0.0);
    }

    #[test]
    fn anchor_pulls_home_outside_its_dead_zone() {
        assert!(anchor_force(V2::new(5.0, 0.0), V2::ZERO, 0.5).x < 0.0);
        assert_eq!(anchor_force(V2::new(0.2, 0.0), V2::ZERO, 0.5), V2::ZERO);
    }

    #[test]
    fn clamp_speed_caps_only_fast_vectors() {
        assert!((clamp_speed(V2::new(30.0, 40.0), 10.0).length() - 10.0).abs() < 1e-5);
        assert_eq!(clamp_speed(V2::new(1.0, 0.0), 10.0), V2::new(1.0, 0.0));
    }

    #[test]
    fn combine_serves_fleeing_before_avoidance() {
        let v = combine(V2::new(10.0, 0.0), V2::new(0.0, 5.0), V2::ZERO, V2::ZERO, 6.5);
        assert!((v.length() - 6.5).abs() < 1e-4 && v.y.abs() < 1e-4, "{v:?}");
        let calm = combine(V2::ZERO, V2::new(0.0, 2.0), V2::ZERO, V2::ZERO, 6.5);
        assert_eq!(calm, V2::new(0.0, 2.0));
    }

    #[test]
    fn combine_blends_separation_into_the_flee_tier() {
        let v = combine(V2::new(10.0, 0.0), V2::ZERO, V2::new(0.0, 10.0), V2::ZERO, 6.5);
        assert!(v.x > 0.0 && v.y > 0.0, "a fleeing crowd fans out sideways: {v:?}");
    }

    #[test]
    fn a_spectator_flees_a_fast_car() {
        let mut g = group(&[(10.0, 0.0)]);
        let car = V2::new(5.0, 0.0);
        let before = g.pos[0].distance_to(car);
        for _ in 0..30 {
            assert!(g.step(1.0 / 60.0, spot(car), false).is_empty());
        }
        assert!(g.pos[0].distance_to(car) > before, "moved from {before} to {}", g.pos[0].distance_to(car));
        assert!(g.vel[0].x > 0.0);
    }

    #[test]
    fn a_member_the_car_reaches_is_knocked_once_and_stops_steering() {
        let mut g = group(&[(0.5, 0.0), (6.0, 0.0)]);
        let hit = g.step(1.0 / 60.0, spot(V2::ZERO), false);
        assert_eq!(hit.iter().map(|k| k.member).collect::<Vec<_>>(), [0]);
        assert_eq!(g.upright_count(), 1);
        let at = g.pos[0];
        assert!(g.step(1.0 / 60.0, spot(V2::ZERO), false).is_empty());
        assert_eq!(g.pos[0], at);
    }

    #[test]
    fn the_nose_and_tail_knock_people_over_as_the_doors_do() {
        let radius = params().knock_radius_m as f32;
        let car = CarSpine { centre: V2::ZERO, to_nose: V2::new(0.0, -1.5) };
        let (inside, outside) = (radius - 0.1, radius + 0.1);
        let mut g = group(&[(0.0, -1.5 - inside), (0.0, 1.5 + inside), (inside, -1.0), (0.0, -1.5 - outside), (outside, 0.0)]);
        let hit = g.step(1.0 / 60.0, car, false);
        assert_eq!(hit.iter().map(|k| k.member).collect::<Vec<_>>(), [0, 1, 2]);
    }

    #[test]
    fn someone_beside_the_nose_steps_sideways_out_of_its_path() {
        let mut g = group(&[(1.5, -1.5)]);
        g.step(1.0 / 60.0, CarSpine { centre: V2::ZERO, to_nose: V2::new(0.0, -1.5) }, false);
        assert!(g.vel[0].x > 0.0 && g.vel[0].y.abs() < 1e-5, "{:?}", g.vel[0]);
    }

    #[test]
    fn a_group_far_from_the_car_does_not_move() {
        let mut g = group(&[(0.0, 0.0), (1.0, 0.0)]);
        assert!(g.step(1.0 / 60.0, spot(V2::new(500.0, 0.0)), false).is_empty());
        assert!(g.vel.iter().all(|v| *v == V2::ZERO));
    }

    #[test]
    fn a_settled_crowd_probes_the_static_field_once() {
        let road: RoadCells = (-40..40).flat_map(|x| (-1..1).map(move |z| (x, z))).collect();
        let mut g = Group::new(vec![V2::new(0.0, 6.0)], None, params(), road, PointGrid::new());
        for _ in 0..60 {
            g.step(1.0 / 60.0, spot(V2::new(60.0, 0.0)), false);
        }
        assert!(g.avoid_samples <= 2, "{}", g.avoid_samples);
    }

    #[test]
    fn someone_whose_home_is_too_near_a_tree_comes_to_rest_instead_of_shaking() {
        let home = V2::ZERO;
        let trees = point_grid(&[V2::new(0.3, 0.0)], 1.5);
        let mut g = Group::new(vec![V2::new(-4.0, 0.0)], Some(vec![home]), Params { sim_interval: 2, w_anchor: 2.2, ..params() }, RoadCells::new(), trees);
        let far_car = spot(V2::new(60.0, 0.0));
        for _ in 0..600 {
            g.step(1.0 / 60.0, far_car, false);
        }
        let mut walked = 0.0;
        for _ in 0..600 {
            let before = g.pos[0];
            g.step(1.0 / 60.0, far_car, false);
            walked += g.pos[0].distance_to(before);
        }
        assert!(walked < 0.05, "walked {walked} m on the spot");
        assert!(g.pos[0].distance_to(home) < 1.0, "{:?}", g.pos[0]);
    }

    #[test]
    fn a_cached_push_equals_the_live_probe_where_it_was_taken() {
        let road: RoadCells = (-40..40).flat_map(|x| (-1..1).map(move |z| (x, z))).collect();
        let mut g = Group::new(vec![V2::new(0.0, 2.0)], None, params(), road, PointGrid::new());
        g.step(1.0 / 60.0, spot(V2::new(20.0, 0.0)), false);
        let at = g.avoid_at[0];
        assert_eq!(g.cached_avoid(0), g.live_avoid_force(at));
    }

    #[test]
    fn the_wide_pass_moves_members_like_the_one_by_one_pass_when_they_are_apart() {
        let spots = [(10.0, 0.0), (10.0, 20.0), (-10.0, 5.0)];
        let (mut a, mut b) = (group(&spots), group(&spots));
        b.wide = true;
        for _ in 0..20 {
            a.step(1.0 / 60.0, spot(V2::new(5.0, 3.0)), false);
            b.step(1.0 / 60.0, spot(V2::new(5.0, 3.0)), false);
        }
        assert_eq!(a.pos, b.pos);
    }

    #[test]
    fn a_knocked_launch_scales_with_car_speed_and_never_stalls_at_a_crawl() {
        let p = params();
        let mut rng = Rng::new(1);
        let (slow, _) = knock_launch([0.0, 0.0, -2.0], [0.0, 0.0, -1.0], &p, &mut rng);
        let (fast, _) = knock_launch([0.0, 0.0, -20.0], [0.0, 0.0, -1.0], &p, &mut rng);
        let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        assert!(len(fast) > len(slow));
        let (crawl, _) = knock_launch([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], &p, &mut rng);
        assert!(len(crawl) > 0.0 && crawl[2] < 0.0, "a stopped car still tips them over along its forward axis");
        assert!(slow[1] > 0.0, "launched upward");
    }

    #[test]
    fn a_launch_whose_tilted_direction_cancels_to_zero_stays_finite() {
        let v = knock_launch_velocity([0.0, -1.0, 0.0], 10.0, 0.8, 1.0, 22.0, 1.0);
        assert!(v.iter().all(|c| c.is_finite()), "{v:?}");
    }

    #[test]
    fn the_spin_tapers_to_zero_at_low_speed() {
        assert_eq!(knock_spin_scale(0.0, 0.8, 22.0), 0.0);
        assert_eq!(knock_spin_scale(1000.0, 0.8, 22.0), 1.0);
    }

    #[test]
    fn faces_the_car_when_asked_and_the_way_it_moves_otherwise() {
        let mut g = group(&[(10.0, 0.0)]);
        g.face_car = true;
        g.step(1.0 / 60.0, spot(V2::new(0.0, 0.0)), false);
        assert!((g.yaw[0] as f64 - face_yaw(g.pos[0], V2::ZERO)).abs() < 1e-5);
    }
}
