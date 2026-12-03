//! The level's ground and roads without Godot: scripts/level_data.gd's road build and ground() as the bake reads them.

use level::{len2, lerpf, polygon_distance, smoothstep, Roads};
use serde_json::Value;
use std::collections::HashMap;

pub const FALLOFF: f64 = 1.0;
const JUNCTION_TOL: f64 = 0.75;
const JUNCTION_BLEND: f64 = 25.0;
const PATCH_FALLOFF: f64 = 4.0;
const PATCH_CELL: f64 = 32.0;
const PATCH_RAMP: f64 = 0.04;
const PATCH_BLEND_MAX: f64 = 80.0;
const YARD_EASE_SLOPE: f64 = 0.05;
const BEND_SPAN: usize = 3;
const BEND_START_RADIUS: f64 = 80.0;
const BEND_FLAT_RADIUS: f64 = 25.0;
const BEND_GRADE_KEEP: f64 = 0.15;
const BEND_SPREAD: f64 = 50.0;
/// Metres of ground past a road or gravel patch edge kept flat at its height.
pub static FLAT_MARGIN: std::sync::LazyLock<f64> = std::sync::LazyLock::new(|| config::Config::defaults().f64("level_road_flat_margin"));

pub struct Node {
    pub x: f64,
    pub z: f64,
    pub w: f64,
    pub m: Option<[f32; 2]>,
    pub tension: f64,
    pub tarmac: bool,
}

pub type Chain = Vec<Node>;

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Null => false,
        _ => true,
    }
}

fn node(v: &Value) -> Node {
    let m = v["m"].as_object().map(|m| [m["x"].as_f64().unwrap_or(0.0) as f32, m["z"].as_f64().unwrap_or(0.0) as f32]);
    Node {
        x: v["x"].as_f64().unwrap_or(0.0),
        z: v["z"].as_f64().unwrap_or(0.0),
        w: v["w"].as_f64().unwrap_or(0.0),
        m,
        tension: v["tension"].as_f64().unwrap_or(1.0),
        tarmac: truthy(&v["tarmac"]),
    }
}

/// LevelData.chains: a save's road chains; an older save's single `road` is one chain.
pub fn chains(d: &Value) -> Vec<Chain> {
    let list = if let Some(r) = d["roads"].as_array() {
        r.clone()
    } else if d["road"].is_array() {
        vec![d["road"].clone()]
    } else {
        Vec::new()
    };
    list.iter().map(|c| c.as_array().map_or_else(Vec::new, |a| a.iter().map(node).collect())).collect()
}

/// LevelData.parse_patches.
pub fn parse_patches(d: &Value) -> Vec<Vec<[f32; 2]>> {
    polygons(&d["gravelPatches"])
}

/// The save's `gravelYards`: gravel polygons that leave the terrain under them as it is (a farm's courtyard).
pub fn parse_yards(d: &Value) -> Vec<Vec<[f32; 2]>> {
    polygons(&d["gravelYards"])
}

fn polygons(v: &Value) -> Vec<Vec<[f32; 2]>> {
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .filter_map(|p| p.as_array())
        .filter(|p| p.len() >= 3)
        .map(|p| p.iter().map(|q| [q["x"].as_f64().unwrap_or(0.0) as f32, q["z"].as_f64().unwrap_or(0.0) as f32]).collect())
        .collect()
}

pub fn v2len(x: f64, y: f64) -> f64 {
    len2(x as f32, y as f32) as f64
}

pub struct Terrain {
    pub size: f64,
    pub hm: Vec<f32>,
    pub grid_n: usize,
}

impl Terrain {
    pub fn new(size: f64, hm: Vec<f32>) -> Terrain {
        let side = (hm.len() as f64).sqrt().round() as usize;
        let grid_n = if side > 1 && side * side == hm.len() { side - 1 } else { 0 };
        Terrain { size, hm, grid_n }
    }

    /// LevelData.natural: the saved height grid, or flat.
    pub fn natural(&self, x: f64, z: f64) -> f64 {
        if self.grid_n == 0 {
            return 0.0;
        }
        let stride = self.grid_n + 1;
        let cell = self.size / self.grid_n as f64;
        let max = self.grid_n as f64 - 0.001;
        let fc = ((x + self.size / 2.0) / cell).clamp(0.0, max);
        let fr = ((z + self.size / 2.0) / cell).clamp(0.0, max);
        let (c, r) = (fc as usize, fr as usize);
        let i = r * stride + c;
        let h = |k: usize| self.hm[k] as f64;
        lerpf(lerpf(h(i), h(i + 1), fc - c as f64), lerpf(h(i + stride), h(i + stride + 1), fc - c as f64), fr - r as f64)
    }
}

pub struct Ground {
    pub terrain: Terrain,
    pub roads: Roads,
    patch_h: Vec<f32>,
    junctions: Vec<[f32; 3]>,
    /// Index of the spline segment (node i to i+1 of its chain) each road sample lies on.
    pub seg: Vec<i32>,
    jcell: f64,
    jbuckets: HashMap<i64, Vec<usize>>,
}

fn key(gx: i64, gz: i64) -> i64 {
    gx * 100003 + gz
}

fn cellf(v: f64, size: f64) -> i64 {
    (v / size).floor() as i64
}

fn tangent(road: &Chain, i: usize) -> [f32; 2] {
    let n = &road[i];
    let a = &road[i.saturating_sub(1)];
    let b = &road[(i + 1).min(road.len() - 1)];
    let m = match n.m {
        Some(m) => m,
        None => [((b.x - a.x) / 2.0) as f32, ((b.z - a.z) / 2.0) as f32],
    };
    let t = n.tension as f32;
    [m[0] * t, m[1] * t]
}

fn node_dist(cs: &[&Chain], a: (usize, usize), b: (usize, usize)) -> f64 {
    let (na, nb) = (&cs[a.0][a.1], &cs[b.0][b.1]);
    v2len(na.x - nb.x, na.z - nb.z)
}

fn find_junctions(cs: &[&Chain]) -> Vec<[f32; 3]> {
    let mut ends = Vec::new();
    for (ci, c) in cs.iter().enumerate() {
        ends.push((ci, 0));
        ends.push((ci, c.len() - 1));
    }
    let mut lab: Vec<usize> = (0..ends.len()).collect();
    for a in 0..ends.len() {
        for b in a + 1..ends.len() {
            if lab[a] != lab[b] && node_dist(cs, ends[a], ends[b]) <= JUNCTION_TOL {
                let (old, la) = (lab[b], lab[a]);
                for l in lab.iter_mut() {
                    if *l == old {
                        *l = la;
                    }
                }
            }
        }
    }
    let mut order: Vec<usize> = Vec::new();
    let mut members: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for a in 0..ends.len() {
        if !members.contains_key(&lab[a]) {
            order.push(lab[a]);
        }
        let m = members.entry(lab[a]).or_default();
        let mut add = |r: (usize, usize)| {
            if !m.contains(&r) {
                m.push(r);
            }
        };
        add(ends[a]);
        for (ci, c) in cs.iter().enumerate() {
            if ci == ends[a].0 {
                continue;
            }
            for ni in 0..c.len() {
                if node_dist(cs, ends[a], (ci, ni)) <= JUNCTION_TOL {
                    add((ci, ni));
                }
            }
        }
    }
    let mut out = Vec::new();
    for l in order {
        let m = &members[&l];
        if m.len() < 2 {
            continue;
        }
        let (mut sx, mut sz, mut wj) = (0f32, 0f32, 0f64);
        for &(c, n) in m {
            let nd = &cs[c][n];
            sx += nd.x as f32;
            sz += nd.z as f32;
            wj = wj.max(nd.w);
        }
        out.push([sx / m.len() as f32, sz / m.len() as f32, wj as f32]);
    }
    out
}

struct Samples {
    sx: Vec<f32>,
    sz: Vec<f32>,
    sw: Vec<f32>,
    sh: Vec<f32>,
    sa: Vec<f32>,
    sc: Vec<i32>,
    st: Vec<f32>,
    seg: Vec<i32>,
}

impl Samples {
    fn flatten_bends(&mut self, first: usize) {
        let n = self.sh.len() - first;
        if n < 3 {
            return;
        }
        let (sx, sz, sa) = (&self.sx, &self.sz, &self.sa);
        let mut keep = vec![0f32; n];
        for i in 0..n {
            let lo = i.saturating_sub(BEND_SPAN);
            let hi = (i + BEND_SPAN).min(n - 1);
            let half = (sa[first + hi] as f64 - sa[first + lo] as f64) / 2.0;
            keep[i] = 1.0;
            if lo == i || hi == i || half <= 0.0 {
                continue;
            }
            let c = first + i;
            let d1 = [(sx[c] as f64 - sx[first + lo] as f64) as f32, (sz[c] as f64 - sz[first + lo] as f64) as f32];
            let d2 = [(sx[first + hi] as f64 - sx[c] as f64) as f32, (sz[first + hi] as f64 - sz[c] as f64) as f32];
            let angle = (d1[0] * d2[1] - d1[1] * d2[0]).atan2(d1[0] * d2[0] + d1[1] * d2[1]);
            let bend = (angle as f64).abs() / half;
            keep[i] = lerpf(1.0, BEND_GRADE_KEEP, smoothstep(1.0 / BEND_START_RADIUS, 1.0 / BEND_FLAT_RADIUS, bend)) as f32;
        }
        let mut grade = vec![0f32; n - 1];
        for i in 0..n - 1 {
            grade[i] = (self.sh[first + i + 1] as f64 - self.sh[first + i] as f64) as f32;
        }
        let mut out = grade.clone();
        for i in 0..n - 1 {
            let k = (keep[i] as f64 + keep[i + 1] as f64) / 2.0;
            if k >= 1.0 {
                continue;
            }
            let mid = (sa[first + i] as f64 + sa[first + i + 1] as f64) / 2.0;
            let mut lo = i;
            while lo > 0 && mid - (sa[first + lo] as f64) < BEND_SPREAD {
                lo -= 1;
            }
            let mut hi = i;
            while hi < n - 2 && (sa[first + hi + 1] as f64) - mid < BEND_SPREAD {
                hi += 1;
            }
            let mut weights: Vec<(usize, f64)> = Vec::new();
            let mut total = 0.0;
            for j in lo..=hi {
                let d = ((sa[first + j] as f64 + sa[first + j + 1] as f64) / 2.0 - mid).abs();
                if d >= BEND_SPREAD {
                    continue;
                }
                let w = (keep[j] as f64 + keep[j + 1] as f64) / 2.0 * (1.0 - d / BEND_SPREAD);
                weights.push((j, w));
                total += w;
            }
            if total < 1.0 {
                continue;
            }
            let removed = grade[i] as f64 * (1.0 - k);
            out[i] = (out[i] as f64 - removed) as f32;
            for (j, w) in weights {
                out[j] = (out[j] as f64 + removed * w / total) as f32;
            }
        }
        for i in 0..n - 1 {
            self.sh[first + i + 1] = (self.sh[first + i] as f64 + out[i] as f64) as f32;
        }
    }
}

impl Ground {
    /// Each gravel patch's level.
    pub fn patch_heights(&self) -> &[f32] {
        &self.patch_h
    }

    /// Where roads meet: (x, z, half-width).
    pub fn junctions(&self) -> &[[f32; 3]] {
        &self.junctions
    }

    fn near_junctions(&self, x: f64, z: f64) -> Vec<usize> {
        let (gx, gz) = (cellf(x, self.jcell), cellf(z, self.jcell));
        let mut out = Vec::new();
        for dx in -1..=1 {
            for dz in -1..=1 {
                if let Some(l) = self.jbuckets.get(&key(gx + dx, gz + dz)) {
                    out.extend(l);
                }
            }
        }
        out.sort();
        out
    }

    /// LevelData.junction_at: (weight, junction half-width).
    pub fn junction_at(&self, x: f64, z: f64) -> (f32, f32) {
        let mut best = (0f32, 0f32);
        for ji in self.near_junctions(x, z) {
            let jn = self.junctions[ji];
            let jz = jn[2] as f64;
            let w = 1.0 - smoothstep(1.5 * jz, 3.0 * jz, v2len(x - jn[0] as f64, z - jn[1] as f64));
            if w > best.0 as f64 {
                best = (w as f32, jn[2]);
            }
        }
        best
    }

    /// LevelData.road_frame with its junctions.
    pub fn road_frame(&self, x: f64, z: f64) -> [f32; 4] {
        let mut f = self.roads.road_frame(x, z);
        let jn = self.junction_at(x, z);
        if f[0] != f32::INFINITY {
            f[1] = lerpf(f[1] as f64, jn.1 as f64, jn.0 as f64) as f32;
        }
        f[3] = jn.0;
        f
    }

    pub fn ground(&self, x: f64, z: f64) -> f64 {
        self.ground_near(x, z).0
    }

    /// The ground height, and `Roads::nearest` at the same point.
    pub fn ground_near(&self, x: f64, z: f64) -> (f64, [f32; 4]) {
        let mut h = self.terrain.natural(x, z);
        let near = self.roads.nearest(x, z);
        if near[0] != f32::INFINITY {
            let (ny, nz) = (near[1] as f64, near[2] as f64);
            h = ny - 0.05 + (h - ny + 0.05) * smoothstep(nz + *FLAT_MARGIN, nz + *FLAT_MARGIN + FALLOFF, near[0] as f64);
        }
        let p = self.roads.patch_at(x, z);
        if (p[0] as f64) < *FLAT_MARGIN + PATCH_FALLOFF && (p[1] as usize) < self.patch_h.len() {
            let top = self.patch_h[p[1] as usize] as f64 - 0.05;
            h = top + (h - top) * smoothstep(*FLAT_MARGIN, *FLAT_MARGIN + PATCH_FALLOFF, p[0] as f64);
        }
        (h, near)
    }

    /// LevelData._build_road: each chain's Hermite spline, smoothed level, bend flattening, junction and patch levelling.
    pub fn build(terrain: Terrain, all: &[Chain], mut patches: Vec<Vec<[f32; 2]>>, yards: Vec<Vec<[f32; 2]>>) -> Ground {
        let cs: Vec<&Chain> = all.iter().filter(|c| c.len() >= 2).collect();
        let junctions = find_junctions(&cs);
        let mut s = Samples { sx: vec![], sz: vec![], sw: vec![], sh: vec![], sa: vec![], sc: vec![], st: vec![], seg: vec![] };
        for (ci, road) in cs.iter().enumerate() {
            let first = s.sx.len();
            for i in 0..road.len() - 1 {
                let (p1, p2) = (&road[i], &road[i + 1]);
                let (m1, m2) = (tangent(road, i), tangent(road, i + 1));
                let n = ((v2len(p2.x - p1.x, p2.z - p1.z) / 2.0).ceil() as i64).max(2);
                for j in (if i > 0 { 1 } else { 0 })..=n {
                    let t = j as f64 / n as f64;
                    let t2 = t * t;
                    let t3 = t2 * t;
                    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                    let h10 = t3 - 2.0 * t2 + t;
                    let h01 = -2.0 * t3 + 3.0 * t2;
                    let h11 = t3 - t2;
                    let x = h00 * p1.x + h10 * m1[0] as f64 + h01 * p2.x + h11 * m2[0] as f64;
                    let z = h00 * p1.z + h10 * m1[1] as f64 + h01 * p2.z + h11 * m2[1] as f64;
                    let a = if s.sx.len() == first {
                        0.0
                    } else {
                        *s.sa.last().unwrap() as f64 + v2len(x - *s.sx.last().unwrap() as f64, z - *s.sz.last().unwrap() as f64)
                    };
                    s.sa.push(a as f32);
                    s.sx.push(x as f32);
                    s.sz.push(z as f32);
                    s.sw.push(lerpf(p1.w, p2.w, t) as f32);
                    s.st.push(lerpf(p1.tarmac as i32 as f64, p2.tarmac as i32 as f64, t) as f32);
                    s.sh.push(terrain.natural(x, z) as f32);
                    s.sc.push(ci as i32);
                    s.seg.push(i as i32);
                }
            }
            for _ in 0..3 {
                let hs = s.sh.clone();
                for i in first..hs.len() {
                    let lo = first.max(i.saturating_sub(12));
                    let hi = (hs.len() - 1).min(i + 12);
                    let mut sum = 0.0;
                    for h in &hs[lo..=hi] {
                        sum += *h as f64;
                    }
                    s.sh[i] = (sum / (hi - lo + 1) as f64) as f32;
                }
            }
            s.flatten_bends(first);
        }
        let jcell = junctions.iter().fold(JUNCTION_BLEND, |c, j| c.max(3.0 * j[2] as f64));
        let mut jbuckets: HashMap<i64, Vec<usize>> = HashMap::new();
        for (ji, j) in junctions.iter().enumerate() {
            jbuckets.entry(key(cellf(j[0] as f64, jcell), cellf(j[1] as f64, jcell))).or_default().push(ji);
        }
        let mut g = Ground { terrain, roads: Roads::default(), patch_h: vec![], junctions, seg: vec![], jcell, jbuckets };
        let level_at = g.junction_levels(&s);
        for i in 0..s.sx.len() {
            let (mut best, mut best_d) = (None, JUNCTION_BLEND);
            for ji in g.near_junctions(s.sx[i] as f64, s.sz[i] as f64) {
                let d = v2len(s.sx[i] as f64 - g.junctions[ji][0] as f64, s.sz[i] as f64 - g.junctions[ji][1] as f64);
                if d < best_d {
                    best_d = d;
                    best = Some(ji);
                }
            }
            if let Some(b) = best {
                s.sh[i] = lerpf(level_at[b], s.sh[i] as f64, smoothstep(0.0, JUNCTION_BLEND, best_d)) as f32;
            }
        }
        g.level_patches(&mut s, &patches);
        g.ease_yard_ends(&mut s, &yards);
        patches.extend(yards);
        g.seg = std::mem::take(&mut s.seg);
        g.roads = Roads::new(s.sx, s.sz, s.sw, s.sh, s.sa, s.sc, s.st, patches);
        g
    }

    fn junction_levels(&self, s: &Samples) -> Vec<f64> {
        let mut closest: Vec<Vec<(i32, f32, f32)>> = vec![Vec::new(); self.junctions.len()];
        for i in 0..s.sx.len() {
            for ji in self.near_junctions(s.sx[i] as f64, s.sz[i] as f64) {
                let jn = self.junctions[ji];
                let d = v2len(s.sx[i] as f64 - jn[0] as f64, s.sz[i] as f64 - jn[1] as f64);
                if d < 3.0 {
                    match closest[ji].iter_mut().find(|e| e.0 == s.sc[i]) {
                        Some(e) => {
                            if d < e.1 as f64 {
                                *e = (s.sc[i], d as f32, s.sh[i]);
                            }
                        }
                        None => closest[ji].push((s.sc[i], d as f32, s.sh[i])),
                    }
                }
            }
        }
        (0..self.junctions.len())
            .map(|ji| {
                if closest[ji].is_empty() {
                    self.terrain.natural(self.junctions[ji][0] as f64, self.junctions[ji][1] as f64)
                } else {
                    closest[ji].iter().map(|e| e.2 as f64).sum::<f64>() / closest[ji].len() as f64
                }
            })
            .collect()
    }

    fn junction_links(&self, s: &Samples) -> HashMap<usize, Vec<(usize, f64)>> {
        let mut closest: Vec<Vec<(i32, f32, usize)>> = vec![Vec::new(); self.junctions.len()];
        for i in 0..s.sx.len() {
            for ji in self.near_junctions(s.sx[i] as f64, s.sz[i] as f64) {
                let jn = self.junctions[ji];
                let d = v2len(s.sx[i] as f64 - jn[0] as f64, s.sz[i] as f64 - jn[1] as f64);
                if d < 3.0 {
                    match closest[ji].iter_mut().find(|e| e.0 == s.sc[i]) {
                        Some(e) => {
                            if d < e.1 as f64 {
                                *e = (s.sc[i], d as f32, i);
                            }
                        }
                        None => closest[ji].push((s.sc[i], d as f32, i)),
                    }
                }
            }
        }
        let mut links: HashMap<usize, Vec<(usize, f64)>> = HashMap::new();
        for m in &closest {
            for a in m {
                for b in m {
                    if a.2 != b.2 {
                        let d = v2len(s.sx[a.2] as f64 - s.sx[b.2] as f64, s.sz[a.2] as f64 - s.sz[b.2] as f64);
                        links.entry(a.2).or_default().push((b.2, d));
                    }
                }
            }
        }
        links
    }

    fn network_distances(s: &Samples, sources: &[usize], reach: f64, links: &HashMap<usize, Vec<(usize, f64)>>) -> HashMap<usize, f64> {
        let mut dist: HashMap<usize, f64> = HashMap::new();
        let mut open: Vec<usize> = Vec::new();
        for &i in sources {
            dist.insert(i, 0.0);
            open.push(i);
        }
        while !open.is_empty() {
            let mut k = 0;
            for q in 1..open.len() {
                if dist[&open[q]] < dist[&open[k]] {
                    k = q;
                }
            }
            let i = open.remove(k);
            let mut next: Vec<(usize, f64)> = links.get(&i).cloned().unwrap_or_default();
            if i > 0 && s.sc[i - 1] == s.sc[i] {
                next.push((i - 1, s.sa[i] as f64 - s.sa[i - 1] as f64));
            }
            if i + 1 < s.sx.len() && s.sc[i + 1] == s.sc[i] {
                next.push((i + 1, s.sa[i + 1] as f64 - s.sa[i] as f64));
            }
            for (e, len) in next {
                let nd = dist[&i] + len;
                if nd < reach && nd < dist.get(&e).copied().unwrap_or(f64::INFINITY) {
                    if !dist.contains_key(&e) {
                        open.push(e);
                    }
                    dist.insert(e, nd);
                }
            }
        }
        dist
    }

    /// A road that ends inside a gravel yard comes down to the terrain's own height there over `YARD_EASE_SLOPE` of climb, since the ground past the road's end keeps its natural height and would otherwise stop at a ledge.
    fn ease_yard_ends(&self, s: &mut Samples, yards: &[Vec<[f32; 2]>]) {
        let n = s.sx.len();
        let mut start = 0;
        while start < n {
            let mut end = start;
            while end + 1 < n && s.sc[end + 1] == s.sc[start] {
                end += 1;
            }
            for (at, step) in [(start, 1i64), (end, -1i64)] {
                let (x, z) = (s.sx[at] as f64, s.sz[at] as f64);
                if !yards.iter().any(|y| polygon_distance(y, x, z) <= 3.0) {
                    continue;
                }
                let diff = s.sh[at] as f64 - self.terrain.natural(x, z);
                let blend = (diff.abs() / YARD_EASE_SLOPE).clamp(20.0, 80.0);
                let mut i = at as i64;
                while i >= start as i64 && i <= end as i64 {
                    let d = (s.sa[i as usize] as f64 - s.sa[at] as f64).abs();
                    if d >= blend {
                        break;
                    }
                    s.sh[i as usize] = (s.sh[i as usize] as f64 - diff * (1.0 - smoothstep(0.0, blend, d))) as f32;
                    i += step;
                }
            }
            start = end + 1;
        }
    }

    /// LevelData._level_patches: each patch's level, and the roads easing onto it.
    fn level_patches(&mut self, s: &mut Samples, patches: &[Vec<[f32; 2]>]) {
        let boxes: Vec<[f64; 4]> = patches
            .iter()
            .map(|p| {
                let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
                for q in p {
                    b = [b[0].min(q[0] as f64), b[1].min(q[1] as f64), b[2].max(q[0] as f64), b[3].max(q[1] as f64)];
                }
                b
            })
            .collect();
        let np = patches.len();
        let mut inside: Vec<Vec<usize>> = vec![Vec::new(); np];
        for i in 0..s.sx.len() {
            let (x, z) = (s.sx[i] as f64, s.sz[i] as f64);
            for pi in 0..np {
                let b = boxes[pi];
                if x >= b[0] - PATCH_CELL && x <= b[2] + PATCH_CELL && z >= b[1] - PATCH_CELL && z <= b[3] + PATCH_CELL && polygon_distance(&patches[pi], x, z) <= 0.0 {
                    inside[pi].push(i);
                }
            }
        }
        let mut in_patch = vec![-1i32; s.sx.len()];
        let mut patch_h = vec![0f32; np];
        for pi in 0..np {
            for &i in &inside[pi] {
                if in_patch[i] < 0 {
                    in_patch[i] = pi as i32;
                }
            }
            let mut sum = 0.0;
            if inside[pi].is_empty() {
                for q in &patches[pi] {
                    sum += self.terrain.natural(q[0] as f64, q[1] as f64);
                }
                patch_h[pi] = (sum / patches[pi].len() as f64) as f32;
            } else {
                for &i in &inside[pi] {
                    sum += s.sh[i] as f64;
                }
                patch_h[pi] = (sum / inside[pi].len() as f64) as f32;
            }
        }
        let (mut last_p, mut last_i) = (-1i32, 0usize);
        for i in 0..s.sx.len() {
            if i > 0 && s.sc[i] != s.sc[i - 1] {
                last_p = -1;
            }
            let pi = in_patch[i];
            if pi < 0 {
                continue;
            }
            if last_p >= 0 && pi != last_p {
                let diff = patch_h[pi as usize] as f64 - patch_h[last_p as usize] as f64;
                let excess = diff.abs() - (s.sh[i] as f64 - s.sh[last_i] as f64).abs();
                if excess > 0.0 {
                    let sg = if diff > 0.0 { 1.0 } else if diff < 0.0 { -1.0 } else { 0.0 };
                    patch_h[pi as usize] = (patch_h[pi as usize] as f64 - sg * excess / 2.0) as f32;
                    patch_h[last_p as usize] = (patch_h[last_p as usize] as f64 + sg * excess / 2.0) as f32;
                }
            }
            last_p = pi;
            last_i = i;
        }
        let links = self.junction_links(s);
        let n = s.sx.len();
        let mut pull = vec![0f32; n];
        let mut weighed = vec![0f32; n];
        let mut weights = vec![0f32; n];
        let mut exact = vec![-1i32; n];
        for pi in 0..np {
            if inside[pi].is_empty() {
                continue;
            }
            let mut climb = 0.0f64;
            for &i in &inside[pi] {
                climb = climb.max((s.sh[i] as f64 - patch_h[pi] as f64).abs());
            }
            let blend = (1.5 * climb / PATCH_RAMP).clamp(JUNCTION_BLEND, PATCH_BLEND_MAX);
            let dist = Self::network_distances(s, &inside[pi], blend, &links);
            for (&i, &d) in &dist {
                if d <= 0.0 {
                    if exact[i] < 0 {
                        exact[i] = pi as i32;
                    }
                } else {
                    let w = 1.0 - smoothstep(0.0, blend, d);
                    pull[i] = (pull[i] as f64).max(w) as f32;
                    weighed[i] = (weighed[i] as f64 + w / (d * d) * patch_h[pi] as f64) as f32;
                    weights[i] = (weights[i] as f64 + w / (d * d)) as f32;
                }
            }
        }
        for i in 0..n {
            if exact[i] >= 0 {
                s.sh[i] = patch_h[exact[i] as usize];
            } else if pull[i] > 0.0 {
                s.sh[i] = lerpf(weighed[i] as f64 / weights[i] as f64, s.sh[i] as f64, 1.0 - pull[i] as f64) as f32;
            }
        }
        self.patch_h = patch_h;
    }
}
