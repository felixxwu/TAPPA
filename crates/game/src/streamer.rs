//! Keeps the ground built around the car: runs the terrain planner each tick, hands its build jobs out as `Work` for any thread, and keeps the finished meshes and collision.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use terrain::planner::{Change, Coord, JobId, PlanSettings, Planner, Rush};
use terrain::{Chunk, Job, Level, Terrain, TileCollision};

static CHANGES: AtomicU64 = AtomicU64::new(0);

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
    pub holes: BTreeMap<Coord, i64>,
    pub horizon_cut: BTreeMap<Coord, Vec<u8>>,
    inflight: HashSet<JobId>,
    stale: HashSet<JobId>,
    pub built_on_the_tick: usize,
    ground_rev: u64,
}

impl Streamer {
    pub fn new(terrain: Arc<Terrain>, settings: PlanSettings) -> Streamer {
        Streamer { planner: Planner::new(settings), terrain, chunks: HashMap::new(), bodies: HashMap::new(), holes: BTreeMap::new(), horizon_cut: BTreeMap::new(), inflight: HashSet::new(), stale: HashSet::new(), built_on_the_tick: 0, ground_rev: CHANGES.fetch_add(1, Ordering::Relaxed) }
    }

    pub fn ground_rev(&self) -> u64 {
        self.ground_rev
    }

    fn ground_changed(&mut self) {
        self.ground_rev = CHANGES.fetch_add(1, Ordering::Relaxed);
    }

    pub fn tick(&mut self, here: [f64; 2], vel: [f64; 2], dt: f64, now_us: i64, max: usize) -> Vec<Work> {
        self.planner.plan_timer -= dt;
        if self.planner.needs_plan(here) {
            self.planner.plan(here, vel, now_us);
        }
        self.apply_changes();
        self.build_waiting_collision(max);
        let mut out = Vec::new();
        for id in self.planner.queue.clone() {
            if out.len() >= max {
                break;
            }
            if !self.planner.jobs[&id].collide_only && self.inflight.insert(id) {
                out.push(self.work(id));
            }
        }
        out
    }

    fn build_waiting_collision(&mut self, max: usize) {
        let waiting: Vec<JobId> = self.planner.queue.iter().copied().filter(|id| self.planner.jobs[id].collide_only).take(max).collect();
        for id in waiting {
            let done = self.planner.complete(id);
            self.add_bodies(done.bodies);
        }
    }

    fn add_bodies(&mut self, tiles: Vec<(Coord, Level)>) {
        for (t, level) in tiles {
            self.add_body(t, level);
        }
    }

    fn add_body(&mut self, t: Coord, level: Level) {
        let square = if level == Level::Near { t } else { self.terrain.settings.chunk_of_tile(t) };
        let ground = &self.chunks[&(level as u8, square)];
        self.bodies.insert(t, self.terrain.collision_tile(t, ground));
    }

    fn work(&self, id: JobId) -> Work {
        let j = &self.planner.jobs[&id];
        let mask = if j.tile { self.planner.stitch_mask_of(j.coord) } else { 0 };
        Work { id, job: self.terrain.job(j.level, j.coord), mask }
    }

    pub fn finish(&mut self, id: JobId, built: Chunk) {
        self.inflight.remove(&id);
        let mut built = if self.stale.remove(&id) && self.planner.jobs.contains_key(&id) { self.work(id).run(&self.terrain).1 } else { built };
        let done = self.planner.complete(id);
        if let Some((level, coord)) = done.attached {
            if built.stitch != done.stitch {
                self.terrain.restitch(&mut built, done.stitch);
            }
            self.chunks.insert((level as u8, coord), built);
            self.ground_changed();
        }
        self.add_bodies(done.bodies);
        self.apply_changes();
    }

    pub fn guard_collision(&mut self, here: [f64; 2], vel: [f64; 2]) {
        for (t, rush) in self.planner.guard_collision(here, vel) {
            match rush {
                Rush::Have => {}
                Rush::Built(level) => self.add_body(t, level),
                Rush::Needs(id) if self.planner.jobs[&id].done => {}
                Rush::Needs(id) => {
                    self.built_on_the_tick += 1;
                    let (id, built) = self.work(id).run(&self.terrain);
                    self.finish(id, built);
                }
            }
        }
    }

    pub fn rebuild_meshes(&mut self) {
        self.stale.extend(self.inflight.iter().copied());
        let keys: Vec<(u8, Coord)> = self.chunks.keys().copied().collect();
        for (level, coord) in keys {
            let Some(l) = Level::from_index(level as i64) else { continue };
            let mask = if l == Level::Near { self.planner.stitch_mask_of(coord) } else { 0 };
            let built = self.terrain.build(&self.terrain.job(l, coord), mask);
            self.chunks.insert((level, coord), built);
        }
        self.ground_changed();
    }

    pub fn settle(&mut self, here: [f64; 2], vel: [f64; 2], now_us: i64) {
        self.planner.plan(here, vel, now_us);
        self.apply_changes();
        self.build_waiting_collision(usize::MAX);
        while let Some(&id) = self.planner.queue.first() {
            let (id, built) = self.work(id).run(&self.terrain);
            self.finish(id, built);
        }
    }

    fn apply_changes(&mut self) {
        let changes = std::mem::take(&mut self.planner.changes);
        let mut changed = changes.iter().any(|c| !matches!(c, Change::DropBody(_)));
        for change in changes {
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
                    if let Some(tile) = self.chunks.get_mut(&(Level::Near as u8, t)) {
                        self.terrain.restitch(tile, mask);
                    }
                }
            }
        }
        let due = self.planner.run_due();
        changed |= !due.holes.is_empty() || !due.horizon.is_empty();
        for (c, cut) in due.holes {
            self.holes.insert(c, cut.mask);
        }
        for (b, cut) in due.horizon {
            self.horizon_cut.insert(b, cut.cut);
        }
        if changed {
            self.ground_changed();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use assets::bake::LevelBake;

    fn terrain() -> Arc<Terrain> {
        flat_terrain(100)
    }

    pub(crate) fn flat_terrain(size_m: usize) -> Arc<Terrain> {
        let n = size_m / 10 + 1;
        let mut raw = LevelBake { size: size_m as f64, step: 10.0, n: n as i64, height_base: 5.0, frame_n: 51, ..Default::default() };
        for _ in 0..n * n {
            raw.heights.extend_from_slice(&100u16.to_le_bytes());
        }
        raw.frame = vec![0; 51 * 51 * 4];
        let xs = [-40.0f32, -20.0, 0.0, 20.0, 40.0];
        (raw.sx, raw.sz, raw.sw, raw.sh, raw.sc, raw.st) = (xs.to_vec(), vec![0.0; 5], vec![3.0; 5], vec![2.0; 5], vec![0; 5], vec![1.0; 5]);
        raw.sa = xs.iter().map(|x| x + 40.0).collect();
        raw.spawn_nodes = vec![[-40.0, 0.0], [40.0, 0.0]];
        Arc::new(Terrain::new(level::Bake::new(raw), Default::default(), &serde_json::json!({}), Default::default(), Default::default()))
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

    #[test]
    fn the_ground_revision_moves_exactly_when_the_drawn_ground_may_have_changed() {
        type Drawn = (BTreeMap<(u8, Coord), i64>, BTreeMap<Coord, i64>, BTreeMap<Coord, Vec<u8>>);
        let drawn = |s: &Streamer| -> Drawn { (s.chunks.iter().map(|(k, c)| (*k, c.stitch)).collect(), s.holes.clone(), s.horizon_cut.clone()) };
        let mut s = Streamer::new(terrain(), PlanSettings::default());
        let (mut was, mut still) = ((drawn(&s), s.ground_rev()), 0);
        for i in 1..=600i64 {
            let here = [(i.min(400)) as f64, 0.0];
            for work in s.tick(here, [60.0, 0.0], 1.0 / 60.0, i * 16_667, 2) {
                let (id, built) = work.run(&s.terrain);
                s.finish(id, built);
            }
            let now = (drawn(&s), s.ground_rev());
            assert!(now.0 == was.0 || now.1 != was.1, "tick {i} changed the ground without saying so");
            still += usize::from(now.1 == was.1);
            was = now;
        }
        assert!(still > 100, "the revision moved on nearly every tick");
        assert_ne!(Streamer::new(terrain(), PlanSettings::default()).ground_rev(), Streamer::new(terrain(), PlanSettings::default()).ground_rev(), "another level's streamer");
    }

    #[test]
    fn a_near_tile_whose_neighbours_changed_while_it_was_building_gets_its_new_edges() {
        let mut s = Streamer::new(terrain(), PlanSettings::default());
        let slow = s.tick([0.0, 0.0], [0.0, 0.0], 0.25, 0, usize::MAX);
        let sent: HashMap<Coord, i64> = slow.iter().filter(|w| w.job.level == Level::Near).map(|w| (w.job.coord, w.mask)).collect();
        let next = s.tick([48.0, 0.0], [0.0, 0.0], 0.25, 250_000, usize::MAX);
        assert!(sent.iter().any(|(t, mask)| s.planner.stitch_mask_of(*t) != *mask), "driving on changed no tile's edges");
        for work in slow.into_iter().chain(next) {
            let (id, built) = work.run(&s.terrain);
            s.finish(id, built);
        }
        s.settle([48.0, 0.0], [0.0, 0.0], 500_000);
        for (&(level, t), chunk) in &s.chunks {
            if level == Level::Near as u8 {
                assert_eq!(chunk.stitch, s.planner.stitch_mask_of(t), "tile {t:?} is stitched to neighbours it no longer has");
            }
        }
    }

    #[test]
    fn a_driving_car_hands_out_only_builds_that_come_back_as_meshes() {
        let mut s = Streamer::new(terrain(), PlanSettings::default());
        s.settle([0.0, 0.0], [0.0, 0.0], 0);
        let ahead: Vec<Coord> = s.planner.tiles_of_chunk([2, 0]);
        assert!(ahead.iter().all(|t| !s.bodies.contains_key(t)));
        let (speed, dt) = (40.0, 1.0 / 60.0);
        let (mut handed, mut drawn) = (0, 0);
        for i in 1..=240i64 {
            let here = [speed * dt * i as f64, 0.0];
            for work in s.tick(here, [speed, 0.0], dt, i * 16_667, 2) {
                handed += 1;
                let key = (work.job.level as u8, work.job.coord);
                let had = s.chunks.contains_key(&key);
                let (id, built) = work.run(&s.terrain);
                s.finish(id, built);
                drawn += usize::from(!had && s.chunks.contains_key(&key));
            }
        }
        assert!(handed > 0);
        assert_eq!(drawn, handed, "some builds added no mesh");
        assert!(ahead.iter().all(|t| s.bodies.contains_key(t)), "the chunk driven into has no collision");
    }

    fn emergency_builds_on_a_fast_drive(late_ticks: usize) -> usize {
        let mut s = Streamer::new(terrain(), PlanSettings::default());
        s.settle([0.0, 0.0], [0.0, 0.0], 0);
        let (speed, dt) = (70.0, 1.0 / 60.0);
        let mut building = std::collections::VecDeque::<Vec<Work>>::new();
        for i in 1..=900i64 {
            if building.len() > late_ticks {
                for work in building.pop_front().into_iter().flatten() {
                    let (id, built) = work.run(&s.terrain);
                    s.finish(id, built);
                }
            }
            let here = [speed * dt * i as f64, 0.0];
            building.push_back(s.tick(here, [speed, 0.0], dt, i * 16_667, 2));
            s.guard_collision(here, [speed, 0.0]);
            assert!(s.bodies.contains_key(&s.planner.tile_of(here)), "no ground under the car on tick {i}");
        }
        s.built_on_the_tick
    }

    #[test]
    fn a_fast_drive_with_late_workers_never_builds_ground_on_the_tick() {
        assert_eq!(emergency_builds_on_a_fast_drive(10), 0);
        assert!(emergency_builds_on_a_fast_drive(100_000) > 0, "precondition: workers that never answer are noticed");
    }

    #[test]
    fn ground_left_half_built_has_no_old_gaps_in_it_when_it_is_built_again() {
        let mut s = Streamer::new(terrain(), PlanSettings::default());
        let (home, away, beside) = ([0.0, 0.0], [5000.0, 0.0], [5000.0, 400.0]);
        s.settle(home, [0.0, 0.0], 0);
        let left = s.planner.chunk_of(away);
        let mut us = 0;
        while s.holes.get(&left).is_none_or(|m| *m == 0) || !s.chunks.contains_key(&(Level::Mid as u8, left)) {
            us += 16_667;
            for work in s.tick(away, [0.0, 0.0], 1.0 / 60.0, us, 2) {
                let (id, built) = work.run(&s.terrain);
                s.finish(id, built);
            }
        }
        assert!(!s.chunks.contains_key(&(Level::Far as u8, left)), "the coarse ground came before the fine");
        s.settle(home, [0.0, 0.0], us);
        s.settle(beside, [0.0, 0.0], us);
        let drawn = |c: &Coord| [Level::Mid, Level::Far].iter().any(|l| s.chunks.contains_key(&(*l as u8, *c)));
        assert!(drawn(&left));
        for (c, mask) in s.holes.iter().filter(|(c, _)| drawn(c)) {
            let near = |t: &Coord| s.chunks.contains_key(&(Level::Near as u8, *t));
            let covered = s.planner.tiles_of_chunk(*c).iter().enumerate().filter(|(_, t)| near(t)).fold(0, |m, (i, _)| m | 1 << i);
            assert_eq!(*mask, covered, "chunk {c:?} leaves out ground that no near tile draws");
        }
    }
}
