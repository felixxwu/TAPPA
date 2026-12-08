//! A stage's route: a random self-avoiding walk over the road graph, with the junction exits it leaves untaken.

use super::rng::Rng;
use std::collections::{HashMap, HashSet};

type V = [f32; 2];

/// The road samples, which of them join (`roads::graph`) and the ground height at each (empty: flat).
pub struct Graph<'a> {
    pub pos: &'a [V],
    pub adj: &'a [Vec<usize>],
    pub height: &'a [f32],
}

/// A road leaving a junction the route doesn't take: `at` is the junction, `dir` points down the untaken road.
#[derive(Clone, Debug, PartialEq)]
pub struct Exit {
    pub at: V,
    pub dir: V,
}

/// Tape across an untaken road, no hitbox: its two ends and where the crowd stands on the closed road behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct Tape {
    pub a: V,
    pub b: V,
    pub crowd: V,
}

/// A tape across each exit `offset_m` down the road, `half_m` either side of its line, with the crowd `behind_m` past it.
pub fn tapes(exits: &[Exit], offset_m: f32, half_m: f32, behind_m: f32) -> Vec<Tape> {
    exits
        .iter()
        .map(|e| {
            let (d, perp) = (e.dir, [-e.dir[1], e.dir[0]]);
            let at = |along: f32, side: f32| [e.at[0] + d[0] * along + perp[0] * side, e.at[1] + d[1] * along + perp[1] * side];
            Tape { a: at(offset_m, half_m), b: at(offset_m, -half_m), crowd: at(offset_m + behind_m, 0.0) }
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct Stage {
    pub ids: Vec<usize>,
    pub line: Vec<V>,
    pub length_m: f32,
    pub exits: Vec<Exit>,
}

/// A junction neighbour closer than this is the same junction's other chain.
const MIN_EXIT_M: f32 = 4.0;
/// Two untaken exits this close and this parallel, or reaching the same spot down their road, are one road.
const SAME_EXIT_M: f32 = 12.0;
/// Samples followed down a junction road to find which way it leads.
const EXIT_WALK_STEPS: usize = 6;
const SAME_EXIT_DOT: f32 = 0.9;
/// A start or finish line's dressing reaches this far up and down the road from the line.
const LINE_HALF_M: f32 = models::start_lines::LEN as f32 / 2.0;
/// The straight, level road looked for around a line: its whole length, with room for the gap between samples.
const LINE_RUN_M: f32 = LINE_HALF_M * 2.0 + 5.0;
/// Most the sideways bend and the rise or fall over that stretch may stray from a straight line, and from level.
const LINE_BEND_M: f32 = 0.6;
const LINE_RISE_M: f32 = 1.0;
/// How much further than its length a route may run looking for such a stretch to finish on.
const FINISH_SEARCH_M: f32 = 1500.0;
/// Steps the search may take before giving up on a start.
const STEP_BUDGET: usize = 200_000;

fn dist(a: V, b: V) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

struct Walk<'a> {
    g: &'a Graph<'a>,
    clear_m: f32,
    tail_m: f32,
    cell: f32,
    grid: HashMap<(i32, i32), Vec<usize>>,
    path: Vec<usize>,
    cum: Vec<f32>,
    used: Vec<bool>,
}

impl Walk<'_> {
    fn key(&self, p: V) -> (i32, i32) {
        ((p[0] / self.cell).floor() as i32, (p[1] / self.cell).floor() as i32)
    }

    /// Whether sample `n`, reached at distance `at_m` along the route, would come back near a part of the route well behind it.
    fn crosses(&self, n: usize, at_m: f32) -> bool {
        let p = self.g.pos[n];
        let (kx, kz) = self.key(p);
        for gx in kx - 1..=kx + 1 {
            for gz in kz - 1..=kz + 1 {
                for &i in self.grid.get(&(gx, gz)).into_iter().flatten() {
                    if self.cum[i] < at_m - self.tail_m && dist(self.g.pos[self.path[i]], p) < self.clear_m {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn push(&mut self, n: usize, at_m: f32) {
        let i = self.path.len();
        self.grid.entry(self.key(self.g.pos[n])).or_default().push(i);
        self.path.push(n);
        self.cum.push(at_m);
        self.used[n] = true;
    }

    fn pop(&mut self) {
        let n = self.path.pop().expect("pop on a route that has samples");
        self.cum.pop();
        self.used[n] = false;
        let k = self.key(self.g.pos[n]);
        if let Some(v) = self.grid.get_mut(&k) {
            v.pop();
        }
    }
}

/// A random route of at least `target_m` metres from road sample `start`. At each junction the way on is drawn at random (`heading`, if given, is tried first from the start), a route never comes back near itself, and dead ends are backed out of. Samples in `spent` are never driven. `None` when no such route is found.
pub fn build(g: &Graph, start: usize, heading: Option<V>, target_m: f32, clear_m: f32, tail_m: f32, spent: &HashSet<usize>, rng: &mut Rng) -> Option<Stage> {
    if start >= g.pos.len() || spent.contains(&start) {
        return None;
    }
    let mut w = Walk { g, clear_m, tail_m, cell: clear_m.max(1.0), grid: HashMap::new(), path: Vec::new(), cum: Vec::new(), used: vec![false; g.pos.len()] };
    spent.iter().for_each(|&i| w.used[i] = true);
    w.push(start, 0.0);
    // One frame per route sample: the ways still to try from it.
    let order = |n: usize, from: Option<usize>, rng: &mut Rng, first: bool| -> Vec<usize> {
        let mut v: Vec<usize> = g.adj[n].iter().copied().filter(|&m| Some(m) != from).collect();
        rng.shuffle(&mut v);
        if let (true, Some(h)) = (first, heading) {
            let dot = |m: usize| (g.pos[m][0] - g.pos[n][0]) * h[0] + (g.pos[m][1] - g.pos[n][1]) * h[1];
            if let Some(best) = (0..v.len()).max_by(|&a, &b| dot(v[a]).total_cmp(&dot(v[b]))) {
                v.swap(0, best);
            }
        }
        v.reverse(); // popped from the back
        v
    };
    let mut frames: Vec<Vec<usize>> = vec![order(start, None, rng, true)];
    let mut steps = 0;
    while let Some(top) = frames.last_mut() {
        steps += 1;
        if steps > STEP_BUDGET {
            return None;
        }
        let here = *w.path.last()?;
        let Some(next) = top.pop() else {
            frames.pop();
            if w.path.len() > 1 {
                w.pop();
            }
            if frames.is_empty() {
                return None;
            }
            continue;
        };
        if w.used[next] {
            continue;
        }
        let at = w.cum.last().copied().unwrap_or(0.0) + dist(g.pos[here], g.pos[next]);
        if w.crosses(next, at) {
            continue;
        }
        w.push(next, at);
        // The finish line goes in the middle of a straight, so the road carries on under the half past it.
        if at >= target_m + LINE_RUN_M - LINE_HALF_M && straight_and_level(g, &w.path, &w.cum) {
            let line = w.cum.iter().rposition(|&c| c <= at - LINE_HALF_M)?;
            w.path.truncate(line + 1);
            return Some(finish(g, w.path, w.cum[line]));
        }
        if at >= target_m + FINISH_SEARCH_M {
            w.pop();
            continue;
        }
        let from = Some(here);
        frames.push(order(next, from, rng, false));
    }
    None
}

/// Steps from a junction within which road stays free, so a later stage can still pass through that junction.
const JUNCTION_STEPS: usize = 4;

/// The samples of `route` that are road rather than junction: what later stages of a run must not drive again.
pub fn road_of<'a>(g: &'a Graph, route: &'a [usize]) -> impl Iterator<Item = usize> + 'a {
    fn near_junction(g: &Graph, n: usize, from: usize, steps: usize) -> bool {
        g.adj[n].len() > 2 || (steps > 0 && g.adj[n].iter().any(|&m| m != from && near_junction(g, m, n, steps - 1)))
    }
    route.iter().copied().filter(|&n| !near_junction(g, n, n, JUNCTION_STEPS))
}

/// The route with its start line moved to the middle of the straight, level road it sets off along, so there is road
/// under the whole line. `None` when it doesn't set off along one, or the line would sit on a junction.
pub fn start_on_straight(g: &Graph, s: Stage) -> Option<Stage> {
    let mut cum = vec![0.0];
    for w in s.ids.windows(2) {
        if *cum.last()? >= LINE_RUN_M {
            break;
        }
        cum.push(cum.last()? + dist(g.pos[w[0]], g.pos[w[1]]));
    }
    if !straight_and_level(g, &s.ids[..cum.len()], &cum) {
        return None;
    }
    let line = cum.iter().position(|&c| c >= LINE_HALF_M)?;
    (g.adj[s.ids[line]].len() <= 2).then(|| finish(g, s.ids[line..].to_vec(), s.length_m - cum[line]))
}

/// Whether the last `LINE_RUN_M` of the path run straight (no sample strays `LINE_BEND_M` from the chord) and level (none sits `LINE_RISE_M` off it, and the ends differ by no more).
fn straight_and_level(g: &Graph, path: &[usize], cum: &[f32]) -> bool {
    let end = *cum.last().unwrap_or(&0.0);
    let Some(from) = cum.iter().rposition(|&c| c <= end - LINE_RUN_M) else { return false };
    let (a, b) = (g.pos[path[from]], g.pos[*path.last().unwrap()]);
    let h = |i: usize| g.height.get(path[i]).copied().unwrap_or(0.0);
    let (ha, hb) = (h(from), h(path.len() - 1));
    let len = dist(a, b).max(1e-3);
    if (hb - ha).abs() > LINE_RISE_M {
        return false;
    }
    (from..path.len()).all(|i| {
        let p = g.pos[path[i]];
        let side = ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])).abs() / len;
        let t = (cum[i] - cum[from]) / (end - cum[from]).max(1e-3);
        side < LINE_BEND_M && (h(i) - (ha + (hb - ha) * t)).abs() < LINE_RISE_M
    })
}

/// Follows the road from `m` (a junction neighbour of `n`) away from `n` until it is `MIN_EXIT_M` out, never stepping onto the route; `None` when it never gets there (a stub or a link to the same road).
fn reach(g: &Graph, on_route: &HashSet<usize>, n: usize, m: usize) -> Option<V> {
    let (mut prev, mut at) = (n, m);
    for _ in 0..EXIT_WALK_STEPS {
        if dist(g.pos[n], g.pos[at]) >= MIN_EXIT_M {
            return Some(g.pos[at]);
        }
        let next = g.adj[at].iter().copied().filter(|&q| q != prev && !on_route.contains(&q)).max_by(|&x, &y| dist(g.pos[n], g.pos[x]).total_cmp(&dist(g.pos[n], g.pos[y])))?;
        (prev, at) = (at, next);
    }
    None
}

/// Which way the route runs from its sample `k`, read `MIN_EXIT_M` back (`ahead` false) or forward along it.
/// A junction's roads can join on a sample next to the route's own, so this catches an "exit" that is really the route.
fn route_dir(g: &Graph, ids: &[usize], k: usize, ahead: bool) -> Option<V> {
    let a = g.pos[ids[k]];
    let mut steps = (0..EXIT_WALK_STEPS).map(|j| if ahead { k.checked_add(j + 1).filter(|&i| i < ids.len()) } else { k.checked_sub(j + 1) });
    let b = steps.find_map(|i| i.map(|i| g.pos[ids[i]]).filter(|&b| dist(a, b) >= MIN_EXIT_M))?;
    let d = dist(a, b);
    Some([(b[0] - a[0]) / d, (b[1] - a[1]) / d])
}

fn finish(g: &Graph, ids: Vec<usize>, length_m: f32) -> Stage {
    let line = ids.iter().map(|&i| g.pos[i]).collect();
    let on_route: HashSet<usize> = ids.iter().copied().collect();
    let (mut exits, mut ends) = (Vec::new(), Vec::new());
    for k in 1..ids.len().saturating_sub(1) {
        let n = ids[k];
        if g.adj[n].len() <= 2 {
            continue;
        }
        for &m in &g.adj[n] {
            if on_route.contains(&m) {
                continue;
            }
            let a = g.pos[n];
            let Some(b) = reach(g, &on_route, n, m) else { continue };
            let d = dist(a, b);
            let dir = [(b[0] - a[0]) / d, (b[1] - a[1]) / d];
            if [route_dir(g, &ids, k, false), route_dir(g, &ids, k, true)].iter().flatten().any(|r| r[0] * dir[0] + r[1] * dir[1] > SAME_EXIT_DOT) {
                continue;
            }
            let twin = |(e, end): (&Exit, &V)| dist(*end, b) < MIN_EXIT_M || (dist(e.at, a) < SAME_EXIT_M && e.dir[0] * dir[0] + e.dir[1] * dir[1] > SAME_EXIT_DOT);
            if !exits.iter().zip(&ends).any(twin) {
                exits.push(Exit { at: a, dir });
                ends.push(b);
            }
        }
    }
    Stage { ids, line, length_m, exits }
}

/// How far along the route (as a sample index) the car is: the nearest sample within `window` of the last one, never going back.
/// A car that left the route (a reset, a wrong turn) and rejoins it further on is picked up there.
pub fn progress(line: &[V], from: usize, window: usize, p: V) -> usize {
    let hi = (from + window).min(line.len().saturating_sub(1));
    let near = (from..=hi).min_by(|&a, &b| dist(line[a], p).total_cmp(&dist(line[b], p))).unwrap_or(from);
    if line.get(near).is_some_and(|&q| dist(q, p) <= REJOIN_M) {
        return near;
    }
    match (hi..line.len()).find(|&i| dist(line[i], p) <= REJOIN_M) {
        Some(i) => progress(line, i, window, p),
        None => near,
    }
}

/// Whether `p` is on the route around sample `i`: within `REJOIN_M` of the stretch either side of it.
pub fn on_route(line: &[V], i: usize, p: V) -> bool {
    let (lo, hi) = (i.saturating_sub(1), (i + 1).min(line.len().saturating_sub(1)));
    (lo..=hi).any(|k| {
        let (a, b) = (line[k], line[(k + 1).min(hi)]);
        let (ux, uz) = (b[0] - a[0], b[1] - a[1]);
        let f = (((p[0] - a[0]) * ux + (p[1] - a[1]) * uz) / (ux * ux + uz * uz).max(1e-9)).clamp(0.0, 1.0);
        dist([a[0] + ux * f, a[1] + uz * f], p) <= REJOIN_M
    })
}

/// How close to the route a car off its expected stretch must come to be picked up again; well under the gap the route keeps from itself, so it can't latch onto the wrong part.
const REJOIN_M: f32 = 7.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// A square lattice of samples `step` metres apart, 4-connected.
    fn lattice(n: usize, step: f32) -> (Vec<V>, Vec<Vec<usize>>) {
        let mut pos = Vec::new();
        let mut adj = vec![Vec::new(); n * n];
        for z in 0..n {
            for x in 0..n {
                pos.push([x as f32 * step, z as f32 * step]);
                let i = z * n + x;
                if x > 0 { adj[i].push(i - 1); }
                if x + 1 < n { adj[i].push(i + 1); }
                if z > 0 { adj[i].push(i - n); }
                if z + 1 < n { adj[i].push(i + n); }
            }
        }
        (pos, adj)
    }

    #[test]
    fn route_has_the_asked_length_and_never_returns_near_itself() {
        let (pos, adj) = lattice(40, 10.0);
        let g = Graph { pos: &pos, adj: &adj, height: &[] };
        let mut rng = Rng::new(7);
        let s = build(&g, 20 * 40 + 20, None, 300.0, 15.0, 60.0, &Default::default(), &mut rng).expect("a route exists");
        assert!(s.length_m >= 300.0 && s.length_m < 300.0 + FINISH_SEARCH_M, "length {}", s.length_m);
        let n = s.line.len();
        let back = &s.line[n - 4..];
        assert!(back.iter().all(|p| p[0] == back[0][0]) || back.iter().all(|p| p[1] == back[0][1]), "the finish sits on a straight: {back:?}");
        for (i, a) in s.line.iter().enumerate() {
            for b in s.line.iter().skip(i + 1) {
                let along = s.line.iter().position(|p| p == b).unwrap() as f32 * 10.0;
                if along - (i as f32 * 10.0) > 60.0 + 15.0 {
                    assert!(dist(*a, *b) >= 15.0 - 1e-3);
                }
            }
        }
    }

    #[test]
    fn untaken_junction_roads_become_exits_pointing_away_from_the_route() {
        let (pos, adj) = lattice(30, 10.0);
        let g = Graph { pos: &pos, adj: &adj, height: &[] };
        let mut rng = Rng::new(3);
        let s = build(&g, 15 * 30 + 15, None, 250.0, 15.0, 60.0, &Default::default(), &mut rng).unwrap();
        assert!(!s.exits.is_empty(), "a lattice route passes junctions");
        for e in &s.exits {
            let i = s.line.iter().position(|p| *p == e.at).expect("an exit starts on the route");
            let ahead = [e.at[0] + e.dir[0] * 10.0, e.at[1] + e.dir[1] * 10.0];
            assert!(!s.line.iter().any(|p| dist(*p, ahead) < 1.0), "the exit road isn't the route (sample {i})");
        }
    }

    #[test]
    fn a_second_chain_along_the_road_the_route_came_in_on_is_not_an_exit() {
        // The route runs along x; at its middle sample a side road leaves along z and another chain doubles back alongside the incoming road.
        let mut pos: Vec<V> = (0..21).map(|i| [i as f32 * 2.0, 0.0]).collect();
        let mut adj: Vec<Vec<usize>> = (0..21usize).map(|i| [i.checked_sub(1), (i < 20).then_some(i + 1)].into_iter().flatten().collect()).collect();
        let chain = |pts: Vec<V>, pos: &mut Vec<V>, adj: &mut Vec<Vec<usize>>| {
            let mut prev = 10;
            for p in pts {
                pos.push(p);
                adj.push(vec![prev]);
                let i = pos.len() - 1;
                adj[prev].push(i);
                prev = i;
            }
        };
        chain((1..6).map(|j| [20.0, j as f32 * 2.0]).collect(), &mut pos, &mut adj);
        chain((1..6).map(|j| [20.0 - j as f32 * 2.0, 0.5]).collect(), &mut pos, &mut adj);
        let g = Graph { pos: &pos, adj: &adj, height: &[] };
        let s = finish(&g, (0..21).collect(), 40.0);
        assert_eq!(s.exits.len(), 1, "{:?}", s.exits);
        assert!(s.exits[0].dir[1] > 0.9, "the side road is the only exit");
    }

    #[test]
    fn a_side_road_joining_a_main_road_gets_the_tape_and_the_main_road_does_not() {
        // Three chains meet at (20, 0): the main road in (A) and out (B) along x, and a side road (C) along z.
        // Like the level's graph, every sample of another chain within 4 m is linked.
        let a: Vec<V> = (0..=10).map(|i| [i as f32 * 2.0, 0.0]).collect();
        let b: Vec<V> = (0..=10).map(|i| [20.5 + i as f32 * 2.0, 0.0]).collect();
        let c: Vec<V> = (0..=10).map(|i| [20.0, 0.5 + i as f32 * 2.0]).collect();
        let pos: Vec<V> = [a, b, c].concat();
        let chain = |i: usize| i / 11;
        let mut adj = vec![Vec::new(); pos.len()];
        for i in 0..pos.len() {
            for j in 0..pos.len() {
                let along = chain(i) == chain(j) && i.abs_diff(j) == 1;
                if i != j && (along || (chain(i) != chain(j) && dist(pos[i], pos[j]) <= 4.0)) {
                    adj[i].push(j);
                }
            }
        }
        let g = Graph { pos: &pos, adj: &adj, height: &[] };
        let s = finish(&g, (0..22).collect(), 41.0);
        assert_eq!(s.exits.len(), 1, "{:?}", s.exits);
        assert!(s.exits[0].dir[1] > 0.9, "the tape goes on the side road: {:?}", s.exits[0]);
    }

    #[test]
    fn a_tape_spans_the_road_across_the_exit_with_its_crowd_beyond() {
        let e = Exit { at: [10.0, 20.0], dir: [1.0, 0.0] };
        let t = &tapes(&[e], 14.0, 5.0, 4.0)[0];
        assert!((t.a[0] - 24.0).abs() < 1e-4 && (t.b[0] - 24.0).abs() < 1e-4, "both ends are the offset down the road");
        assert!((dist(t.a, t.b) - 10.0).abs() < 1e-4, "it spans twice the half width");
        assert!((t.crowd[0] - 28.0).abs() < 1e-4 && (t.crowd[1] - 20.0).abs() < 1e-4);
    }

    #[test]
    fn spent_road_is_not_driven_again_but_its_junctions_are() {
        let (pos, adj) = lattice(40, 10.0);
        let g = Graph { pos: &pos, adj: &adj, height: &[] };
        assert_eq!(road_of(&g, &[0, 1, 2]).count(), 0, "a lattice is all junctions");
        let spent: HashSet<usize> = (0..40).map(|z| z * 40 + 21).collect();
        let s = build(&g, 20 * 40 + 20, None, 300.0, 15.0, 60.0, &spent, &mut Rng::new(7)).expect("a route exists");
        assert!(s.ids.iter().all(|i| !spent.contains(i)));
        let chain: Vec<Vec<usize>> = (0..20usize).map(|i| [i.checked_sub(1), (i < 19).then_some(i + 1)].into_iter().flatten().collect()).collect();
        let g = Graph { pos: &pos[..20], adj: &chain, height: &[] };
        assert_eq!(road_of(&g, &[3, 4]).collect::<Vec<_>>(), [3, 4], "plain road is spent");
    }

    #[test]
    fn impossible_length_gives_none() {
        let (pos, adj) = lattice(3, 10.0);
        let g = Graph { pos: &pos, adj: &adj, height: &[] };
        let mut rng = Rng::new(1);
        assert!(build(&g, 4, None, 5000.0, 15.0, 60.0, &Default::default(), &mut rng).is_none());
    }

    #[test]
    fn a_car_rejoining_the_route_far_ahead_is_picked_up_there() {
        let line: Vec<V> = (0..200).map(|i| [i as f32 * 2.0, 0.0]).collect();
        assert_eq!(progress(&line, 10, 20, [300.0, 3.0]), 150);
        assert_eq!(progress(&line, 10, 20, [300.0, 50.0]), 10 + line[10..=30].iter().enumerate().min_by(|a, b| dist(*a.1, [300.0, 50.0]).total_cmp(&dist(*b.1, [300.0, 50.0]))).unwrap().0, "far off the route it stays in its window");
    }

    #[test]
    fn progress_follows_the_car_and_never_runs_backwards() {
        let line: Vec<V> = (0..20).map(|i| [i as f32 * 10.0, 0.0]).collect();
        let a = progress(&line, 0, 5, [42.0, 1.0]);
        assert_eq!(a, 4);
        let b = progress(&line, a, 5, [10.0, 0.0]);
        assert!(b >= a);
    }

    #[test]
    fn the_start_line_moves_into_a_flat_straight_off_junctions_with_road_behind_it() {
        let line = |pts: Vec<V>| {
            let adj: Vec<Vec<usize>> = (0..pts.len()).map(|i| [i.checked_sub(1), (i + 1 < pts.len()).then_some(i + 1)].into_iter().flatten().collect()).collect();
            (pts, adj)
        };
        let stage = |pos: &[V]| Stage { ids: (0..pos.len()).collect(), length_m: 78.0, line: pos.to_vec(), exits: vec![] };
        let straight: Vec<V> = (0..40).map(|i| [i as f32 * 2.0, 0.0]).collect();
        let (pos, adj) = line(straight.clone());
        let moved = start_on_straight(&Graph { pos: &pos, adj: &adj, height: &[] }, stage(&pos)).expect("a straight");
        assert!(moved.line[0][0] >= LINE_HALF_M && moved.length_m < 78.0);
        let rising: Vec<f32> = (0..40).map(|i| i as f32 * 0.2).collect();
        assert!(start_on_straight(&Graph { pos: &pos, adj: &adj, height: &rising }, stage(&pos)).is_none());
        let (bent, adj) = line((0..40).map(|i| { let a = i as f32 * 0.05; [a.sin() * 40.0, a.cos() * 40.0] }).collect());
        assert!(start_on_straight(&Graph { pos: &bent, adj: &adj, height: &[] }, stage(&bent)).is_none());
        let (pos, mut adj) = line(straight);
        adj[moved.ids[0]].push(39);
        assert!(start_on_straight(&Graph { pos: &pos, adj: &adj, height: &[] }, stage(&pos)).is_none(), "a junction");
    }
}
