//! Drawing helpers shared by the screens between stages: columns of tagged panels, label and value lines, and the fade-in timing.

use super::common::{PANEL_GAP, STRIP_H};
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

pub const THREE_COLUMNS_MIN_W: f32 = 720.0;
const TAG_ROOM: f32 = 38.0;
const PAD: f32 = 24.0;
const LONGEST_CAR_PX: f32 = ui::PREVIEW_PX / 1.4;
const TALLEST_CAR_PX: f32 = LONGEST_CAR_PX * 0.6;
const NARROW_PAD: f32 = 14.0;
const NARROW_BELOW: f32 = 480.0;
const STRIP_BELOW: f32 = 20.0;
const LINE_STEP_MAX: f32 = 48.0;

pub fn fade(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

pub fn ease(t: f32, start: f32, length: f32) -> f32 {
    let x = ((t - start) / length).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

pub fn under_strip(area: Rect) -> (Rect, Rect) {
    let top = STRIP_H + STRIP_BELOW;
    (Rect::new(area.x, area.y, area.w, STRIP_H), Rect::new(area.x, area.y + top, area.w, area.h - top))
}

pub fn columns<const N: usize>(area: Rect, weights: [f32; N]) -> [Rect; N] {
    let unit = (area.w - PANEL_GAP * (N as f32 - 1.0)) / weights.iter().sum::<f32>();
    let mut before = 0.0;
    std::array::from_fn(|i| {
        let x = (area.x + before * unit + i as f32 * PANEL_GAP).round();
        before += weights[i];
        let end = (area.x + before * unit + i as f32 * PANEL_GAP).round();
        Rect::new(x, area.y, end - x, area.h)
    })
}

pub fn inside(r: Rect) -> Rect {
    let pad = if r.w < NARROW_BELOW && r.h < 300.0 { NARROW_PAD } else { PAD };
    Rect::new(r.x + pad, r.y + TAG_ROOM, r.w - 2.0 * pad, r.h - TAG_ROOM - pad * 0.75)
}

pub fn panel(out: &mut DrawList, font: &FontMetrics, r: Rect, heading: &str) -> Rect {
    out.style_box(r, &theme::panel_box(1.0, 0));
    out.tag(font, heading, r.x, r.y, theme::INK, true);
    inside(r)
}

pub fn centred(out: &mut DrawList, font: &FontMetrics, s: &str, r: Rect, y: f32, mult: u32, color: Color) {
    let s = theme::caps(s);
    let mult = (1..=mult).rev().find(|m| font.width(&s, *m) <= r.w).unwrap_or(1);
    out.text_in(font, &s, Rect::new(r.x, y, r.w, font.height(mult)), mult, color);
}

pub struct Line {
    pub label: String,
    pub value: String,
    pub color: Color,
    pub start: f32,
}

impl Line {
    pub fn new(label: &str, value: impl Into<String>, color: Color, start: f32) -> Line {
        Line { label: label.into(), value: value.into(), color, start }
    }
}

pub fn line_step(font: &FontMetrics, r: Rect, n: usize) -> f32 {
    ((r.h - font.height(theme::BODY)) / (n.max(2) - 1) as f32).floor().min(LINE_STEP_MAX)
}

pub fn lines(out: &mut DrawList, font: &FontMetrics, r: Rect, rows: &[Line], t: f32) {
    let h = font.height(theme::BODY);
    let step = line_step(font, r, rows.len());
    for (i, row) in rows.iter().enumerate() {
        let k = ease(t, row.start, 0.25);
        let y = r.y + i as f32 * step;
        let value = theme::caps(&row.value);
        out.text(font, &theme::caps(&row.label), r.x, y, theme::BODY, fade(theme::MUTED, k));
        out.text(font, &value, r.right() - font.width(&value, theme::BODY), y, theme::BODY, fade(row.color, k));
        if i + 1 < rows.len() && step >= h + 14.0 {
            let mid = (y + h + (step - h) * 0.5).round();
            out.dotted(Rect::new(r.x, mid, r.w, 2.0), fade(theme::MUTED, k));
            for x in [r.x, r.right() - 2.0] {
                out.solid(Rect::new(x, mid - 4.0, 2.0, 10.0), fade(theme::MUTED, k));
            }
        }
    }
}

pub fn preview_scale(r: Rect) -> f32 {
    ((((r.w + 2.0 * PAD) / LONGEST_CAR_PX).min(r.h / TALLEST_CAR_PX) * 2.0).floor() / 2.0).max(0.5)
}

pub fn car(out: &mut DrawList, font: &FontMetrics, r: Rect, id: &str, name: &str, perf: &str, t: f32) {
    let k = ease(t, 0.1, 0.25);
    let (line, gap) = (font.height(theme::BODY), 8.0);
    let foot = 2.0 * line + gap;
    let pic = Rect::new(r.x, r.y, r.w, r.h - foot - gap);
    let c = pic.center();
    out.car_preview_big(id, [c[0].round(), c[1].round()], preview_scale(pic), [1.0, 1.0, 1.0, k]);
    centred(out, font, name, r, r.bottom() - foot, theme::BODY, fade(theme::INK, k));
    centred(out, font, perf, r, r.bottom() - line, theme::BODY, fade(theme::ACCENT, k));
}
