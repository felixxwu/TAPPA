//! Turns a laid-out tree into one flat list of coloured, optionally textured quads: the whole UI is a single draw call.

use crate::layout::{Kind, NodeId, Rect, Tree};
use crate::text::FontMetrics;
use crate::theme::{self, BoxStyle, Color};

/// One screen rectangle: `rect` is x, y, w, h in logical pixels; `uv` is x, y, w, h in glyph-atlas texels, or `uv[0] < 0 (solid; <= -2 draws the image, `uv[1]` texels per pixel; <= -3 the portrait; <= -4 a cell of the car preview strip, whose x offset in texels is `uv[1]`)` for a solid fill.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Quad {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub color: Color,
}

/// Side in pixels of one car picture in the preview strip, and how many fit in it.
pub const PREVIEW_PX: f32 = 120.0;
pub const PREVIEW_CELLS: usize = 16;

pub struct DrawList {
    pub quads: Vec<Quad>,
    /// The cars `Kind::CarPreview` nodes asked for this frame, in paint order; each one's index is its cell in the strip.
    pub preview_cells: Vec<String>,
    /// The cars whose picture is already in the strip; the host sets it before painting. Others show the `car` icon.
    pub preview_ready: Vec<String>,
    clip: Vec<Rect>,
    alpha: f32,
}

impl Default for DrawList {
    fn default() -> DrawList {
        DrawList { quads: vec![], preview_cells: vec![], preview_ready: vec![], clip: vec![], alpha: 1.0 }
    }
}

impl DrawList {
    pub fn solid(&mut self, r: Rect, color: Color) {
        self.push(r, [-1.0, 0.0, 0.0, 0.0], color);
    }

    /// The picture given to `UiPass::set_image`, one texel per pixel from its top-left corner at `r`.
    pub fn image(&mut self, r: Rect) {
        self.image_scaled(r, 1.0);
    }

    /// The same picture with `scale` texels per pixel.
    pub fn image_scaled(&mut self, r: Rect, scale: f32) {
        self.image_view(r, scale, [0.0, 0.0]);
    }

    /// Part of the picture: `scale` texels per pixel, starting at texel `from` at `r`'s top-left (texels past the edge repeat it).
    pub fn image_view(&mut self, r: Rect, scale: f32, from: [f32; 2]) {
        self.push(r, [-2.0, scale, from[0], from[1]], [1.0; 4]);
    }

    /// Cell `cell` of the strip given to `UiPass::set_preview`, `PREVIEW_PX` square from its top-left corner at `r`.
    pub fn preview(&mut self, r: Rect, cell: usize) {
        self.push(r, [-4.0, cell as f32 * PREVIEW_PX, 0.0, 0.0], [1.0; 4]);
    }

    /// Car `id`'s spinning picture, `k` times its size (nearest pixel), centred on `c`; nothing while it isn't ready.
    pub fn car_preview_big(&mut self, id: &str, c: [f32; 2], k: f32, color: Color) {
        let cell = self.preview_cells.iter().position(|x| x == id).or_else(|| {
            (self.preview_cells.len() < PREVIEW_CELLS).then(|| {
                self.preview_cells.push(id.to_string());
                self.preview_cells.len() - 1
            })
        });
        if let Some(cell) = cell.filter(|_| self.preview_ready.iter().any(|x| x == id)) {
            let s = (PREVIEW_PX * k).round();
            self.push(Rect::new((c[0] - s * 0.5).round(), (c[1] - s * 0.5).round(), s, s), [-4.0, cell as f32 * PREVIEW_PX, 1.0 / k, 0.0], color);
        }
    }

    /// Car `id`'s spinning picture centred in `r`, or the `car` icon while it is not ready or the strip is full.
    fn car_preview(&mut self, font: &FontMetrics, id: &str, r: Rect, color: Color) {
        let cell = self.preview_cells.iter().position(|c| c == id).or_else(|| {
            (self.preview_cells.len() < PREVIEW_CELLS).then(|| {
                self.preview_cells.push(id.to_string());
                self.preview_cells.len() - 1
            })
        });
        match cell.filter(|_| self.preview_ready.iter().any(|c| c == id)) {
            Some(cell) => self.preview(Rect::new((r.x + (r.w - PREVIEW_PX) / 2.0).round(), (r.y + (r.h - PREVIEW_PX) / 2.0).round(), PREVIEW_PX, PREVIEW_PX), cell),
            None => self.icon(font, "car", r, color),
        }
    }

    fn icon(&mut self, font: &FontMetrics, name: &str, r: Rect, color: Color) {
        if let Some(uv) = font.icon(name) {
            let k = (r.w / uv[2]).min(r.h / uv[3]).floor().max(1.0);
            let (w, h) = (uv[2] * k, uv[3] * k);
            self.push(Rect::new((r.x + (r.w - w) / 2.0).round(), (r.y + (r.h - h) / 2.0).round(), w, h), uv, color);
        }
    }

    /// A filled circle as one-pixel rows (no anti-aliasing).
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

    /// A filled triangle as one-pixel rows (no anti-aliasing).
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
        let Some(c) = self.clip.last() else {
            self.quads.push(Quad { rect: [r.x, r.y, r.w, r.h], uv, color });
            return;
        };
        let k = r.intersect(c);
        if k.w <= 0.0 || k.h <= 0.0 {
            return;
        }
        let mut uv = uv;
        if uv[0] >= 0.0 {
            uv = [uv[0] + (k.x - r.x) / r.w * uv[2], uv[1] + (k.y - r.y) / r.h * uv[3], uv[2] * k.w / r.w, uv[3] * k.h / r.h];
        }
        self.quads.push(Quad { rect: [k.x, k.y, k.w, k.h], uv, color });
    }

    /// Glyphs are placed on whole logical pixels, which are whole device pixels when the frame is drawn at an integer scale.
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

    /// Text with the hard drop shadow behind it.
    pub fn shadowed_text(&mut self, font: &FontMetrics, s: &str, x: f32, y: f32, mult: u32, color: Color) {
        let o = theme::SHADOW_OFFSET as f32;
        self.text(font, s, x + o, y + o, mult, theme::SHADOW);
        self.text(font, s, x, y, mult, color);
    }

    pub fn style_box(&mut self, r: Rect, b: &BoxStyle) {
        if b.casts_shadow() {
            let o = theme::shadow_offset();
            // Only the L that pokes out from under the box, so a see-through box never shows a second layer of shadow behind itself.
            self.solid(Rect::new(r.right(), r.y + o, o, r.h), theme::CARD_SHADOW_COLOR);
            self.solid(Rect::new(r.x + o, r.bottom(), r.w - o, o), theme::CARD_SHADOW_COLOR);
        }
        self.solid(r, b.bg);
        if let Some((w, c)) = b.underline {
            self.solid(Rect::new(r.x, r.bottom() - w, r.w, w), c);
        }
    }
}

/// Appends the quads for `root` and everything under it, in paint order.
pub fn paint(tree: &Tree, root: NodeId, font: &FontMetrics, out: &mut DrawList) {
    let n = tree.n(root);
    if !n.visible {
        return;
    }
    let r = n.rect;
    let outer_alpha = out.alpha;
    out.alpha *= n.alpha;
    let mut clipped = false;
    match &n.kind {
        Kind::ColorRect => match n.style {
            Some(b) => out.style_box(r, &b),
            None => out.solid(r, n.color),
        },
        Kind::Panel => {
            let lit = n.focus_style.filter(|_| tree.focus.is_some_and(|f| tree.is_ancestor_of(root, f)));
            out.style_box(r, &lit.unwrap_or_else(|| n.panel_style()))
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
        Kind::Label { text, mult, wrap, center } => {
            let lines = if *wrap { font.wrap(text, *mult, r.w) } else { vec![text.clone()] };
            for (i, l) in lines.iter().enumerate() {
                let x = if *center { r.x + ((r.w - font.width(l, *mult)) / 2.0).floor() } else { r.x };
                out.shadowed_text(font, l, x, r.y + i as f32 * (font.height(*mult) + theme::LINE_SPACING), *mult, n.color);
            }
        }
        Kind::Button { text, disabled, mult } => {
            let focused = tree.focus == Some(root);
            let b = if focused { n.focus_style.or(n.style) } else { n.style }
                .unwrap_or_else(|| theme::default_button_box(focused, *disabled));
            out.style_box(r, &b);
            let c = r.center();
            let color = if *disabled { theme::MUTED } else { n.color };
            let th = font.height(*mult);
            let lines = if n.wrap_text { font.wrap(text, *mult, r.w) } else { vec![text.clone()] };
            let top = c[1] - th * lines.len() as f32 / 2.0;
            for (i, l) in lines.iter().enumerate() {
                let tw = font.width(l, *mult);
                out.shadowed_text(font, l, (c[0] - tw / 2.0).floor(), (top + i as f32 * th).floor(), *mult, color);
            }
        }
        Kind::Slider { value, min, max, .. } => {
            let t = if max > min { (value - min) / (max - min) } else { 0.0 };
            let grab = 14.0;
            let x = r.x + ((r.w - grab) * t).floor();
            let mid = r.y + (r.h / 2.0).floor();
            out.solid(Rect::new(r.x, mid - 5.0, r.w, 10.0), [0.098, 0.118, 0.098, 1.0]);
            out.solid(Rect::new(r.x, mid - 5.0, x + grab / 2.0 - r.x, 10.0), theme::GREEN);
            for i in 0..14 {
                let dy = i as f32 - 6.5;
                let half = (49.0 - dy * dy).sqrt().round();
                out.solid(Rect::new(x + 7.0 - half, mid - 7.0 + i as f32, half, 1.0), [0.855, 0.965, 0.84, 1.0]);
                out.solid(Rect::new(x + 7.0, mid - 7.0 + i as f32, half, 1.0), [0.773, 0.776, 0.773, 1.0]);
            }
        }
        Kind::TextField { text } => {
            out.style_box(r, &n.style.unwrap_or(theme::default_button_box(tree.focus == Some(root), false)));
            let m = theme::btn_box(theme::BLACK, false).margin;
            out.shadowed_text(font, text, r.x + m[0], r.y + ((r.h - font.height(1)) / 2.0).floor(), 1, n.color);
        }
        Kind::Icon { name } => out.icon(font, name, r, n.color),
        Kind::CarPreview { id } => out.car_preview(font, id, r, n.color),
        _ => {}
    }
    for &c in &n.children {
        paint(tree, c, font, out);
    }
    if clipped {
        out.clip.pop();
        if let (Kind::Scroll { scroll_y, .. }, Some(&k)) = (&n.kind, n.children.first()) {
            let content = tree.n(k).rect.h;
            if content > r.h {
                let x = r.right() - crate::layout::SCROLLBAR_W;
                let thumb = (r.h * r.h / content).round();
                let y = r.y + ((r.h - thumb) * scroll_y / (content - r.h)).round();
                out.solid(Rect::new(x, r.y, crate::layout::SCROLLBAR_W, r.h), [0.09, 0.098, 0.102, 1.0]);
                out.solid(Rect::new(x, y, crate::layout::SCROLLBAR_W, thumb), [0.455, 0.463, 0.47, 1.0]);
            }
        }
    }
    out.alpha = outer_alpha;
}
