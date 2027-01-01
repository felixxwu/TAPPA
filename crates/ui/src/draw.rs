//! Turns a laid-out tree into one flat list of coloured, optionally textured quads: the whole UI is a single draw call.

use crate::layout::{Kind, NodeId, Rect, Tree};
use crate::text::FontMetrics;
use crate::theme::{self, BoxStyle, Color};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Quad {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub color: Color,
    pub blur: [f32; 2],
    pub window: [f32; 4],
}

const NO_WINDOW: [f32; 4] = [-1e6, -1e6, 1e6, 1e6];

impl Quad {
    pub fn new(rect: [f32; 4], uv: [f32; 4], color: Color) -> Quad {
        Quad { rect, uv, color, blur: [0.0; 2], window: NO_WINDOW }
    }

    pub fn blurred(mut self, path: [f32; 2]) -> Quad {
        self.blur = path;
        self
    }

    pub fn moved(mut self, by: [f32; 2]) -> Quad {
        self.rect[0] += by[0];
        self.rect[1] += by[1];
        self.window = [self.window[0] + by[0], self.window[1] + by[1], self.window[2] + by[0], self.window[3] + by[1]];
        if self.uv[0] == DOTTED || self.uv[0] == HATCH {
            self.uv[3] += by[0];
        }
        self
    }
}

pub const PREVIEW_PX: f32 = 240.0;
pub const PREVIEW_CELLS: usize = 16;
pub const PREVIEW_SHEET: [f32; 2] = [1920.0, 600.0];

pub const PHOTO_PX: [f32; 2] = [256.0, 128.0];
pub const PHOTOS: [usize; 2] = [5, 2];

pub fn photo_spot(cell: usize) -> [f32; 2] {
    [(cell % PHOTOS[0]) as f32 * PHOTO_PX[0], (cell / PHOTOS[0]) as f32 * PHOTO_PX[1]]
}

pub struct DrawList {
    pub quads: Vec<Quad>,
    pub preview_cells: Vec<String>,
    pub preview_ready: Vec<String>,
    pub preview_px: f32,
    pub photos: Vec<bool>,
    pub time: f32,
    pub shutter_s: f32,
    speed: [f32; 2],
    lit: bool,
    clip: Vec<Rect>,
    alpha: f32,
}

impl Default for DrawList {
    fn default() -> DrawList {
        DrawList { quads: vec![], preview_cells: vec![], preview_ready: vec![], preview_px: PREVIEW_PX, photos: vec![], time: 0.0, shutter_s: 0.0, speed: [0.0; 2], lit: false, clip: vec![], alpha: 1.0 }
    }
}

pub const CARET_W: f32 = 2.0;
const CHECKER: f32 = -5.0;
const DOTTED: f32 = -6.0;
const BLOCK_GAP: f32 = 4.0;
const HATCH: f32 = -7.0;
const DOT: f32 = 2.0;
const EDGE_W: f32 = 6.0;
const EDGE_FADE_W: f32 = 176.0;
const GLINT_W: f32 = 80.0;
const STRIP_GAP: f32 = 12.0;
const STRIP_ICON: f32 = 20.0;
const STRIP_ICON_GAP: f32 = 8.0;
const SWEEP_W: f32 = 56.0;
const TAG_PAD: [f32; 2] = [6.0, 5.0];

impl DrawList {
    pub fn checker(&mut self, r: Rect, color: Color, ends: [f32; 2]) {
        self.push(r, [CHECKER, DOT, ends[0], ends[1]], color);
    }

    pub fn dotted(&mut self, r: Rect, color: Color) {
        self.push(r, [DOTTED, 6.0, 2.0, r.x], color);
    }

    pub fn blocks(&mut self, r: Rect, pitch: f32, color: Color) {
        self.blocks_from(r, r.x, pitch, color);
    }

    pub fn blocks_from(&mut self, r: Rect, start: f32, pitch: f32, color: Color) {
        self.push(r, [DOTTED, pitch, pitch - BLOCK_GAP, start], color);
    }

    pub fn chevrons(&mut self, x: f32, y: f32, n: usize, live: bool, color: Color) {
        for i in 0..n {
            let a = if live { 0.35 + 0.65 * (self.time * 6.0 - i as f32 * 1.1).sin().max(0.0) } else { 1.0 };
            let c = [color[0], color[1], color[2], color[3] * a];
            for k in 0..7 {
                let dx = 2.0 * (3 - (k as i32 - 3).abs()) as f32;
                self.solid(Rect::new(x + i as f32 * 12.0 + dx, y + 2.0 * k as f32, 4.0, 2.0), c);
            }
        }
    }

    pub fn strip(&mut self, font: &FontMetrics, r: Rect, filled: impl Fn(usize) -> f32, stages: usize, current: Option<usize>) {
        self.strip_with_races(font, r, filled, stages, current, &[]);
    }

    pub fn strip_with_races(&mut self, font: &FontMetrics, r: Rect, filled: impl Fn(usize) -> f32, stages: usize, current: Option<usize>, races: &[usize]) {
        self.strip_with(font, r, filled, stages, current, races, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn strip_with(&mut self, font: &FontMetrics, r: Rect, filled: impl Fn(usize) -> f32, stages: usize, current: Option<usize>, races: &[usize], marked: Option<(usize, &str)>) {
        let step = (r.w + STRIP_GAP) / stages.max(1) as f32;
        for i in 0..stages {
            let x = (r.x + i as f32 * step).round();
            let b = Rect::new(x, r.y, (r.x + (i + 1) as f32 * step - STRIP_GAP).round() - x, r.h);
            let (fill, now) = (filled(i), current == Some(i));
            if i > 0 {
                let c = if filled(i - 1) >= 1.0 { theme::GREEN } else { theme::LINE };
                for dy in [-6.0, 0.0, 6.0] {
                    self.solid(Rect::new(b.x - STRIP_GAP, (b.y + b.h * 0.5 + dy - 1.0).round(), STRIP_GAP, 2.0), c);
                }
            }
            self.solid(b, theme::BLACK);
            let race = races.contains(&i);
            self.outline(b, theme::LINE_W, if race { theme::RED } else { theme::LINE });
            if fill > 0.0 {
                let f = Rect::new(b.x, b.y, (b.w * fill).round(), b.h);
                self.solid(f, [theme::GREEN[0], theme::GREEN[1], theme::GREEN[2], 0.35]);
                self.checker(f, theme::GREEN, [1.0, 1.0]);
            }
            if now {
                let head = b.x + (self.time * 0.5).rem_euclid(1.0) * b.w;
                self.clipped(b, |d| d.checker(Rect::new(head - SWEEP_W, b.y, SWEEP_W, b.h), theme::GREEN, [0.0, 0.5]));
            }
            if fill > 0.0 {
                let inset = theme::LINE_W + 4.0;
                self.solid(Rect::new((b.x + b.w * 0.5 - 14.0).round(), b.y + inset, 28.0, b.h - 2.0 * inset), theme::BLACK);
            }
            if now {
                self.solid(Rect::new(b.x, b.bottom() - theme::HIGHLIGHT_LINE, b.w, theme::HIGHLIGHT_LINE), theme::GREEN);
            }
            let ink = if fill > 0.5 { theme::GREEN } else if now { theme::INK } else { theme::MUTED };
            let named = format!("{} RACE", i + 1);
            let label = if race && fill <= 0.0 && font.width(&named, theme::BODY) + 8.0 <= b.w { named } else { (i + 1).to_string() };
            match marked.filter(|(at, _)| *at == i) {
                Some((_, icon)) => {
                    let x = (b.x + (b.w - STRIP_ICON - STRIP_ICON_GAP - font.width(&label, theme::BODY)) * 0.5).round();
                    self.icon(font, icon, Rect::new(x, b.y, STRIP_ICON, b.h), theme::INK);
                    self.text(font, &label, x + STRIP_ICON + STRIP_ICON_GAP, font.centred_y(b, theme::BODY), theme::BODY, theme::INK);
                }
                None => self.text_in(font, &label, b, theme::BODY, ink),
            }
        }
    }

    pub fn slot(&mut self, font: &FontMetrics, r: Rect, icon: &str, color: Color) {
        self.outline(r, theme::LINE_W, theme::LINE);
        if icon.is_empty() {
            let w = theme::LINE_W;
            self.hatch(Rect::new(r.x + w, r.y + w, r.w - 2.0 * w, r.h - 2.0 * w), theme::LINE);
        } else {
            self.icon(font, icon, Rect::new(r.x + 6.0, r.y + 6.0, r.w - 12.0, r.h - 12.0), color);
        }
    }

    fn slider(&mut self, r: Rect, value: f32, min: f32, max: f32, lit: bool) {
        let t = |v: f32| if max > min { ((v - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
        let color = if lit { theme::GREEN } else { theme::MUTED };
        let pitch = (r.w / 50.0).round().max(6.0);
        let track = Rect::new(r.x, (r.y + r.h * 0.5 - 8.0).round(), r.w, 16.0);
        let (from, at) = (if min < 0.0 { t(0.0) } else { 0.0 }, t(value));
        let first = if min < 0.0 { (r.x + r.w * from + BLOCK_GAP * 0.5).round().rem_euclid(pitch) - pitch } else { r.x };
        self.blocks_from(track, first, pitch, theme::LINE);
        let (a, b) = (r.x + r.w * from.min(at), r.x + r.w * from.max(at));
        self.clipped(Rect::new(a, track.y, b - a, track.h), |d| d.blocks_from(track, first, pitch, color));
        for i in 0..=10 {
            let h = if i % 5 == 0 { 8.0 } else { 4.0 };
            let middle = min < 0.0 && i == 5;
            self.solid(Rect::new((r.x + (r.w - 2.0) * i as f32 / 10.0).round(), track.bottom() + 2.0, 2.0, h), if middle { theme::INK } else { theme::MUTED });
        }
        let x = (r.x + (r.w - 12.0) * at).round();
        self.solid(Rect::new(x - 2.0, track.y - 8.0, 16.0, 32.0), theme::BLACK);
        self.solid(Rect::new(x, track.y - 6.0, 12.0, 28.0), if lit { theme::GREEN } else { theme::INK });
        for dx in [4.0, 7.0] {
            self.solid(Rect::new(x + dx, track.y - 2.0, 1.0, 20.0), theme::BLACK);
        }
    }

    pub fn hatch(&mut self, r: Rect, color: Color) {
        self.push(r, [HATCH, 10.0, 2.0, r.x], color);
    }

    pub fn clipped(&mut self, r: Rect, draw: impl FnOnce(&mut DrawList)) {
        self.clip.push(self.clip.last().map_or(r, |c| r.intersect(c)));
        draw(self);
        self.clip.pop();
    }

    pub fn faded(&mut self, k: f32, draw: impl FnOnce(&mut DrawList)) {
        let outer = self.alpha;
        self.alpha *= k;
        draw(self);
        self.alpha = outer;
    }

    pub fn moving(&mut self, speed: [f32; 2], draw: impl FnOnce(&mut DrawList)) {
        let outer = self.speed;
        self.speed = [outer[0] + speed[0], outer[1] + speed[1]];
        draw(self);
        self.speed = outer;
    }

    pub fn outline(&mut self, r: Rect, w: f32, color: Color) {
        self.solid(Rect::new(r.x, r.y, r.w, w), color);
        self.solid(Rect::new(r.x, r.bottom() - w, r.w, w), color);
        self.solid(Rect::new(r.x, r.y + w, w, r.h - 2.0 * w), color);
        self.solid(Rect::new(r.right() - w, r.y + w, w, r.h - 2.0 * w), color);
    }

    pub fn brackets(&mut self, r: Rect, len: f32, color: Color) {
        let (w, len) = (theme::LINE_W, len.min(r.w * 0.5).min(r.h * 0.5).floor());
        for right in [false, true] {
            for low in [false, true] {
                let x = |w: f32| if right { r.right() - w } else { r.x };
                let y = |h: f32| if low { r.bottom() - h } else { r.y };
                self.solid(Rect::new(x(len), y(w), len, w), color);
                self.solid(Rect::new(x(w), if low { r.bottom() - len } else { r.y + w }, w, len - w), color);
            }
        }
    }

    pub fn highlight(&mut self, r: Rect, line_w: f32, color: Color) {
        let tint = [color[0], color[1], color[2], color[3] * 0.1];
        self.solid(r, tint);
        let line = Rect::new(r.x, r.bottom() - line_w, r.w, line_w);
        self.solid(line, color);
        let x = r.x + (self.time * 0.35).rem_euclid(1.3) * r.w - GLINT_W;
        self.clipped(line, |d| {
            for i in 0..4 {
                let k = (i + 1) as f32 / 4.0;
                d.solid(Rect::new((x + i as f32 * GLINT_W * 0.25).round(), line.y, GLINT_W * 0.25, line.h), [theme::INK[0], theme::INK[1], theme::INK[2], 0.8 * k * color[3]]);
            }
        });
    }

    pub fn text_in(&mut self, font: &FontMetrics, s: &str, r: Rect, mult: u32, color: Color) {
        let (left, ink_w) = font.ink_span(s, mult);
        let x = r.x + (r.w - ink_w) * 0.5 - left;
        self.text(font, s, x.round(), font.centred_y(r, mult), mult, color);
    }

    pub fn tag(&mut self, font: &FontMetrics, s: &str, x: f32, y: f32, color: Color) -> Rect {
        let s = theme::caps(s);
        let [w, h] = tag_size(font, &s);
        let r = Rect::new(x.round(), y.round(), w, h);
        self.solid(r, color);
        self.text_in(font, &s, r, theme::BODY, theme::BLACK);
        r
    }

    pub fn solid(&mut self, r: Rect, color: Color) {
        self.push(r, [-1.0, 0.0, 0.0, 0.0], color);
    }

    pub fn image(&mut self, r: Rect) {
        self.image_scaled(r, 1.0);
    }

    pub fn image_scaled(&mut self, r: Rect, scale: f32) {
        self.image_view(r, scale, [0.0, 0.0]);
    }

    pub fn image_view(&mut self, r: Rect, scale: f32, from: [f32; 2]) {
        self.push(r, [-2.0, scale, from[0], from[1]], [1.0; 4]);
    }

    pub fn photo(&mut self, cell: usize, r: Rect, color: Color) -> bool {
        if !self.photos.get(cell).is_some_and(|taken| *taken) {
            return false;
        }
        let texels = (PHOTO_PX[0] / r.w).min(PHOTO_PX[1] / r.h);
        let [x, y] = photo_spot(cell);
        let middle = |cell: f32, shown: f32| ((cell - shown * texels) / 2.0).round();
        self.push(r, [-3.0, x + middle(PHOTO_PX[0], r.w), texels, y + middle(PHOTO_PX[1], r.h)], color);
        true
    }

    pub fn preview_spots(&self) -> Vec<[f32; 2]> {
        (0..self.preview_cells.len()).map(|i| self.preview_spot(i)).collect()
    }

    fn preview_spot(&self, cell: usize) -> [f32; 2] {
        let across = self.preview_across();
        [(cell % across) as f32 * self.preview_px, (cell / across) as f32 * self.preview_px]
    }

    fn preview_across(&self) -> usize {
        (PREVIEW_SHEET[0] / self.preview_px) as usize
    }

    pub fn car_preview_big(&mut self, id: &str, c: [f32; 2], k: f32, color: Color) {
        let cell = self.preview_cells.iter().position(|x| x == id).or_else(|| {
            (self.preview_cells.len() < PREVIEW_CELLS.min(self.preview_across() * (PREVIEW_SHEET[1] / self.preview_px) as usize)).then(|| {
                self.preview_cells.push(id.to_string());
                self.preview_cells.len() - 1
            })
        });
        if let Some(cell) = cell.filter(|_| self.preview_ready.iter().any(|x| x == id)) {
            let s = (PREVIEW_PX * k).round();
            let [x, y] = self.preview_spot(cell);
            self.push(Rect::new((c[0] - s * 0.5).round(), (c[1] - s * 0.5).round(), s, s), [-4.0, x, self.preview_px / s, y], color);
        }
    }

    fn car_preview(&mut self, font: &FontMetrics, id: &str, px: f32, r: Rect, color: Color) {
        let before = self.quads.len();
        if self.preview_cells.is_empty() {
            self.preview_px = px;
        }
        self.car_preview_big(id, [r.x + r.w / 2.0, r.y + r.h / 2.0], px / PREVIEW_PX, [1.0; 4]);
        if self.quads.len() == before {
            self.icon(font, "car", r, color);
        }
    }

    pub fn icon(&mut self, font: &FontMetrics, name: &str, r: Rect, color: Color) {
        if let Some(uv) = font.icon(name) {
            let k = (r.w / uv[2]).min(r.h / uv[3]).floor().max(1.0);
            let (w, h) = (uv[2] * k, uv[3] * k);
            self.push(Rect::new((r.x + (r.w - w) / 2.0).round(), (r.y + (r.h - h) / 2.0).round(), w, h), uv, color);
        }
    }

    pub fn disc(&mut self, c: [f32; 2], r: f32, color: Color) {
        let mut y = (c[1] - r).floor();
        while y < c[1] + r {
            let dy = y + 0.5 - c[1];
            if dy.abs() < r {
                let half = (r * r - dy * dy).sqrt();
                let (x0, x1) = ((c[0] - half).round(), (c[0] + half).round());
                self.solid(Rect::new(x0, y, x1 - x0, 1.0), color);
            }
            y += 1.0;
        }
    }

    pub fn triangle(&mut self, p: [[f32; 2]; 3], color: Color) {
        let (top, bottom) = p.iter().fold((f32::MAX, f32::MIN), |(lo, hi), q| (lo.min(q[1]), hi.max(q[1])));
        let mut y = top.floor();
        while y < bottom {
            let (mut x0, mut x1) = (f32::MAX, f32::MIN);
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                let t = (y + 0.5 - a[1]) / (b[1] - a[1]);
                if a[1] != b[1] && (0.0..=1.0).contains(&t) {
                    let x = a[0] + (b[0] - a[0]) * t;
                    (x0, x1) = (x0.min(x), x1.max(x));
                }
            }
            if x0 < x1 {
                self.solid(Rect::new(x0.round(), y, x1.round() - x0.round(), 1.0), color);
            }
            y += 1.0;
        }
    }

    fn push(&mut self, r: Rect, uv: [f32; 4], mut color: Color) {
        color[3] *= self.alpha;
        if color[3] <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let blur = self.speed.map(|v| v * self.shutter_s);
        let whole = Quad::new([r.x, r.y, r.w, r.h], uv, color).blurred(blur);
        let Some(c) = self.clip.last() else {
            self.quads.push(whole);
            return;
        };
        if blur != [0.0; 2] {
            let (x, y) = (blur[0].abs(), blur[1].abs());
            let swept = Rect::new(r.x - x * 0.5, r.y - y * 0.5, r.w + x, r.h + y).intersect(c);
            if swept.w > 0.0 && swept.h > 0.0 {
                self.quads.push(Quad { window: [c.x, c.y, c.right(), c.bottom()], ..whole });
            }
            return;
        }
        let k = r.intersect(c);
        if k.w <= 0.0 || k.h <= 0.0 {
            return;
        }
        let mut uv = uv;
        if uv[0] == CHECKER {
            let at = |x: f32| v_mix(uv[2], uv[3], (x - r.x) / r.w);
            uv = [uv[0], uv[1], at(k.x), at(k.right())];
        }
        if uv[0] >= 0.0 {
            uv = [uv[0] + (k.x - r.x) / r.w * uv[2], uv[1] + (k.y - r.y) / r.h * uv[3], uv[2] * k.w / r.w, uv[3] * k.h / r.h];
        }
        self.quads.push(Quad::new([k.x, k.y, k.w, k.h], uv, color));
    }

    pub fn text(&mut self, font: &FontMetrics, s: &str, x: f32, y: f32, mult: u32, color: Color) {
        let (x, y) = (x.round(), y.round());
        let base = y + font.ascent(mult);
        let mut pen = x;
        for c in s.chars() {
            if let Some((g, k)) = font.glyph(c, mult) {
                let r = Rect::new((pen + g[3] as f32 * k).round(), (base + g[4] as f32 * k).round(), (g[5] as f32 * k).round(), (g[6] as f32 * k).round());
                self.push(r, [g[7] as f32, g[8] as f32, g[9] as f32, g[10] as f32], color);
            }
            pen += font.advance(c, mult);
        }
    }

    pub fn shadowed_text(&mut self, font: &FontMetrics, s: &str, x: f32, y: f32, mult: u32, color: Color) {
        let o = theme::SHADOW_OFFSET as f32;
        let mut shadow = theme::SHADOW;
        shadow[3] *= color[3];
        self.text(font, s, x + o, y + o, mult, shadow);
        self.text(font, s, x, y, mult, color);
    }

    pub fn style_box(&mut self, r: Rect, b: &BoxStyle) {
        self.solid(r, b.bg);
        if let Some(c) = b.outline {
            self.outline(r, theme::LINE_W, c);
        }
        if let (Some(c), true) = (b.edge, b.underline.is_some()) {
            self.checker(Rect::new(r.x, r.y, EDGE_FADE_W.min(r.w), r.h), c, [0.34, 0.0]);
        }
        if let Some((w, c)) = b.underline {
            self.highlight(r, w, c);
        }
        if let Some(c) = b.edge {
            self.solid(Rect::new(r.x, r.y, EDGE_W, r.h), c);
        }
    }
}

pub fn tag_size(font: &FontMetrics, s: &str) -> [f32; 2] {
    [(font.ink_span(s, theme::BODY).1 + 2.0 * TAG_PAD[0]).round(), (font.cap_box(theme::BODY)[1] + 2.0 * TAG_PAD[1]).round()]
}

fn field_inside(r: Rect) -> Rect {
    let m = theme::btn_box(theme::BLACK, false).margin;
    Rect::new(r.x + m[0], r.y, r.w - m[0] - m[2], r.h)
}

pub fn field_text_x(tree: &Tree, id: NodeId, font: &FontMetrics) -> f32 {
    let n = tree.n(id);
    let inside = field_inside(n.rect);
    match &n.kind {
        Kind::TextField { text, .. } if tree.focus == Some(id) && tree.is_text_editing() => inside.x + (inside.w - CARET_W - font.width(text, theme::BODY)).min(0.0),
        _ => inside.x,
    }
}

fn v_mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

const REEL_SHADE: f32 = 0.18;
const REEL_SHADE_STEPS: usize = 6;

pub fn paint(tree: &Tree, root: NodeId, font: &FontMetrics, out: &mut DrawList) {
    let n = tree.n(root);
    if !n.visible {
        return;
    }
    let r = n.rect;
    let (outer_alpha, outer_lit, outer_speed) = (out.alpha, out.lit, out.speed);
    out.speed = [outer_speed[0] + n.speed[0], outer_speed[1] + n.speed[1]];
    out.alpha *= n.alpha;
    let mut clipped = false;
    match &n.kind {
        Kind::ColorRect => match n.style {
            Some(b) => out.style_box(r, &b),
            None => out.solid(r, n.color),
        },
        Kind::Panel => {
            let lit = n.focus_style.filter(|_| tree.focus.is_some_and(|f| tree.is_ancestor_of(root, f)));
            out.lit = lit.is_some();
            out.style_box(r, &lit.unwrap_or_else(|| n.panel_style()));
        }
        Kind::Scroll { .. } => {
            let (x, y) = (r.x.round(), r.y.round());
            let snapped = Rect::new(x, y, r.right().round() - x, r.bottom().round() - y);
            out.clip.push(match out.clip.last() {
                Some(c) => snapped.intersect(c),
                None => snapped,
            });
            clipped = true;
        }
        &Kind::Reel { bleed, .. } => {
            let window = Rect::new((r.x - bleed).round(), (r.y - bleed).round(), (r.w + 2.0 * bleed).round(), (r.h + 2.0 * bleed).round());
            out.clip.push(out.clip.last().map_or(window, |c| window.intersect(c)));
            clipped = true;
        }
        Kind::Label { text, mult, wrap, center } => {
            let lines = if *wrap { font.wrap(text, *mult, r.w) } else { vec![text.clone()] };
            for (i, l) in lines.iter().enumerate() {
                let h = font.height(*mult);
                let line = Rect::new(r.x, r.y + i as f32 * (h + theme::LINE_SPACING), r.w, h);
                let x = if *center { r.x + ((r.w - font.width(l, *mult)) / 2.0).floor() } else { r.x };
                let y = font.centred_y(line, *mult);
                if n.color == theme::BLACK {
                    out.text(font, l, x, y, *mult, n.color);
                } else {
                    out.shadowed_text(font, l, x, y, *mult, n.color);
                }
            }
        }
        Kind::Button { text, disabled, mult } => {
            let focused = tree.focus == Some(root);
            let b = if focused { n.focus_style.or(n.style) } else { n.style }
                .unwrap_or_else(|| theme::default_button_box(focused, *disabled));
            out.style_box(r, &b);
            let color = if *disabled { theme::MUTED } else { n.color };
            let th = font.height(*mult);
            let lines = n.button_lines(text, *mult, font);
            let top = r.y + (r.h - th * lines.len() as f32) / 2.0;
            for (i, l) in lines.iter().enumerate() {
                out.text_in(font, l, Rect::new(r.x, top + i as f32 * th, r.w, th), *mult, color);
            }
        }
        Kind::Slider { value, min, max, .. } => {
            out.slider(r, *value, *min, *max, tree.focus == Some(root));
        }
        Kind::TextField { text, hint } => {
            out.style_box(r, &n.style.unwrap_or(theme::default_button_box(tree.focus == Some(root), false)));
            let (shown, color) = if text.is_empty() { (theme::caps(hint), theme::MUTED) } else { (text.clone(), n.color) };
            let x = field_text_x(tree, root, font);
            out.clipped(field_inside(r), |d| d.shadowed_text(font, &shown, x, font.centred_y(r, 1), 1, color));
        }
        Kind::Icon { name } => out.icon(font, name, r, n.color),
        Kind::CarPreview { id, px } => out.car_preview(font, id, *px, r, n.color),
        Kind::Tag { text } => {
            out.tag(font, text, r.x, r.y, n.color);
        }
        Kind::Chevron => {
            let y = (r.y + (r.h - 14.0) * 0.5).round();
            if out.lit {
                out.chevrons(r.x, y, 3, true, theme::GREEN);
            } else {
                out.chevrons(r.right() - 10.0, y, 1, false, n.color);
            }
        }
        Kind::Strip { stages, done, current, next_icon } => out.strip_with(font, r, |i| if i < *done { 1.0 } else { 0.0 }, *stages, *current, &[], Some((*done, next_icon.as_str())).filter(|(_, icon)| !icon.is_empty())),
        Kind::Slot { icon } => out.slot(font, r, icon, n.color),
        Kind::Flow { dots: true, .. } => {
            if let Some(last) = n.children.last().map(|&k| tree.n(k).rect) {
                let x = ((last.right() + 16.0) / 12.0).ceil() * 12.0;
                let y = (last.y + last.h * 0.5 + 4.0).round();
                out.push(Rect::new(x, y, r.right() - x, 2.0), [DOTTED, 12.0, 2.0, 0.0], if out.lit { theme::GREEN } else { theme::MUTED });
            }
        }
        _ => {}
    }
    for &c in &n.children {
        paint(tree, c, font, out);
    }
    if let Kind::Reel { bleed, fade, .. } = n.kind {
        let band = ((r.h + 2.0 * bleed) * REEL_SHADE / REEL_SHADE_STEPS as f32).round();
        for i in 0..REEL_SHADE_STEPS {
            let a = fade * (1.0 - i as f32 / REEL_SHADE_STEPS as f32);
            let color = [theme::BLACK[0], theme::BLACK[1], theme::BLACK[2], a];
            for y in [r.y - bleed + i as f32 * band, r.bottom() + bleed - (i + 1) as f32 * band] {
                out.solid(Rect::new(r.x - bleed, y.round(), r.w + 2.0 * bleed, band), color);
            }
        }
    }
    if clipped {
        out.clip.pop();
        if let (Kind::Scroll { scroll_y, .. }, Some(&k)) = (&n.kind, n.children.first()) {
            let content = tree.n(k).rect.h;
            if content > r.h {
                let x = r.right() - crate::layout::SCROLLBAR_W;
                let thumb = (r.h * r.h / content).round();
                let y = r.y + ((r.h - thumb) * scroll_y / (content - r.h)).round();
                out.solid(Rect::new(x, r.y, crate::layout::SCROLLBAR_W, r.h), theme::LINE);
                out.solid(Rect::new(x, y, crate::layout::SCROLLBAR_W, thumb), theme::MUTED);
            }
        }
    }
    out.alpha = outer_alpha;
    out.lit = outer_lit;
    out.speed = outer_speed;
}
