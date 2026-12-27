//! Procedural Welsh-valley buildings as single low-poly meshes, plus the one painted atlas every building, shop and start line samples.

use crate::prims::js_round;
use crate::{Mesh, Rng};

pub const PPM: f64 = 32.0;
pub const STRIP_M: f64 = 8.0;
pub const STRIP_W: usize = 512;
pub const ATLAS_W: usize = 2 * STRIP_W;
pub const STRIPS: [&str; 16] = ["stone", "render", "clad", "darkwood", "slate", "rust", "bluetin", "detail", "chain", "soil", "wheat", "maize", "potatoes", "cabbages", "sunflowers", "rape"];
pub const STRIP_PX: usize = (STRIP_M * PPM) as usize;
pub const ATLAS_H: usize = STRIPS.len() * STRIP_PX;
pub const TYPES: [&str; 6] = ["Stone cottage", "Rendered cottage", "Stone terrace", "Timber hut", "Stone garage", "Dutch barn"];

fn detail(key: &str) -> [f64; 4] {
    match key {
        "door" => [0., 0., 32., 64.],
        "doorRed" => [36., 0., 32., 64.],
        "sash" => [72., 0., 32., 38.],
        "small" => [108., 0., 26., 32.],
        "arch" => [138., 0., 32., 51.],
        "roller" => [174., 0., 83., 77.],
        "solar" => [262., 0., 77., 38.],
        "pot" => [344., 0., 8., 12.],
        "white" => [356., 0., 8., 8.],
        _ => panic!("no detail cell {key}"),
    }
}

fn strip_index(strip: &str) -> usize {
    STRIPS.iter().position(|s| *s == strip).unwrap_or_else(|| panic!("no strip {strip}"))
}

fn strip_u(px: f64) -> f64 {
    let m = px.rem_euclid(STRIP_W as f64);
    (if m >= STRIP_W as f64 { 0.0 } else { m }) / ATLAS_W as f64
}

pub fn strip_uv(strip: &str, um: f64, vm: f64) -> [f32; 2] {
    let top = (strip_index(strip) * STRIP_PX) as f64;
    [strip_u(um * PPM) as f32, (1.0 - (top + STRIP_PX as f64 - vm.min(STRIP_M) * PPM) / ATLAS_H as f64) as f32]
}

pub fn detail_uv(key: &str) -> [f32; 2] {
    let [x, y, w, h] = detail(key);
    let top = (strip_index("detail") * STRIP_PX) as f64;
    [((x + w / 2.0) / ATLAS_W as f64) as f32, (1.0 - (top + y + h / 2.0) / ATLAS_H as f64) as f32]
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

pub fn cell_uv(c: Cell, fu: f64, fv: f64) -> [f32; 2] {
    let u = c.x as f64 + 0.5 + fu * (c.w as f64 - 1.0);
    let v = c.y as f64 + 0.5 + fv * (c.h as f64 - 1.0);
    [(u / ATLAS_W as f64) as f32, (1.0 - v / ATLAS_H as f64) as f32]
}

pub struct Atlas {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

enum Paint {
    Solid([f64; 3]),
    Gradient(Vec<(f64, [f64; 3])>, f64, f64),
}

fn parse_hex(s: &str) -> [f64; 3] {
    let n = u32::from_str_radix(&s[1..], 16).unwrap();
    [(n >> 16) as f64, (n >> 8 & 255) as f64, (n & 255) as f64]
}

fn clamp8(v: f64) -> u8 {
    v.round_ties_even().clamp(0.0, 255.0) as u8
}

fn shade_hex(hex: &str, k: f64) -> String {
    let [r, g, b] = parse_hex(hex);
    let f = |v: f64| js_round(v * k).clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", f(r), f(g), f(b))
}

struct Canvas {
    px: Vec<u8>,
    alpha: f64,
    clip: Option<Vec<(f64, f64)>>,
    path: Vec<(f64, f64)>,
    r: Rng,
}

impl Canvas {
    fn rnd(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.r.next()
    }

    fn in_clip(&self, x: f64, y: f64) -> bool {
        let Some(poly) = &self.clip else { return true };
        let mut inside = false;
        let mut j = poly.len() - 1;
        for i in 0..poly.len() {
            let (xi, yi) = poly[i];
            let (xj, yj) = poly[j];
            if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    fn fill(&mut self, x: f64, y: f64, w: f64, h: f64, paint: &Paint) {
        let (aw, ah, sw) = (ATLAS_W as i64, ATLAS_H as i64, STRIP_W as i64);
        let (y0, y1) = ((js_round(y) as i64).max(0), (js_round(y + h) as i64).min(ah));
        let (x0, x1) = ((js_round(x) as i64).max(0), (js_round(x + w) as i64).min(sw));
        for yy in y0..y1 {
            for xx in x0..x1 {
                if !self.in_clip(xx as f64 + 0.5, yy as f64 + 0.5) {
                    continue;
                }
                let col = match paint {
                    Paint::Solid(c) => *c,
                    Paint::Gradient(stops, gy0, gy1) => gradient_at(stops, *gy0, *gy1, yy as f64 + 0.5),
                };
                let o = (yy * aw + xx) as usize * 4;
                let a = self.alpha;
                for k in 0..3 {
                    self.px[o + k] = clamp8(self.px[o + k] as f64 * (1.0 - a) + col[k] * a);
                }
                self.px[o + 3] = clamp8(self.px[o + 3] as f64 * (1.0 - a) + 255.0 * a);
            }
        }
    }

    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, col: &str) {
        let p = Paint::Solid(parse_hex(col));
        let x = x.rem_euclid(STRIP_W as f64);
        self.fill(x, y, w, h, &p);
        if x + w > STRIP_W as f64 {
            self.fill(x - STRIP_W as f64, y, w, h, &p);
        }
    }

    fn clear(&mut self, y: usize) {
        for row in y..y + STRIP_PX {
            self.px[row * ATLAS_W * 4..row * ATLAS_W * 4 + STRIP_W * 4].fill(0);
        }
    }

    fn arc(&mut self, cx: f64, cy: f64, r: f64, a0: f64, a1: f64) {
        let span = a1 - a0 + if a1 < a0 { 2.0 * std::f64::consts::PI } else { 0.0 };
        for i in 0..=16 {
            let a = a0 + span * i as f64 / 16.0;
            self.path.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
}

fn gradient_at(stops: &[(f64, [f64; 3])], y0: f64, y1: f64, y: f64) -> [f64; 3] {
    let t = ((y - y0) / (y1 - y0)).clamp(0.0, 1.0);
    for i in 1..stops.len() {
        if t <= stops[i].0 {
            let ((ta, a), (tb, b)) = (stops[i - 1], stops[i]);
            let f = (t - ta) / (if tb - ta == 0.0 { 1.0 } else { tb - ta });
            return [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
        }
    }
    stops[stops.len() - 1].1
}

pub fn paint_atlas() -> Atlas {
    let mut g = Canvas { px: vec![0; ATLAS_W * ATLAS_H * 4], alpha: 1.0, clip: None, path: vec![], r: Rng::new(7) };
    let top = |s: &str| (strip_index(s) * STRIP_PX) as f64;
    let (aw, sp) = (STRIP_W as f64, STRIP_PX as f64);

    let y0 = top("stone");
    g.rect(0.0, y0, aw, sp, "#6f685e");
    let stones = ["#8a8072", "#7a7468", "#9a8a70", "#6a645c", "#a09482", "#857560", "#5e5a55"];
    let mut y = 0.0;
    while y < sp {
        let h = js_round(g.rnd(5.0, 11.0));
        let mut x = g.rnd(0.0, 10.0);
        while x < aw {
            let w = js_round(g.rnd(7.0, 20.0));
            let col = stones[(g.r.next() * stones.len() as f64).floor() as usize];
            let k = g.rnd(0.85, 1.15);
            g.rect(x + 1.0, y0 + y + 1.0, w - 1.0, h - 1.0, &shade_hex(col, k));
            g.rect(x + 1.0, y0 + y + 1.0, w - 1.0, 1.0, &shade_hex(col, k * 1.2));
            g.rect(x + 1.0, y0 + y + h - 1.0, w - 1.0, 1.0, &shade_hex(col, k * 0.7));
            x += w;
        }
        y += h;
    }

    let y0 = top("render");
    g.rect(0.0, y0, aw, sp, "#d6cf9e");
    for _ in 0..400 {
        g.alpha = 0.08;
        let (x, y, w, h) = (g.rnd(0.0, aw), y0 + g.rnd(0.0, sp), g.rnd(4.0, 30.0), g.rnd(3.0, 20.0));
        let col = if g.r.next() < 0.5 { "#a8a070" } else { "#efe9c0" };
        g.rect(x, y, w, h, col);
    }
    for _ in 0..60 {
        g.alpha = 0.12;
        let (x, y, w, h) = (g.rnd(0.0, aw), y0 + sp - g.rnd(30.0, 120.0), g.rnd(2.0, 6.0), g.rnd(20.0, 100.0));
        g.rect(x, y, w, h, "#7f7a58");
    }
    g.alpha = 1.0;
    g.rect(0.0, y0 + sp - 10.0, aw, 10.0, "#77736a");

    for (s, base) in [("clad", "#6e5338"), ("darkwood", "#4a3326")] {
        let y0 = top(s);
        let h = 7.0;
        let mut i = 0.0;
        while i * h < sp {
            let col = shade_hex(base, g.rnd(0.85, 1.12));
            g.rect(0.0, y0 + i * h, aw, h, &col);
            g.rect(0.0, y0 + i * h + h - 1.0, aw, 1.0, &shade_hex(base, 0.45));
            g.rect(0.0, y0 + i * h, aw, 1.0, &shade_hex(base, 1.25));
            i += 1.0;
        }
        for _ in 0..300 {
            g.alpha = 0.15;
            let (x, y, w) = (g.rnd(0.0, aw), y0 + g.rnd(0.0, sp), g.rnd(6.0, 30.0));
            g.rect(x, y, w, 1.0, &shade_hex(base, 0.6));
        }
        g.alpha = 1.0;
    }

    let y0 = top("slate");
    g.rect(0.0, y0, aw, sp, "#2c2e33");
    let mut row = 0;
    while (row * 8) as f64 <= sp - 1.0 {
        let ry = y0 + (row * 8) as f64;
        let mut x = ((row % 2) * 5) as f64;
        while x < aw {
            let k = g.rnd(0.8, 1.2);
            g.rect(x, ry, 9.0, 7.0, &shade_hex("#5a5c64", k));
            g.rect(x, ry + 6.0, 9.0, 1.0, &shade_hex("#5a5c64", k * 0.6));
            if g.r.next() < 0.04 {
                let (dx, dy) = (g.rnd(1.0, 6.0), g.rnd(1.0, 5.0));
                g.rect(x + dx, ry + dy, 2.0, 2.0, "#8c9468");
            }
            x += 10.0;
        }
        row += 1;
    }

    for (s, base, rustiness) in [("rust", "#8a3b2a", 3.0), ("bluetin", "#33475a", 0.6)] {
        let y0 = top(s);
        for x in 0..STRIP_W {
            let k = 0.8 + 0.3 * (x as f64 / 4.0 * std::f64::consts::PI * 2.0).sin();
            g.rect(x as f64, y0, 1.0, sp, &shade_hex(base, k));
        }
        let mut i = 0.0;
        while i < 120.0 * rustiness {
            g.alpha = g.rnd(0.1, 0.35);
            let (x, y, w, h) = (g.rnd(0.0, aw), y0 + g.rnd(0.0, sp), g.rnd(3.0, 25.0), g.rnd(10.0, 80.0));
            let col = if g.r.next() < 0.5 { "#5a2a1c" } else { "#9a5a30" };
            g.rect(x, y, w, h, col);
            i += 1.0;
        }
        g.alpha = 1.0;
    }

    let y0 = top("detail") as usize;
    g.clear(y0);
    let y0 = y0 as f64;
    let cell = |k: &str| {
        let [x, y, w, h] = detail(k);
        (x, y0 + y, w, h)
    };
    for (key, col) in [("door", "#4a3a2c"), ("doorRed", "#b8332a")] {
        let (x, y, w, h) = cell(key);
        g.rect(x, y, w, h, &shade_hex(col, 0.55));
        for i in 0..6 {
            let c = shade_hex(col, g.rnd(0.9, 1.1));
            g.rect(x + 2.0 + i as f64 * 5.0, y + 2.0, 4.0, h - 2.0, &c);
        }
        g.rect(x + w - 7.0, y + h / 2.0, 2.0, 2.0, "#c8b060");
    }
    fn sash(g: &mut Canvas, x: f64, y: f64, w: f64, h: f64, frame: &str) {
        g.rect(x, y, w, h, frame);
        let stops = vec![(0.0, parse_hex("#9fb4c4")), (0.5, parse_hex("#3a4a58")), (1.0, parse_hex("#1c242c"))];
        let (gy, gh) = (y + 3.0, h - 9.0);
        g.fill(x + 3.0, gy, w - 6.0, gh, &Paint::Gradient(stops, gy, gy + gh));
        g.rect(x + w / 2.0 - 1.0, y + 3.0, 2.0, h - 9.0, frame);
        g.rect(x + 3.0, y + (h - 6.0) / 2.0, w - 6.0, 2.0, frame);
        g.rect(x, y + h - 5.0, w, 5.0, "#8c887e");
    }
    let (x, y, w, h) = cell("sash");
    sash(&mut g, x, y, w, h, "#e8e6de");
    let (x, y, w, h) = cell("small");
    sash(&mut g, x, y, w, h, "#3a3530");
    let (x, y, w, h) = cell("arch");
    g.path.clear();
    g.path.push((x, y + h));
    g.path.push((x, y + w / 2.0));
    g.arc(x + w / 2.0, y + w / 2.0, w / 2.0, std::f64::consts::PI, 0.0);
    g.path.push((x + w, y + h));
    g.clip = Some(g.path.clone());
    sash(&mut g, x, y, w, h, "#ece9e0");
    g.clip = None;
    let (x, y, w, h) = cell("roller");
    g.rect(x, y, w, h, "#3a2a20");
    let mut i = 0.0;
    while i * 4.0 < h - 3.0 {
        let c = shade_hex("#7a6050", g.rnd(0.95, 1.05));
        g.rect(x + 3.0, y + 3.0 + i * 4.0, w - 6.0, 3.0, &c);
        i += 1.0;
    }
    let (x, y, w, h) = cell("solar");
    g.rect(x, y, w, h, "#b0b4b8");
    for i in 0..6 {
        for j in 0..3 {
            let c = shade_hex("#2a3f78", g.rnd(0.9, 1.15));
            g.rect(x + 2.0 + i as f64 * 12.3, y + 2.0 + j as f64 * 11.5, 11.0, 10.5, &c);
        }
    }
    let (x, y, w, h) = cell("pot");
    g.rect(x, y, w, h, "#9a5a3a");
    let (x, y, w, h) = cell("white");
    g.rect(x, y, w, h, "#ffffff");

    let y0 = top("chain");
    g.clear(y0 as usize);
    for x in (0..STRIP_W).step_by(8) {
        for y in (0..STRIP_PX).step_by(8) {
            for k in 0..8 {
                g.rect((x + k) as f64, y0 + (y + k) as f64, 2.0, 1.0, "#ffffff");
                g.rect((x + 7 - k) as f64, y0 + (y + k) as f64, 2.0, 1.0, "#ffffff");
            }
        }
    }

    for (name, base) in [("soil", "#d9d0c6"), ("wheat", "#ece3c4"), ("maize", "#e4ecd6"), ("potatoes", "#e2e8d4"), ("cabbages", "#e8efe0"), ("sunflowers", "#eaecd2"), ("rape", "#f4efc8")] {
        let y0 = top(name);
        g.rect(0.0, y0, aw, sp, base);
        g.clip = Some(vec![(0.0, y0), (aw, y0), (aw, y0 + sp), (0.0, y0 + sp)]);
        let marks = match name {
            "soil" => 700,
            "wheat" => 900,
            "maize" => 450,
            "potatoes" => 260,
            "cabbages" => 120,
            "sunflowers" => 700,
            _ => 1400,
        };
        for _ in 0..marks {
            let (x, y) = (g.rnd(0.0, aw), y0 + g.rnd(0.0, sp));
            let dark = g.r.next() < 0.6;
            let col = if dark { shade_hex(base, g.rnd(0.55, 0.8)) } else { shade_hex(base, 1.08) };
            g.alpha = if dark { 0.35 } else { 0.5 };
            let (r1, r2) = (g.r.next(), g.r.next());
            match name {
                "soil" => g.rect(x, y, 2.0 + r1 * 7.0, 2.0 + r2 * 4.0, &col),
                "wheat" => g.rect(x, y, 1.0, 8.0 + r1 * 20.0, &col),
                "maize" => {
                    g.rect(x, y, 3.0, 14.0 + r1 * 20.0, &col);
                    g.rect(x + 1.0, y, 1.0, 12.0, &shade_hex(base, 0.5));
                }
                "potatoes" => g.rect(x, y, 5.0 + r1 * 9.0, 5.0 + r2 * 7.0, &col),
                "cabbages" => {
                    let r = 5.0 + r1 * 11.0;
                    g.rect(x - r, y - r, 2.0 * r, 1.0, &col);
                    g.rect(x - r, y + r, 2.0 * r, 1.0, &col);
                    g.rect(x - r, y - r, 1.0, 2.0 * r, &col);
                    g.rect(x + r, y - r, 1.0, 2.0 * r, &col);
                }
                "sunflowers" => g.rect(x, y, 2.0, 2.0, &col),
                _ => g.rect(x, y, 1.0 + r1 * 2.0, 1.0 + r2 * 2.0, &col),
            }
        }
        g.alpha = 1.0;
        g.clip = None;
    }

    let (y0, free) = (top("detail") + 80.0, sp - 80.0);
    g.rect(0.0, y0, aw, free, "#d9d0c6");
    for _ in 0..500 {
        let (x, y) = (g.rnd(0.0, aw), y0 + g.rnd(0.0, free - 4.0));
        let w = g.rnd(2.0, 8.0);
        g.rect(x, y, w, 3.0, "#b4aca4");
    }
    for x in (0..STRIP_W).step_by(16) {
        g.rect(x as f64 + 4.0, y0, 7.0, free, "#9c948c");
        for y in (0..free as usize - 8).step_by(8) {
            let (dx, dy) = (g.rnd(5.0, 7.0), g.rnd(0.0, 3.0));
            g.rect(x as f64 + dx, y0 + y as f64 + dy, 4.0, 4.0, "#fff4c8");
        }
    }

    for i in (0..g.px.len()).step_by(4) {
        if g.px[i + 3] == 0 {
            continue;
        }
        let n = (g.r.next() - 0.5) * 14.0;
        for k in 0..3 {
            g.px[i + k] = clamp8(g.px[i + k] as f64 + n);
        }
    }
    crate::adverts::paint(&mut g.px);
    Atlas { width: ATLAS_W, height: ATLAS_H, rgba: g.px }
}

#[derive(Clone, Copy)]
pub(crate) struct V3(pub f64, pub f64, pub f64);

impl V3 {
    pub(crate) fn add(self, o: V3) -> V3 {
        V3(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
    pub(crate) fn scaled(self, s: f64) -> V3 {
        V3(self.0 * s, self.1 * s, self.2 * s)
    }
    pub(crate) fn plus(self, o: V3, s: f64) -> V3 {
        self.add(o.scaled(s))
    }
    pub(crate) fn neg(self) -> V3 {
        self.scaled(-1.0)
    }
    pub(crate) fn dot(self, o: V3) -> f64 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    pub(crate) fn cross(self, b: V3) -> V3 {
        V3(self.1 * b.2 - self.2 * b.1, self.2 * b.0 - self.0 * b.2, self.0 * b.1 - self.1 * b.0)
    }
    pub(crate) fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub(crate) fn norm(self) -> V3 {
        let l = self.len();
        self.scaled(1.0 / if l == 0.0 { 1.0 } else { l })
    }
}

pub(crate) const X: V3 = V3(1.0, 0.0, 0.0);
pub(crate) const Y: V3 = V3(0.0, 1.0, 0.0);
pub(crate) const Z: V3 = V3(0.0, 0.0, 1.0);

fn clip(pts: &[V3], axis: V3, min: f64) -> Vec<V3> {
    let mut out = Vec::with_capacity(pts.len() + 1);
    for (i, &p) in pts.iter().enumerate() {
        let q = pts[(i + 1) % pts.len()];
        let (dp, dq) = (p.dot(axis) - min, q.dot(axis) - min);
        if dp >= 0.0 {
            out.push(p);
        }
        if dp * dq < 0.0 {
            out.push(p.plus(q.add(p.neg()), dp / (dp - dq)));
        }
    }
    out
}

#[derive(Clone, Default)]
pub(crate) struct Builder {
    p: Vec<f64>,
    n: Vec<f64>,
    uv: Vec<f64>,
    c: Vec<f64>,
    pub tint: Option<[f64; 3]>,
}

impl Builder {
    pub(crate) fn poly(&mut self, pts: &[V3], a: V3, b: V3, strip: &str) {
        let n = a.cross(b).norm();
        let s = strip_index(strip) as f64;
        let v0 = pts.iter().map(|p| p.dot(b)).fold(f64::INFINITY, f64::min);
        let tile = STRIP_W as f64 / PPM;
        let u0 = pts.iter().map(|p| p.dot(a)).fold(f64::INFINITY, f64::min);
        let u1 = pts.iter().map(|p| p.dot(a)).fold(f64::NEG_INFINITY, f64::max);
        for k in ((u0 / tile + 1e-9).floor() as i64)..((u1 / tile - 1e-9).ceil() as i64) {
            let left = k as f64 * tile;
            let piece = clip(&clip(pts, a, left), a.neg(), -(left + tile));
            if piece.len() < 3 {
                continue;
            }
            let uvs: Vec<[f64; 2]> = piece
                .iter()
                .map(|p| {
                    let px = ((p.dot(a) - left) * PPM).clamp(0.0, STRIP_W as f64 - 0.01);
                    [px / ATLAS_W as f64, 1.0 - (s * STRIP_M + STRIP_M - STRIP_M.min(p.dot(b) - v0)) * PPM / ATLAS_H as f64]
                })
                .collect();
            self.fan(&piece, &uvs, n);
        }
    }

    pub(crate) fn quad(&mut self, o: V3, a: V3, b: V3, w: f64, h: f64, strip: &str) {
        let ow = o.plus(a, w);
        self.poly(&[o, ow, ow.plus(b, h), o.plus(b, h)], a, b, strip);
    }

    pub(crate) fn decal(&mut self, o: V3, a: V3, b: V3, key: &str, w: Option<f64>, h: Option<f64>) {
        let [x, y, pw, ph] = detail(key);
        let n = a.cross(b).norm();
        let t = (strip_index("detail") * STRIP_PX) as f64;
        let o = o.plus(n, 0.02);
        let (w, h) = (w.unwrap_or(pw / PPM), h.unwrap_or(ph / PPM));
        let u = |px: f64| px / ATLAS_W as f64;
        let v = |py: f64| 1.0 - (t + py) / ATLAS_H as f64;
        let ow = o.plus(a, w);
        let pts = [o, ow, ow.plus(b, h), o.plus(b, h)];
        let uvs = [[u(x + 0.5), v(y + ph - 0.5)], [u(x + pw - 0.5), v(y + ph - 0.5)], [u(x + pw - 0.5), v(y + 0.5)], [u(x + 0.5), v(y + 0.5)]];
        self.fan(&pts, &uvs, n);
    }

    pub(crate) fn boxed(&mut self, c: V3, sx: f64, sy: f64, sz: f64, strip: &str, top_strip: &str) {
        let lo = V3(c.0 - sx / 2.0, c.1, c.2 - sz / 2.0);
        let hi = V3(c.0 + sx / 2.0, c.1 + sy, c.2 + sz / 2.0);
        self.quad(V3(lo.0, lo.1, hi.2), X, Y, sx, sy, strip);
        self.quad(V3(hi.0, lo.1, lo.2), X.neg(), Y, sx, sy, strip);
        self.quad(V3(hi.0, lo.1, hi.2), Z.neg(), Y, sz, sy, strip);
        self.quad(V3(lo.0, lo.1, lo.2), Z, Y, sz, sy, strip);
        self.quad(V3(lo.0, hi.1, hi.2), X, Z.neg(), sx, sz, top_strip);
    }

    pub(crate) fn fan(&mut self, pts: &[V3], uvs: &[[f64; 2]], n: V3) {
        for i in 1..pts.len() - 1 {
            for k in [0, i, i + 1] {
                self.p.extend([pts[k].0, pts[k].1, pts[k].2]);
                self.n.extend([n.0, n.1, n.2]);
                self.uv.extend(uvs[k]);
                self.c.extend(self.tint.unwrap_or([1.0; 3]));
            }
        }
    }

    pub(crate) fn flat(&mut self, a: V3, b: V3, c: V3) {
        let up = b.plus(a, -1.0).cross(c.plus(a, -1.0)).1 > 0.0;
        let (b, c) = if up { (b, c) } else { (c, b) };
        let [u, v] = detail_uv("white");
        self.fan(&[a, b, c], &[[u as f64, v as f64]; 3], Y);
    }

    pub(crate) fn append(&mut self, o: Builder, x: f64, y: f64, z: f64, yaw: f64) {
        let (s, c) = yaw.sin_cos();
        for (p, n) in o.p.chunks(3).zip(o.n.chunks(3)) {
            self.p.extend([p[0] * c + p[2] * s + x, p[1] + y, -p[0] * s + p[2] * c + z]);
            self.n.extend([n[0] * c + n[2] * s, n[1], -n[0] * s + n[2] * c]);
        }
        self.uv.extend(o.uv);
        self.c.extend(o.c);
    }

    pub(crate) fn finish(self) -> Mesh {
        let mut col = Vec::with_capacity(self.n.len());
        for (c, t) in self.n.chunks(3).zip(self.c.chunks(3)) {
            let k = crate::sunlight([c[0], c[1], c[2]]);
            col.extend(t.iter().map(|t| (k * t) as f32));
        }
        let f = |v: Vec<f64>| v.into_iter().map(|x| x as f32).collect();
        Mesh { pos: f(self.p), nrm: f(self.n), uv: f(self.uv), col }
    }
}

pub(crate) struct Gable<'a> {
    pub ox: f64,
    pub w: f64,
    pub d: f64,
    pub h: f64,
    pub rise: f64,
    pub over: f64,
    pub wall: &'a str,
    pub gable: &'a str,
}

pub(crate) fn gabled(m: &mut Builder, g: Gable) {
    let Gable { ox, w, d, h, rise, over, wall, gable } = g;
    let (hw, hd) = (w / 2.0, d / 2.0);
    m.quad(V3(ox - hw, 0.0, hd), X, Y, w, h, wall);
    m.quad(V3(ox + hw, 0.0, -hd), X.neg(), Y, w, h, wall);
    m.poly(&[V3(ox + hw, 0.0, hd), V3(ox + hw, 0.0, -hd), V3(ox + hw, h, -hd), V3(ox + hw, h + rise, 0.0), V3(ox + hw, h, hd)], Z.neg(), Y, gable);
    m.poly(&[V3(ox - hw, 0.0, -hd), V3(ox - hw, 0.0, hd), V3(ox - hw, h, hd), V3(ox - hw, h + rise, 0.0), V3(ox - hw, h, -hd)], Z, Y, gable);
    gabled_roof(m, ox, w, d, h, rise, over);
}

pub(crate) fn gabled_roof(m: &mut Builder, ox: f64, w: f64, d: f64, h: f64, rise: f64, over: f64) {
    let (hw, hd) = (w / 2.0, d / 2.0);
    let slope = rise.hypot(hd);
    let lift = 0.12;
    for side in [1.0, -1.0] {
        let s = V3(0.0, rise, -side * hd).norm();
        let a = if side > 0.0 { X } else { X.neg() };
        let eave = V3(ox - side * (hw + over), h + lift, side * hd).plus(s, -over);
        m.quad(eave, a, s, w + 2.0 * over, slope + over, "slate");
        m.quad(eave.plus(Y, -0.18), a, Y, w + 2.0 * over, 0.18, "darkwood");
    }
}

pub(crate) fn chimney(m: &mut Builder, x: f64, h: f64, rise: f64, z: f64, strip: &str) {
    m.boxed(V3(x, h, z), 0.7, rise + 1.0, 0.6, strip, "slate");
    m.boxed(V3(x, h + rise + 1.0, z), 0.16, 0.35, 0.16, "rust", "rust");
}

pub(crate) fn front(m: &mut Builder, d: f64, x: f64, y: f64, key: &str, w: Option<f64>, h: Option<f64>) {
    let wid = w.unwrap_or(detail(key)[2] / PPM);
    m.decal(V3(x - wid / 2.0, y, d / 2.0), X, Y, key, w, h);
}

#[derive(Clone, Copy, Default)]
pub struct Size {
    pub l: Option<f64>,
    pub w: Option<f64>,
    pub h: Option<f64>,
}

const BARN_WALL_M: f64 = 4.2;

fn barn_rise(d: f64) -> f64 {
    3.5f64.min(d * 0.25)
}

fn barn_posts(w: f64) -> impl Iterator<Item = f64> {
    let bays = js_round(w / 4.5) as usize;
    (0..=bays).map(move |i| -w / 2.0 + 0.1 + (w - 0.2) * i as f64 / bays as f64)
}

pub fn open_solids(kind: &str, l: f64, w: f64) -> Option<Vec<crate::Solid>> {
    let roof = [BARN_WALL_M, BARN_WALL_M + barn_rise(w)];
    (kind == "Dutch barn").then(|| crate::open_front(l, w, BARN_WALL_M, barn_posts(l), w / 2.0 - 0.1, 0.2, roof))
}

pub fn build(kind: &str, seed: u32, size: Size) -> Option<Mesh> {
    if crate::farms::footprint(kind).is_some() {
        return crate::farms::build_building(kind, seed, 0);
    }
    let size = Size { l: size.l.filter(|v| *v != 0.0), w: size.w.filter(|v| *v != 0.0), h: size.h.filter(|v| *v != 0.0) };
    let mut r = Rng::new(seed);
    let mut m = Builder::default();
    let rv = |r: &mut Rng, v: Option<f64>, a: f64, b: f64| v.unwrap_or_else(|| a + r.next() * b);
    match kind {
        "Stone cottage" => {
            let two = match size.h {
                Some(h) => h > 6.0,
                None => r.next() < 0.4,
            };
            let w = rv(&mut r, size.l, 7.0, 4.0);
            let d = rv(&mut r, size.w, 5.0, 1.0);
            let h = if two { 4.8 } else { 2.8 };
            let rise = 2.0 + r.next() * 0.6;
            gabled(&mut m, Gable { ox: 0.0, w, d, h, rise, over: 0.3, wall: "stone", gable: "stone" });
            chimney(&mut m, w / 2.0 - 0.4, h, rise, 0.0, "stone");
            if r.next() < 0.6 {
                chimney(&mut m, -w / 2.0 + 0.4, h, rise, 0.0, "stone");
            }
            front(&mut m, d, 0.0, 0.0, "door", None, None);
            for sx in [-1.0, 1.0] {
                front(&mut m, d, sx * w / 4.0, 0.9, "small", None, None);
                if two {
                    front(&mut m, d, sx * w / 4.0, 3.1, "small", None, None);
                }
            }
        }
        "Rendered cottage" => {
            let w = rv(&mut r, size.l, 7.0, 3.0);
            let d = size.w.unwrap_or(5.0);
            let (h, rise) = (2.9, 2.2);
            let gable = if r.next() < 0.5 { "slate" } else { "render" };
            gabled(&mut m, Gable { ox: 0.0, w, d, h, rise, over: 0.3, wall: "render", gable });
            chimney(&mut m, w / 2.0 - 0.4, h, rise, 0.0, "render");
            for sx in [-1.0, 1.0] {
                front(&mut m, d, sx * w / 4.0, 0.8, "arch", None, None);
            }
            m.decal(V3(-w / 2.0, 0.0, 1.6f64.min(d / 2.0 - 1.1)), Z, Y, "door", None, None);
        }
        "Stone terrace" => {
            let len = size.l;
            let n = match len {
                Some(l) => js_round(l / 5.2).max(1.0),
                None => 2.0 + (r.next() * 3.0).floor(),
            };
            let w = len.unwrap_or(n * 5.2);
            let unit = w / n;
            let d = size.w.unwrap_or(5.5);
            let (h, rise) = (4.6, 2.0);
            gabled(&mut m, Gable { ox: 0.0, w, d, h, rise, over: 0.3, wall: "stone", gable: "stone" });
            for i in 0..=n as usize {
                chimney(&mut m, (w / 2.0 - 0.4).min((-w / 2.0 + 0.4).max(-w / 2.0 + i as f64 * unit)), h, rise, 0.0, "stone");
            }
            for i in 0..n as usize {
                let cx = -w / 2.0 + unit * (i as f64 + 0.5);
                let flip = if r.next() < 0.5 { 1.0 } else { -1.0 };
                front(&mut m, d, cx + flip * 1.2, 0.0, "door", None, None);
                front(&mut m, d, cx - flip * 1.0, 0.9, "small", None, None);
                front(&mut m, d, cx - flip * 1.0, 3.0, "small", None, None);
                front(&mut m, d, cx + flip * 1.2, 3.0, "small", None, None);
            }
        }
        "Timber hut" => {
            let w = rv(&mut r, size.l, 6.0, 3.0);
            let d = size.w.unwrap_or_else(|| 4.0 + r.next());
            let (h, rise) = (2.5, 1.4);
            gabled(&mut m, Gable { ox: 0.0, w, d, h, rise, over: 0.45, wall: "clad", gable: "clad" });
            front(&mut m, d, -w / 4.0, 0.0, "doorRed", Some(1.0), Some(2.1));
            front(&mut m, d, w / 4.0, 0.0, "doorRed", Some(1.0), Some(2.1));
            let sl = V3(0.0, rise, -d / 2.0).norm();
            let n = X.cross(sl);
            if r.next() < 0.7 {
                m.decal(V3(-1.2, 2.5 + 0.14, d / 2.0).plus(sl, 0.6).plus(n, 0.02), X, sl, "solar", None, None);
            }
        }
        "Stone garage" => {
            let w = rv(&mut r, size.l, 6.0, 2.0);
            let d = size.w.unwrap_or_else(|| 4.0 + r.next());
            let (h, rise) = (2.7, 1.6);
            gabled(&mut m, Gable { ox: 0.0, w, d, h, rise, over: 0.35, wall: "stone", gable: "darkwood" });
            m.decal(V3(w / 2.0, 0.0, 1.3f64.min(d / 2.0 - 0.1)), Z.neg(), Y, "roller", None, None);
        }
        "Dutch barn" => {
            let w = rv(&mut r, size.l, 14.0, 10.0);
            let d = size.w.unwrap_or_else(|| 9.0 + r.next() * 3.0);
            let h = BARN_WALL_M;
            let rise = barn_rise(d);
            let (over, segs) = (0.4, 8usize);
            let (hw, hd) = (w / 2.0, d / 2.0);
            m.quad(V3(hw, 0.0, -hd), X.neg(), Y, w, h, "bluetin");
            for sx in [1.0, -1.0] {
                let a = if sx > 0.0 { Z.neg() } else { Z };
                let mut pts: Vec<V3> = (0..=segs)
                    .map(|i| {
                        let t = std::f64::consts::PI * i as f64 / segs as f64;
                        V3(sx * hw, h + rise * t.sin(), sx * hd * t.cos())
                    })
                    .collect();
                let strip = if sx > 0.0 && r.next() < 0.5 { "clad" } else { "bluetin" };
                m.quad(V3(sx * hw, 0.0, sx * hd), a, Y, d, h, strip);
                if sx <= 0.0 {
                    pts.reverse();
                }
                m.poly(&pts, a, Y, "bluetin");
            }
            let arc = |t: f64| V3(0.0, h + 0.08 + (rise + 0.1) * t.sin(), (hd + over) * t.cos());
            for i in 0..segs {
                let p = arc(std::f64::consts::PI * i as f64 / segs as f64);
                let q = arc(std::f64::consts::PI * (i + 1) as f64 / segs as f64);
                let b = V3(q.0 - p.0, q.1 - p.1, q.2 - p.2);
                m.quad(V3(-hw - 0.3, p.1, p.2), X, b.norm(), w + 0.6, b.len(), "rust");
            }
            for x in barn_posts(w) {
                m.boxed(V3(x, 0.0, hd - 0.1), 0.2, h, 0.2, "bluetin", "bluetin");
            }
        }
        _ => return None,
    }
    Some(m.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dutch_barn_is_solid_where_it_is_drawn_and_open_at_the_front() {
        for (l, w) in [(14.0, 9.0), (22.0, 12.0)] {
            let solids = open_solids("Dutch barn", l, w).unwrap();
            let mesh = build("Dutch barn", 3, Size { l: Some(l), w: Some(w), h: None }).unwrap();
            for p in crate::points_between(&mesh, 0.0, 4.2) {
                assert!(solids.iter().any(|s| s.holds(p, 0.02)), "drawn at {p:?} but not solid");
            }
            let between_posts = (barn_posts(l).next().unwrap() + barn_posts(l).nth(1).unwrap()) / 2.0;
            for z in [w, w / 2.0, 0.0, -w / 2.0 + 0.5] {
                assert!(!solids.iter().any(|s| s.holds([between_posts, 1.0, z], 0.0)), "the way in is blocked at z {z}");
            }
        }
        assert!(open_solids("Stone garage", 6.0, 4.0).is_none());
    }

    #[test]
    fn same_seed_same_building_and_all_types_build() {
        for t in TYPES {
            let a = build(t, 5, Size::default()).unwrap();
            let b = build(t, 5, Size::default()).unwrap();
            assert_eq!(a.pos, b.pos);
            assert!(a.tris() > 0);
            assert_eq!(a.pos.len(), a.nrm.len());
            assert_eq!(a.pos.len() / 3 * 2, a.uv.len());
            assert_eq!(a.pos.len(), a.col.len());
        }
        assert!(build("nope", 1, Size::default()).is_none());
    }

    #[test]
    fn size_overrides_footprint() {
        let m = build("Stone garage", 3, Size { l: Some(10.0), w: Some(6.0), h: None }).unwrap();
        let max_x = m.pos.chunks(3).map(|p| p[0]).fold(f32::MIN, f32::max);
        assert!(max_x >= 5.0);
    }

    #[test]
    fn doors_stay_on_their_wall_whatever_the_footprint() {
        for kind in TYPES {
            for (l, w) in [(None, None), (Some(6.0), Some(3.0)), (Some(12.0), Some(9.0))] {
                for seed in 0..20 {
                    let m = build(kind, seed, Size { l, w, h: None }).unwrap();
                    let ground = || m.pos.chunks(3).zip(m.nrm.chunks(3)).filter(|(p, _)| p[1] == 0.0);
                    for axis in [0, 2] {
                        let wall = ground().filter(|(_, n)| n[axis].abs() > 0.99).map(|(p, _)| p[axis].abs()).fold(0.0, f32::max);
                        let widest = ground().map(|(p, _)| p[axis].abs()).fold(0.0, f32::max);
                        assert!(widest <= wall + 1e-4, "{kind} {l:?} x {w:?}, seed {seed}: a door reaches {widest} m, past the wall at {wall} m");
                    }
                }
            }
        }
    }

    #[test]
    fn a_zero_length_terrace_is_built_as_if_its_length_were_unset() {
        let unset = build("Stone terrace", 5, Size { l: None, w: None, h: None }).unwrap();
        let zero = build("Stone terrace", 5, Size { l: Some(0.0), w: None, h: None }).unwrap();
        assert_eq!(unset.pos, zero.pos);
    }

    #[test]
    fn a_wall_crossing_the_strip_width_is_never_squashed_or_mirrored() {
        let mut m = Builder::default();
        m.quad(V3(-5.0, 0.0, 0.0), X, Y, 40.0, 3.0, "stone");
        let px_per_m = PPM / ATLAS_W as f64;
        for (p, uv) in m.p.chunks(9).zip(m.uv.chunks(6)) {
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let (du, dx) = (uv[j * 2] - uv[i * 2], p[j * 3] - p[i * 3]);
                assert!((du - dx * px_per_m).abs() < 1e-4, "{dx} m of wall shows {} m of texture", du / px_per_m);
            }
            assert!(uv.chunks(2).all(|uv| (0.0..=0.5).contains(&uv[0])));
        }
    }

    #[test]
    fn strip_uvs_stay_in_the_strip_half_and_wrap_at_the_strip_width() {
        let half = (STRIP_W as f64 / ATLAS_W as f64) as f32;
        assert!(strip_uv("stone", 18.0, 0.0)[0] < half, "a wall longer than the strip wraps instead of sampling the advert column");
        assert!((strip_uv("stone", 16.0 + 2.0, 0.0)[0] - strip_uv("stone", 2.0, 0.0)[0]).abs() < 1e-6);
        for kind in TYPES {
            let m = build(kind, 5, Size { l: Some(20.0), w: Some(12.0), h: None }).unwrap();
            if let Some(uv) = m.uv.chunks(2).find(|uv| !(0.0..half).contains(&uv[0])) { panic!("{kind} samples past the strip half: {uv:?}"); }
        }
    }

    #[test]
    fn atlas_is_painted_and_fence_strip_has_holes() {
        let a = paint_atlas();
        assert_eq!(a.rgba.len(), ATLAS_W * ATLAS_H * 4);
        let alpha = |y: usize, x: usize| a.rgba[(y * ATLAS_W + x) * 4 + 3];
        assert_eq!(alpha(5, 5), 255);
        let chain = strip_index("chain") * STRIP_PX;
        assert!((0..8).any(|x| alpha(chain, x) == 0));
    }

    #[test]
    fn a_paint_rect_starting_left_of_the_strip_wraps_onto_its_right_edge() {
        let mut g = Canvas { px: vec![0; ATLAS_W * ATLAS_H * 4], alpha: 1.0, clip: None, path: vec![], r: Rng::new(7) };
        g.rect(-4.0, 0.0, 2.0, 1.0, "#ff0000");
        let red = |x: usize| g.px[x * 4] == 255 && g.px[x * 4 + 3] == 255;
        assert!(red(STRIP_W - 4) && red(STRIP_W - 3), "the part left of x = 0 should paint the strip's right edge");
        assert!(!red(STRIP_W - 2));
    }
}
