//! Keeps the ground built around the car: runs the terrain planner each tick, hands its build jobs out as `Work` for any thread, and keeps the finished meshes, collision and edge wall.

use physics::statics::{self, StaticBody};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use terrain::planner::{Change, Coord, HoleCut, JobId, PlanSettings, Planner, Rush};
use terrain::{coarse_mesh, Chunk, Job, Level, Mesh, Terrain, TileCollision};

/// One ground build, `Send`, so the app can run it on a worker and hand the result to `Streamer::finish` at a tick boundary.
pub struct Work {
    pub id: JobId,
    job: Job,
    mask: i64,
}

impl Work {
    pub fn run(self, terrain: &Terrain) -> (JobId, Chunk) {
        (self.id, terrain.build(&self.job, self.mask))
    }
}

pub struct Streamer {
    pub planner: Planner,
    pub terrain: Arc<Terrain>,
    pub chunks: HashMap<(u8, Coord), Chunk>,
    pub bodies: HashMap<Coord, TileCollision>,
    pub holes: BTreeMap<Coord, Option<Mesh>>,
    pub horizon_cut: BTreeMap<Coord, Vec<u8>>,
    pub edge_wall: StaticBody,
    inflight: HashSet<JobId>,
}

impl Streamer {
    pub fn new(terrain: Arc<Terrain>, settings: PlanSettings) -> Streamer {
        let edge_wall = statics::edge_wall(terrain.bake.raw.size as f32);
        Streamer { planner: Planner::new(settings), terrain, chunks: HashMap::new(), bodies: HashMap::new(), holes: BTreeMap::new(), horizon_cut: BTreeMap::new(), edge_wall, inflight: HashSet::new() }
    }

    /// Replans when the focus changed chunk or the timer ran out, then returns up to `max` queued jobs not yet handed out (the head of the queue first).
    pub fn tick(&mut self, here: [f64; 2], vel: [f64; 2], dt: f64, now_us: i64, max: usize) -> Vec<Work> {
        self.planner.plan_timer -= dt;
        if self.planner.needs_plan(here) {
            self.planner.plan(here, vel, now_us);
        }
        self.apply_changes();
        let mut out = Vec::new();
        for id in self.planner.queue.clone() {
            if out.len() >= max {
                break;
            }
            if self.inflight.insert(id) {
                out.push(self.work(id));
            }
        }
        out
    }

    fn work(&self, id: JobId) -> Work {
        let j = &self.planner.jobs[&id];
        let mask = if j.tile && !j.collide_only { self.planner.stitch_mask_of(j.coord) } else { 0 };
        Work { id, job: self.terrain.job(j.level, j.coord), mask }
    }

    /// Takes a finished build at a tick boundary: attaches the mesh, builds collision, recuts holes.
    pub fn finish(&mut self, id: JobId, built: Chunk) {
        self.inflight.remove(&id);
        let done = self.planner.complete(id);
        if let Some((level, coord)) = done.attached {
            self.chunks.insert((level as u8, coord), built);
        }
        for (t, level) in done.bodies {
            self.bodies.insert(t, self.terrain.collision_tile(t, level));
        }
        self.apply_changes();
    }

    /// A job whose build can be skipped: it was dropped while in flight.
    pub fn is_live(&self, id: JobId) -> bool {
        self.planner.jobs.get(&id).is_some_and(|j| !j.cancelled && !j.done)
    }

    /// Builds the collision under the car at once if it has none (the safety net under a fast car or a teleport).
    pub fn guard_collision(&mut self, here: [f64; 2], vel: [f64; 2]) {
        for (t, rush) in self.planner.guard_collision(here, vel) {
            match rush {
                Rush::Have => {}
                Rush::Built(level) => {
                    self.bodies.insert(t, self.terrain.collision_tile(t, level));
                }
                Rush::Needs(id) => {
                    let (id, built) = self.work(id).run(&self.terrain);
                    self.finish(id, built);
                }
            }
        }
    }

    /// Replay mode: plan from here and build everything on this thread before returning.
    pub fn settle(&mut self, here: [f64; 2], vel: [f64; 2], now_us: i64) {
        self.planner.plan(here, vel, now_us);
        self.apply_changes();
        while let Some(&id) = self.planner.queue.first() {
            let (id, built) = self.work(id).run(&self.terrain);
            self.finish(id, built);
        }
    }

    fn apply_changes(&mut self) {
        for change in std::mem::take(&mut self.planner.changes) {
            match change {
                Change::DropNear(t) => {
                    self.chunks.remove(&(Level::Near as u8, t));
                }
                Change::DropMid(c) => {
                    self.chunks.remove(&(Level::Mid as u8, c));
                }
                Change::DropFar(c) => {
                    self.chunks.remove(&(Level::Far as u8, c));
                    self.holes.remove(&c);
                }
                Change::DropBody(t) => {
                    self.bodies.remove(&t);
                }
                Change::DropHorizon(b) => {
                    self.chunks.remove(&(Level::Horizon as u8, b));
                    self.horizon_cut.remove(&b);
                }
                Change::Restitch(t, mask) => {
                    if let Some(old) = self.chunks.get(&(Level::Near as u8, t)) {
                        let rebuilt = self.terrain.build(&old.job, mask);
                        self.chunks.insert((Level::Near as u8, t), rebuilt);
                    }
                }
            }
        }
        let due = self.planner.run_due();
        for (c, cut) in due.holes {
            let mesh = self.cut(c, &cut);
            self.holes.insert(c, mesh);
        }
        for (b, cut) in due.horizon {
            self.horizon_cut.insert(b, cut.cut);
        }
    }

    fn cut(&self, c: Coord, cut: &HoleCut) -> Option<Mesh> {
        let s = &self.terrain.settings;
        let level = if cut.mid { Level::Mid } else { Level::Far };
        let src = self.chunks.get(&(level as u8, c))?;
        let stride = src.job.stride;
        coarse_mesh(&src.arrays, (s.chunk_m / stride) as usize + 1, (s.near_tile_m / stride) as usize, s.tiles_per_chunk() as usize, cut.mask, level.skirt_drop(), &[])
    }
}
