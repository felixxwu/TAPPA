//! The block between the minimap and the pause button on an upright screen: the gap to the ghost, or the next speed trap.

use super::minimap::{self, MinimapCfg, UPRIGHT_MARGIN};
use super::trap::{self, TrapPanel};
use super::{chrome, gap};
use ui::theme;
use ui::{DrawList, FontMetrics, Rect};

const BLOCK_H: f32 = 64.0;
const TAG_H: f32 = 22.0;
const PAD: f32 = 10.0;
const MARK_H: f32 = 10.0;
const MARK_GAP: f32 = 3.0;

pub fn block(screen: [f32; 2], mirror: Option<Rect>) -> Rect {
    let [x, y, w, _] = minimap::home_rect(screen, MinimapCfg::default().size_frac, UPRIGHT_MARGIN);
    let left = x + w + UPRIGHT_MARGIN;
    let top = mirror.map_or(y, |m| (m.bottom() + UPRIGHT_MARGIN).round());
    Rect::new(left, top, chrome::pause_button(screen).x - UPRIGHT_MARGIN - left, BLOCK_H)
}

pub fn corners_bottom(screen: [f32; 2], landscape: bool) -> f32 {
    let [_, y, _, h] = minimap::home_rect(screen, MinimapCfg::default().size_frac, UPRIGHT_MARGIN);
    let buttons = if landscape { chrome::landscape_button(screen, false) } else { chrome::fullscreen_button(screen) };
    (y + h).max(buttons.bottom())
}

pub fn paint_gap(r: Rect, delta_s: f64, font: &FontMetrics, out: &mut DrawList) {
    let (word, color) = if delta_s <= 0.0 { ("AHEAD", theme::GREEN) } else { ("BEHIND", theme::RED) };
    out.style_box(r, &theme::panel_box(1.0, 0));
    let room = r.h - TAG_H;
    gap::paint_number(&gap::number(delta_s), r.center()[0], r.y + (room - gap::digit_span(font)[1]) * 0.5, color, font, out);
    let tag = Rect::new(r.x, r.bottom() - TAG_H, r.w, TAG_H);
    out.solid(tag, color);
    out.text_in(font, word, tag, theme::BODY, theme::BLACK);
}

pub fn paint_trap(r: Rect, p: &TrapPanel, font: &FontMetrics, out: &mut DrawList) {
    let color = if p.fast_enough() { theme::GREEN } else { theme::RED };
    out.style_box(r, &theme::panel_box(1.0, 0));
    let inner = Rect::new(r.x + PAD, r.y, r.w - 2.0 * PAD, r.h - MARK_H - PAD);
    if let Some(verdict) = p.verdict() {
        out.outline(r, theme::LINE_W, color);
        out.text_in(font, &theme::caps(&verdict), inner, theme::BODY, color);
    } else {
        let (speed, target) = (p.speed().to_string(), format!("/{}", p.target_mph));
        let y = font.centred_y(inner, theme::TITLE);
        out.text(font, &speed, inner.x, y, theme::TITLE, color);
        out.text(font, &target, (inner.x + font.width(&speed, theme::TITLE)).round(), y, theme::TITLE, theme::MUTED);
        let left = theme::caps(&p.reading());
        out.text(font, &left, (inner.right() - font.width(&left, theme::BODY)).round(), font.centred_y(inner, theme::BODY), theme::BODY, theme::INK);
    }
    let step = ((inner.w + MARK_GAP) / p.marks.len().max(1) as f32).floor();
    for (i, mark) in p.marks.iter().enumerate() {
        trap::paint_mark(Rect::new(inner.x + i as f32 * step, r.bottom() - PAD - MARK_H, step - MARK_GAP, MARK_H), *mark, i == p.shown, out);
    }
}
