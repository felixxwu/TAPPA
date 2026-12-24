//! The gap to the target ghost at the top of the screen during a stage: the seconds in a box, a bar out of either side and a caption.

use super::chrome;
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

pub const FULL_S: f64 = 5.0;
const NUMBER: u32 = theme::TITLE;
const BOX: [f32; 2] = [132.0, 74.0];
const PAD: f32 = 14.0;
pub const BAR_H: f32 = 16.0;
const ARM: [f32; 2] = [150.0, BAR_H];
const SHORT_ARM: f32 = ARM[0] * 0.5;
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
    let half = ((text_w + 2.0 * PAD).max(BOX[0]) * 0.5).ceil();
    let mid = (screen[0] * 0.5).round();
    let y = chrome::below_corner_buttons(screen, y, half);
    let number_box = Rect::new(mid - half, y.round(), 2.0 * half, BOX[1]);
    let room = chrome::fullscreen_button(screen).x - chrome::BUTTON_CLEAR - BORDER - (mid + half);
    let below = room < SHORT_ARM;
    let (from, room) = if below { (0.0, mid - 2.0 * BORDER) } else { (half, room) };
    let arm_w = ARM[0].min(room).max(0.0).floor();
    let arm_y = if below { number_box.bottom() + CAPTION_GAP + BORDER } else { (number_box.y + (number_box.h - ARM[1]) * 0.5).round() };
    let (left, right) = (mid - from - arm_w, mid + from);
    let fill = ((delta_s.abs() / FULL_S).min(1.0) as f32 * arm_w).round();
    for x in [left, right] {
        let arm = Rect::new(x, arm_y, arm_w, ARM[1]);
        out.solid(Rect::new(x - BORDER, arm_y - BORDER, arm_w + 2.0 * BORDER, ARM[1] + 2.0 * BORDER), theme::BLACK);
        out.outline(Rect::new(x - theme::LINE_W, arm_y - theme::LINE_W, arm_w + 2.0 * theme::LINE_W, ARM[1] + 2.0 * theme::LINE_W), theme::LINE_W, theme::LINE);
        for s in 1..FULL_S as i32 {
            out.solid(Rect::new((x + arm_w * s as f32 / FULL_S as f32).round(), arm.bottom() - 6.0, 2.0, 6.0), theme::MUTED);
        }
    }
    let fill_x = if ahead { right } else { mid - from - fill };
    out.checker(Rect::new(fill_x, arm_y, fill, ARM[1]), color, [1.0, 1.0]);
    if fill > 0.0 {
        out.solid(Rect::new(if ahead { fill_x + fill - HEAD_W } else { fill_x }, arm_y, HEAD_W, ARM[1]), color);
    }
    if below {
        out.solid(Rect::new(mid - 1.0, arm_y - BORDER, 2.0, ARM[1] + 2.0 * BORDER), theme::INK);
    }
    out.style_box(number_box, &theme::panel_box(1.0, 0));
    out.brackets(number_box, theme::CORNER, color);
    let mut x = mid - text_w * 0.5;
    for c in text.chars() {
        out.text(font, c.encode_utf8(&mut [0; 4]), x + (slot(c) - font.advance(c, NUMBER)) * 0.5, (number_box.y + (BOX[1] - digit_h) * 0.5 - digit_top).round(), NUMBER, color);
        x += slot(c);
    }
    let bottom = if below { arm_y + ARM[1] + BORDER } else { number_box.bottom() };
    chrome::paint_top_tag(screen, bottom + CAPTION_GAP, caption(delta_s), color, font, out)
}
