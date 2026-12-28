//! Boss loops: every closed lap the road graph offers that is fit to race, and the stage that drives one several times.

use super::rng::Rng;
use super::stage::{self, Graph, Stage};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

type V = [f32; 2];

#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub min_m: f32,
    pub max_m: f32,
    pub junction_m: f32,
    pub clear_m: f32,
    pub clear_along_m: f32,
    pub turn_deg: f32,
    pub turn_span_m: f32,
    pub straight_m: f32,
    pub straight_bend_m: f32,
}

impl Params {
    pub fn from_config(c: &config::Config) -> Params {
        Params { min_m: c.f64("run_boss_loop_min_m") as f32, max_m: c.f64("run_boss_loop_max_m") as f32, junction_m: 25.0, clear_m: 14.0, clear_along_m: 80.0, turn_deg: 120.0, turn_span_m: 12.0, straight_m: 40.0, straight_bend_m: 0.6 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    pub ids: Vec<usize>,
    pub length_m: f32,
}

const STEP_BUDGET: usize = 2_000_000;
const TURN_STEP_M: f32 = 4.0;
const LEVEL_RISE_M: f32 = 1.0;
const MOST_SHARED: f32 = 0.5;
const WRAP_SAMPLES: usize = 8;

fn dist(a: V, b: V) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

struct Road {
    ends: [usize; 2],
    ids: Vec<usize>,
    length_m: f32,
}

fn roads(g: &Graph) -> Vec<Road> {
    let n = g.pos.len();
    let mut key: Vec<bool> = g.adj.iter().map(|a| a.len() != 2).collect();
    let mut seen = vec![false; n];
    let mut out = Vec::new();
    let walk = |from: usize, key: &[bool], seen: &mut [bool], out: &mut Vec<Road>| {
        seen[from] = true;
        for &first in &g.adj[from] {
            let (mut prev, mut at) = (from, first);
            let mut ids = vec![from, first];
            let mut length_m = dist(g.pos[from], g.pos[first]);
            while !key[at] {
                seen[at] = true;
                let Some(&next) = g.adj[at].iter().find(|&&q| q != prev) else { break };
                length_m += dist(g.pos[at], g.pos[next]);
                (prev, at) = (at, next);
                ids.push(at);
            }
            if (from, first) <= (at, ids[ids.len() - 2]) {
                out.push(Road { ends: [from, at], ids, length_m });
            }
        }
    };
    for i in 0..n {
        if key[i] {
            walk(i, &key, &mut seen, &mut out);
        }
    }
    for i in 0..n {
        if !seen[i] && g.adj[i].len() == 2 {
            key[i] = true;
            walk(i, &key, &mut seen, &mut out);
        }
    }
    out
}

fn root(parent: &mut [usize], mut a: usize) -> usize {
    while parent[a] != a {
        parent[a] = parent[parent[a]];
        a = parent[a];
    }
    a
}

struct Search<'a> {
    roads: &'a [Road],
    out_of: BTreeMap<usize, Vec<(usize, bool, usize)>>,
    max_m: f32,
    steps: usize,
    path: Vec<(usize, bool)>,
    visited: BTreeSet<usize>,
    found: BTreeMap<Vec<usize>, Vec<(usize, bool)>>,
}

impl Search<'_> {
    fn from(&mut self, at: usize, start: usize, length_m: f32) {
        for k in 0..self.out_of.get(&at).map_or(0, Vec::len) {
            let (road, forward, to) = self.out_of[&at][k];
            let length_m = length_m + self.roads[road].length_m;
            self.steps += 1;
            if self.steps > STEP_BUDGET || length_m > self.max_m || self.path.iter().any(|p| p.0 == road) {
                continue;
            }
            if to == start {
                let mut set: Vec<usize> = self.path.iter().map(|p| p.0).chain([road]).collect();
                set.sort_unstable();
                let path = &self.path;
                self.found.entry(set).or_insert_with(|| path.iter().copied().chain([(road, forward)]).collect());
            } else if to > start && self.visited.insert(to) {
                self.path.push((road, forward));
                self.from(to, start, length_m);
                self.path.pop();
                self.visited.remove(&to);
            }
        }
    }
}

fn across_junction(g: &Graph, inside: &BTreeSet<usize>, from: usize, to: usize) -> Option<Vec<usize>> {
    let mut back = BTreeMap::from([(to, to)]);
    let mut queue = VecDeque::from([to]);
    while let Some(at) = queue.pop_front() {
        if at == from {
            let mut path = vec![from];
            let mut here = from;
            while here != to {
                here = back[&here];
                path.push(here);
            }
            return Some(path);
        }
        for &next in &g.adj[at] {
            if (inside.contains(&next) || next == from) && !back.contains_key(&next) {
                back.insert(next, at);
                queue.push_back(next);
            }
        }
    }
    None
}

fn cycles(g: &Graph, p: &Params) -> Vec<Vec<usize>> {
    let all = roads(g);
    let mut parent: Vec<usize> = (0..g.pos.len()).collect();
    let mut inside = BTreeSet::new();
    let (short, long): (Vec<Road>, Vec<Road>) = all.into_iter().partition(|r| r.length_m < p.junction_m && r.ends[0] != r.ends[1]);
    for r in &short {
        let (a, b) = (root(&mut parent, r.ends[0]), root(&mut parent, r.ends[1]));
        parent[a] = b;
        inside.extend(r.ids.iter().copied());
    }
    let mut out_of: BTreeMap<usize, Vec<(usize, bool, usize)>> = BTreeMap::new();
    for (i, r) in long.iter().enumerate() {
        let (a, b) = (root(&mut parent, r.ends[0]), root(&mut parent, r.ends[1]));
        out_of.entry(a).or_default().push((i, true, b));
        if a != b {
            out_of.entry(b).or_default().push((i, false, a));
        }
    }
    let starts: Vec<usize> = out_of.keys().copied().collect();
    let mut search = Search { roads: &long, out_of, max_m: p.max_m, steps: 0, path: Vec::new(), visited: BTreeSet::new(), found: BTreeMap::new() };
    for start in starts {
        search.from(start, start, 0.0);
    }
    search
        .found
        .values()
        .filter_map(|path| {
            let legs: Vec<Vec<usize>> = path
                .iter()
                .map(|&(road, forward)| {
                    let mut ids = long[road].ids.clone();
                    if !forward {
                        ids.reverse();
                    }
                    ids
                })
                .collect();
            let mut lap = Vec::new();
            for (k, leg) in legs.iter().enumerate() {
                let (end, next) = (*leg.last()?, legs[(k + 1) % legs.len()][0]);
                lap.extend_from_slice(&leg[..leg.len() - 1]);
                let link = across_junction(g, &inside, end, next)?;
                lap.extend_from_slice(&link[..link.len() - 1]);
            }
            Some(lap)
        })
        .collect()
}

struct Ring<'a> {
    pos: &'a [V],
    ids: &'a [usize],
    cum: Vec<f32>,
    length_m: f32,
}

impl<'a> Ring<'a> {
    fn new(pos: &'a [V], ids: &'a [usize]) -> Self {
        let mut cum = vec![0.0];
        for w in ids.windows(2) {
            cum.push(cum[cum.len() - 1] + dist(pos[w[0]], pos[w[1]]));
        }
        let length_m = cum[cum.len() - 1] + dist(pos[ids[ids.len() - 1]], pos[ids[0]]);
        Ring { pos, ids, cum, length_m }
    }

    fn at(&self, m: f32) -> V {
        let m = m.rem_euclid(self.length_m);
        let i = self.cum.partition_point(|&c| c <= m).saturating_sub(1);
        let (a, b) = (self.pos[self.ids[i]], self.pos[self.ids[(i + 1) % self.ids.len()]]);
        let t = ((m - self.cum[i]) / dist(a, b).max(1e-6)).min(1.0);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }

    fn stays_clear(&self, p: &Params) -> bool {
        (0..self.ids.len()).all(|i| {
            (i + 1..self.ids.len()).all(|k| {
                let along = self.cum[k] - self.cum[i];
                along.min(self.length_m - along) <= p.clear_along_m || dist(self.pos[self.ids[i]], self.pos[self.ids[k]]) >= p.clear_m
            })
        })
    }

    fn has_no_sharp_turn(&self, p: &Params) -> bool {
        (0..(self.length_m / TURN_STEP_M).ceil() as usize).all(|k| {
            let m = k as f32 * TURN_STEP_M;
            let (a, b, c) = (self.at(m - p.turn_span_m), self.at(m), self.at(m + p.turn_span_m));
            let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs().to_degrees() <= p.turn_deg
        })
    }

    fn start(&self, g: &Graph, p: &Params) -> Option<usize> {
        let half = p.straight_m / 2.0;
        let height = |i: usize| g.height.get(i).copied().unwrap_or(0.0);
        (0..self.ids.len())
            .filter(|&s| g.adj[self.ids[s]].len() <= 2)
            .filter_map(|s| {
                let mid = self.cum[s];
                let (a, b) = (self.at(mid - half), self.at(mid + half));
                let chord = dist(a, b);
                if chord < p.straight_m - p.straight_bend_m {
                    return None;
                }
                let (mut bend, mut low, mut high) = (0.0f32, f32::MAX, f32::MIN);
                for (i, &id) in self.ids.iter().enumerate() {
                    let from_mid = (self.cum[i] - mid + self.length_m / 2.0).rem_euclid(self.length_m) - self.length_m / 2.0;
                    if from_mid.abs() > half {
                        continue;
                    }
                    let q = self.pos[id];
                    bend = bend.max(((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])).abs() / chord);
                    (low, high) = (low.min(height(id)), high.max(height(id)));
                }
                (bend < p.straight_bend_m).then_some((high - low >= LEVEL_RISE_M, bend, self.ids[s], s))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)))
            .map(|best| best.3)
    }
}

pub fn find(g: &Graph, p: &Params) -> Vec<Loop> {
    let mut loops: Vec<Loop> = cycles(g, p)
        .into_iter()
        .filter_map(|mut ids| {
            let ring = Ring::new(g.pos, &ids);
            let length_m = ring.length_m;
            if length_m < p.min_m || length_m > p.max_m || !ring.has_no_sharp_turn(p) || !ring.stays_clear(p) {
                return None;
            }
            let start = ring.start(g, p)?;
            ids.rotate_left(start);
            Some(Loop { ids, length_m })
        })
        .collect();
    loops.sort_by(|a, b| a.length_m.total_cmp(&b.length_m).then_with(|| a.ids.cmp(&b.ids)));
    loops
}

pub fn pick(loops: &[Loop], rng: &mut Rng, nth: usize) -> Option<Loop> {
    let mut left = loops.to_vec();
    rng.shuffle(&mut left);
    let mut taken: Vec<Loop> = Vec::new();
    while taken.len() <= nth {
        let shared = |l: &Loop| {
            let used: BTreeSet<usize> = taken.iter().flat_map(|t| t.ids.iter().copied()).collect();
            l.ids.iter().filter(|i| used.contains(i)).count() as f32 / l.ids.len().max(1) as f32
        };
        let next = left.iter().position(|l| shared(l) < MOST_SHARED).unwrap_or(0);
        if left.is_empty() {
            break;
        }
        taken.push(left.remove(next));
    }
    taken.pop()
}

pub fn laps(lap_s: f64, race_s: f64) -> usize {
    ((race_s / lap_s.max(1.0)).round() as usize).max(2)
}

pub fn race(g: &Graph, lap: &Loop, laps: usize) -> Stage {
    let n = lap.ids.len();
    let ids: Vec<usize> = lap.ids.iter().copied().cycle().take(n * laps + 1).collect();
    let line = ids.iter().map(|&i| g.pos[i]).collect();
    let wrapped: Vec<usize> = lap.ids.iter().copied().cycle().skip(n.saturating_sub(WRAP_SAMPLES)).take(n + 2 * WRAP_SAMPLES).collect();
    let exits = stage::finish(g, wrapped, lap.length_m).exits;
    Stage { ids, line, length_m: lap.length_m * laps as f32, exits }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Params = Params { min_m: 900.0, max_m: 3000.0, junction_m: 25.0, clear_m: 14.0, clear_along_m: 80.0, turn_deg: 120.0, turn_span_m: 12.0, straight_m: 40.0, straight_bend_m: 0.6 };

    #[derive(Default)]
    struct Map {
        pos: Vec<V>,
        adj: Vec<Vec<usize>>,
        at: BTreeMap<(i32, i32), usize>,
    }

    impl Map {
        fn sample(&mut self, p: V) -> usize {
            let key = ((p[0] * 10.0).round() as i32, (p[1] * 10.0).round() as i32);
            *self.at.entry(key).or_insert_with(|| {
                self.pos.push(p);
                self.adj.push(Vec::new());
                self.pos.len() - 1
            })
        }

        fn road(mut self, corners: &[V]) -> Self {
            for w in corners.windows(2) {
                let steps = (dist(w[0], w[1]) / 2.0).ceil() as usize;
                let mut prev = self.sample(w[0]);
                for k in 1..=steps {
                    let t = k as f32 / steps as f32;
                    let next = self.sample([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]);
                    if next != prev && !self.adj[prev].contains(&next) {
                        self.adj[prev].push(next);
                        self.adj[next].push(prev);
                    }
                    prev = next;
                }
            }
            self
        }

        fn graph(&self) -> Graph<'_> {
            Graph { pos: &self.pos, adj: &self.adj, height: &[] }
        }
    }

    fn block() -> Map {
        Map::default().road(&[[0.0, 0.0], [300.0, 0.0], [600.0, 0.0], [600.0, 200.0], [300.0, 200.0], [0.0, 200.0], [0.0, 0.0]])
    }

    fn halved_block() -> Map {
        block().road(&[[300.0, 0.0], [300.0, 200.0]])
    }

    fn assert_closed(g: &Graph, ids: &[usize]) {
        for (k, &i) in ids.iter().enumerate() {
            assert!(g.adj[i].contains(&ids[(k + 1) % ids.len()]), "break after sample {k}");
        }
    }

    #[test]
    fn a_ring_without_junctions_is_one_loop_starting_mid_straight() {
        let map = block();
        let g = map.graph();
        let loops = find(&g, &P);
        assert_eq!(loops.len(), 1);
        assert!((loops[0].length_m - 1600.0).abs() < 1.0);
        assert_closed(&g, &loops[0].ids);
        let (first, ahead, behind) = (g.pos[loops[0].ids[0]], g.pos[loops[0].ids[10]], g.pos[loops[0].ids[loops[0].ids.len() - 10]]);
        assert!((dist(first, ahead) - 20.0).abs() < 0.1 && (dist(behind, ahead) - 40.0).abs() < 0.1);
    }

    #[test]
    fn every_loop_of_the_right_length_is_found_in_the_same_order() {
        let map = halved_block();
        let g = map.graph();
        let loops = find(&g, &P);
        let lengths: Vec<i32> = loops.iter().map(|l| l.length_m.round() as i32).collect();
        assert_eq!(lengths, [1000, 1000, 1600]);
        loops.iter().for_each(|l| assert_closed(&g, &l.ids));
        assert_eq!(find(&g, &P), loops);
        assert_eq!(find(&g, &Params { min_m: 1100.0, ..P }).len(), 1);
        assert_eq!(find(&g, &Params { max_m: 1100.0, ..P }).len(), 2);
    }

    #[test]
    fn a_junction_of_close_samples_is_crossed_on_the_road() {
        let map = block().road(&[[290.0, 0.0], [300.0, 10.0], [310.0, 0.0]]).road(&[[300.0, 10.0], [300.0, 200.0]]);
        let g = map.graph();
        let loops = find(&g, &P);
        assert!(loops.len() >= 3, "{}", loops.len());
        loops.iter().for_each(|l| assert_closed(&g, &l.ids));
    }

    #[test]
    fn a_loop_that_comes_close_to_itself_is_refused() {
        let map = Map::default().road(&[[0.0, 0.0], [500.0, 0.0], [500.0, 10.0], [0.0, 10.0], [0.0, 0.0]]);
        assert!(find(&map.graph(), &P).is_empty());
    }

    #[test]
    fn a_loop_with_a_sharp_turn_is_refused() {
        let map = Map::default().road(&[[0.0, 0.0], [600.0, 0.0], [0.0, 150.0], [0.0, 0.0]]);
        assert!(find(&map.graph(), &Params { clear_m: 0.0, ..P }).is_empty());
    }

    #[test]
    fn a_loop_without_a_straight_is_refused() {
        let circle: Vec<V> = (0..=600).map(|i| (i % 600) as f32 / 600.0 * std::f32::consts::TAU).map(|a| [a.cos() * 180.0, a.sin() * 180.0]).collect();
        let map = Map::default().road(&circle);
        assert!(find(&map.graph(), &P).is_empty());
        assert_eq!(find(&map.graph(), &Params { straight_bend_m: 2.0, ..P }).len(), 1);
    }

    #[test]
    fn laps_come_closest_to_the_race_time_and_are_at_least_two() {
        assert_eq!(laps(70.0, 300.0), 4);
        assert_eq!(laps(65.0, 300.0), 5);
        assert_eq!(laps(250.0, 300.0), 2);
    }

    #[test]
    fn a_race_repeats_the_lap_and_tapes_each_side_road_once() {
        let map = halved_block();
        let g = map.graph();
        let lap = &find(&g, &P)[0];
        let race = race(&g, lap, 3);
        assert_eq!(race.ids.len(), lap.ids.len() * 3 + 1);
        assert_eq!(race.line.first(), race.line.last());
        assert!((race.length_m - 3000.0).abs() < 1.0);
        assert_eq!(race.exits.len(), 2, "{:?}", race.exits);
    }

    #[test]
    fn a_car_keeping_to_the_road_does_not_skip_a_lap_where_the_line_meets_itself() {
        let map = halved_block();
        let g = map.graph();
        let race = race(&g, &find(&g, &P)[0], 3);
        let mut at = 0;
        for (i, &p) in race.line.iter().enumerate() {
            at = stage::progress(&race.line, at, 20, p);
            assert!(at.abs_diff(i) <= 1, "sample {i} read as {at}");
        }
    }

    #[test]
    fn a_rally_races_two_loops_that_share_little_road_and_the_same_ones_for_the_same_seed() {
        let ring = |from: usize| Loop { ids: (from..from + 100).collect(), length_m: 1000.0 };
        let loops = [ring(0), ring(10), ring(20), ring(500)];
        for seed in 0..20 {
            let at = |nth: usize| pick(&loops, &mut Rng::new(seed), nth).unwrap();
            assert_eq!(at(0), at(0));
            assert_ne!(at(0), at(1));
            let shared = at(0).ids.iter().filter(|i| at(1).ids.contains(i)).count();
            assert_eq!(shared, 0, "seed {seed}");
        }
        assert_eq!(pick(&[], &mut Rng::new(1), 0), None);
        assert_eq!(pick(&loops[..1], &mut Rng::new(1), 1), Some(ring(0)), "one loop is raced twice rather than none");
    }
}
