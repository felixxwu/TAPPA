//! The timing board shown as the car rolls to a stop past the finish: the player, the opponent and the gap between them.

use super::common::BOTTOM_BAR_H;
use super::panels::{ease, fade};
use crate::world_systems::run::game::time_text;
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flash {
    pub peak: f32,
    pub lasts_s: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finish {
    pub stage: usize,
    pub time_s: Option<f64>,
    pub opponent: String,
    pub target_s: f64,
    pub penalty_s: f64,
    pub stopped: Option<String>,
    pub tickets: Option<[i64; 2]>,
    pub flash: Option<Flash>,
}

const W: f32 = 444.0;
const ROW_H: f32 = 54.0;
const ROW_GAP: f32 = 10.0;
const PAD: f32 = 16.0;
const TOP: f32 = 40.0;
const GAP_H: f32 = 56.0;
const BESIDE_BUTTON_MIN_W: f32 = 700.0;
const BUTTON_FOOT: f32 = 19.0;
const CONTENT_FOOT: f32 = 20.0;

impl Finish {
    pub fn ahead_s(&self) -> Option<f64> {
        self.time_s.filter(|_| self.tickets.is_none()).map(|t| self.target_s - t)
    }

    pub fn rows(&self) -> Vec<(String, String, bool)> {
        if let Some([won, traps]) = self.tickets {
            return vec![("Speeding tickets".into(), format!("{won} of {traps}"), true)];
        }
        let you = ("You".to_string(), self.time_s.map_or("DNF".into(), time_text), true);
        let rival = (self.opponent.clone(), time_text(self.target_s), false);
        if self.ahead_s().is_some_and(|s| s >= 0.0) { vec![you, rival] } else { vec![rival, you] }
    }

    pub fn warning(&self) -> Option<String> {
        match &self.stopped {
            Some(why) if self.tickets.is_some() => Some(format!("{why}. No stage pay")),
            Some(why) => Some(format!("{why}. Cleared by another player")),
            None => (self.penalty_s > 0.0).then(|| format!("Includes a {:.2} s time penalty", self.penalty_s)),
        }
    }
}

fn warning_lines(m: &Finish, w: f32, font: &FontMetrics) -> Vec<String> {
    m.warning().map_or(vec![], |s| font.wrap(&theme::caps(&s), theme::BODY, w))
}

pub fn layout(m: &Finish, area: Rect, font: &FontMetrics) -> Rect {
    let w = W.min(area.w);
    let warned = warning_lines(m, w - 4.0 * PAD, font).len() as f32 * (font.height(theme::BODY) + theme::LINE_SPACING);
    let gap = if m.ahead_s().is_some() { GAP_H } else { PAD };
    let h = TOP + m.rows().len() as f32 * (ROW_H + ROW_GAP) - ROW_GAP + if warned > 0.0 { warned + ROW_GAP } else { 0.0 } + gap;
    let bottom = area.bottom() + if area.w >= BESIDE_BUTTON_MIN_W { CONTENT_FOOT + BOTTOM_BAR_H - BUTTON_FOOT } else { 0.0 };
    Rect::new(area.x, (bottom - h).round(), w, h)
}

pub fn paint(m: &Finish, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    if let Some(f) = m.flash.filter(|f| t < f.lasts_s) {
        let white = crate::trap_scene::flash_at(t as f64, f.lasts_s as f64, f.peak as f64) as f32;
        out.solid(crate::hud::chrome::past_edges([area.right() + area.x, area.bottom() * 2.0]), [1.0, 1.0, 1.0, white]);
    }
    let home = layout(m, area, font);
    let r = Rect { x: (home.x - (1.0 - ease(t, 0.2, 0.4)) * (home.right() + 20.0)).round(), ..home };
    out.style_box(r, &theme::panel_box(1.0, 0));
    out.tag(font, &format!("Stage {} finished", m.stage), r.x, r.y, theme::INK);
    let mut y = r.y + TOP;
    let text = |out: &mut DrawList, s: &str, y: f32, h: f32, mult: u32, right: bool, c: Color| {
        let s = theme::caps(s);
        let row = Rect::new(r.x, y, r.w, h);
        let x = if right { r.right() - 2.0 * PAD - font.width(&s, mult) } else { r.x + 2.0 * PAD };
        out.text(font, &s, x, font.centred_y(row, mult), mult, c);
    };
    for (i, (name, time, you)) in m.rows().into_iter().enumerate() {
        let k = if you { 1.0 } else { ease(t, 1.0, 0.25) };
        let row = Rect::new(r.x + PAD, y, r.w - 2.0 * PAD, ROW_H);
        out.faded(k, |out| {
            out.style_box(row, &theme::row_box(you, [0.0; 4]));
            text(out, &if m.tickets.is_some() { name } else { format!("{}  {name}", i + 1) }, y, ROW_H, theme::BODY, false, theme::INK);
            let c = if !you { theme::MUTED } else if m.time_s.is_some() || m.tickets.is_some() { theme::INK } else { theme::RED };
            text(out, &time, y, ROW_H, theme::BODY, true, c);
        });
        y += ROW_H + ROW_GAP;
        if you {
            for l in warning_lines(m, r.w - 4.0 * PAD, font) {
                out.text(font, &l, r.x + 2.0 * PAD, y, theme::BODY, fade(theme::RED, ease(t, 0.8, 0.25)));
                y += font.height(theme::BODY) + theme::LINE_SPACING;
            }
            if m.warning().is_some() {
                y += ROW_GAP;
            }
        }
    }
    if let Some(ahead) = m.ahead_s() {
        let k = ease(t, 1.6, 0.25);
        let (label, c) = if ahead >= 0.0 { ("Ahead by", theme::GREEN) } else { ("Behind by", theme::RED) };
        let y = y - ROW_GAP;
        text(out, label, y, GAP_H, theme::BODY, false, fade(theme::MUTED, k));
        text(out, &format!("{:.2} s", ahead.abs()), y, GAP_H, theme::TITLE, true, fade(c, k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(time_s: Option<f64>) -> Finish {
        Finish { stage: 3, time_s, opponent: "Rival".into(), target_s: 60.0, penalty_s: 0.0, stopped: None, tickets: None, flash: None }
    }

    #[test]
    fn the_faster_one_is_on_top_and_a_stopped_player_is_last() {
        let first = |t| board(t).rows()[0].2;
        assert!(first(Some(58.0)) && first(Some(60.0)));
        assert!(!first(Some(61.0)) && !first(None));
        assert_eq!(board(None).rows()[1].1, "DNF");
        assert_eq!(board(None).ahead_s(), None);
    }

    #[test]
    fn the_warning_names_the_penalty_or_why_the_player_was_stopped() {
        assert_eq!(board(Some(1.0)).warning(), None);
        assert_eq!(Finish { penalty_s: 2.5, ..board(Some(1.0)) }.warning().as_deref(), Some("Includes a 2.50 s time penalty"));
        assert!(Finish { stopped: Some("Wrecked".into()), ..board(None) }.warning().unwrap().starts_with("Wrecked"));
    }
}
