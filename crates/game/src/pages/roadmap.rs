//! The briefing before each stage: the opponent, the shape of the route, and what the stage asks and pays.

use super::panels::{centred, columns, ease, fade, line_step, lines, panel, under_strip, Line, THREE_COLUMNS_MIN_W};
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Roadmap {
    pub stages: usize,
    pub done: usize,
    pub retries: i64,
    pub car: String,
    pub opponent: String,
    pub perf: String,
    pub target: String,
    pub length_m: f32,
    pub weather: String,
    pub pay: i64,
    pub route: Vec<[f32; 2]>,
}

const TARGET: u32 = theme::BODY * 4;
const CLEAR_S: f32 = 0.15;
const ROUTE_DOTS: usize = 180;
const ROUTE_DOT: f32 = 4.0;
const ROUTE_LAPS_PER_S: f32 = 0.06;

pub struct Layout {
    pub strip: Rect,
    pub car: Option<Rect>,
    pub route: Option<Rect>,
    pub details: Rect,
}

pub fn layout(area: Rect) -> Layout {
    let (strip, body) = under_strip(area);
    if body.w < THREE_COLUMNS_MIN_W {
        return Layout { strip, car: None, route: None, details: body };
    }
    let [car, route, details] = columns(body, [1.0; 3]);
    Layout { strip, car: Some(car), route: Some(route), details }
}

fn rows(m: &Roadmap, alone: bool) -> Vec<Line> {
    let mut out = Vec::new();
    let mut add = |label: &str, value: String, color| {
        let start = 0.15 + out.len() as f32 * 0.08;
        out.push(Line::new(label, value, color, start));
    };
    if alone {
        add("Opponent", m.opponent.clone(), theme::INK);
        add("Length", length_text(m), theme::INK);
    }
    if !m.weather.is_empty() {
        add("Weather", m.weather.clone(), theme::INK);
    }
    add("Pays", ui::number::money(m.pay), theme::MONEY);
    add("Retries left", m.retries.to_string(), if m.retries > 0 { theme::GREEN } else { theme::RED });
    out
}

fn length_text(m: &Roadmap) -> String {
    format!("{} m", ui::number::grouped(m.length_m.round() as i64))
}

pub fn fit_route(route: &[[f32; 2]], r: Rect) -> Vec<[f32; 2]> {
    let ends = |i: usize| route.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])));
    let ((x0, x1), (y0, y1)) = (ends(0), ends(1));
    let k = (r.w / (x1 - x0).max(1.0)).min(r.h / (y1 - y0).max(1.0));
    let c = r.center();
    route.iter().map(|p| [c[0] + (p[0] - (x0 + x1) * 0.5) * k, c[1] + (p[1] - (y0 + y1) * 0.5) * k]).collect()
}

fn along(line: &[[f32; 2]], n: usize) -> Vec<[f32; 2]> {
    let mut at = vec![0.0f32];
    for w in line.windows(2) {
        at.push(at[at.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let total = at[at.len() - 1];
    let mut i = 0;
    (0..n)
        .map(|k| {
            let d = total * k as f32 / (n - 1) as f32;
            while i + 2 < line.len() && at[i + 1] < d {
                i += 1;
            }
            let t = ((d - at[i]) / (at[i + 1] - at[i]).max(1e-6)).clamp(0.0, 1.0);
            [line[i][0] + (line[i + 1][0] - line[i][0]) * t, line[i][1] + (line[i + 1][1] - line[i][1]) * t]
        })
        .collect()
}

fn paint_route(m: &Roadmap, t: f32, r: Rect, font: &FontMetrics, out: &mut DrawList) {
    let line = font.height(theme::BODY);
    centred(out, font, &length_text(m), r, r.bottom() - line, theme::BODY, theme::INK);
    if m.route.len() < 2 {
        return;
    }
    let field = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, r.h - line - 28.0);
    let dots = along(&fit_route(&m.route, field), ROUTE_DOTS);
    let dot = |p: [f32; 2], s: f32| Rect::new((p[0] - s * 0.5).round(), (p[1] - s * 0.5).round(), s, s);
    let here = ((t * ROUTE_LAPS_PER_S).fract() * (ROUTE_DOTS - 1) as f32) as usize;
    for (i, p) in dots.iter().enumerate() {
        out.solid(dot(*p, ROUTE_DOT), if i <= here { theme::GREEN } else { theme::MUTED });
    }
    for (p, c) in [(dots[0], theme::INK), (dots[ROUTE_DOTS - 1], theme::INK), (dots[here], theme::GOLD)] {
        out.solid(dot(p, 14.0), theme::BLACK);
        out.outline(dot(p, 14.0), theme::LINE_W, c);
    }
}

pub fn paint(m: &Roadmap, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    if m.stages == 0 {
        return;
    }
    let lay = layout(area);
    out.strip(font, lay.strip, |i| if i < m.done { ease(t, 0.2 + i as f32 * CLEAR_S, 0.3) } else { 0.0 }, m.stages, Some(m.done));
    if let Some(r) = lay.car {
        let inner = panel(out, font, r, "Opponent");
        super::panels::car(out, font, inner, &m.car, &m.opponent, &m.perf, t);
    }
    if let Some(r) = lay.route {
        let inner = panel(out, font, r, "Route");
        paint_route(m, t, inner, font, out);
    }
    let r = panel(out, font, lay.details, "Time to beat");
    centred(out, font, &m.target, r, r.y, TARGET, fade(theme::GOLD, ease(t, 0.0, 0.25)));
    let rows = rows(m, lay.car.is_none());
    let top = font.height(TARGET) + 16.0;
    let body = Rect::new(r.x, r.y + top, r.w, r.h - top);
    let used = line_step(font, body, rows.len()) * (rows.len() - 1) as f32 + font.height(theme::BODY);
    lines(out, font, Rect::new(body.x, (body.bottom() - used).round(), body.w, used), &rows, t);
}
