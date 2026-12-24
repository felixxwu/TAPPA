//! The rev-counter dial that carries every gauge (rpm, gear, health rim, heat, boost, nitrous), painted as quads.

use std::f32::consts::{PI, TAU};
use ui::{theme, DrawList, FontMetrics, Rect};

pub const RADIUS: f32 = 96.0;
pub const BEZEL_W: f32 = 9.0;
const BEZEL_LIT_W: f32 = 5.0;
pub const SIZE: f32 = (RADIUS + BEZEL_W + 8.0) * 2.0;
pub const BEZEL_SEGMENTS: usize = 56;
pub const NITROUS_PIPS: usize = 10;
pub const PIP_RING: f32 = 33.0;
pub const SWEEP_START: f32 = 0.75 * PI;
pub const SWEEP: f32 = 1.5 * PI;
pub const BLINK_HZ: f32 = 3.0;
pub const ABS_OFFSET: [f32; 2] = [38.0, 68.0];
const ABS_W: f32 = 22.0;
const ABS_H: f32 = 16.0;
const SPEED_SLOT: &str = "000 MPH";
pub const TOUCH: f32 = 2.0;
pub const ABS_IDLE: [f32; 4] = [0.24, 0.22, 0.12, 1.0];
pub const OFF: [f32; 4] = [0.11, 0.13, 0.09, 1.0];
pub const DEAD_BEZEL: [f32; 4] = [0.16, 0.1, 0.08, 1.0];
pub const NEEDLE: [f32; 4] = [1.0, 0.35, 0.24, 1.0];

#[derive(Clone, Debug)]
pub struct Dial {
    pub rpm: f32,
    pub scale_rpm: f32,
    pub redline_rpm: f32,
    pub gear_text: String,
    pub speed_mph: f32,
    pub hp: f32,
    pub hp_color: [f32; 4],
    pub temp: f32,
    pub overheating: bool,
    pub boost: f32,
    pub boost_color: [f32; 4],
    pub nitrous: f32,
    pub nitrous_color: [f32; 4],
    pub nitrous_on: bool,
    pub abs: Option<bool>,
}

impl Default for Dial {
    fn default() -> Self {
        Dial { rpm: 0.0, scale_rpm: 8000.0, redline_rpm: 6500.0, gear_text: "N".into(), speed_mph: 0.0, hp: -1.0, hp_color: theme::GREEN, temp: -1.0, overheating: false, boost: -1.0, boost_color: [0.0, 0.0, 1.0, 1.0], nitrous: -1.0, nitrous_color: [0.63, 0.13, 0.94, 1.0], nitrous_on: false, abs: None }
    }
}

pub fn home_rect(screen: [f32; 2], gap: f32) -> [f32; 4] {
    let d = (screen[0].min(screen[1]) * super::minimap::MinimapCfg::default().size_frac).round();
    [screen[0] - gap - d, screen[1] - gap - d, d, d]
}

pub fn scale_for(redline: f32) -> f32 {
    ((redline + 1000.0) / 1000.0).ceil() * 1000.0
}

pub fn angle_at(frac: f32) -> f32 {
    SWEEP_START + SWEEP * frac.clamp(0.0, 1.0)
}

pub fn bezel_lit(hp: f32) -> usize {
    (hp.clamp(0.0, 1.0) * BEZEL_SEGMENTS as f32).round() as usize
}

pub fn pips_lit(nitrous: f32) -> usize {
    (nitrous.clamp(0.0, 1.0) * NITROUS_PIPS as f32 - 0.001).ceil() as usize
}

pub fn rim_color(temp: f32) -> [f32; 4] {
    let hot = if temp >= 0.0 { ((temp - 0.5) / 0.5).clamp(0.0, 1.0) } else { 0.0 };
    let (a, b, t) = ([0.08, 0.09, 0.07], [0.75, 0.04, 0.03], hot * hot);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

pub fn blink(seconds: f32) -> bool {
    (seconds * BLINK_HZ).rem_euclid(1.0) < 0.5
}

fn dot(out: &mut DrawList, c: [f32; 2], r: f32, color: [f32; 4]) {
    out.disc(c, r, color);
}

fn fill(out: &mut DrawList, lo: [f32; 2], hi: [f32; 2], color: [f32; 4], inside: impl Fn(f32, f32) -> bool) {
    let mut y = lo[1].floor();
    while y < hi[1].ceil() {
        let mut run: Option<f32> = None;
        let mut x = lo[0].floor();
        while x <= hi[0].ceil() {
            let on = inside(x + 0.5, y + 0.5);
            match (on, run) {
                (true, None) => run = Some(x),
                (false, Some(x0)) => {
                    out.solid(Rect::new(x0, y, x - x0, 1.0), color);
                    run = None;
                }
                _ => {}
            }
            x += 1.0;
        }
        if let Some(x0) = run {
            out.solid(Rect::new(x0, y, x - x0, 1.0), color);
        }
        y += 1.0;
    }
}

fn arc(out: &mut DrawList, c: [f32; 2], r: f32, from: f32, to: f32, w: f32, color: [f32; 4]) {
    let (lo, hi) = (from.min(to), from.max(to));
    let (inner, o) = ((r - w * 0.5).max(0.0), r + w * 0.5);
    let at = |a: f32, k: f32| [c[0] + a.cos() * k, c[1] + a.sin() * k];
    let quarter = (lo / (PI * 0.5)).ceil() as i32..=(hi / (PI * 0.5)).floor() as i32;
    let corners = [at(lo, inner), at(lo, o), at(hi, inner), at(hi, o)].into_iter().chain(quarter.map(|k| at(k as f32 * PI * 0.5, o)));
    let (mut bl, mut bh) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in corners {
        bl = [bl[0].min(p[0] - 1.0), bl[1].min(p[1] - 1.0)];
        bh = [bh[0].max(p[0] + 1.0), bh[1].max(p[1] + 1.0)];
    }
    let whole = hi - lo >= TAU;
    let inside = |x: f32, y: f32| {
        let (dx, dy) = (x - c[0], y - c[1]);
        let d = dx.hypot(dy);
        if (d - r).abs() > w * 0.5 {
            return false;
        }
        if whole {
            return true;
        }
        let mut a = dy.atan2(dx);
        while a < lo {
            a += TAU;
        }
        while a > lo + TAU {
            a -= TAU;
        }
        a <= hi
    };
    for y in bl[1].floor() as i32..bh[1].ceil() as i32 {
        let y = y as f32;
        for [from, to] in ring_spans(c, inner, o, y + 0.5) {
            let (from, to) = (from.max(bl[0]), to.min(bh[0]));
            if from < to {
                fill(out, [from, y], [to, y + 1.0], color, inside);
            }
        }
    }
}

fn ring_spans(c: [f32; 2], inner: f32, outer: f32, y: f32) -> impl Iterator<Item = [f32; 2]> {
    let half = |r: f32| (r * r - (y - c[1]).powi(2)).max(0.0).sqrt();
    let (far, near) = (half(outer) + 1.0, half(inner) - 1.0);
    let spans = if near > 2.0 { [Some([c[0] - far, c[0] - near]), Some([c[0] + near, c[0] + far])] } else { [Some([c[0] - far, c[0] + far]), None] };
    spans.into_iter().flatten()
}

fn abs_icon(out: &mut DrawList, c: [f32; 2], k: f32, color: [f32; 4]) {
    arc(out, c, 6.0 * k, 0.0, TAU, 2.0 * k, color);
    dot(out, c, 2.0 * k, color);
    for side in [0.0, PI] {
        arc(out, c, 10.0 * k, side - 0.8, side + 0.8, 2.0 * k, color);
    }
}

fn line(out: &mut DrawList, a: [f32; 2], b: [f32; 2], w: f32, color: [f32; 4]) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    let (ux, uy) = (dx / len, dy / len);
    let h = w * 0.5;
    let (x0, x1) = (a[0].min(b[0]) - h, a[0].max(b[0]) + h);
    let (y0, y1) = (a[1].min(b[1]) - h, a[1].max(b[1]) + h);
    fill(out, [x0, y0], [x1, y1], color, |x, y| {
        let (px, py) = (x - a[0], y - a[1]);
        let t = px * ux + py * uy;
        (0.0..=len).contains(&t) && (px * uy - py * ux).abs() <= h
    });
}

fn centred(out: &mut DrawList, font: &FontMetrics, s: &str, c: [f32; 2], mult: u32, color: [f32; 4]) {
    let (w, h) = (font.width(s, mult) + 4.0, font.height(mult));
    out.text_in(font, s, Rect::new(c[0] - w / 2.0, c[1] - h / 2.0, w, h), mult, color);
}

fn around(at: [f32; 2], w: f32, h: f32) -> Rect {
    Rect::new(at[0] - w / 2.0, at[1] - h / 2.0, w, h)
}

#[derive(Clone, Debug)]
pub struct Label {
    pub text: String,
    pub at: [f32; 2],
    pub ink: Rect,
    pub color: [f32; 4],
}

impl Label {
    fn new(font: &FontMetrics, text: &str, at: [f32; 2], mult: u32, color: [f32; 4]) -> Label {
        Label { text: text.into(), at, ink: around(at, font.ink_span(text, mult).1, font.cap_box(mult)[1]), color }
    }

    fn clear_of(&self, taken: &[Rect]) -> bool {
        taken.iter().all(|r| { let both = self.ink.intersect(r); both.w <= TOUCH || both.h <= TOUCH })
    }
}

fn text_mult(base: u32, k: f32) -> u32 {
    ((base as f32 * k).round() as u32).max(1)
}

impl Dial {
    pub fn readout_boxes(&self, size: f32, font: &FontMetrics) -> Vec<Rect> {
        let k = size / SIZE;
        let (label, gear) = (text_mult(1, k), text_mult(3, k));
        let mut boxes = vec![
            around([0.0, 50.0 * k], font.ink_span(SPEED_SLOT, label).1, font.cap_box(label)[1]),
            around([0.0, 2.0 * k], font.ink_span(&self.gear_text, gear).1, font.cap_box(gear)[1]),
        ];
        if self.abs.is_some() {
            boxes.push(around(ABS_OFFSET.map(|v| v * k), ABS_W * k, ABS_H * k));
        }
        boxes
    }

    pub fn labels(&self, size: f32, font: &FontMetrics, seconds: f32) -> Vec<Label> {
        let k = size / SIZE;
        let (r, mult) = (RADIUS * k, text_mult(1, k));
        let top = [0.0, -50.0 * k];
        let mut taken = self.readout_boxes(size, font);
        let mut shown = vec![];
        let mut add = |l: Label| {
            if l.clear_of(&taken) {
                taken.push(l.ink);
                shown.push(l);
            }
        };
        if self.overheating {
            add(Label::new(font, "HOT", top, mult, if blink(seconds) { theme::RED } else { theme::GOLD }));
        }
        if self.boost >= 0.0 {
            add(Label::new(font, "BOOST", [0.0, r - 24.0 * k], mult, theme::INK_DIM));
        }
        let thousands = (self.scale_rpm / 1000.0).round() as i32;
        for n in (0..=thousands).step_by(if thousands <= 10 { 1 } else { 2 }) {
            let a = angle_at(n as f32 / thousands as f32);
            let red = n as f32 * 1000.0 >= self.redline_rpm;
            add(Label::new(font, &n.to_string(), [a.cos() * (r - 31.0 * k), a.sin() * (r - 31.0 * k)], mult, if red { theme::RED } else { theme::INK }));
        }
        if !self.overheating {
            add(Label::new(font, "X1000", top, mult, theme::MUTED));
        }
        shown
    }

    pub fn paint(&self, origin: [f32; 2], size: f32, font: &FontMetrics, seconds: f32, out: &mut DrawList) {
        let k = size / SIZE;
        let c = [origin[0] + size / 2.0, origin[1] + size / 2.0];
        let r = RADIUS * k;
        let (label, gear) = (text_mult(1, k), text_mult(3, k));
        let rim = rim_color(self.temp);
        for i in 0..6 {
            let t = i as f32 / 5.0;
            let col = [rim[0] * (1.0 - t), rim[1] * (1.0 - t), rim[2] * (1.0 - t), 1.0];
            let kk = (r + 3.0 * k) * (1.0 - 0.4 * t);
            dot(out, c, kk, col);
        }
        if self.hp >= 0.0 {
            let lit = bezel_lit(self.hp);
            let step = TAU / BEZEL_SEGMENTS as f32;
            for i in 0..BEZEL_SEGMENTS {
                let a = PI * 0.5 + i as f32 * step + 0.02;
                arc(out, c, r + BEZEL_W * k, a, a + step - 0.035, BEZEL_LIT_W * k, if i < lit { self.hp_color } else { DEAD_BEZEL });
            }
        }
        arc(out, c, r + 3.0 * k, 0.0, TAU, 2.0 * k, theme::LINE);
        let red_from = (self.redline_rpm / self.scale_rpm).clamp(0.0, 1.0);
        arc(out, c, r - 5.0 * k, angle_at(red_from), angle_at(1.0), 5.0 * k, theme::RED);
        let thousands = (self.scale_rpm / 1000.0).round() as i32;
        for i in 0..=thousands * 2 {
            let a = angle_at(i as f32 / (thousands as f32 * 2.0));
            let (cs, sn) = (a.cos(), a.sin());
            let major = i % 2 == 0;
            let inner = r - if major { 15.0 * k } else { 9.0 * k };
            line(out, [c[0] + cs * inner, c[1] + sn * inner], [c[0] + cs * (r - 2.0 * k), c[1] + sn * (r - 2.0 * k)], if major { 2.0 } else { 1.0 } * k, if major { theme::INK } else { theme::MUTED });
        }
        if self.boost >= 0.0 {
            let (from, to) = (0.75 * PI - 0.1, 0.25 * PI + 0.1);
            let v = self.boost.clamp(0.0, 1.0);
            arc(out, c, r - 6.0 * k, to, from, 7.0 * k, OFF);
            if v > 0.001 {
                arc(out, c, r - 6.0 * k, from, from - (from - to) * v, 7.0 * k, self.boost_color);
            }
        }
        for l in self.labels(size, font, seconds) {
            centred(out, font, &l.text, [c[0] + l.at[0], c[1] + l.at[1]], label, l.color);
        }
        let a = angle_at(self.rpm / self.scale_rpm);
        let d = [a.cos(), a.sin()];
        line(out, [c[0] + d[0] * 44.0 * k, c[1] + d[1] * 44.0 * k], [c[0] + d[0] * (r - 10.0 * k), c[1] + d[1] * (r - 10.0 * k)], 4.0 * k, NEEDLE);
        if self.nitrous >= 0.0 {
            let lit = pips_lit(self.nitrous);
            for i in 0..NITROUS_PIPS {
                let a = -PI * 0.5 + i as f32 * TAU / NITROUS_PIPS as f32;
                let on = i < lit;
                let col = if on { self.nitrous_color } else { [self.nitrous_color[0] * 0.25, self.nitrous_color[1] * 0.25, self.nitrous_color[2] * 0.25, 1.0] };
                dot(out, [c[0] + a.cos() * PIP_RING * k, c[1] + a.sin() * PIP_RING * k], if on && self.nitrous_on { 5.0 } else { 4.0 } * k, col);
            }
        }
        if let Some(active) = self.abs {
            abs_icon(out, [c[0] + ABS_OFFSET[0] * k, c[1] + ABS_OFFSET[1] * k], k, if active { theme::GOLD } else { ABS_IDLE });
        }
        centred(out, font, &self.gear_text, [c[0], c[1] + 2.0 * k], gear, theme::INK);
        let speed = format!("{:.0}", self.speed_mph);
        let x = (c[0] - font.width(SPEED_SLOT, label) / 2.0).round();
        let y = (c[1] + 50.0 * k - font.height(label) / 2.0).round();
        for (s, left) in [(speed.as_str(), x + font.width("000", label) - font.width(&speed, label)), ("MPH", x + font.width("000 ", label))] {
            out.text(font, s, left.round(), y, label, theme::INK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_covers_exactly_the_pixels_in_its_band_and_angle() {
        let c = [60.3, 58.8];
        for (r, w) in [(1.5, 3.0), (4.0, 2.0), (6.0, 2.0), (20.0, 7.0), (47.5, 1.0), (50.0, 9.0)] {
            for (from, to) in [(0.0, TAU), (0.4, 0.5), (2.3, 0.8), (SWEEP_START, SWEEP_START + SWEEP), (PI - 0.8, PI + 0.8), (6.0, 7.5)] {
                let mut out = DrawList::default();
                arc(&mut out, c, r, from, to, w, theme::INK);
                let mut painted = vec![0; 120 * 120];
                for q in &out.quads {
                    for x in 0..q.rect[2] as usize {
                        painted[q.rect[1] as usize * 120 + q.rect[0] as usize + x] += 1;
                    }
                }
                let (lo, hi) = (f32::min(from, to), f32::max(from, to));
                for (i, &times) in painted.iter().enumerate() {
                    let (dx, dy) = ((i % 120) as f32 + 0.5 - c[0], (i / 120) as f32 + 0.5 - c[1]);
                    let in_angle = hi - lo >= TAU || (dy.atan2(dx) - lo).rem_euclid(TAU) <= hi - lo;
                    let expected = (dx.hypot(dy) - r).abs() <= w * 0.5 && in_angle;
                    assert_eq!(times, expected as i32, "radius {r}, width {w}, {from} to {to}, pixel {dx} {dy} from the centre");
                }
            }
        }
    }
}
