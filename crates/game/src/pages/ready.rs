//! The last screen before a stage: the car turning between its garage parts and this run's upgrades.

use super::common::PANEL_GAP;
use super::panels::{columns, ease, fade, panel, under_strip, THREE_COLUMNS_MIN_W};
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

pub const TUNE: &str = "tune";

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub icon: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Upgrade {
    pub icon: String,
    pub name: String,
    pub level: i64,
    pub top: i64,
    pub change: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    pub stage: usize,
    pub stages: usize,
    pub car: String,
    pub name: String,
    pub perf: String,
    pub slots: Vec<Option<Part>>,
    pub upgrades: Vec<Upgrade>,
}

const SLOT: f32 = 52.0;
const ROW_H: f32 = 72.0;
const PIP: f32 = 12.0;
const PIP_STEP: f32 = 16.0;
const TIGHT_MIN_H: f32 = 22.0;

pub struct Layout {
    pub strip: Rect,
    pub parts: Rect,
    pub car: Option<Rect>,
    pub upgrades: Rect,
}

pub fn layout(m: &Ready, area: Rect) -> Layout {
    let (strip, body) = under_strip(area);
    if body.w >= THREE_COLUMNS_MIN_W {
        let [parts, car, upgrades] = columns(body, [1.0; 3]);
        return Layout { strip, parts, car: Some(car), upgrades };
    }
    let (a, b) = (m.slots.len().max(1) as f32 + 1.5, m.upgrades.len().max(1) as f32 + 1.5);
    let h = body.h - PANEL_GAP;
    let parts = Rect::new(body.x, body.y, body.w, (h * a / (a + b)).round());
    Layout { strip, parts, car: None, upgrades: Rect::new(body.x, parts.bottom() + PANEL_GAP, body.w, h - parts.h) }
}

pub fn fit_change(change: &str, width: f32, font: &FontMetrics) -> String {
    let mut out = String::new();
    for piece in change.split(", ") {
        let longer = if out.is_empty() { piece.to_string() } else { format!("{out}, {piece}") };
        if font.width(&theme::caps(&longer), theme::BODY) > width {
            break;
        }
        out = longer;
    }
    out
}

pub fn paint(m: &Ready, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let lay = layout(m, area);
    out.strip(font, lay.strip, |i| if i + 1 < m.stage { 1.0 } else { 0.0 }, m.stages, Some(m.stage.saturating_sub(1)));
    let rows = panel(out, font, lay.parts, "Fitted parts");
    paint_parts(m, t, rows, font, out);
    if let Some(r) = lay.car {
        let inner = panel(out, font, r, "Your car");
        super::panels::car(out, font, inner, &m.car, &m.name, &m.perf, t);
    }
    let rows = panel(out, font, lay.upgrades, "This run");
    paint_upgrades(m, t, rows, font, out);
}

struct Rows {
    h: f32,
    roomy: bool,
}

fn rows(r: Rect, n: usize) -> Rows {
    let h = (r.h / n.max(1) as f32).floor();
    if h >= ROW_H - 10.0 { Rows { h: h.min(ROW_H), roomy: true } } else { Rows { h: h.clamp(TIGHT_MIN_H, 40.0), roomy: false } }
}

fn row(r: Rect, i: usize, h: f32, t: f32) -> (Rect, f32) {
    (Rect::new(r.x, r.y + i as f32 * h, r.w, h), ease(t, 0.15 + i as f32 * 0.08, 0.25))
}

fn slot_rect(r: Rect) -> Rect {
    Rect::new(r.x, (r.y + (r.h - SLOT) * 0.5).round(), SLOT, SLOT)
}

fn text_x(r: Rect, roomy: bool) -> f32 {
    if roomy { r.x + SLOT + PANEL_GAP } else { r.x }
}

fn paint_parts(m: &Ready, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let size = rows(area, m.slots.len());
    for (i, slot) in m.slots.iter().enumerate() {
        let (r, k) = row(area, i, size.h, t);
        let (icon, name, color) = slot.as_ref().map_or(("", "Empty slot", theme::MUTED), |p| (p.icon.as_str(), p.name.as_str(), theme::INK));
        out.faded(k, |out| {
            if size.roomy {
                out.slot(font, slot_rect(r), icon, theme::INK);
            }
            let x = text_x(r, size.roomy);
            let lines = if size.roomy { font.wrap(&theme::caps(name), theme::BODY, r.right() - x) } else { vec![theme::caps(name)] };
            let h = font.height(theme::BODY);
            for (j, l) in lines.iter().take(2).enumerate() {
                let y = r.y + (r.h - h * lines.len().min(2) as f32) * 0.5 + j as f32 * h;
                out.text(font, l, x, font.centred_y(Rect::new(x, y, 1.0, h), theme::BODY), theme::BODY, color);
            }
        });
    }
}

fn paint_upgrades(m: &Ready, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let line = font.height(theme::BODY);
    if m.upgrades.is_empty() {
        out.text(font, &theme::caps("No upgrades yet"), area.x, area.y + 4.0, theme::BODY, fade(theme::MUTED, ease(t, 0.15, 0.25)));
    }
    let size = rows(area, m.upgrades.len());
    for (i, u) in m.upgrades.iter().enumerate() {
        let (r, k) = row(area, i, size.h, t);
        let x = text_x(r, size.roomy);
        let change = if size.roomy { fit_change(&u.change, r.right() - x, font) } else { String::new() };
        let block = if change.is_empty() { line } else { 2.0 * line + theme::LINE_SPACING };
        let y = (r.y + (r.h - block) * 0.5).round();
        out.faded(k, |out| {
            if size.roomy {
                out.icon(font, &u.icon, slot_rect(r), theme::INK);
            }
            out.text(font, &theme::caps(&u.name), x, y, theme::BODY, theme::INK);
            out.text(font, &theme::caps(&change), x, y + line + theme::LINE_SPACING, theme::BODY, theme::GREEN);
            let left = r.right() - u.top as f32 * PIP_STEP + PIP_STEP - PIP;
            for p in 0..u.top {
                let pip = Rect::new(left + p as f32 * PIP_STEP, (y + (line - PIP) * 0.5).round(), PIP, PIP);
                if p < u.level {
                    out.solid(pip, theme::GREEN);
                } else {
                    out.outline(pip, 1.0, theme::MUTED);
                }
            }
        });
    }
}
