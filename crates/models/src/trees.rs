//! The tree lab's procedural trees (recursive branches, leaf cards, snow), whose renders are the game's star-tree sheets.

use crate::Rng;
use serde_json::{json, Value};
use std::f64::consts::{PI, TAU};

pub const DATA: &str = include_str!("../data/tree_lab.json");

type V = [f64; 3];
const UP: V = [0.0, 1.0, 0.0];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, s: f64) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn norm(a: V) -> V {
    let l = len(a);
    mul(a, 1.0 / if l == 0.0 { 1.0 } else { l })
}
fn lerp(a: V, b: V, t: f64) -> V {
    add(a, mul(sub(b, a), t))
}
fn rotate(v: V, axis: V, angle: f64) -> V {
    let s = (angle / 2.0).sin();
    let (qx, qy, qz, qw) = (axis[0] * s, axis[1] * s, axis[2] * s, (angle / 2.0).cos());
    let [x, y, z] = v;
    let ix = qw * x + qy * z - qz * y;
    let iy = qw * y + qz * x - qx * z;
    let iz = qw * z + qx * y - qy * x;
    let iw = -qx * x - qy * y - qz * z;
    [
        ix * qw + iw * -qx + iy * -qz - iz * -qy,
        iy * qw + iw * -qy + iz * -qx - ix * -qz,
        iz * qw + iw * -qz + ix * -qy - iy * -qx,
    ]
}
fn push(out: &mut Vec<f32>, v: V) {
    out.extend(v.map(|c| c as f32));
}

#[derive(Default)]
pub struct Part {
    pub pos: Vec<f32>,
    pub nrm: Vec<f32>,
    pub uv: Vec<f32>,
    pub col: Vec<f32>,
    pub idx: Vec<u32>,
}

#[derive(Default)]
pub struct Tree {
    pub bark: Part,
    pub leaves: Part,
    pub snow: Part,
    pub branches: usize,
    pub leaf_count: usize,
    pub pad_count: usize,
}

impl Tree {
    fn points(&self) -> impl Iterator<Item = V> + '_ {
        [&self.bark, &self.leaves, &self.snow]
            .into_iter()
            .flat_map(|p| p.pos.chunks_exact(3))
            .map(|v| [v[0] as f64, v[1] as f64, v[2] as f64])
    }

    pub fn reach(&self) -> (f64, f64) {
        self.points().fold((0.1, 0.0), |(r, top): (f64, f64), v| (r.max(v[0].hypot(v[2])), top.max(v[1])))
    }

    pub fn size(&self) -> V {
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for v in self.points() {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        sub(hi, lo)
    }
}

struct Settings {
    values: Value,
}

impl Settings {
    fn new(state: &Value) -> Self {
        let data: Value = serde_json::from_str(DATA).expect("tree_lab.json parses");
        let mut values = data["extra"].clone();
        for p in data["params"].as_array().into_iter().flatten().filter(|p| p[4].is_number()) {
            values[p[0].as_str().unwrap_or("")] = p[4].clone();
        }
        for (k, v) in state.as_object().into_iter().flatten() {
            values[k] = v.clone();
        }
        Settings { values }
    }
    fn n(&self, k: &str) -> f64 {
        self.values[k].as_f64().unwrap_or(0.0)
    }
    fn s(&self, k: &str) -> &str {
        self.values[k].as_str().unwrap_or("")
    }
}

fn crown(shape: &str, t: f64) -> f64 {
    match shape {
        "conical" => 1.0 - 0.8 * t,
        "spherical" => 0.25 + 0.75 * (PI * t).sin(),
        "hemispherical" => 0.2 + 0.8 * (1.0 - t * t).sqrt(),
        "flame" if t < 0.7 => 0.2 + t / 0.7 * 0.8,
        "flame" => (1.0 - t) / 0.3,
        "inverse" => 0.4 + 0.6 * t,
        _ => 1.0,
    }
}

struct Branch {
    pts: Vec<V>,
    rad: Vec<f64>,
    tan: Vec<V>,
    nor: Vec<V>,
    level: i64,
}

struct Spot {
    p: V,
    t: V,
    n: V,
    r: f64,
}

impl Branch {
    fn at(&self, t: f64) -> Spot {
        let segs = self.pts.len() - 1;
        let f = t * segs as f64;
        let i = (f.floor() as usize).min(segs - 1);
        let u = f - i as f64;
        Spot { p: lerp(self.pts[i], self.pts[i + 1], u), t: norm(lerp(self.tan[i], self.tan[i + 1], u)), n: self.nor[i], r: self.rad[i] + (self.rad[i + 1] - self.rad[i]) * u }
    }
}

struct Grower<'a> {
    s: &'a Settings,
    rnd: Rng,
    branches: Vec<Branch>,
    twigs: Vec<usize>,
}

impl Grower<'_> {
    fn rs(&mut self) -> f64 {
        self.rnd.next() * 2.0 - 1.0
    }

    fn jitter(&mut self) -> V {
        let x = self.rs();
        let y = self.rs();
        let z = self.rs();
        [x, y, z]
    }

    fn grow(&mut self, origin: V, dir: V, length: f64, radius: f64, level: i64, normal: V) {
        if self.branches.len() > 30000 {
            return;
        }
        let s = self.s;
        let levels = s.n("levels") as i64;
        let segs = (s.n("segments") as i64 - level).max(2) as usize;
        let step = length / segs as f64;
        let mut n = norm(sub(normal, mul(dir, dot(normal, dir))));
        let tip = radius * s.n("taper");
        let radius_at = |t: f64| ((radius + (tip - radius) * t) * if level == 0 { 1.0 + s.n("flare") * (1.0 - t).powf(6.0) } else { 1.0 }).max(0.004);
        let mut b = Branch { pts: vec![origin], rad: vec![radius_at(0.0)], tan: vec![dir], nor: vec![n], level };
        let mut d = dir;
        for i in 1..=segs {
            let pull = if level == 0 { s.n("gravity") * 0.05 } else { s.n("gravity") * 0.25 * (level as f64 / (levels - 1).max(1) as f64) };
            let wobble = mul(self.jitter(), s.n("gnarl") * 0.35);
            d = norm(add(add(d, wobble), mul(UP, pull)));
            if level == 0 && d[1] < 0.3 {
                d[1] = 0.3;
                d = norm(d);
            }
            b.pts.push(add(b.pts[i - 1], mul(d, step)));
            n = norm(sub(n, mul(d, dot(n, d))));
            b.tan.push(d);
            b.nor.push(n);
            b.rad.push(radius_at(i as f64 / segs as f64));
        }
        let me = self.branches.len();
        self.branches.push(b);
        let last = level == levels - 1;
        if last || levels == 1 {
            self.twigs.push(me);
        }
        if last {
            return;
        }
        let (count, start) = if level == 0 { (s.n("trunkKids"), s.n("bare")) } else { (s.n("kids"), s.n("kidStart")) };
        let mut phase = self.rnd.next() * 360.0;
        for k in 0..count as usize {
            let t = start + (1.0 - start) * (k as f64 + 0.3 + self.rnd.next() * 0.4) / count;
            let f = self.branches[me].at(t);
            phase += s.n("spiral") + self.rs() * 10.0;
            let side = rotate(f.n, f.t, phase * PI / 180.0);
            let ang = (s.n(if level == 0 { "angle" } else { "subAngle" }) + self.rs() * s.n("angleJitter")) * PI / 180.0;
            let cd = norm(add(mul(f.t, ang.cos()), mul(side, ang.sin())));
            let reach = if level == 0 {
                length * s.n("lenRatio") * crown(s.s("shape"), (t - start) / (1.0 - start).max(1e-3))
            } else {
                length * s.n("lenRatio") * (1.0 - 0.5 * t)
            };
            let child = reach * (0.85 + self.rnd.next() * 0.3);
            self.grow(add(f.p, mul(cd, f.r * 0.5)), cd, child, (f.r * 0.95).min(f.r * s.n("radRatio")), level + 1, cross(f.t, side));
        }
    }
}

struct Leaf {
    p: V,
    dir: V,
    spin: f64,
    shade: f64,
}

struct Pad {
    p: V,
    yaw: f64,
    length: f64,
}

pub fn build(seed: u32, state: &Value, with_leaves: bool) -> Tree {
    let s = Settings::new(state);
    let mut g = Grower { s: &s, rnd: Rng::new(seed), branches: vec![], twigs: vec![] };
    let x = g.rs();
    let z = g.rs();
    g.grow([0.0; 3], norm(add(UP, mul([x, 0.0, z], 0.03))), s.n("height"), s.n("radius"), 0, [1.0, 0.0, 0.0]);

    let mut leaves = Vec::new();
    let per_twig = s.n("leafCount") as usize;
    for i in 0..g.twigs.len() {
        let twig = g.twigs[i];
        for _ in 0..per_twig {
            let t = if per_twig == 1 { s.n("leafStart") } else { s.n("leafStart") + (1.0 - s.n("leafStart")) * g.rnd.next() };
            let f = g.branches[twig].at(t.min(0.999));
            let side = rotate(f.n, f.t, g.rnd.next() * TAU);
            let dir = norm(add(add(mul(f.t, 0.6), side), mul(UP, -s.n("leafTilt"))));
            let spin = g.rs() * PI;
            let shade = g.rs();
            leaves.push(Leaf { p: add(f.p, mul(side, f.r)), dir, spin, shade });
        }
    }
    if !with_leaves {
        leaves.clear();
    }
    let mut pads = Vec::new();
    for i in 0..g.twigs.len() {
        let twig = g.twigs[i];
        for _ in 0..s.n("snowPads") as usize {
            let f = g.branches[twig].at(0.1 + 0.85 * g.rnd.next());
            let mut dir = [f.t[0], 0.0, f.t[2]];
            if dot(dir, dir) < 1e-4 {
                let x = g.rs();
                let z = g.rs();
                dir = [x, 0.0, z];
            }
            let dir = rotate(norm(dir), UP, g.rs() * 0.6);
            let length = s.n("snowSize") * (0.6 + 0.6 * g.rnd.next());
            pads.push(Pad { p: add(f.p, mul(UP, f.r + length * 0.1)), yaw: dir[0].atan2(dir[2]), length });
        }
    }

    let mut leaf_part = leaf_mesh(&s, &leaves);
    if s.n("snow") > 0.0 {
        paint_snow(&mut leaf_part, s.n("snow"));
    }
    Tree {
        bark: bark_mesh(s.n("radial") as i64, &g.branches),
        leaves: leaf_part,
        snow: snow_mesh(&pads),
        branches: g.branches.len(),
        leaf_count: leaves.len(),
        pad_count: pads.len(),
    }
}

fn bark_mesh(radial: i64, branches: &[Branch]) -> Part {
    let mut m = Part::default();
    for b in branches {
        let base = (m.pos.len() / 3) as u32;
        let sides = (radial - b.level * 2).max(3) as u32;
        let mut v = 0.0;
        for i in 0..b.pts.len() {
            if i > 0 {
                v += len(sub(b.pts[i], b.pts[i - 1])) / (TAU * b.rad[0].max(0.05));
            }
            let (n, bn) = (b.nor[i], cross(b.tan[i], b.nor[i]));
            for j in 0..=sides {
                let a = j as f64 / sides as f64 * PI * 2.0;
                let o = add(mul(n, a.cos()), mul(bn, a.sin()));
                push(&mut m.pos, add(b.pts[i], mul(o, b.rad[i])));
                push(&mut m.nrm, o);
                m.uv.extend([(j as f64 / sides as f64) as f32, v as f32]);
            }
        }
        for i in 0..b.pts.len() as u32 - 1 {
            for j in 0..sides {
                let a = base + i * (sides + 1) + j;
                let c = a + sides + 1;
                m.idx.extend([a, a + 1, c, a + 1, c + 1, c]);
            }
        }
    }
    m
}

fn linear(c: f64) -> f64 {
    if c < 0.04045 { c * 0.0773993808 } else { (c * 0.9478672986 + 0.0521327014).powf(2.4) }
}

fn rgb(hex: &str) -> V {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    [n >> 16, n >> 8, n].map(|c| (c & 255) as f64 / 255.0)
}

fn offset_hsl(c: V, dh: f64, ds: f64, dl: f64) -> V {
    let [r, g, b] = c;
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (min + max) / 2.0;
    let (mut h, mut s) = (0.0, 0.0);
    if min != max {
        let d = max - min;
        s = if l <= 0.5 { d / (max + min) } else { d / (2.0 - max - min) };
        h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        } / 6.0;
    }
    let (h, s, l) = ((h + dh).rem_euclid(1.0), (s + ds).clamp(0.0, 1.0), (l + dl).clamp(0.0, 1.0));
    if s == 0.0 {
        return [l; 3];
    }
    let p = if l <= 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let q = 2.0 * l - p;
    let hue = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            q + (p - q) * 6.0 * t
        } else if t < 0.5 {
            p
        } else if t < 2.0 / 3.0 {
            q + (p - q) * 6.0 * (2.0 / 3.0 - t)
        } else {
            q
        }
    };
    [hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0)]
}

fn leaf_mesh(s: &Settings, leaves: &[Leaf]) -> Part {
    let mut m = Part::default();
    let (length, var) = (s.n("leafSize"), s.n("leafVar"));
    let width = length / s.n("leafAspect");
    let base = rgb(s.s("leaf")).map(linear);
    for lf in leaves {
        let mut side = cross(lf.dir, UP);
        if dot(side, side) < 1e-4 {
            side = [1.0, 0.0, 0.0];
        }
        let side = rotate(norm(side), lf.dir, lf.spin * 0.5);
        let nn = norm(cross(side, lf.dir));
        let first = (m.pos.len() / 3) as u32;
        let c = offset_hsl(base, lf.shade * var * 0.3, lf.shade * var * 0.5, lf.shade * var * 0.5);
        for (u, l) in [(-0.5, 0.0), (0.5, 0.0), (0.5, 1.0), (-0.5, 1.0)] {
            push(&mut m.pos, add(add(add(lf.p, mul(side, u * width)), mul(lf.dir, l * length)), mul(nn, l * l * length * 0.15)));
            push(&mut m.nrm, nn);
            m.uv.extend([(u + 0.5) as f32, l as f32]);
            push(&mut m.col, c);
        }
        m.idx.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
    m
}

fn paint_snow(leaves: &mut Part, share: f64) {
    let mut rnd = Rng::new(5);
    for (card, col) in leaves.col.chunks_exact_mut(12).enumerate() {
        if rnd.next() < share * (0.5 + (leaves.nrm[card * 12 + 1] as f64).abs()) {
            for v in col.chunks_exact_mut(3) {
                v.copy_from_slice(&[0.85, 0.88, 0.92]);
            }
        }
    }
}

fn snow_mesh(pads: &[Pad]) -> Part {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    let corners: [V; 12] =
        [[-1.0, t, 0.0], [1.0, t, 0.0], [-1.0, -t, 0.0], [1.0, -t, 0.0], [0.0, -1.0, t], [0.0, 1.0, t], [0.0, -1.0, -t], [0.0, 1.0, -t], [t, 0.0, -1.0], [t, 0.0, 1.0], [-t, 0.0, -1.0], [-t, 0.0, 1.0]];
    const FACES: [usize; 60] = [
        0, 11, 5, 0, 5, 1, 0, 1, 7, 0, 7, 10, 0, 10, 11, 1, 5, 9, 5, 11, 4, 11, 10, 2, 10, 7, 6, 7, 1, 8,
        3, 9, 4, 3, 4, 2, 3, 2, 6, 3, 6, 8, 3, 8, 9, 4, 9, 5, 2, 4, 11, 6, 2, 10, 8, 6, 7, 9, 8, 1,
    ];
    let mut m = Part::default();
    for pad in pads {
        let size = [pad.length * 0.7, pad.length * 0.5, pad.length];
        for face in FACES.chunks_exact(3) {
            let tri = [face[1], face[2], face[0]].map(|i| {
                let v = mul(norm(corners[i]), 0.5);
                add(rotate([v[0] * size[0], v[1] * size[1], v[2] * size[2]], UP, pad.yaw), pad.p)
            });
            let n = norm(cross(sub(tri[2], tri[1]), sub(tri[0], tri[1])));
            for p in tri {
                push(&mut m.pos, p);
                push(&mut m.nrm, n);
            }
        }
    }
    m
}

pub fn bark_streaks() -> Vec<f64> {
    let mut rnd = Rng::new(7);
    let mut out = Vec::new();
    for _ in 0..400 {
        let x = rnd.next() * 128.0;
        let y = rnd.next() * 256.0;
        let grey = (120.0 + rnd.next() * 130.0).floor();
        let w = 1.0 + rnd.next() * 3.0;
        let h = 10.0 + rnd.next() * 50.0;
        out.extend([x, y, grey, w, h]);
    }
    out
}

pub fn leaf_art(kind: &str) -> Value {
    let blade = |w: f64, h: f64, y: f64| {
        format!("M0 {y}C{w} {} {} {} 0 {}C{} {} {} {} 0 {y}", y + h * 0.25, w * 0.8, y + h * 0.8, y + h, -w * 0.8, y + h * 0.8, -w, y + h * 0.25)
    };
    let line = |x0: f64, y0: f64, x1: f64, y1: f64| format!("M{x0} {y0}L{x1} {y1}");
    let mut fill = String::new();
    let mut strokes: Vec<String> = vec![];
    let mut width = 0.0;
    match kind {
        "oval" => fill = blade(150.0, 240.0, 12.0),
        "round" => fill = "M112 130A112 112 0 1 1 -112 130A112 112 0 1 1 112 130Z".into(),
        "lobed" => {
            let mut a: f64 = 0.0;
            while a < PI * 2.0 {
                let r = 100.0 * (0.72 + 0.28 * (5.0 * a).cos());
                fill += &format!("{}{} {}", if fill.is_empty() { "M" } else { "L" }, a.sin() * r, 128.0 - a.cos() * r);
                a += 0.01;
            }
        }
        "needles" => {
            width = 7.0;
            for i in 0..42 {
                let a = (i as f64 / 41.0 - 0.5) * 2.4;
                let l = (200 + i * 37 % 40) as f64;
                strokes.push(line(0.0, 10.0, a.sin() * l * 0.55, 10.0 + a.cos() * l));
            }
        }
        "frond" => {
            width = 9.0;
            for i in 0..26 {
                let y = (20 + i * 9) as f64;
                let l = 120.0 * (PI * (i + 1) as f64 / 27.0).sin();
                for s in [-1.0, 1.0] {
                    strokes.push(line(0.0, y, s * l, y + 60.0));
                }
            }
        }
        _ => {}
    }
    let rib = match kind {
        "needles" => "",
        "frond" => "#e0e0e0",
        _ => "#9a9a9a",
    };
    json!({ "fill": fill, "strokes": strokes, "width": width, "rib": rib })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Value {
        serde_json::from_str(DATA).unwrap()
    }

    #[test]
    fn every_preset_grows_a_consistent_tree_and_a_seed_repeats() {
        for (name, preset) in data()["presets"].as_object().unwrap() {
            let t = build(1, preset, true);
            for p in [&t.bark, &t.leaves] {
                assert_eq!(p.pos.len(), p.nrm.len(), "{name}");
                assert!(p.idx.iter().all(|&i| (i as usize) < p.pos.len() / 3), "{name}");
            }
            assert!(t.branches > 0 && t.pos_finite(), "{name}");
            assert_eq!(t.bark.pos, build(1, preset, true).bark.pos, "{name}");
        }
    }

    impl Tree {
        fn pos_finite(&self) -> bool {
            [&self.bark, &self.leaves, &self.snow].iter().all(|p| p.pos.iter().all(|v| v.is_finite()))
        }
    }

    #[test]
    fn hiding_leaves_leaves_the_wood_alone() {
        let preset = &data()["presets"]["Welsh birch"];
        let bare = build(3, preset, false);
        assert_eq!(bare.leaf_count, 0);
        assert_eq!(bare.bark.pos, build(3, preset, true).bark.pos);
    }

    #[test]
    fn hiding_leaves_keeps_the_snow_clumps_where_they_were() {
        let preset = &data()["presets"]["Snow-laden spruce"];
        let bare = build(3, preset, false);
        assert!(bare.pad_count > 0 && bare.leaves.pos.is_empty());
        assert!(bare.snow.pos == build(3, preset, true).snow.pos);
    }

    #[test]
    fn every_saved_tree_can_be_set_on_the_sliders() {
        let data = data();
        let ranges: Vec<_> = data["params"].as_array().unwrap().iter().filter(|p| p[4].is_number()).collect();
        let game = data["gameTrees"].as_array().unwrap().iter().map(|t| (t["file"].as_str().unwrap(), &t["params"]));
        for (name, settings) in data["presets"].as_object().unwrap().iter().map(|(n, s)| (n.as_str(), s)).chain(game) {
            for (key, value) in settings.as_object().unwrap() {
                let Some(range) = ranges.iter().find(|p| p[0] == key.as_str()) else {
                    assert!(data["extra"].get(key).is_some(), "{name}: no control for {key}");
                    continue;
                };
                let (v, lo, hi) = (value.as_f64().unwrap(), range[2].as_f64().unwrap(), range[3].as_f64().unwrap());
                assert!((lo..=hi).contains(&v), "{name}: {key} {v} is off its slider ({lo} to {hi})");
            }
        }
    }
}
