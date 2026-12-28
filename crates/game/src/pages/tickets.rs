//! The speeding tickets of a stage: one tile per trap, a light one for each ticket won and a dark one for each trap missed.

use super::panels::{ease, fade};
use crate::world_systems::run::speed_traps::{Passed, Trap};
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Tickets {
    pub traps: Vec<Trap>,
    pub to_spend: i64,
}

const GAP: f32 = 10.0;
const PAD: f32 = 12.0;
const WIDE_MIN_W: f32 = 760.0;
const PHOTO_GAP: f32 = 6.0;
const PHOTO_MIN_H: f32 = 48.0;
const SHORT_PHOTO_MIN_H: f32 = 32.0;
const SHORT_PAD: f32 = 4.0;
const TILE_S: f32 = 0.12;

pub fn count_text(n: i64) -> String {
    format!("{n} speeding ticket{}", if n == 1 { "" } else { "s" })
}

impl Tickets {
    pub fn won(&self) -> i64 {
        self.traps.iter().filter(|t| t.beaten()).count() as i64
    }

    pub fn tiles(&self, area: Rect) -> Vec<Rect> {
        let across = if area.w >= WIDE_MIN_W { 5 } else { 2 };
        let down = self.traps.len().div_ceil(across).max(1);
        let w = ((area.w - GAP * (across - 1) as f32) / across as f32).floor();
        let h = ((area.h - GAP * (down - 1) as f32) / down as f32).floor();
        (0..self.traps.len()).map(|i| Rect::new(area.x + (i % across) as f32 * (w + GAP), area.y + (i / across) as f32 * (h + GAP), w, h)).collect()
    }
}

pub fn verdict(t: &Trap) -> (String, String) {
    match t.passed {
        Some(Passed::At(mph)) => {
            let note = match mph - t.target_mph {
                0 => "Just beat it".into(),
                over if over > 0 => format!("{over} over the limit"),
                under => format!("{} mph too slow", -under),
            };
            (format!("{mph} mph"), note)
        }
        _ => ("-".into(), "Skipped".into()),
    }
}

fn short_photo(tile: Rect, small: f32, big: f32) -> Option<(Rect, bool)> {
    let left_under = |rows: f32| tile.h - rows - 2.0 * SHORT_PAD;
    if left_under(2.0 * small + big) >= PHOTO_MIN_H + 2.0 * (PAD + PHOTO_GAP - SHORT_PAD) {
        return None;
    }
    let two_rows = left_under(big + small) >= PHOTO_MIN_H;
    let h = left_under(if two_rows { big + small } else { big });
    (h >= SHORT_PHOTO_MIN_H).then(|| (Rect::new(tile.x + SHORT_PAD, tile.y + SHORT_PAD, tile.w - 2.0 * SHORT_PAD, h - SHORT_PAD), two_rows))
}

fn paint_photo(i: usize, frame: Rect, won: bool, ink: theme::Color, k: f32, font: &FontMetrics, out: &mut DrawList) {
    if won && out.photo(i, frame, fade([1.0; 4], k)) {
        return;
    }
    let said = theme::caps("No photo");
    out.solid(frame, fade(theme::MUTED, 0.2 * k));
    out.text(font, &said, frame.x + (frame.w - font.width(&said, theme::BODY)) / 2.0, font.centred_y(frame, theme::BODY), theme::BODY, fade(ink, k));
}

pub fn paint(m: &Tickets, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let (small, big) = (font.height(theme::BODY).ceil(), font.height(theme::TITLE).ceil());
    for (i, (trap, r)) in m.traps.iter().zip(m.tiles(area)).enumerate() {
        let k = ease(t, 0.2 + i as f32 * TILE_S, 0.2);
        let won = trap.beaten();
        let (ink, dim, speed_color) = if won { (theme::BLACK, theme::BLACK, theme::BLACK) } else { (theme::MUTED, theme::MUTED, theme::RED) };
        if won {
            out.solid(r, fade(theme::INK, k));
        } else {
            out.faded(k, |out| out.style_box(r, &theme::panel_box(1.0, 0)));
        }
        let (speed, note) = verdict(trap);
        let inner = Rect::new(r.x + PAD, r.y + PAD, r.w - 2.0 * PAD, r.h - 2.0 * PAD);
        let heading = theme::caps(&format!("Trap {}  limit {}", i + 1, trap.target_mph));
        if inner.h < small + big {
            let row = Rect::new(inner.x, r.y, inner.w, r.h);
            let limit = theme::caps(&format!("Limit {}", trap.target_mph));
            out.text(font, &theme::caps(&speed), inner.x, font.centred_y(row, theme::TITLE), theme::TITLE, fade(speed_color, k));
            out.text(font, &limit, inner.right() - font.width(&limit, theme::BODY), font.centred_y(row, theme::BODY), theme::BODY, fade(ink, k));
            continue;
        }
        if let Some((photo, two_rows)) = short_photo(r, small, big) {
            let limit = theme::caps(&format!("Limit {}", trap.target_mph));
            paint_photo(i, photo, won, dim, k, font, out);
            let y = photo.bottom() + SHORT_PAD;
            let right = if two_rows { (if won { "+1" } else { "" }, theme::TITLE) } else { (limit.as_str(), theme::BODY) };
            let right_w = font.width(right.0, right.1);
            let full = theme::caps(&speed);
            let said = if font.width(&full, theme::TITLE) + PHOTO_GAP + right_w <= inner.w { full.as_str() } else { full.split(' ').next().unwrap_or(&full) };
            out.text(font, said, inner.x, y, theme::TITLE, fade(speed_color, k));
            out.text(font, right.0, inner.right() - right_w, font.centred_y(Rect::new(inner.x, y, inner.w, big), right.1), right.1, fade(ink, k));
            if two_rows {
                out.text(font, &limit, inner.x, y + big, theme::BODY, fade(dim, k));
            }
            continue;
        }
        out.text(font, &heading, inner.x, inner.y, theme::BODY, fade(ink, k));
        let with_note = inner.h >= 2.0 * small + big;
        let y = inner.bottom() - big - if with_note { small } else { 0.0 };
        let top = inner.y + small + PHOTO_GAP;
        let frame = Rect::new(inner.x, top, inner.w, y - PHOTO_GAP - top);
        if frame.h >= PHOTO_MIN_H {
            paint_photo(i, frame, won, dim, k, font, out);
        }
        out.text(font, &theme::caps(&speed), inner.x, y, theme::TITLE, fade(speed_color, k));
        if won {
            out.text(font, "+1", inner.right() - font.width("+1", theme::TITLE), y, theme::TITLE, fade(theme::BLACK, k));
        }
        if with_note {
            out.text(font, &theme::caps(&note), inner.x, inner.bottom() - small, theme::BODY, fade(dim, k));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trap(passed: Passed) -> Trap {
        Trap { sample: 1, at: [0.0; 2], dir: [1.0, 0.0], target_mph: 50, passed: Some(passed), passed_s: 0.0 }
    }

    #[test]
    fn each_trap_says_how_close_it_was() {
        let said = |p| verdict(&trap(p));
        assert_eq!(said(Passed::At(50)).1, "Just beat it");
        assert_eq!(said(Passed::At(53)).1, "3 over the limit");
        assert_eq!(said(Passed::At(46)), ("46 mph".into(), "4 mph too slow".into()));
        assert_eq!(said(Passed::Skipped).1, "Skipped");
    }

    #[test]
    fn tiles_never_overlap_or_leave_the_area() {
        let m = Tickets { traps: vec![trap(Passed::At(50)); 9], to_spend: 0 };
        for area in [Rect::new(10.0, 10.0, 1200.0, 400.0), Rect::new(10.0, 10.0, 360.0, 420.0)] {
            let tiles = m.tiles(area);
            assert!(tiles.iter().all(|r| r.right() <= area.right() && r.bottom() <= area.bottom()));
            for (i, a) in tiles.iter().enumerate() {
                assert!(tiles[..i].iter().all(|b| a.x >= b.right() || a.y >= b.bottom()));
            }
        }
        assert_eq!((m.won(), count_text(1), count_text(2)), (9, "1 speeding ticket".into(), "2 speeding tickets".into()));
    }
}
