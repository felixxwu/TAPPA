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

    fn beside_text(&self) -> String {
        self.verdict().unwrap_or_else(|| self.reading())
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

    pub(super) fn fast_enough(&self) -> bool {
        self.beaten().unwrap_or(self.speed_mph >= self.target_mph)
    }

    pub(super) fn speed(&self) -> i64 {
        match self.passed {
            Some(Passed::At(mph)) => mph,
            Some(Passed::Skipped) => 0,
            None => self.speed_mph,
        }
    }

    pub(super) fn reading(&self) -> String {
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

pub fn paint_beside(screen: [f32; 2], mirror: Rect, p: &TrapPanel, font: &FontMetrics, out: &mut DrawList) -> bool {
    let pace = if p.fast_enough() { theme::GREEN } else { theme::RED };
    let (speed, target) = (p.speed().to_string(), p.target_mph.to_string());
    let dist = theme::caps(&p.beside_text());
    let slot = 3.0 * glyph_advance(font, '0', theme::TITLE);
    let slash = glyph_advance(font, '/', theme::TITLE);
    let top_w = slot + slash + tabular_width(font, &target, theme::TITLE).max(slot);
    let low_w = ["0000 M".to_string(), dist.clone(), theme::caps(&format!("{} mph too slow", p.target_mph)), theme::caps("+1 ticket"), theme::caps("Trap skipped")]
        .iter()
        .map(|s| tabular_width(font, s, theme::BODY))
        .fold(0.0, f32::max);
    let r = Rect::new(mirror.right(), mirror.y, top_w.max(low_w) + 2.0 * PAD, mirror.h);
    let (top_h, low_h) = (font.height(theme::TITLE).ceil(), font.height(theme::BODY).ceil());
    let content = top_h + ROW_GAP + low_h;
    if r.right() + chrome::BUTTON_CLEAR > chrome::fullscreen_button(screen).x || content + 2.0 * PAD > r.h {
        return false;
    }
    let y = (r.y + (r.h - content) * 0.5).round();
    let x0 = r.x + PAD;
    out.style_box(r, &theme::panel_box(1.0, 0));
    let speed_x = x0 + slot - tabular_width(font, &speed, theme::TITLE);
    paint_tabular(font, &speed, speed_x, y, theme::TITLE, pace, out);
    out.text(font, "/", (x0 + slot).round(), y, theme::TITLE, theme::MUTED);
    paint_tabular(font, &target, x0 + slot + slash, y, theme::TITLE, theme::GOLD, out);
    let low_x = r.center()[0] - tabular_width(font, &dist, theme::BODY) * 0.5;
    paint_tabular(font, &dist, low_x, y + top_h + ROW_GAP, theme::BODY, theme::INK, out);
    true
}

fn glyph_advance(font: &FontMetrics, c: char, size: u32) -> f32 {
    font.advance(if c.is_ascii_digit() { '0' } else { c }, size).ceil()
}

fn tabular_width(font: &FontMetrics, text: &str, size: u32) -> f32 {
    text.chars().map(|c| glyph_advance(font, c, size)).sum()
}

fn paint_tabular(font: &FontMetrics, text: &str, x: f32, y: f32, size: u32, color: Color, out: &mut DrawList) {
    let mut x = x.round();
    for c in text.chars() {
        let cell = glyph_advance(font, c, size);
        let inset = ((cell - font.advance(c, size).ceil()) * 0.5).round();
        let mut buf = [0; 4];
        out.text(font, c.encode_utf8(&mut buf), x + inset, y, size, color);
        x += cell;
    }
}

pub(super) fn paint_mark(b: Rect, mark: Mark, shown: bool, out: &mut DrawList) {
    match mark {
        Mark::Beaten => out.solid(b, theme::GREEN),
        Mark::Lost => {
            out.outline(b, theme::LINE_W, theme::RED);
            out.hatch(b, theme::RED);
        }
        Mark::Ahead => out.outline(b, theme::LINE_W, if shown { theme::GOLD } else { theme::LINE }),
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
        paint_mark(Rect::new(left + i as f32 * step, y, step - BOX_GAP, BOX_H), *mark, i == p.shown, out);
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
    fn the_rail_says_the_distance_to_the_trap_then_the_verdict() {
        assert_eq!(panel(None).beside_text(), "120 m");
        assert_eq!(panel(Some(Passed::At(57))).beside_text(), "+1 ticket");
    }

    #[test]
    fn the_rail_fits_beside_the_mirror_in_every_trap_state() {
        let font = ui::text::test_font(8.0);
        let mirror = Rect::new(400.0, 20.0, 300.0, 110.0);
        for passed in [None, Some(Passed::At(52)), Some(Passed::At(57)), Some(Passed::Skipped)] {
            let mut out = DrawList::default();
            assert!(paint_beside([1280.0, 720.0], mirror, &panel(passed), &font, &mut out));
            assert!(!out.quads.is_empty());
            for q in &out.quads {
                let [x, y, w, h] = q.rect;
                assert!(x >= mirror.right() - 0.5 && x + w <= 1280.0, "rail sits right of the mirror: {:?}", q.rect);
                assert!(y >= mirror.y - 0.5 && y + h <= mirror.bottom() + 0.5, "rail sits within the mirror height: {:?}", q.rect);
            }
        }
    }

    #[test]
    fn the_rail_falls_back_when_it_would_reach_the_fullscreen_button_or_is_taller_than_the_mirror() {
        let font = ui::text::test_font(8.0);
        let mut out = DrawList::default();
        let past_the_buttons = Rect::new(1000.0, 20.0, 300.0, 110.0);
        assert!(!paint_beside([1280.0, 720.0], past_the_buttons, &panel(None), &font, &mut out));
        let short = Rect::new(400.0, 20.0, 300.0, 10.0);
        assert!(!paint_beside([1280.0, 720.0], short, &panel(None), &font, &mut out));
        assert!(out.quads.is_empty());
    }

    #[test]
    fn the_rail_stops_exactly_at_the_fullscreen_button_clearance() {
        let font = ui::text::test_font(8.0);
        let screen = [1280.0, 720.0];
        let mut probe = DrawList::default();
        assert!(paint_beside([4000.0, 720.0], Rect::new(0.0, 20.0, 300.0, 110.0), &panel(None), &font, &mut probe));
        let w = probe.quads[0].rect[2];
        let limit = chrome::fullscreen_button(screen).x - chrome::BUTTON_CLEAR;
        let mut out = DrawList::default();
        assert!(paint_beside(screen, Rect::new(limit - w - 300.0, 20.0, 300.0, 110.0), &panel(None), &font, &mut out));
        let mut out = DrawList::default();
        assert!(!paint_beside(screen, Rect::new(limit - w - 300.0 + 1.0, 20.0, 300.0, 110.0), &panel(None), &font, &mut out));
    }

    #[test]
    fn the_rail_keeps_its_width_as_the_digits_change() {
        let font = ui::text::test_font(8.0);
        let screen = [1280.0, 720.0];
        let mirror = Rect::new(400.0, 20.0, 300.0, 110.0);
        let width = |speed_mph, left_m| {
            let mut out = DrawList::default();
            paint_beside(screen, mirror, &TrapPanel { speed_mph, left_m, ..panel(None) }, &font, &mut out);
            out.quads[0].rect[2]
        };
        assert_eq!(width(8, 120.0), width(148, 1200.0));
        let passed = TrapPanel { passed: Some(Passed::At(52)), ..panel(None) };
        let mut out = DrawList::default();
        paint_beside(screen, mirror, &passed, &font, &mut out);
        assert_eq!(out.quads[0].rect[2], width(8, 120.0), "a verdict does not widen the rail");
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
