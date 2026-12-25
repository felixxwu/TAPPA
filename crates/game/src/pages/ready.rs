//! The last screen before a stage: garage parts and this run's upgrades on either side of the car standing on the road.

use super::common::{PANEL_GAP, TOTAL_LABEL};
use super::panels::{columns, ease, fade, panel, under_strip, THREE_COLUMNS_MIN_W};
use ui::theme;
use ui::{DrawList, FontMetrics, Quad, Rect};

pub const TUNE: &str = "tune";

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub icon: String,
    pub name: String,
    pub gain: String,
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
    pub total: String,
    pub upgrades: Vec<Upgrade>,
}

impl Ready {
    fn part_rows(&self) -> usize {
        self.slots.len() + usize::from(!self.total.is_empty())
    }
}

const SLOT: f32 = 52.0;
const ROW_H: f32 = 72.0;
const PIP: f32 = 12.0;
const PIP_STEP: f32 = 16.0;
const TIGHT_MIN_H: f32 = 22.0;
const STACKED_ROW_H: f32 = 28.0;
const STACKED_FRAME_H: f32 = 56.0;

pub struct Layout {
    pub strip: Rect,
    pub parts: Rect,
    pub upgrades: Rect,
}

pub fn layout(m: &Ready, area: Rect) -> Layout {
    let (strip, body) = under_strip(area);
    if body.w >= THREE_COLUMNS_MIN_W {
        let [parts, _, upgrades] = columns(body, [1.0; 3]);
        return Layout { strip, parts, upgrades };
    }
    let (a, b) = (m.part_rows().max(1) as f32 + 1.5, m.upgrades.len().max(1) as f32 + 1.5);
    let h = body.h - PANEL_GAP;
    let share = |rows: f32| (h * rows / (a + b)).round().min(STACKED_FRAME_H + (rows - 1.5) * STACKED_ROW_H);
    let low = share(b);
    Layout { strip, parts: Rect::new(body.x, body.y, body.w, share(a)), upgrades: Rect::new(body.x, body.bottom() - low, body.w, low) }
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
    let rows = panel(out, font, lay.upgrades, "This run");
    paint_upgrades(m, t, rows, font, out);
}

pub const LEAVE_S: f32 = 0.5;
pub(crate) const PATTERN_PERIOD: f32 = 4.0;

pub struct Leaving {
    quads: Vec<Quad>,
    layout: Layout,
    foot: f32,
    screen: [f32; 2],
    t: f32,
}

impl Leaving {
    pub fn new(m: &Ready, area: Rect, screen: [f32; 2], quads: Vec<Quad>) -> Leaving {
        Leaving { quads, layout: layout(m, area), foot: area.bottom(), screen, t: 0.0 }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        self.t += dt;
        self.t < LEAVE_S
    }

    fn way_out(&self, q: &Quad) -> [f32; 2] {
        let c = [q.rect[0] + q.rect[2] * 0.5, q.rect[1] + q.rect[3] * 0.5];
        if c[1] < self.layout.strip.bottom() {
            [0.0, -self.layout.strip.bottom()]
        } else if c[1] >= self.foot {
            [0.0, self.screen[1] - self.foot]
        } else if self.layout.parts.contains(c) {
            [-self.layout.parts.right(), 0.0]
        } else {
            [self.screen[0] - self.layout.upgrades.x, 0.0]
        }
    }

    pub fn paint(&self, out: &mut DrawList) {
        let k = (self.t / LEAVE_S).clamp(0.0, 1.0).powi(2);
        out.quads.extend(self.quads.iter().map(|q| {
            let by = self.way_out(q).map(|d| d.signum() * (d.abs() * k / PATTERN_PERIOD).ceil() * PATTERN_PERIOD);
            q.moved(by)
        }));
    }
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

fn paint_gain(gain: &str, r: Rect, font: &FontMetrics, out: &mut DrawList) -> f32 {
    if gain.is_empty() {
        return 0.0;
    }
    let w = font.width(gain, theme::BODY);
    out.text(font, gain, (r.right() - w).round(), font.centred_y(r, theme::BODY), theme::BODY, theme::role_color(theme::Role::Accent));
    w + PANEL_GAP
}

fn paint_parts(m: &Ready, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let size = rows(area, m.part_rows());
    for (i, slot) in m.slots.iter().enumerate() {
        let (r, k) = row(area, i, size.h, t);
        let (icon, name, color) = slot.as_ref().map_or(("", "Empty slot", theme::MUTED), |p| (p.icon.as_str(), p.name.as_str(), theme::INK));
        out.faded(k, |out| {
            if size.roomy {
                out.slot(font, slot_rect(r), icon, theme::INK);
            }
            let x = text_x(r, size.roomy);
            let gain = slot.as_ref().map_or("", |p| p.gain.as_str());
            let room = r.right() - x - paint_gain(gain, r, font, out);
            let lines = if size.roomy { font.wrap(&theme::caps(name), theme::BODY, room) } else { vec![theme::caps(name)] };
            let h = font.height(theme::BODY);
            for (j, l) in lines.iter().take(2).enumerate() {
                let y = r.y + (r.h - h * lines.len().min(2) as f32) * 0.5 + j as f32 * h;
                out.text(font, l, x, font.centred_y(Rect::new(x, y, 1.0, h), theme::BODY), theme::BODY, color);
            }
        });
    }
    if !m.total.is_empty() {
        let (r, k) = row(area, m.slots.len(), size.h, t);
        out.faded(k, |out| {
            out.text(font, &theme::caps(TOTAL_LABEL), r.x, font.centred_y(r, theme::BODY), theme::BODY, theme::INK);
            paint_gain(&m.total, r, font, out);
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
            let (added, most) = (u.level - 1, u.top - 1);
            let left = r.right() - most as f32 * PIP_STEP + PIP_STEP - PIP;
            for p in 0..most {
                let pip = Rect::new(left + p as f32 * PIP_STEP, (y + (line - PIP) * 0.5).round(), PIP, PIP);
                if p < added {
                    out.solid(pip, theme::GREEN);
                } else {
                    out.outline(pip, 1.0, theme::MUTED);
                }
            }
        });
    }
}
