//! Paints the live minimap on the CPU: the level's ground, trees, roads and markers as a north-up picture, then turned heading-up into the round image the UI shows.

use super::map::{OUTSIDE, ROUTE, V};
use super::minimap::{Frame, MinimapCfg, Shape};
use assets::bake::LevelBake;
use serde_json::Value;
use std::sync::Arc;
use terrain::cover::tints;
use ui::theme::{self, Color};

const GROUND: [f32; 3] = [0.02, 0.03, 0.02];
const TREE: [f32; 3] = [0.1, 0.29, 0.12];
const SNOW: [f32; 3] = [0.12, 0.13, 0.15];
const SNOW_TREE: [f32; 3] = [0.18, 0.26, 0.2];
const BUILDING: [f32; 3] = [0.1, 0.08, 0.02];
const BUILDING_EDGE: [f32; 3] = [1.0, 0.82, 0.16];
const ROAD: [f32; 3] = [0.84, 0.86, 0.75];
const TARMAC: [f32; 3] = [0.5, 0.52, 0.47];
const CLOSED_ROAD: [f32; 3] = [0.24, 0.25, 0.24];
const PATCH: [f32; 3] = [0.09, 0.1, 0.075];
const HEDGE: [f32; 3] = [0.1, 0.24, 0.1];
const FENCE: [f32; 3] = [0.2, 0.21, 0.17];
const LOG_PILE: [f32; 3] = [0.5, 0.41, 0.1];
const ROAD_EDGE: [f32; 3] = [0.0, 0.0, 0.0];
const BORDER: [f32; 3] = [0.80, 0.78, 0.66];
const COVER_TINT: f32 = 0.06;
const RING: [u8; 3] = [160, 172, 138];
const RING_W: f32 = 0.011;
const DOTTED_FROM_PX: f32 = 2.5;
const DOT: i64 = 4;
const DOT_PITCH: i64 = 10;
const ROUTE_PX: f32 = 4.0;
const BORDER_PX: f32 = 2.0;
const MIN_MARK_PX: f32 = 7.0;
const RIM_W: f32 = 0.025;
const WIDEN: f32 = 0.6;

#[derive(Clone)]
pub struct MapData {
    pub size_m: f32,
    cover: Arc<Vec<u8>>,
    cover_grid: usize,
    palette: Vec<[f32; 3]>,
    pub snow: bool,
    trees: Vec<[f32; 3]>,
    patches: Vec<Vec<V>>,
    fences: Vec<(Vec<V>, bool)>,
    chains: Vec<(Vec<V>, bool, f32)>,
    buildings: Vec<[V; 4]>,
    log_piles: Vec<V>,
    road_pts: Vec<V>,
}

fn pair(a: &Value, b: &Value) -> Option<V> {
    Some([a.as_f64()? as f32, b.as_f64()? as f32])
}

fn pts_of(v: &Value) -> Vec<V> {
    v.as_array().map(|a| a.iter().filter_map(|p| pair(&p[0], &p[1])).collect()).unwrap_or_default()
}

fn spots(json: &Value, key: &str) -> Vec<V> {
    json[key].as_array().map(|a| a.iter().filter_map(|t| pair(&t["x"], &t["z"])).collect()).unwrap_or_default()
}

fn footprint_corners(b: &level::Footprint) -> [V; 4] {
    let (c, d, h) = (b.centre, b.length_dir, b.half_length_width);
    let (ax, az) = (d.map(|v| v * h[0]), [-d[1] * h[1], d[0] * h[1]]);
    [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)].map(|(u, v)| [c[0] + ax[0] * u + az[0] * v, c[1] + ax[1] * u + az[1] * v])
}

fn width_of(half: f32) -> f32 {
    (2.0 * half / 0.25).round() * 0.25
}

impl MapData {
    pub fn new(bake: &LevelBake, json: &Value, cover: Arc<Vec<u8>>, buildings: &[level::Footprint]) -> MapData {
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
        let fences = json["fences"].as_array().map(|a| a.iter().map(|f| (pts_of(&f["pts"]), f["kind"].as_str() == Some("hedge"))).collect()).unwrap_or_default();
        MapData {
            size_m,
            cover_grid: (cover.len() as f64).sqrt().round() as usize,
            cover,
            palette,
            snow: false,
            trees,
            patches: bake.patches.iter().map(|p| p.to_vec()).collect(),
            fences,
            chains,
            buildings: buildings.iter().map(footprint_corners).collect(),
            log_piles: spots(json, "logPiles"),
            road_pts: (0..bake.sx.len()).map(|i| [bake.sx[i], bake.sz[i]]).collect(),
        }
    }

    pub fn snap_road(&self, p: V) -> V {
        self.road_pts
            .iter()
            .copied()
            .min_by(|a, b| ((a[0] - p[0]).powi(2) + (a[1] - p[1]).powi(2)).total_cmp(&((b[0] - p[0]).powi(2) + (b[1] - p[1]).powi(2))))
            .unwrap_or(p)
    }

    fn snow(&self, _x: f32, _z: f32) -> bool {
        self.snow
    }

    fn ground(&self, x: f32, z: f32) -> [f32; 3] {
        let half = self.size_m / 2.0;
        let (g, c) = (self.cover_grid as f32, self.cover_grid);
        let k = g / self.size_m;
        let (cx, cz) = (((x + half) * k).floor(), ((z + half) * k).floor());
        let mut col = GROUND;
        if cx >= 0.0 && cz >= 0.0 && (cx as usize) < c && (cz as usize) < c {
            if let Some(&id) = self.cover.get(cz as usize * c + cx as usize) {
                col = self.palette[id as usize];
            }
        }
        if self.snow(x, z) {
            col = SNOW;
        }
        col
    }
}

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

    fn dotted_disc(&mut self, c: V, r: f32, col: [f32; 3]) {
        let from = self.at.map(|m| -((m * self.zm).round() as i64).rem_euclid(DOT_PITCH));
        let first = |axis: usize| from[axis] + ((c[axis] - r - from[axis] as f32) / DOT_PITCH as f32).floor() as i64 * DOT_PITCH;
        let half = DOT as f32 / 2.0;
        for y in (first(1)..=(c[1] + r) as i64).step_by(DOT_PITCH as usize) {
            for x in (first(0)..=(c[0] + r) as i64).step_by(DOT_PITCH as usize) {
                if (x as f32 + half - c[0]).hypot(y as f32 + half - c[1]) <= r {
                    for i in 0..DOT * DOT {
                        self.blend(x + i % DOT, y + i / DOT, col, 1.0);
                    }
                }
            }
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

pub fn pixel_centre(pos: V, zm: f32) -> V {
    let step = DOT_PITCH as f32 / zm;
    pos.map(|m| (m / step).round() * step)
}

fn off_line_m(line: &[V], p: V) -> f32 {
    let off = |a: V, b: V| {
        let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
        let t = ((q[0] * d[0] + q[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-6)).clamp(0.0, 1.0);
        (q[0] - d[0] * t).hypot(q[1] - d[1] * t)
    };
    line.windows(2).map(|s| off(s[0], s[1])).fold(f32::MAX, f32::min)
}

pub fn paint_picture(data: &MapData, cfg: &MinimapCfg, frame: &Frame, at: V, size_px: f32, route: &[V]) -> Vec<[f32; 3]> {
    let px = cfg.texture_px as usize;
    let zm = frame.xf[0];
    let ui = px as f32 / size_px.max(1.0) * 0.7 * cfg.view_m / frame.pic_m;
    let mut p = Picture { px, zm, at, pix: vec![[OUTSIDE[0], OUTSIDE[1], OUTSIDE[2]]; px * px] };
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
        let col = if data.snow(t[0], t[1]) { SNOW_TREE } else { TREE };
        if r > DOTTED_FROM_PX { p.dotted_disc(c, r, col) } else { p.disc(c, r, col) }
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
    if route.len() > 1 {
        for (line, _, w) in &data.chains {
            p.polyline(line, w * zm, CLOSED_ROAD);
        }
    }
    let reach = px as f32 / zm;
    let near = |q: V| (q[0] - at[0]).abs().max((q[1] - at[1]).abs()) < reach;
    for (line, paved, w) in &data.chains {
        let col = if *paved { TARMAC } else { ROAD };
        if route.len() < 2 {
            p.polyline(line, w * zm, col);
            continue;
        }
        for s in line.windows(2).filter(|s| near(s[0]) && s.iter().all(|&q| off_line_m(route, q) < w / 2.0)) {
            p.polyline(s, w * zm, col);
        }
    }
    for b in &data.buildings {
        let pts: Vec<V> = b.iter().map(|&q| p.to_px(q)).collect();
        p.polygon(&pts, BUILDING, 1.0);
        for i in 0..4 {
            p.line(pts[i], pts[(i + 1) % 4], ui.max(1.0), BUILDING_EDGE);
        }
    }
    for &l in &data.log_piles {
        let c = p.to_px(l);
        p.disc(c, (MIN_MARK_PX * ui).max(4.0 * zm) / 2.0, LOG_PILE);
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

pub const PLAYER: Color = theme::GREEN;
const OPPONENT: Color = theme::RED;
const ARROW_RIM: f32 = 0.45;
const TRAP_R: f32 = 0.026;
const TRAP_FACE_R: f32 = 0.013;

struct Pixel {
    at: usize,
    ground_m: V,
    shade: f32,
}

pub struct Lens {
    side: usize,
    shape: Shape,
    blank: Vec<u8>,
    pixels: Vec<Pixel>,
}

impl Lens {
    pub fn new(cfg: &MinimapCfg, side: usize, shape: Shape) -> Lens {
        let (near, car_depth) = (cfg.tilt, cfg.car_depth());
        let mut lens = Lens { side, shape, blank: vec![0; side * side * 4], pixels: Vec::new() };
        for i in 0..side * side {
            let uv = [((i % side) as f32 + 0.5) / side as f32, ((i / side) as f32 + 0.5) / side as f32];
            let den = near + (1.0 - near) * uv[1];
            let g = [0.5 + (uv[0] - 0.5) * WIDEN / den, uv[1] / den];
            let (ox, oy) = (uv[0] - 0.5, uv[1] - 0.5);
            let len = ox.hypot(oy).max(1e-6);
            let dd = from_middle(shape, ox, oy) - 0.5;
            let aa = match shape {
                Shape::Round => ((ox.abs() + oy.abs()) / len / side as f32).max(1e-4),
                Shape::Square => 1e-4,
            };
            let inside = 1.0 - smooth(-aa, aa, dd);
            lens.blank[i * 4 + 3] = (inside * 255.0 + 0.5) as u8;
            if dd > -RING_W {
                lens.blank[i * 4..i * 4 + 3].copy_from_slice(&RING);
            }
            let shade = 1.0 - smooth(-RIM_W - aa, -RIM_W + aa, dd);
            if shade > 0.0 {
                lens.pixels.push(Pixel { at: i * 4, ground_m: [(g[0] - 0.5) * cfg.view_m, (g[1] - car_depth) * cfg.view_m], shade });
            }
        }
        lens
    }

    pub fn is(&self, side: usize, shape: Shape) -> bool {
        (self.side, self.shape) == (side, shape)
    }

    pub fn warp(&self, pic: &[[f32; 3]], cfg: &MinimapCfg, frame: &Frame, arrow: V, traps: &[(V, Color)], opponents: &[(V, V)]) -> Vec<u8> {
        let px = cfg.texture_px as usize;
        let (c, s) = (frame.turn.cos(), frame.turn.sin());
        let mut out = self.blank.clone();
        let fetch = |x: i64, y: i64| pic[y.clamp(0, px as i64 - 1) as usize * px + x.clamp(0, px as i64 - 1) as usize];
        for &Pixel { at, ground_m, shade } in &self.pixels {
            let p = [frame.car_uv[0] + (c * ground_m[0] - s * ground_m[1]) / frame.pic_m, frame.car_uv[1] + (s * ground_m[0] + c * ground_m[1]) / frame.pic_m];
            let on_picture = p.iter().all(|v| (0.0..=1.0).contains(v));
            let col = if on_picture {
                let q = [p[0] * px as f32 - 0.5, p[1] * px as f32 - 0.5];
                let (x0, y0) = (q[0].floor(), q[1].floor());
                let (tx, ty) = (q[0] - x0, q[1] - y0);
                let (x0, y0) = (x0 as i64, y0 as i64);
                let (top, bottom) = ([fetch(x0, y0), fetch(x0 + 1, y0)], [fetch(x0, y0 + 1), fetch(x0 + 1, y0 + 1)]);
                let across = |row: &[[f32; 3]; 2], i: usize| row[0][i] * (1.0 - tx) + row[1][i] * tx;
                std::array::from_fn(|i| across(&top, i) * (1.0 - ty) + across(&bottom, i) * ty)
            } else {
                [OUTSIDE[0], OUTSIDE[1], OUTSIDE[2]]
            };
            for i in 0..3 {
                out[at + i] = (col[i] * shade * 255.0 + 0.5) as u8;
            }
        }
        let (d, df) = (self.side, self.side as f32);
        for &(offset, color) in traps {
            let uv = map_uv(cfg, frame, offset);
            if from_middle(self.shape, uv[0] - 0.5, uv[1] - 0.5) < ARROW_RIM {
                let c = uv.map(|v| v * df);
                fill_disc(&mut out, d, c, df * TRAP_R, rgba(color));
                fill_disc(&mut out, d, c, df * TRAP_FACE_R, rgba(theme::INK));
            }
        }
        for &(offset, dir) in opponents {
            rim_arrow(&mut out, cfg, frame, (d, self.shape), offset, dir, rgba(OPPONENT));
        }
        fill_triangle(&mut out, d, car_arrow([(df * 0.5).round(), (df * cfg.car_y).round()], arrow, df), rgba(PLAYER));
        out
    }
}

fn rgba(color: Color) -> [u8; 4] {
    color.map(|c| (c * 255.0 + 0.5) as u8)
}

fn from_middle(shape: Shape, x: f32, y: f32) -> f32 {
    match shape {
        Shape::Round => x.hypot(y),
        Shape::Square => x.abs().max(y.abs()),
    }
}

fn rim_arrow(out: &mut [u8], cfg: &MinimapCfg, frame: &Frame, (d, shape): (usize, Shape), offset: V, dir: V, color: [u8; 4]) {
    let (uv, df) = (map_uv(cfg, frame, offset), d as f32);
    let (ox, oy) = (uv[0] - 0.5, uv[1] - 0.5);
    let k = (ARROW_RIM / from_middle(shape, ox, oy).max(1e-6)).min(1.0);
    fill_triangle(out, d, car_arrow([(0.5 + ox * k) * df, (0.5 + oy * k) * df], dir, df), color);
}

fn map_uv(cfg: &MinimapCfg, frame: &Frame, offset: V) -> V {
    let (s, c) = frame.turn.sin_cos();
    let local = [c * offset[0] + s * offset[1], c * offset[1] - s * offset[0]];
    let near = cfg.tilt;
    let deepest = 1.5f32.min(0.99 / (1.0 - near));
    let behind = local[1] / cfg.view_m;
    let cut = if behind + frame.car_depth > deepest { (deepest - frame.car_depth) / behind } else { 1.0 };
    let gy = behind * cut + frame.car_depth;
    let y = gy * near / (1.0 - (1.0 - near) * gy);
    [0.5 + local[0] * cut / cfg.view_m * (near + (1.0 - near) * y) / WIDEN, y]
}

fn fill_disc(out: &mut [u8], d: usize, c: V, r: f32, color: [u8; 4]) {
    let span = |v: f32| (v - r).floor().max(0.0) as usize..((v + r).ceil().max(0.0) as usize).min(d);
    for y in span(c[1]) {
        for x in span(c[0]).filter(|&x| (x as f32 + 0.5 - c[0]).hypot(y as f32 + 0.5 - c[1]) <= r) {
            let o = (y * d + x) * 4;
            out[o..o + 4].copy_from_slice(&color);
        }
    }
}

fn fill_triangle(out: &mut [u8], d: usize, tri: [V; 3], color: [u8; 4]) {
    let span = |axis: usize| {
        let lo = tri.iter().map(|p| p[axis]).fold(f32::INFINITY, f32::min);
        let hi = tri.iter().map(|p| p[axis]).fold(f32::NEG_INFINITY, f32::max);
        let (first, end) = (lo.floor().max(0.0) as usize, (hi.ceil() + 1.0).max(0.0) as usize);
        (first.min(d), end.min(d))
    };
    let ((x0, x1), (y0, y1)) = (span(0), span(1));
    for y in y0..y1 {
        for x in x0..x1 {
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
        MapData { size_m: 1000.0, cover: Arc::default(), cover_grid: 0, palette: vec![GROUND; 256], snow: false, trees: vec![], patches: vec![], fences: vec![], chains: vec![([[0.0, 0.0], [0.0, -200.0]].to_vec(), true, 4.0)], buildings: vec![], log_piles: vec![], road_pts: vec![[0.0, 0.0]] }
    }

    #[test]
    fn a_wood_is_whole_dots_that_stay_put_on_the_ground_when_the_picture_moves() {
        let dots = |at: V| {
            let mut p = Picture { px: 120, zm: 1.0, at, pix: vec![[0.0; 3]; 120 * 120] };
            let c = p.to_px([3.0, -4.0]);
            p.dotted_disc(c, 30.0, TREE);
            let lit = |x: usize, y: usize| p.pix[y * 120 + x] == TREE;
            let corner = |x: usize, y: usize| lit(x, y) && !lit(x - 1, y) && !lit(x, y - 1);
            let found: Vec<V> = (0..120 * 120).map(|i| (i % 120, i / 120)).filter(|&(x, y)| x > 0 && y > 0 && corner(x, y)).map(|(x, y)| [x as f32 - 60.0 + at[0], y as f32 - 60.0 + at[1]]).collect();
            assert_eq!(p.pix.iter().filter(|&&c| c == TREE).count(), found.len() * (DOT * DOT) as usize, "no dot is cut by the wood's edge");
            found
        };
        let still = dots([0.0, 0.0]);
        assert!(still.len() > 20);
        assert_eq!(dots(pixel_centre([17.3, -21.6], 1.0)), still);
    }

    #[test]
    fn the_dots_of_a_wood_never_fade_out_while_the_car_drives_and_turns() {
        let cfg = MinimapCfg::default();
        let data = MapData { chains: vec![], trees: vec![[0.0, 0.0, 480.0]], ..blank() };
        let (lens, mut mini) = (Lens::new(&cfg, 216, Shape::Round), Minimap::default());
        let (mut at, mut pic) = ([0.0, 0.0], vec![]);
        for step in 0..100 {
            let pos = [step as f32 * 0.1, step as f32 * -0.5];
            let (s, c) = (step as f32 * 0.006).sin_cos();
            let frame = mini.refresh(&cfg, pos, [s, -c], false);
            if frame.redraw {
                at = pixel_centre(pos, frame.xf[0]);
                pic = paint_picture(&data, &cfg, &frame, at, 216.0, &[]);
            }
            let frame = Frame { car_uv: [0, 1].map(|i| 0.5 + (pos[i] - at[i]) / frame.pic_m), ..frame };
            let img = lens.warp(&pic, &cfg, &frame, [0.0, -1.0], &[], &[]);
            let first = (-cfg.texture_px as i64 / 2).rem_euclid(DOT_PITCH);
            let dot = |i: i64| ((i * DOT_PITCH + first) as f32 + DOT as f32 / 2.0) / frame.xf[0];
            for (i, j) in (-20..20).flat_map(|i| (-45..8).map(move |j| (i, j))) {
                let uv = map_uv(&cfg, &frame, [dot(i) - pos[0], dot(j) - pos[1]]);
                if (uv[0] - 0.5).hypot(uv[1] - 0.5) < 0.44 {
                    let [x, y] = uv.map(|v| (v * 216.0) as usize);
                    let green = (y - 1..=y + 1).flat_map(|y| (x - 1..=x + 1).map(move |x| (y * 216 + x) * 4 + 1)).map(|k| img[k]).max().unwrap();
                    assert!(green as f32 > TREE[1] * 255.0 * 0.5, "step {step}: the dot at {uv:?} is down to {green}");
                }
            }
        }
    }

    #[test]
    fn during_a_stage_only_the_stages_own_road_keeps_its_colour() {
        let cfg = MinimapCfg::default();
        let stage = vec![[0.0, 60.0], [0.0, 0.0], [0.0, -60.0]];
        let chains = vec![(stage.clone(), false, 8.0), (vec![[0.0, 0.0], [60.0, 0.0]], false, 8.0), (vec![[-60.0, 60.0], [-60.0, -60.0]], true, 8.0), (vec![[0.0, -60.0], [0.0, -120.0]], true, 8.0)];
        let data = MapData { chains, ..blank() };
        let frame = Minimap::default().refresh(&cfg, [0.0, 0.0], [0.0, -1.0], false);
        let half = cfg.texture_px as f32 / 2.0;
        let seen = |route: &[V], p: V| {
            let pic = paint_picture(&data, &cfg, &frame, [0.0, 0.0], 216.0, route);
            let [x, y] = p.map(|m| (half + m * frame.xf[0]) as usize);
            pic[y * cfg.texture_px as usize + x]
        };
        let (own, side, other, beyond) = ([3.0, -30.0], [30.0, 0.0], [-60.0, 0.0], [3.0, -90.0]);
        assert_eq!([own, side, other, beyond].map(|p| seen(&[], p)), [ROAD, ROAD, TARMAC, TARMAC], "free roam shows every road");
        let cleaned = [stage[0], stage[2]];
        assert_eq!([own, side, other, beyond].map(|p| seen(&cleaned, p)), [ROAD, CLOSED_ROAD, CLOSED_ROAD, CLOSED_ROAD]);
    }

    #[test]
    fn heading_up_image_is_round_and_shows_the_road_under_the_car() {
        let cfg = MinimapCfg::default();
        let frame = Minimap::default().refresh(&cfg, [0.0, 0.0], [0.0, -1.0], false);
        let pic = paint_picture(&blank(), &cfg, &frame, [0.0, 0.0], 216.0, &[]);
        let lens = Lens::new(&cfg, 216, Shape::Round);
        let img = lens.warp(&pic, &cfg, &frame, [0.0, -1.0], &[], &[]);
        let near = lens.warp(&pic, &cfg, &frame, [0.0, -1.0], &[], &[([0.0, -60.0], [0.0, -1.0])]);
        let far = lens.warp(&pic, &cfg, &frame, [0.0, -1.0], &[], &[([0.0, 5000.0], [0.0, -1.0])]);
        let opponent_rows = |i: &[u8]| (0..216 * 216).filter(|p| i[p * 4..p * 4 + 4] == rgba(OPPONENT)).map(|p| p / 216).collect::<Vec<_>>();
        let car_row = (216.0 * cfg.car_y) as usize;
        assert!(opponent_rows(&img).is_empty());
        assert!(!opponent_rows(&near).is_empty() && opponent_rows(&near).iter().all(|&y| y < car_row), "an opponent ahead is above the car");
        assert!(!opponent_rows(&far).is_empty() && opponent_rows(&far).iter().all(|&y| y > car_row), "one far behind waits on the bottom rim");
        assert_eq!(img[3], 0, "corner is outside the circle");
        let row = (216.0 * cfg.car_y) as usize - 20;
        let o = (row * 216 + 108) * 4;
        assert_eq!(&img[o..o + 3], &[(TARMAC[0] * 255.0 + 0.5) as u8, (TARMAC[1] * 255.0 + 0.5) as u8, (TARMAC[2] * 255.0 + 0.5) as u8]);
    }

    #[test]
    fn a_trap_is_drawn_ahead_of_the_car_and_one_off_the_map_is_not() {
        let cfg = MinimapCfg::default();
        let frame = Minimap::default().refresh(&cfg, [0.0, 0.0], [0.0, -1.0], false);
        let pic = paint_picture(&blank(), &cfg, &frame, [0.0, 0.0], 216.0, &[]);
        let rows = |offset: V| {
            let img = Lens::new(&cfg, 216, Shape::Round).warp(&pic, &cfg, &frame, [0.0, -1.0], &[(offset, theme::RED)], &[]);
            (0..216 * 216).filter(|p| img[p * 4..p * 4 + 4] == rgba(theme::RED)).map(|p| p / 216).collect::<Vec<_>>()
        };
        let car_row = (216.0 * cfg.car_y) as usize;
        assert!(!rows([0.0, -60.0]).is_empty() && rows([0.0, -60.0]).iter().all(|&y| y < car_row));
        assert!(rows([0.0, 5000.0]).is_empty());
    }

    #[test]
    fn the_player_is_green_on_top_of_red_opponents() {
        let cfg = MinimapCfg::default();
        let frame = Minimap::default().refresh(&cfg, [0.0, 0.0], [0.0, -1.0], false);
        let pic = paint_picture(&blank(), &cfg, &frame, [0.0, 0.0], 216.0, &[]);
        let north = [0.0, -1.0];
        let img = Lens::new(&cfg, 216, Shape::Round).warp(&pic, &cfg, &frame, north, &[], &[([0.0, 0.0], north), ([0.0, -60.0], north), ([5000.0, 0.0], north)]);
        let count = |color| img.chunks(4).filter(|p| *p == rgba(color)).count();
        let arrow = count(ui::theme::GREEN);
        assert!(arrow > 0, "an opponent on the same spot hides the player");
        assert!(count(ui::theme::RED) > arrow, "both opponents elsewhere are drawn red");
    }

    #[test]
    fn a_marker_far_behind_stays_on_the_bottom_rim_at_any_tilt() {
        for tilt in [0.1, 0.2, 0.5] {
            let cfg = MinimapCfg { tilt, ..MinimapCfg::default() };
            let frame = Minimap::default().refresh(&cfg, [0.0, 0.0], [0.0, -1.0], false);
            let uv = map_uv(&cfg, &frame, [0.0, 5000.0]);
            assert!(uv[1] > 0.5, "tilt {tilt}: a marker 5 km behind landed at {uv:?}");
        }
    }

    #[test]
    fn a_marker_keeps_its_bearing_from_the_car_however_far_behind_it_is() {
        for tilt in [0.1, 0.2, 0.5] {
            let cfg = MinimapCfg { tilt, ..MinimapCfg::default() };
            let frame = Minimap::default().refresh(&cfg, [0.0, 0.0], [0.0, -1.0], false);
            let bearing = |offset: V| {
                let uv = map_uv(&cfg, &frame, offset);
                (uv[0] - 0.5).atan2(uv[1] - cfg.car_y).to_degrees()
            };
            for (x, z) in [(0.2, 1.0), (-0.2, 1.0), (1.0, 1.0)] {
                let (near, far) = (bearing([x * 10.0, z * 10.0]), bearing([x * 2000.0, z * 2000.0]));
                assert!((near - far).abs() < 0.5, "tilt {tilt}: {near} degrees from straight behind when near, {far} when far");
            }
        }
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
    fn a_filled_triangle_covers_exactly_the_pixels_whose_centres_are_inside_it() {
        let d = 12;
        for tri in [[[1.5, 2.0], [9.2, 3.7], [4.0, 11.6]], [[-3.0, -2.0], [5.5, 0.5], [0.0, 4.0]], [[10.0, 10.0], [14.0, 9.0], [11.0, 16.0]]] {
            let mut out = vec![0u8; d * d * 4];
            fill_triangle(&mut out, d, tri, [255; 4]);
            for y in 0..d {
                for x in 0..d {
                    let q = [x as f32 + 0.5, y as f32 + 0.5];
                    let edge = |a: V, b: V| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
                    let (e0, e1, e2) = (edge(tri[0], tri[1]), edge(tri[1], tri[2]), edge(tri[2], tri[0]));
                    let inside = (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0);
                    assert_eq!(out[(y * d + x) * 4 + 3] == 255, inside, "pixel {x},{y} of {tri:?}");
                }
            }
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
    #[test]
    fn a_map_point_missing_a_number_is_skipped_not_drawn_at_the_origin() {
        use serde_json::json;
        assert_eq!(pts_of(&json!([[1.0, 2.0], ["x", 3.0], [4.0]])), vec![[1.0, 2.0]]);
        assert_eq!(spots(&json!({"logPiles": [{"x": 5.0, "z": 6.0}, {"x": 7.0}]}), "logPiles"), vec![[5.0, 6.0]]);
    }

    #[test]
    fn ground_off_a_short_cover_grid_is_bare_ground_not_a_panic() {
        let d = MapData { cover: Arc::new(vec![0; 8]), cover_grid: 3, palette: vec![[0.1; 3]; 256], ..blank() };
        assert_eq!(d.ground(-400.0, -400.0), [0.1; 3], "the first cell is covered");
        assert_eq!(d.ground(400.0, 400.0), GROUND, "the last cell is missing from the cover");
    }

    #[test]
    fn snap_road_picks_the_nearest_road_sample() {
        let mut d = blank();
        d.road_pts = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]];
        assert_eq!(d.snap_road([96.0, 10.0]), [100.0, 0.0]);
        assert_eq!(d.snap_road([-60.0, -20.0]), [0.0, 0.0]);
        d.road_pts.clear();
        assert_eq!(d.snap_road([12.0, 34.0]), [12.0, 34.0], "no roads: the spot itself");
    }

    #[test]
    fn a_square_map_shows_ground_in_its_corners_where_a_round_one_is_clear() {
        let corner = |shape| {
            let lens = Lens::new(&MinimapCfg::default(), 100, shape);
            lens.blank[(10 * 100 + 10) * 4 + 3]
        };
        assert_eq!((corner(Shape::Round), corner(Shape::Square)), (0, 255));
    }
}
