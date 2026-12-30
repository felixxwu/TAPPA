//! The gauges as one strip over the touch buttons on an upright phone: gear, rev bar over health and boost, and speed.

use super::dial::{self, Dial};
use ui::{theme, DrawList, FontMetrics, Rect};

pub const STRIP_H: f32 = 44.0;
const PAD: f32 = 6.0;
const GEAR_W: f32 = 24.0;
const UNIT_W: f32 = 30.0;
const PITCH: f32 = 8.0;
const THIN_H: f32 = 5.0;
const ROW_GAP: f32 = 3.0;
const EDGE_H: f32 = 3.0;
const PAST: f32 = 400.0;
const RED_OFF: [f32; 4] = [0.35, 0.1, 0.08, 1.0];

fn bar(r: Rect, frac: f32, on: [f32; 4], off: [f32; 4], out: &mut DrawList) {
    out.blocks(r, PITCH, off);
    out.blocks(Rect { w: lit(r.w, frac), ..r }, PITCH, on);
}

fn lit(w: f32, frac: f32) -> f32 {
    (w / PITCH * frac.clamp(0.0, 1.0)).round() * PITCH
}

fn revs(r: Rect, d: &Dial, out: &mut DrawList) {
    let (red, now) = (lit(r.w, d.redline_rpm / d.scale_rpm), lit(r.w, d.rpm / d.scale_rpm));
    for (from, to, color) in [(0.0, red, dial::OFF), (red, r.w, RED_OFF), (0.0, now.min(red), theme::INK), (red, now, theme::RED)] {
        if to > from {
            out.blocks_from(Rect::new(r.x + from, r.y, to - from, r.h), r.x, PITCH, color);
        }
    }
}

pub fn paint(r: Rect, screen: [f32; 2], d: &Dial, font: &FontMetrics, seconds: f32, out: &mut DrawList) {
    out.solid(Rect::new(-PAST, r.y, screen[0] + 2.0 * PAST, screen[1] - r.y + PAST), theme::BLACK);
    out.solid(Rect::new(-PAST, r.y, screen[0] + 2.0 * PAST, EDGE_H), if d.temp >= 0.0 { dial::rim_color(d.temp) } else { theme::LINE });
    out.text_in(font, &d.gear_text, Rect::new(r.x + PAD, r.y, GEAR_W, r.h), theme::TITLE, dial::gear_color(d.rpm, d.redline_rpm, seconds));
    let speed = format!("{:.0}", d.speed_mph);
    let unit_x = r.right() - PAD - UNIT_W;
    let speed_y = font.centred_y(r, theme::TITLE);
    out.text(font, &speed, (unit_x - PAD - font.width(&speed, theme::TITLE)).round(), speed_y, theme::TITLE, theme::INK);
    let (unit, color) = match d.overheating {
        true => ("HOT", if dial::blink(seconds) { theme::RED } else { theme::GOLD }),
        false => ("MPH", theme::MUTED),
    };
    let half = (r.h * 0.5).round();
    out.text_in(font, unit, Rect::new(unit_x, r.y + half, UNIT_W, half - ROW_GAP), theme::BODY, color);
    if let Some(on) = d.abs {
        dial::abs_icon(out, [unit_x + UNIT_W * 0.5, r.y + 13.0], 1.0, if on { theme::GOLD } else { dial::ABS_IDLE });
    }
    let left = r.x + 2.0 * PAD + GEAR_W;
    let room = unit_x - 2.0 * PAD - font.width("000", theme::TITLE) - left;
    let w = (room / PITCH).floor().max(0.0) * PITCH;
    let mut bottom = r.bottom() - PAD - 1.0;
    for (value, color) in [(d.boost, d.boost_color), (d.hp, d.hp_color)] {
        if value >= 0.0 {
            bar(Rect::new(left, bottom - THIN_H, w, THIN_H), value, color, dial::OFF, out);
            bottom -= THIN_H + ROW_GAP;
        }
    }
    let top = r.y + PAD + 2.0;
    revs(Rect::new(left, top, w, bottom - top), d, out);
}
