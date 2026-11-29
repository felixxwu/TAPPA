//! The rev-counter dial that carries every gauge (rpm, gear, health rim, heat, boost, nitrous), painted as quads (`hud_dial.gd`).

use std::f32::consts::{PI, TAU};
use ui::{theme, DrawList, FontMetrics, Rect};

pub const RADIUS: f32 = 96.0;
pub const BEZEL_W: f32 = 9.0;
pub const SIZE: f32 = (RADIUS + BEZEL_W + 8.0) * 2.0;
pub const BEZEL_SEGMENTS: usize = 28;
pub const NITROUS_PIPS: usize = 10;
pub const PIP_RING: f32 = 33.0;
pub const SWEEP_START: f32 = 0.75 * PI;
pub const SWEEP: f32 = 1.5 * PI;
pub const BLINK_HZ: f32 = 3.0;
pub const OFF: [f32; 4] = [0.11, 0.13, 0.09, 1.0];
pub const DEAD_BEZEL: [f32; 4] = [0.16, 0.1, 0.08, 1.0];
pub const NEEDLE: [f32; 4] = [1.0, 0.35, 0.24, 1.0];

/// One frame's readings; a negative `hp`, `temp`, `boost` or `nitrous` means that gauge isn't shown.
#[derive(Clone, Debug)]
pub struct Dial {
    pub rpm: f32,
    pub scale_rpm: f32,
    pub redline_rpm: f32,
    pub gear_text: String,
    pub hp: f32,
    pub hp_color: [f32; 4],
    pub temp: f32,
    pub overheating: bool,
    pub boost: f32,
    pub boost_color: [f32; 4],
    pub nitrous: f32,
    pub nitrous_color: [f32; 4],
    pub nitrous_on: bool,
}

impl Default for Dial {
    fn default() -> Self {
        Dial { rpm: 0.0, scale_rpm: 8000.0, redline_rpm: 6500.0, gear_text: "N".into(), hp: -1.0, hp_color: theme::GREEN, temp: -1.0, overheating: false, boost: -1.0, boost_color: [0.0, 0.0, 1.0, 1.0], nitrous: -1.0, nitrous_color: [0.63, 0.13, 0.94, 1.0], nitrous_on: false }
    }
}

/// Bottom-right, the same gap in from the edges as the minimap is at bottom-left.
pub fn home_rect(screen: [f32; 2], gap: f32) -> [f32; 4] {
    [screen[0] - (SIZE + gap), screen[1] - (SIZE + gap), SIZE, SIZE]
}

/// Top of the scale for an engine with this redline: the next whole thousand at least 1000 rpm past it.
pub fn scale_for(redline: f32) -> f32 {
    ((redline + 1000.0) / 1000.0).ceil() * 1000.0
}

pub fn angle_at(frac: f32) -> f32 {
    SWEEP_START + SWEEP * frac.clamp(0.0, 1.0)
}

/// Bezel segments lit for a health fraction.
pub fn bezel_lit(hp: f32) -> usize {
    (hp.clamp(0.0, 1.0) * BEZEL_SEGMENTS as f32).round() as usize
}

/// Nitrous pips lit for a tank fraction.
pub fn pips_lit(nitrous: f32) -> usize {
    (nitrous.clamp(0.0, 1.0) * NITROUS_PIPS as f32 - 0.001).ceil() as usize
}

/// The face's rim colour: warming to red as the engine heats past half temperature.
pub fn rim_color(temp: f32) -> [f32; 4] {
    let hot = if temp >= 0.0 { ((temp - 0.5) / 0.5).clamp(0.0, 1.0) } else { 0.0 };
    let (a, b, t) = ([0.08, 0.09, 0.07], [0.75, 0.04, 0.03], hot * hot);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

pub fn blink(seconds: f32) -> bool {
    (seconds * BLINK_HZ).rem_euclid(1.0) < 0.5
}

fn dot(out: &mut DrawList, c: [f32; 2], r: f32, color: [f32; 4]) {
    out.solid(Rect::new((c[0] - r).round(), (c[1] - r).round(), r * 2.0, r * 2.0), color);
}

fn line(out: &mut DrawList, a: [f32; 2], b: [f32; 2], w: f32, color: [f32; 4]) {
    let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / (w * 0.5)).ceil().max(1.0) as usize;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        dot(out, [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], w * 0.5, color);
    }
}

fn centred(out: &mut DrawList, font: &FontMetrics, s: &str, c: [f32; 2], mult: u32, color: [f32; 4]) {
    out.shadowed_text(font, s, (c[0] - font.width(s, mult) / 2.0).round(), (c[1] - font.height(mult) / 2.0).round(), mult, color);
}

impl Dial {
    /// Paints the dial with its top-left at `origin`; `seconds` drives the overheat blink.
    pub fn paint(&self, origin: [f32; 2], font: &FontMetrics, seconds: f32, out: &mut DrawList) {
        let c = [origin[0] + SIZE / 2.0, origin[1] + SIZE / 2.0];
        let r = RADIUS;
        let rim = rim_color(self.temp);
        for i in (0..6).rev() {
            let t = i as f32 / 5.0;
            let col = [rim[0] * (1.0 - t), rim[1] * (1.0 - t), rim[2] * (1.0 - t), 1.0];
            let k = (r + 3.0) * (1.0 - 0.4 * t);
            dot(out, c, k, col);
        }
        if self.hp >= 0.0 {
            let lit = bezel_lit(self.hp);
            for i in 0..BEZEL_SEGMENTS {
                let a = PI * 0.5 + (i as f32 + 0.5) * TAU / BEZEL_SEGMENTS as f32;
                let p = [c[0] + a.cos() * (r + BEZEL_W), c[1] + a.sin() * (r + BEZEL_W)];
                dot(out, p, BEZEL_W * 0.5, if i < lit { self.hp_color } else { DEAD_BEZEL });
            }
        }
        let red_from = (self.redline_rpm / self.scale_rpm).clamp(0.0, 1.0);
        for i in 0..=24 {
            let a = angle_at(red_from + (1.0 - red_from) * i as f32 / 24.0);
            dot(out, [c[0] + a.cos() * (r - 5.0), c[1] + a.sin() * (r - 5.0)], 4.0, theme::RED);
        }
        let thousands = (self.scale_rpm / 1000.0).round() as i32;
        let label_every = if thousands <= 10 { 1 } else { 2 };
        for i in 0..=thousands * 2 {
            let a = angle_at(i as f32 / (thousands as f32 * 2.0));
            let (cs, sn) = (a.cos(), a.sin());
            let major = i % 2 == 0;
            let inner = r - if major { 15.0 } else { 9.0 };
            line(out, [c[0] + cs * inner, c[1] + sn * inner], [c[0] + cs * (r - 2.0), c[1] + sn * (r - 2.0)], if major { 3.0 } else { 2.0 }, if major { theme::INK } else { theme::INK_DIM });
            let k = i / 2;
            if major && k % label_every == 0 {
                let red = k as f32 * 1000.0 >= self.redline_rpm;
                centred(out, font, &k.to_string(), [c[0] + cs * (r - 31.0), c[1] + sn * (r - 31.0)], 1, if red { theme::RED } else { theme::INK });
            }
        }
        if self.boost >= 0.0 {
            let (from, to) = (0.75 * PI - 0.1, 0.25 * PI + 0.1);
            let v = self.boost.clamp(0.0, 1.0);
            for i in 0..=16 {
                let t = i as f32 / 16.0;
                let a = from - (from - to) * t;
                dot(out, [c[0] + a.cos() * (r - 6.0), c[1] + a.sin() * (r - 6.0)], 3.5, if t <= v { self.boost_color } else { OFF });
            }
            centred(out, font, "BOOST", [c[0], c[1] + r - 24.0], 1, theme::INK_DIM);
        }
        if self.overheating {
            centred(out, font, "HOT", [c[0], c[1] - 50.0], 1, if blink(seconds) { theme::RED } else { theme::GOLD });
        } else {
            centred(out, font, "x1000", [c[0], c[1] - 50.0], 1, theme::INK_DIM);
        }
        let a = angle_at(self.rpm / self.scale_rpm);
        let d = [a.cos(), a.sin()];
        line(out, [c[0] + d[0] * 44.0, c[1] + d[1] * 44.0], [c[0] + d[0] * (r - 10.0), c[1] + d[1] * (r - 10.0)], 4.0, NEEDLE);
        if self.nitrous >= 0.0 {
            let lit = pips_lit(self.nitrous);
            for i in 0..NITROUS_PIPS {
                let a = -PI * 0.5 + i as f32 * TAU / NITROUS_PIPS as f32;
                let on = i < lit;
                let col = if on { self.nitrous_color } else { [self.nitrous_color[0] * 0.25, self.nitrous_color[1] * 0.25, self.nitrous_color[2] * 0.25, 1.0] };
                dot(out, [c[0] + a.cos() * PIP_RING, c[1] + a.sin() * PIP_RING], if on && self.nitrous_on { 5.0 } else { 4.0 }, col);
            }
        }
        centred(out, font, &self.gear_text, [c[0], c[1] + 2.0], 3, theme::INK);
    }
}
