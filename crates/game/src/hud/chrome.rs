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
    ui::number::money(money)
}

/// The player's money (yellow) in a box left of the corner button, their level (light blue) left of that, and in a lobby its code and player count.
pub fn paint_money(screen: [f32; 2], money: i64, level: i64, lobby: Option<(&str, usize)>, font: &FontMetrics, out: &mut DrawList) {
    let corner = pause_button(screen);
    let right = money_box(corner.x - 8.0, corner, &money_text(money), theme::MONEY, font, out);
    let right = money_box(right, corner, &format!("Level {level}"), theme::LEVEL, font, out);
    if let Some((code, n)) = lobby {
        money_box(right, corner, &format!("Lobby {code} · {n}"), theme::INK, font, out);
    }
}

/// One shadowed box as tall as the corner button, ending at `right_edge`; returns the x 8 px left of it for the next box.
fn money_box(right_edge: f32, corner: Rect, text: &str, color: theme::Color, font: &FontMetrics, out: &mut DrawList) -> f32 {
    let pad = theme::px(4.0) as f32;
    let tw = font.width(text, theme::BODY);
    let h = font.height(theme::BODY) + 2.0 * pad;
    let w = (tw + 4.0 * pad).max(corner.w).round();
    let r = Rect::new(right_edge - w, corner.y, w, corner.h);
    out.style_box(r, &theme::default_button_box(false, false));
    out.shadowed_text(font, text, (r.x + (r.w - tw) / 2.0).round(), (r.y + (r.h - h) / 2.0 + pad).round(), theme::BODY, color);
    r.x - 8.0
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
    out.shadowed_text(font, text, r.x + pad, r.y + pad, theme::BODY, theme::MONEY);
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

/// The yaw torque readout's rows: label, colour.
const YAW_ROWS: [(&str, [f32; 4]); 4] = [("Input", theme::INK_DIM), ("Asked", theme::GOLD), ("Tyres", theme::GREEN), ("Assist", [0.95, 0.45, 0.25, 1.0])];
const YAW_W: f32 = 540.0;
const YAW_LABEL_W: f32 = 90.0;
const YAW_VALUE_W: f32 = 108.0;
const YAW_BAR_H: f32 = 10.0;
/// Space between rows, and round the panel's edge.
const YAW_GAP: f32 = 1.0;
const YAW_PAD: f32 = 4.0;

/// The debug view's turning readout, bottom middle: the yaw torque the input wants, what the handling model asks for
/// (eased toward the input), what the tyres make and the spin assist's push, each a bar from the middle (left of it
/// turns the nose right, right of it left) scaled to `y.scale`, with its value in kN m. `lift` raises it clear of touch controls.
pub fn paint_yaw(screen: [f32; 2], lift: f32, y: &physics::car::YawReadout, font: &FontMetrics, out: &mut DrawList) {
    let line = font.height(theme::BODY) + YAW_GAP;
    let h = line * (YAW_ROWS.len() + 1) as f32 + 2.0 * YAW_PAD;
    let left = ((screen[0] - YAW_W) * 0.5).round();
    let top = (screen[1] - h - 18.0 + lift).round();
    out.solid(Rect::new(left, top, YAW_W, h), theme::PANEL_DIM);
    out.shadowed_text(font, "Yaw torque, kN m (+ turns left)", left + 8.0, top + YAW_PAD, theme::BODY, theme::INK);
    let bar_x = left + 8.0 + YAW_LABEL_W;
    let bar_w = YAW_W - 16.0 - YAW_LABEL_W - YAW_VALUE_W;
    let mid = (bar_x + bar_w * 0.5).round();
    let scale = y.scale.max(1.0);
    for (i, ((label, colour), v)) in YAW_ROWS.iter().zip([y.wants, y.requested, y.tyres, y.assist]).enumerate() {
        let row = top + YAW_PAD + line * (i + 1) as f32;
        out.shadowed_text(font, label, left + 8.0, row, theme::BODY, *colour);
        let by = (row + (line - YAW_GAP - YAW_BAR_H) * 0.5).round();
        out.solid(Rect::new(bar_x, by, bar_w, YAW_BAR_H), [0.0, 0.0, 0.0, 0.5]);
        let len = ((v / scale).clamp(-1.0, 1.0) as f32 * bar_w * 0.5).round();
        // Positive (nose left) grows right of the middle; the heading says so.
        let (x0, w) = if len >= 0.0 { (mid, len) } else { (mid + len, -len) };
        out.solid(Rect::new(x0, by, w.max(1.0), YAW_BAR_H), *colour);
        let text = format!("{:+.2}", v / 1000.0);
        out.shadowed_text(font, &text, (left + YAW_W - 8.0 - font.width(&text, theme::BODY)).round(), row, theme::BODY, *colour);
    }
    out.solid(Rect::new(mid, top + YAW_PAD + line, 2.0, line * YAW_ROWS.len() as f32), theme::INK_DIM);
}
