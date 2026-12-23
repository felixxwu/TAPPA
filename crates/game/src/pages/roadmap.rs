//! The briefing shown full screen before each stage: a strip of the run's stages over a panel with the opponent and what the next stage asks.

use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Roadmap {
    pub stages: usize,
    pub done: usize,
    pub retries: i64,
    pub car: String,
    pub opponent: String,
    pub target: String,
    pub length_m: f32,
    pub weather: String,
    pub pay: i64,
}

const PANEL_MAX_W: f32 = 620.0;
const SIDE: f32 = 24.0;
pub(super) const STRIP_H: f32 = 44.0;
const STRIP_GAP: f32 = 8.0;
const DETAILS_MIN_W: f32 = 230.0;
const TARGET: u32 = theme::BODY * 4;
const CLEAR_S: f32 = 0.15;
const CAR_SCALE: f32 = 2.0;

pub struct Layout {
    pub title_y: f32,
    pub strip: Rect,
    pub panel: Rect,
    pub car: Option<Rect>,
    pub details: Rect,
}

pub fn layout(m: &Roadmap, area: Rect, font: &FontMetrics) -> Layout {
    let (pad, gap) = (theme::PANEL_PAD as f32, theme::GAP as f32);
    let w = PANEL_MAX_W.min(area.w - 2.0 * SIDE).floor();
    let x = (area.x + (area.w - w) * 0.5).round();
    let car_w = ui::PREVIEW_PX.max(font.width(&theme::caps(&m.opponent), theme::TITLE)).ceil();
    let shows_car = w >= 4.0 * pad + car_w + DETAILS_MIN_W;
    let line = font.height(theme::BODY);
    let details_h = line + font.height(TARGET) + rows(m, shows_car).len() as f32 * (line + gap);
    let car_h = 2.0 * line + ui::PREVIEW_PX + font.height(theme::TITLE);
    let inner_h = if shows_car { details_h.max(car_h) } else { details_h };
    let title_h = font.height(theme::TITLE);
    let total = title_h + gap + STRIP_H + gap + inner_h + 2.0 * pad;
    let button_top = area.bottom() - theme::PAGE_BOTTOM_MARGIN - theme::MENU_ROW_H as f32;
    let title_y = (area.y + ((button_top - area.y - total) * 0.5).max(gap)).round();
    let strip = Rect::new(x, (title_y + title_h + gap).round(), w, STRIP_H);
    let panel = Rect::new(x, strip.bottom() + gap, w, (inner_h + 2.0 * pad).round());
    let inner = Rect::new(x + pad, panel.y + pad, w - 2.0 * pad, panel.h - 2.0 * pad);
    let car = shows_car.then(|| Rect::new(inner.x, inner.y, car_w, inner.h));
    let details_x = car.map_or(inner.x, |c| c.right() + 2.0 * pad);
    Layout { title_y, strip, panel, car, details: Rect::new(details_x, inner.y, inner.right() - details_x, inner.h) }
}

fn rows(m: &Roadmap, shows_car: bool) -> Vec<(&'static str, String, Color)> {
    let mut out = Vec::new();
    if !shows_car {
        out.push(("Opponent", m.opponent.clone(), theme::INK));
    }
    out.push(("Length", format!("{} m", ui::number::grouped(m.length_m.round() as i64)), theme::INK));
    if !m.weather.is_empty() {
        out.push(("Weather", m.weather.clone(), theme::INK));
    }
    out.push(("Pays", ui::number::money(m.pay), theme::MONEY));
    out.push(("Retries left", m.retries.to_string(), if m.retries > 0 { theme::GREEN } else { theme::RED }));
    out
}

pub(super) fn fade(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

pub(super) fn ease(t: f32, start: f32, length: f32) -> f32 {
    let x = ((t - start) / length).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

pub(super) fn faded_box(out: &mut DrawList, r: Rect, b: theme::BoxStyle, k: f32) {
    if k >= 1.0 {
        out.style_box(r, &theme::shadowed(b));
    } else {
        out.style_box(r, &theme::BoxStyle { bg: fade(b.bg, k), underline: b.underline.map(|(w, c)| (w, fade(c, k))), ..b });
    }
}

pub fn paint(m: &Roadmap, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    if m.stages == 0 {
        return;
    }
    let lay = layout(m, area, font);
    let k = ease(t, 0.0, 0.25);
    let title = theme::caps(&format!("Stage {} of {}", m.done + 1, m.stages));
    out.shadowed_text(font, &title, (area.x + (area.w - font.width(&title, theme::TITLE)) * 0.5).round(), lay.title_y, theme::TITLE, fade(theme::INK, k));
    let filled = |i: usize| if i < m.done { ease(t, 0.2 + i as f32 * CLEAR_S, 0.3) } else { 0.0 };
    paint_strip(m.stages, Some(m.done), filled, k, lay.strip, font, out);
    faded_box(out, lay.panel, theme::panel_box(1.0, theme::PANEL_PAD), k);
    if let Some(car) = lay.car {
        paint_car(m, k, car, font, out);
        let x = car.right() + theme::PANEL_PAD as f32;
        out.solid(Rect::new(x, car.y, 2.0, car.h), fade(theme::MUTED, k * 0.6));
    }
    paint_details(m, t, k, lay.details, lay.car.is_some(), font, out);
}

pub(super) fn paint_strip(stages: usize, next: Option<usize>, filled: impl Fn(usize) -> f32, k: f32, strip: Rect, font: &FontMetrics, out: &mut DrawList) {
    let step = (strip.w + STRIP_GAP) / stages as f32;
    for i in 0..stages {
        let (x, end) = ((strip.x + i as f32 * step).round(), (strip.x + (i + 1) as f32 * step - STRIP_GAP).round());
        let r = Rect::new(x, strip.y, end - x, strip.h);
        let next = next == Some(i);
        faded_box(out, r, theme::btn_box(if next { theme::SURFACE_HOVER } else { theme::BLACK }, next), k);
        let fill = filled(i);
        out.solid(Rect::new(r.x, r.y, (r.w * fill).round(), r.h), fade(theme::GREEN, k));
        let n = (i + 1).to_string();
        let ink = if fill > 0.5 { theme::BLACK } else if next { theme::INK } else { theme::INK_DIM };
        out.text(font, &n, r.x + (r.w - font.width(&n, theme::BODY)) * 0.5, r.y + (r.h - font.height(theme::BODY)) * 0.5, theme::BODY, fade(ink, k));
    }
}

fn paint_car(m: &Roadmap, k: f32, r: Rect, font: &FontMetrics, out: &mut DrawList) {
    let mid = r.x + r.w * 0.5;
    let centred = |out: &mut DrawList, s: &str, y: f32, mult: u32, c: Color| {
        let s = theme::caps(s);
        out.text(font, &s, mid - font.width(&s, mult) * 0.5, y, mult, fade(c, k));
    };
    centred(out, "Opponent", r.y, theme::BODY, theme::INK_DIM);
    let name_y = r.bottom() - font.height(theme::TITLE);
    out.car_preview_big(&m.car, [mid.round(), ((r.y + font.height(theme::BODY) + name_y) * 0.5).round()], CAR_SCALE, [1.0, 1.0, 1.0, k]);
    centred(out, &m.opponent, name_y, theme::TITLE, theme::INK);
}

fn paint_details(m: &Roadmap, t: f32, k: f32, r: Rect, shows_car: bool, font: &FontMetrics, out: &mut DrawList) {
    let line = font.height(theme::BODY);
    out.text(font, &theme::caps("Time to beat"), r.x, r.y, theme::BODY, fade(theme::INK_DIM, k));
    out.text(font, &m.target, r.x, r.y + line, TARGET, fade(theme::GOLD, k));
    let rows = rows(m, shows_car);
    let step = line + theme::GAP as f32;
    let top = r.bottom() - rows.len() as f32 * step + theme::GAP as f32;
    for (i, (label, value, color)) in rows.iter().enumerate() {
        let y = top + i as f32 * step;
        let k = ease(t, 0.15 + i as f32 * 0.08, 0.25);
        let value = theme::caps(value);
        out.text(font, &theme::caps(label), r.x, y, theme::BODY, fade(theme::INK_DIM, k));
        out.text(font, &value, r.right() - font.width(&value, theme::BODY), y, theme::BODY, fade(*color, k));
    }
}
