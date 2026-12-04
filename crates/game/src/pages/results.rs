//! The stage-cleared screen's picture: the pay counts in line by line over the run menu, then bursts into coins. The page itself only has Continue.

use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

/// What the screen shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    pub title: String,
    pub time: String,
    /// Each source of pay and what it earned.
    pub lines: Vec<(&'static str, i64)>,
    /// The purse with this stage's pay already in it.
    pub purse: i64,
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

/// 0 before `start`, easing out to 1 `length` seconds later.
fn ease(t: f32, start: f32, length: f32) -> f32 {
    let x = ((t - start) / length).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

fn fade(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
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
    y += line_h + 10.0;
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
    centred(out, &format!("Purse \u{a3}{}", purse.round() as i64), y, theme::BODY, fade(theme::INK, k));
}
