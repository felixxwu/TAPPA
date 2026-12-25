//! The level's ground and roads as the bake reads them: road curves, junctions, gravel patches and ground height.

use level::{len2, lerpf, polygon_distance, smoothstep, Roads};
use serde_json::Value;
use std::collections::HashMap;

pub const FALLOFF: f64 = 1.0;
const JUNCTION_TOL: f64 = 0.75;
const JUNCTION_REACH: f64 = 3.0;
const JUNCTION_BLEND: f64 = 40.0;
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
pub use level::key::{FLAT_MARGIN, MAX_BEND_DEG};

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

fn node(v: &Value) -> Option<Node> {
    let m = v["m"].as_object().map(|m| [m["x"].as_f64().unwrap_or(0.0) as f32, m["z"].as_f64().unwrap_or(0.0) as f32]);
    Some(Node {
        x: v["x"].as_f64()?,
        z: v["z"].as_f64()?,
        w: v["w"].as_f64().unwrap_or(0.0),
        m,
        tension: v["tension"].as_f64().unwrap_or(1.0),
        tarmac: truthy(&v["tarmac"]),
    })
}

pub fn chains(d: &Value) -> Vec<Chain> {
    let list = if let Some(r) = d["roads"].as_array() {
        r.clone()
    } else if d["road"].is_array() {
        vec![d["road"].clone()]
    } else {
        Vec::new()
    };
    list.iter().map(|c| c.as_array().map_or_else(Vec::new, |a| a.iter().filter_map(node).collect())).collect()
}

pub fn parse_patches(d: &Value) -> Vec<Vec<[f32; 2]>> {
    polygons(&d["gravelPatches"])
}

pub fn parse_yards(d: &Value) -> Vec<Vec<[f32; 2]>> {
    polygons(&d["gravelYards"])
}

fn polygons(v: &Value) -> Vec<Vec<[f32; 2]>> {
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .filter_map(|p| p.as_array())
        .filter(|p| p.len() >= 3)
        .filter_map(|p| p.iter().map(|q| Some([q["x"].as_f64()? as f32, q["z"].as_f64()? as f32])).collect::<Option<Vec<_>>>())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_patch_with_a_vertex_missing_a_coordinate_is_dropped() {
        let d = json!({"gravelPatches": [
            [{"x": 0.0, "z": 0.0}, {"x": 4.0, "z": 0.0}, {"x": 4.0}],
            [{"x": 0.0, "z": 0.0}, {"x": 4.0, "z": 0.0}, {"x": 4.0, "z": 4.0}]
        ]});
        let patches = parse_patches(&d);
        assert_eq!(patches.len(), 1);
        assert_eq!(patches[0], vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]);
    }

    #[test]
    fn a_road_node_placed_twice_on_one_spot_still_builds_a_road_with_heights() {
        let at = |x: f64| json!({"x": x, "z": 0.0, "w": 3.0});
        for nodes in [vec![at(-20.0), at(0.0), at(0.0), at(20.0)], vec![at(5.0), at(5.0)]] {
            let g = Ground::build(Terrain::new(100.0, vec![2.0; 121]), &chains(&json!({"roads": [nodes]})), vec![], vec![]);
            let r = &g.roads;
            assert!(!r.sh.is_empty() && r.sh.iter().all(|h| (h - 2.0).abs() < 1e-3), "{:?}", r.sh);
            assert!(r.sa.windows(2).all(|w| w[1] > w[0]), "{:?}", r.sa);
            assert_eq!(g.seg.len(), r.sx.len());
            assert!(g.ground(5.0, 0.0).is_finite());
        }
    }

    #[test]
    fn a_road_that_ends_on_an_earlier_part_of_itself_meets_it_level() {
        let at = |x: f64, z: f64| json!({"x": x, "z": z, "w": 3.0});
        let slope: Vec<f32> = (0..121).map(|i| (i / 11) as f32 * 4.0).collect();
        let stem_and_loop = vec![at(-150.0, 0.0), at(-80.0, 0.0), at(0.0, 0.0), at(60.0, 50.0), at(0.0, 110.0), at(-60.0, 60.0), at(0.0, 0.0)];
        let reversed: Vec<_> = stem_and_loop.iter().rev().cloned().collect();
        for nodes in [stem_and_loop, reversed] {
            let g = Ground::build(Terrain::new(400.0, slope.clone()), &chains(&json!({"roads": [nodes]})), vec![], vec![]);
            let r = &g.roads;
            let here: Vec<f32> = (0..r.sx.len()).filter(|&i| v2len(r.sx[i] as f64, r.sz[i] as f64) < 0.01).map(|i| r.sh[i]).collect();
            assert_eq!(here.len(), 2, "the road passes the meeting point twice");
            assert!((here[0] - here[1]).abs() < 0.01, "{here:?}");
            assert_eq!(g.junctions().len(), 1);
            let worst = (1..r.sh.len() - 1).map(|i| pitch_delta(&r.sh, &r.sa, i).abs().to_degrees()).fold(0.0, f64::max);
            assert!(worst <= *MAX_BEND_DEG + 0.01, "bend {worst}");
        }
    }

    #[test]
    fn a_road_easing_down_to_a_yard_keeps_a_nearby_junction_level() {
        let at = |x: f64, z: f64| json!({"x": x, "z": z, "w": 3.0});
        let slope: Vec<f32> = (0..121).map(|i| (i % 11) as f32 * 8.0).collect();
        let roads = json!({"roads": [[at(0.0, -100.0), at(0.0, 0.0), at(0.0, 100.0)], [at(-30.0, 0.0), at(0.0, 0.0)]]});
        let yard = vec![[-35.0, -5.0], [-25.0, -5.0], [-25.0, 5.0], [-35.0, 5.0]];
        let g = Ground::build(Terrain::new(400.0, slope), &chains(&roads), vec![], vec![yard]);
        let r = &g.roads;
        let heights_at = |x: f64| -> Vec<f32> { (0..r.sx.len()).filter(|&i| v2len(r.sx[i] as f64 - x, r.sz[i] as f64) < 0.01).map(|i| r.sh[i]).collect() };
        let here = heights_at(0.0);
        assert_eq!(here.len(), 2, "both roads reach the junction");
        assert!((here[0] - here[1]).abs() < 0.01, "{here:?}");
        let end = heights_at(-30.0)[0] as f64;
        assert!((end - g.terrain.natural(-30.0, 0.0)).abs() < 0.01, "the road still comes down to the yard: {end}");
    }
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

fn returns_to_end(cs: &[&Chain], end: (usize, usize)) -> Vec<usize> {
    let mut nodes: Vec<usize> = (0..cs[end.0].len()).collect();
    if end.1 != 0 {
        nodes.reverse();
    }
    let near = |n: &usize| node_dist(cs, end, (end.0, *n)) <= JUNCTION_TOL;
    nodes.into_iter().skip_while(near).filter(near).collect()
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
        for ni in returns_to_end(cs, ends[a]) {
            add((ends[a].0, ni));
        }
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

#[derive(Clone)]
struct Visit {
    chain: i32,
    sample: usize,
    dist: f64,
    last: usize,
    passes_through: bool,
}

struct JunctionBlend {
    level: f64,
    visits: Vec<Visit>,
}

impl JunctionBlend {
    fn takes_level_from(&self, chain: i32) -> bool {
        let mut through = self.visits.iter().filter(|v| v.passes_through);
        through.next().is_some_and(|v| v.chain == chain) && through.next().is_none()
    }
}

fn pitch_delta(sh: &[f32], sa: &[f32], i: usize) -> f64 {
    let d1 = (sa[i] - sa[i - 1]) as f64;
    let d2 = (sa[i + 1] - sa[i]) as f64;
    let a = ((sh[i] - sh[i - 1]) as f64 / d1).atan();
    let b = ((sh[i + 1] - sh[i]) as f64 / d2).atan();
    b - a
}

fn limit_bends(sh: &mut [f32], first: usize, end: usize, sa: &[f32], pinned: &[bool], max_deg: f64) {
    let len = end - first;
    if len < 3 {
        return;
    }
    let target = (max_deg - 0.05).max(0.0).to_radians();
    let mut pins: Vec<(usize, f64)> = (0..len).filter(|&k| pinned[first + k]).map(|k| (k, sh[first + k] as f64)).collect();
    if pins.first().map_or(true, |p| p.0 != 0) {
        pins.insert(0, (0, sh[first] as f64));
    }
    if pins.last().map_or(true, |p| p.0 != len - 1) {
        pins.push((len - 1, sh[first + len - 1] as f64));
    }
    let seg_d = |k: usize| (sa[first + k + 1] - sa[first + k]) as f64;
    let fixed = |k: usize| pinned[first + k] && pinned[first + k + 1];
    let mut pitch = vec![0f64; len - 1];
    let mut shifted = vec![0f64; len - 1];
    let mut h = vec![0f64; len];
    for _ in 0..2000 {
        for k in 0..len - 1 {
            pitch[k] = ((sh[first + k + 1] as f64 - sh[first + k] as f64) / seg_d(k)).atan();
        }
        for _ in 0..6 {
            for k in 1..len - 1 {
                if !fixed(k) {
                    pitch[k] = pitch[k].clamp(pitch[k - 1] - target, pitch[k - 1] + target);
                }
            }
            for k in (0..len - 2).rev() {
                if !fixed(k) {
                    pitch[k] = pitch[k].clamp(pitch[k + 1] - target, pitch[k + 1] + target);
                }
            }
        }
        shifted.copy_from_slice(&pitch);
        for w in pins.windows(2) {
            let (a, b) = (w[0].0, w[1].0);
            if b <= a {
                continue;
            }
            let want = w[1].1 - w[0].1;
            let (pmin, pmax) = (a..b).filter(|&k| !fixed(k)).fold((f64::INFINITY, f64::NEG_INFINITY), |(mn, mx), k| (mn.min(pitch[k]), mx.max(pitch[k])));
            if !pmin.is_finite() {
                continue;
            }
            let sum = |c: f64| -> f64 { (a..b).map(|k| (pitch[k] + c).tan() * seg_d(k)).sum() };
            let half = std::f64::consts::FRAC_PI_2;
            let mut lo = -half - pmin + 1e-4;
            let mut hi = half - pmax - 1e-4;
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if sum(mid) < want {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let c = 0.5 * (lo + hi);
            for k in a..b {
                if !fixed(k) {
                    shifted[k] = pitch[k] + c;
                }
            }
        }
        h[0] = pins[0].1;
        for k in 0..len - 1 {
            h[k + 1] = h[k] + shifted[k].tan() * seg_d(k);
        }
        for k in 0..len {
            if !pinned[first + k] {
                sh[first + k] = h[k] as f32;
            }
        }
        let mut worst = 0f64;
        for k in first + 1..end - 1 {
            worst = worst.max((pitch_delta(sh, sa, k).abs() - target).max(0.0));
        }
        if worst < 1e-5 {
            break;
        }
    }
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
    pub fn patch_heights(&self) -> &[f32] {
        &self.patch_h
    }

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

    pub fn road_frame(&self, x: f64, z: f64) -> level::RoadFrame {
        let mut f = self.roads.road_frame(x, z);
        let (weight, half_width) = self.junction_at(x, z);
        if f.across_m.is_some() {
            f.half_width_m = lerpf(f.half_width_m as f64, half_width as f64, weight as f64) as f32;
        }
        f.junction = weight;
        f
    }

    pub fn ground(&self, x: f64, z: f64) -> f64 {
        self.ground_near(x, z).0
    }

    pub fn ground_near(&self, x: f64, z: f64) -> (f64, Option<level::RoadPoint>) {
        let mut h = self.terrain.natural(x, z);
        let near = self.roads.nearest(x, z);
        if let Some(n) = near {
            let (ny, nz) = (n.height_m as f64, n.half_width_m as f64);
            h = ny - 0.05 + (h - ny + 0.05) * smoothstep(nz + *FLAT_MARGIN, nz + *FLAT_MARGIN + FALLOFF, n.dist_m as f64);
        }
        if let Some(p) = self.roads.patch_at(x, z).filter(|p| (p.signed_dist_m as f64) < *FLAT_MARGIN + PATCH_FALLOFF && p.index < self.patch_h.len()) {
            let top = self.patch_h[p.index] as f64 - 0.05;
            h = top + (h - top) * smoothstep(*FLAT_MARGIN, *FLAT_MARGIN + PATCH_FALLOFF, p.signed_dist_m as f64);
        }
        (h, near)
    }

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
                    if s.sx.len() > first && a as f32 <= *s.sa.last().unwrap() {
                        continue;
                    }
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
        let blends = g.junction_levels(&s);
        for i in 0..s.sx.len() {
            let mut shares: Vec<(usize, f64)> = Vec::new();
            for ji in g.near_junctions(s.sx[i] as f64, s.sz[i] as f64) {
                let d = v2len(s.sx[i] as f64 - g.junctions[ji][0] as f64, s.sz[i] as f64 - g.junctions[ji][1] as f64);
                if d < JUNCTION_BLEND && !blends[ji].takes_level_from(s.sc[i]) {
                    shares.push((ji, 1.0 - smoothstep(0.0, JUNCTION_BLEND, d)));
                }
            }
            if shares.is_empty() {
                continue;
            }
            let own: f64 = shares.iter().map(|&(_, w)| 1.0 - w).product();
            let (mut level, mut total) = (0.0, 0.0);
            for (a, &(ja, wa)) in shares.iter().enumerate() {
                let mut share = wa;
                for (b, &(_, wb)) in shares.iter().enumerate() {
                    if a != b {
                        share *= 1.0 - wb;
                    }
                }
                level += share * blends[ja].level;
                total += share;
            }
            if total > 1e-12 {
                s.sh[i] = lerpf(level / total, s.sh[i] as f64, own) as f32;
            }
        }
        let mut pinned = vec![false; s.sx.len()];
        for b in &blends {
            for v in &b.visits {
                s.sh[v.sample] = b.level as f32;
                pinned[v.sample] = true;
            }
        }
        g.level_patches(&mut s, &patches, &mut pinned);
        g.ease_yard_ends(&mut s, &yards, &pinned);
        for i in 0..s.sx.len() {
            let (x, z) = (s.sx[i] as f64, s.sz[i] as f64);
            if yards.iter().any(|y| polygon_distance(y, x, z) <= 0.0) {
                pinned[i] = true;
            }
        }
        let mut first = 0;
        for i in 0..s.sx.len() {
            if i + 1 == s.sx.len() || s.sc[i + 1] != s.sc[i] {
                limit_bends(&mut s.sh, first, i + 1, &s.sa, &pinned, *MAX_BEND_DEG);
                first = i + 1;
            }
        }
        patches.extend(yards);
        g.seg = std::mem::take(&mut s.seg);
        g.roads = Roads::new(s.sx, s.sz, s.sw, s.sh, s.sa, s.sc, s.st, patches);
        g
    }

    fn junction_visits(&self, s: &Samples) -> Vec<Vec<Visit>> {
        let mut visits: Vec<Vec<Visit>> = vec![Vec::new(); self.junctions.len()];
        let mut ending: Vec<Vec<i32>> = vec![Vec::new(); self.junctions.len()];
        for i in 0..s.sx.len() {
            let is_end = i == 0 || i + 1 == s.sx.len() || s.sc[i - 1] != s.sc[i] || s.sc[i + 1] != s.sc[i];
            for ji in self.near_junctions(s.sx[i] as f64, s.sz[i] as f64) {
                let jn = self.junctions[ji];
                let dist = v2len(s.sx[i] as f64 - jn[0] as f64, s.sz[i] as f64 - jn[1] as f64);
                if dist >= JUNCTION_REACH {
                    continue;
                }
                if is_end {
                    ending[ji].push(s.sc[i]);
                }
                match visits[ji].last_mut().filter(|v| v.last + 1 == i && v.chain == s.sc[i]) {
                    Some(v) => {
                        if dist < v.dist {
                            (v.sample, v.dist) = (i, dist);
                        }
                        v.last = i;
                    }
                    None => visits[ji].push(Visit { chain: s.sc[i], sample: i, dist, last: i, passes_through: true }),
                }
            }
        }
        for (visits, ending) in visits.iter_mut().zip(&ending) {
            for v in visits {
                v.passes_through = !ending.contains(&v.chain);
            }
        }
        visits
    }

    fn junction_levels(&self, s: &Samples) -> Vec<JunctionBlend> {
        self.junction_visits(s)
            .into_iter()
            .zip(&self.junctions)
            .map(|(visits, jn)| {
                let any_through = visits.iter().any(|v| v.passes_through);
                let drivers: Vec<f64> = visits.iter().filter(|v| v.passes_through || !any_through).map(|v| s.sh[v.sample] as f64).collect();
                let level = if drivers.is_empty() {
                    self.terrain.natural(jn[0] as f64, jn[1] as f64)
                } else {
                    drivers.iter().sum::<f64>() / drivers.len() as f64
                };
                JunctionBlend { level, visits }
            })
            .collect()
    }

    fn junction_links(&self, s: &Samples) -> HashMap<usize, Vec<(usize, f64)>> {
        let mut links: HashMap<usize, Vec<(usize, f64)>> = HashMap::new();
        for m in &self.junction_visits(s) {
            for a in m.iter().map(|v| v.sample) {
                for b in m.iter().map(|v| v.sample) {
                    if a != b {
                        let d = v2len(s.sx[a] as f64 - s.sx[b] as f64, s.sz[a] as f64 - s.sz[b] as f64);
                        links.entry(a).or_default().push((b, d));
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

    fn ease_yard_ends(&self, s: &mut Samples, yards: &[Vec<[f32; 2]>], pinned: &[bool]) {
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
                let along = |i: usize| (s.sa[i] as f64 - s.sa[at] as f64).abs();
                let to_pinned = (start..=end).filter(|&i| pinned[i]).map(along).fold(f64::INFINITY, f64::min);
                let blend = (diff.abs() / YARD_EASE_SLOPE).clamp(20.0, 80.0).min(to_pinned);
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

    fn level_patches(&mut self, s: &mut Samples, patches: &[Vec<[f32; 2]>], pinned: &mut [bool]) {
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
            if in_patch[i] >= 0 {
                pinned[i] = true;
            }
            if exact[i] >= 0 {
                s.sh[i] = patch_h[exact[i] as usize];
            } else if pull[i] > 0.0 {
                s.sh[i] = lerpf(weighed[i] as f64 / weights[i] as f64, s.sh[i] as f64, 1.0 - pull[i] as f64) as f32;
            }
        }
        self.patch_h = patch_h;
    }
}
