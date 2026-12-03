//! Tree visibility along the road, rendered on the CPU: the same views as tools/bake_level.gd, with an exact ID buffer instead of a colour readback.

use assets::bake::LevelBake;
use assets::manifest::sha256;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub const EVERY: usize = 4;
pub const VIEW_PX: usize = 384;
const SIDES: [f32; 3] = [-1.0, 0.0, 1.0];
const SIDE_M: f32 = 3.0;
const EYES: [f32; 2] = [1.2, 3.0];
const NEAR: f32 = 0.3;
// The ground hides trees as if it were this much lower, so a tree it only just covers is still drawn.
const GROUND_SLACK_M: f32 = 0.5;
const STAR_CARDS: usize = 6;
const CHUNK: usize = 16;
const SI: i64 = 256;
const SUB: f32 = SI as f32;

/// A tree sheet's alpha channel, row-major, top row first.
pub struct AlphaMask {
    pub width: usize,
    pub height: usize,
    pub alpha: Vec<u8>,
}

#[derive(Clone, Copy)]
struct V {
    x: f32,
    y: f32,
    z: f32,
    u: f32,
    v: f32,
}

struct Scene<'a> {
    b: &'a LevelBake,
    half: f32,
    tile_n: usize,
    tile_sphere: Vec<[f32; 4]>,
    tree_sphere: Vec<[f32; 4]>,
    masks: Vec<Option<AlphaMask>>,
    gcell: f32,
}

struct Ground {
    lo: [f32; 2],
    hi: [f32; 2],
    nx: usize,
    nz: usize,
    g: Vec<f32>,
    chunks: Vec<(usize, usize, [f32; 4])>,
}

fn height(b: &LevelBake, x: f32, z: f32) -> f32 {
    let (x, z) = (x as f64, z as f64);
    let n = b.n;
    let cell = b.size / (n - 1) as f64;
    let at = |ix: i64, iz: i64| {
        let o = ((iz.clamp(0, n - 1) * n + ix.clamp(0, n - 1)) * 2) as usize;
        b.height_base + u16::from_le_bytes([b.heights[o], b.heights[o + 1]]) as f64 / 100.0
    };
    let fc = ((x + b.size / 2.0) / cell).clamp(0.0, n as f64 - 1.0);
    let fr = ((z + b.size / 2.0) / cell).clamp(0.0, n as f64 - 1.0);
    let c = (fc as i64).min(n - 2);
    let r = (fr as i64).min(n - 2);
    let (u, v) = (fc - c as f64, fr - r as f64);
    let l = |a: f64, b: f64, t: f64| a + (b - a) * t;
    l(l(at(c, r), at(c + 1, r), u), l(at(c, r + 1), at(c + 1, r + 1), u), v) as f32
}

impl<'a> Scene<'a> {
    fn new(b: &'a LevelBake, tree_alpha: &dyn Fn(&str) -> Option<AlphaMask>) -> Scene<'a> {
        let half = (b.size / 2.0) as f32;
        let tile_n = b.tree_tile_n as usize;
        let count = b.tree_kind.len();
        let mut tree_sphere = Vec::with_capacity(count);
        for i in 0..count {
            let m = &b.tree_xf[i * 12..i * 12 + 12];
            let len = |a: f32, c: f32, d: f32| (a * a + c * c + d * d).sqrt();
            let r = 0.5 * (len(m[0], m[4], m[8]) + len(m[1], m[5], m[9]) + len(m[2], m[6], m[10]));
            tree_sphere.push([m[3] + 0.5 * m[1], m[7] + 0.5 * m[5], m[11] + 0.5 * m[9], r]);
        }
        let mut tile_sphere = vec![[0.0, 0.0, 0.0, -1.0]; tile_n * tile_n];
        for t in 0..tile_n * tile_n {
            let (lo, hi) = (b.tree_tile_first[t] as usize, b.tree_tile_first[t + 1] as usize);
            if lo == hi {
                continue;
            }
            let mut mn = [f32::MAX; 3];
            let mut mx = [f32::MIN; 3];
            for s in &tree_sphere[lo..hi] {
                for k in 0..3 {
                    mn[k] = mn[k].min(s[k] - s[3]);
                    mx[k] = mx[k].max(s[k] + s[3]);
                }
            }
            let c = [(mn[0] + mx[0]) / 2.0, (mn[1] + mx[1]) / 2.0, (mn[2] + mx[2]) / 2.0];
            let r = (((mx[0] - mn[0]).powi(2) + (mx[1] - mn[1]).powi(2) + (mx[2] - mn[2]).powi(2)).sqrt()) / 2.0;
            tile_sphere[t] = [c[0], c[1], c[2], r];
        }
        let gcell = if b.size <= 1000.0 { b.step as f32 } else { 3.0 };
        let masks = b.tree_kinds.iter().map(|k| tree_alpha(k)).collect();
        Scene { b, half, tile_n, tile_sphere, tree_sphere, masks, gcell }
    }
}


impl Ground {
    fn new(s: &Scene, centre: [f32; 2], reach: f32) -> Ground {
        let b = s.b;
        let lo = [(centre[0] - reach).max(-s.half), (centre[1] - reach).max(-s.half)];
        let hi = [(centre[0] + reach).min(s.half), (centre[1] + reach).min(s.half)];
        let cell = s.gcell;
        let nx = ((hi[0] - lo[0]) / cell).ceil() as usize + 1;
        let nz = ((hi[1] - lo[1]) / cell).ceil() as usize + 1;
        let mut g = vec![0.0; nx * nz];
        for z in 0..nz {
            for x in 0..nx {
                g[z * nx + x] = height(b, (lo[0] + x as f32 * cell).min(hi[0]), (lo[1] + z as f32 * cell).min(hi[1])) - GROUND_SLACK_M;
            }
        }
        let mut gr = Ground { lo, hi, nx, nz, g, chunks: Vec::new() };
        for cz in 0..(nz - 1).div_ceil(CHUNK) {
            for cx in 0..(nx - 1).div_ceil(CHUNK) {
                let (x0, x1) = (cx * CHUNK, ((cx + 1) * CHUNK).min(nx - 1));
                let (z0, z1) = (cz * CHUNK, ((cz + 1) * CHUNK).min(nz - 1));
                let (mut ylo, mut yhi) = (f32::MAX, f32::MIN);
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        ylo = ylo.min(gr.g[z * nx + x]);
                        yhi = yhi.max(gr.g[z * nx + x]);
                    }
                }
                let (wx0, wz0) = gr.pos(x0, z0, cell);
                let (wx1, wz1) = gr.pos(x1, z1, cell);
                let r = ((wx1 - wx0).powi(2) + (wz1 - wz0).powi(2) + (yhi - ylo).powi(2)).sqrt() / 2.0 + 0.01;
                gr.chunks.push((cx, cz, [(wx0 + wx1) / 2.0, (ylo + yhi) / 2.0, (wz0 + wz1) / 2.0, r]));
            }
        }
        gr
    }

    fn pos(&self, x: usize, z: usize, cell: f32) -> (f32, f32) {
        ((self.lo[0] + x as f32 * cell).min(self.hi[0]), (self.lo[1] + z as f32 * cell).min(self.hi[1]))
    }
}

struct View {
    depth: Vec<f32>,
    id: Vec<u32>,
    far: f32,
}

fn snap(v: f32) -> i64 {
    (v * SUB).round() as i64
}

impl View {
    fn clear(&mut self) {
        self.depth.fill(self.far);
        self.id.fill(0);
    }

    fn tri(&mut self, tri: [V; 3], cull: bool, mask: Option<&AlphaMask>, card: usize, id: u32) {
        let near = tri.iter().filter(|p| p.z >= NEAR).count();
        if near == 0 || tri.iter().all(|p| p.x > p.z) || tri.iter().all(|p| -p.x > p.z) || tri.iter().all(|p| p.y > p.z) || tri.iter().all(|p| -p.y > p.z) {
            return;
        }
        if near == 3 {
            self.raster(tri, cull, mask, card, id);
            return;
        }
        let mut poly = [tri[0]; 4];
        let mut n = 0;
        for i in 0..3 {
            let (a, b) = (tri[i], tri[(i + 1) % 3]);
            if a.z >= NEAR {
                poly[n] = a;
                n += 1;
            }
            if (a.z >= NEAR) != (b.z >= NEAR) {
                let t = (NEAR - a.z) / (b.z - a.z);
                poly[n] = V { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, z: NEAR, u: a.u + (b.u - a.u) * t, v: a.v + (b.v - a.v) * t };
                n += 1;
            }
        }
        for k in 1..n - 1 {
            self.raster([poly[0], poly[k], poly[k + 1]], cull, mask, card, id);
        }
    }

    fn raster(&mut self, t: [V; 3], cull: bool, mask: Option<&AlphaMask>, card: usize, id: u32) {
        let h = VIEW_PX as f32 / 2.0;
        let mut p = [[0i64; 2]; 3];
        let mut iz = [0f32; 3];
        for k in 0..3 {
            let i = 1.0 / t[k].z;
            iz[k] = i;
            p[k] = [snap(h + t[k].x * i * h), snap(h - t[k].y * i * h)];
        }
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        if area == 0 || (cull && area < 0) {
            return;
        }
        let (mut t, mut p, mut iz) = (t, p, iz);
        let mut area = area;
        if area < 0 {
            t.swap(1, 2);
            p.swap(1, 2);
            iz.swap(1, 2);
            area = -area;
        }
        let x0 = (p.iter().map(|q| q[0]).min().unwrap() - SI / 2 + SI - 1).div_euclid(SI).max(0);
        let x1 = (p.iter().map(|q| q[0]).max().unwrap() - SI / 2).div_euclid(SI).min(VIEW_PX as i64 - 1);
        let y0 = (p.iter().map(|q| q[1]).min().unwrap() - SI / 2 + SI - 1).div_euclid(SI).max(0);
        let y1 = (p.iter().map(|q| q[1]).max().unwrap() - SI / 2).div_euclid(SI).min(VIEW_PX as i64 - 1);
        if x0 > x1 || y0 > y1 {
            return;
        }
        let edges: [(i64, i64, i64, i64, bool); 3] = std::array::from_fn(|k| {
            let (a, b) = (p[(k + 1) % 3], p[(k + 2) % 3]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            (a[0], a[1], dx, dy, dy < 0 || (dy == 0 && dx > 0))
        });
        let inv = 1.0 / area as f32;
        let uz: [f32; 3] = std::array::from_fn(|k| t[k].u * iz[k]);
        let vz: [f32; 3] = std::array::from_fn(|k| t[k].v * iz[k]);
        for y in y0..=y1 {
            let py = y * SI + SI / 2;
            for x in x0..=x1 {
                let px = x * SI + SI / 2;
                let mut e = [0i64; 3];
                let mut inside = true;
                for k in 0..3 {
                    let (ax, ay, dx, dy, tl) = edges[k];
                    e[k] = dx * (py - ay) - dy * (px - ax);
                    if e[k] < 0 || (e[k] == 0 && !tl) {
                        inside = false;
                        break;
                    }
                }
                if !inside {
                    continue;
                }
                let w = [e[0] as f32 * inv, e[1] as f32 * inv, e[2] as f32 * inv];
                let rz = w[0] * iz[0] + w[1] * iz[1] + w[2] * iz[2];
                let z = 1.0 / rz;
                let o = y as usize * VIEW_PX + x as usize;
                if !(z < self.depth[o]) {
                    continue;
                }
                if let Some(m) = mask {
                    let u = (w[0] * uz[0] + w[1] * uz[1] + w[2] * uz[2]) * z;
                    let v = (w[0] * vz[0] + w[1] * vz[1] + w[2] * vz[2]) * z;
                    let tu = (card as f32 + u) / STAR_CARDS as f32;
                    let tx = ((tu * m.width as f32) as usize).min(m.width - 1);
                    let ty = ((v * m.height as f32).max(0.0) as usize).min(m.height - 1);
                    if m.alpha[ty * m.width + tx] < 128 {
                        continue;
                    }
                }
                self.depth[o] = z;
                self.id[o] = id;
            }
        }
    }
}

struct Eye {
    r: [[f32; 3]; 3],
    t: [f32; 3],
}

impl Eye {
    fn new(e: [f32; 3], quarter: usize) -> Eye {
        let a = quarter as f32 * std::f32::consts::FRAC_PI_2;
        let (s, c) = (a.sin(), a.cos());
        let r = [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]];
        let t = std::array::from_fn(|j| -(r[j][0] * e[0] + r[j][1] * e[1] + r[j][2] * e[2]));
        Eye { r, t }
    }

    fn cam_dir(&self, d: [f32; 3]) -> [f32; 3] {
        let m = |j: usize| self.r[j][0] * d[0] + self.r[j][1] * d[1] + self.r[j][2] * d[2];
        [m(0), m(1), -m(2)]
    }

    fn cam(&self, w: [f32; 3]) -> [f32; 3] {
        let m = |j: usize| self.r[j][0] * w[0] + self.r[j][1] * w[1] + self.r[j][2] * w[2] + self.t[j];
        [m(0), m(1), -m(2)]
    }
}

fn render_view(s: &Scene, gr: &Ground, view: &mut View, eye: &Eye) {
    view.clear();
    let far = view.far;
    let vis = |c: &[f32; 4]| {
        let cc = eye.cam([c[0], c[1], c[2]]);
        let r = c[3] * 1.4143;
        cc[2] + c[3] >= NEAR && cc[2] - c[3] <= far && cc[2] - cc[0] >= -r && cc[2] + cc[0] >= -r && cc[2] - cc[1] >= -r && cc[2] + cc[1] >= -r
    };
    for &(cx, cz, ref sph) in &gr.chunks {
        if !vis(sph) {
            continue;
        }
        let (x0, x1) = (cx * CHUNK, ((cx + 1) * CHUNK).min(gr.nx - 1));
        let (z0, z1) = (cz * CHUNK, ((cz + 1) * CHUNK).min(gr.nz - 1));
        let (w, hh) = (x1 - x0 + 1, z1 - z0 + 1);
        let mut vs = Vec::with_capacity(w * hh);
        for z in z0..=z1 {
            for x in x0..=x1 {
                let (wx, wz) = gr.pos(x, z, s.gcell);
                let c = eye.cam([wx, gr.g[z * gr.nx + x], wz]);
                vs.push(V { x: c[0], y: c[1], z: c[2], u: 0.0, v: 0.0 });
            }
        }
        for z in 0..hh - 1 {
            for x in 0..w - 1 {
                let a = z * w + x;
                view.tri([vs[a], vs[a + w], vs[a + 1]], false, None, 0, 0);
                view.tri([vs[a + 1], vs[a + w], vs[a + w + 1]], false, None, 0, 0);
            }
        }
    }
    for t in 0..s.tile_n * s.tile_n {
        if s.tile_sphere[t][3] < 0.0 || !vis(&s.tile_sphere[t]) {
            continue;
        }
        for id in s.b.tree_tile_first[t] as usize..s.b.tree_tile_first[t + 1] as usize {
            if !vis(&s.tree_sphere[id]) {
                continue;
            }
            let m = &s.b.tree_xf[id * 12..id * 12 + 12];
            let col = |k: usize| eye.cam_dir([m[k], m[4 + k], m[8 + k]]);
            let o = eye.cam([m[3], m[7], m[11]]);
            let (c0, c1, c2) = (col(0), col(1), col(2));
            let mask = s.masks[s.b.tree_kind[id] as usize].as_ref();
            for card in 0..STAR_CARDS {
                let th = (card as f64 * 60.0).to_radians();
                let (ct, st) = (th.cos() as f32, th.sin() as f32);
                let vert = |u: f32, v: f32| {
                    let (lx, ly, lz) = (ct * (u - 0.5), 1.0 - v, -st * (u - 0.5));
                    V { x: c0[0] * lx + c1[0] * ly + c2[0] * lz + o[0], y: c0[1] * lx + c1[1] * ly + c2[1] * lz + o[1], z: c0[2] * lx + c1[2] * ly + c2[2] * lz + o[2], u, v }
                };
                let (a, b, c, d) = (vert(0.0, 0.0), vert(1.0, 0.0), vert(1.0, 1.0), vert(0.0, 1.0));
                view.tri([a, b, c], true, mask, card, id as u32 + 1);
                view.tri([a, c, d], true, mask, card, id as u32 + 1);
            }
        }
    }
}

fn tangent(b: &LevelBake, i: usize) -> [f32; 2] {
    let mut d = [1.0, 0.0];
    if i + 1 < b.sx.len() && b.sc[i + 1] == b.sc[i] {
        d = [b.sx[i + 1] - b.sx[i], b.sz[i + 1] - b.sz[i]];
    } else if i > 0 && b.sc[i - 1] == b.sc[i] {
        d = [b.sx[i] - b.sx[i - 1], b.sz[i] - b.sz[i - 1]];
    }
    let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if l > 0.0 { [d[0] / l, d[1] / l] } else { [1.0, 0.0] }
}

pub fn row_count(b: &LevelBake) -> usize {
    b.sx.len().div_ceil(EVERY)
}

const WINDOW_M: f32 = 200.0;

/// Which ground window each row is drawn in: the ground mesh is rebuilt, on a grid starting at the window's corner, once the viewpoint is 200 m from the last rebuild or a new road starts.
/// Windows never depend on how many rows other roads have, so editing one road leaves the others' windows alone.
fn windows(b: &LevelBake) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; row_count(b)];
    let mut at = [f32::INFINITY; 2];
    let mut chain = None;
    for (r, w) in out.iter_mut().enumerate() {
        let i = r * EVERY;
        let c = [b.sx[i], b.sz[i]];
        if chain != Some(b.sc[i]) || ((at[0] - c[0]).powi(2) + (at[1] - c[1]).powi(2)).sqrt() >= WINDOW_M {
            at = c;
            chain = Some(b.sc[i]);
        }
        *w = at;
    }
    out
}

/// `render` for just the listed rows, in the order given.
pub fn render_rows(b: &LevelBake, draw_m: f32, tree_alpha: &dyn Fn(&str) -> Option<AlphaMask>, rows: &[usize]) -> Result<Vec<Vec<i32>>, String> {
    let scene = Scene::new(b, tree_alpha);
    let win = windows(b);
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (k, &r) in rows.iter().enumerate() {
        match groups.last_mut() {
            Some(g) if win[rows[g[0]]] == win[r] => g.push(k),
            _ => groups.push(vec![k]),
        }
    }
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<(usize, Vec<i32>, usize)>> = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let reach = draw_m + 50.0;
    let corner_reach = draw_m * 3f32.sqrt() + 50.0;
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                let mut view = View { depth: vec![0.0; VIEW_PX * VIEW_PX], id: vec![0; VIEW_PX * VIEW_PX], far: draw_m };
                let mut stamp = vec![usize::MAX; b.tree_kind.len()];
                loop {
                    let gi = next.fetch_add(1, Ordering::Relaxed);
                    let Some(group) = groups.get(gi) else { break };
                    let ground = Ground::new(&scene, win[rows[group[0]]], draw_m + WINDOW_M + 50.0);
                    for &k in group {
                        let r = rows[k];
                        let i = r * EVERY;
                        let t = tangent(b, i);
                        let normal = [-t[1], t[0]];
                        let mut seen = Vec::new();
                        for side in SIDES {
                            let off = side * (b.sw[i] + SIDE_M);
                            let (px, pz) = (b.sx[i] + normal[0] * off, b.sz[i] + normal[1] * off);
                            for h in EYES {
                                for q in 0..4 {
                                                                        let eye = Eye::new([px, height(b, px, pz) + h, pz], q);
                                    render_view(&scene, &ground, &mut view, &eye);
                                    for &v in &view.id {
                                        if v != 0 && stamp[v as usize - 1] != r {
                                            stamp[v as usize - 1] = r;
                                            seen.push(v as usize - 1);
                                        }
                                    }
                                }
                            }
                        }
                        let mut ids = Vec::new();
                        let mut impossible = 0;
                        for id in seen {
                            let d = ((b.tree_xf[id * 12 + 3] - b.sx[i]).powi(2) + (b.tree_xf[id * 12 + 11] - b.sz[i]).powi(2)).sqrt();
                            if d > corner_reach {
                                impossible += 1;
                            }
                            if d <= reach {
                                ids.push(id as i32);
                            }
                        }
                        ids.sort_unstable();
                        out.lock().unwrap().push((k, ids, impossible));
                    }
                }
            });
        }
    });
    let mut all = out.into_inner().unwrap();
    all.sort_by_key(|e| e.0);
    let impossible: usize = all.iter().map(|e| e.2).sum();
    if impossible > 0 {
        return Err(format!("{impossible} trees were seen from further away than a view can reach, so the ids are corrupt"));
    }
    Ok(all.into_iter().map(|e| e.1).collect())
}

const BLOCK: usize = 64;

/// What a tree sheet's alpha contributes to a cache key.
fn kind_digest(kind: &str, mask: Option<AlphaMask>) -> String {
    let mut bytes = kind.as_bytes().to_vec();
    if let Some(m) = mask {
        bytes.extend((m.width as u64).to_le_bytes());
        bytes.extend((m.height as u64).to_le_bytes());
        bytes.extend(m.alpha);
    }
    sha256(&bytes)
}

/// One hash per BLOCK² square of the height grid, so a window's key can cover thousands of cells by hashing a few dozen block hashes.
fn height_blocks(b: &LevelBake) -> (usize, Vec<String>) {
    let n = b.n as usize;
    let nb = n.div_ceil(BLOCK);
    let mut out = Vec::with_capacity(nb * nb);
    for bz in 0..nb {
        for bx in 0..nb {
            let (x0, x1) = (bx * BLOCK, ((bx + 1) * BLOCK).min(n));
            let mut buf = Vec::new();
            for z in bz * BLOCK..((bz + 1) * BLOCK).min(n) {
                buf.extend_from_slice(&b.heights[(z * n + x0) * 2..(z * n + x1) * 2]);
            }
            out.push(sha256(&buf));
        }
    }
    (nb, out)
}

/// `render`, but each ground window (a run of rows drawn on the same ground) is reused from `dir` when nothing it can see has changed; otherwise it is rendered and saved there.
/// A window's key covers its viewpoints, the ground heights within reach and the trees within reach (by content, not id, so adding a tree elsewhere keeps it valid), and this file's source.
pub fn render_cached(b: &LevelBake, draw_m: f32, tree_alpha: &dyn Fn(&str) -> Option<AlphaMask>, dir: &Path) -> Result<Vec<Vec<i32>>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let total = row_count(b);
    let win = windows(b);
    let mut groups: Vec<std::ops::Range<usize>> = Vec::new();
    for r in 0..total {
        match groups.last_mut() {
            Some(g) if win[g.start] == win[r] => g.end = r + 1,
            _ => groups.push(r..r + 1),
        }
    }
    let code = sha256(include_str!("visibility.rs").as_bytes());
    let kinds: Vec<String> = b.tree_kinds.iter().map(|k| kind_digest(k, tree_alpha(k))).collect();
    let (nb, blocks) = height_blocks(b);
    let n = b.n as usize;
    let half = b.size / 2.0;
    let cell = b.size / (b.n - 1) as f64;
    let ground_reach = (draw_m + WINDOW_M + 50.0) as f64;
    let tree_reach = draw_m + 150.0;

    struct Group {
        key: String,
        candidates: Vec<usize>,
        cached: Option<Vec<Vec<i32>>>,
    }
    let mut info: Vec<Group> = Vec::with_capacity(groups.len());
    for g in &groups {
        let mut k = Vec::new();
        k.extend(code.as_bytes());
        for v in [draw_m as f64, b.size, b.height_base, b.step] {
            k.extend(v.to_bits().to_le_bytes());
        }
        k.extend(b.n.to_le_bytes());
        for w in win[g.start] {
            k.extend(w.to_bits().to_le_bytes());
        }
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for r in g.clone() {
            let i = r * EVERY;
            for v in [b.sx[i], b.sz[i], b.sw[i], tangent(b, i)[0], tangent(b, i)[1]] {
                k.extend(v.to_bits().to_le_bytes());
            }
            lo = [lo[0].min(b.sx[i]), lo[1].min(b.sz[i])];
            hi = [hi[0].max(b.sx[i]), hi[1].max(b.sz[i])];
        }
        let w = win[g.start];
        let span = |c: f32| {
            let a = (((c as f64 - ground_reach).max(-half) + half) / cell).floor().max(0.0) as usize;
            let z = (((c as f64 + ground_reach).min(half) + half) / cell).ceil().max(0.0) as usize;
            (a.saturating_sub(1) / BLOCK, ((z + 1).min(n - 1)) / BLOCK)
        };
        let ((bx0, bx1), (bz0, bz1)) = (span(w[0]), span(w[1]));
        for bz in bz0..=bz1.min(nb - 1) {
            for bx in bx0..=bx1.min(nb - 1) {
                k.extend(blocks[bz * nb + bx].as_bytes());
            }
        }
        let candidates: Vec<usize> = (0..b.tree_kind.len())
            .filter(|&id| {
                let (x, z) = (b.tree_xf[id * 12 + 3], b.tree_xf[id * 12 + 11]);
                x >= lo[0] - tree_reach && x <= hi[0] + tree_reach && z >= lo[1] - tree_reach && z <= hi[1] + tree_reach
            })
            .collect();
        for &id in &candidates {
            k.extend(kinds[b.tree_kind[id] as usize].as_bytes());
            for f in &b.tree_xf[id * 12..id * 12 + 12] {
                k.extend(f.to_bits().to_le_bytes());
            }
        }
        let key = sha256(&k)[..32].to_string();
        let cached = std::fs::read(dir.join(&key)).ok().and_then(|bytes| decode_rows(&bytes, g.len(), &candidates));
        info.push(Group { key, candidates, cached });
    }

    let missed: Vec<usize> = groups.iter().zip(&info).filter(|(_, i)| i.cached.is_none()).flat_map(|(g, _)| g.clone()).collect();
    eprintln!("visibility cache: {} of {} windows reused", groups.len() - groups.iter().zip(&info).filter(|(_, i)| i.cached.is_none()).count(), groups.len());
    let mut fresh = if missed.is_empty() { Vec::new() } else { render_rows(b, draw_m, tree_alpha, &missed)? }.into_iter();
    let mut out = Vec::with_capacity(total);
    for (g, i) in groups.iter().zip(&info) {
        match &i.cached {
            Some(rows) => out.extend(rows.iter().cloned()),
            None => {
                let rows: Vec<Vec<i32>> = fresh.by_ref().take(g.len()).collect();
                std::fs::write(dir.join(&i.key), encode_rows(&rows, &i.candidates)?).map_err(|e| e.to_string())?;
                out.extend(rows);
            }
        }
    }
    let keep: std::collections::HashSet<&str> = info.iter().map(|i| i.key.as_str()).collect();
    for f in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        if !keep.contains(f.file_name().to_string_lossy().as_ref()) {
            let _ = std::fs::remove_file(f.path());
        }
    }
    Ok(out)
}

/// Rows as positions in `candidates` (ascending tree ids), so the file stays valid when ids elsewhere shift.
fn encode_rows(rows: &[Vec<i32>], candidates: &[usize]) -> Result<Vec<u8>, String> {
    let mut out = (rows.len() as u32).to_le_bytes().to_vec();
    for row in rows {
        out.extend((row.len() as u32).to_le_bytes());
        for &id in row {
            let at = candidates.binary_search(&(id as usize)).map_err(|_| format!("tree {id} was seen from outside its window's reach"))?;
            out.extend((at as u32).to_le_bytes());
        }
    }
    Ok(out)
}

fn decode_rows(bytes: &[u8], want: usize, candidates: &[usize]) -> Option<Vec<Vec<i32>>> {
    let mut at = 0;
    let mut next = || {
        let v = u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?);
        at += 4;
        Some(v as usize)
    };
    if next()? != want {
        return None;
    }
    let mut rows = Vec::with_capacity(want);
    for _ in 0..want {
        let len = next()?;
        let mut row = Vec::with_capacity(len);
        for _ in 0..len {
            row.push(*candidates.get(next()?)? as i32);
        }
        rows.push(row);
    }
    Some(rows)
}
