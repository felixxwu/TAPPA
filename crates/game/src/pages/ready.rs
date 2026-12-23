//! The last screen before a stage: the car's garage parts on the left and this run's upgrades on the right, drawn either side of the orbiting car.

use super::common::TILE_H;
use super::roadmap::{ease, fade, faded_box};
use ui::theme::{self, Color};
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
    pub slots: Vec<Option<Part>>,
    pub upgrades: Vec<Upgrade>,
}

const SIDE: f32 = 24.0;
const PANEL_W: f32 = 360.0;
const PANEL_MIN_W: f32 = 290.0;
const CAR_GAP: f32 = 170.0;
const ICON: f32 = 40.0;
const ROW_H: f32 = 72.0;
const PIP: f32 = 12.0;
const PIP_STEP: f32 = 16.0;

pub struct Layout {
    pub title_y: f32,
    pub parts: Rect,
    pub upgrades: Rect,
    pub row_h: f32,
    pub roomy: bool,
}

pub fn layout(m: &Ready, area: Rect, font: &FontMetrics) -> Layout {
    let (pad, gap, line) = (theme::PANEL_PAD as f32, theme::GAP as f32, font.height(theme::BODY));
    let title_y = (area.y + area.h * 0.05).round();
    let top = title_y + font.height(theme::TITLE) + gap;
    let bottom = area.bottom() - theme::PAGE_BOTTOM_MARGIN - TILE_H - 2.0 * gap;
    let (parts_n, upgrades_n) = (m.slots.len().max(1), m.upgrades.len().max(1));
    let height = |rows: usize, row_h: f32| (2.0 * pad + line + rows as f32 * row_h).round();
    let side_w = ((area.w - 2.0 * SIDE - CAR_GAP) * 0.5).floor().min(PANEL_W);
    let tight = line + theme::GAP_TIGHT as f32;
    if side_w >= PANEL_MIN_W {
        let rows = parts_n.max(upgrades_n);
        let roomy = height(rows, ROW_H) <= bottom - top;
        let row_h = if roomy { ROW_H } else { tight };
        let h = height(rows, row_h);
        let y = (top + (bottom - top - h) * 0.5).round();
        let (left, right) = (area.x + SIDE, area.right() - SIDE - side_w);
        return Layout { title_y, parts: Rect::new(left, y, side_w, h), upgrades: Rect::new(right, y, side_w, h), row_h, roomy };
    }
    let w = (area.w - 2.0 * SIDE).min(PANEL_W).floor();
    let x = (area.x + (area.w - w) * 0.5).round();
    let parts = Rect::new(x, top, w, height(parts_n, tight));
    let upgrades = Rect::new(x, parts.bottom() + gap, w, height(upgrades_n, tight));
    Layout { title_y, parts, upgrades, row_h: tight, roomy: false }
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
    let lay = layout(m, area, font);
    let k = ease(t, 0.0, 0.25);
    let title = theme::caps(&format!("Ready for stage {} of {}", m.stage, m.stages));
    out.shadowed_text(font, &title, (area.x + (area.w - font.width(&title, theme::TITLE)) * 0.5).round(), lay.title_y, theme::TITLE, fade(theme::GOLD, k));
    paint_parts(m, t, k, &lay, font, out);
    paint_upgrades(m, t, k, &lay, font, out);
}

fn paint_panel(r: Rect, heading: &str, k: f32, font: &FontMetrics, out: &mut DrawList) -> Rect {
    let pad = theme::PANEL_PAD as f32;
    faded_box(out, r, theme::panel_box(1.0, theme::PANEL_PAD), k);
    let inner = Rect::new(r.x + pad, r.y + pad, r.w - 2.0 * pad, r.h - 2.0 * pad);
    out.text(font, &theme::caps(heading), inner.x, inner.y, theme::BODY, fade(theme::INK_DIM, k));
    Rect::new(inner.x, inner.y + font.height(theme::BODY), inner.w, inner.h - font.height(theme::BODY))
}

fn row(rows: Rect, i: usize, lay: &Layout, t: f32, out: &mut DrawList) -> (Rect, f32) {
    let k = ease(t, 0.15 + i as f32 * 0.08, 0.25);
    let r = Rect::new(rows.x, rows.y + i as f32 * lay.row_h, rows.w, lay.row_h);
    if lay.roomy && i > 0 {
        out.solid(Rect::new(r.x, r.y, r.w, 1.0), fade(theme::MUTED, k * 0.6));
    }
    (r, k)
}

fn icon_rect(r: Rect) -> Rect {
    Rect::new(r.x, (r.y + (r.h - ICON) * 0.5).round(), ICON, ICON)
}

fn text_x(r: Rect, lay: &Layout) -> f32 {
    if lay.roomy { r.x + ICON + theme::GAP as f32 } else { r.x }
}

fn paint_parts(m: &Ready, t: f32, k: f32, lay: &Layout, font: &FontMetrics, out: &mut DrawList) {
    let rows = paint_panel(lay.parts, "Fitted parts", k, font, out);
    for (i, slot) in m.slots.iter().enumerate() {
        let (r, k) = row(rows, i, lay, t, out);
        let (name, color) = slot.as_ref().map_or(("Empty slot", theme::MUTED), |p| (p.name.as_str(), theme::INK));
        if lay.roomy {
            match slot {
                Some(p) => out.icon(font, &p.icon, icon_rect(r), fade(theme::INK, k)),
                None => outline(icon_rect(r), fade(theme::MUTED, k), out),
            }
        }
        let y = (r.y + (r.h - font.height(theme::BODY)) * 0.5).round();
        out.text(font, &theme::caps(name), text_x(r, lay), y, theme::BODY, fade(color, k));
    }
}

fn paint_upgrades(m: &Ready, t: f32, k: f32, lay: &Layout, font: &FontMetrics, out: &mut DrawList) {
    let rows = paint_panel(lay.upgrades, "This run", k, font, out);
    let line = font.height(theme::BODY);
    if m.upgrades.is_empty() {
        let (r, k) = row(rows, 0, lay, t, out);
        out.text(font, &theme::caps("No upgrades yet"), r.x, (r.y + (r.h - line) * 0.5).round(), theme::BODY, fade(theme::MUTED, k));
    }
    for (i, u) in m.upgrades.iter().enumerate() {
        let (r, k) = row(rows, i, lay, t, out);
        let x = text_x(r, lay);
        let change = if lay.roomy { fit_change(&u.change, r.right() - x, font) } else { String::new() };
        let block = if change.is_empty() { line } else { 2.0 * line + theme::LINE_SPACING };
        let y = (r.y + (r.h - block) * 0.5).round();
        if lay.roomy {
            out.icon(font, &u.icon, icon_rect(r), fade(theme::INK, k));
        }
        out.text(font, &theme::caps(&u.name), x, y, theme::BODY, fade(theme::INK, k));
        out.text(font, &theme::caps(&change), x, y + line + theme::LINE_SPACING, theme::BODY, fade(theme::GREEN, k));
        let left = r.right() - u.top as f32 * PIP_STEP + PIP_STEP - PIP;
        for p in 0..u.top {
            let pip = Rect::new(left + p as f32 * PIP_STEP, (y + (line - PIP) * 0.5).round(), PIP, PIP);
            if p < u.level {
                out.solid(pip, fade(theme::GREEN, k));
            } else {
                outline(pip, fade(theme::MUTED, k), out);
            }
        }
    }
}

fn outline(r: Rect, c: Color, out: &mut DrawList) {
    for side in [Rect::new(r.x, r.y, r.w, 1.0), Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), Rect::new(r.x, r.y + 1.0, 1.0, r.h - 2.0), Rect::new(r.right() - 1.0, r.y + 1.0, 1.0, r.h - 2.0)] {
        out.solid(side, c);
    }
}
