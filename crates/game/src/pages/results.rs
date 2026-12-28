//! The stage-cleared screen: the time against the target beside the pay counting in.

use super::common::PANEL_GAP;
use super::panels::{columns, ease, fade, inside, line_step, lines, panel, under_strip, Line};
use super::stage_graph::StageGraph;
use super::tickets::{self, Tickets};
use crate::world_systems::run::game::time_text;
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    pub stage: usize,
    pub stages: usize,
    pub time_s: Option<f64>,
    pub penalty_s: f64,
    pub target_s: f64,
    pub lines: Vec<(&'static str, i64)>,
    pub purse: i64,
    pub graph: StageGraph,
    pub tickets: Option<Tickets>,
}

impl Results {
    pub fn total(&self) -> i64 {
        self.lines.iter().map(|l| l.1).sum()
    }

    pub fn purse_at(&self, t: f32) -> i64 {
        self.purse - self.total() + counted(self.total(), ease(t, self.counted_at(), PURSE_COUNT_S))
    }

    pub fn counted_on(&self, from: f32, to: f32) -> bool {
        to < self.counted_at() + PURSE_COUNT_S && self.amounts_at(from) != self.amounts_at(to)
    }

    fn amounts_at(&self, t: f32) -> Vec<i64> {
        let lines = self.lines.iter().enumerate().map(|(i, l)| line_at(i, l.1, t));
        lines.chain([self.earned_at(t), self.purse_at(t)]).collect()
    }

    fn earned_at(&self, t: f32) -> i64 {
        counted(self.total(), ease(t, self.total_at(), TOTAL_COUNT_S))
    }

    fn total_at(&self) -> f32 {
        line_start(self.lines.len()) + TOTAL_WAIT_S
    }

    fn counted_at(&self) -> f32 {
        self.total_at() + TOTAL_COUNT_S
    }
}

const FIRST_S: f32 = 0.35;
const LINE_GAP_S: f32 = 0.3;
const COUNT_S: f32 = 0.5;
const TOTAL_WAIT_S: f32 = 0.2;
const TOTAL_COUNT_S: f32 = 0.9;
const PURSE_COUNT_S: f32 = 0.5;
const HOP_S: f32 = 0.3;
const HOP_PX: f32 = 12.0;
const BURST_S: f32 = 1.1;
const COINS: usize = 60;
const BESIDE_MIN_W: f32 = 560.0;
const BIG: u32 = theme::BODY * 4;
const ROWS_BELOW: f32 = 16.0;
const GRAPH_GAP: f32 = 20.0;
const GRAPH_S: f32 = 0.5;

fn line_start(i: usize) -> f32 {
    FIRST_S + i as f32 * LINE_GAP_S
}

fn counted(v: i64, k: f32) -> i64 {
    (v as f64 * k as f64).round() as i64
}

fn line_at(i: usize, v: i64, t: f32) -> i64 {
    counted(v, ease(t, line_start(i), COUNT_S))
}

pub struct Layout {
    pub strip: Rect,
    pub time: Rect,
    pub pay: Rect,
    pub stacked: bool,
}

pub fn layout(r: &Results, area: Rect) -> Layout {
    let (strip, body) = under_strip(area);
    if body.w >= BESIDE_MIN_W {
        let [time, pay] = columns(body, [1.0; 2]);
        return Layout { strip, time, pay, stacked: false };
    }
    let (n_time, n_pay) = (time_rows(r).len() as f32 + 1.6, r.lines.len() as f32 + 2.6);
    let h = body.h - PANEL_GAP;
    let time_h = (h * n_time / (n_time + n_pay)).round();
    let time = Rect::new(body.x, body.y, body.w, time_h);
    Layout { strip, time, pay: Rect::new(body.x, time.bottom() + PANEL_GAP, body.w, h - time_h), stacked: true }
}

pub fn graph_room(r: &Results, lay: &Layout, font: &FontMetrics) -> Option<Rect> {
    let inner = inside(lay.time);
    let (top, n) = (font.height(BIG) + ROWS_BELOW, time_rows(r).len());
    let rows = Rect::new(inner.x, inner.y + top, inner.w, inner.h - top);
    let y = rows.y + (n - 1) as f32 * line_step(font, rows, n) + font.height(theme::BODY) + GRAPH_GAP;
    (!lay.stacked && y < inner.bottom()).then(|| Rect::new(inner.x, y, inner.w, inner.bottom() - y))
}

fn time_rows(r: &Results) -> Vec<Line> {
    let mut out = vec![Line::new("Target", time_text(r.target_s), theme::INK, 0.2)];
    let Some(time_s) = r.time_s else { return out };
    let spare = r.target_s - time_s;
    let (label, color) = if spare >= 0.0 { ("Ahead by", theme::GREEN) } else { ("Behind by", theme::RED) };
    out.push(Line::new(label, format!("{:.2} s", spare.abs()), color, 0.3));
    if r.penalty_s > 0.0 {
        out.push(Line::new("Incl. time penalty", format!("+{:.2} s", r.penalty_s), theme::RED, 0.4));
    }
    out
}

fn pay_rows(r: &Results, t: f32) -> Vec<Line> {
    let mut out: Vec<Line> = r
        .lines
        .iter()
        .enumerate()
        .map(|(i, &(label, v))| {
            Line::new(label, ui::number::money(line_at(i, v, t)), if v > 0 { theme::MONEY } else { theme::INK_DIM }, line_start(i))
        })
        .collect();
    out.push(Line::new("Money", ui::number::money(r.purse_at(t)), theme::INK, r.counted_at()));
    out
}

pub fn paint(r: &Results, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let lay = layout(r, area);
    let filled = |i: usize| match (i + 1).cmp(&r.stage) {
        std::cmp::Ordering::Less => 1.0,
        std::cmp::Ordering::Equal => ease(t, 0.2, 0.4),
        std::cmp::Ordering::Greater => 0.0,
    };
    out.strip(font, lay.strip, filled, r.stages, None);
    if let Some(m) = &r.tickets {
        let (_, body) = under_strip(area);
        let row = font.height(theme::TITLE).ceil() + ROWS_BELOW;
        tickets::paint(m, t, Rect { h: body.h - row, ..body }, font, out);
        let y = body.bottom() - row + ROWS_BELOW;
        let mut text = |s: &str, x: f32, mult, color| out.text(font, &theme::caps(s), x, y, mult, color);
        text(&format!("{} to spend", tickets::count_text(m.to_spend)), body.x, theme::BODY, theme::GOLD);
        let earned = format!("+{}", ui::number::money(r.earned_at(t)));
        text(&earned, body.right() - font.width(&earned, theme::BODY), theme::BODY, theme::MONEY);
        return;
    }
    let (time, color) = r.time_s.map_or(("DNF".into(), theme::RED), |s| (time_text(s), theme::INK));
    column(out, font, lay.time, "Your time", &time, &time, fade(color, ease(t, 0.0, 0.25)), 0.0, &time_rows(r), lay.stacked, t);
    if let Some(room) = graph_room(r, &lay, font) {
        r.graph.paint(out, font, room, ease(t, GRAPH_S, 0.4));
    }
    let since = t - r.counted_at();
    let hop = if r.total() > 0 && (0.0..HOP_S).contains(&since) { (since / HOP_S * std::f32::consts::PI).sin() * HOP_PX } else { 0.0 };
    let total = format!("+{}", ui::number::money(r.earned_at(t)));
    let at = column(out, font, lay.pay, "Earned", &total, "+\u{a3}8.88M", fade(theme::MONEY, ease(t, r.total_at(), 0.2)), hop, &pay_rows(r, t), lay.stacked, t);
    if r.total() > 0 && (0.0..BURST_S).contains(&since) {
        paint_burst(at, since, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn column(out: &mut DrawList, font: &FontMetrics, r: Rect, heading: &str, value: &str, widest: &str, color: theme::Color, hop: f32, rows: &[Line], stacked: bool, t: f32) -> [f32; 2] {
    let inner = panel(out, font, r, heading);
    let (x, y, mult, top) = if stacked {
        (inner.right() - font.width(value, theme::TITLE), r.y + 2.0, theme::TITLE, 6.0)
    } else {
        let mult = (theme::TITLE..=BIG).rev().find(|m| font.width(value, *m).max(font.width(widest, *m)) <= inner.w).unwrap_or(theme::TITLE);
        (inner.x, inner.y, mult, font.height(BIG) + ROWS_BELOW)
    };
    out.text(font, value, x, (y - hop).round(), mult, color);
    lines(out, font, Rect::new(inner.x, inner.y + top, inner.w, inner.h - top), rows, t);
    [x + font.width(value, mult) * 0.5, y + font.height(mult) * 0.5]
}

fn paint_burst(at: [f32; 2], age: f32, out: &mut DrawList) {
    for i in 0..COINS {
        let spread = |m: f32| (i as f32 * m).fract();
        let (angle, speed) = (spread(0.618) * std::f32::consts::TAU, 120.0 + spread(0.414) * 320.0);
        let x = at[0] + angle.cos() * speed * age * 1.4;
        let y = at[1] + angle.sin() * speed * age - 160.0 * age + 480.0 * age * age;
        let size = 6.0 + spread(0.732) * 8.0;
        let flip = (age * 12.0 + i as f32).cos().abs().max(0.2);
        out.solid(Rect::new((x - size * flip * 0.5).round(), y.round(), (size * flip).round(), size.round()), fade(theme::GOLD, 1.0 - age / BURST_S));
    }
}
