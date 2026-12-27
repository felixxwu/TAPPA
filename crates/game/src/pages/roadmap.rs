//! The briefing before each stage: your car against the opponent's, the shape of the route, and what the stage asks and pays.

use super::common::PANEL_GAP;
use super::panels::{centred, columns, ease, fade, panel, under_strip, THREE_COLUMNS_MIN_W};
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    pub car: String,
    pub name: String,
    pub perf: String,
    pub gain: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Roadmap {
    pub stages: usize,
    pub done: usize,
    pub retries: i64,
    pub you: Side,
    pub opponent: Side,
    pub target: String,
    pub length_m: f32,
    pub weather: String,
    pub pay: i64,
    pub route: Vec<[f32; 2]>,
}

const VERSUS: u32 = theme::BODY * 4;
const CLEAR_S: f32 = 0.15;
const ROUTE_DOTS: usize = 180;
const ROUTE_DOT: f32 = 4.0;
const ROUTE_LAPS_PER_S: f32 = 0.06;
const LOW_SHARE: f32 = 0.32;
const LOW_MIN_H: f32 = 104.0;
const STACKED_FACTS_H: f32 = 160.0;
const STACK_PAD: f32 = 6.0;
const ROUTE_TO_FACTS: [f32; 2] = [3.0, 4.0];
const LEAN: f32 = 0.4;
const LEAN_MAX: f32 = 0.12;
const SLASH_W: f32 = 6.0;
const BAND_H: f32 = 4.0;
const CAR_LONG_PX: f32 = ui::PREVIEW_PX / 1.4;
const CAR_TALL_PX: f32 = CAR_LONG_PX * 0.4;
const CAR_SHARE: f32 = 0.84;
const CAR_OVERHANG: f32 = 16.0;
const ROUTE_TURNS: usize = 36;
const ROUTE_LEFT: f32 = 84.0;
const LENGTH_IN: [f32; 2] = [12.0, 10.0];
const ROUTE_PAD: f32 = 20.0;
const SMALL_VERSUS_BELOW: f32 = 480.0;
const CAR_MARGIN: f32 = 12.0;
const SLIDE_PX: f32 = 48.0;

pub struct Layout {
    pub strip: Rect,
    pub cars: Rect,
    pub route: Option<Rect>,
    pub facts: Rect,
}

pub fn layout(area: Rect) -> Layout {
    let (strip, body) = under_strip(area);
    let wide = body.w >= THREE_COLUMNS_MIN_W;
    let low = if wide { (body.h * LOW_SHARE).round().max(LOW_MIN_H) } else { STACKED_FACTS_H };
    let cars = Rect::new(body.x, body.y, body.w, body.h - low - PANEL_GAP);
    let under = Rect::new(body.x, body.bottom() - low, body.w, low);
    if !wide {
        return Layout { strip, cars, route: None, facts: under };
    }
    let [route, facts] = columns(under, ROUTE_TO_FACTS);
    Layout { strip, cars, route: Some(route), facts }
}

fn facts(m: &Roadmap, length: bool) -> Vec<(&'static str, String, Color)> {
    let mut out = vec![("Time to beat", m.target.clone(), theme::GOLD)];
    if length {
        out.push(("Length", length_text(m), theme::INK));
    }
    if !m.weather.is_empty() {
        out.push(("Condition", m.weather.clone(), theme::INK));
    }
    out.push(("Pays", ui::number::money(m.pay), theme::MONEY));
    out.push(("Stage retries", m.retries.to_string(), if m.retries > 0 { theme::GREEN } else { theme::RED }));
    out
}

fn length_text(m: &Roadmap) -> String {
    format!("{} m", ui::number::grouped(m.length_m.round() as i64))
}

fn bounds(line: &[[f32; 2]]) -> Rect {
    let ends = |i: usize| line.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])));
    let ((x0, x1), (y0, y1)) = (ends(0), ends(1));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn turned(line: &[[f32; 2]], angle: f32) -> Vec<[f32; 2]> {
    let (s, c) = angle.sin_cos();
    line.iter().map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c]).collect()
}

pub fn fit_route(route: &[[f32; 2]], r: Rect) -> Vec<[f32; 2]> {
    let scale = |b: Rect| (r.w / b.w.max(1.0)).min(r.h / b.h.max(1.0));
    let ways = (0..ROUTE_TURNS).map(|i| turned(route, i as f32 / ROUTE_TURNS as f32 * std::f32::consts::TAU));
    let best = ways.filter(|w| w[0][0] <= w[w.len() - 1][0]).max_by(|a, b| scale(bounds(a)).total_cmp(&scale(bounds(b))));
    let line = best.unwrap_or_else(|| route.to_vec());
    let b = bounds(&line);
    let (k, from, to) = (scale(b), b.center(), r.center());
    line.iter().map(|p| [to[0] + (p[0] - from[0]) * k, to[1] + (p[1] - from[1]) * k]).collect()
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
    panel(out, font, r, "Route");
    out.text(font, &theme::caps(&length_text(m)), r.x + LENGTH_IN[0], r.bottom() - LENGTH_IN[1] - font.height(theme::BODY), theme::BODY, theme::INK);
    if m.route.len() < 2 {
        return;
    }
    let field = Rect::new(r.x + ROUTE_LEFT, r.y + ROUTE_PAD, r.w - ROUTE_LEFT - ROUTE_PAD, r.h - 2.0 * ROUTE_PAD);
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

fn car_px(r: Rect) -> f32 {
    let k = ((r.w + CAR_OVERHANG) / CAR_LONG_PX).min(r.h / CAR_TALL_PX);
    (k * CAR_SHARE * ui::PREVIEW_PX).round().clamp(ui::PREVIEW_PX * 0.5, ui::PREVIEW_SHEET[1])
}

fn paint_side(side: &Side, on_right: bool, gain_row: bool, t: f32, r: Rect, font: &FontMetrics, out: &mut DrawList) {
    let k = ease(t, 0.1, 0.25);
    let line = font.height(theme::BODY);
    let (name, perf, gain, gap) = (theme::caps(&side.name), theme::caps(&side.perf), theme::caps(&side.gain), 12.0);
    let (name_w, perf_w) = (font.width(&name, theme::BODY), font.width(&perf, theme::BODY));
    let big_w = font.width(&perf, theme::TITLE);
    let roomy = name_w + 2.0 * (big_w + gap) <= r.w;
    let one_line = name_w + gap + perf_w <= r.w;
    let foot = if roomy || one_line { line } else { 2.0 * line } + if gain_row { line } else { 0.0 };
    let y = r.bottom() - foot;
    let pic = Rect::new(r.x, r.y, r.w, r.h - foot - 4.0);
    out.preview_px = car_px(pic);
    out.car_preview_big(&side.car, pic.center().map(f32::round), out.preview_px / ui::PREVIEW_PX, [1.0, 1.0, 1.0, k]);
    if roomy {
        centred(out, font, &name, r, y, theme::BODY, fade(theme::INK, k));
        let x = if on_right { r.right() - big_w } else { r.x };
        out.text(font, &perf, x, y + line - font.height(theme::TITLE), theme::TITLE, fade(theme::ACCENT, k));
    } else if one_line {
        let x = if on_right { r.right() - name_w - gap - perf_w } else { r.x };
        out.text(font, &name, x, y, theme::BODY, fade(theme::INK, k));
        out.text(font, &perf, x + name_w + gap, y, theme::BODY, fade(theme::ACCENT, k));
    } else {
        centred(out, font, &name, r, y, theme::BODY, fade(theme::INK, k));
        centred(out, font, &perf, r, y + line, theme::BODY, fade(theme::ACCENT, k));
    }
    if roomy || one_line {
        let x = if on_right { r.right() - font.width(&gain, theme::BODY) } else { r.x };
        out.text(font, &gain, x, r.bottom() - line, theme::BODY, fade(theme::RED, k));
    } else {
        centred(out, font, &gain, r, r.bottom() - line, theme::BODY, fade(theme::RED, k));
    }
}

fn paint_facts(m: &Roadmap, t: f32, r: Rect, stacked: bool, font: &FontMetrics, out: &mut DrawList) {
    out.style_box(r, &theme::panel_box(1.0, 0));
    let facts = facts(m, stacked);
    let label_h = font.height(theme::BODY);
    let mut cell = |i: usize, c: Rect, mult: u32, ruled: bool| {
        let (label, value, color) = &facts[i];
        let k = ease(t, 0.15 + i as f32 * 0.08, 0.25);
        let block = label_h + font.height(mult);
        let y = (c.y + (c.h - block) * 0.5).round();
        centred(out, font, label, c, y, theme::BODY, fade(theme::MUTED, k));
        centred(out, font, value, c, y + label_h, mult, fade(*color, k));
        if ruled {
            out.solid(Rect::new(c.x, y, theme::LINE_W, block), theme::LINE);
        }
    };
    if !stacked {
        let w = r.w / facts.len() as f32;
        for i in 0..facts.len() {
            cell(i, Rect::new((r.x + i as f32 * w).round(), r.y, w.floor(), r.h), theme::TITLE, i > 0);
        }
        return;
    }
    let (w, h) = ((r.w * 0.5).floor(), ((r.h - 2.0 * STACK_PAD) / (facts.len() / 2 + 1) as f32).floor());
    cell(0, Rect::new(r.x, r.y + STACK_PAD, r.w, h), theme::BODY, false);
    for i in 1..facts.len() {
        let (column, row) = ((i - 1) % 2, (i + 1) / 2);
        cell(i, Rect::new(r.x + column as f32 * w, r.y + STACK_PAD + row as f32 * h, w, h), theme::BODY, column == 1);
    }
}

fn paint_split(r: Rect, k: f32, out: &mut DrawList) {
    let (middle, lean) = (r.center()[0], (r.h * LEAN).min(r.w * LEAN_MAX));
    let mut y = r.y;
    while y < r.bottom() {
        let h = BAND_H.min(r.bottom() - y);
        let x = (middle + lean * (0.5 - (y - r.y) / r.h) - SLASH_W * 0.5).round();
        let (left, right) = (Rect::new(r.x, y, x - r.x, h), Rect::new(x + SLASH_W, y, r.right() - x - SLASH_W, h));
        for (side, color, ends) in [(left, theme::GREEN, [1.0, 0.2]), (right, theme::RED, [0.2, 1.0])] {
            out.solid(side, fade(color, 0.12 * k));
            out.checker(side, fade(color, 0.3 * k), ends);
        }
        out.solid(Rect::new(x, y, SLASH_W, h), fade(theme::INK, k));
        y += h;
    }
}

fn paint_cars(m: &Roadmap, t: f32, r: Rect, font: &FontMetrics, out: &mut DrawList) {
    out.style_box(r, &theme::panel_box(1.0, 0));
    let k = ease(t, 0.0, 0.4);
    let edge = theme::LINE_W;
    paint_split(Rect::new(r.x + edge, r.y + edge, r.w - 2.0 * edge, r.h - 2.0 * edge), k, out);
    let half = (r.w * 0.5).round();
    let slide = ((1.0 - k) * SLIDE_PX).round();
    for (side, on_right, x) in [(&m.you, false, r.x - slide), (&m.opponent, true, r.x + half + slide)] {
        let room = Rect::new(x + CAR_MARGIN, r.y + CAR_MARGIN, half - 2.0 * CAR_MARGIN, r.h - 2.0 * CAR_MARGIN);
        paint_side(side, on_right, !m.opponent.gain.is_empty(), t, room, font, out);
    }
    out.tag(font, "Your car", r.x, r.y, theme::GREEN);
    let w = ui::draw::tag_size(font, &theme::caps("Opponent"))[0];
    out.tag(font, "Opponent", r.right() - w, r.y, theme::RED);
    let mult = if r.w < SMALL_VERSUS_BELOW { theme::TITLE } else { VERSUS };
    let (w, h) = (font.width("VS", mult) + 24.0, font.height(mult) + 8.0);
    let c = r.center();
    let plate = Rect::new((c[0] - w * 0.5).round(), (c[1] - h * 0.5).round(), w, h);
    out.faded(ease(t, 0.3, 0.2), |out| {
        out.solid(plate, theme::BLACK);
        out.outline(plate, theme::LINE_W, theme::INK);
        out.text_in(font, "VS", plate, mult, theme::INK);
    });
}

pub fn paint(m: &Roadmap, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    if m.stages == 0 {
        return;
    }
    let lay = layout(area);
    out.strip(font, lay.strip, |i| if i < m.done { ease(t, 0.2 + i as f32 * CLEAR_S, 0.3) } else { 0.0 }, m.stages, Some(m.done));
    paint_cars(m, t, lay.cars, font, out);
    if let Some(r) = lay.route {
        paint_route(m, t, r, font, out);
    }
    paint_facts(m, t, lay.facts, lay.route.is_none(), font, out);
}
