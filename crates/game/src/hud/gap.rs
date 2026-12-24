//! The gap to the target ghost at the top of the screen during a stage: the seconds in a box, a bar out of either side and a caption.

use super::chrome;
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

pub const FULL_S: f64 = 5.0;
const NUMBER: u32 = theme::BODY * 4;
const PAD: [f32; 2] = [14.0, 12.0];
pub const BAR_H: f32 = 16.0;
const ARM: [f32; 2] = [150.0, BAR_H];
const BUTTON_CLEAR: f32 = 8.0;
const BORDER: f32 = 4.0;
const CAPTION_GAP: f32 = 6.0;
const HEAD_W: f32 = 4.0;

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
    let (left, right) = (number_box.x - arm_w, number_box.x + number_box.w);
    let fill = ((delta_s.abs() / FULL_S).min(1.0) as f32 * arm_w).round();
    for x in [left, right] {
        let arm = Rect::new(x, arm_y, arm_w, ARM[1]);
        out.solid(Rect::new(x - BORDER, arm_y - BORDER, arm_w + 2.0 * BORDER, ARM[1] + 2.0 * BORDER), theme::BLACK);
        out.outline(Rect::new(x - theme::LINE_W, arm_y - theme::LINE_W, arm_w + 2.0 * theme::LINE_W, ARM[1] + 2.0 * theme::LINE_W), theme::LINE_W, theme::LINE);
        for s in 1..FULL_S as i32 {
            out.solid(Rect::new((x + arm_w * s as f32 / FULL_S as f32).round(), arm.bottom() - 6.0, 2.0, 6.0), theme::MUTED);
        }
    }
    let fill_x = if ahead { right } else { number_box.x - fill };
    out.checker(Rect::new(fill_x, arm_y, fill, ARM[1]), color, [1.0, 1.0]);
    if fill > 0.0 {
        out.solid(Rect::new(if ahead { fill_x + fill - HEAD_W } else { fill_x }, arm_y, HEAD_W, ARM[1]), color);
    }
    out.style_box(number_box, &theme::panel_box(1.0, 0));
    out.brackets(number_box, theme::CORNER, color);
    let mut x = mid - text_w * 0.5;
    for c in text.chars() {
        out.text(font, c.encode_utf8(&mut [0; 4]), x + (slot(c) - font.advance(c, NUMBER)) * 0.5, number_box.y + PAD[1] - digit_top, NUMBER, color);
        x += slot(c);
    }
    chrome::paint_top_label(screen, number_box.y + number_box.h + CAPTION_GAP, &theme::caps(caption(delta_s)), font, out)
}
