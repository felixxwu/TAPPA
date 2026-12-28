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
        out.text(font, &heading, inner.x, inner.y, theme::BODY, fade(ink, k));
        let with_note = inner.h >= 2.0 * small + big;
        let y = inner.bottom() - big - if with_note { small } else { 0.0 };
        let top = inner.y + small + PHOTO_GAP;
        let frame = Rect::new(inner.x, top, inner.w, y - PHOTO_GAP - top);
        if frame.h >= PHOTO_MIN_H && !(won && out.photo(i, frame, fade([1.0; 4], k))) {
            let said = theme::caps("No photo");
            out.solid(frame, fade(theme::MUTED, 0.2 * k));
            out.text(font, &said, frame.x + (frame.w - font.width(&said, theme::BODY)) / 2.0, font.centred_y(frame, theme::BODY), theme::BODY, fade(dim, k));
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
