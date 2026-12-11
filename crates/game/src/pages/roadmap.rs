//! The run's roadmap, shown full screen before each stage: the stages as numbered stops on a grid.

use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Roadmap {
    pub stages: usize,
    pub done: usize,
    pub retries: i64,
    pub opponent: String,
}

pub const COLS: usize = 3;
const STOP_R: f32 = 30.0;
const ROAD_W: f32 = 10.0;
const DRAW_S: f32 = 0.8;

pub fn cell(i: usize) -> (usize, usize) {
    let row = i / COLS;
    let along = i % COLS;
    let col = if row % 2 == 0 { along } else { COLS - 1 - along };
    (col, row)
}

fn fade(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

fn ease(t: f32, start: f32, length: f32) -> f32 {
    let x = ((t - start) / length).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

pub fn paint(m: &Roadmap, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    if m.stages == 0 {
        return;
    }
    let mid = (area.x + area.w * 0.5).round();
    let k = ease(t, 0.0, 0.3);
    let centred = |out: &mut DrawList, s: &str, y: f32, mult: u32, c: Color| out.shadowed_text(font, s, (mid - font.width(s, mult) * 0.5).round(), y.round(), mult, c);
    let mut y = (area.y + area.h * 0.05).round();
    let current = m.done + 1;
    centred(out, &format!("Stage {current} of {} vs {}", m.stages, m.opponent), y - (1.0 - k) * 30.0, theme::TITLE, fade(theme::GOLD, k));
    y += font.height(theme::TITLE) + 6.0;
    let left = m.stages - m.done;
    let sub = format!("{} cleared   {} to go   Retries {}", m.done, left, m.retries);
    centred(out, &sub, y, theme::BODY, fade(theme::INK, ease(t, 0.15, 0.25)));
    y += font.height(theme::BODY) + 24.0;
    let rows = m.stages.div_ceil(COLS);
    let bottom = area.y + area.h - 110.0;
    let step = ((bottom - y) / rows as f32).min(area.w * 0.8 / COLS as f32).min(200.0).max(STOP_R * 2.5);
    let x0 = mid - step * COLS as f32 * 0.5;
    let at = |i: usize| {
        let (c, r) = cell(i);
        [(x0 + (c as f32 + 0.5) * step).round(), (y + (r as f32 + 0.5) * step).round()]
    };
    let drawn = ease(t, 0.3, DRAW_S) * m.done as f32;
    for i in 0..m.stages - 1 {
        let (a, b) = (at(i), at(i + 1));
        let leg = |out: &mut DrawList, frac: f32, c: Color| {
            let e = [a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac];
            let (x, w) = (a[0].min(e[0]) - ROAD_W * 0.5, (a[0] - e[0]).abs() + ROAD_W);
            let (yy, h) = (a[1].min(e[1]) - ROAD_W * 0.5, (a[1] - e[1]).abs() + ROAD_W);
            out.solid(Rect::new(x.round(), yy.round(), w.round(), h.round()), c);
        };
        leg(out, 1.0, fade(theme::MUTED, k));
        let lit = (drawn - i as f32).clamp(0.0, 1.0);
        if lit > 0.0 {
            leg(out, lit, fade(theme::GREEN, k));
        }
    }
    let pulse = 1.0 + 0.12 * (t * 4.0).sin().max(0.0);
    for i in 0..m.stages {
        let p = at(i);
        let n = i + 1;
        let reached = (drawn - i as f32) >= 0.0;
        let (ring, fill, ink, r) = if n <= m.done {
            (theme::GREEN, theme::GREEN, theme::BLACK, STOP_R)
        } else if n == current {
            (theme::GOLD, if reached { theme::GOLD } else { theme::BLACK }, theme::BLACK, STOP_R * if reached { pulse } else { 1.0 })
        } else {
            (theme::MUTED, [0.08, 0.09, 0.07, 1.0], theme::INK_DIM, STOP_R)
        };
        let pop = ease(t, 0.05 * i as f32, 0.25);
        out.disc(p, (r + 5.0) * pop, fade(theme::SHADOW, k * 0.6));
        out.disc(p, (r + 4.0) * pop, fade(ring, k));
        out.disc(p, r * pop, fade(fill, k));
        let s = n.to_string();
        out.text(font, &s, (p[0] - font.width(&s, theme::BODY) * 0.5).round(), (p[1] - font.height(theme::BODY) * 0.5).round(), theme::BODY, fade(ink, k * pop));
        if n == m.stages {
            paint_flag(out, [p[0] + r + 6.0, p[1] - r - 16.0], k);
        }
    }
}

fn paint_flag(out: &mut DrawList, at: [f32; 2], k: f32) {
    let sq = 6.0;
    out.solid(Rect::new(at[0], at[1], 3.0, 40.0), fade(theme::INK, k));
    for r in 0..3 {
        for c in 0..4 {
            let col = if (r + c) % 2 == 0 { theme::INK } else { theme::BLACK };
            out.solid(Rect::new(at[0] + 3.0 + c as f32 * sq, at[1] + r as f32 * sq, sq, sq), fade(col, k));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_start_top_left_and_snake_down_one_step_at_a_time() {
        assert_eq!(cell(0), (0, 0));
        for i in 0..20 {
            let ((c0, r0), (c1, r1)) = (cell(i), cell(i + 1));
            assert_eq!(c0.abs_diff(c1) + r0.abs_diff(r1), 1, "stop {i} to {} is one cell", i + 1);
            assert!(c0 < COLS && r1 >= r0);
        }
    }
}
