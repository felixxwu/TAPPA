//! The stage damage report: health over the stage on the left and a car check on the right, drawn either side of the orbiting car.

use super::common::TILE_H;
use crate::hud::hud::{gauge_color, HP_HUE_FULL};
use config::Config;
use physics::damage::Damage;
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

pub const BLOCKS: usize = 32;
pub const SCAN_S: f32 = 1.8;
const CORNERS: [&str; 4] = ["Front left", "Front right", "Rear left", "Rear right"];
pub const TYRE_WORDS: [&str; 4] = ["Straight", "Slightly off", "Misaligned", "Very misaligned"];
pub const DAMPER_WORDS: [&str; 4] = ["OK", "Lightly damaged", "Damaged", "Very damaged"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    Ok,
    Light,
    Heavy,
    Severe,
}

impl Grade {
    fn severity(self) -> f32 {
        match self {
            Grade::Ok => 0.0,
            Grade::Light => 1.0 / 3.0,
            Grade::Heavy => 2.0 / 3.0,
            Grade::Severe => 1.0,
        }
    }
}

pub struct Grading {
    pub light: f64,
    pub heavy: f64,
    pub severe: f64,
    pub toe_max: f64,
    pub damper_max: f64,
}

impl Grading {
    pub fn from_config(c: &Config) -> Grading {
        Grading {
            light: c.f64("damage_report_light_frac"),
            heavy: c.f64("damage_report_heavy_frac"),
            severe: c.f64("damage_report_severe_frac"),
            toe_max: c.f64("damage_wheel_toe_max"),
            damper_max: c.f64("damage_damper_wear_max"),
        }
    }

    pub fn grade(&self, value: f64, max: f64) -> Grade {
        let f = if max > 0.0 { value.abs() / max } else { 0.0 };
        if f >= self.severe {
            Grade::Severe
        } else if f >= self.heavy {
            Grade::Heavy
        } else if f >= self.light {
            Grade::Light
        } else {
            Grade::Ok
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DamageReport {
    pub stage: usize,
    pub timeline: Vec<f32>,
    pub health: f32,
    pub radiator: Grade,
    pub tyres: [Grade; 4],
    pub dampers: [Grade; 4],
}

impl DamageReport {
    pub fn new(stage: usize, timeline: Vec<f32>, damage: &Damage, grading: &Grading) -> DamageReport {
        let health = damage.health_fraction() as f32;
        DamageReport {
            stage,
            timeline: if timeline.is_empty() { vec![health] } else { timeline },
            health,
            radiator: if damage.cooling_broken { Grade::Severe } else { Grade::Ok },
            tyres: std::array::from_fn(|i| grading.grade(damage.wheel_toe[i], grading.toe_max)),
            dampers: std::array::from_fn(|i| grading.grade(damage.damper_wear[i], grading.damper_max)),
        }
    }

    pub fn percent(&self) -> i32 {
        (self.health.clamp(0.0, 1.0) * 100.0).round() as i32
    }

    pub fn hp_at(&self, f: f32) -> f32 {
        sample(&self.timeline, f)
    }

    pub fn scanned(&self, t: f32) -> usize {
        scanned_blocks(t)
    }
}

pub struct Layout {
    pub health: Rect,
    pub check: Rect,
    pub check_cols: [f32; 3],
}

pub fn layout(area: Rect, font: &FontMetrics) -> Layout {
    let pad = theme::PANEL_PAD as f32;
    let gap = theme::GAP as f32;
    let widest = |words: &[&str]| words.iter().map(|w| font.width(w, theme::BODY)).fold(0.0, f32::max);
    let label_w = widest(&CORNERS);
    let tyre_w = widest(&TYRE_WORDS);
    let damper_w = widest(&DAMPER_WORDS);
    let card_w = (2.0 * pad + label_w + gap + tyre_w + gap + damper_w).round();
    let card_h = check_height(font).round();
    let margin = (area.w * 0.03).round();
    let bottom = area.bottom() - theme::PAGE_BOTTOM_MARGIN - TILE_H - gap;
    let top = (area.y + (bottom - area.y - card_h) * 0.5).round();
    let health = Rect::new((area.x + margin).round(), top, card_w, card_h);
    let check = Rect::new((area.x + area.w - margin - card_w).round(), top, card_w, card_h);
    let x0 = check.x + pad;
    let check_cols = [x0, x0 + label_w + gap, x0 + label_w + gap + tyre_w + gap];
    Layout { health, check, check_cols }
}

fn check_height(font: &FontMetrics) -> f32 {
    let line = font.height(theme::BODY);
    let (pad, gap, tight) = (theme::PANEL_PAD as f32, theme::GAP as f32, theme::GAP_TIGHT as f32);
    2.0 * pad + 7.0 * line + 3.0 * gap + 4.0 * tight + 1.0
}

fn fade(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

fn ease(t: f32, start: f32, length: f32) -> f32 {
    let x = ((t - start) / length).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

pub fn sample(timeline: &[f32], f: f32) -> f32 {
    match timeline {
        [] => 0.0,
        [one] => one.clamp(0.0, 1.0),
        _ => {
            let x = f.clamp(0.0, 1.0) * (timeline.len() - 1) as f32;
            let i = x.floor() as usize;
            let j = (i + 1).min(timeline.len() - 1);
            let w = x - i as f32;
            (timeline[i] + (timeline[j] - timeline[i]) * w).clamp(0.0, 1.0)
        }
    }
}

pub fn scanned_blocks(t: f32) -> usize {
    let u = (t / SCAN_S).clamp(0.0, 1.0);
    ((u * BLOCKS as f32).floor() as usize).clamp(1, BLOCKS)
}

pub fn counted_percent(r: &DamageReport, t: f32) -> i32 {
    (r.percent() as f32 * ease(t, 0.0, SCAN_S)).round() as i32
}

fn severity_color(g: Grade) -> Color {
    gauge_color((1.0 - g.severity()) * HP_HUE_FULL)
}

fn radiator_word(g: Grade) -> &'static str {
    if g == Grade::Ok {
        "OK"
    } else {
        "Damaged"
    }
}

pub fn paint(r: &DamageReport, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let lay = layout(area, font);
    let k = ease(t, 0.0, 0.25);
    let title = format!("Stage {} damage report", r.stage);
    let mid = (area.x + area.w * 0.5).round();
    out.shadowed_text(font, &title, (mid - font.width(&title, theme::TITLE) * 0.5).round(), (area.y + area.h * 0.06).round(), theme::TITLE, fade(theme::GOLD, k));
    paint_health(r, t, k, lay.health, font, out);
    paint_check(r, t, k, lay.check, lay.check_cols, font, out);
}

fn paint_health(r: &DamageReport, t: f32, k: f32, card: Rect, font: &FontMetrics, out: &mut DrawList) {
    let (pad, gap, tight) = (theme::PANEL_PAD as f32, theme::GAP as f32, theme::GAP_TIGHT as f32);
    let (body, title_h) = (font.height(theme::BODY), font.height(theme::TITLE));
    out.solid(card, fade(theme::BLACK, k));
    let x = card.x + pad;
    let mut y = card.y + pad;
    out.shadowed_text(font, "Health", x, y.round(), theme::BODY, fade(theme::MUTED, k));
    y += body + tight;
    let col = gauge_color(r.health.clamp(0.0, 1.0) * HP_HUE_FULL);
    out.shadowed_text(font, &format!("{}%", counted_percent(r, t)), x, y.round(), theme::TITLE, fade(col, ease(t, 0.1, 0.25)));
    y += title_h + gap;
    let caption_y = card.y + card.h - pad - body;
    let spark = Rect::new(x, y.round(), card.w - 2.0 * pad, (caption_y - gap - y).round());
    paint_sparkline(r, t, k, spark, out);
    out.shadowed_text(font, "Over the stage", x, caption_y.round(), theme::BODY, fade(theme::MUTED, k));
}

fn paint_sparkline(r: &DamageReport, t: f32, k: f32, rect: Rect, out: &mut DrawList) {
    let step = rect.w / BLOCKS as f32;
    let bar_w = (step * 0.7).round().max(1.0);
    let scanned = r.scanned(t);
    for i in 0..BLOCKS {
        let x = (rect.x + i as f32 * step).round();
        out.solid(Rect::new(x, rect.y, bar_w, rect.h), fade([0.0, 0.0, 0.0, 0.55], k));
        if i < scanned {
            let hp = r.hp_at(i as f32 / (BLOCKS - 1) as f32).clamp(0.0, 1.0);
            let h = (hp * rect.h).round().max(2.0);
            out.solid(Rect::new(x, (rect.y + rect.h - h).round(), bar_w, h), fade(gauge_color(hp * HP_HUE_FULL), k));
        }
    }
}

fn paint_check(r: &DamageReport, t: f32, k: f32, card: Rect, cols: [f32; 3], font: &FontMetrics, out: &mut DrawList) {
    let (pad, gap, tight) = (theme::PANEL_PAD as f32, theme::GAP as f32, theme::GAP_TIGHT as f32);
    let body = font.height(theme::BODY);
    out.solid(card, fade(theme::BLACK, k));
    let mut y = card.y + pad;
    out.shadowed_text(font, "Car check", cols[0], y.round(), theme::BODY, fade(theme::MUTED, k));
    y += body + gap;
    let reveal = ease(t, 0.15, 0.25);
    out.shadowed_text(font, "Radiator", cols[0], y.round(), theme::BODY, fade(theme::INK, reveal));
    out.shadowed_text(font, radiator_word(r.radiator), cols[1], y.round(), theme::BODY, fade(severity_color(r.radiator), reveal));
    y += body + gap;
    out.solid(Rect::new(cols[0], y.round(), card.x + card.w - pad - cols[0], 1.0), fade(theme::MUTED, k));
    y += 1.0 + gap;
    out.shadowed_text(font, "Tyres", cols[1], y.round(), theme::BODY, fade(theme::MUTED, k));
    out.shadowed_text(font, "Dampers", cols[2], y.round(), theme::BODY, fade(theme::MUTED, k));
    y += body + tight;
    for i in 0..4 {
        let reveal = ease(t, 0.25 + i as f32 * 0.1, 0.25);
        out.shadowed_text(font, CORNERS[i], cols[0], y.round(), theme::BODY, fade(theme::INK, reveal));
        out.shadowed_text(font, TYRE_WORDS[r.tyres[i] as usize], cols[1], y.round(), theme::BODY, fade(severity_color(r.tyres[i]), reveal));
        out.shadowed_text(font, DAMPER_WORDS[r.dampers[i] as usize], cols[2], y.round(), theme::BODY, fade(severity_color(r.dampers[i]), reveal));
        y += body + tight;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timeline_samples_interpolate_between_keyframes() {
        assert_eq!(sample(&[], 0.5), 0.0);
        assert_eq!(sample(&[0.4], 0.9), 0.4);
        let line = [1.0, 0.5, 0.0];
        assert_eq!(sample(&line, 0.0), 1.0);
        assert_eq!(sample(&line, 0.5), 0.5);
        assert_eq!(sample(&line, 1.0), 0.0);
        assert!((sample(&line, 0.25) - 0.75).abs() < 1e-6);
        assert_eq!(sample(&line, 2.0), 0.0);
    }

    #[test]
    fn the_scan_reveals_blocks_once_and_holds_at_the_end() {
        assert_eq!(scanned_blocks(0.0), 1);
        assert_eq!(scanned_blocks(SCAN_S * 0.5), BLOCKS / 2);
        assert_eq!(scanned_blocks(SCAN_S), BLOCKS);
        assert_eq!(scanned_blocks(SCAN_S * 4.0), BLOCKS);
    }

    fn grading() -> Grading {
        Grading { light: 0.2, heavy: 0.5, severe: 0.8, toe_max: 1.0, damper_max: 1.0 }
    }

    fn car(hp: f64, max_hp: f64) -> Damage {
        let mut d = Damage::new(1);
        d.max_hp = max_hp;
        d.hp = hp;
        d.wheel_toe = [0.0; 4];
        d.damper_wear = [0.0; 4];
        d
    }

    #[test]
    fn the_percentage_is_the_final_health_rounded() {
        let r = |hp| DamageReport::new(1, Vec::new(), &car(hp, 1.0), &grading());
        assert_eq!(r(0.5).percent(), 50);
        assert_eq!(r(0.0).percent(), 0);
        assert_eq!(r(1.0).percent(), 100);
        assert_eq!(r(0.634).percent(), 63);
    }

    #[test]
    fn the_count_up_lands_on_the_exact_percentage() {
        let r = DamageReport::new(1, Vec::new(), &car(0.634, 1.0), &grading());
        assert_eq!(counted_percent(&r, 0.0), 0);
        assert!(counted_percent(&r, SCAN_S * 0.5) < 63);
        assert_eq!(counted_percent(&r, 1e6), 63);
    }

    #[test]
    fn an_empty_timeline_falls_back_to_the_final_health() {
        let r = DamageReport::new(1, Vec::new(), &car(0.4, 1.0), &grading());
        assert_eq!(r.timeline, vec![0.4]);
    }

    #[test]
    fn a_corner_grades_up_as_its_wear_rises_and_is_worst_at_the_limit() {
        let g = grading();
        let grades: Vec<Grade> = (0..=20).map(|i| g.grade(i as f64 / 20.0, 1.0)).collect();
        assert!(grades.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(grades[0], Grade::Ok);
        assert_eq!(grades[20], Grade::Severe);
    }

    #[test]
    fn the_radiator_is_damaged_only_once_its_cooling_has_failed() {
        let mut d = car(1.0, 1.0);
        assert_eq!(DamageReport::new(1, Vec::new(), &d, &grading()).radiator, Grade::Ok);
        d.cooling_broken = true;
        assert_eq!(DamageReport::new(1, Vec::new(), &d, &grading()).radiator, Grade::Severe);
    }

    #[test]
    fn each_corner_is_graded_from_its_own_alignment_and_damper_wear() {
        let mut d = car(1.0, 1.0);
        d.wheel_toe[2] = -1.0;
        d.damper_wear[1] = 1.0;
        let r = DamageReport::new(1, Vec::new(), &d, &grading());
        assert_eq!(r.tyres, [Grade::Ok, Grade::Ok, Grade::Severe, Grade::Ok]);
        assert_eq!(r.dampers, [Grade::Ok, Grade::Severe, Grade::Ok, Grade::Ok]);
    }
}
