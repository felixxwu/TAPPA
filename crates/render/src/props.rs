//! Hand-built level props (fences, hedges, log piles, teleport beacons): world-space merged meshes drawn after the instanced level, a few draws in all.

use crate::cull::Camera;
use crate::frame::{COLOR, DEPTH};
use crate::texture::upload_rgba8;
use assets::texture::Texture;
use bytemuck::{cast_slice, Pod, Zeroable};
use gdcompat::Rng;
use glam::{EulerRot, Mat3, Vec2, Vec3};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

const FENCE_CHUNK_M: f32 = 250.0;
const POST_STEP: f32 = 2.5;
const ROAD_CLEAR_M: f32 = 0.75;
const HEDGE_STEP: f32 = 1.0;
const NET_CELL_M: f32 = 40.0;
const NET_DRAW_M: f32 = 60.0;
const POST_COL: [f32; 3] = [0.42, 0.36, 0.28];
const NET_COL: [f32; 3] = [0.36, 0.37, 0.36];
const HEDGE_COLS: [[f32; 3]; 7] = [[0.12, 0.19, 0.08], [0.20, 0.30, 0.14], [0.32, 0.46, 0.20], [0.32, 0.46, 0.20], [0.32, 0.46, 0.20], [0.20, 0.30, 0.14], [0.12, 0.19, 0.08]];
const LOG_SIDES: usize = 12;
const LOG_SEGMENTS: usize = 8;
const BARK: [f32; 3] = [0.42, 0.36, 0.30];
const SAPWOOD: [f32; 3] = [0.86, 0.62, 0.40];
const HEARTWOOD: [f32; 3] = [0.78, 0.50, 0.30];
const LOG_BASE_DARK: f32 = 0.4;
const LOG_BASE_HEIGHT_M: f32 = 0.8;
const BEACON_WIDTH: f32 = 1.5;
const BEACON_DEPTH: f32 = 0.15;
const BEACON_BODY: f32 = 2.4;
const BEACON_TIP: f32 = 0.9;
const BEACON_HOVER: f32 = 2.2;
const BEACON_SPIN: f32 = 1.2;
const BEACON_BOB_M: f32 = 0.25;
const BEACON_BOB_HZ: f32 = 0.4;
const FRAME_BYTES: usize = 96 + 64;

/// How a mesh is shaded: which texture, whether vertex colours are sRGB, and the bark pattern for logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Surface {
    Leaf,
    Bark,
    Plain,
    Net,
    Crowd,
}

const SURFACES: [Surface; 5] = [Surface::Leaf, Surface::Bark, Surface::Plain, Surface::Net, Surface::Crowd];

/// `extra` is (1 on a cut log end, log radius, height above the pile's ground), read by the bark pattern only.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct PropVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub extra: [f32; 3],
}

fn vertex(p: Vec3, uv: [f32; 2], c: [f32; 3]) -> PropVertex {
    PropVertex { pos: p.to_array(), uv, color: [c[0], c[1], c[2], 1.0], extra: [0.0; 3] }
}

/// A merged static mesh with its bounding sphere and the distance past which it is not drawn.
pub struct PropMesh {
    pub surface: Surface,
    pub vertices: Vec<PropVertex>,
    pub center: [f32; 3],
    pub radius: f32,
    pub range_end: f32,
    /// Index into `PropsSource::atlases` when the mesh is lit and textured from one (`car::stock_model`); the vertex `extra` is then its normal.
    pub atlas: Option<usize>,
}

impl PropMesh {
    pub fn new(surface: Surface, vertices: Vec<PropVertex>, range_end: f32) -> PropMesh {
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for v in &vertices {
            lo = lo.min(Vec3::from(v.pos));
            hi = hi.max(Vec3::from(v.pos));
        }
        let (center, radius) = if vertices.is_empty() { (Vec3::ZERO, 0.0) } else { ((lo + hi) / 2.0, (hi - lo).length() / 2.0) };
        PropMesh { surface, vertices, center: center.to_array(), radius, range_end, atlas: None }
    }
}

/// Every beacon of one colour: an obelisk spinning and bobbing over each spot.
pub struct Beacons {
    pub tint: [f32; 3],
    pub spots: Vec<[f32; 3]>,
}

#[derive(Default)]
pub struct PropsSource {
    pub meshes: Vec<PropMesh>,
    pub beacons: Vec<Beacons>,
    /// One mesh per spectator model, feet at y 0; posed each frame by `Props::set_crowd`.
    pub crowd: Vec<Vec<PropVertex>>,
    /// The sat-nav arrow's mesh (one draw, one instance, posed by `Props::set_arrow`); empty for none.
    pub arrow: Vec<PropVertex>,
    /// For-sale cars in world space, one merged draw each; `Props::set_stock_hidden` drops the ones sold.
    pub stock: Vec<PropMesh>,
    pub atlases: Vec<Texture>,
}

const CROWD_CAPACITY: usize = 1024;

fn hash(x: f64, z: f64) -> f32 {
    let v = (x * 12.9898 + z * 78.233).sin() * 43758.5453;
    (v - (v).floor()) as f32
}

fn snapped(v: f32) -> f64 {
    ((v as f64) / 0.1 + 0.5).floor() * 0.1
}

fn shade(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|c| c * k)
}

fn quad(out: &mut Vec<PropVertex>, p: [Vec3; 4], col: [f32; 3], uv: [[f32; 2]; 4]) {
    for k in [0, 1, 2, 0, 2, 3] {
        out.push(vertex(p[k], uv[k], col));
    }
}

fn post(out: &mut Vec<PropVertex>, p: Vec2, end: bool, ground: f32) {
    let half = if end { 0.08 } else { 0.05 };
    let top = if end { 1.2 } else { 1.05 };
    let y = ground - 0.1;
    let col = shade(POST_COL, 0.9 + 0.2 * hash(p.x as f64, p.y as f64));
    let (x0, x1, z0, z1, yt) = (p.x - half, p.x + half, p.y - half, p.y + half, y + top + 0.1);
    let v = |x, y, z| Vec3::new(x, y, z);
    let z = [[0.0; 2]; 4];
    quad(out, [v(x0, y, z1), v(x1, y, z1), v(x1, yt, z1), v(x0, yt, z1)], col, z);
    quad(out, [v(x1, y, z0), v(x0, y, z0), v(x0, yt, z0), v(x1, yt, z0)], col, z);
    quad(out, [v(x0, y, z0), v(x0, y, z1), v(x0, yt, z1), v(x0, yt, z0)], col, z);
    quad(out, [v(x1, y, z1), v(x1, y, z0), v(x1, yt, z0), v(x1, yt, z1)], col, z);
    quad(out, [v(x0, yt, z1), v(x1, yt, z1), v(x1, yt, z0), v(x0, yt, z0)], col, z);
}

type Cells = BTreeMap<(i32, i32), Vec<PropVertex>>;

fn cell(p: Vec2, size: f32) -> (i32, i32) {
    ((p.x / size).floor() as i32, (p.y / size).floor() as i32)
}

struct Fences<'a> {
    height: &'a dyn Fn(f32, f32) -> f32,
    clear: &'a dyn Fn(f32, f32) -> bool,
    solid: Cells,
    nets: Cells,
}

impl Fences<'_> {
    fn clear(&self, p: Vec2) -> bool {
        (self.clear)(p.x, p.y)
    }

    fn span_clear(&self, a: Vec2, b: Vec2) -> bool {
        self.clear(a) && self.clear(b) && self.clear((a + b) / 2.0)
    }

    fn y(&self, p: Vec2) -> f32 {
        (self.height)(p.x, p.y)
    }

    fn fence(&mut self, pts: &[Vec2]) {
        let mut posts = Vec::new();
        let mut vertex = Vec::new();
        for w in pts.windows(2) {
            let n = (w[0].distance(w[1]) / POST_STEP).ceil() as usize;
            for k in 0..n {
                posts.push(w[0].lerp(w[1], k as f32 / n as f32));
                vertex.push(k == 0);
            }
        }
        posts.push(*pts.last().unwrap());
        vertex.push(true);
        let drawn: Vec<bool> = posts.windows(2).map(|w| self.span_clear(w[0], w[1])).collect();
        for i in 0..posts.len() {
            let before = i > 0 && drawn[i - 1];
            let after = i < drawn.len() && drawn[i];
            if !self.clear(posts[i]) || !(before || after || vertex[i]) {
                continue;
            }
            let ground = self.y(posts[i]);
            let out = self.solid.entry(cell(posts[i], FENCE_CHUNK_M)).or_default();
            post(out, posts[i], vertex[i] || !(before && after), ground);
        }
        for i in 0..drawn.len() {
            if !drawn[i] {
                continue;
            }
            let (a, b) = (posts[i], posts[i + 1]);
            let (ya, yb) = (self.y(a), self.y(b));
            let u = a.distance(b) / 0.15;
            let net = self.nets.entry(cell((a + b) / 2.0, NET_CELL_M)).or_default();
            let v = |p: Vec2, y| Vec3::new(p.x, y, p.y);
            quad(net, [v(a, ya + 0.05), v(b, yb + 0.05), v(b, yb + 0.85), v(a, ya + 0.85)], NET_COL, [[0.0, 1.0], [u, 1.0], [u, 0.0], [0.0, 0.0]]);
            quad(net, [v(a, ya + 1.0), v(b, yb + 1.0), v(b, yb + 1.02), v(a, ya + 1.02)], NET_COL, [[0.0, 0.996]; 4]);
        }
    }

    fn hedge(&mut self, pts: &[Vec2]) {
        let mut line = Vec::new();
        for w in pts.windows(2) {
            let n = (w[0].distance(w[1]) / HEDGE_STEP).ceil() as usize;
            for k in 0..n {
                line.push(w[0].lerp(w[1], k as f32 / n as f32));
            }
        }
        line.push(*pts.last().unwrap());
        let last = line.len() - 1;
        let mut rings: Vec<[(Vec3, [f32; 3]); 7]> = Vec::new();
        for i in 0..line.len() {
            let dir = (line[(i + 1).min(last)] - line[i.saturating_sub(1)]).normalize_or_zero();
            let side = Vec2::new(dir.y, -dir.x);
            let p = line[i];
            let (sx, sz) = (snapped(p.x), snapped(p.y));
            let h = hash(sx, sz);
            let y = self.y(p) - 0.1;
            let height = 1.7 + (h - 0.5) * 0.5;
            let wide = (h - 0.5) * 0.3;
            let bulge_l = (hash(sx + 1.0, sz) - 0.5) * 0.5;
            let bulge_r = (hash(sx, sz + 1.0) - 0.5) * 0.5;
            let tl = (hash(sx + 2.0, sz) - 0.5) * 0.5;
            let tc = (hash(sx, sz + 2.0) - 0.5) * 0.6;
            let t_right = (hash(sx + 3.0, sz) - 0.5) * 0.5;
            let offs = [
                [0.7 + wide, 0.0],
                [0.62 + wide * 0.8 + bulge_l, height * 0.5],
                [0.45 + wide * 0.6, height + tl * 0.5],
                [0.0, height + 0.15 + tc * 0.5],
                [-0.45 - wide * 0.6, height + t_right * 0.5],
                [-0.62 - wide * 0.8 - bulge_r, height * 0.5],
                [-0.7 - wide, 0.0],
            ];
            rings.push(std::array::from_fn(|j| {
                let o = side * offs[j][0];
                (Vec3::new(p.x + o.x, y + offs[j][1], p.y + o.y), shade(HEDGE_COLS[j], 1.0 + (h - 0.5) * 0.16))
            }));
        }
        for i in 0..last {
            if !self.span_clear(line[i], line[i + 1]) {
                continue;
            }
            let out = self.solid.entry(cell((line[i] + line[i + 1]) / 2.0, FENCE_CHUNK_M)).or_default();
            let u0 = i as f32;
            for j in 0..6 {
                let (a0, b0, a1, b1) = (rings[i][j], rings[i][j + 1], rings[i + 1][j], rings[i + 1][j + 1]);
                let v0 = j as f32;
                let uv = [[u0, v0], [u0 + 1.0, v0], [u0 + 1.0, v0 + 1.0], [u0, v0 + 1.0]];
                let corner = [a0, a1, b1, b0];
                for k in [0, 1, 2, 0, 2, 3] {
                    out.push(vertex(corner[k].0, uv[k], corner[k].1));
                }
            }
        }
        for end in [0, last] {
            if !self.clear(line[end]) {
                continue;
            }
            let r = &rings[end];
            let out = self.solid.entry(cell(line[end], FENCE_CHUNK_M)).or_default();
            for j in [[0, 1, 5, 6], [1, 2, 4, 5], [2, 3, 3, 4]] {
                quad(out, [r[j[0]].0, r[j[1]].0, r[j[2]].0, r[j[3]].0], r[j[1]].1, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
            }
        }
    }
}

/// The level's `fences` ({kind, pts} as (x, z) lists), standing on `height` and leaving out spans for which `clear` says a road is near. Solid parts are merged per 250 m, netting per 40 m.
pub fn fences(lines: &[(bool, Vec<[f32; 2]>)], height: &dyn Fn(f32, f32) -> f32, clear: &dyn Fn(f32, f32) -> bool, draw_m: f32) -> Vec<PropMesh> {
    let mut f = Fences { height, clear, solid: Cells::new(), nets: Cells::new() };
    for (hedge, pts) in lines {
        let pts: Vec<Vec2> = pts.iter().map(|p| Vec2::new(p[0], p[1])).collect();
        if pts.len() < 2 {
            continue;
        }
        if *hedge {
            f.hedge(&pts);
        } else {
            f.fence(&pts);
        }
    }
    let solid = f.solid.into_values().map(|v| PropMesh::new(Surface::Leaf, v, draw_m + FENCE_CHUNK_M * 0.71));
    let nets = f.nets.into_values().map(|v| PropMesh::new(Surface::Net, v, NET_DRAW_M + NET_CELL_M * 0.71));
    solid.chain(nets).filter(|m| !m.vertices.is_empty()).collect()
}

/// Whether a span is clear of the road, from `Roads::nearest`: farther from the road centre than its half width plus a margin.
pub fn clear_of_road(distance: f32, half_width: f32) -> bool {
    distance > half_width + ROAD_CLEAR_M
}

struct Log {
    pos: Vec3,
    basis: Mat3,
    r: f32,
    len: f32,
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn stack(rng: &mut Rng, logs: &mut Vec<Log>, tapered: bool, rows: i32, base: i32, length: f32, r: f32, x0: f32) {
    let pitch = r * 2.05;
    let mut count = base;
    for row in 0..rows {
        if count <= 0 {
            break;
        }
        for i in 0..count {
            if !tapered && row > 0 && rng.randf() < 0.12 * row as f32 / rows as f32 {
                continue;
            }
            let x = x0 + (i as f32 - (count - 1) as f32 * 0.5) * pitch;
            let y = r + row as f32 * r * 1.75;
            let rr = r * rng.randf_range(0.75, 1.15);
            let mut len = length * rng.randf_range(0.97, 1.03);
            if row == rows - 1 || count <= 2 {
                len *= rng.randf_range(1.0, 1.15);
            }
            let z = rng.randf_range(-0.05, 0.05);
            let yaw = rng.randf_range(-0.012, 0.012);
            logs.push(Log { pos: Vec3::new(x, y, z), basis: Mat3::from_euler(EulerRot::YXZ, yaw, 0.0, 0.0), r: rr, len });
        }
        count += if tapered || row % 2 == 0 { -1 } else { 1 };
    }
}

fn add_log(out: &mut Vec<PropVertex>, rng: &mut Rng, l: &Log) {
    let (r, half) = (l.r, l.len * 0.5);
    let at = |p: Vec3| l.basis * p + l.pos;
    let taper = r * rng.randf_range(0.8, 0.92);
    let bow_angle = rng.randf_range(0.0, PI);
    let bow = Vec3::new(bow_angle.cos(), bow_angle.sin(), 0.0) * l.len * rng.randf_range(0.004, 0.015);
    let wobble = rng.randf_range(0.0, TAU);
    let bark = lerp3(BARK, [0.50, 0.44, 0.38], rng.randf() * 0.6);
    let wood = lerp3(SAPWOOD, [0.95, 0.80, 0.60], rng.randf() * 0.5);
    let mut rings = Vec::new();
    for j in 0..=LOG_SEGMENTS {
        let t = j as f32 / LOG_SEGMENTS as f32;
        let centre = bow * (PI * t).sin() + Vec3::new(0.0, 0.0, -half + (half + half) * t);
        let ring: Vec<Vec3> = (0..=LOG_SIDES)
            .map(|i| {
                let a = TAU * i as f32 / LOG_SIDES as f32;
                let lump = 1.0 + 0.05 * (a * 3.0 + wobble + t * 7.0).sin() * (PI * t).sin();
                centre + Vec3::new(a.cos(), a.sin(), 0.0) * (r + (taper - r) * t) * lump
            })
            .collect();
        rings.push(ring);
    }
    let push = |out: &mut Vec<PropVertex>, p: Vec3, uv: [f32; 2], c: [f32; 3], end: f32| {
        let w = at(p);
        out.push(PropVertex { pos: w.to_array(), uv, color: [c[0], c[1], c[2], 1.0], extra: [end, r, w.y] });
    };
    for j in 0..LOG_SEGMENTS {
        for i in 0..LOG_SIDES {
            for (qj, qi) in [(j, i), (j, i + 1), (j + 1, i + 1), (j, i), (j + 1, i + 1), (j + 1, i)] {
                let uv = [qi as f32 / LOG_SIDES as f32, qj as f32 / LOG_SEGMENTS as f32 * l.len];
                push(out, rings[qj][qi], uv, bark, 0.0);
            }
        }
    }
    for i in 0..LOG_SIDES {
        let dir = |k: usize| {
            let a = TAU * k as f32 / LOG_SIDES as f32;
            Vec3::new(a.cos(), a.sin(), 0.0)
        };
        for (rad, z) in [(r, -half), (taper, half)] {
            let bands = [(0.0, HEARTWOOD), (0.45, wood), (0.88, wood), (0.88, bark), (1.0, bark)];
            for b in 0..bands.len() - 1 {
                let (ri, ro) = (bands[b].0, bands[b + 1].0);
                if ro <= ri {
                    continue;
                }
                let (ci, co) = (bands[b].1, bands[b + 1].1);
                let (d0, d1) = (dir(i), dir(i + 1));
                for (d, c) in [(d0 * ri, ci), (d1 * ri, ci), (d1 * ro, co), (d0 * ri, ci), (d1 * ro, co), (d0 * ro, co)] {
                    push(out, Vec3::new(0.0, 0.0, z) + d * rad, [d.x * rad, d.y * rad], c, 1.0);
                }
            }
        }
    }
}

/// One roadside pile as LogPile.build (seed, style 0 stack or 1 tapered, rows, logs in the bottom row, sections), in the pile's own space: origin on the ground at its centre, logs along z. `place` is a 3x4 row-major transform into the world.
pub fn log_pile(seed: i64, tapered: bool, rows: i32, base: i32, length: f32, r: f32, sections: i32, place: &[[f32; 4]; 3]) -> Vec<PropVertex> {
    let mut rng = Rng::new(seed as u64);
    let mut logs = Vec::new();
    let width = base as f32 * r * 2.05 + 0.3;
    for s in 0..sections {
        stack(&mut rng, &mut logs, tapered, rows, base, length, r, (s as f32 - (sections - 1) as f32 * 0.5) * width);
    }
    let mut out = Vec::new();
    for l in &logs {
        add_log(&mut out, &mut rng, l);
    }
    for v in &mut out {
        let p = [v.pos[0], v.pos[1], v.pos[2], 1.0];
        v.pos = place.map(|row| row.iter().zip(p).map(|(a, b)| a * b).sum());
    }
    out
}

fn obelisk(tint: [f32; 3]) -> Vec<PropVertex> {
    let (w, d) = (BEACON_WIDTH * 0.5, BEACON_DEPTH * 0.5);
    let top = [Vec3::new(-w, BEACON_BODY, -d), Vec3::new(w, BEACON_BODY, -d), Vec3::new(w, BEACON_BODY, d), Vec3::new(-w, BEACON_BODY, d)];
    let bot = [Vec3::new(-w, 0.0, -d), Vec3::new(w, 0.0, -d), Vec3::new(w, 0.0, d), Vec3::new(-w, 0.0, d)];
    let tip = Vec3::new(0.0, -BEACON_TIP, 0.0);
    let mut tris = vec![[top[0], top[1], top[2]], [top[0], top[2], top[3]]];
    for i in 0..4 {
        let j = (i + 1) % 4;
        tris.push([top[i], top[j], bot[j]]);
        tris.push([top[i], bot[j], bot[i]]);
        tris.push([bot[i], bot[j], tip]);
    }
    let light = Vec3::new(0.5, 0.7, 0.3).normalize();
    let mut out = Vec::new();
    for [a, b, c] in tris {
        let mut n = (b - a).cross(c - a).normalize();
        if n.dot(a - Vec3::new(0.0, BEACON_BODY * 0.5, 0.0)) <= 0.0 {
            n = -n;
        }
        let k = (n.dot(light) * 0.5 + 0.5).clamp(0.0, 1.0);
        let col = [tint[0] + 0.16 * k, tint[1] + 0.16 * k, tint[2] + 0.18 * k];
        for p in [a, b, c] {
            out.push(vertex(p, [0.0; 2], col));
        }
    }
    out
}

/// The leaf noise the fences and hedges are drawn with, as LevelFences._leaf_texture.
fn leaf_pixels() -> Vec<u8> {
    let mut px = Vec::new();
    for y in 0..32 {
        for x in 0..32 {
            let h = hash(x as f64 * 1.7, y as f64 * 2.3);
            let g = ((0.55 + 0.45 * h * h) * 255.0).round() as u8;
            px.extend([g, g, g, 255]);
        }
    }
    px
}

/// One mesh cell of stock netting: a wire down the left edge and eight across, closer together near the ground.
fn net_pixels() -> Vec<u8> {
    let mut px = vec![255u8; 16 * 128 * 4];
    for y in 0..128 {
        let wire = [0, 8, 20, 36, 56, 80, 108, 127].contains(&(127 - y));
        for x in 0..16 {
            if !wire && x != 0 {
                px[(y * 16 + x) * 4 + 3] = 0;
            }
        }
    }
    px
}

/// Appends the box-filtered mip chain after the base level, as Image.generate_mipmaps.
fn with_mips(name: &str, w: usize, h: usize, base: Vec<u8>) -> Texture {
    let mut all = base.clone();
    let (mut cur, mut cw, mut ch, mut levels) = (base, w, h, 0);
    while cw > 1 || ch > 1 {
        let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let mut sum = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        sum += cur[((y * 2 + dy).min(ch - 1) * cw + (x * 2 + dx).min(cw - 1)) * 4 + c] as u32;
                    }
                    next[(y * nw + x) * 4 + c] = ((sum + 2) / 4) as u8;
                }
            }
        }
        all.extend(&next);
        (cur, cw, ch, levels) = (next, nw, nh, levels + 1);
    }
    let mut t = Texture::rgba8(name, w as i64, h as i64, all);
    t.mipmaps = levels + 1;
    t
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    eye_fog_end: [f32; 4],
    fog: [f32; 4],
    light: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SurfaceUniform {
    mode: [f32; 4],
}

struct Draw {
    surface: usize,
    vertices: wgpu::Buffer,
    count: u32,
    instances: wgpu::Buffer,
    instance_count: u32,
    bounds: Option<([f32; 3], f32, f32)>,
    spots: Vec<[f32; 3]>,
    crowd: bool,
}

pub struct Props {
    pipeline: wgpu::RenderPipeline,
    frame: wgpu::Buffer,
    frame_bg: wgpu::BindGroup,
    surfaces: Vec<wgpu::BindGroup>,
    draws: Vec<Draw>,
    visible: Vec<bool>,
    arrow: Option<usize>,
    stock_first: usize,
    stock_hidden: Vec<bool>,
    seconds: Cell<f32>,
    fog: Cell<[[f32; 4]; 3]>,
    _textures: Vec<wgpu::Texture>,
}

fn buffer(device: &wgpu::Device, label: &str, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size.max(4), usage, mapped_at_creation: false })
}

impl Props {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, source: &PropsSource) -> Result<Props, String> {
        let stages = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: stages,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("props frame"), entries: &[uniform(0)] });
        let surface_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("props surface"),
            entries: &[
                uniform(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let frame = buffer(device, "props frame", wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, FRAME_BYTES as u64);
        let frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("props frame"),
            layout: &frame_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: frame.as_entire_binding() }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white = Texture::rgba8("props white", 1, 1, vec![255; 4]);
        let pictures = [
            with_mips("fence leaf", 32, 32, leaf_pixels()),
            white.clone(),
            white,
            with_mips("fence net", 16, 128, net_pixels()),
            Texture::rgba8("props white", 1, 1, vec![255; 4]),
        ];
        let modes = [[0.0, 0.0, 0.0, 0.0], [2.0, 0.0, LOG_BASE_DARK, LOG_BASE_HEIGHT_M], [1.0, 0.0, 0.0, 0.0], [0.0, 0.25, 0.0, 0.0], [3.0, 0.0, 0.0, 0.0]];
        let mut textures = Vec::new();
        let mut surfaces = Vec::new();
        let atlas_modes = source.atlases.iter().map(|_| [4.0, 0.0, 0.0, 0.0]);
        for (picture, mode) in pictures.iter().chain(&source.atlases).zip(modes.into_iter().chain(atlas_modes)) {
            let texture = upload_rgba8(device, queue, picture)?;
            let view = texture.create_view(&Default::default());
            let buf = buffer(device, "props surface", wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, 16);
            queue.write_buffer(&buf, 0, cast_slice(&[SurfaceUniform { mode }]));
            surfaces.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("props surface"),
                layout: &surface_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            }));
            textures.push(texture);
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("props"), source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/props.wgsl").into()) });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("props"), bind_group_layouts: &[&frame_bgl, &surface_bgl], push_constant_ranges: &[] });
        let attr = |location, offset, format| wgpu::VertexAttribute { format, offset, shader_location: location };
        let f32x = |n: u32| match n {
            2 => wgpu::VertexFormat::Float32x2,
            3 => wgpu::VertexFormat::Float32x3,
            _ => wgpu::VertexFormat::Float32x4,
        };
        let vertex_attrs = [attr(0, 0, f32x(3)), attr(1, 12, f32x(2)), attr(2, 20, f32x(4)), attr(3, 36, f32x(3))];
        let instance_attrs = [attr(4, 0, f32x(4)), attr(5, 16, f32x(4)), attr(6, 32, f32x(4))];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("props"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Vertex, attributes: &vertex_attrs },
                    wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Instance, attributes: &instance_attrs },
                ],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: true, depth_compare: wgpu::CompareFunction::Less, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });

        let rows_identity: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
        let mut draws = Vec::new();
        let mut make = |vertices: &[PropVertex], surface: Surface, bounds: Option<([f32; 3], f32, f32)>, spots: Vec<[f32; 3]>, crowd: bool| {
            let vb = buffer(device, "props vertices", usage, std::mem::size_of_val(vertices) as u64);
            queue.write_buffer(&vb, 0, cast_slice(vertices));
            let n = if crowd { 0 } else { spots.len().max(1) };
            let ib = buffer(device, "props instances", usage, if crowd { CROWD_CAPACITY } else { n } as u64 * 48);
            if spots.is_empty() {
                queue.write_buffer(&ib, 0, cast_slice(&rows_identity));
            }
            draws.push(Draw { surface: surface as usize, vertices: vb, count: vertices.len() as u32, instances: ib, instance_count: n as u32, bounds, spots, crowd });
        };
        for m in &source.meshes {
            make(&m.vertices, m.surface, Some((m.center, m.radius, m.range_end)), Vec::new(), false);
        }
        for b in &source.beacons {
            make(&obelisk(b.tint), Surface::Plain, None, b.spots.clone(), false);
        }
        for m in &source.crowd {
            make(m, Surface::Crowd, None, Vec::new(), true);
        }
        let arrow = (!source.arrow.is_empty()).then_some(source.meshes.len() + source.beacons.len() + source.crowd.len());
        if arrow.is_some() {
            make(&source.arrow, Surface::Plain, None, Vec::new(), true);
        }
        let stock_first = source.meshes.len() + source.beacons.len() + source.crowd.len() + arrow.is_some() as usize;
        for m in &source.stock {
            make(&m.vertices, m.surface, Some((m.center, m.radius, m.range_end)), Vec::new(), false);
        }
        for (d, m) in draws[stock_first..].iter_mut().zip(&source.stock) {
            if let Some(a) = m.atlas {
                d.surface = SURFACES.len() + a;
            }
        }
        let n = draws.len();
        Ok(Props {
            arrow,
            stock_first,
            stock_hidden: vec![false; source.stock.len()],
            pipeline,
            frame,
            frame_bg,
            surfaces,
            draws,
            visible: vec![true; n],
            seconds: Cell::new(0.0),
            fog: Cell::new([[1.0, 1.0, 1.0, 0.0], [0.58, 0.62, 0.64, 1500.0], [1.5, 0.0, 0.0, 0.0]]),
            _textures: textures,
        })
    }

    /// Takes the world light, fog and clock from the shared params table (see `params.rs`).
    pub fn set_params(&self, params: &[[f32; 4]]) {
        if params.len() > 8 {
            self.fog.set([params[6], params[7], params[8]]);
            self.seconds.set(params[3][3]);
        }
    }

    /// Writes this frame's camera and fog, poses the beacons and picks the meshes in range and view.
    pub fn upload(&mut self, queue: &wgpu::Queue, camera: &Camera) {
        let eye = Vec3::new(camera.pos_radius[0], camera.pos_radius[1], camera.pos_radius[2]);
        let (fog, seconds) = (self.fog.get(), self.seconds.get());
        let u = FrameUniform {
            view_proj: camera.view_proj,
            eye_fog_end: [eye.x, eye.y, eye.z, fog[1][3]],
            fog: [fog[1][0], fog[1][1], fog[1][2], fog[2][0]],
            light: [fog[0][0], fog[0][1], fog[0][2], 0.0],
        };
        queue.write_buffer(&self.frame, 0, cast_slice(&[u]));
        let (s, c) = (seconds * BEACON_SPIN).sin_cos();
        for (i, (d, show)) in self.draws.iter().zip(&mut self.visible).enumerate() {
            if self.stock_hidden.get(i.wrapping_sub(self.stock_first)).copied().unwrap_or(false) {
                *show = false;
                continue;
            }
            *show = match d.bounds {
                Some((center, radius, range_end)) => {
                    let c = Vec3::from(center);
                    c.distance(eye) - radius < range_end && camera.planes.iter().all(|p| p[0] * c.x + p[1] * c.y + p[2] * c.z + p[3] > -radius)
                }
                None => !d.spots.is_empty() || (d.crowd && d.instance_count > 0),
            };
            if d.spots.is_empty() {
                continue;
            }
            let rows: Vec<f32> = d
                .spots
                .iter()
                .enumerate()
                .flat_map(|(i, p)| {
                    let y = p[1] + ((seconds * BEACON_BOB_HZ + i as f32 * 0.37) * TAU).sin() * BEACON_BOB_M;
                    [c, 0.0, s, p[0], 0.0, 1.0, 0.0, y, -s, 0.0, c, p[2]]
                })
                .collect();
            queue.write_buffer(&d.instances, 0, cast_slice(&rows));
        }
    }

    /// Poses the crowd: `rows[model]` holds one 12-float affine row set per person of that model.
    pub fn set_crowd(&mut self, queue: &wgpu::Queue, rows: &[Vec<f32>]) {
        for (d, rows) in self.draws.iter_mut().enumerate().filter(|(i, d)| d.crowd && Some(*i) != self.arrow).map(|(_, d)| d).zip(rows) {
            let n = (rows.len() / 12).min(CROWD_CAPACITY);
            d.instance_count = n as u32;
            if n > 0 {
                queue.write_buffer(&d.instances, 0, cast_slice(&rows[..n * 12]));
            }
        }
    }

    /// Hides the for-sale cars marked in `hidden` (by `PropsSource::stock` order).
    pub fn set_stock_hidden(&mut self, hidden: &[bool]) {
        self.stock_hidden.clear();
        self.stock_hidden.extend_from_slice(hidden);
    }

    /// Places the sat-nav arrow (12 floats of affine rows), or hides it with `None`.
    pub fn set_arrow(&mut self, queue: &wgpu::Queue, rows: Option<[f32; 12]>) {
        let Some(d) = self.arrow.and_then(|i| self.draws.get_mut(i)) else { return };
        d.instance_count = rows.is_some() as u32;
        if let Some(r) = rows {
            queue.write_buffer(&d.instances, 0, cast_slice(&r));
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.frame_bg, &[]);
        for (surface, bind_group) in self.surfaces.iter().enumerate() {
            pass.set_bind_group(1, bind_group, &[]);
            for (d, _) in self.draws.iter().zip(&self.visible).filter(|(d, show)| **show && d.surface == surface) {
                pass.set_vertex_buffer(0, d.vertices.slice(..));
                pass.set_vertex_buffer(1, d.instances.slice(..));
                pass.draw(0..d.count, 0..d.instance_count);
            }
        }
    }

    /// Draws that would be issued for the last `upload`: the cost the renderer reports.
    pub fn draw_count(&self) -> usize {
        self.visible.iter().filter(|v| **v).count()
    }
}

/// The beacon point's height over the ground: the obelisk's tip hovers `BEACON_HOVER` above it.
pub fn beacon_spot(x: f32, ground: f32, z: f32) -> [f32; 3] {
    [x, ground + BEACON_HOVER + BEACON_TIP, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [[f32; 4]; 3] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

    fn flat(_: f32, _: f32) -> f32 {
        0.0
    }

    #[test]
    fn a_fence_makes_one_solid_and_one_net_mesh_however_many_spans() {
        let line = (false, vec![[0.0, 0.0], [30.0, 0.0], [30.0, 30.0]]);
        let meshes = fences(&[line], &flat, &|_, _| true, 500.0);
        assert_eq!(meshes.iter().filter(|m| m.surface == Surface::Leaf).count(), 1);
        assert_eq!(meshes.iter().filter(|m| m.surface == Surface::Net).count(), 1);
    }

    #[test]
    fn spans_near_a_road_are_left_out() {
        let line = (false, vec![[0.0, 0.0], [20.0, 0.0]]);
        assert!(fences(&[line], &flat, &|_, _| false, 500.0).is_empty());
    }

    #[test]
    fn hedges_are_rings_of_quads_and_stay_in_their_chunk_cells() {
        let hedge = (true, vec![[0.0, 0.0], [10.0, 0.0]]);
        let meshes = fences(&[hedge], &flat, &|_, _| true, 500.0);
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].vertices.len() % 6, 0);
        assert!(meshes[0].vertices.iter().all(|v| v.pos[1] > -0.2));
    }

    #[test]
    fn road_clearance_adds_a_margin_to_the_half_width() {
        assert!(clear_of_road(5.0, 2.0));
        assert!(!clear_of_road(2.5, 2.0));
    }

    #[test]
    fn log_pile_is_deterministic_and_stands_on_the_ground() {
        let a = log_pile(3, false, 4, 7, 4.0, 0.16, 1, &IDENTITY);
        let b = log_pile(3, false, 4, 7, 4.0, 0.16, 1, &IDENTITY);
        assert_eq!(bytemuck::cast_slice::<_, u8>(&a), bytemuck::cast_slice::<_, u8>(&b));
        assert!(a.iter().all(|v| v.pos[1] > -0.05 && v.extra[2] == v.pos[1]));
    }

    #[test]
    fn log_pile_follows_its_placement() {
        let up = [[1.0, 0.0, 0.0, 10.0], [0.0, 1.0, 0.0, 5.0], [0.0, 0.0, 1.0, -2.0]];
        let a = log_pile(1, true, 3, 5, 4.0, 0.16, 2, &IDENTITY);
        let b = log_pile(1, true, 3, 5, 4.0, 0.16, 2, &up);
        assert!((b[0].pos[0] - a[0].pos[0] - 10.0).abs() < 1e-4 && (b[0].extra[2] - a[0].extra[2]).abs() < 1e-6);
    }

    #[test]
    fn obelisk_is_flat_shaded_triangles() {
        let v = obelisk([0.5, 0.5, 0.5]);
        assert_eq!(v.len(), 14 * 3);
    }

    #[test]
    fn mip_chain_ends_at_one_texel() {
        let t = with_mips("t", 16, 4, vec![255; 16 * 4 * 4]);
        assert_eq!(t.mipmaps, 5);
        assert_eq!(t.pixels.len(), (64 + 16 + 4 + 2 + 1) * 4);
    }

    #[test]
    fn beacons_hover_above_ground() {
        assert!(beacon_spot(0.0, 10.0, 0.0)[1] > 10.0);
    }
}
