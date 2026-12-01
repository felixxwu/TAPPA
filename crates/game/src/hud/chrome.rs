//! The two fixed boxes in the top-right corner of the drive screen: the pause button and the money readout (`pause_menu.gd`, `level_view.gd`).

use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

pub const PAUSE_BUTTON: [f32; 4] = [-58.0, 8.0, 50.0, 40.0];

/// The glyph's two bars, relative to the button's top-left.
const BARS: [[f32; 4]; 2] = [[18.0, 13.0, 6.0, 14.0], [26.0, 13.0, 6.0, 14.0]];

pub fn pause_button(screen: [f32; 2]) -> Rect {
    Rect::new(screen[0] + PAUSE_BUTTON[0], PAUSE_BUTTON[1], PAUSE_BUTTON[2], PAUSE_BUTTON[3])
}

/// The map page's close button, top-left so it clears the money readout; touch and mouse press it like Esc.
pub fn map_close(_screen: [f32; 2]) -> Rect {
    Rect::new(8.0, 8.0, 90.0, 40.0)
}

pub fn paint_map_close(screen: [f32; 2], font: &FontMetrics, out: &mut DrawList) {
    paint_label_button(map_close(screen), "Close", font, out);
}

fn paint_label_button(r: Rect, label: &str, font: &FontMetrics, out: &mut DrawList) {
    out.style_box(r, &theme::default_button_box(false, false));
    let w = font.width(label, theme::BODY);
    out.shadowed_text(font, label, (r.x + (r.w - w) / 2.0).round(), (r.y + (r.h - font.height(theme::BODY)) / 2.0).round(), theme::BODY, theme::INK);
}

/// Photo mode's touch buttons: Exit top-left, Shoot bottom-right, both inside the safe area `screen`.
pub fn photo_exit(_screen: [f32; 2]) -> Rect {
    Rect::new(8.0, 8.0, 90.0, 40.0)
}

pub fn photo_shoot(screen: [f32; 2]) -> Rect {
    Rect::new(screen[0] - 8.0 - 110.0, screen[1] - 8.0 - 40.0, 110.0, 40.0)
}

pub fn paint_photo_buttons(screen: [f32; 2], font: &FontMetrics, out: &mut DrawList) {
    paint_label_button(photo_exit(screen), "Exit", font, out);
    paint_label_button(photo_shoot(screen), "Shoot", font, out);
}

pub fn paint_pause_button(screen: [f32; 2], out: &mut DrawList) {
    let r = pause_button(screen);
    out.style_box(r, &theme::default_button_box(false, false));
    for b in BARS {
        out.solid(Rect::new(r.x + b[0], r.y + b[1], b[2], b[3]), theme::INK);
    }
}

pub fn money_text(money: i64) -> String {
    format!("\u{a3}{money}")
}

/// Gold amount in a black box hugging the text, `FONT_SIZE` in from the top-right corner.
pub fn paint_money(screen: [f32; 2], money: i64, font: &FontMetrics, out: &mut DrawList) {
    let s = money_text(money);
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(&s, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let r = Rect::new((screen[0] - 18.0 - w).round(), 18.0, w, h);
    out.solid(r, theme::BLACK);
    out.shadowed_text(font, &s, r.x + pad, r.y + pad, theme::BODY, theme::GOLD);
}

/// The delivery objective in a black box hugging the text, centred `FONT_SIZE` down from the top.
pub fn paint_delivery_label(screen: [f32; 2], text: &str, font: &FontMetrics, out: &mut DrawList) {
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(text, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let r = Rect::new(((screen[0] - w) * 0.5).round(), 18.0, w, h);
    out.solid(r, theme::BLACK);
    out.shadowed_text(font, text, r.x + pad, r.y + pad, theme::BODY, theme::INK);
}

const PROMPT_LINES: [(usize, u32); 3] = [(0, 1), (1, 2), (2, 1)];

/// The box `paint_service_prompt` fills, so a tap on it can open the point.
pub fn service_prompt_rect(screen: [f32; 2], texts: [&str; 3], font: &FontMetrics) -> Rect {
    let pad = theme::px(4.0) as f32;
    let w = PROMPT_LINES.iter().map(|&(i, size)| font.width(texts[i], size)).fold(0.0, f32::max) + 4.0 * pad;
    let h = PROMPT_LINES.iter().map(|&(_, size)| font.height(size)).sum::<f32>() + 2.0 * pad;
    Rect::new(((screen[0] - w) * 0.5).round(), (screen[1] * 0.5 - h * 0.5).round(), w, h)
}

/// The centred card over a delivery point the car has stopped at: what it is, its name and how to open it.
pub fn paint_service_prompt(screen: [f32; 2], kind: &str, title: &str, hint: &str, font: &FontMetrics, out: &mut DrawList) {
    let pad = theme::px(4.0) as f32;
    let texts = [kind, title, hint];
    let r = service_prompt_rect(screen, texts, font);
    out.solid(r, theme::BLACK);
    let mut y = r.y + pad;
    for (&(i, size), color) in PROMPT_LINES.iter().zip([theme::INK, theme::INK, theme::GOLD]) {
        out.shadowed_text(font, texts[i], (r.x + (r.w - font.width(texts[i], size)) * 0.5).round(), y, size, color);
        y += font.height(size);
    }
}

/// The minimap's square on screen; it shows the image given to `UiPass::set_image`.
pub fn paint_minimap(screen: [f32; 2], out: &mut DrawList) {
    paint_minimap_lifted(screen, 0.0, out);
}

/// The same square, moved up by `lift` (negative) to clear the touch controls.
pub fn paint_minimap_lifted(screen: [f32; 2], lift: f32, out: &mut DrawList) {
    let r = super::minimap::home_rect(screen, super::minimap::MinimapCfg::default().size_frac, 18.0);
    out.image(Rect::new(r[0], r[1] + lift, r[2], r[3]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_buttons_sit_inside_the_safe_area_and_apart() {
        let screen = [800.0, 360.0];
        let (e, s) = (photo_exit(screen), photo_shoot(screen));
        for r in [e, s] {
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen[0] && r.bottom() <= screen[1]);
        }
        assert!(!e.contains(s.center()) && !s.contains(e.center()));
    }

    #[test]
    fn pause_button_sits_in_the_top_right_corner() {
        let screen = [1280.0, 720.0];
        let r = pause_button(screen);
        assert!(r.contains([r.x + 1.0, r.y + 1.0]));
        assert!(!r.contains([10.0, 10.0]));
        assert!(r.right() <= screen[0] && r.y >= 0.0);
    }
}
