//! The streaming planner: decides which ground chunks, near tiles, collision tiles and horizon blocks should exist around a focus point and queues the jobs to build them, ported from `level_streamer.gd`'s `_plan`. Pure state; building the geometry is the streamer's job.

use crate::{Level, Settings};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub type Coord = [i64; 2];
pub type JobId = u64;

pub const FAR_GAP_PRIORITY: f64 = -50.0;
pub const NEAR_AHEAD_PRIORITY: f64 = -1500.0;
pub const NEAR_OVERDUE_FACTOR: f64 = 1.5;
pub const MAX_STARVED_FRAMES: i64 = 30;
pub const NEAR_WANT_HOLD_US: i64 = 1_000_000;
pub const STARVE_ABOVE: f64 = -900.0;
pub const NEAR_TOUCH_M: f64 = 4.0;
pub const NARROW_AT_MPS: f64 = 40.0;
pub const SKIPPABLE_PRIORITY: f64 = FAR_GAP_PRIORITY - 30.0;
pub const NEAR_KEEP_CHUNKS: f64 = 1.6;
pub const NEAR_REACH_M: f64 = 150.0;
pub const NEAR_KEEP_MARGIN_M: f64 = 16.0;
pub const COLLISION_RUSH_PRIORITY: f64 = -3000.0;

/// `LevelStreamer.Settings` plus the two `GameConfig` values the planner reads (`near_lead_s` = `adaptive_near_lead_s`) and `full_detail`.
#[derive(Clone, Debug)]
pub struct PlanSettings {
    pub base: Settings,
    pub mid_radius: f64,
    pub far_radius: i64,
    pub horizon_radius_m: f64,
    pub budget_fraction: f64,
    pub budget_min_fraction: f64,
    pub budget_floor_fps: f64,
    pub mid_side_frac: f64,
    pub mid_back_frac: f64,
    pub mid_squash_speed_mps: f64,
    pub collision_rush_s: f64,
    pub far_lead_chunks: f64,
    pub near_lead_s: f64,
    pub full_detail: bool,
}

impl Default for PlanSettings {
    fn default() -> Self {
        PlanSettings {
            base: Settings::default(),
            mid_radius: 300.0 / 96.0,
            far_radius: 8,
            horizon_radius_m: 4000.0,
            budget_fraction: 0.5,
            budget_min_fraction: 0.25,
            budget_floor_fps: 60.0,
            mid_side_frac: 0.6,
            mid_back_frac: 0.6,
            mid_squash_speed_mps: 25.0,
            collision_rush_s: 0.5,
            far_lead_chunks: 3.0,
            near_lead_s: 2.5,
            full_detail: false,
        }
    }
}

impl PlanSettings {
    /// Microseconds of terrain work one frame may take: a share of the spare time, floored at a share of the frame.
    pub fn budget_us(&self, frame_s: f64, spare_us: f64) -> i64 {
        let floor_s = frame_s.min(1.0 / self.budget_floor_fps.max(1.0));
        ((floor_s * 1e6 * self.budget_min_fraction) as i64).max((spare_us * self.budget_fraction) as i64)
    }

    pub fn near_reach(&self) -> f64 {
        if self.full_detail {
            self.far_radius as f64 * self.base.chunk_m
        } else {
            NEAR_REACH_M
        }
    }
}

#[derive(Clone, Debug)]
pub struct PlanJob {
    pub id: JobId,
    pub coord: Coord,
    pub level: Level,
    pub tile: bool,
    pub with_collision: bool,
    pub collide_only: bool,
    pub priority: f64,
    pub dist: f64,
    pub eta_s: f64,
    pub cancelled: bool,
    pub done: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ChunkState {
    pub far_mesh: bool,
    pub mid_mesh: bool,
    pub far_job: Option<JobId>,
    pub mid_job: Option<JobId>,
    pub hole_mid: Option<bool>,
    pub hole_mask: i64,
}

#[derive(Clone, Debug, Default)]
pub struct TileState {
    pub near_mesh: bool,
    pub wanted_us: i64,
    pub near_job: Option<JobId>,
    pub stitch: i64,
    pub body: Option<Level>,
    pub col_job: Option<JobId>,
}

#[derive(Clone, Debug, Default)]
pub struct HorizonState {
    pub mesh: bool,
    pub job: Option<JobId>,
    pub cut: Vec<u8>,
}

/// What the streamer must do to its stored meshes because the planner dropped them.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    DropNear(Coord),
    DropMid(Coord),
    DropFar(Coord),
    DropBody(Coord),
    DropHorizon(Coord),
    Restitch(Coord, i64),
}

/// A coarse mesh to recut: the chunk's finest mesh (mid or far) with the near tiles in `mask` left out.
#[derive(Clone, Debug, PartialEq)]
pub struct HoleCut {
    pub mid: bool,
    pub mask: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HorizonCut {
    pub visible: bool,
    pub cut: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct Due {
    pub holes: Vec<(Coord, HoleCut)>,
    pub horizon: Vec<(Coord, HorizonCut)>,
}

/// What finishing a job changed: the level of mesh now attached (none when its square was dropped meanwhile) and the collision bodies built.
#[derive(Debug, Default)]
pub struct Completed {
    pub attached: Option<(Level, Coord)>,
    pub stitch: i64,
    pub bodies: Vec<(Coord, Level)>,
}

#[derive(Debug, PartialEq)]
pub enum Rush {
    Have,
    Built(Level),
    Needs(JobId),
}

pub struct Planner {
    pub settings: PlanSettings,
    pub chunks: BTreeMap<Coord, ChunkState>,
    pub tiles: BTreeMap<Coord, TileState>,
    pub horizon: BTreeMap<Coord, HorizonState>,
    pub queue: Vec<JobId>,
    pub jobs: HashMap<JobId, PlanJob>,
    pub holes_due: BTreeSet<Coord>,
    pub horizon_due: BTreeSet<Coord>,
    pub changes: Vec<Change>,
    pub plan_coord: Option<Coord>,
    pub plan_timer: f64,
    pub plan_us: i64,
    next_id: JobId,
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn len(v: [f64; 2]) -> f64 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

fn lerp(a: f64, b: f64, w: f64) -> f64 {
    a + (b - a) * w
}

impl Planner {
    pub fn new(settings: PlanSettings) -> Planner {
        Planner {
            settings,
            chunks: BTreeMap::new(),
            tiles: BTreeMap::new(),
            horizon: BTreeMap::new(),
            queue: Vec::new(),
            jobs: HashMap::new(),
            holes_due: BTreeSet::new(),
            horizon_due: BTreeSet::new(),
            changes: Vec::new(),
            plan_coord: None,
            plan_timer: 0.0,
            plan_us: 0,
            next_id: 1,
        }
    }

    pub fn chunk_of(&self, p: [f64; 2]) -> Coord {
        let cm = self.settings.base.chunk_m;
        [(p[0] / cm).floor() as i64, (p[1] / cm).floor() as i64]
    }

    pub fn tile_of(&self, p: [f64; 2]) -> Coord {
        let tm = self.settings.base.near_tile_m;
        [(p[0] / tm).floor() as i64, (p[1] / tm).floor() as i64]
    }

    pub fn tiles_of_chunk(&self, c: Coord) -> Vec<Coord> {
        let tpc = self.settings.base.tiles_per_chunk();
        (0..tpc * tpc).map(|i| [c[0] * tpc + i % tpc, c[1] * tpc + i / tpc]).collect()
    }

    /// The 2x2 chunks that carry collision: the four round the chunk corner nearest `p`.
    pub fn collision_block_of(&self, p: [f64; 2]) -> [i64; 4] {
        let cm = self.settings.base.chunk_m;
        [(p[0] / cm).round() as i64 - 1, (p[1] / cm).round() as i64 - 1, 2, 2]
    }

    pub fn horizon_block_of_chunk(&self, c: Coord) -> Coord {
        let b = self.settings.base.horizon_blocks();
        [c[0].div_euclid(b), c[1].div_euclid(b)]
    }

    fn tile_gap(&self, t: Coord, p: [f64; 2]) -> f64 {
        let tm = self.settings.base.near_tile_m;
        dist(p, [p[0].clamp(t[0] as f64 * tm, (t[0] + 1) as f64 * tm), p[1].clamp(t[1] as f64 * tm, (t[1] + 1) as f64 * tm)])
    }

    /// Distance as the mid band measures it: true ahead of the car, stretched to the sides and behind as the car speeds up.
    pub fn squashed_distance(&self, off: [f64; 2], vel: [f64; 2]) -> f64 {
        let s = &self.settings;
        let speed = len(vel);
        let t = (speed / s.mid_squash_speed_mps.max(0.01)).clamp(0.0, 1.0);
        if t <= 0.0 {
            return len(off);
        }
        let fwd = [vel[0] / speed, vel[1] / speed];
        let mut along = off[0] * fwd[0] + off[1] * fwd[1];
        let mut side = off[0] * -fwd[1] + off[1] * fwd[0];
        if along < 0.0 {
            along /= lerp(1.0, s.mid_back_frac, t);
        }
        side /= lerp(1.0, s.mid_side_frac, t);
        len([along, side])
    }

    fn tiles_round(&self, p: [f64; 2], r: f64) -> Vec<Coord> {
        let (lo, hi) = (self.tile_of([p[0] - r, p[1] - r]), self.tile_of([p[0] + r, p[1] + r]));
        let mut out = Vec::new();
        for tz in lo[1]..=hi[1] {
            for tx in lo[0]..=hi[0] {
                if self.tile_gap([tx, tz], p) <= r {
                    out.push([tx, tz]);
                }
            }
        }
        out
    }

    /// The near tiles drawn at full detail: those whose closest point is within `near_reach` of `p`.
    pub fn near_tiles_of(&self, p: [f64; 2]) -> Vec<Coord> {
        self.tiles_round(p, self.settings.near_reach())
    }

    /// The near tiles wanted now with the seconds until the car reaches each (infinity for tiles it isn't heading onto).
    pub fn wanted_near_tiles(&self, here: [f64; 2], vel: [f64; 2]) -> BTreeMap<Coord, f64> {
        let mut out = BTreeMap::new();
        for t in self.near_tiles_of(here) {
            out.insert(t, if self.tile_gap(t, here) <= NEAR_TOUCH_M { 0.0 } else { f64::INFINITY });
        }
        let speed = len(vel);
        if self.settings.full_detail || speed < 1.0 {
            return out;
        }
        let tm = self.settings.base.near_tile_m;
        let dir = [vel[0] / speed, vel[1] / speed];
        let length = speed * self.settings.near_lead_s;
        let step = tm * 0.5;
        let mut d = 0.0;
        while d <= length {
            let p = [here[0] + dir[0] * d, here[1] + dir[1] * d];
            for t in self.tiles_round(p, lerp(tm, tm * 0.5, (speed / NARROW_AT_MPS).clamp(0.0, 1.0))) {
                let along = (((t[0] as f64 + 0.5) * dir[0] + (t[1] as f64 + 0.5) * dir[1]) * tm - (here[0] * dir[0] + here[1] * dir[1]) - tm * 0.5).max(0.0);
                let e = out.entry(t).or_insert(f64::INFINITY);
                *e = e.min(along / speed);
            }
            d += step;
        }
        out
    }

    pub fn stitch_mask_of(&self, t: Coord) -> i64 {
        crate::stitch_mask(t, |n| self.tiles.get(&n).is_some_and(|s| s.near_mesh || s.near_job.is_some()))
    }

    fn new_job(&mut self, coord: Coord, level: Level, with_collision: bool) -> JobId {
        let id = self.next_id;
        self.next_id += 1;
        self.jobs.insert(id, PlanJob {
            id,
            coord,
            level,
            tile: level == Level::Near,
            with_collision,
            collide_only: false,
            priority: 0.0,
            dist: 0.0,
            eta_s: f64::INFINITY,
            cancelled: false,
            done: false,
        });
        self.queue.push(id);
        id
    }

    fn job(&mut self, id: Option<JobId>) -> Option<&mut PlanJob> {
        id.and_then(|i| self.jobs.get_mut(&i))
    }

    fn cancel(&mut self, id: Option<JobId>) {
        if let Some(j) = self.job(id) {
            j.cancelled = true;
        }
    }

    fn far_priority(&self, st: &ChunkState, d: f64) -> f64 {
        if st.mid_mesh || st.mid_job.is_some() {
            d
        } else {
            d + FAR_GAP_PRIORITY - self.settings.far_lead_chunks
        }
    }

    fn horizon_changed(&mut self, c: Coord) {
        if !self.horizon.is_empty() {
            let b = self.horizon_block_of_chunk(c);
            if self.horizon.contains_key(&b) {
                self.horizon_due.insert(b);
            }
        }
    }

    fn drop_near_tile(&mut self, t: Coord) {
        let Some(ts) = self.tiles.get_mut(&t) else { return };
        let job = ts.near_job.take();
        let had = std::mem::replace(&mut ts.near_mesh, false);
        self.cancel(job);
        if had {
            self.changes.push(Change::DropNear(t));
            let c = self.settings.base.chunk_of_tile(t);
            self.holes_due.insert(c);
        }
    }

    fn drop_mid(&mut self, c: Coord) {
        let Some(st) = self.chunks.get_mut(&c) else { return };
        let job = st.mid_job.take();
        let had = std::mem::replace(&mut st.mid_mesh, false);
        self.cancel(job);
        if had {
            self.changes.push(Change::DropMid(c));
            self.holes_due.insert(c);
            self.horizon_changed(c);
        }
    }

    /// The chunk's collision and any queued collision build go (it left the collision block).
    fn drop_collision(&mut self, c: Coord) {
        let mid_job = self.chunks.get(&c).and_then(|s| s.mid_job);
        if let Some(j) = self.job(mid_job) {
            j.with_collision = false;
        }
        for t in self.tiles_of_chunk(c) {
            let Some(ts) = self.tiles.get_mut(&t) else { continue };
            let col = ts.col_job.take();
            let body = ts.body.take();
            self.cancel(col);
            if body.is_some() {
                self.changes.push(Change::DropBody(t));
            }
        }
    }

    fn drop_chunk(&mut self, c: Coord) {
        for t in self.tiles_of_chunk(c) {
            self.drop_near_tile(t);
        }
        self.drop_mid(c);
        self.drop_collision(c);
        for t in self.tiles_of_chunk(c) {
            self.tiles.remove(&t);
        }
        if let Some(st) = self.chunks.remove(&c) {
            self.cancel(st.far_job);
            if st.far_mesh {
                self.changes.push(Change::DropFar(c));
            }
        }
        self.holes_due.remove(&c);
        self.horizon_changed(c);
    }

    fn drop_horizon(&mut self, b: Coord) {
        if let Some(hs) = self.horizon.remove(&b) {
            self.cancel(hs.job);
            if hs.mesh {
                self.changes.push(Change::DropHorizon(b));
            }
        }
        self.horizon_due.remove(&b);
    }

    pub fn needs_plan(&self, here: [f64; 2]) -> bool {
        self.plan_coord != Some(self.chunk_of(here)) || self.plan_timer <= 0.0
    }

    /// Decides what should exist around `here` (measured from it and from where it will be in 1.5 s) and queues jobs for what is missing.
    pub fn plan(&mut self, here: [f64; 2], vel: [f64; 2], now_us: i64) {
        self.plan_timer = 0.25;
        let ahead = [here[0] + vel[0] * 1.5, here[1] + vel[1] * 1.5];
        let pc = self.chunk_of(here);
        self.plan_coord = Some(pc);
        let cm = self.settings.base.chunk_m;
        let far_r = self.settings.far_radius;
        let col_block = self.collision_block_of(here);
        let far_gone: Vec<Coord> = self.chunks.keys().copied().filter(|c| (c[0] - pc[0]).abs().max((c[1] - pc[1]).abs()) > far_r + 2).collect();
        for c in far_gone {
            self.drop_chunk(c);
        }
        for dz in -far_r - 2..far_r + 3 {
            for dx in -far_r - 2..far_r + 3 {
                self.plan_chunk([pc[0] + dx, pc[1] + dz], here, ahead, vel, col_block, cm);
            }
        }
        let tm = self.settings.base.near_tile_m;
        self.plan_us = now_us;
        let wanted = self.wanted_near_tiles(here, vel);
        let reach = self.settings.near_reach();
        let lead = self.settings.near_lead_s;
        let held_gap = reach + len(vel) * lead + tm * 2.0;
        let known: Vec<Coord> = self.tiles.keys().copied().collect();
        for t in known {
            if wanted.contains_key(&t) {
                self.tiles.get_mut(&t).unwrap().wanted_us = now_us;
            } else {
                let gap = self.tile_gap(t, here);
                let held = now_us - self.tiles[&t].wanted_us <= NEAR_WANT_HOLD_US && gap <= held_gap;
                if gap > reach + NEAR_KEEP_MARGIN_M && !held {
                    self.drop_near_tile(t);
                }
            }
            let ts = &self.tiles[&t];
            if !ts.near_mesh && ts.near_job.is_none() && ts.body.is_none() && ts.col_job.is_none() {
                self.tiles.remove(&t);
            }
        }
        for (&t, &eta) in &wanted {
            let ts = self.tiles.entry(t).or_default();
            let need = !ts.near_mesh && ts.near_job.is_none();
            if need {
                let id = self.new_job(t, Level::Near, false);
                self.tiles.get_mut(&t).unwrap().near_job = Some(id);
            }
            let nj = self.tiles[&t].near_job;
            let d = dist([(t[0] as f64 + 0.5) * tm, (t[1] as f64 + 0.5) * tm], here) / cm;
            if let Some(j) = self.job(nj) {
                j.dist = d;
                j.eta_s = eta;
                j.priority = if eta <= lead { NEAR_AHEAD_PRIORITY + eta } else { d - 200.0 };
            }
        }
        for t in self.near_tiles_of(here) {
            let mask = self.stitch_mask_of(t);
            if let Some(ts) = self.tiles.get_mut(&t) {
                if ts.near_mesh && ts.near_job.is_none() && ts.stitch != mask {
                    ts.stitch = mask;
                    self.changes.push(Change::Restitch(t, mask));
                }
            }
        }
        self.plan_horizon(here);
        self.queue.retain(|id| self.jobs.get(id).is_some_and(|j| !j.cancelled && !j.done));
        self.jobs.retain(|_, j| !j.cancelled && !j.done);
        self.sort_queue();
    }

    fn sort_queue(&mut self) {
        let jobs = &self.jobs;
        self.queue.sort_by(|a, b| jobs[a].priority.total_cmp(&jobs[b].priority));
    }

    fn plan_chunk(&mut self, coord: Coord, here: [f64; 2], ahead: [f64; 2], vel: [f64; 2], col_block: [i64; 4], cm: f64) {
        let far_r = self.settings.far_radius as f64;
        let center = [(coord[0] as f64 + 0.5) * cm, (coord[1] as f64 + 0.5) * cm];
        let d = dist(center, here).min(dist(center, ahead)) / cm;
        let off = |p: [f64; 2]| [center[0] - p[0], center[1] - p[1]];
        let d_mid = self.squashed_distance(off(here), vel).min(self.squashed_distance(off(ahead), vel)) / cm;
        if self.chunks.contains_key(&coord) {
            if dist(center, here) / cm > NEAR_KEEP_CHUNKS {
                self.drop_collision(coord);
            }
            if d_mid > self.settings.mid_radius + 1.5 {
                self.drop_mid(coord);
            }
        }
        if d > far_r + 0.5 {
            let fj = self.chunks.get(&coord).and_then(|s| s.far_job);
            if fj.is_some() {
                if d > far_r + 1.5 {
                    self.cancel(fj);
                    self.chunks.get_mut(&coord).unwrap().far_job = None;
                } else if let Some(j) = self.job(fj) {
                    j.priority = d;
                    j.dist = d;
                }
            }
            return;
        }
        self.chunks.entry(coord).or_default();
        let want_mid = d_mid <= self.settings.mid_radius + 0.75;
        let want_col = coord[0] >= col_block[0] && coord[0] < col_block[0] + col_block[2] && coord[1] >= col_block[1] && coord[1] < col_block[1] + col_block[3];
        let st = self.chunks[&coord].clone();
        if !st.far_mesh && st.far_job.is_none() {
            let id = self.new_job(coord, Level::Far, false);
            self.chunks.get_mut(&coord).unwrap().far_job = Some(id);
        }
        if want_mid {
            if !st.mid_mesh && st.mid_job.is_none() {
                let id = self.new_job(coord, Level::Mid, want_col);
                self.chunks.get_mut(&coord).unwrap().mid_job = Some(id);
            }
            let mj = self.chunks[&coord].mid_job;
            if let Some(j) = self.job(mj) {
                j.with_collision |= want_col;
                j.priority = d - if want_col { 1000.0 } else { 100.0 };
                j.dist = d;
            }
        } else if let Some(j) = self.job(st.mid_job) {
            j.priority = d - 100.0;
            j.dist = d;
        }
        let st = self.chunks[&coord].clone();
        let prio = self.far_priority(&st, d);
        if let Some(j) = self.job(st.far_job) {
            j.priority = prio;
            j.dist = d;
        }
        if want_col && st.mid_mesh {
            for t in self.tiles_of_chunk(coord) {
                let ts = self.tiles.entry(t).or_default();
                if ts.body.is_none() && ts.col_job.is_none() {
                    let id = self.new_job(t, Level::Near, true);
                    self.jobs.get_mut(&id).unwrap().collide_only = true;
                    self.tiles.get_mut(&t).unwrap().col_job = Some(id);
                }
                let cj = self.tiles[&t].col_job;
                if let Some(j) = self.job(cj) {
                    j.priority = d - 2000.0;
                }
            }
        }
    }

    fn dist_to_rect(p: [f64; 2], pos: [f64; 2], size: f64) -> f64 {
        dist(p, [p[0].clamp(pos[0], pos[0] + size), p[1].clamp(pos[1], pos[1] + size)])
    }

    /// Every block whose nearest point is within `horizon_radius_m` of `here` gets a horizon mesh; one goes again a block further out.
    fn plan_horizon(&mut self, here: [f64; 2]) {
        let r = self.settings.horizon_radius_m;
        if r <= 0.0 {
            for b in self.horizon.keys().copied().collect::<Vec<_>>() {
                self.drop_horizon(b);
            }
            return;
        }
        let cm = self.settings.base.chunk_m;
        let bm = cm * self.settings.base.horizon_blocks() as f64;
        for b in self.horizon.keys().copied().collect::<Vec<_>>() {
            if Self::dist_to_rect(here, [b[0] as f64 * bm, b[1] as f64 * bm], bm) > r + bm {
                self.drop_horizon(b);
            }
        }
        let (lo, hi) = ([((here[0] - r) / bm).floor() as i64, ((here[1] - r) / bm).floor() as i64], [((here[0] + r) / bm).floor() as i64, ((here[1] + r) / bm).floor() as i64]);
        for bz in lo[1]..=hi[1] {
            for bx in lo[0]..=hi[0] {
                let b = [bx, bz];
                let pos = [bx as f64 * bm, bz as f64 * bm];
                if Self::dist_to_rect(here, pos, bm) > r {
                    continue;
                }
                let hs = self.horizon.entry(b).or_default();
                if !hs.mesh && hs.job.is_none() {
                    let id = self.new_job(b, Level::Horizon, false);
                    self.horizon.get_mut(&b).unwrap().job = Some(id);
                }
                let hj = self.horizon[&b].job;
                if let Some(j) = self.job(hj) {
                    j.dist = dist([pos[0] + bm / 2.0, pos[1] + bm / 2.0], here) / cm;
                    j.priority = j.dist;
                }
            }
        }
    }

    /// Changes the mid and far rings live; a shrink frees what now lies outside them at once.
    pub fn apply_rings(&mut self, mid_radius: f64, far_radius: i64, here: [f64; 2], vel: [f64; 2]) {
        let shrink = far_radius < self.settings.far_radius || mid_radius < self.settings.mid_radius;
        self.settings.mid_radius = mid_radius;
        self.settings.far_radius = far_radius;
        self.plan_timer = 0.0;
        if !shrink {
            return;
        }
        let centre = self.chunk_of(here);
        let cm = self.settings.base.chunk_m;
        let ahead = [here[0] + vel[0] * 1.5, here[1] + vel[1] * 1.5];
        for c in self.chunks.keys().copied().collect::<Vec<_>>() {
            let mid = [(c[0] as f64 + 0.5) * cm, (c[1] as f64 + 0.5) * cm];
            let d = self.squashed_distance([mid[0] - here[0], mid[1] - here[1]], vel).min(self.squashed_distance([mid[0] - ahead[0], mid[1] - ahead[1]], vel)) / cm;
            if (c[0] - centre[0]).abs().max((c[1] - centre[1]).abs()) > far_radius + 1 {
                self.drop_chunk(c);
            } else if d > mid_radius + 0.75 {
                self.drop_mid(c);
            }
        }
    }

    /// Collision under `t` built at once from a grid already there, else its chunk's mid build raised to run now.
    pub fn rush_collision(&mut self, t: Coord) -> Rush {
        let ts = self.tiles.entry(t).or_default();
        if ts.body.is_some() {
            return Rush::Have;
        }
        let near = ts.near_mesh;
        let c = self.settings.base.chunk_of_tile(t);
        let st = self.chunks.entry(c).or_default();
        if near || st.mid_mesh {
            let level = self.collide_tile(t).unwrap_or(Level::Mid);
            let col = self.tiles.get_mut(&t).and_then(|s| s.col_job.take());
            self.cancel(col);
            return Rush::Built(level);
        }
        let mut id = st.mid_job;
        if id.is_none() {
            let n = self.new_job(c, Level::Mid, true);
            self.chunks.get_mut(&c).unwrap().mid_job = Some(n);
            id = Some(n);
        }
        let j = self.job(id).unwrap();
        j.with_collision = true;
        j.priority = COLLISION_RUSH_PRIORITY;
        self.sort_queue();
        Rush::Needs(id.unwrap())
    }

    /// The safety net under the car: the tile it is over and the one it reaches in `collision_rush_s` get collision now if they have none.
    pub fn guard_collision(&mut self, here: [f64; 2], vel: [f64; 2]) -> Vec<(Coord, Rush)> {
        let s = self.settings.collision_rush_s;
        let mut out = Vec::new();
        for p in [here, [here[0] + vel[0] * s, here[1] + vel[1] * s]] {
            let t = self.tile_of(p);
            out.push((t, self.rush_collision(t)));
        }
        out
    }

    /// Tile `t`'s collision from the finest grid there; `None` when it already has one at least as fine or no grid exists.
    pub fn collide_tile(&mut self, t: Coord) -> Option<Level> {
        let c = self.settings.base.chunk_of_tile(t);
        let mid = self.chunks.get(&c).is_some_and(|s| s.mid_mesh);
        let ts = self.tiles.entry(t).or_default();
        let level = if ts.near_mesh {
            Level::Near
        } else if mid {
            Level::Mid
        } else {
            return None;
        };
        if ts.body.is_some_and(|b| b as i64 <= level as i64) {
            return None;
        }
        ts.body = Some(level);
        Some(level)
    }

    /// The horizon cells whose chunk draws its own far or mid mesh (1 at `cz * blocks + cx`), or empty.
    pub fn horizon_cut(&self, b: Coord) -> Vec<u8> {
        let nb = self.settings.base.horizon_blocks();
        let mut cut = Vec::new();
        for i in 0..nb * nb {
            if self.chunks.get(&[b[0] * nb + i % nb, b[1] * nb + i / nb]).is_some_and(|s| s.far_mesh || s.mid_mesh) {
                if cut.is_empty() {
                    cut = vec![0; (nb * nb) as usize];
                }
                cut[i as usize] = 1;
            }
        }
        cut
    }

    pub fn cut_horizon(&mut self, b: Coord) -> Option<HorizonCut> {
        if !self.horizon.get(&b)?.mesh {
            return None;
        }
        let cut = self.horizon_cut(b);
        let hs = self.horizon.get_mut(&b)?;
        if cut == hs.cut {
            return None;
        }
        hs.cut = cut.clone();
        Some(HorizonCut { visible: cut.is_empty() || cut.contains(&0), cut })
    }

    pub fn cut_holes(&mut self, c: Coord) -> Option<HoleCut> {
        let tpc = self.settings.base.tiles_per_chunk();
        let mut mask = 0i64;
        for (i, t) in self.tiles_of_chunk(c).into_iter().enumerate() {
            if self.tiles.get(&t).is_some_and(|s| s.near_mesh) {
                mask |= 1 << i;
            }
        }
        debug_assert!(tpc * tpc <= 63);
        let st = self.chunks.get_mut(&c)?;
        let mid = if st.mid_mesh {
            true
        } else if st.far_mesh {
            false
        } else {
            return None;
        };
        if st.hole_mid == Some(mid) && st.hole_mask == mask {
            return None;
        }
        st.hole_mid = Some(mid);
        st.hole_mask = mask;
        Some(HoleCut { mid, mask })
    }

    /// Recuts everything the planner and finished jobs marked: holes first, then horizon blocks.
    pub fn run_due(&mut self) -> Due {
        let mut due = Due::default();
        for c in std::mem::take(&mut self.holes_due) {
            if let Some(cut) = self.cut_holes(c) {
                due.holes.push((c, cut));
            }
        }
        for b in std::mem::take(&mut self.horizon_due) {
            if let Some(cut) = self.cut_horizon(b) {
                due.horizon.push((b, cut));
            }
        }
        due
    }

    /// A finished build is attached: its square's state gains the mesh, and its collision is built if the job carried it.
    pub fn complete(&mut self, id: JobId) -> Completed {
        let mut out = Completed::default();
        let Some(job) = self.jobs.get(&id).cloned() else { return out };
        self.queue.retain(|q| *q != id);
        self.jobs.get_mut(&id).unwrap().done = true;
        if job.cancelled {
            return out;
        }
        let mut with_collision = job.with_collision;
        if !job.collide_only {
            match job.level {
                Level::Horizon => {
                    let Some(hs) = self.horizon.get_mut(&job.coord) else { return out };
                    hs.mesh = true;
                    hs.job = None;
                    hs.cut = Vec::new();
                    self.horizon_due.insert(job.coord);
                    out.attached = Some((Level::Horizon, job.coord));
                    return out;
                }
                Level::Near => {
                    if !self.tiles.contains_key(&job.coord) {
                        return out;
                    }
                    let mask = self.stitch_mask_of(job.coord);
                    let ts = self.tiles.get_mut(&job.coord).unwrap();
                    ts.near_mesh = true;
                    ts.stitch = mask;
                    ts.near_job = None;
                    with_collision = ts.body.is_some_and(|b| b != Level::Near);
                    out.stitch = mask;
                    out.attached = Some((Level::Near, job.coord));
                    self.holes_due.insert(self.settings.base.chunk_of_tile(job.coord));
                }
                lvl => {
                    let Some(st) = self.chunks.get_mut(&job.coord) else { return out };
                    if lvl == Level::Mid {
                        st.mid_mesh = true;
                        st.mid_job = None;
                    } else {
                        st.far_mesh = true;
                        st.far_job = None;
                    }
                    if lvl == Level::Mid || !st.mid_mesh {
                        st.hole_mid = Some(lvl == Level::Mid);
                        st.hole_mask = 0;
                    }
                    out.attached = Some((lvl, job.coord));
                    self.holes_due.insert(job.coord);
                    self.horizon_changed(job.coord);
                }
            }
        }
        if with_collision {
            let tiles = if job.tile {
                if let Some(ts) = self.tiles.get_mut(&job.coord) {
                    ts.col_job = None;
                }
                vec![job.coord]
            } else {
                self.tiles_of_chunk(job.coord)
            };
            for t in tiles {
                if let Some(l) = self.collide_tile(t) {
                    out.bodies.push((t, l));
                }
            }
        }
        out
    }

    /// Finishes every queued job in queue order and recuts what that touched: Godot's golden replay does this each frame.
    pub fn settle(&mut self) {
        self.run_due();
        for id in self.queue.clone() {
            self.complete(id);
        }
        self.run_due();
    }

    pub fn path_due(&self, within_s: f64, now_us: i64) -> bool {
        let since = (now_us - self.plan_us) as f64 / 1e6;
        self.queue.iter().filter_map(|i| self.jobs.get(i)).any(|j| j.tile && !j.with_collision && !j.cancelled && !j.done && j.eta_s - since < within_s)
    }

    /// True while some unbuilt near tile on the car's path would be reached before it can be built at this device's pace.
    pub fn near_overdue(&self, near_build_s: f64, now_us: i64) -> bool {
        self.path_due(near_build_s * NEAR_OVERDUE_FACTOR, now_us)
    }
}
