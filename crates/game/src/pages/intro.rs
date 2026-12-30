//! What a stage's introduction writes over the screen: each camera's limit as it is flown past, or your car against the boss.

use super::common::PANEL_GAP;
use super::panels::{centred, ease, fade, inside};
use super::roadmap::paint_sign;
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Contender {
    pub car: String,
    pub name: String,
    pub pi: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Intro {
    Traps { stage: usize, stages: usize, trap: usize, traps: usize, mph: i64, deal: bool },
    Versus { stage: usize, you: Contender, boss: Contender, laps: usize, retries: i64, last: bool },
}

impl Intro {
    pub fn flying(&self) -> bool {
        matches!(self, Intro::Traps { .. })
    }
}

const SIGN_SCALE: f32 = 2.6;
const PAD: f32 = 16.0;
const CARD_H: f32 = 96.0;

fn text_at(out: &mut DrawList, font: &FontMetrics, s: &str, x: f32, y: f32, mult: u32, color: Color) {
    out.text(font, &theme::caps(s), x.round(), y.round(), mult, color);
}

fn plate(out: &mut DrawList, r: Rect) {
    out.style_box(r, &theme::panel_box(1.0, 0));
}

fn wide(font: &FontMetrics, s: &str, mult: u32) -> f32 {
    font.width(&theme::caps(s), mult) + 2.0 * PAD
}

fn paint_traps(font: &FontMetrics, area: Rect, (stage, stages, trap, traps, mph, deal): (usize, usize, usize, usize, i64, bool), out: &mut DrawList) {
    let (text_h, big_h) = (font.height(theme::BODY), font.height(theme::TITLE));
    let note = format!("Stage {stage} of {stages} - Speed traps");
    let count = format!("Trap {trap} of {traps}");
    let top = Rect::new(area.x, area.y, wide(font, &note, theme::BODY).max(wide(font, &count, theme::TITLE)).min(area.w), text_h + big_h + 2.0 * PAD);
    plate(out, top);
    text_at(out, font, &note, top.x + PAD, top.y + PAD, theme::BODY, theme::MUTED);
    text_at(out, font, &count, top.x + PAD, top.y + PAD + text_h, theme::TITLE, theme::INK);
    let r = super::roadmap::SIGN_R * SIGN_SCALE;
    paint_sign([area.right() - r, area.y + r], mph, 1.0, SIGN_SCALE, font, out);
    if deal {
        let head = format!("{traps} cameras. 1 ticket each.");
        let tail = "Tickets buy your upgrades";
        let w = wide(font, &head, theme::TITLE).max(wide(font, tail, theme::BODY)).min(area.w);
        let card = Rect::new((area.center()[0] - w / 2.0).round(), area.bottom() - (big_h + text_h + 2.0 * PAD), w, big_h + text_h + 2.0 * PAD);
        plate(out, card);
        let inner = inside(card);
        centred(out, font, &head, inner, card.y + PAD, theme::TITLE, theme::GOLD);
        centred(out, font, tail, inner, card.y + PAD + big_h, theme::BODY, theme::INK);
    }
}

const STACKED_PIC: f32 = 4.0;

fn paint_contender(font: &FontMetrics, c: &Contender, tag: &str, r: Rect, accent: Color, k: f32, stacked: bool, out: &mut DrawList) {
    plate(out, r);
    out.solid(r, fade(accent, 0.12));
    out.outline(r, theme::LINE_W, accent);
    out.tag(font, tag, r.x, r.y, accent);
    let (big_h, text_h) = (font.height(theme::TITLE), font.height(theme::BODY));
    let pic = Rect::new(r.x + PAD, r.y + PAD * 2.0, r.w - 2.0 * PAD, (r.h - big_h - text_h - PAD * 3.0).max(1.0));
    let tall = if stacked { STACKED_PIC } else { 2.5 };
    let px = (pic.w * 0.9).min(pic.h * tall).clamp(ui::PREVIEW_PX * 0.4, ui::PREVIEW_SHEET[1]).round();
    out.preview_px = px;
    out.car_preview_big(&c.car, pic.center().map(f32::round), px / ui::PREVIEW_PX, [1.0, 1.0, 1.0, k]);
    let inner = inside(r);
    centred(out, font, &c.name, inner, r.bottom() - PAD - big_h - text_h, theme::BODY, theme::INK);
    centred(out, font, &format!("PI {}", c.pi), inner, r.bottom() - PAD - big_h, theme::TITLE, fade(accent, k));
}

pub fn paint(m: &Intro, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    match m {
        Intro::Traps { stage, stages, trap, traps, mph, deal } => paint_traps(font, area, (*stage, *stages, *trap, *traps, *mph, *deal), out),
        Intro::Versus { stage, you, boss, laps, retries, last } => {
            let big_h = font.height(theme::TITLE);
            centred(out, font, &format!("Stage {stage} - The boss"), area, area.y, theme::TITLE, theme::RED);
            let cards = Rect::new(area.x, area.y + big_h + PANEL_GAP, area.w, area.h - big_h - CARD_H - 2.0 * PANEL_GAP);
            let vs = wide(font, "vs", theme::TITLE);
            let k = ease(t, 0.1, 0.3);
            let away = |t: f32| (1.0 - ease(t, 0.0, 0.35)) * 60.0;
            let slide = away(t).round();
            let speed = (away(t) - away(t + 0.01)) / 0.01;
            let stacked = area.w < ui::layout::NARROW_BELOW;
            let (yours, theirs, between) = if stacked {
                let each = ((cards.h - big_h - 2.0 * PANEL_GAP) / 2.0).floor();
                let between = Rect::new(cards.x, cards.y + each + PANEL_GAP, cards.w, big_h);
                (Rect::new(cards.x - slide, cards.y, cards.w, each), Rect::new(cards.x + slide, between.bottom() + PANEL_GAP, cards.w, each), between)
            } else {
                let each = ((cards.w - vs - 2.0 * PANEL_GAP) / 2.0).floor();
                let between = Rect::new(cards.x + each + PANEL_GAP, cards.center()[1] - big_h / 2.0, vs, cards.h);
                (Rect::new(cards.x - slide, cards.y, each, cards.h), Rect::new(cards.right() - each + slide, cards.y, each, cards.h), between)
            };
            out.moving([speed, 0.0], |out| paint_contender(font, you, "You", yours, theme::ACCENT, k, stacked, out));
            out.moving([-speed, 0.0], |out| paint_contender(font, boss, "Boss", theirs, theme::RED, k, stacked, out));
            centred(out, font, "vs", between, between.y, theme::TITLE, fade(theme::GOLD, k));
            let foot = Rect::new(area.x, area.bottom() - CARD_H, area.w, CARD_H);
            plate(out, foot);
            let race = if *laps > 1 { format!("{laps} laps. ") } else { String::new() };
            let win = if *last { format!("{race}Win: their car is yours") } else { format!("{race}Win: the rally goes on") };
            let lose = if *retries > 0 { format!("Lose: {retries} retr{} left", if *retries == 1 { "y" } else { "ies" }) } else { "Lose: rally over".into() };
            let text_h = font.height(theme::BODY);
            centred(out, font, &win, inside(foot), foot.center()[1] - text_h, theme::BODY, theme::GREEN);
            centred(out, font, &lose, inside(foot), foot.center()[1], theme::BODY, theme::RED);
        }
    }
}
