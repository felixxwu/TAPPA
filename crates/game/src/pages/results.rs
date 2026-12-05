//! The stage-cleared screen's picture: the pay counts in line by line over the run menu, then bursts into coins; then the XP
//! bar fills by as much, with a burst and a skill point at each level gained. The page itself only has Continue.

use crate::world_systems::run::levels::Curve;
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

/// What the screen shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    pub title: String,
    pub time: String,
    /// Seconds of head start the next stage gives (what the target was beaten by); 0 shows nothing.
    pub head_start: f64,
    /// Each source of pay and what it earned.
    pub lines: Vec<(&'static str, i64)>,
    /// The purse with this stage's pay already in it.
    pub purse: i64,
    pub xp: Option<XpGain>,
}

/// The XP the stage gave: the bar fills from `from` by `gained` along `curve`.
#[derive(Clone, Debug, PartialEq)]
pub struct XpGain {
    pub from: i64,
    pub gained: i64,
    pub curve: Curve,
    pub points_per_level: i64,
}

impl XpGain {
    /// How far through the fill (0 to 1) each level is reached, in order.
    pub fn level_ups(&self) -> Vec<f32> {
        let start = self.curve.progress(self.from);
        let mut out = vec![];
        let (mut at, mut level) = (self.from - start.into, start.level);
        loop {
            at += self.curve.need(level);
            level += 1;
            if at > self.from + self.gained || self.gained <= 0 || out.len() > 99 {
                return out;
            }
            out.push((at - self.from) as f32 / self.gained as f32);
        }
    }
}

impl Results {
    pub fn total(&self) -> i64 {
        self.lines.iter().map(|l| l.1).sum()
    }
}

const FIRST_S: f32 = 0.35;
const LINE_GAP_S: f32 = 0.3;
const COUNT_S: f32 = 0.5;
const TOTAL_COUNT_S: f32 = 0.9;
const BURST_S: f32 = 1.1;
const COINS: usize = 60;
const WIDTH: f32 = 520.0;
/// The XP bar: when it starts after the money lands, how long it takes to fill, and its height.
const XP_DELAY_S: f32 = 0.35;
const XP_FILL_S: f32 = 1.6;
const BAR_H: f32 = 18.0;
/// A level-up: its rays' life, how many, and the "Level up" text's pop.
const RAYS_S: f32 = 0.9;
const RAYS: usize = 24;
const POP_S: f32 = 0.35;

/// 0 before `start`, easing out to 1 `length` seconds later.
fn ease(t: f32, start: f32, length: f32) -> f32 {
    let x = ((t - start) / length).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

fn fade(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

/// "+10.0s head start next stage".
pub fn head_start_text(s: f64) -> String {
    format!("+{s:.1}s head start next stage")
}

/// The fill's progress at `x` (0 to 1) of its time: eased out, as the pay counts.
fn fill_ease(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// The time fraction at which `fill_ease` reaches `k`.
fn fill_time(k: f32) -> f32 {
    1.0 - (1.0 - k.clamp(0.0, 1.0)).cbrt()
}

fn counted(v: i64, k: f32) -> String {
    format!("\u{a3}{}", (v as f64 * k as f64).round() as i64)
}

/// Paints the screen `t` seconds after it opened, centred in `area`'s upper part.
pub fn paint(r: &Results, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let mid = (area.x + area.w * 0.5).round();
    let left = (mid - WIDTH * 0.5).round();
    let mut y = (area.y + area.h * 0.06).round();
    let centred = |out: &mut DrawList, s: &str, y: f32, mult: u32, c: Color| out.shadowed_text(font, s, (mid - font.width(s, mult) * 0.5).round(), y.round(), mult, c);
    let (line_h, big_h) = (font.height(theme::BODY) + 12.0, font.height(3));
    let k = ease(t, 0.0, 0.3);
    centred(out, &r.title, y - (1.0 - k) * 30.0, theme::TITLE, fade(theme::GOLD, k));
    y += font.height(theme::TITLE) + 8.0;
    centred(out, &r.time, y, theme::BODY, fade(theme::INK, ease(t, 0.15, 0.25)));
    y += line_h;
    if r.head_start > 0.0 {
        centred(out, &head_start_text(r.head_start), y, theme::BODY, fade(theme::GREEN, ease(t, 0.25, 0.25)));
        y += line_h;
    }
    y += 10.0;
    for (i, (name, v)) in r.lines.iter().enumerate() {
        let start = FIRST_S + i as f32 * LINE_GAP_S;
        let k = ease(t, start, 0.25);
        if k > 0.0 {
            let slide = ((1.0 - k) * 60.0).round();
            out.solid(Rect::new(left - slide, y - 4.0, WIDTH, line_h - 4.0), fade(theme::PANEL_DIM, k));
            out.shadowed_text(font, name, left + 12.0 - slide, y, theme::BODY, fade(theme::INK, k));
            let value = counted(*v, ease(t, start, COUNT_S));
            let color = if *v > 0 { theme::GREEN } else { theme::INK_DIM };
            out.shadowed_text(font, &value, (left + WIDTH - 12.0 - font.width(&value, theme::BODY) - slide).round(), y, theme::BODY, fade(color, k));
        }
        y += line_h;
    }
    let total_at = FIRST_S + r.lines.len() as f32 * LINE_GAP_S + 0.2;
    let done = total_at + TOTAL_COUNT_S;
    let k = ease(t, total_at, 0.2);
    y += 10.0;
    let total_y = y;
    let age = t - done;
    if r.total() > 0 && (0.0..BURST_S).contains(&age) {
        for i in 0..COINS {
            // Scattered but repeatable: a different multiple of an irrational step for each quality.
            let spread = |m: f32| (i as f32 * m).fract();
            let (angle, speed) = (spread(0.618) * std::f32::consts::TAU, 120.0 + spread(0.414) * 320.0);
            let x = mid + angle.cos() * speed * age * 1.4;
            let py = total_y + big_h * 0.5 + angle.sin() * speed * age - 160.0 * age + 480.0 * age * age;
            let size = 6.0 + spread(0.732) * 8.0;
            let flip = (age * 12.0 + i as f32).cos().abs().max(0.2);
            out.solid(Rect::new((x - size * flip * 0.5).round(), py.round(), (size * flip).round(), size.round()), fade(theme::GOLD, 1.0 - age / BURST_S));
        }
    }
    if k > 0.0 {
        // A short bounce as the count lands.
        let hop = if t > done && t < done + 0.3 { ((t - done) / 0.3 * std::f32::consts::PI).sin() * 12.0 } else { 0.0 };
        centred(out, &format!("+{}", counted(r.total(), ease(t, total_at, TOTAL_COUNT_S))), y - hop, 3, fade(theme::GOLD, k));
    }
    y += big_h + 8.0;
    let before = r.purse - r.total();
    let purse = before as f64 + r.total() as f64 * ease(t, done, COUNT_S) as f64;
    centred(out, &format!("Money \u{a3}{}", purse.round() as i64), y, theme::BODY, fade(theme::INK, k));
    if let Some(xp) = &r.xp {
        paint_xp(xp, t - done - COUNT_S - XP_DELAY_S, [mid, y + line_h + 18.0], font, out);
    }
}

/// The level panel `t` seconds after it starts: the level, the bar filling with the stage's XP, and a burst at each level gained.
fn paint_xp(xp: &XpGain, t: f32, at: [f32; 2], font: &FontMetrics, out: &mut DrawList) {
    let k = ease(t, 0.0, 0.25);
    if k <= 0.0 {
        return;
    }
    let [mid, top] = at;
    let left = (mid - WIDTH * 0.5).round();
    let slide = ((1.0 - k) * 40.0).round();
    let body_h = font.height(theme::BODY);
    let panel_h = body_h * 2.0 + BAR_H + 30.0;
    let y = top + slide;
    out.solid(Rect::new(left, y, WIDTH, panel_h), fade(theme::PANEL_DIM, k));
    let fill = fill_ease((t - 0.2) / XP_FILL_S);
    let shown = xp.from + (xp.gained as f64 * fill as f64).round() as i64;
    let p = xp.curve.progress(shown);
    let ups = xp.level_ups();
    // Seconds since the latest level reached so far.
    let since = ups.iter().map(|&u| t - 0.2 - fill_time(u) * XP_FILL_S).filter(|&s| s >= 0.0).fold(None, |a: Option<f32>, s| Some(a.map_or(s, |a| a.min(s))));
    let pop = since.map_or(0.0, |s| if s < POP_S { (s / POP_S * std::f32::consts::PI).sin() * 6.0 } else { 0.0 });
    let level = format!("Level {}", p.level);
    let lit = since.is_some();
    out.shadowed_text(font, &level, left + 12.0, (y + 8.0 - pop).round(), theme::BODY, fade(if lit { theme::GOLD } else { theme::INK }, k));
    let gained = format!("+{} XP", (xp.gained as f64 * fill as f64).round() as i64);
    out.shadowed_text(font, &gained, (left + WIDTH - 12.0 - font.width(&gained, theme::BODY)).round(), (y + 8.0).round(), theme::BODY, fade(theme::GREEN, k));
    let bar = Rect::new(left + 12.0, (y + 14.0 + body_h).round(), WIDTH - 24.0, BAR_H);
    out.solid(bar, fade(theme::BLACK, k * 0.7));
    let flash = since.map_or(0.0, |s| (1.0 - s / RAYS_S).max(0.0));
    let colour = [theme::GREEN[0] + (theme::GOLD[0] - theme::GREEN[0]) * flash, theme::GREEN[1] + (theme::GOLD[1] - theme::GREEN[1]) * flash, theme::GREEN[2] + (theme::GOLD[2] - theme::GREEN[2]) * flash, 1.0];
    out.solid(Rect::new(bar.x, bar.y, (bar.w * p.fraction()).round(), bar.h), fade(colour, k));
    // A light band along the top edge, so the bar reads as a lit tube.
    out.solid(Rect::new(bar.x, bar.y, (bar.w * p.fraction()).round(), 4.0), fade([1.0, 1.0, 1.0, 0.25], k));
    let need = format!("{} / {} XP", p.into, p.need);
    out.shadowed_text(font, &need, (mid - font.width(&need, theme::BODY) * 0.5).round(), (bar.y + BAR_H + 6.0).round(), theme::BODY, fade(theme::INK_DIM, k));
    let Some(s) = since else { return };
    let gotten = ups.iter().filter(|&&u| t - 0.2 - fill_time(u) * XP_FILL_S >= 0.0).count() as i64;
    if s < RAYS_S {
        // Rays out from the level number, fading as they go.
        let c = [left + 12.0 + font.width(&level, theme::BODY) * 0.5, y + 8.0 + body_h * 0.5];
        for i in 0..RAYS {
            let a = i as f32 / RAYS as f32 * std::f32::consts::TAU + s * 1.5;
            let r = 18.0 + s * 160.0 + (i % 3) as f32 * 10.0;
            let size = (8.0 - s * 6.0).max(2.0);
            out.solid(Rect::new((c[0] + a.cos() * r - size * 0.5).round(), (c[1] + a.sin() * r - size * 0.5).round(), size.round(), size.round()), fade(theme::GOLD, (1.0 - s / RAYS_S) * k));
        }
    }
    let up_k = ease(s, 0.0, 0.2);
    let text = if gotten > 1 { format!("Level up x{gotten}!") } else { "Level up!".to_string() };
    let hop = if s < POP_S { (s / POP_S * std::f32::consts::PI).sin() * 12.0 } else { 0.0 };
    let ty = y + panel_h + 10.0;
    out.shadowed_text(font, &text, (mid - font.width(&text, 3) * 0.5).round(), (ty - hop).round(), 3, fade(theme::GOLD, up_k));
    let points = crate::world_systems::run::game::points_text(gotten * xp.points_per_level);
    let sub = format!("+{points} to spend");
    out.shadowed_text(font, &sub, (mid - font.width(&sub, theme::BODY) * 0.5).round(), (ty + font.height(3) + 4.0).round(), theme::BODY, fade(theme::INK, up_k));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain(from: i64, gained: i64) -> XpGain {
        XpGain { from, gained, curve: Curve { base: 100.0, growth: 2.0 }, points_per_level: 1 }
    }

    #[test]
    fn level_ups_fall_where_the_fill_crosses_each_level() {
        assert!(gain(0, 50).level_ups().is_empty());
        assert_eq!(gain(50, 100).level_ups(), vec![0.5]);
        // 100 to level 2, then 200 more to level 3.
        assert_eq!(gain(0, 300).level_ups(), vec![1.0 / 3.0, 1.0]);
        assert!(gain(0, 0).level_ups().is_empty());
    }

    #[test]
    fn the_fill_time_undoes_the_ease() {
        for k in [0.0, 0.2, 0.5, 0.9, 1.0] {
            assert!((fill_ease(fill_time(k)) - k).abs() < 1e-4);
        }
    }
}
