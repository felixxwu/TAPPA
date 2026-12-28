//! The speed trap panel at the top of the screen: the speed the next trap asks for, how far off it is, and a box for every trap of the stage.

use super::chrome;
use crate::world_systems::run::speed_traps::{mph, Passed, Trap};
use crate::world_systems::run::Run;
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Beaten,
    Lost,
    Ahead,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrapPanel {
    pub shown: usize,
    pub target_mph: i64,
    pub speed_mph: i64,
    pub passed: Option<Passed>,
    pub left_m: f64,
    pub marks: Vec<Mark>,
}

const W: f32 = 380.0;
const PAD: f32 = 14.0;
const BAR_H: f32 = 14.0;
const BOX_H: f32 = 16.0;
const BOX_GAP: f32 = 6.0;
const ROW_GAP: f32 = 8.0;
const TARGET_AT: f32 = 0.7;

impl TrapPanel {
    pub fn of(run: &Run, result_s: f64) -> Option<TrapPanel> {
        let course = run.traps.as_ref()?;
        let next = course.next();
        let last = next.unwrap_or(course.traps.len()).checked_sub(1);
        let shown = last.filter(|&i| run.elapsed_s - course.traps[i].passed_s < result_s).or(next).or(last)?;
        let (trap, stage) = (&course.traps[shown], run.stage.as_ref()?);
        let marks = course.traps.iter().map(|t| if t.beaten() { Mark::Beaten } else if t.passed.is_some() { Mark::Lost } else { Mark::Ahead }).collect();
        let left_m = run.left_m() - stage.line[trap.sample..].windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) as f64).sum::<f64>();
        Some(TrapPanel { shown, target_mph: trap.target_mph, speed_mph: mph(run.speed_mps), passed: trap.passed, left_m: left_m.max(0.0), marks })
    }

    pub fn beaten(&self) -> Option<bool> {
        self.passed.map(|p| matches!(p, Passed::At(mph) if mph >= self.target_mph))
    }

    pub fn verdict(&self) -> Option<String> {
        Some(match self.passed? {
            Passed::At(mph) if mph >= self.target_mph => "+1 ticket".into(),
            Passed::At(mph) => format!("{} mph too slow", self.target_mph - mph),
            Passed::Skipped => "Trap skipped".into(),
        })
    }

    fn fast_enough(&self) -> bool {
        self.beaten().unwrap_or(self.speed_mph >= self.target_mph)
    }

    fn speed(&self) -> i64 {
        match self.passed {
            Some(Passed::At(mph)) => mph,
            Some(Passed::Skipped) => 0,
            None => self.speed_mph,
        }
    }

    fn reading(&self) -> String {
        match self.passed {
            Some(Passed::At(mph)) => format!("{mph} mph"),
            Some(Passed::Skipped) => "-".into(),
            None => format!("{} m", (self.left_m / 10.0).round() as i64 * 10),
        }
    }
}

pub fn map_color(t: &Trap) -> Color {
    match t.passed {
        None => theme::RED,
        Some(_) if t.beaten() => theme::GREEN,
        Some(_) => theme::MUTED,
    }
}

pub fn paint(screen: [f32; 2], y: f32, p: &TrapPanel, font: &FontMetrics, out: &mut DrawList) -> f32 {
    let w = W.min(screen[0] - 2.0 * PAD).floor();
    let y = chrome::below_corner_buttons(screen, y, w * 0.5).round();
    let (small, big) = (font.height(theme::BODY).ceil(), font.height(theme::TITLE).ceil());
    let r = Rect::new(((screen[0] - w) * 0.5).round(), y, w, 2.0 * PAD + small + big + ROW_GAP + BOX_H);
    let (word, color): (&str, Color) = match p.beaten() {
        None => ("Target", theme::GOLD),
        Some(true) => ("Beaten", theme::GREEN),
        Some(false) => ("Missed", theme::RED),
    };
    let pace = if p.fast_enough() { theme::GREEN } else { theme::RED };
    out.style_box(r, &theme::panel_box(1.0, 0));
    if p.passed.is_some() {
        out.outline(r, theme::LINE_W, color);
    }
    let (left, right) = (r.x + PAD, r.right() - PAD);
    let mut y = r.y + PAD;
    out.text(font, &theme::caps(word), left, y, theme::BODY, theme::MUTED);
    let count = theme::caps(&format!("Trap {} of {}", p.shown + 1, p.marks.len()));
    out.text(font, &count, right - font.width(&count, theme::BODY), y, theme::BODY, theme::MUTED);
    y += small;
    let reading = theme::caps(&p.reading());
    let reading_color = if p.passed.is_some() { color } else { theme::INK };
    out.text(font, &p.target_mph.to_string(), left, y, theme::TITLE, pace);
    out.text(font, &reading, right - font.width(&reading, theme::TITLE), y, theme::TITLE, reading_color);
    let from = left + font.width("188", theme::TITLE).ceil() + BOX_GAP;
    let to = right - font.width("888 MPH", theme::TITLE).ceil() - BOX_GAP;
    let bar = Rect::new(from, (y + (big - BAR_H) * 0.5).round(), (to - from).max(0.0), BAR_H);
    let full = (p.speed() as f32 / p.target_mph.max(1) as f32 * TARGET_AT).clamp(0.0, 1.0);
    out.outline(bar, theme::LINE_W, theme::LINE);
    out.checker(Rect { w: (bar.w * full).round(), ..bar }, pace, [1.0, 1.0]);
    out.solid(Rect::new((bar.x + bar.w * TARGET_AT).round(), bar.y - 4.0, 3.0, BAR_H + 8.0), theme::GOLD);
    y += big + ROW_GAP;
    let n = p.marks.len().max(1) as f32;
    let step = ((right - left + BOX_GAP) / n).floor();
    for (i, mark) in p.marks.iter().enumerate() {
        let b = Rect::new(left + i as f32 * step, y, step - BOX_GAP, BOX_H);
        match mark {
            Mark::Beaten => out.solid(b, theme::GREEN),
            Mark::Lost => {
                out.outline(b, theme::LINE_W, theme::RED);
                out.hatch(b, theme::RED);
            }
            Mark::Ahead => out.outline(b, theme::LINE_W, if i == p.shown { theme::GOLD } else { theme::LINE }),
        }
    }
    match p.verdict() {
        Some(text) => chrome::paint_top_tag(screen, r.bottom() + BOX_GAP, &text, color, font, out),
        None => r.bottom(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(passed: Option<Passed>) -> TrapPanel {
        TrapPanel { shown: 1, target_mph: 57, speed_mph: 48, passed, left_m: 123.0, marks: vec![Mark::Beaten, Mark::Ahead, Mark::Ahead] }
    }

    #[test]
    fn the_target_is_green_only_while_the_car_is_fast_enough_for_it() {
        let font = ui::text::test_font(8.0);
        let color = |speed_mph| {
            let mut out = DrawList::default();
            paint([1280.0, 720.0], 0.0, &TrapPanel { speed_mph, ..panel(None) }, &font, &mut out);
            let has = |c: Color| out.quads.iter().any(|q| q.color == c);
            (has(theme::GREEN), has(theme::RED))
        };
        assert!(!panel(None).fast_enough() && color(56).1);
        assert!(!color(57).1, "nothing is red at the target speed");
    }

    #[test]
    fn the_panel_counts_down_to_the_trap_then_says_how_it_went() {
        assert_eq!((panel(None).reading().as_str(), panel(None).verdict()), ("120 m", None));
        let said = |p| panel(Some(p)).verdict().unwrap();
        assert_eq!(said(Passed::At(57)), "+1 ticket");
        assert_eq!(said(Passed::At(52)), "5 mph too slow");
        assert_eq!(said(Passed::Skipped), "Trap skipped");
    }
}
