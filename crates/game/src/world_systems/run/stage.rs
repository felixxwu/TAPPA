//! A stage's route: a random self-avoiding walk over the road graph, with the junction exits it leaves untaken.

use super::rng::Rng;
use std::collections::HashMap;

type V = [f32; 2];

/// The road samples and which of them join (`deliveries::graph`).
pub struct Graph<'a> {
    pub pos: &'a [V],
    pub adj: &'a [Vec<usize>],
}

/// A road leaving a junction the route doesn't take: `at` is the junction, `dir` points down the untaken road.
#[derive(Clone, Debug, PartialEq)]
pub struct Exit {
    pub at: V,
    pub dir: V,
}

/// Tape across an untaken road, no hitbox: its two ends and where the crowd stands behind it.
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
/// Two untaken exits this close and this parallel are one road.
const SAME_EXIT_M: f32 = 12.0;
/// Samples followed down a junction road to find which way it leads.
const EXIT_WALK_STEPS: usize = 6;
const SAME_EXIT_DOT: f32 = 0.9;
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

/// A random route of at least `target_m` metres from road sample `start`. At each junction the way on is drawn at random (`heading`, if given, is tried first from the start), a route never comes back near itself, and dead ends are backed out of. `None` when no such route is found.
pub fn build(g: &Graph, start: usize, heading: Option<V>, target_m: f32, clear_m: f32, tail_m: f32, rng: &mut Rng) -> Option<Stage> {
    if start >= g.pos.len() {
        return None;
    }
    let mut w = Walk { g, clear_m, tail_m, cell: clear_m.max(1.0), grid: HashMap::new(), path: Vec::new(), cum: Vec::new(), used: vec![false; g.pos.len()] };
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
        if at >= target_m {
            return Some(finish(g, w.path, at));
        }
        let from = Some(here);
        frames.push(order(next, from, rng, false));
    }
    None
}

/// Follows the road from `m` (a junction neighbour of `n`) away from `n` until it is `MIN_EXIT_M` out; `None` when it never gets there (a stub or a link to the same road).
fn reach(g: &Graph, n: usize, m: usize) -> Option<V> {
    let (mut prev, mut at) = (n, m);
    for _ in 0..EXIT_WALK_STEPS {
        if dist(g.pos[n], g.pos[at]) >= MIN_EXIT_M {
            return Some(g.pos[at]);
        }
        let next = g.adj[at].iter().copied().filter(|&q| q != prev && q != n).max_by(|&x, &y| dist(g.pos[n], g.pos[x]).total_cmp(&dist(g.pos[n], g.pos[y])))?;
        (prev, at) = (at, next);
    }
    None
}

fn finish(g: &Graph, ids: Vec<usize>, length_m: f32) -> Stage {
    let line = ids.iter().map(|&i| g.pos[i]).collect();
    let mut exits = Vec::new();
    for k in 1..ids.len().saturating_sub(1) {
        let n = ids[k];
        if g.adj[n].len() <= 2 {
            continue;
        }
        for &m in &g.adj[n] {
            if m == ids[k - 1] || m == ids[k + 1] {
                continue;
            }
            let a = g.pos[n];
            let Some(b) = reach(g, n, m) else { continue };
            let d = dist(a, b);
            let dir = [(b[0] - a[0]) / d, (b[1] - a[1]) / d];
            let twin = |e: &Exit| dist(e.at, a) < SAME_EXIT_M && e.dir[0] * dir[0] + e.dir[1] * dir[1] > SAME_EXIT_DOT;
            if !exits.iter().any(twin) {
                exits.push(Exit { at: a, dir });
            }
        }
    }
    Stage { ids, line, length_m, exits }
}

/// How far along the route (as a sample index) the car is: the nearest sample within `window` of the last one, never going back.
pub fn progress(line: &[V], from: usize, window: usize, p: V) -> usize {
    let hi = (from + window).min(line.len().saturating_sub(1));
    (from..=hi).min_by(|&a, &b| dist(line[a], p).total_cmp(&dist(line[b], p))).unwrap_or(from)
}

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
        let g = Graph { pos: &pos, adj: &adj };
        let mut rng = Rng::new(7);
        let s = build(&g, 20 * 40 + 20, None, 300.0, 15.0, 60.0, &mut rng).expect("a route exists");
        assert!((s.length_m - 300.0).abs() < 1.0, "length {}", s.length_m);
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
        let g = Graph { pos: &pos, adj: &adj };
        let mut rng = Rng::new(3);
        let s = build(&g, 15 * 30 + 15, None, 250.0, 15.0, 60.0, &mut rng).unwrap();
        assert!(!s.exits.is_empty(), "a lattice route passes junctions");
        for e in &s.exits {
            let i = s.line.iter().position(|p| *p == e.at).expect("an exit starts on the route");
            let ahead = [e.at[0] + e.dir[0] * 10.0, e.at[1] + e.dir[1] * 10.0];
            assert!(!s.line.iter().any(|p| dist(*p, ahead) < 1.0), "the exit road isn't the route (sample {i})");
        }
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
    fn impossible_length_gives_none() {
        let (pos, adj) = lattice(3, 10.0);
        let g = Graph { pos: &pos, adj: &adj };
        let mut rng = Rng::new(1);
        assert!(build(&g, 4, None, 5000.0, 15.0, 60.0, &mut rng).is_none());
    }

    #[test]
    fn progress_follows_the_car_and_never_runs_backwards() {
        let line: Vec<V> = (0..20).map(|i| [i as f32 * 10.0, 0.0]).collect();
        let a = progress(&line, 0, 5, [42.0, 1.0]);
        assert_eq!(a, 4);
        let b = progress(&line, a, 5, [10.0, 0.0]);
        assert!(b >= a);
    }
}
