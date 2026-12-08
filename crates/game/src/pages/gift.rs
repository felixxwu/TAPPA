//! The victory screen of a run won against a car you didn't own: the opponent's car is the player's. Gold rays turn behind the
//! car's own spinning 3D picture (the car preview strip, drawn larger), which pops in with a burst of confetti; the title,
//! the car's name and the run's totals drop in above and below. The page itself only has its two buttons.

use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

/// What the screen shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Gift {
    /// The won car's catalogue id (its picture) and name.
    pub car: String,
    pub name: String,
    /// Who was beaten ("You beat the …"), and the run's totals under the car with their colours.
    pub beat: String,
    pub lines: Vec<(String, Color)>,
}

const RAYS: usize = 16;
const CONFETTI: usize = 70;
const POP_AT_S: f32 = 0.45;
const POP_S: f32 = 0.5;
const CONFETTI_S: f32 = 1.8;
/// Most the car picture is scaled up, and the share of the screen's height it may fill.
const MAX_SCALE: f32 = 3.0;
const HEIGHT_SHARE: f32 = 0.5;
const COLOURS: [Color; 4] = [theme::GOLD, theme::GREEN, theme::RED, theme::INK];

fn ease(t: f32, start: f32, length: f32) -> f32 {
    let x = ((t - start) / length).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

/// Overshoots a little before settling at 1, for the car's pop.
fn spring(t: f32, start: f32, length: f32) -> f32 {
    let x = ((t - start) / length).clamp(0.0, 1.0);
    1.0 + 2.7 * (x - 1.0).powi(3) + 1.7 * (x - 1.0).powi(2)
}

fn fade(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

/// How many times its size the car picture is drawn in `area`, half steps so its pixels stay even on a doubled UI.
pub fn car_scale(area: Rect) -> f32 {
    ((area.h * HEIGHT_SHARE / ui::PREVIEW_PX * 2.0).floor() / 2.0).clamp(1.0, MAX_SCALE)
}

/// Paints the screen `t` seconds after it opened, in `area` above the button.
pub fn paint(g: &Gift, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let mid = (area.x + area.w * 0.5).round();
    let centred = |out: &mut DrawList, s: &str, y: f32, mult: u32, c: Color| out.shadowed_text(font, s, (mid - font.width(s, mult) * 0.5).round(), y.round(), mult, c);
    let k = ease(t, 0.0, 0.35);
    let mut y = (area.y + area.h * 0.05).round();
    centred(out, "Victory", y - (1.0 - k) * 40.0, theme::TITLE, fade(theme::GOLD, k));
    y += font.height(theme::TITLE) + 6.0;
    centred(out, &g.beat, y, theme::BODY, fade(theme::GREEN, ease(t, 0.2, 0.3)));
    y += font.height(theme::BODY) + 10.0;
    let line_h = font.height(theme::BODY) + 4.0;
    let scale = car_scale(Rect::new(area.x, area.y, area.w, (area.h - line_h * g.lines.len() as f32).max(0.0)));
    let size = ui::PREVIEW_PX * scale;
    let c = [mid, (y + size * 0.5).round()];
    // Slowly turning rays behind the car, grown in with the pop.
    let grow = ease(t, POP_AT_S - 0.1, 0.6);
    if grow > 0.0 {
        for i in 0..RAYS {
            let a = i as f32 / RAYS as f32 * std::f32::consts::TAU + t * 0.35;
            let width = 0.09;
            let r = size * 0.75 * grow;
            let p = |a: f32, r: f32| [c[0] + a.cos() * r, c[1] + a.sin() * r];
            let tint = if i % 2 == 0 { theme::GOLD } else { [1.0, 0.95, 0.7, 1.0] };
            out.triangle([c, p(a - width, r), p(a + width, r)], fade(tint, 0.22 * grow));
        }
        out.disc(c, size * 0.32 * grow, fade(theme::GOLD, 0.12 * grow));
    }
    let pop = spring(t, POP_AT_S, POP_S);
    if t >= POP_AT_S {
        // The car's own spinning picture, popping up to full size (in whole steps, so its pixels stay square).
        let k = (scale * pop).round().max(1.0);
        out.car_preview_big(&g.car, c, k, [1.0, 1.0, 1.0, ease(t, POP_AT_S, 0.2)]);
    }
    let age = t - POP_AT_S;
    if (0.0..CONFETTI_S).contains(&age) {
        for i in 0..CONFETTI {
            let spread = |m: f32| (i as f32 * m).fract();
            let (angle, speed) = (spread(0.618) * std::f32::consts::TAU, 150.0 + spread(0.414) * 380.0);
            let x = c[0] + angle.cos() * speed * age;
            let py = c[1] + angle.sin() * speed * age - 120.0 * age + 420.0 * age * age;
            let s = 5.0 + spread(0.732) * 7.0;
            let flip = (age * 10.0 + i as f32).cos().abs().max(0.25);
            out.solid(Rect::new((x - s * flip * 0.5).round(), py.round(), (s * flip).round(), s.round()), fade(COLOURS[i % COLOURS.len()], 1.0 - age / CONFETTI_S));
        }
    }
    let ny = c[1] + size * 0.5 + 8.0;
    let nk = ease(t, POP_AT_S + 0.3, 0.3);
    centred(out, &g.name, ny + (1.0 - nk) * 20.0, theme::TITLE, fade(theme::INK, nk));
    let mut ly = ny + font.height(theme::TITLE) + 4.0;
    centred(out, "Yours to keep", ly, theme::BODY, fade(theme::GREEN, ease(t, POP_AT_S + 0.5, 0.3)));
    ly += line_h + 8.0;
    for (i, (text, colour)) in g.lines.iter().enumerate() {
        centred(out, text, ly + line_h * i as f32, theme::BODY, fade(*colour, ease(t, POP_AT_S + 0.7 + i as f32 * 0.1, 0.3)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_car_is_drawn_in_half_steps_that_fit_the_screen() {
        for h in [300.0, 720.0, 1440.0] {
            let k = car_scale(Rect::new(0.0, 0.0, 1280.0, h));
            assert_eq!(k * 2.0, (k * 2.0).round());
            assert!(k >= 1.0 && (k == 1.0 || ui::PREVIEW_PX * k <= h * HEIGHT_SHARE));
        }
    }

    #[test]
    fn the_pop_settles_at_full_size() {
        assert!((spring(10.0, 0.0, 1.0) - 1.0).abs() < 1e-6);
        assert!(spring(0.0, 0.0, 1.0).abs() < 1e-6);
    }
}
