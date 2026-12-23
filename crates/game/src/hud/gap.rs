//! The gap to the target ghost at the top of the screen during a stage: the seconds in a box, a bar out of either side and a caption.

use super::chrome;
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

pub const FULL_S: f64 = 5.0;
const NUMBER: u32 = theme::BODY * 4;
const PAD: [f32; 2] = [14.0, 12.0];
const ARM: [f32; 2] = [150.0, 16.0];
const BUTTON_CLEAR: f32 = 8.0;
const BORDER: f32 = 4.0;
const CAPTION_GAP: f32 = 4.0;

pub fn number(delta_s: f64) -> String {
    format!("{:.2}", delta_s.abs())
}

pub fn caption(delta_s: f64) -> &'static str {
    if delta_s <= 0.0 { "Ahead of the ghost" } else { "Behind the ghost" }
}

pub fn paint(screen: [f32; 2], y: f32, delta_s: f64, font: &FontMetrics, out: &mut DrawList) -> f32 {
    let ahead = delta_s <= 0.0;
    let color = if ahead { theme::GREEN } else { theme::RED };
    let text = number(delta_s);
    let slot = |c: char| font.advance(if c.is_ascii_digit() { '0' } else { c }, NUMBER);
    let (digit_top, digit_h) = font.glyph('0', NUMBER).map_or((0.0, font.height(NUMBER)), |(g, k)| (font.ascent(NUMBER) + g[4] as f32 * k, g[6] as f32 * k));
    let text_w: f32 = text.chars().map(slot).sum();
    let half = ((text_w + 2.0 * PAD[0]) * 0.5).ceil();
    let mid = (screen[0] * 0.5).round();
    let number_box = Rect::new(mid - half, y.round(), 2.0 * half, digit_h + 2.0 * PAD[1]);
    let room = chrome::fullscreen_button(screen).x - BUTTON_CLEAR - BORDER - (mid + half);
    let arm_w = ARM[0].min(room).max(0.0).floor();
    let arm_y = (number_box.y + (number_box.h - ARM[1]) * 0.5).round();
    out.solid(Rect::new(number_box.x - arm_w - BORDER, arm_y - BORDER, number_box.w + 2.0 * (arm_w + BORDER), ARM[1] + 2.0 * BORDER), theme::BLACK);
    let (left, right) = (number_box.x - arm_w, number_box.x + number_box.w);
    for x in [left, right] {
        out.solid(Rect::new(x, arm_y, arm_w, ARM[1]), theme::SURFACE_HOVER);
    }
    let fill = ((delta_s.abs() / FULL_S).min(1.0) as f32 * arm_w).round();
    out.solid(Rect::new(if ahead { right } else { number_box.x - fill }, arm_y, fill, ARM[1]), color);
    out.solid(number_box, theme::BLACK);
    let mut x = mid - text_w * 0.5;
    for c in text.chars() {
        out.text(font, c.encode_utf8(&mut [0; 4]), x + (slot(c) - font.advance(c, NUMBER)) * 0.5, number_box.y + PAD[1] - digit_top, NUMBER, color);
        x += slot(c);
    }
    chrome::paint_top_label(screen, number_box.y + number_box.h + CAPTION_GAP, &theme::caps(caption(delta_s)), font, out)
}
