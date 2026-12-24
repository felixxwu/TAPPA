//! The victory screen of a run won against a car the player didn't own: the opponent's car becomes theirs.

use super::common::PANEL_GAP;
use super::panels::{centred, columns, ease, fade, lines, panel, preview_scale, Line};
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Gift {
    pub car: String,
    pub name: String,
    pub beat: String,
    pub lines: Vec<(String, String, Color)>,
}

const RAYS: usize = 16;
const RAY_HALF: f32 = 0.09;
const CONFETTI: usize = 70;
const POP_AT_S: f32 = 0.45;
const POP_S: f32 = 0.5;
const CONFETTI_S: f32 = 1.8;
const MAX_SCALE: f32 = 3.0;
const STACK_BELOW: f32 = 700.0;
const COLOURS: [Color; 4] = [theme::GOLD, theme::GREEN, theme::RED, theme::INK];

fn spring(t: f32, start: f32, length: f32) -> f32 {
    let x = ((t - start) / length).clamp(0.0, 1.0);
    1.0 + 2.7 * (x - 1.0).powi(3) + 1.7 * (x - 1.0).powi(2)
}

pub fn layout(area: Rect, lines: usize) -> [Rect; 2] {
    if area.w >= STACK_BELOW {
        return columns(area, [2.0, 1.0]);
    }
    let low = 70.0 + lines as f32 * 26.0;
    [Rect::new(area.x, area.y, area.w, area.h - low - PANEL_GAP), Rect::new(area.x, area.bottom() - low, area.w, low)]
}

pub fn paint(g: &Gift, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let [prize, totals] = layout(area, g.lines.len());
    let inner = panel(out, font, prize, "Yours to keep");
    let name_h = font.height(theme::TITLE);
    let slot = Rect::new(inner.x, inner.y, inner.w, inner.h - name_h - 8.0);
    let c = slot.center().map(f32::round);
    let scale = preview_scale(slot).min(MAX_SCALE);
    let size = ui::PREVIEW_PX * scale;
    let grow = ease(t, POP_AT_S - 0.1, 0.6);
    let glass = Rect::new(prize.x + 2.0, prize.y + 26.0, prize.w - 4.0, prize.h - 28.0);
    out.clipped(glass, |out| {
        for i in 0..RAYS {
            let a = i as f32 / RAYS as f32 * std::f32::consts::TAU + t * 0.35;
            let r = prize.w * 0.7 * grow;
            let p = |a: f32| [c[0] + a.cos() * r, c[1] + a.sin() * r];
            out.triangle([c, p(a - RAY_HALF), p(a + RAY_HALF)], fade(theme::GOLD, if i % 2 == 0 { 0.2 } else { 0.1 }));
        }
    });
    if t >= POP_AT_S {
        let k = ((scale * spring(t, POP_AT_S, POP_S) * 2.0).round() / 2.0).clamp(0.5, scale);
        out.car_preview_big(&g.car, c, k, [1.0, 1.0, 1.0, ease(t, POP_AT_S, 0.2)]);
    }
    centred(out, font, &g.name, inner, inner.bottom() - name_h, theme::TITLE, fade(theme::INK, ease(t, POP_AT_S + 0.3, 0.3)));
    let rows: Vec<Line> = g.lines.iter().enumerate().map(|(i, (label, value, color))| Line::new(label, value.clone(), *color, POP_AT_S + 0.7 + i as f32 * 0.1)).collect();
    let body = panel(out, font, totals, "This run");
    lines(out, font, body, &rows, t);
    let age = t - POP_AT_S;
    if (0.0..CONFETTI_S).contains(&age) {
        for i in 0..CONFETTI {
            let spread = |m: f32| (i as f32 * m).fract();
            let (angle, speed) = (spread(0.618) * std::f32::consts::TAU, 150.0 + spread(0.414) * size.max(380.0));
            let x = c[0] + angle.cos() * speed * age;
            let py = c[1] + angle.sin() * speed * age - 120.0 * age + 420.0 * age * age;
            let s = 5.0 + spread(0.732) * 7.0;
            let flip = (age * 10.0 + i as f32).cos().abs().max(0.25);
            out.solid(Rect::new((x - s * flip * 0.5).round(), py.round(), (s * flip).round(), s.round()), fade(COLOURS[i % COLOURS.len()], 1.0 - age / CONFETTI_S));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pop_settles_at_full_size() {
        assert!((spring(10.0, 0.0, 1.0) - 1.0).abs() < 1e-6);
        assert!(spring(0.0, 0.0, 1.0).abs() < 1e-6);
    }
}
