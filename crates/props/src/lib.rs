//! The CPU half of the level's hand-built props (fences, hedges, log piles): vertex meshes with no GPU code, shared by the renderer and the browser labs.

use bytemuck::{Pod, Zeroable};
use gdcompat::Rng;
use glam::{EulerRot, Mat3, Vec2, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

mod lod;
mod log_pile;
pub use lod::{big_parts, level_for, PART_ERRORS_M};
pub use log_pile::{LogPile, RoadPoint};

const FENCE_CHUNK_M: f32 = 250.0;
const POST_STEP: f32 = 2.5;
const ROAD_CLEAR_M: f32 = 0.75;
const HEDGE_STEP: f32 = 1.0;
const NET_CELL_M: f32 = 40.0;
const NET_DRAW_M: f32 = 60.0;
const POST_COL: [f32; 3] = [0.42, 0.36, 0.28];
const NET_COL: [f32; 3] = [0.36, 0.37, 0.36];
const HEDGE_BASE: [f32; 3] = [0.294, 0.368, 0.197];
const HEDGE_TIP: [f32; 3] = [0.379, 0.456, 0.253];
const HEDGE_LEAVES_PER_M: f32 = 4.0;
const HEDGE_COARSE_STEP: f32 = 4.0;
const FENCE_COARSE_ERROR_M: f32 = 0.35;
#[derive(Clone, Copy, Debug)]
pub struct LogDetail {
    pub sides: usize,
    pub segments: usize,
    pub error_m: f32,
}

pub const LOG_DETAIL: [LogDetail; 3] = [
    LogDetail { sides: 12, segments: 8, error_m: 0.0 },
    LogDetail { sides: 8, segments: 2, error_m: 0.03 },
    LogDetail { sides: 4, segments: 1, error_m: 0.11 },
];
const BARK: [f32; 3] = [0.42, 0.36, 0.30];
const SAPWOOD: [f32; 3] = [0.86, 0.62, 0.40];
const HEARTWOOD: [f32; 3] = [0.78, 0.50, 0.30];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Surface {
    Leaf,
    Bark,
    Plain,
    Net,
    Crowd,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct PropVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub extra: [f32; 3],
}

pub fn vertex(p: Vec3, uv: [f32; 2], c: [f32; 3]) -> PropVertex {
    PropVertex { pos: p.to_array(), uv, color: [c[0], c[1], c[2], 1.0], extra: [0.0; 3] }
}

pub struct PropMesh {
    pub surface: Surface,
    pub vertices: Vec<PropVertex>,
    pub center: [f32; 3],
    pub radius: f32,
    pub range_end: f32,
    pub atlas: Option<usize>,
    pub lods: Vec<(f32, Vec<PropVertex>)>,
}

impl PropMesh {
    pub fn new(surface: Surface, vertices: Vec<PropVertex>, range_end: f32) -> PropMesh {
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for v in &vertices {
            lo = lo.min(Vec3::from(v.pos));
            hi = hi.max(Vec3::from(v.pos));
        }
        let (center, radius) = if vertices.is_empty() { (Vec3::ZERO, 0.0) } else { ((lo + hi) / 2.0, (hi - lo).length() / 2.0) };
        PropMesh { surface, vertices, center: center.to_array(), radius, range_end, atlas: None, lods: Vec::new() }
    }
}

pub fn hash(x: f64, z: f64) -> f32 {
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
    coarse: bool,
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
            if self.coarse || !self.clear(posts[i]) || !(before || after || vertex[i]) {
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
            let n = (w[0].distance(w[1]) / if self.coarse { HEDGE_COARSE_STEP } else { HEDGE_STEP }).ceil() as usize;
            for k in 0..n {
                line.push(w[0].lerp(w[1], k as f32 / n as f32));
            }
        }
        line.push(*pts.last().unwrap());
        let last = line.len() - 1;
        let mut rings: Vec<[(Vec3, [f32; 3], f32); 7]> = Vec::new();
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
                let up = (offs[j][1] / height).min(1.0) * 0.8;
                let col = std::array::from_fn(|c| HEDGE_BASE[c] + (HEDGE_TIP[c] - HEDGE_BASE[c]) * up);
                (Vec3::new(p.x + o.x, y + offs[j][1], p.y + o.y), shade(col, 1.0 + (h - 0.5) * 0.16), offs[j][1] - 0.1)
            }));
        }
        let drawn: Vec<bool> = line.windows(2).map(|w| self.span_clear(w[0], w[1])).collect();
        for i in 0..last {
            if !drawn[i] {
                continue;
            }
            let out = self.solid.entry(cell((line[i] + line[i + 1]) / 2.0, FENCE_CHUNK_M)).or_default();
            let u0 = i as f32;
            let across: &[usize] = if self.coarse { &[0, 2, 4, 6] } else { &[0, 1, 2, 3, 4, 5, 6] };
            for w in across.windows(2) {
                let (j, next) = (w[0], w[1]);
                let (a0, b0, a1, b1) = (rings[i][j], rings[i][next], rings[i + 1][j], rings[i + 1][next]);
                let v0 = j as f32;
                let (u1, v1) = (u0 + 1.0, v0 + (next - j) as f32);
                let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
                let corner = [a0, a1, b1, b0];
                for k in [0, 1, 2, 0, 2, 3] {
                    out.push(hedge_vertex(corner[k], corner[k].1, uv[k]));
                }
            }
        }
        for end in 0..line.len() {
            let before = end > 0 && drawn[end - 1];
            let after = end < last && drawn[end];
            if before == after {
                continue;
            }
            let r = &rings[end];
            let span = if after { end } else { end - 1 };
            let out = self.solid.entry(cell((line[span] + line[span + 1]) / 2.0, FENCE_CHUNK_M)).or_default();
            for j in [[0, 1, 5, 6], [1, 2, 4, 5], [2, 3, 3, 4]] {
                let uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
                for k in [0, 1, 2, 0, 2, 3] {
                    out.push(hedge_vertex(r[j[k]], r[j[1]].1, uv[k]));
                }
            }
        }
    }
}

fn hedge_vertex((p, _, up): (Vec3, [f32; 3], f32), col: [f32; 3], uv: [f32; 2]) -> PropVertex {
    PropVertex { extra: [HEDGE_LEAVES_PER_M, up, 0.0], ..vertex(p, uv, col) }
}

pub fn fences(lines: &[(bool, Vec<[f32; 2]>)], height: &dyn Fn(f32, f32) -> f32, clear: &dyn Fn(f32, f32) -> bool, draw_m: f32) -> Vec<PropMesh> {
    let build = |coarse| {
        let mut f = Fences { height, clear, solid: Cells::new(), nets: Cells::new(), coarse };
        lay(&mut f, lines);
        f
    };
    let (f, mut far) = (build(false), build(true));
    let solid = f.solid.into_iter().map(|(cell, v)| {
        let mut mesh = PropMesh::new(Surface::Leaf, v, draw_m + FENCE_CHUNK_M * 0.71);
        mesh.lods = vec![(FENCE_COARSE_ERROR_M, far.solid.remove(&cell).unwrap_or_default())];
        mesh
    });
    let nets = f.nets.into_values().map(|v| PropMesh::new(Surface::Net, v, NET_DRAW_M + NET_CELL_M * 0.71));
    solid.chain(nets).filter(|m| !m.vertices.is_empty()).collect()
}

fn lay(f: &mut Fences, lines: &[(bool, Vec<[f32; 2]>)]) {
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
}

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

struct Stacks {
    tapered: bool,
    rows: i32,
    base: i32,
    sections: i32,
    length: f32,
    r: f32,
}

impl Stacks {
    fn section_width(&self) -> f32 {
        self.base as f32 * self.r * 2.05 + 0.3
    }
}

fn stack(rng: &mut Rng, logs: &mut Vec<Log>, s: &Stacks, x0: f32) {
    let &Stacks { tapered, rows, base, length, r, .. } = s;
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

fn add_log(out: &mut Vec<PropVertex>, rng: &mut Rng, l: &Log, (sides, segments): (usize, usize)) {
    let (r, half) = (l.r, l.len * 0.5);
    let at = |p: Vec3| l.basis * p + l.pos;
    let taper = r * rng.randf_range(0.8, 0.92);
    let bow_angle = rng.randf_range(0.0, PI);
    let bow = Vec3::new(bow_angle.cos(), bow_angle.sin(), 0.0) * l.len * rng.randf_range(0.004, 0.015);
    let wobble = rng.randf_range(0.0, TAU);
    let bark = lerp3(BARK, [0.50, 0.44, 0.38], rng.randf() * 0.6);
    let wood = lerp3(SAPWOOD, [0.95, 0.80, 0.60], rng.randf() * 0.5);
    let mut rings = Vec::new();
    for j in 0..=segments {
        let t = j as f32 / segments as f32;
        let centre = bow * (PI * t).sin() + Vec3::new(0.0, 0.0, -half + (half + half) * t);
        let ring: Vec<Vec3> = (0..=sides)
            .map(|i| {
                let a = TAU * i as f32 / sides as f32;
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
    for j in 0..segments {
        for i in 0..sides {
            for (qj, qi) in [(j, i), (j, i + 1), (j + 1, i + 1), (j, i), (j + 1, i + 1), (j + 1, i)] {
                let uv = [qi as f32 / sides as f32, qj as f32 / segments as f32 * l.len];
                push(out, rings[qj][qi], uv, bark, 0.0);
            }
        }
    }
    for i in 0..sides {
        let dir = |k: usize| {
            let a = TAU * k as f32 / sides as f32;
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

fn stacked_logs(seed: i64, stacks: &Stacks, place_3x4_rows: &[[f32; 4]; 3], detail: usize) -> Vec<PropVertex> {
    let mut rng = Rng::new(seed as u64);
    let mut logs = Vec::new();
    for s in 0..stacks.sections {
        stack(&mut rng, &mut logs, stacks, (s as f32 - (stacks.sections - 1) as f32 * 0.5) * stacks.section_width());
    }
    let level = LOG_DETAIL[detail.min(LOG_DETAIL.len() - 1)];
    let mut out = Vec::new();
    for l in &logs {
        add_log(&mut out, &mut rng, l, (level.sides, level.segments));
    }
    for v in &mut out {
        let p = [v.pos[0], v.pos[1], v.pos[2], 1.0];
        v.pos = place_3x4_rows.map(|row| row.iter().zip(p).map(|(a, b)| a * b).sum());
    }
    out
}

pub fn leaf_pixels() -> Vec<u8> {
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

pub fn net_pixels() -> Vec<u8> {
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

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [[f32; 4]; 3] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

    fn flat(_: f32, _: f32) -> f32 {
        0.0
    }

    fn stacks(tapered: bool, rows: i32, base: i32, sections: i32) -> Stacks {
        Stacks { tapered, rows, base, sections, length: 4.0, r: 0.16 }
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
    fn a_hedge_is_closed_wherever_it_stops_and_nowhere_else() {
        let caps = |clear: &dyn Fn(f32, f32) -> bool| -> Vec<i32> {
            let meshes = fences(&[(true, vec![[0.0, 0.0], [20.0, 0.0]])], &flat, clear, 500.0);
            let flat_across = meshes[0].vertices.chunks(3).filter(|t| t.iter().all(|v| v.pos[0] == t[0].pos[0]));
            flat_across.map(|t| t[0].pos[0].round() as i32).collect::<std::collections::BTreeSet<_>>().into_iter().collect()
        };
        assert_eq!(caps(&|_, _| true), [0, 20]);
        assert_eq!(caps(&|x, _| (x - 10.0).abs() > 3.5), [0, 6, 14, 20], "both sides of a road crossing");
        assert_eq!(caps(&|x, _| (x - 0.5).abs() > 0.4), [1, 20], "no cap left standing beside an undrawn first span");
    }

    #[test]
    fn road_clearance_adds_a_margin_to_the_half_width() {
        assert!(clear_of_road(5.0, 2.0));
        assert!(!clear_of_road(2.5, 2.0));
    }

    #[test]
    fn log_pile_is_deterministic_and_stands_on_the_ground() {
        let a = stacked_logs(3, &stacks(false, 4, 7, 1), &IDENTITY, 0);
        let b = stacked_logs(3, &stacks(false, 4, 7, 1), &IDENTITY, 0);
        assert_eq!(bytemuck::cast_slice::<_, u8>(&a), bytemuck::cast_slice::<_, u8>(&b));
        assert!(a.iter().all(|v| v.pos[1] > -0.05 && v.extra[2] == v.pos[1]));
    }

    #[test]
    fn a_log_pile_detail_past_the_coarsest_level_uses_the_coarsest() {
        let coarsest = LOG_DETAIL.len() - 1;
        let a = stacked_logs(2, &stacks(false, 3, 5, 1), &IDENTITY, coarsest);
        let b = stacked_logs(2, &stacks(false, 3, 5, 1), &IDENTITY, usize::MAX);
        assert_eq!(bytemuck::cast_slice::<_, u8>(&a), bytemuck::cast_slice::<_, u8>(&b));
    }

    #[test]
    fn log_pile_follows_its_placement() {
        let up = [[1.0, 0.0, 0.0, 10.0], [0.0, 1.0, 0.0, 5.0], [0.0, 0.0, 1.0, -2.0]];
        let a = stacked_logs(1, &stacks(true, 3, 5, 2), &IDENTITY, 0);
        let b = stacked_logs(1, &stacks(true, 3, 5, 2), &up, 0);
        assert!((b[0].pos[0] - a[0].pos[0] - 10.0).abs() < 1e-4 && (b[0].extra[2] - a[0].extra[2]).abs() < 1e-6);
    }
}
