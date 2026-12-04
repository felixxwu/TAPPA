//! Paints the live minimap on the CPU: the level's ground, trees, roads and markers as a north-up picture, then turned heading-up into the round image the UI shows (`level_map.gd` `paint`, `level_minimap.gd`, `level_minimap.gdshader`).

use super::discovery::Discovery;
use super::map::{FOG, ROUTE, V};
use super::minimap::{Frame, MinimapCfg};
use assets::bake::LevelBake;
use serde_json::Value;
use terrain::cover::{decode_biome, tints, BIOME_CELL, BIOME_SNOW};

const GROUND: [f32; 3] = [0.80, 0.78, 0.66];
const TREE: [f32; 3] = [0.33, 0.47, 0.28];
const SNOW: [f32; 3] = [0.93, 0.95, 0.99];
const SNOW_TREE: [f32; 3] = [0.42, 0.5, 0.46];
const BUILDING: [f32; 3] = [0.45, 0.38, 0.34];
const ROAD: [f32; 3] = [0.93, 0.55, 0.16];
const TARMAC: [f32; 3] = [0.36, 0.37, 0.4];
const PATCH: [f32; 3] = [0.72, 0.66, 0.55];
const HEDGE: [f32; 3] = [0.16, 0.26, 0.12];
const FENCE: [f32; 3] = [0.5, 0.38, 0.24];
const LOG_PILE: [f32; 3] = [0.55, 0.36, 0.2];
const ROAD_EDGE: [f32; 3] = [0.25, 0.15, 0.08];
const BORDER: [f32; 3] = [0.80, 0.78, 0.66];
const COVER_TINT: f32 = 0.3;
const ROUTE_PX: f32 = 4.0;
const BORDER_PX: f32 = 2.0;
const MIN_MARK_PX: f32 = 7.0;
const RIM_W: f32 = 0.025;
const WIDEN: f32 = 0.6;

fn darkened(c: [f32; 3], t: f32) -> [f32; 3] {
    c.map(|v| v * (1.0 - t))
}

/// The level's drawable features, gathered once from the bake and the level JSON.
pub struct MapData {
    pub size_m: f32,
    cover: Vec<u8>,
    cover_grid: usize,
    palette: Vec<[f32; 3]>,
    biome: Vec<u8>,
    trees: Vec<[f32; 3]>,
    patches: Vec<Vec<V>>,
    fences: Vec<(Vec<V>, bool)>,
    chains: Vec<(Vec<V>, bool, f32)>,
    buildings: Vec<[V; 4]>,
    log_piles: Vec<V>,
}

fn pts_of(v: &Value) -> Vec<V> {
    v.as_array().map(|a| a.iter().map(|p| [p[0].as_f64().unwrap_or(0.0) as f32, p[1].as_f64().unwrap_or(0.0) as f32]).collect()).unwrap_or_default()
}

fn spots(json: &Value, key: &str) -> Vec<V> {
    json[key].as_array().map(|a| a.iter().map(|t| [t["x"].as_f64().unwrap_or(0.0) as f32, t["z"].as_f64().unwrap_or(0.0) as f32]).collect()).unwrap_or_default()
}

fn footprint_corners(b: &level::Footprint) -> [V; 4] {
    let (c, ax, az) = (b.centre, b.axis.map(|v| v * b.half[0]), [-b.axis[1] * b.half[1], b.axis[0] * b.half[1]]);
    [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)].map(|(u, v)| [c[0] + ax[0] * u + az[0] * v, c[1] + ax[1] * u + az[1] * v])
}

fn width_of(half: f32) -> f32 {
    (2.0 * half / 0.25).round() * 0.25
}

impl MapData {
    /// `cover` is `terrain::cover::decode_cover(json)`.
    pub fn new(bake: &LevelBake, json: &Value, cover: &[u8]) -> MapData {
        let size_m = bake.size as f32;
        let t = tints(&json["coverKinds"]);
        let palette = (0..256)
            .map(|id| {
                let c = t.get(&(id as i64)).map(|c| [c.r, c.g, c.b]).unwrap_or(GROUND);
                std::array::from_fn(|i| GROUND[i] + (c[i] - GROUND[i]) * COVER_TINT)
            })
            .collect();
        let trees = (0..bake.tree_xf.len() / 12)
            .map(|i| {
                let o = i * 12;
                let r = (bake.tree_xf[o].hypot(bake.tree_xf[o + 8]) * 0.5).max(0.0);
                [bake.tree_xf[o + 3], bake.tree_xf[o + 11], r]
            })
            .collect();
        let mut chains: Vec<(Vec<V>, bool, f32)> = vec![];
        let mut line: Vec<V> = vec![];
        let n = bake.sx.len();
        let paved = |i: usize| bake.st[i] >= 0.5;
        for i in 0..n {
            if i > 0 && bake.sc[i] != bake.sc[i - 1] {
                chains.push((std::mem::take(&mut line), paved(i - 1), width_of(bake.sw[i - 1])));
            } else if i > 0 && (paved(i) != paved(i - 1) || width_of(bake.sw[i]) != width_of(bake.sw[i - 1])) {
                chains.push((line.clone(), paved(i - 1), width_of(bake.sw[i - 1])));
                line = vec![*line.last().unwrap()];
            }
            line.push([bake.sx[i], bake.sz[i]]);
        }
        if n > 0 {
            chains.push((line, paved(n - 1), width_of(bake.sw[n - 1])));
        }
        let buildings = json["buildings"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|b| {
                        let f = |k: &str, d: f64| b[k].as_f64().unwrap_or(d) as f32;
                        let b = level::Footprint::building(f("x", 0.0), f("z", 0.0), f("rot", 0.0), f("L", 8.0), f("W", 6.0));
                        footprint_corners(&b)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let fences = json["fences"].as_array().map(|a| a.iter().map(|f| (pts_of(&f["pts"]), f["kind"].as_str() == Some("hedge"))).collect()).unwrap_or_default();
        MapData {
            size_m,
            cover: cover.to_vec(),
            cover_grid: (cover.len() as f64).sqrt().round() as usize,
            palette,
            biome: decode_biome(json, bake.size),
            trees,
            patches: bake.patches.iter().map(|p| p.to_vec()).collect(),
            fences,
            chains,
            buildings,
            log_piles: spots(json, "logPiles"),
        }
    }

    fn snow(&self, x: f32, z: f32) -> bool {
        if self.biome.is_empty() {
            return false;
        }
        let n = (self.size_m / BIOME_CELL as f32).ceil() as i64;
        let (c, r) = (((x + self.size_m / 2.0) / BIOME_CELL as f32).floor() as i64, ((z + self.size_m / 2.0) / BIOME_CELL as f32).floor() as i64);
        c >= 0 && r >= 0 && c < n && r < n && self.biome[(r * n + c) as usize] == BIOME_SNOW
    }

    fn ground(&self, x: f32, z: f32) -> [f32; 3] {
        let half = self.size_m / 2.0;
        let (g, c) = (self.cover_grid as f32, self.cover_grid);
        let k = g / self.size_m;
        let (cx, cz) = (((x + half) * k).floor(), ((z + half) * k).floor());
        let mut col = GROUND;
        if cx >= 0.0 && cz >= 0.0 && (cx as usize) < c && (cz as usize) < c {
            col = self.palette[self.cover[cz as usize * c + cx as usize] as usize];
        }
        if self.snow(x, z) {
            col = SNOW;
        }
        col
    }
}

/// The north-up picture, `px` square, centred on world `at` and `pic_m` metres across.
struct Picture {
    px: usize,
    zm: f32,
    at: V,
    pix: Vec<[f32; 3]>,
}

impl Picture {
    fn to_px(&self, w: V) -> V {
        let h = self.px as f32 / 2.0;
        [h + (w[0] - self.at[0]) * self.zm, h + (w[1] - self.at[1]) * self.zm]
    }

    fn blend(&mut self, x: i64, y: i64, c: [f32; 3], a: f32) {
        if x < 0 || y < 0 || x >= self.px as i64 || y >= self.px as i64 {
            return;
        }
        let p = &mut self.pix[y as usize * self.px + x as usize];
        for i in 0..3 {
            p[i] += (c[i] - p[i]) * a;
        }
    }

    fn disc(&mut self, c: V, r: f32, col: [f32; 3]) {
        let (y0, y1) = ((c[1] - r).floor() as i64, (c[1] + r).ceil() as i64);
        for y in y0.max(0)..=y1.min(self.px as i64 - 1) {
            let dy = y as f32 + 0.5 - c[1];
            if dy.abs() > r {
                continue;
            }
            let half = (r * r - dy * dy).sqrt();
            for x in ((c[0] - half - 0.5).ceil() as i64).max(0)..=((c[0] + half - 0.5).floor() as i64).min(self.px as i64 - 1) {
                self.blend(x, y, col, 1.0);
            }
        }
    }

    fn polygon(&mut self, pts: &[V], col: [f32; 3], alpha: f32) {
        let (lo, hi) = pts.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[1]), h.max(p[1])));
        if hi < 0.0 || lo > self.px as f32 {
            return;
        }
        for y in (lo.floor() as i64).max(0)..=(hi.ceil() as i64).min(self.px as i64 - 1) {
            let yc = y as f32 + 0.5;
            let mut xs: Vec<f32> = vec![];
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                if (a[1] <= yc) != (b[1] <= yc) {
                    xs.push(a[0] + (yc - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            for s in xs.chunks_exact(2) {
                for x in ((s[0] - 0.5).ceil() as i64).max(0)..=((s[1] - 0.5).floor() as i64).min(self.px as i64 - 1) {
                    self.blend(x, y, col, alpha);
                }
            }
        }
    }

    fn line(&mut self, a: V, b: V, width: f32, col: [f32; 3]) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len < 1e-4 {
            return;
        }
        let n = [-dy / len * width / 2.0, dx / len * width / 2.0];
        self.polygon(&[[a[0] + n[0], a[1] + n[1]], [b[0] + n[0], b[1] + n[1]], [b[0] - n[0], b[1] - n[1]], [a[0] - n[0], a[1] - n[1]]], col, 1.0);
    }

    fn polyline(&mut self, world: &[V], width_px: f32, col: [f32; 3]) {
        let pts: Vec<V> = world.iter().map(|&p| self.to_px(p)).collect();
        let m = self.px as f32;
        let (lx, hx, ly, hy) = pts.iter().fold((f32::MAX, f32::MIN, f32::MAX, f32::MIN), |s, p| (s.0.min(p[0]), s.1.max(p[0]), s.2.min(p[1]), s.3.max(p[1])));
        if hx < -width_px || lx > m + width_px || hy < -width_px || ly > m + width_px {
            return;
        }
        for w in pts.windows(2) {
            if w[0][0].max(w[1][0]) < -width_px || w[0][0].min(w[1][0]) > m + width_px || w[0][1].max(w[1][1]) < -width_px || w[0][1].min(w[1][1]) > m + width_px {
                continue;
            }
            self.line(w[0], w[1], width_px, col);
            if width_px > 2.0 {
                self.disc(w[1], width_px / 2.0, col);
            }
        }
    }
}

/// Paints the picture for the frame (`frame.xf` = scale, origin) and returns it as `px` x `px` RGB floats; `route` is the sat-nav line (empty for none).
pub fn paint_picture(data: &MapData, disc: Option<&Discovery>, cfg: &MinimapCfg, frame: &Frame, at: V, size_px: f32, route: &[V]) -> Vec<[f32; 3]> {
    let px = cfg.texture_px as usize;
    let zm = frame.xf[0];
    let ui = px as f32 / size_px.max(1.0) * 0.7 * cfg.view_m / frame.pic_m;
    let mut p = Picture { px, zm, at, pix: vec![[FOG[0], FOG[1], FOG[2]]; px * px] };
    let half = data.size_m / 2.0;
    for y in 0..px {
        for x in 0..px {
            let w = [at[0] + (x as f32 + 0.5 - px as f32 / 2.0) / zm, at[1] + (y as f32 + 0.5 - px as f32 / 2.0) / zm];
            if w[0] >= -half && w[0] < half && w[1] >= -half && w[1] < half {
                p.pix[y * px + x] = data.ground(w[0], w[1]);
            }
        }
    }
    for t in &data.trees {
        let c = p.to_px([t[0], t[1]]);
        let r = (t[2] * zm).max(0.7);
        if c[0] < -r || c[1] < -r || c[0] > px as f32 + r || c[1] > px as f32 + r {
            continue;
        }
        let base = if data.snow(t[0], t[1]) { SNOW_TREE } else { TREE };
        p.disc(c, r, base);
        p.disc(c, r * 0.5, darkened(base, 0.3));
    }
    for poly in &data.patches {
        let pts: Vec<V> = poly.iter().map(|&q| p.to_px(q)).collect();
        p.polygon(&pts, PATCH, 1.0);
    }
    for (line, hedge) in &data.fences {
        let w = if *hedge { 1.5 * zm } else { (0.5f32).max(ui / zm) * zm };
        p.polyline(line, w, if *hedge { HEDGE } else { FENCE });
    }
    for (line, _, w) in &data.chains {
        p.polyline(line, w * zm + 2.0 * ui, ROAD_EDGE);
    }
    for (line, paved, w) in &data.chains {
        p.polyline(line, w * zm, if *paved { TARMAC } else { ROAD });
    }
    for b in &data.buildings {
        let pts: Vec<V> = b.iter().map(|&q| p.to_px(q)).collect();
        p.polygon(&pts, BUILDING, 1.0);
        for i in 0..4 {
            p.line(pts[i], pts[(i + 1) % 4], ui, ROAD_EDGE);
        }
    }
    for &l in &data.log_piles {
        let c = p.to_px(l);
        p.disc(c, (MIN_MARK_PX * ui).max(4.0 * zm) / 2.0, LOG_PILE);
    }
    if let Some(d) = disc {
        let (cells, cm) = (d.cells as f32, d.cell_m as f32);
        for y in 0..px {
            for x in 0..px {
                let w = [at[0] + (x as f32 + 0.5 - px as f32 / 2.0) / zm + half, at[1] + (y as f32 + 0.5 - px as f32 / 2.0) / zm + half];
                let (fx, fz) = (w[0] / cm - 0.5, w[1] / cm - 0.5);
                let g = |ix: i64, iz: i64| -> f32 {
                    if ix < 0 || iz < 0 || ix >= cells as i64 || iz >= cells as i64 {
                        0.0
                    } else {
                        d.grid[iz as usize * d.cells + ix as usize] as f32 / 255.0
                    }
                };
                let (x0, z0) = (fx.floor(), fz.floor());
                let (tx, tz) = (fx - x0, fz - z0);
                let (x0, z0) = (x0 as i64, z0 as i64);
                let shown = (g(x0, z0) * (1.0 - tx) + g(x0 + 1, z0) * tx) * (1.0 - tz) + (g(x0, z0 + 1) * (1.0 - tx) + g(x0 + 1, z0 + 1) * tx) * tz;
                if shown < 1.0 {
                    p.blend(x as i64, y as i64, [FOG[0], FOG[1], FOG[2]], 1.0 - shown);
                }
            }
        }
    }
    let bw = BORDER_PX * ui;
    let (a, b) = (p.to_px([-half, -half]), p.to_px([half, half]));
    for (c0, c1) in [([a[0], a[1]], [b[0], a[1]]), ([b[0], a[1]], [b[0], b[1]]), ([b[0], b[1]], [a[0], b[1]]), ([a[0], b[1]], [a[0], a[1]])] {
        let m = bw / 2.0;
        let (lo, hi) = ([c0[0].min(c1[0]) - m, c0[1].min(c1[1]) - m], [c0[0].max(c1[0]) + m, c0[1].max(c1[1]) + m]);
        if hi[0] < 0.0 || hi[1] < 0.0 || lo[0] > px as f32 || lo[1] > px as f32 {
            continue;
        }
        p.polygon(&[lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]], BORDER, 0.35);
    }
    if route.len() > 1 {
        let pts: Vec<V> = route.iter().map(|&q| p.to_px(q)).collect();
        for w in pts.windows(2) {
            p.line(w[0], w[1], ROUTE_PX * ui, [ROUTE[0], ROUTE[1], ROUTE[2]]);
            p.disc(w[1], ROUTE_PX * ui / 2.0, [ROUTE[0], ROUTE[1], ROUTE[2]]);
        }
    }
    p.pix
}

const GHOST: [u8; 4] = [90, 200, 255, 255];
/// How far from the middle, in image widths, an off-map ghost is held.
const GHOST_RIM: f32 = 0.45;

/// The round heading-up image, `d` pixels square (RGBA bytes): the picture scrolled, turned and tilted, cut to a circle with its black rim and the car's arrow, pointing `arrow` on the image (up is [0, -1]).
/// `ghost` is the pace ghost's arrow: metres from the car on the ground, and the way it points on the image.
pub fn warp(pic: &[[f32; 3]], cfg: &MinimapCfg, frame: &Frame, d: usize, arrow: V, ghost: Option<(V, V)>) -> Vec<u8> {
    let px = cfg.texture_px as usize;
    let near = cfg.tilt;
    let (c, s) = (frame.turn.cos(), frame.turn.sin());
    let mut out = vec![0u8; d * d * 4];
    let fetch = |x: i64, y: i64| pic[y.clamp(0, px as i64 - 1) as usize * px + x.clamp(0, px as i64 - 1) as usize];
    for y in 0..d {
        for x in 0..d {
            let uv = [(x as f32 + 0.5) / d as f32, (y as f32 + 0.5) / d as f32];
            let den = near + (1.0 - near) * uv[1];
            let g = [0.5 + (uv[0] - 0.5) * WIDEN / den, uv[1] / den];
            let (ox, oy) = (uv[0] - 0.5, uv[1] - 0.5);
            let len = ox.hypot(oy).max(1e-6);
            let dd = len - 0.5;
            let aa = ((ox.abs() + oy.abs()) / len / d as f32).max(1e-4);
            let inside = 1.0 - smooth(-aa, aa, dd);
            let local = [(g[0] - 0.5) * cfg.view_m, (g[1] - frame.car_depth) * cfg.view_m];
            let p = [frame.car_uv[0] + (c * local[0] - s * local[1]) / frame.pic_m, frame.car_uv[1] + (s * local[0] + c * local[1]) / frame.pic_m];
            let q = [p[0].clamp(0.0, 1.0) * px as f32 - 0.5, p[1].clamp(0.0, 1.0) * px as f32 - 0.5];
            let (x0, y0) = (q[0].floor(), q[1].floor());
            let (tx, ty) = (q[0] - x0, q[1] - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let mut col = [0.0f32; 3];
            for i in 0..3 {
                let top = fetch(x0, y0)[i] * (1.0 - tx) + fetch(x0 + 1, y0)[i] * tx;
                let bot = fetch(x0, y0 + 1)[i] * (1.0 - tx) + fetch(x0 + 1, y0 + 1)[i] * tx;
                col[i] = top * (1.0 - ty) + bot * ty;
            }
            if p[0] < 0.0 || p[0] > 1.0 || p[1] < 0.0 || p[1] > 1.0 {
                col = [FOG[0], FOG[1], FOG[2]];
            }
            let rim = smooth(-RIM_W - aa, -RIM_W + aa, dd);
            let col = col.map(|v| v * (1.0 - rim));
            let o = (y * d + x) * 4;
            for i in 0..3 {
                out[o + i] = (col[i] * 255.0 + 0.5) as u8;
            }
            out[o + 3] = (inside * 255.0 + 0.5) as u8;
        }
    }
    let df = d as f32;
    if let Some((offset, dir)) = ghost {
        let uv = map_uv(cfg, frame, offset);
        // A ghost off the map waits on its rim, on the side it is.
        let (ox, oy) = (uv[0] - 0.5, uv[1] - 0.5);
        let k = (GHOST_RIM / ox.hypot(oy).max(1e-6)).min(1.0);
        fill_triangle(&mut out, d, car_arrow([(0.5 + ox * k) * df, (0.5 + oy * k) * df], dir, df), GHOST);
    }
    fill_triangle(&mut out, d, car_arrow([(df * 0.5).round(), (df * cfg.car_y).round()], arrow, df), [255; 4]);
    out
}

/// Where a ground spot `offset` metres from the car lands on the round image, in 0..1 across it: `warp`'s mapping run backwards.
fn map_uv(cfg: &MinimapCfg, frame: &Frame, offset: V) -> V {
    let (s, c) = frame.turn.sin_cos();
    let local = [c * offset[0] + s * offset[1], c * offset[1] - s * offset[0]];
    let near = cfg.tilt;
    let gy = (local[1] / cfg.view_m + frame.car_depth).min(1.5);
    let y = gy * near / (1.0 - (1.0 - near) * gy);
    [0.5 + local[0] / cfg.view_m * (near + (1.0 - near) * y) / WIDEN, y]
}

fn fill_triangle(out: &mut [u8], d: usize, tri: [V; 3], color: [u8; 4]) {
    for y in 0..d {
        for x in 0..d {
            let q = [x as f32 + 0.5, y as f32 + 0.5];
            let edge = |a: V, b: V| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
            let (e0, e1, e2) = (edge(tri[0], tri[1]), edge(tri[1], tri[2]), edge(tri[2], tri[0]));
            if (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0) {
                let o = (y * d + x) * 4;
                out[o..o + 4].copy_from_slice(&color);
            }
        }
    }
}

/// The car's arrow on both maps: its tip and two tail corners, at `c` and pointing along `fwd` (a unit vector); `d` is the minimap's side.
pub fn car_arrow(c: V, fwd: V, d: f32) -> [V; 3] {
    let fl = (d * 0.04).round();
    let at = |along: f32, across: f32| [c[0] + (fwd[0] * along - fwd[1] * across) * fl, c[1] + (fwd[1] * along + fwd[0] * across) * fl];
    [at(1.0, 0.0), at(-0.6, 0.6), at(-0.6, -0.6)]
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::hud::minimap::Minimap;

    pub(crate) fn blank() -> MapData {
        MapData { size_m: 1000.0, cover: vec![], cover_grid: 0, palette: vec![GROUND; 256], biome: vec![], trees: vec![], patches: vec![], fences: vec![], chains: vec![([[0.0, 0.0], [0.0, -200.0]].to_vec(), true, 4.0)], buildings: vec![], log_piles: vec![] }
    }

    #[test]
    fn heading_up_image_is_round_and_shows_the_road_under_the_car() {
        let cfg = MinimapCfg::default();
        let frame = Minimap::default().refresh(&cfg, [0.0, 0.0], [0.0, -1.0], false);
        let pic = paint_picture(&blank(), None, &cfg, &frame, [0.0, 0.0], 216.0, &[]);
        let img = warp(&pic, &cfg, &frame, 216, [0.0, -1.0], None);
        let near = warp(&pic, &cfg, &frame, 216, [0.0, -1.0], Some(([0.0, -60.0], [0.0, -1.0])));
        let far = warp(&pic, &cfg, &frame, 216, [0.0, -1.0], Some(([0.0, 5000.0], [0.0, -1.0])));
        let ghost_rows = |i: &[u8]| (0..216 * 216).filter(|p| i[p * 4..p * 4 + 4] == GHOST).map(|p| p / 216).collect::<Vec<_>>();
        let car_row = (216.0 * cfg.car_y) as usize;
        assert!(ghost_rows(&img).is_empty());
        assert!(!ghost_rows(&near).is_empty() && ghost_rows(&near).iter().all(|&y| y < car_row), "a ghost ahead is above the car");
        assert!(!ghost_rows(&far).is_empty() && ghost_rows(&far).iter().all(|&y| y > car_row), "one far behind waits on the bottom rim");
        assert_eq!(img[3], 0, "corner is outside the circle");
        let row = (216.0 * cfg.car_y) as usize - 20;
        let o = (row * 216 + 108) * 4;
        assert_eq!(&img[o..o + 3], &[(TARMAC[0] * 255.0 + 0.5) as u8, (TARMAC[1] * 255.0 + 0.5) as u8, (TARMAC[2] * 255.0 + 0.5) as u8]);
    }

    #[test]
    fn the_car_arrow_points_where_the_car_faces() {
        use crate::hud::minimap::on_map;
        let turn = Minimap::default().refresh(&MinimapCfg::default(), [0.0, 0.0], [1.0, 0.0], false).turn;
        let (ahead, right) = (on_map([1.0, 0.0], turn), on_map([0.0, 1.0], turn));
        assert!(ahead[0].abs() < 1e-5 && (ahead[1] + 1.0).abs() < 1e-5, "along the camera is up");
        assert!((right[0] - 1.0).abs() < 1e-5 && right[1].abs() < 1e-5, "south of an eastward camera is right");
        for fwd in [[0.0, -1.0], [1.0, 0.0], [-0.6, 0.8]] {
            let [tip, a, b] = car_arrow([50.0, 60.0], fwd, 200.0);
            let tail = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let way = [tip[0] - tail[0], tip[1] - tail[1]];
            let len = way[0].hypot(way[1]);
            assert!((way[0] / len - fwd[0]).abs() < 1e-4 && (way[1] / len - fwd[1]).abs() < 1e-4);
        }
    }

    #[test]
    fn a_turned_building_is_drawn_where_its_solid_box_stands() {
        let (x, z, rot, l, w) = (30.0, -20.0, 0.6, 18.0, 4.0);
        let body = physics::statics::building(x, z, rot, l, w, 5.0, &|_, _| 0.0);
        let b = &body.boxes[0];
        for [px, pz] in footprint_corners(&level::Footprint::building(x as f32, z as f32, rot as f32, l as f32, w as f32)) {
            let on_box = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)].iter().any(|(u, v)| {
                let (s, c) = (2.0 * b.rot[1].atan2(b.rot[3])).sin_cos();
                let (hx, hz) = (b.half[0] * u, b.half[2] * v);
                (b.center[0] + c * hx + s * hz - px).hypot(b.center[2] - s * hx + c * hz - pz) < 0.01
            });
            assert!(on_box, "corner {px}, {pz} is not a corner of the box");
        }
    }
}
