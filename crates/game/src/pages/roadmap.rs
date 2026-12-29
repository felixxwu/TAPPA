//! The briefing before each stage: a speed trap stage shows its traps along the route, a lap race shows the loop and the opponent beside your car.

use super::common::PANEL_GAP;
use super::panels::{columns, ease, fade, panel, under_strip, THREE_COLUMNS_MIN_W};
use crate::world_systems::run::compare::Stat;
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Opponent {
    pub car: String,
    pub name: String,
    pub pi: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrapMark {
    pub along: f32,
    pub mph: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Roadmap {
    pub stages: usize,
    pub done: usize,
    pub races: Vec<usize>,
    pub retries: i64,
    pub opponent: Opponent,
    pub duel: Vec<Stat>,
    pub length_m: f32,
    pub laps: usize,
    pub weather: String,
    pub pay: i64,
    pub route: Vec<[f32; 2]>,
    pub traps: Vec<TrapMark>,
}

impl Roadmap {
    pub fn is_race(&self) -> bool {
        self.traps.is_empty()
    }
}

const CLEAR_S: f32 = 0.15;
const ROUTE_DOTS: usize = 420;
const ROUTE_DOT: f32 = 6.0;
const ROUTE_LAPS_PER_S: f32 = 0.06;
const ROUTE_TURNS: usize = 36;
const ROUTE_PAD: f32 = 30.0;
const ROUTE_TOP: f32 = 40.0;
const ROUTE_FOOT: f32 = 24.0;
const MARK: f32 = 14.0;
pub(super) const SIGN_R: f32 = 17.0;
const SIGN_RING: f32 = 4.0;
const SIGNS_FROM_H: f32 = 240.0;
const SIGN_RED: Color = [0.81, 0.12, 0.13, 1.0];
const RACE_COLUMNS: [f32; 2] = [1.5, 1.0];
const DUEL_H: f32 = 200.0;
const CAR_LONG_PX: f32 = ui::PREVIEW_PX / 1.4;
const CAR_TALL_PX: f32 = CAR_LONG_PX * 0.4;
const CAR_SHARE: f32 = 0.9;

pub struct Layout {
    pub strip: Rect,
    pub route: Option<Rect>,
    pub race: Option<[Rect; 2]>,
}

fn split(r: Rect, low: f32) -> [Rect; 2] {
    let low = low.round();
    [Rect::new(r.x, r.y, r.w, r.h - low - PANEL_GAP), Rect::new(r.x, r.bottom() - low, r.w, low)]
}

pub fn layout(area: Rect, race: bool) -> Layout {
    let (strip, body) = under_strip(area);
    if !race {
        return Layout { strip, route: Some(body), race: None };
    }
    if body.w < THREE_COLUMNS_MIN_W {
        return Layout { strip, route: None, race: Some(split(body, DUEL_H)) };
    }
    let [route, side] = columns(body, RACE_COLUMNS);
    Layout { strip, route: Some(route), race: Some(split(side, DUEL_H.min(side.h * 0.55))) }
}

fn length_text(m: &Roadmap) -> String {
    let laps = m.laps.max(1);
    let lap = format!("{} m", ui::number::grouped((m.length_m / laps as f32).round() as i64));
    if laps > 1 { format!("{laps} laps of {lap}") } else { lap }
}

fn stakes(m: &Roadmap) -> String {
    let weather = if m.weather.is_empty() { String::new() } else { format!("{}   ", m.weather) };
    format!("{weather}Pays {}", ui::number::money(m.pay))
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

fn right_text(out: &mut DrawList, font: &FontMetrics, s: &str, right: f32, y: f32, color: Color) {
    let s = theme::caps(s);
    out.text(font, &s, right - font.width(&s, theme::BODY), y, theme::BODY, color);
}

pub(super) fn paint_sign(p: [f32; 2], mph: i64, k: f32, scale: f32, font: &FontMetrics, out: &mut DrawList) {
    let c = p.map(f32::round);
    let r = (SIGN_R * scale).round();
    out.disc(c, r, fade(SIGN_RED, k));
    out.disc(c, r - (SIGN_RING * scale).round(), fade(theme::INK, k));
    let mult = if scale >= 2.0 { theme::TITLE } else { theme::BODY };
    out.text_in(font, &mph.to_string(), Rect::new(c[0] - r, c[1] - r, 2.0 * r, 2.0 * r), mult, fade(theme::BLACK, k));
}

fn paint_route(m: &Roadmap, t: f32, r: Rect, font: &FontMetrics, out: &mut DrawList) {
    out.style_box(r, &theme::panel_box(1.0, 0));
    out.tag(font, if m.is_race() { "Lap race" } else { "Route" }, r.x, r.y, if m.is_race() { theme::RED } else { theme::INK });
    let y = r.bottom() - 12.0 - font.height(theme::BODY);
    out.text(font, &theme::caps(&length_text(m)), r.x + 14.0, y, theme::BODY, theme::INK);
    right_text(out, font, &stakes(m), r.right() - 14.0, y, theme::MUTED);
    if m.route.len() < 2 {
        return;
    }
    let field = Rect::new(r.x + ROUTE_PAD, r.y + ROUTE_TOP, r.w - 2.0 * ROUTE_PAD, r.h - ROUTE_TOP - ROUTE_PAD - ROUTE_FOOT);
    let dots = along(&fit_route(&m.route, field), ROUTE_DOTS);
    let at = |share: f32| dots[(share.clamp(0.0, 1.0) * (ROUTE_DOTS - 1) as f32).round() as usize];
    let square = |p: [f32; 2], s: f32| Rect::new((p[0] - s * 0.5).round(), (p[1] - s * 0.5).round(), s, s);
    for p in &dots {
        out.solid(square(*p, ROUTE_DOT), theme::MUTED);
    }
    if m.is_race() {
        out.solid(square(dots[0], MARK), theme::INK);
    } else {
        out.solid(square(dots[0], MARK), theme::GREEN);
        out.solid(square(dots[ROUTE_DOTS - 1], MARK), theme::INK);
    }
    let here = square(at((t * ROUTE_LAPS_PER_S).fract()), MARK);
    out.solid(here, theme::BLACK);
    out.outline(here, theme::LINE_W, theme::GOLD);
    for (i, trap) in m.traps.iter().enumerate() {
        let k = ease(t, 0.2 + i as f32 * 0.05, 0.2);
        if r.h >= SIGNS_FROM_H {
            paint_sign(at(trap.along), trap.mph, k, 1.0, font, out);
        } else {
            out.solid(square(at(trap.along), 10.0), fade(theme::GOLD, k));
        }
    }
}

fn paint_opponent(m: &Roadmap, t: f32, r: Rect, font: &FontMetrics, out: &mut DrawList) {
    out.style_box(r, &theme::panel_box(1.0, 0));
    out.solid(r, fade(theme::RED, 0.1));
    out.outline(r, theme::LINE_W, theme::RED);
    out.tag(font, &m.opponent.name, r.x, r.y, theme::RED);
    let k = ease(t, 0.1, 0.3);
    let (text_h, big_h) = (font.height(theme::BODY), font.height(theme::TITLE));
    let (left, right, bottom) = (r.x + 14.0, r.right() - 14.0, r.bottom() - 10.0);
    let pic = Rect::new(r.x + 14.0, r.y + 24.0, r.w - 28.0, r.h - 24.0 - big_h - 14.0);
    let fit = (pic.w / CAR_LONG_PX).min(pic.h / CAR_TALL_PX);
    out.preview_px = (fit * CAR_SHARE * ui::PREVIEW_PX).round().clamp(ui::PREVIEW_PX * 0.4, ui::PREVIEW_SHEET[1]);
    out.car_preview_big(&m.opponent.car, pic.center().map(f32::round), out.preview_px / ui::PREVIEW_PX, [1.0, 1.0, 1.0, k]);
    out.text(font, &format!("PI {}", m.opponent.pi), left, bottom - big_h, theme::TITLE, fade(theme::ACCENT, k));
    let lose = if m.retries > 0 { format!("Lose: {} retr{} left", m.retries, if m.retries == 1 { "y" } else { "ies" }) } else { "Lose: rally over".into() };
    right_text(out, font, &lose, right, bottom - 2.0 * text_h, fade(theme::RED, k));
    right_text(out, font, if m.done + 1 < m.stages { "Win: rally goes on" } else { "Win: the car is yours" }, right, bottom - text_h, fade(theme::GREEN, k));
}

fn paint_duel(m: &Roadmap, t: f32, r: Rect, alone: bool, font: &FontMetrics, out: &mut DrawList) {
    let inner = panel(out, font, r, "Head to head");
    let theirs = inner.right();
    let yours = theirs - (inner.w * 0.27).round();
    right_text(out, font, "You", yours, inner.y - 24.0, theme::MUTED);
    right_text(out, font, "Them", theirs, inner.y - 24.0, theme::MUTED);
    let n = m.duel.len() + if alone { 1 } else { 0 };
    let step = super::panels::line_step(font, inner, n);
    for (i, s) in m.duel.iter().enumerate() {
        let (k, y) = (ease(t, 0.2 + i as f32 * 0.08, 0.25), inner.y + i as f32 * step);
        let color = match s.better {
            Some(true) => theme::GREEN,
            Some(false) => theme::RED,
            None => theme::INK,
        };
        out.text(font, &theme::caps(&s.name), inner.x, y, theme::BODY, fade(theme::MUTED, k));
        right_text(out, font, &s.after, yours, y, fade(color, k));
        right_text(out, font, &s.before, theirs, y, fade(theme::INK, k));
    }
    if alone {
        let y = inner.y + m.duel.len() as f32 * step;
        out.text(font, &theme::caps(&length_text(m)), inner.x, y, theme::BODY, theme::INK);
        right_text(out, font, &stakes(m), theirs, y, theme::MUTED);
    }
}

pub fn paint(m: &Roadmap, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    if m.stages == 0 {
        return;
    }
    let lay = layout(area, m.is_race());
    out.strip_with_races(font, lay.strip, |i| if i < m.done { ease(t, 0.2 + i as f32 * CLEAR_S, 0.3) } else { 0.0 }, m.stages, Some(m.done), &m.races);
    if let Some(r) = lay.route {
        paint_route(m, t, r, font, out);
    }
    if let Some([upper, lower]) = lay.race {
        paint_opponent(m, t, upper, font, out);
        paint_duel(m, t, lower, lay.route.is_none(), font, out);
    }
}
