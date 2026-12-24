//! The stage-cleared screen: the stage strip over a panel with the time against the target and the pay counting in.

use super::roadmap::{ease, fade, faded_box, paint_strip, STRIP_H};
use crate::world_systems::run::game::time_text;
use ui::theme::{self, Color};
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
}

impl Results {
    pub fn total(&self) -> i64 {
        self.lines.iter().map(|l| l.1).sum()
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
const TITLE_DROP_PX: f32 = 30.0;
const SLIDE_PX: f32 = theme::PANEL_PAD as f32;
const PURSE_COUNT_S: f32 = 0.5;
const HOP_S: f32 = 0.3;
const HOP_PX: f32 = 12.0;
const BURST_S: f32 = 1.1;
const COINS: usize = 60;
const PANEL_MAX_W: f32 = 760.0;
const SIDE: f32 = 24.0;
const COLUMN_MIN_W: f32 = 250.0;
const STACKED_ROW_GAP: f32 = 6.0;
const BIG: u32 = theme::BODY * 4;

fn line_start(i: usize) -> f32 {
    FIRST_S + i as f32 * LINE_GAP_S
}

fn counted(v: i64, k: f32) -> i64 {
    (v as f64 * k as f64).round() as i64
}

pub struct Layout {
    pub title_y: f32,
    pub strip: Rect,
    pub panel: Rect,
    pub time: Rect,
    pub pay: Rect,
    pub stacked: bool,
}

struct Row {
    label: &'static str,
    value: String,
    color: Color,
    start: f32,
}

struct Column {
    label: &'static str,
    value: String,
    color: Color,
    shown: f32,
    hop: f32,
    rows: Vec<Row>,
}

fn head_h(stacked: bool, font: &FontMetrics) -> f32 {
    if stacked { font.height(theme::TITLE) } else { font.height(theme::BODY) + font.height(BIG) + theme::GAP as f32 }
}

fn row_gap(stacked: bool) -> f32 {
    if stacked { STACKED_ROW_GAP } else { theme::GAP as f32 }
}

fn row_step(stacked: bool, font: &FontMetrics) -> f32 {
    font.height(theme::BODY) + row_gap(stacked)
}

pub fn layout(r: &Results, area: Rect, font: &FontMetrics) -> Layout {
    let (pad, gap) = (theme::PANEL_PAD as f32, theme::GAP as f32);
    let w = PANEL_MAX_W.min(area.w - 2.0 * SIDE).floor();
    let x = (area.x + (area.w - w) * 0.5).round();
    let column_w = ((w - 4.0 * pad) * 0.5).floor();
    let stacked = column_w < COLUMN_MIN_W;
    let column_h = |rows: usize| (head_h(stacked, font) + rows as f32 * row_step(stacked, font)).round();
    let (time_h, pay_h) = (column_h(time_rows(r).len()), column_h(r.lines.len() + 1));
    let inner_h = if stacked { time_h + gap + pay_h } else { time_h.max(pay_h) };
    let title_h = font.height(theme::TITLE);
    let total = title_h + gap + STRIP_H + gap + inner_h + 2.0 * pad;
    let button_top = area.bottom() - theme::PAGE_BOTTOM_MARGIN - theme::MENU_ROW_H as f32;
    let title_y = (area.y + ((button_top - area.y - total) * 0.5).max(gap)).round();
    let strip = Rect::new(x, (title_y + title_h + gap).round(), w, STRIP_H);
    let panel = Rect::new(x, strip.bottom() + gap, w, inner_h + 2.0 * pad);
    let (left, top) = (x + pad, panel.y + pad);
    let (time, pay) = if stacked {
        (Rect::new(left, top, w - 2.0 * pad, time_h), Rect::new(left, top + time_h + gap, w - 2.0 * pad, pay_h))
    } else {
        (Rect::new(left, top, column_w, inner_h), Rect::new(panel.right() - pad - column_w, top, column_w, inner_h))
    };
    Layout { title_y, strip, panel, time, pay, stacked }
}

fn time_rows(r: &Results) -> Vec<Row> {
    let mut out = vec![Row { label: "Target", value: time_text(r.target_s), color: theme::INK, start: 0.2 }];
    let Some(time_s) = r.time_s else { return out };
    let spare = r.target_s - time_s;
    let (label, color) = if spare >= 0.0 { ("Ahead by", theme::GREEN) } else { ("Behind by", theme::RED) };
    out.push(Row { label, value: format!("{:.2} s", spare.abs()), color, start: 0.3 });
    if r.penalty_s > 0.0 {
        out.push(Row { label: "Incl. cut penalty", value: format!("+{:.2} s", r.penalty_s), color: theme::RED, start: 0.4 });
    }
    out
}

fn pay_rows(r: &Results, t: f32) -> Vec<Row> {
    let mut out: Vec<Row> = r
        .lines
        .iter()
        .enumerate()
        .map(|(i, &(label, v))| {
            let start = line_start(i);
            let color = if v > 0 { theme::MONEY } else { theme::INK_DIM };
            Row { label, value: ui::number::money(counted(v, ease(t, start, COUNT_S))), color, start }
        })
        .collect();
    let start = r.counted_at();
    let purse = r.purse - r.total() + counted(r.total(), ease(t, start, PURSE_COUNT_S));
    out.push(Row { label: "Money", value: ui::number::money(purse), color: theme::INK, start });
    out
}

pub fn paint(r: &Results, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let lay = layout(r, area, font);
    let k = ease(t, 0.0, 0.25);
    let title = theme::caps(&format!("Stage {} cleared", r.stage));
    out.shadowed_text(font, &title, (area.x + (area.w - font.width(&title, theme::TITLE)) * 0.5).round(), (lay.title_y - (1.0 - k) * TITLE_DROP_PX).round(), theme::TITLE, fade(theme::GOLD, k));
    let filled = |i: usize| match (i + 1).cmp(&r.stage) {
        std::cmp::Ordering::Less => 1.0,
        std::cmp::Ordering::Equal => ease(t, 0.2, 0.4),
        std::cmp::Ordering::Greater => 0.0,
    };
    paint_strip(r.stages, None, filled, k, lay.strip, font, out);
    faded_box(out, lay.panel, theme::panel_box(1.0, theme::PANEL_PAD), k);
    let rule = if lay.stacked {
        Rect::new(lay.pay.x, (lay.pay.y - theme::GAP as f32 * 0.5).round() - 1.0, lay.pay.w, 2.0)
    } else {
        Rect::new((lay.panel.x + lay.panel.w * 0.5).round() - 1.0, lay.pay.y, 2.0, lay.pay.h)
    };
    out.solid(rule, fade(theme::MUTED, k * 0.6));

    let time = Column { label: "Your time", value: r.time_s.map_or("DNF".into(), time_text), color: if r.time_s.is_some() { theme::INK } else { theme::RED }, shown: k, hop: 0.0, rows: time_rows(r) };
    paint_column(&time, t, k, lay.time, lay.stacked, font, out);
    let since = t - r.counted_at();
    let hop = if r.total() > 0 && (0.0..HOP_S).contains(&since) { (since / HOP_S * std::f32::consts::PI).sin() * HOP_PX } else { 0.0 };
    let total = counted(r.total(), ease(t, r.total_at(), TOTAL_COUNT_S));
    let pay = Column { label: "Earned", value: format!("+{}", ui::number::money(total)), color: theme::MONEY, shown: ease(t, r.total_at(), 0.2), hop, rows: pay_rows(r, t) };
    let at = paint_column(&pay, t, k, lay.pay, lay.stacked, font, out);
    if r.total() > 0 && (0.0..BURST_S).contains(&since) {
        paint_burst(at, since, out);
    }
}

fn paint_column(c: &Column, t: f32, k: f32, r: Rect, stacked: bool, font: &FontMetrics, out: &mut DrawList) -> [f32; 2] {
    let line = font.height(theme::BODY);
    let head = head_h(stacked, font);
    let value = c.value.as_str();
    let right = |s: &str, mult: u32| (r.right() - font.width(s, mult)).round();
    let (mult, x, y, label_y) = if stacked {
        (theme::TITLE, right(value, theme::TITLE), r.y, (r.y + (head - line) * 0.5).round())
    } else {
        let mult = (theme::TITLE..=BIG).rev().find(|m| font.width(value, *m) <= r.w).unwrap_or(theme::TITLE);
        (mult, r.x, r.y + line, r.y)
    };
    out.text(font, &theme::caps(c.label), r.x, label_y, theme::BODY, fade(theme::INK_DIM, k));
    out.text(font, value, x, (y - c.hop).round(), mult, fade(c.color, c.shown));
    for (i, row) in c.rows.iter().enumerate() {
        let y = (r.y + head + i as f32 * row_step(stacked, font) + row_gap(stacked) * 0.5).round();
        let k = ease(t, row.start, 0.25);
        let slide = ((1.0 - k) * SLIDE_PX).round();
        let value = theme::caps(&row.value);
        out.text(font, &theme::caps(row.label), r.x - slide, y, theme::BODY, fade(theme::INK_DIM, k));
        out.text(font, &value, right(&value, theme::BODY) - slide, y, theme::BODY, fade(row.color, k));
    }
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
