//! The fixed boxes in the top-right corner of the drive screen: the pause, fullscreen and landscape buttons and the money readout.

use crate::pages::common::{BOTTOM_BAR_H, TOP_BAR_H};
use super::minimap::{upright, UPRIGHT_MARGIN};
use ui::layout::side_margin;
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

pub const PAUSE_BUTTON: [f32; 4] = [-58.0, 8.0, 50.0, 40.0];

const PAST_EDGES: f32 = 400.0;

pub fn past_edges(screen: [f32; 2]) -> Rect {
    Rect::new(-PAST_EDGES, -PAST_EDGES, screen[0] + 2.0 * PAST_EDGES, screen[1] + 2.0 * PAST_EDGES)
}

const BARS: [[f32; 4]; 2] = [[18.0, 13.0, 6.0, 14.0], [26.0, 13.0, 6.0, 14.0]];

const LANDSCAPE_PHONE: [[f32; 4]; 5] = [[9.0, 8.0, 32.0, 4.0], [9.0, 28.0, 32.0, 4.0], [9.0, 12.0, 4.0, 16.0], [37.0, 12.0, 4.0, 16.0], [31.0, 18.0, 4.0, 4.0]];

const UPRIGHT_BUTTON: f32 = 54.0;

pub fn pause_button(screen: [f32; 2]) -> Rect {
    if upright(screen) {
        return Rect::new(screen[0] - UPRIGHT_MARGIN - UPRIGHT_BUTTON, UPRIGHT_MARGIN, UPRIGHT_BUTTON, UPRIGHT_BUTTON);
    }
    corner_button(screen)
}

fn corner_button(screen: [f32; 2]) -> Rect {
    Rect::new(screen[0] + PAUSE_BUTTON[0], PAUSE_BUTTON[1], PAUSE_BUTTON[2], PAUSE_BUTTON[3])
}

pub fn menu_corner(screen: [f32; 2]) -> Rect {
    let p = corner_button(screen);
    Rect { y: ((TOP_BAR_H - p.h) * 0.5).round(), ..p }
}

pub fn fullscreen_button(screen: [f32; 2]) -> Rect {
    let p = pause_button(screen);
    if upright(screen) {
        return Rect::new(p.x, p.bottom() + UPRIGHT_MARGIN, p.w, p.h);
    }
    Rect::new(p.x - p.w - 8.0, p.y, p.w, p.h)
}

pub fn landscape_button(screen: [f32; 2], in_menu: bool) -> Rect {
    if in_menu {
        let f = menu_corner(screen);
        return Rect { x: f.x - f.w - 8.0, ..f };
    }
    let f = fullscreen_button(screen);
    Rect { y: f.bottom() + UPRIGHT_MARGIN, ..f }
}

pub const BUTTON_CLEAR: f32 = 8.0;

pub fn below_corner_buttons(screen: [f32; 2], y: f32, half_w: f32) -> f32 {
    let b = fullscreen_button(screen);
    if screen[0] * 0.5 + half_w > b.x { y.max(b.bottom() + BUTTON_CLEAR) } else { y }
}

fn glyph_box(r: Rect) -> Rect {
    let [_, _, w, h] = PAUSE_BUTTON;
    Rect::new(r.x + ((r.w - w) * 0.5).round(), r.y + ((r.h - h) * 0.5).round(), w, h)
}

pub fn paint_fullscreen_button(r: Rect, out: &mut DrawList) {
    out.style_box(r, &theme::default_button_box(false, false));
    let r = glyph_box(r);
    for (x, ax) in [(15.0, 15.0), (27.0, 31.0)] {
        for (y, ay) in [(10.0, 10.0), (26.0, 22.0)] {
            out.solid(Rect::new(r.x + x, r.y + y, 8.0, 4.0), theme::INK);
            out.solid(Rect::new(r.x + ax, r.y + ay, 4.0, 8.0), theme::INK);
        }
    }
}

pub fn paint_landscape_button(r: Rect, out: &mut DrawList) {
    out.style_box(r, &theme::default_button_box(false, false));
    let r = glyph_box(r);
    for [x, y, w, h] in LANDSCAPE_PHONE {
        out.solid(Rect::new(r.x + x, r.y + y, w, h), theme::INK);
    }
}

fn paint_label_button(r: Rect, label: &str, font: &FontMetrics, out: &mut DrawList) {
    out.style_box(r, &theme::default_button_box(false, false));
    out.text_in(font, label, r, theme::BODY, theme::INK);
}

pub fn map_close(screen: [f32; 2]) -> Rect {
    let h = 48.0;
    Rect::new(side_margin(screen[0]), screen[1] - (BOTTOM_BAR_H + h) * 0.5, 150.0, h)
}

pub fn on_map_bars(screen: [f32; 2], p: [f32; 2]) -> bool {
    p[1] < TOP_BAR_H || p[1] >= screen[1] - BOTTOM_BAR_H
}

pub fn paint_map_frame(screen: [f32; 2], tip: &str, font: &FontMetrics, out: &mut DrawList) {
    let wide = screen[0] + 2.0 * PAST_EDGES;
    let foot = screen[1] - BOTTOM_BAR_H;
    for (y, h, line) in [(-PAST_EDGES, PAST_EDGES + TOP_BAR_H, TOP_BAR_H), (foot, BOTTOM_BAR_H + PAST_EDGES, foot - theme::LINE_W)] {
        out.solid(Rect::new(-PAST_EDGES, y, wide, h), theme::BLACK);
        out.solid(Rect::new(-PAST_EDGES, line, wide, theme::LINE_W), theme::LINE);
    }
    let (x, bar) = (side_margin(screen[0]), Rect::new(0.0, 0.0, screen[0], TOP_BAR_H));
    let title = theme::caps("Map");
    out.text(font, &title, x, font.centred_y(bar, theme::TITLE), theme::TITLE, theme::INK);
    let (tip, tip_x) = (theme::caps(tip), x + font.width(&title, theme::TITLE).ceil() + 28.0);
    if tip_x + font.width(&tip, theme::BODY) <= screen[0] - x {
        out.text(font, &tip, tip_x, font.centred_y(bar, theme::BODY), theme::BODY, theme::MUTED);
    }
    paint_label_button(map_close(screen), &theme::caps("< Back"), font, out);
}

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
    let r = glyph_box(r);
    for b in BARS {
        out.solid(Rect::new(r.x + b[0], r.y + b[1], b[2], b[3]), theme::INK);
    }
}

pub fn money_text(money: i64) -> String {
    ui::number::money(money)
}

pub fn paint_money(corner: Rect, money: Option<i64>, lobby: Option<(&str, usize)>, font: &FontMetrics, out: &mut DrawList) -> f32 {
    let mut left = corner.x - 8.0;
    if let Some(money) = money {
        left = money_box(left, corner, &money_text(money), font.width("\u{a3}8.88M", theme::BODY), theme::MONEY, font, out);
    }
    if let Some((code, n)) = lobby {
        left = money_box(left, corner, &theme::caps(&format!("Lobby {code} · {n}")), 0.0, theme::INK, font, out);
    }
    left
}

fn money_box(right_edge: f32, corner: Rect, text: &str, min_w: f32, color: theme::Color, font: &FontMetrics, out: &mut DrawList) -> f32 {
    let pad = theme::px(4.0) as f32;
    let tw = font.width(text, theme::BODY).max(min_w);
    let w = (tw + 4.0 * pad).max(corner.w).round();
    let r = Rect::new(right_edge - w, corner.y, w, corner.h);
    out.style_box(r, &theme::default_button_box(false, false));
    out.text_in(font, text, r, theme::BODY, color);
    r.x - 8.0
}

pub fn paint_top_tag(screen: [f32; 2], y: f32, text: &str, color: theme::Color, font: &FontMetrics, out: &mut DrawList) -> f32 {
    let w = ui::draw::tag_size(font, &theme::caps(text))[0];
    let y = below_corner_buttons(screen, y, w * 0.5);
    out.tag(font, text, (screen[0] - w) * 0.5, y, color).bottom()
}

pub fn paint_top_label_in(screen: [f32; 2], y: f32, text: &str, color: theme::Color, font: &FontMetrics, out: &mut DrawList) -> f32 {
    let text = &theme::caps(text);
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(text, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let y = below_corner_buttons(screen, y, w * 0.5);
    let r = Rect::new(((screen[0] - w) * 0.5).round(), y.round(), w, h);
    out.style_box(r, &theme::panel_box(1.0, 0));
    out.text_in(font, text, r, theme::BODY, color);
    r.y + h
}

pub fn off_road_text(off_s: f64, warn_after: f64, timeout: f64) -> Option<String> {
    (off_s >= warn_after).then(|| format!("OFF ROAD - RESET IN {:.1}", (timeout - off_s).max(0.0)))
}

pub fn paint_minimap(screen: [f32; 2], out: &mut DrawList) {
    paint_minimap_lifted(screen, 0.0, out);
}

pub fn paint_minimap_readout(screen: [f32; 2], lift: f32, text: &str, color: [f32; 4], font: &FontMetrics, out: &mut DrawList) {
    let cfg = super::minimap::MinimapCfg::default();
    let r = super::minimap::home_rect(screen, cfg.size_frac, 18.0);
    let (w, h) = (font.width(text, theme::BODY).ceil() + 12.0, 24.0);
    let tag = Rect::new((r[0] + (r[2] - w) * 0.5).round(), (r[1] + lift + r[3] * 0.95 - h).round(), w, h);
    out.solid(tag, color);
    out.text_in(font, &theme::caps(text), tag, theme::BODY, theme::BLACK);
}

pub fn paint_stunt(screen: [f32; 2], lift: f32, text: &str, font: &FontMetrics, out: &mut DrawList) {
    let m = super::minimap::home_rect(screen, super::minimap::MinimapCfg::default().size_frac, 18.0);
    let pad = theme::px(4.0) as f32;
    let (w, h) = (font.width(text, theme::BODY) + 2.0 * pad, font.height(theme::BODY) + 2.0 * pad);
    let r = Rect::new(m[0], (m[1] + lift - 4.0 - h).round(), w, h);
    out.style_box(r, &theme::panel_box(1.0, 0));
    out.text_in(font, text, r, theme::BODY, theme::MONEY);
}

pub fn distance_text(metres: f32) -> String {
    format!("{:.1} km", metres / 1000.0)
}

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

const YAW_ROWS: [(&str, [f32; 4]); 4] = [("Input", theme::INK_DIM), ("Asked", theme::GOLD), ("Tyres", theme::GREEN), ("Assist", [0.95, 0.45, 0.25, 1.0])];
const YAW_W: f32 = 540.0;
const YAW_LABEL_W: f32 = 90.0;
const YAW_VALUE_W: f32 = 108.0;
const YAW_BAR_H: f32 = 10.0;
const YAW_GAP: f32 = 1.0;
const YAW_PAD: f32 = 4.0;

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
    for (i, ((label, colour), v)) in YAW_ROWS.iter().zip([y.input * scale, y.asked, y.tyres, y.assist]).enumerate() {
        let row = top + YAW_PAD + line * (i + 1) as f32;
        out.shadowed_text(font, label, left + 8.0, row, theme::BODY, *colour);
        let by = (row + (line - YAW_GAP - YAW_BAR_H) * 0.5).round();
        out.solid(Rect::new(bar_x, by, bar_w, YAW_BAR_H), [0.0, 0.0, 0.0, 0.5]);
        let len = ((v / scale).clamp(-1.0, 1.0) as f32 * bar_w * 0.5).round();
        let (x0, w) = if len >= 0.0 { (mid - len, len) } else { (mid, -len) };
        out.solid(Rect::new(x0, by, w.max(1.0), YAW_BAR_H), *colour);
        let text = if i == 0 { format!("{:+.0}%", y.input * 100.0) } else { format!("{:+.2}", v / 1000.0) };
        out.shadowed_text(font, &text, (left + YAW_W - 8.0 - font.width(&text, theme::BODY)).round(), row, theme::BODY, *colour);
    }
    out.solid(Rect::new(mid, top + YAW_PAD + line, 2.0, line * YAW_ROWS.len() as f32), theme::INK_DIM);
}

#[derive(Clone, Copy, Debug)]
pub struct TyreCurve {
    pub slip_peak: f64,
    pub slide_ratio: f64,
    pub fall_span: f64,
    pub grip_n: f64,
    pub slip: f64,
    pub slip_angle_rad: f64,
}

pub const TYRE_PLOT: [f32; 2] = [170.0, 72.0];
const TYRE_GAP: f32 = 8.0;
const TYRE_SLIP_MAX: f64 = 0.6;

pub fn paint_tyre_curves(at: [f32; 2], full_scale_n: f64, tyres: &[Option<TyreCurve>; 4], font: &FontMetrics, out: &mut DrawList) {
    let line = font.height(theme::BODY) + theme::LINE_SPACING;
    let [w, h] = TYRE_PLOT;
    for (i, tyre) in tyres.iter().enumerate() {
        let x = (at[0] + (i % 2) as f32 * (w + TYRE_GAP)).round();
        let y = (at[1] + (i / 2) as f32 * (line + h + TYRE_GAP)).round();
        let used = tyre.map_or(-1.0, |t| engine_sim::tire::grip_fraction(t.slip, t.slip_peak) as f32);
        let mut label = crate::hud::hud::grip_text(crate::hud::hud::GRIP_CORNERS[i], used);
        if let Some(t) = tyre {
            label.push_str(&format!(" {:.0} deg", t.slip_angle_rad.to_degrees().abs()));
        }
        let colour = crate::hud::hud::grip_color(used);
        out.shadowed_text(font, &label, x, y, theme::BODY, colour);
        let top = (y + line).round();
        out.solid(Rect::new(x, top, w, h), theme::PANEL_DIM);
        let Some(t) = tyre else { continue };
        let height = |s: f64| {
            let n = t.grip_n * engine_sim::tire::grip_curve(t.slip_peak, t.slide_ratio, t.fall_span, s);
            (n / full_scale_n.max(1.0)).clamp(0.0, 1.0) as f32 * (h - 2.0)
        };
        let column = |s: f64| (s / TYRE_SLIP_MAX).clamp(0.0, 1.0) as f32 * (w - 2.0);
        let bottom = top + h;
        let mut last = bottom;
        for px in 0..w as usize {
            let py = (bottom - height(px as f64 / w as f64 * TYRE_SLIP_MAX)).round();
            out.solid(Rect::new(x + px as f32, py.min(last) - 1.0, 1.0, (py - last).abs().max(1.0)), theme::INK);
            last = py;
        }
        let now_x = (x + column(t.slip)).round();
        let now_y = (bottom - height(t.slip)).round();
        out.solid(Rect::new(now_x, now_y, 2.0, bottom - now_y), colour);
        out.solid(Rect::new(x, now_y, now_x - x, 1.0), colour);
        out.solid(Rect::new(now_x - 2.0, now_y - 3.0, 6.0, 6.0), colour);
    }
}
