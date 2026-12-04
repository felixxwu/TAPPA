//! The fixed boxes in the top-right corner of the drive screen: the pause and fullscreen buttons and the money readout (`pause_menu.gd`, `level_view.gd`).

use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

pub const PAUSE_BUTTON: [f32; 4] = [-58.0, 8.0, 50.0, 40.0];

/// The glyph's two bars, relative to the button's top-left.
const BARS: [[f32; 4]; 2] = [[18.0, 13.0, 6.0, 14.0], [26.0, 13.0, 6.0, 14.0]];

pub fn pause_button(screen: [f32; 2]) -> Rect {
    Rect::new(screen[0] + PAUSE_BUTTON[0], PAUSE_BUTTON[1], PAUSE_BUTTON[2], PAUSE_BUTTON[3])
}

pub fn fullscreen_button(screen: [f32; 2]) -> Rect {
    let p = pause_button(screen);
    Rect::new(p.x - p.w - 8.0, p.y, p.w, p.h)
}

/// Four corner brackets.
pub fn paint_fullscreen_button(r: Rect, out: &mut DrawList) {
    out.style_box(r, &theme::default_button_box(false, false));
    for (x, ax) in [(15.0, 15.0), (27.0, 31.0)] {
        for (y, ay) in [(10.0, 10.0), (26.0, 22.0)] {
            out.solid(Rect::new(r.x + x, r.y + y, 8.0, 4.0), theme::INK);
            out.solid(Rect::new(r.x + ax, r.y + ay, 4.0, 8.0), theme::INK);
        }
    }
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

/// Gold amount centred in a black box as tall as the corner buttons, left of the one in the corner.
pub fn paint_money(screen: [f32; 2], money: i64, font: &FontMetrics, out: &mut DrawList) {
    let s = money_text(money);
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(&s, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let corner = pause_button(screen);
    let w = w.max(corner.w).round();
    let r = Rect::new(corner.x - 8.0 - w, corner.y, w, corner.h);
    out.solid(r, theme::BLACK);
    let x = (r.x + (r.w - font.width(&s, theme::BODY)) / 2.0).round();
    out.shadowed_text(font, &s, x, (r.y + (r.h - h) / 2.0 + pad).round(), theme::BODY, theme::GOLD);
}

/// A black box of text centred across the top of the screen at `y`; returns the y just below it.
pub fn paint_top_label(screen: [f32; 2], y: f32, text: &str, font: &FontMetrics, out: &mut DrawList) -> f32 {
    paint_top_label_in(screen, y, text, theme::INK, font, out)
}

/// `paint_top_label` in `color`.
pub fn paint_top_label_in(screen: [f32; 2], y: f32, text: &str, color: theme::Color, font: &FontMetrics, out: &mut DrawList) -> f32 {
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(text, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let r = Rect::new(((screen[0] - w) * 0.5).round(), y.round(), w, h);
    out.solid(r, theme::BLACK);
    out.shadowed_text(font, text, r.x + pad, r.y + pad, theme::BODY, color);
    r.y + h
}

/// The warning while the off-road clock runs: nothing until `warn_after` seconds, then the seconds left before the reset.
pub fn off_road_text(off_s: f64, warn_after: f64, timeout: f64) -> Option<String> {
    (off_s >= warn_after).then(|| format!("OFF ROAD - RESET IN {:.1}", (timeout - off_s).max(0.0)))
}

/// The minimap's square on screen; it shows the image given to `UiPass::set_image`.
pub fn paint_minimap(screen: [f32; 2], out: &mut DrawList) {
    paint_minimap_lifted(screen, 0.0, out);
}

/// A short readout in the bottom middle of the minimap: the distance to go, or the money.
pub fn paint_minimap_readout(screen: [f32; 2], lift: f32, text: &str, color: [f32; 4], font: &FontMetrics, out: &mut DrawList) {
    let cfg = super::minimap::MinimapCfg::default();
    let r = super::minimap::home_rect(screen, cfg.size_frac, 18.0);
    let (w, h) = (font.width(text, theme::BODY), font.height(theme::BODY));
    let (x, y) = ((r[0] + (r[2] - w) * 0.5).round(), (r[1] + lift + r[3] * 0.93 - h).round());
    out.solid(Rect::new(x - 4.0, y, w + 8.0, h), theme::BLACK);
    out.text(font, text, x, y, theme::BODY, color);
}

/// The last stunt's pay in a black box just above the minimap.
pub fn paint_stunt(screen: [f32; 2], lift: f32, text: &str, font: &FontMetrics, out: &mut DrawList) {
    let m = super::minimap::home_rect(screen, super::minimap::MinimapCfg::default().size_frac, 18.0);
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(text, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let r = Rect::new(m[0], (m[1] + lift - 4.0 - h).round(), w, h);
    out.solid(r, theme::BLACK);
    out.shadowed_text(font, text, r.x + pad, r.y + pad, theme::BODY, theme::GOLD);
}

pub fn distance_text(metres: f32) -> String {
    format!("{:.1} km", metres / 1000.0)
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
        let f = fullscreen_button(screen);
        assert!(f.right() < r.x && f.y == r.y);
    }
}
