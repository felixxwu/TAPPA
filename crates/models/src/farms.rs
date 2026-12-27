//! A farmstead as one merged mesh: farm buildings and props arranged around a yard at varied angles.

use crate::buildings::{chimney, front, gabled, gabled_roof, Builder, Gable, V3, X, Y, Z};
use crate::prims::{pick, shuf};
use crate::{Mesh, Rng};
use std::f64::consts::PI;

pub const BUILDINGS: [&str; 18] = [
    "Farmhouse", "Barn", "Cowshed", "Stable", "Hay barn", "Machine shed", "Silo", "Granary", "Greenhouse", "Polytunnel", "Shed", "Chicken coop",
    "Pig sty", "Haystack", "Hay bales", "Trough", "Tractor", "Trailer",
];

pub const STYLES: [&str; 4] = ["Round", "Oval", "Long", "Blobby"];

pub const LOD_ERRORS_M: [f64; 2] = [0.15, 1.1];

#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub x: f64,
    pub z: f64,
    pub yaw: f64,
    pub kind: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub z: f64,
    pub yaw: f64,
    pub hl: f64,
    pub hd: f64,
}

impl Slot {
    pub fn rect(&self) -> Rect {
        let (l, d) = footprint(&self.kind).unwrap();
        Rect { x: self.x, z: self.z, yaw: self.yaw, hl: l / 2.0, hd: d / 2.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub style: &'static str,
    pub courtyard: Vec<(f64, f64)>,
    pub road: Vec<(f64, f64)>,
    pub entrance: Rect,
    pub slots: Vec<Slot>,
}

pub const ROAD_W: f64 = 4.5;

impl Layout {
    pub fn road_rects(&self) -> Vec<Rect> {
        self.road
            .windows(2)
            .map(|p| {
                let (dx, dz) = (p[1].0 - p[0].0, p[1].1 - p[0].1);
                Rect { x: (p[0].0 + p[1].0) / 2.0, z: (p[0].1 + p[1].1) / 2.0, yaw: (-dz).atan2(dx), hl: dx.hypot(dz) / 2.0, hd: ROAD_W / 2.0 }
            })
            .collect()
    }
}

pub fn footprint(kind: &str) -> Option<(f64, f64)> {
    Some(match kind {
        "Farmhouse" => (10.0, 7.0),
        "Barn" => (14.0, 9.0),
        "Cowshed" => (16.0, 6.0),
        "Stable" => (10.0, 5.0),
        "Hay barn" => (12.0, 8.0),
        "Machine shed" => (9.0, 6.0),
        "Silo" => (5.0, 5.0),
        "Granary" => (5.0, 4.0),
        "Greenhouse" => (8.0, 5.0),
        "Polytunnel" => (12.0, 5.0),
        "Shed" => (6.0, 4.0),
        "Chicken coop" => (3.0, 3.0),
        "Pig sty" => (6.0, 5.0),
        "Haystack" => (4.0, 4.0),
        "Hay bales" => (4.0, 2.0),
        "Trough" => (2.5, 0.9),
        "Tractor" => (3.8, 2.2),
        "Trailer" => (4.5, 2.2),
        _ => return None,
    })
}

fn is_prop(kind: &str) -> bool {
    matches!(kind, "Haystack" | "Hay bales" | "Trough" | "Tractor" | "Trailer")
}

pub fn overlap(a: &Rect, b: &Rect, margin: f64) -> bool {
    let axes = |s: &Rect| {
        let (sn, c) = s.yaw.sin_cos();
        [(c, -sn), (sn, c)]
    };
    let reach = |s: &Rect, ax: (f64, f64)| {
        let [u, v] = axes(s);
        s.hl * (u.0 * ax.0 + u.1 * ax.1).abs() + s.hd * (v.0 * ax.0 + v.1 * ax.1).abs()
    };
    axes(a).into_iter().chain(axes(b)).all(|ax| {
        let dist = ((b.x - a.x) * ax.0 + (b.z - a.z) * ax.1).abs();
        dist <= reach(a, ax) + reach(b, ax) + margin
    })
}

fn place(slots: &mut Vec<Slot>, road: &[Rect], kind: &str, x: f64, z: f64, yaw: f64, margin: f64) -> bool {
    let s = Slot { x, z, yaw, kind: kind.to_string() };
    let r = s.rect();
    if slots.iter().any(|o| overlap(&r, &o.rect(), margin)) || road.iter().any(|o| overlap(&r, o, 1.0)) {
        return false;
    }
    slots.push(s);
    true
}

pub fn layout(seed: u32) -> Layout {
    let mut r = Rng::new(seed);
    let style = (r.next() * STYLES.len() as f64) as usize % STYLES.len();
    let (rx, rz, wobble) = match style {
        0 => (15.0, 15.0, 0.0),
        1 => (19.0, 12.0, 0.0),
        2 => (25.0, 9.5, 0.0),
        _ => (17.0, 13.0, 0.13),
    };
    let phase: Vec<f64> = (0..3).map(|_| r.next() * 2.0 * PI).collect();
    let rho = |t: f64| 1.0 + wobble * ((2.0 * t + phase[0]).sin() * 0.5 + (3.0 * t + phase[1]).sin() * 0.3 + (5.0 * t + phase[2]).sin() * 0.2);
    let point = |t: f64| (rx * rho(t) * t.cos(), rz * rho(t) * t.sin());
    let edge = |t: f64| {
        let (p, a, b) = (point(t), point(t - 0.01), point(t + 0.01));
        let (tx, tz) = (b.0 - a.0, b.1 - a.1);
        let k = tx.hypot(tz);
        let (mut nx, mut nz) = (tz / k, -tx / k);
        if nx * p.0 + nz * p.1 < 0.0 {
            (nx, nz) = (-nx, -nz);
        }
        (p, (nx, nz))
    };
    let courtyard: Vec<(f64, f64)> = (0..16).map(|i| point(2.0 * PI * i as f64 / 16.0)).collect();

    let t_road = r.next() * 2.0 * PI;
    let (start, n) = edge(t_road);
    let side = |r: &mut Rng, a: f64| (r.next() - 0.5) * 2.0 * a;
    let (bend1, bend2) = (side(&mut r, 4.0), side(&mut r, 5.0));
    let perp = (-n.1, n.0);
    let at = |along: f64, bend: f64| (start.0 + n.0 * along + perp.0 * bend, start.1 + n.1 * along + perp.1 * bend);
    let road = vec![at(-1.0, 0.0), at(8.0, 0.0), at(22.0, bend1), at(38.0, bend2), at(56.0, bend2 * 0.5)];
    let reach = start.0.hypot(start.1);
    let entrance = Rect { x: start.0 / 2.0, z: start.1 / 2.0, yaw: start.1.atan2(-start.0), hl: reach / 2.0, hd: ROAD_W / 2.0 + 2.5 };
    let mut layout = Layout { style: STYLES[style], courtyard, road, entrance, slots: vec![] };
    let mut road_rects = layout.road_rects();
    road_rects.push(entrance);

    let ring = |kind: &str, t: f64, gap: f64| {
        let (p, n) = edge(t);
        let off = footprint(kind).unwrap().1 / 2.0 + gap;
        (p.0 + n.0 * off, p.1 + n.1 * off, (-n.0).atan2(-n.1))
    };
    let flip = if r.next() < 0.5 { 1.0 } else { -1.0 };
    let stock = if r.next() < 0.5 { "Cowshed" } else { "Stable" };
    let mut slots: Vec<Slot> = vec![];
    for (kind, t0) in [("Farmhouse", t_road + PI), ("Barn", t_road + flip * 1.9), (stock, t_road - flip * 1.9)] {
        for try_ in 0..40 {
            let t = t0 + side(&mut r, 0.05 + 0.02 * try_ as f64);
            let (x, z, yaw) = ring(kind, t, 1.5 + 0.1 * try_ as f64);
            if place(&mut slots, &road_rects, kind, x, z, yaw + side(&mut r, 0.1), 1.5) {
                break;
            }
        }
    }

    let mut extras = ["Silo", "Granary", "Greenhouse", "Polytunnel", "Shed", "Machine shed", "Hay barn", "Chicken coop", "Pig sty", "Stable", "Cowshed"].to_vec();
    shuf(&mut r, &mut extras);
    let n_extra = 4 + (r.next() * 4.0) as usize;
    for kind in extras.into_iter().take(n_extra) {
        for _ in 0..80 {
            let t = r.next() * 2.0 * PI;
            let (x, z, yaw) = ring(kind, t, 1.5 + r.next() * 1.5);
            if place(&mut slots, &road_rects, kind, x, z, yaw + side(&mut r, 0.15), 1.5) {
                break;
            }
        }
    }
    let mut props = ["Haystack", "Hay bales", "Trough", "Tractor", "Trailer", "Hay bales", "Haystack"].to_vec();
    shuf(&mut r, &mut props);
    let n_props = 3 + (r.next() * 3.0) as usize;
    for kind in props.into_iter().take(n_props) {
        for _ in 0..60 {
            let (t, k) = (r.next() * 2.0 * PI, 0.68 + r.next() * 0.2);
            let (x, z) = point(t);
            if place(&mut slots, &road_rects, kind, x * k, z * k, r.next() * 2.0 * PI, 0.6) {
                break;
            }
        }
    }
    layout.slots = slots;
    layout
}

pub fn build(l: &Layout, seed: u32, detail: u8) -> Mesh {
    let mut m = Builder::default();
    ground(&mut m, l, detail);
    for (i, s) in l.slots.iter().enumerate() {
        let mut b = Builder::default();
        building(&mut b, &s.kind, seed.wrapping_add(i as u32 * 7919), detail);
        m.append(b, s.x, 0.0, s.z, s.yaw);
    }
    m.finish()
}

#[derive(Clone, Debug)]
pub struct Part {
    pub kind: String,
    pub seed: u32,
    pub x: f64,
    pub z: f64,
    pub rot: f64,
    pub dy: f64,
}

pub fn build_farmstead(parts: &[Part]) -> (Mesh, Vec<f32>) {
    let mut m = Builder::default();
    let mut tops = vec![];
    for p in parts {
        footprint(&p.kind).unwrap_or_else(|| panic!("unknown farm part type {}", p.kind));
        let mut b = Builder::default();
        building(&mut b, &p.kind, p.seed, 0);
        let one = b.clone().finish();
        tops.push(one.pos.chunks(3).map(|v| v[1]).fold(0.0f32, f32::max));
        m.append(b, p.x, p.dy, p.z, -p.rot);
    }
    (m.finish(), tops)
}

pub fn build_building(kind: &str, seed: u32, detail: u8) -> Option<Mesh> {
    footprint(kind)?;
    let mut m = Builder::default();
    building(&mut m, kind, seed, detail);
    Some(m.finish())
}

fn hash(i: i64, j: i64) -> f64 {
    let h = (i as f64 * 127.1 + j as f64 * 311.7).sin() * 43758.5453;
    h - h.floor()
}

fn noise(x: f64, z: f64, freq: f64) -> f64 {
    let (x, z) = (x * freq, z * freq);
    let (i, j, fx, fz) = (x.floor(), z.floor(), x - x.floor(), z - z.floor());
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let (i, j) = (i as i64, j as i64);
    let top = hash(i, j) + (hash(i + 1, j) - hash(i, j)) * s(fx);
    let bot = hash(i, j + 1) + (hash(i + 1, j + 1) - hash(i, j + 1)) * s(fx);
    top + (bot - top) * s(fz)
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

const DUST: [f64; 3] = [0.53, 0.5, 0.45];
const STONE: [f64; 3] = [0.49, 0.47, 0.44];
const MOSS: [f64; 3] = [0.3, 0.38, 0.2];

fn gravel_colour(x: f64, z: f64, a: f64, half_w: f64, edge: f64) -> [f64; 3] {
    let (rut, crown, verge) = if half_w > 0.0 {
        let rd = (a - 0.8) / 0.3;
        ((-rd * rd).exp(), 1.0 - smoothstep(0.1, 0.4, a), smoothstep(half_w - 1.0, half_w - 0.15, a))
    } else {
        (0.12, 0.2, edge)
    };
    let loose = (1.0 - rut * 0.9 + verge * 0.4).clamp(0.0, 1.0);
    let base = DUST.map(|c| c * (0.88 + 0.24 * noise(x, z, 0.07)));
    let mut col = mix(base, STONE.map(|c| c * (0.9 + 0.2 * noise(x, z, 0.9))), loose);
    col = col.map(|c| c * (1.0 - 0.14 * rut));
    let moss = smoothstep(0.5, 0.78, noise(x, z, 1.3) * (crown * 0.85 + verge * 1.15) + 0.07);
    mix(col, MOSS, moss * 0.85)
}

fn ground(m: &mut Builder, l: &Layout, detail: u8) {
    let d = detail.min(2) as usize;
    let rings = [4, 2, 1][d];
    let n = l.courtyard.len();
    let sector = |s: usize| {
        let (p, q) = (l.courtyard[(s / 2) % n], l.courtyard[(s / 2 + 1) % n]);
        if s % 2 == 0 { p } else { ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0) }
    };
    let vertex = |s: usize, j: usize| {
        let (p, k) = (sector(s % (2 * n)), j as f64 / rings as f64);
        let jitter = if j == rings { 1.0 + (hash(s as i64, 7) - 0.5) * 0.05 } else { 1.0 };
        V3(p.0 * k * jitter, 0.05, p.1 * k * jitter)
    };
    for s in 0..2 * n {
        for j in 0..rings {
            let corners = [vertex(s, j), vertex(s + 1, j), vertex(s + 1, j + 1), vertex(s, j + 1)];
            let (cx, cz) = (corners.iter().map(|c| c.0).sum::<f64>() / 4.0, corners.iter().map(|c| c.2).sum::<f64>() / 4.0);
            m.tint = Some(gravel_colour(cx, cz, 0.0, 0.0, (j + 1) as f64 / rings as f64));
            m.flat(corners[0], corners[1], corners[2]);
            m.flat(corners[0], corners[2], corners[3]);
        }
    }

    let hw = ROAD_W / 2.0;
    let lats: Vec<f64> = match d {
        0 => vec![-hw, -1.5, -1.0, -0.6, 0.6, 1.0, 1.5, hw],
        1 => vec![-hw, -0.8, 0.8, hw],
        _ => vec![-hw, hw],
    };
    let step = [1.5, 3.0, 8.0][d];
    let mut pts = vec![];
    for w in l.road.windows(2) {
        let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        let n = (len / step).ceil().max(1.0) as usize;
        for i in 0..n {
            let t = i as f64 / n as f64;
            pts.push((w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t));
        }
    }
    pts.extend(l.road.last());
    let frame = |k: usize| {
        let (a, b) = (pts[k.saturating_sub(1)], pts[(k + 1).min(pts.len() - 1)]);
        let t = V3(b.0 - a.0, 0.0, b.1 - a.1).norm();
        V3(-t.2, 0.0, t.0)
    };
    let at = |k: usize, lat: f64| {
        let reach = if lat.abs() == hw { lat.signum() * (hw - 0.45 * noise(pts[k].0, pts[k].1, 0.9)) } else { lat };
        let nrm = frame(k);
        V3(pts[k].0 + nrm.0 * reach, 0.07, pts[k].1 + nrm.2 * reach)
    };
    for k in 0..pts.len() - 1 {
        for i in 0..lats.len() - 1 {
            let (a, b, c, e) = (at(k, lats[i]), at(k, lats[i + 1]), at(k + 1, lats[i + 1]), at(k + 1, lats[i]));
            let mid = (lats[i] + lats[i + 1]) / 2.0;
            m.tint = Some(gravel_colour((a.0 + c.0) / 2.0, (a.2 + c.2) / 2.0, mid.abs(), hw, 0.0));
            m.flat(a, b, c);
            m.flat(a, c, e);
        }
    }
    m.tint = None;
}

pub const SKIRT_M: f64 = 1.2;

fn skirt(m: &mut Builder, kind: &str, l: f64, w: f64, segs: usize) {
    m.tint = Some([0.45; 3]);
    if kind == "Silo" {
        ring(m, w / 2.0 - 0.2, -SKIRT_M, 0.0, segs, "stone");
    } else if !is_prop(kind) {
        m.boxed(V3(0.0, -SKIRT_M, 0.0), l - 0.1, SKIRT_M, w - 0.1, "stone", "stone");
    }
    m.tint = None;
}

const HAY: [f64; 3] = [0.95, 0.8, 0.35];

fn ring(m: &mut Builder, rad: f64, y0: f64, y1: f64, segs: usize, strip: &str) {
    for i in 0..segs {
        let (a0, a1) = (2.0 * PI * (i + 1) as f64 / segs as f64, 2.0 * PI * i as f64 / segs as f64);
        let p0 = V3(rad * a0.cos(), y0, rad * a0.sin());
        let p1 = V3(rad * a1.cos(), y0, rad * a1.sin());
        let a = V3(p1.0 - p0.0, 0.0, p1.2 - p0.2);
        m.quad(p0, a.norm(), Y, a.len(), y1 - y0, strip);
    }
}

fn cone(m: &mut Builder, rad: f64, y: f64, top: f64, segs: usize, strip: &str) {
    let apex = V3(0.0, top, 0.0);
    for i in 0..segs {
        let (a0, a1) = (2.0 * PI * (i + 1) as f64 / segs as f64, 2.0 * PI * i as f64 / segs as f64);
        let p0 = V3(rad * a0.cos(), y, rad * a0.sin());
        let p1 = V3(rad * a1.cos(), y, rad * a1.sin());
        let edge = V3(p1.0 - p0.0, 0.0, p1.2 - p0.2);
        let mid = p0.plus(edge, 0.5);
        m.poly(&[p0, p1, apex], edge.norm(), V3(apex.0 - mid.0, apex.1 - mid.1, apex.2 - mid.2).norm(), strip);
    }
}

fn lean_to(m: &mut Builder, w: f64, d: f64, hf: f64, hb: f64, over: f64, wall: &str, roof: &str, front_wall: bool) {
    let (hw, hd) = (w / 2.0, d / 2.0);
    m.quad(V3(hw, 0.0, -hd), X.neg(), Y, w, hb, wall);
    m.poly(&[V3(hw, 0.0, hd), V3(hw, 0.0, -hd), V3(hw, hb, -hd), V3(hw, hf, hd)], Z.neg(), Y, wall);
    m.poly(&[V3(-hw, 0.0, -hd), V3(-hw, 0.0, hd), V3(-hw, hf, hd), V3(-hw, hb, -hd)], Z, Y, wall);
    if front_wall {
        m.quad(V3(-hw, 0.0, hd), X, Y, w, hf, wall);
    }
    let run = d + over;
    let s = V3(0.0, hb - hf, -run).norm();
    m.quad(V3(-hw - over, hf + 0.1, hd + over), X, s, w + 2.0 * over, (hb - hf).hypot(run), roof);
}

fn posts(m: &mut Builder, xs: &[f64], zs: &[f64], h: f64) {
    for &x in xs {
        for &z in zs {
            m.boxed(V3(x, -SKIRT_M, z), POST_M, h + SKIRT_M, POST_M, "darkwood", "darkwood");
        }
    }
}

const POST_M: f64 = 0.25;
const SHED_M: [f64; 2] = [3.0, 4.2];
const HAY_M: [f64; 2] = [4.5, 2.2];
const HAY_POSTS: [f64; 3] = [-1.0, 0.0, 1.0];

const BALE_STEP_M: f64 = 1.25;

fn hay_columns(l: f64) -> usize {
    ((l - 2.0) / BALE_STEP_M) as usize
}

fn shed_posts(l: f64) -> [f64; 3] {
    [-l / 2.0 + 0.2, 0.0, l / 2.0 - 0.2]
}

pub fn open_solids(kind: &str) -> Option<Vec<crate::Solid>> {
    use crate::Solid;
    let (l, w) = footprint(kind)?;
    match kind {
        "Machine shed" => Some(crate::open_front(l, w, SHED_M[0], shed_posts(l).into_iter(), w / 2.0 - 0.2, POST_M, SHED_M)),
        "Hay barn" => {
            let (hx, hd) = (l / 2.0 - 0.3, w / 2.0 - 0.3);
            let mut out: Vec<Solid> = [-hd, hd].iter().flat_map(|&z| HAY_POSTS.map(|k| Solid::standing(k * hx, z, POST_M, POST_M, HAY_M[0]))).collect();
            let bales = (hay_columns(l) - 1) as f64 * BALE_STEP_M;
            out.push(Solid::standing(1.4 - l / 2.0 + bales / 2.0, 1.3 - hd, bales + 1.2, 1.9, 1.4));
            out.push(Solid { bottom: HAY_M[0], ..Solid::standing(0.0, 0.0, l, w, HAY_M[0] + HAY_M[1]) });
            Some(out)
        }
        "Silo" => {
            let rad = w / 2.0 - 0.2;
            let ladder = Solid::standing(0.0, rad + 0.15, 0.5, 0.08, 9.0);
            Some(round(rad, 0.0, 10.5).into_iter().chain([ladder]).collect())
        }
        "Haystack" => Some([round(1.8, 0.0, 1.6), round(0.9, 1.6, 2.6)].concat()),
        "Hay bales" => Some([3.8, 2.5, 1.2].iter().enumerate().map(|(i, &long)| Solid { bottom: 0.7 * i as f64, ..Solid::standing(0.0, 0.0, long, 0.9, 0.7 * (i + 1) as f64) }).collect()),
        "Chicken coop" => Some(vec![Solid::standing(0.0, -0.5, 2.4, 1.8, 2.1)]),
        "Pig sty" => {
            let mut out = vec![Solid::standing(0.0, -1.5, 3.0, 2.0, 2.0)];
            out.extend(sty_walls(l, w).map(|[x, z, sx, sz]| Solid::standing(x, z, sx, sz, STY_WALL_M)));
            Some(out)
        }
        "Tractor" => Some(vec![
            Solid::standing(0.0, 0.0, 3.0, 1.1, 1.1),
            Solid { bottom: 1.1, ..Solid::standing(-0.6, 0.0, 1.2, 1.1, 2.5) },
            Solid { bottom: 1.1, ..Solid::standing(1.0, 0.0, 1.2, 0.8, 1.7) },
            Solid::standing(-1.0, 0.0, 1.1, 2.1, 1.1),
            Solid::standing(1.2, 0.0, 0.7, 1.9, 0.7),
        ]),
        _ => None,
    }
}

const STY_WALL_M: f64 = 0.9;

fn sty_walls(l: f64, w: f64) -> [[f64; 4]; 3] {
    let (hx, hz) = (l / 2.0 - 0.3, w / 2.0 - 0.3);
    [[0.0, hz, 6.0, 0.25], [-hx, 0.0, 0.25, 4.0], [hx, 0.0, 0.25, 4.0]]
}

fn round(radius: f64, bottom: f64, top: f64) -> Vec<crate::Solid> {
    let across = 2.0 * radius * (PI / 8.0).cos();
    (0..4).map(|k| crate::Solid { bottom, yaw: k as f64 * PI / 4.0, ..crate::Solid::standing(0.0, 0.0, across, across * (PI / 8.0).tan(), top) }).collect()
}

fn bale(m: &mut Builder, x: f64, y: f64, z: f64) {
    m.tint = Some(HAY);
    m.boxed(V3(x, y, z), 1.2, 0.7, 0.9, "render", "render");
    m.tint = None;
}

fn building(m: &mut Builder, kind: &str, seed: u32, detail: u8) {
    let mut r = Rng::new(seed);
    let (l, w) = footprint(kind).unwrap();
    let full = detail == 0;
    let fine = detail < 2;
    match kind {
        "Farmhouse" => {
            let (h, rise) = (4.8, 2.2 + r.next() * 0.4);
            let wall = *pick(&mut r, &["stone", "render"]);
            gabled(m, Gable { ox: 0.0, w: l, d: w, h, rise, over: 0.3, wall, gable: wall });
            if fine {
                for x in [l / 2.0 - 0.4, -l / 2.0 + 0.4] {
                    chimney(m, x, h, rise, 0.0, wall);
                }
            }
            if full {
                front(m, w, 0.0, 0.0, "door", None, None);
                for sx in [-1.0, 1.0] {
                    front(m, w, sx * l / 4.0, 0.9, "sash", None, None);
                    front(m, w, sx * l / 4.0, 3.1, "small", None, None);
                }
            }
        }
        "Barn" => {
            let k = 0.85 + r.next() * 0.2;
            m.tint = Some([0.95 * k, 0.45 * k, 0.38 * k]);
            gabled(m, Gable { ox: 0.0, w: l, d: w, h: 5.0, rise: 3.0, over: 0.4, wall: "clad", gable: "clad" });
            m.tint = None;
            if full {
                front(m, w, 0.0, 0.0, "roller", Some(4.0), Some(4.0));
            }
        }
        "Cowshed" => {
            let wall = *pick(&mut r, &["stone", "render"]);
            gabled(m, Gable { ox: 0.0, w: l, d: w, h: 2.8, rise: 1.4, over: 0.3, wall, gable: wall });
            if full {
                for i in 0..3 {
                    let x = (i as f64 - 1.0) * l / 3.0;
                    front(m, w, x, 0.0, "door", None, None);
                    front(m, w, x + l / 6.0, 1.0, "small", None, None);
                }
            }
        }
        "Stable" => {
            m.tint = Some([0.8, 0.55, 0.45]);
            gabled(m, Gable { ox: 0.0, w: l, d: w, h: 2.6, rise: 1.3, over: 0.3, wall: "clad", gable: "clad" });
            m.tint = None;
            if full {
                for x in [-3.0, 0.0, 3.0] {
                    front(m, w, x, 0.0, "doorRed", None, None);
                }
                front(m, w, 0.0, 2.7, "small", None, None);
            }
        }
        "Hay barn" => {
            let (h, rise) = (HAY_M[0], HAY_M[1]);
            let (hx, hd) = (l / 2.0 - 0.3, w / 2.0 - 0.3);
            if fine {
                posts(m, &HAY_POSTS.map(|k| k * hx), &[-hd, hd], h);
            }
            gabled_roof(m, 0.0, l, w, h, rise, 0.5);
            let cl = l / 2.0;
            m.poly(&[V3(cl, h, w / 2.0), V3(cl, h, -w / 2.0), V3(cl, h + rise, 0.0)], Z.neg(), Y, "clad");
            m.poly(&[V3(-cl, h, -w / 2.0), V3(-cl, h, w / 2.0), V3(-cl, h + rise, 0.0)], Z, Y, "clad");
            if full {
                for layer in 0..2 {
                    for i in 0..hay_columns(l) {
                        for row in 0..2 {
                            bale(m, -l / 2.0 + 1.4 + BALE_STEP_M * i as f64, layer as f64 * 0.7, -hd + 0.8 + row as f64 * 1.0);
                        }
                    }
                }
            } else {
                m.tint = Some(HAY);
                m.boxed(V3(0.0, 0.0, -hd / 2.0), l - 2.0, 1.4, 3.0, "render", "render");
                m.tint = None;
            }
        }
        "Machine shed" => {
            lean_to(m, l, w, SHED_M[0], SHED_M[1], 0.4, "bluetin", "bluetin", false);
            if fine {
                posts(m, &shed_posts(l), &[w / 2.0 - 0.2], SHED_M[0]);
            }
        }
        "Silo" => {
            let (rad, segs) = (w / 2.0 - 0.2, [16, 10, 6][detail.min(2) as usize]);
            let h = 9.0 + r.next() * 3.0;
            m.tint = Some([0.85, 0.88, 0.9]);
            ring(m, rad, 0.0, h / 2.0, segs, "bluetin");
            ring(m, rad, h / 2.0, h, segs, "bluetin");
            cone(m, rad, h, h + 1.5, segs, "rust");
            m.tint = None;
            if full {
                m.boxed(V3(0.0, 0.0, rad + 0.15), 0.5, h, 0.08, "rust", "rust");
            }
        }
        "Granary" => {
            let lift = 0.7;
            let mut body = Builder::default();
            gabled(&mut body, Gable { ox: 0.0, w: l - 0.4, d: w - 0.4, h: 2.4, rise: 1.2, over: 0.2, wall: "clad", gable: "clad" });
            if full {
                front(&mut body, w - 0.4, 0.0, 0.0, "door", Some(0.9), Some(1.8));
            }
            m.append(body, 0.0, lift, 0.0, 0.0);
            if fine {
                for sx in [-1.0, 1.0] {
                    for sz in [-1.0, 1.0] {
                        m.boxed(V3(sx * (l / 2.0 - 0.6), 0.0, sz * (w / 2.0 - 0.6)), 0.5, lift, 0.5, "stone", "stone");
                    }
                }
            }
            if full {
                m.boxed(V3(0.0, 0.0, w / 2.0 - 0.1), 1.0, lift, 0.5, "stone", "stone");
            }
        }
        "Greenhouse" => {
            m.boxed(V3(0.0, 0.0, 0.0), l, 0.5, w, "stone", "stone");
            m.tint = Some([0.72, 0.86, 0.88]);
            gabled(m, Gable { ox: 0.0, w: l - 0.1, d: w - 0.1, h: 2.3, rise: 1.3, over: 0.05, wall: "render", gable: "render" });
            m.tint = Some([0.95; 3]);
            if full {
                let n = (l / 1.2) as usize;
                for i in 0..=n {
                    let x = -l / 2.0 + l * i as f64 / n as f64;
                    for z in [w / 2.0, -w / 2.0] {
                        m.boxed(V3(x, 0.5, z), 0.06, 1.8, 0.06, "darkwood", "darkwood");
                    }
                }
            }
            m.tint = None;
        }
        "Polytunnel" => {
            let (rad, hl, segs) = (w / 2.0, l / 2.0, [10, 6, 3][detail.min(2) as usize]);
            let arc = |t: f64| V3(0.0, rad * t.sin(), rad * t.cos());
            m.tint = Some([0.93, 0.95, 0.9]);
            for i in 0..segs {
                let (p, q) = (arc(PI * i as f64 / segs as f64), arc(PI * (i + 1) as f64 / segs as f64));
                let b = V3(0.0, q.1 - p.1, q.2 - p.2);
                m.quad(V3(-hl, p.1, p.2), X, b.norm(), l, b.len(), "render");
            }
            let end: Vec<V3> = (0..=segs).map(|i| arc(PI * i as f64 / segs as f64)).collect();
            m.poly(&end.iter().map(|p| V3(hl, p.1, p.2)).collect::<Vec<_>>(), Z.neg(), Y, "render");
            m.poly(&end.iter().rev().map(|p| V3(-hl, p.1, p.2)).collect::<Vec<_>>(), Z, Y, "render");
            m.tint = None;
            if full {
                m.decal(V3(hl, 0.0, 0.6), Z.neg(), Y, "door", Some(1.2), Some(2.0));
            }
        }
        "Shed" => {
            let wall = *pick(&mut r, &["bluetin", "clad"]);
            gabled(m, Gable { ox: 0.0, w: l, d: w, h: 2.8, rise: 1.2, over: 0.3, wall, gable: wall });
            if full {
                front(m, w, 0.0, 0.0, "roller", Some(3.0), Some(2.6));
            }
        }
        "Chicken coop" => {
            let mut hut = Builder::default();
            hut.tint = Some([0.9, 0.85, 0.75]);
            gabled(&mut hut, Gable { ox: 0.0, w: 2.4, d: 1.8, h: 1.1, rise: 0.6, over: 0.15, wall: "clad", gable: "clad" });
            m.append(hut, 0.0, 0.4, -0.5, 0.0);
            if fine {
                for sx in [-1.0, 1.0] {
                    for sz in [-1.0, 1.0] {
                        m.boxed(V3(sx * 1.0, 0.0, -0.5 + sz * 0.7), 0.12, 0.4, 0.12, "darkwood", "darkwood");
                    }
                }
            }
            if full {
                m.boxed(V3(0.0, 0.0, 1.0), 0.5, 0.08, 1.0, "darkwood", "darkwood");
            }
        }
        "Pig sty" => {
            let mut hut = Builder::default();
            hut.tint = Some([0.85, 0.8, 0.75]);
            gabled(&mut hut, Gable { ox: 0.0, w: 3.0, d: 2.0, h: 1.3, rise: 0.7, over: 0.2, wall: "stone", gable: "stone" });
            m.append(hut, 0.0, 0.0, -1.5, 0.0);
            for (i, [x, z, sx, sz]) in sty_walls(l, w).into_iter().enumerate() {
                if i == 0 || fine {
                    m.boxed(V3(x, 0.0, z), sx, STY_WALL_M, sz, "stone", "stone");
                }
            }
        }
        "Haystack" => {
            let segs = [12, 8, 5][detail.min(2) as usize];
            m.tint = Some(HAY);
            ring(m, 1.8, 0.0, 1.6, segs, "render");
            cone(m, 1.8, 1.6, 3.6, segs, "render");
            m.tint = None;
        }
        "Hay bales" => {
            if fine {
                for (x, y) in [(-1.3, 0.0), (0.0, 0.0), (1.3, 0.0), (-0.65, 0.7), (0.65, 0.7), (0.0, 1.4)] {
                    bale(m, x, y, 0.0);
                }
            } else {
                m.tint = Some(HAY);
                m.boxed(V3(0.0, 0.0, 0.0), 3.8, 1.4, 0.9, "render", "render");
                m.tint = None;
            }
        }
        "Trough" => {
            m.boxed(V3(0.0, 0.3, 0.0), l - 0.2, 0.35, w, "darkwood", "bluetin");
            if fine {
                for sx in [-1.0, 1.0] {
                    m.boxed(V3(sx * (l / 2.0 - 0.3), 0.0, 0.0), 0.2, 0.3, w - 0.1, "darkwood", "darkwood");
                }
            }
        }
        "Tractor" => {
            m.tint = Some([0.3, 0.7, 0.35]);
            m.boxed(V3(0.0, 0.5, 0.0), 3.0, 0.6, 1.1, "bluetin", "bluetin");
            m.boxed(V3(-0.6, 1.1, 0.0), 1.2, 1.3, 1.1, "bluetin", "bluetin");
            m.boxed(V3(-0.6, 2.4, 0.0), 1.5, 0.1, 1.3, "bluetin", "bluetin");
            m.tint = None;
            if fine {
                m.tint = Some([0.3, 0.7, 0.35]);
                m.boxed(V3(1.0, 1.1, 0.0), 1.2, 0.6, 0.8, "bluetin", "bluetin");
                m.tint = Some([0.25; 3]);
                for sz in [-1.0, 1.0] {
                    m.boxed(V3(-1.0, 0.0, sz * 0.85), 1.1, 1.1, 0.4, "darkwood", "darkwood");
                    m.boxed(V3(1.2, 0.0, sz * 0.8), 0.7, 0.7, 0.3, "darkwood", "darkwood");
                }
                m.tint = None;
            }
            if full {
                m.boxed(V3(1.5, 1.7, 0.3), 0.1, 0.8, 0.1, "darkwood", "darkwood");
            }
        }
        "Trailer" => {
            m.tint = Some([0.8, 0.45, 0.35]);
            m.boxed(V3(0.0, 0.5, 0.0), 4.0, 0.15, 2.0, "clad", "clad");
            for (x, z, sx, sz) in [(0.0, 0.95, 4.0, 0.1), (0.0, -0.95, 4.0, 0.1), (-1.95, 0.0, 0.1, 2.0)] {
                m.boxed(V3(x, 0.65, z), sx, 0.6, sz, "clad", "clad");
            }
            m.tint = None;
            if fine {
                m.tint = Some([0.25; 3]);
                for sz in [-1.0, 1.0] {
                    m.boxed(V3(-0.6, 0.0, sz * 1.0), 0.9, 0.9, 0.3, "darkwood", "darkwood");
                }
                m.boxed(V3(2.2, 0.55, 0.0), 0.5, 0.08, 0.1, "darkwood", "darkwood");
                m.tint = None;
            }
        }
        _ => unreachable!(),
    }
    skirt(m, kind, l, w, [16, 10, 6][detail.min(2) as usize]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sided_farm_buildings_are_solid_where_they_are_drawn_and_can_be_driven_into() {
        for kind in ["Machine shed", "Hay barn"] {
            let solids = open_solids(kind).unwrap();
            for p in crate::points_between(&build_building(kind, 3, 0).unwrap(), 0.1, 2.9) {
                assert!(solids.iter().any(|s| s.holds(p, 0.06)), "{kind} is drawn at {p:?} but not solid");
            }
            let (l, w) = footprint(kind).unwrap();
            for z in [w, w / 2.0, 0.5] {
                assert!(!solids.iter().any(|s| s.holds([l / 4.0, 1.0, z], 0.0)), "the way into the {kind} is blocked at z {z}");
            }
        }
        assert!(open_solids("Barn").is_none());
    }

    #[test]
    fn a_small_farm_thing_is_solid_where_it_is_drawn_and_not_in_the_corners_of_its_plot() {
        for (kind, clear) in [("Silo", [0.92, 0.92]), ("Haystack", [0.92, 0.92]), ("Chicken coop", [0.9, 0.85]), ("Pig sty", [0.0, 0.3]), ("Tractor", [0.98, 0.0])] {
            let solids = open_solids(kind).unwrap();
            for seed in [1, 2, 3] {
                for p in crate::points_between(&build_building(kind, seed, 0).unwrap(), 0.1, 1.6) {
                    assert!(solids.iter().any(|s| s.holds(p, 0.25)), "{kind} is drawn at {p:?} but not solid");
                }
            }
            let (l, w) = footprint(kind).unwrap();
            let at = [clear[0] * l / 2.0, 0.5, clear[1] * w / 2.0];
            assert!(!solids.iter().any(|s| s.holds(at, 0.0)), "nothing of the {kind} is drawn at {at:?}, but it is solid");
        }
    }

    #[test]
    fn stacked_hay_bales_are_solid_in_steps() {
        let solids = open_solids("Hay bales").unwrap();
        let solid = |x: f64, y: f64| solids.iter().any(|s| s.holds([x, y, 0.0], 0.0));
        assert!(solid(1.8, 0.4) && solid(1.1, 1.0) && solid(0.4, 1.8));
        assert!(!solid(1.8, 1.0) && !solid(1.1, 1.8));
    }

    fn bounds(m: &Mesh) -> ([f32; 3], [f32; 3]) {
        m.pos.chunks(3).fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
            (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
        })
    }

    fn inside(poly: &[(f64, f64)], x: f64, z: f64) -> bool {
        let mut c = false;
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            if (p.1 > z) != (q.1 > z) && x < (q.0 - p.0) * (z - p.1) / (q.1 - p.1) + p.0 {
                c = !c;
            }
        }
        c
    }

    #[test]
    fn every_farm_has_a_house_and_barn_and_nothing_overlaps() {
        for seed in 0..100 {
            let l = layout(seed);
            assert!(l.slots.iter().any(|s| s.kind == "Farmhouse") && l.slots.iter().any(|s| s.kind == "Barn"), "seed {seed}");
            let mut road = l.road_rects();
            road.push(l.entrance);
            for (i, a) in l.slots.iter().enumerate() {
                assert!(road.iter().all(|r| !overlap(&a.rect(), r, 0.0)), "seed {seed}: {} blocks the road or entrance", a.kind);
                for b in &l.slots[i + 1..] {
                    assert!(!overlap(&a.rect(), &b.rect(), 0.0), "seed {seed}: {} overlaps {}", a.kind, b.kind);
                }
            }
        }
    }

    #[test]
    fn buildings_ring_the_courtyard_facing_in_and_the_road_leaves_it() {
        for seed in 0..100 {
            let l = layout(seed);
            for s in l.slots.iter().filter(|s| !is_prop(&s.kind)) {
                assert!(!inside(&l.courtyard, s.x, s.z), "seed {seed}: {} in the courtyard", s.kind);
                let (fx, fz) = (s.yaw.sin(), s.yaw.cos());
                let d = s.x.hypot(s.z);
                assert!(-(s.x * fx + s.z * fz) / d > 0.6, "seed {seed}: {} faces away from the courtyard", s.kind);
            }
            let (first, last) = (l.road[0], *l.road.last().unwrap());
            assert!(inside(&l.courtyard, first.0 * 0.9, first.1 * 0.9));
            let far = l.slots.iter().filter(|s| !is_prop(&s.kind)).map(|s| s.x.hypot(s.z)).fold(0.0, f64::max);
            assert!(last.0.hypot(last.1) > far, "seed {seed}: road ends inside the cluster");
        }
    }

    #[test]
    fn courtyards_come_in_different_shapes() {
        let farms: Vec<Layout> = (0..60).map(layout).collect();
        for style in STYLES {
            assert!(farms.iter().any(|f| f.style == style), "{style} never chosen");
        }
        let aspect = |f: &Layout| {
            let (w, d) = f.courtyard.iter().fold((0.0f64, 0.0f64), |(w, d), p| (w.max(p.0.abs()), d.max(p.1.abs())));
            w / d
        };
        let (lo, hi) = farms.iter().map(aspect).fold((f64::MAX, 0.0f64), |(lo, hi), a| (lo.min(a), hi.max(a)));
        assert!(hi > lo * 1.5);
    }

    #[test]
    fn same_seed_same_farm() {
        let a = build(&layout(9), 9, 0);
        let b = build(&layout(9), 9, 0);
        assert_eq!(a.pos, b.pos);
        assert_eq!(a.col, b.col);
        assert_ne!(a.pos, build(&layout(10), 10, 0).pos);
    }

    #[test]
    fn lods_have_fewer_triangles_and_keep_the_outline() {
        let l = layout(3);
        let lods: Vec<Mesh> = (0..=2).map(|d| build(&l, 3, d)).collect();
        assert!(lods[0].tris() > lods[1].tris() && lods[1].tris() > lods[2].tris());
        let (lo, hi) = (bounds(&lods[0]), bounds(&lods[2]));
        for k in [0, 2] {
            assert!((lo.0[k] - hi.0[k]).abs() < 1.0 && (lo.1[k] - hi.1[k]).abs() < 1.0);
        }
        for kind in BUILDINGS {
            let t: Vec<usize> = (0..=2).map(|d| build_building(kind, 1, d).unwrap().tris()).collect();
            assert!(t[0] >= t[1] && t[1] >= t[2] && t[0] > t[2], "{kind} {t:?}");
        }
    }

    #[test]
    fn each_building_fits_its_footprint() {
        for kind in BUILDINGS {
            let (l, w) = footprint(kind).unwrap();
            let (lo, hi) = bounds(&build_building(kind, 1, 0).unwrap());
            assert!(lo[0] > (-l / 2.0 - 1.0) as f32 && hi[0] < (l / 2.0 + 1.0) as f32, "{kind} x {lo:?} {hi:?}");
            assert!(lo[2] > (-w / 2.0 - 1.0) as f32 && hi[2] < (w / 2.0 + 1.0) as f32, "{kind} z {lo:?} {hi:?}");
        }
    }

    #[test]
    fn a_painted_hut_keeps_its_warm_colour() {
        for (kind, above) in [("Chicken coop", 0.4), ("Pig sty", 0.95)] {
            let m = build_building(kind, 1, 2).unwrap();
            let hut: Vec<&[f32]> = m.pos.chunks(3).zip(m.col.chunks(3)).filter(|(p, _)| p[1] > above).map(|(_, c)| c).collect();
            assert!(!hut.is_empty() && hut.iter().all(|c| c[0] > c[2] + 0.01), "{kind} is drawn in plain white: {hut:?}");
        }
    }

    #[test]
    fn a_farmstead_stands_each_part_at_its_own_height() {
        let part = |x: f64, dy: f64| Part { kind: "Shed".into(), seed: 1, x, z: 0.0, rot: 0.0, dy };
        let (m, tops) = build_farmstead(&[part(-10.0, 0.0), part(10.0, 2.5)]);
        assert_eq!(tops.len(), 2);
        let top = |lo: f32, hi: f32| m.pos.chunks(3).filter(|p| p[0] > lo && p[0] < hi).map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!((top(0.0, 20.0) - top(-20.0, 0.0) - 2.5).abs() < 1e-3);
        assert!(m.pos.chunks(3).any(|p| p[1] < 0.0), "walls reach below the base");
    }

    #[test]
    #[should_panic(expected = "unknown farm part type Castle")]
    fn a_farmstead_part_of_unknown_type_panics_naming_it() {
        let part = Part { kind: "Castle".into(), seed: 1, x: 0.0, z: 0.0, rot: 0.0, dy: 0.0 };
        build_farmstead(&[part]);
    }

    #[test]
    fn mesh_arrays_line_up() {
        let m = build(&layout(4), 4, 0);
        assert_eq!(m.pos.len(), m.nrm.len());
        assert_eq!(m.pos.len(), m.col.len());
        assert_eq!(m.pos.len() / 3 * 2, m.uv.len());
        assert!(build_building("nope", 1, 0).is_none());
    }
}
