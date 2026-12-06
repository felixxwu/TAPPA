//! Keeps the ground built around the car: runs the terrain planner each tick, hands its build jobs out as `Work` for any thread, and keeps the finished meshes, collision and edge wall.

use physics::statics::{self, StaticBody};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use terrain::planner::{Change, Coord, JobId, PlanSettings, Planner, Rush};
use terrain::{Chunk, Job, Level, Terrain, TileCollision};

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
    /// Per mid/far chunk, a bit per near tile that has a detailed mesh over it (bit = z * tiles_per_chunk + x).
    pub holes: BTreeMap<Coord, i64>,
    pub horizon_cut: BTreeMap<Coord, Vec<u8>>,
    pub edge_wall: StaticBody,
    inflight: HashSet<JobId>,
    /// Builds handed out before the snow changed: built again here when they come back.
    stale: HashSet<JobId>,
}

impl Streamer {
    pub fn new(terrain: Arc<Terrain>, settings: PlanSettings) -> Streamer {
        let edge_wall = statics::edge_wall(terrain.bake.raw.size as f32);
        Streamer { planner: Planner::new(settings), terrain, chunks: HashMap::new(), bodies: HashMap::new(), holes: BTreeMap::new(), horizon_cut: BTreeMap::new(), edge_wall, inflight: HashSet::new(), stale: HashSet::new() }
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
        let built = if self.stale.remove(&id) && self.planner.jobs.contains_key(&id) { self.work(id).run(&self.terrain).1 } else { built };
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

    /// The ground's look changed (the snow came or went): every mesh already built is built again, here, and builds still
    /// out on workers are built again when they come back. Collision and the plan are untouched.
    pub fn rebuild_meshes(&mut self) {
        self.stale.extend(self.inflight.iter().copied());
        let keys: Vec<(u8, Coord)> = self.chunks.keys().copied().collect();
        for (level, coord) in keys {
            let Some(l) = Level::from_index(level as i64) else { continue };
            let mask = if l == Level::Near { self.planner.stitch_mask_of(coord) } else { 0 };
            let built = self.terrain.build(&self.terrain.job(l, coord), mask);
            self.chunks.insert((level, coord), built);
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
            self.holes.insert(c, cut.mask);
        }
        for (b, cut) in due.horizon {
            self.horizon_cut.insert(b, cut.cut);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::bake::LevelBake;

    /// A tiny flat-ish level with one road across it.
    fn terrain() -> Arc<Terrain> {
        let n = 11usize;
        let mut raw = LevelBake { size: 100.0, step: 10.0, n: n as i64, height_base: 5.0, frame_n: 51, ..Default::default() };
        for _ in 0..n * n {
            raw.heights.extend_from_slice(&100u16.to_le_bytes());
        }
        raw.frame = vec![0; 51 * 51 * 4];
        let xs = [-40.0f32, -20.0, 0.0, 20.0, 40.0];
        (raw.sx, raw.sz, raw.sw, raw.sh, raw.sc, raw.st) = (xs.to_vec(), vec![0.0; 5], vec![3.0; 5], vec![2.0; 5], vec![0; 5], vec![1.0; 5]);
        raw.sa = xs.iter().map(|x| x + 40.0).collect();
        raw.spawn_nodes = vec![[-40.0, 0.0], [40.0, 0.0]];
        Arc::new(Terrain::new(level::Bake::new(raw), &serde_json::json!({}), Default::default(), Default::default()))
    }

    #[test]
    fn the_snow_coming_rebuilds_every_built_chunk_snowy() {
        let mut s = Streamer::new(terrain(), PlanSettings::default());
        s.settle([0.0, 0.0], [0.0, 0.0], 0);
        assert!(!s.chunks.is_empty());
        let snowy = |s: &Streamer| s.chunks.values().all(|c| c.arrays.uvs.iter().all(|uv| uv[0] == 1.0));
        assert!(s.chunks.values().all(|c| c.arrays.uvs.iter().all(|uv| uv[0] == 0.0)));
        s.terrain.set_snow(true);
        let keys: Vec<_> = s.chunks.keys().copied().collect();
        s.rebuild_meshes();
        assert!(snowy(&s), "every chunk is built again in snow");
        assert_eq!(s.chunks.keys().copied().collect::<Vec<_>>().len(), keys.len(), "the same chunks, rebuilt");
    }
}
