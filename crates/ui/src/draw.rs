//! Turns a laid-out tree into one flat list of coloured, optionally textured quads: the whole UI is a single draw call.

use crate::layout::{Kind, NodeId, Rect, Tree};
use crate::text::FontMetrics;
use crate::theme::{self, BoxStyle, Color};

/// One screen rectangle: `rect` is x, y, w, h in logical pixels; `uv` is x, y, w, h in glyph-atlas texels, or `uv[0] < 0` for a solid fill.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Quad {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub color: Color,
}

pub struct DrawList {
    pub quads: Vec<Quad>,
    clip: Vec<Rect>,
    alpha: f32,
}

impl Default for DrawList {
    fn default() -> DrawList {
        DrawList { quads: vec![], clip: vec![], alpha: 1.0 }
    }
}

impl DrawList {
    pub fn solid(&mut self, r: Rect, color: Color) {
        self.push(r, [-1.0, 0.0, 0.0, 0.0], color);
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

    pub fn text(&mut self, font: &FontMetrics, s: &str, x: f32, y: f32, mult: u32, color: Color) {
        let m = mult as f32;
        let base = y + font.ascent(mult);
        let mut pen = x;
        for c in s.chars() {
            if let Some(g) = font.glyph(c) {
                let r = Rect::new(pen + g[3] as f32 * m, base + g[4] as f32 * m, g[5] as f32 * m, g[6] as f32 * m);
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

    fn style_box(&mut self, r: Rect, b: &BoxStyle) {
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
        Kind::Panel => out.style_box(r, &n.panel_style()),
        Kind::Scroll { .. } => {
            out.clip.push(match out.clip.last() {
                Some(c) => r.intersect(c),
                None => r,
            });
            clipped = true;
        }
        Kind::Label { text, mult, wrap, center } => {
            let lines = if *wrap { font.wrap(text, *mult, r.w) } else { vec![text.clone()] };
            for (i, l) in lines.iter().enumerate() {
                let x = if *center { r.x + ((r.w - font.width(l, *mult)) / 2.0).floor() } else { r.x };
                out.shadowed_text(font, l, x, r.y + i as f32 * font.height(*mult), *mult, n.color);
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
            let mid = (r.y + r.h / 2.0).floor();
            out.solid(Rect::new(r.x, mid - 1.0, r.w, 3.0), theme::INK_DIM);
            out.solid(Rect::new(r.x, mid - 1.0, (r.w * t).floor(), 3.0), theme::GREEN);
            let focused = tree.focus == Some(root);
            out.solid(Rect::new(r.x + ((r.w - 6.0) * t).floor(), r.y, 6.0, r.h), if focused { theme::GREEN } else { theme::INK });
        }
        Kind::TextField { text } => {
            out.style_box(r, &n.style.unwrap_or(theme::default_button_box(tree.focus == Some(root), false)));
            let m = theme::btn_box(theme::BLACK, false).margin;
            out.shadowed_text(font, text, r.x + m[0], r.y + ((r.h - font.height(1)) / 2.0).floor(), 1, n.color);
        }
        _ => {}
    }
    for &c in &n.children {
        paint(tree, c, font, out);
    }
    if clipped {
        out.clip.pop();
    }
    out.alpha = outer_alpha;
}
