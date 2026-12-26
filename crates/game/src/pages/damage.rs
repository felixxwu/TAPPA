//! The stage damage report: the car from above with what is wrong at each corner, beside its health over the stage.

use super::panels::{centred, columns, ease, fade, lines, panel, under_strip, Line};
use crate::hud::hud::{gauge_color, HP_HUE_FULL};
use config::Config;
use physics::damage::Damage;
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

pub const BLOCKS: usize = 42;
const DRAWN_MIN: [f32; 2] = [840.0, 215.0];
const FULL_CAR_H: f32 = 348.0;
const WORDS_GAP: f32 = 6.0;
const TABLE_MIN_H: f32 = 210.0;
const BIG: u32 = theme::BODY * 4;
const AXLE_Y: f32 = 92.0;
const ENGINE: [f32; 2] = [52.0, 38.0];
const TYRE: [f32; 2] = [22.0, 54.0];
const TYRE_DEG: [f32; 4] = [0.0, 3.0, 9.0, 18.0];
const LABEL_X: f32 = 124.0;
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
    pub engine_pos: f32,
    pub radiator: Grade,
    pub tyres: [Grade; 4],
    pub nose_left: [bool; 4],
    pub dampers: [Grade; 4],
}

impl DamageReport {
    pub fn new(stage: usize, timeline: Vec<f32>, damage: &Damage, engine_pos: f64, grading: &Grading) -> DamageReport {
        let health = damage.health_fraction() as f32;
        DamageReport {
            stage,
            timeline: if timeline.is_empty() { vec![health] } else { timeline },
            health,
            engine_pos: engine_pos as f32,
            radiator: if damage.cooling_broken { Grade::Severe } else { Grade::Ok },
            tyres: std::array::from_fn(|i| grading.grade(damage.wheel_toe[i], grading.toe_max)),
            nose_left: damage.wheel_toe.map(|toe| toe > 0.0),
            dampers: std::array::from_fn(|i| grading.grade(damage.damper_wear[i], grading.damper_max)),
        }
    }

    pub fn percent(&self) -> i32 {
        health_percent(self.health)
    }

    fn tyre_degrees_clockwise(&self, i: usize) -> f32 {
        let turn = TYRE_DEG[self.tyres[i] as usize];
        if self.nose_left[i] { -turn } else { turn }
    }

    pub fn hp_at(&self, f: f32) -> f32 {
        sample(&self.timeline, f)
    }

    pub fn scanned(&self, t: f32) -> usize {
        scanned_blocks(t)
    }
}

pub fn health_percent(health: f32) -> i32 {
    if health <= 0.0 {
        0
    } else if health >= 1.0 {
        100
    } else {
        ((health * 100.0).round() as i32).clamp(1, 99)
    }
}

pub struct Layout {
    pub strip: Option<Rect>,
    pub car: Rect,
    pub health: Option<Rect>,
}

pub fn layout(area: Rect) -> Layout {
    let (strip, body) = under_strip(area);
    if body.w >= DRAWN_MIN[0] && body.h >= DRAWN_MIN[1] {
        let [car, health] = columns(body, [2.0, 1.0]);
        return Layout { strip: Some(strip), car, health: Some(health) };
    }
    if body.h >= TABLE_MIN_H { Layout { strip: Some(strip), car: body, health: None } } else { Layout { strip: None, car: area, health: None } }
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

pub fn paint(r: &DamageReport, stages: usize, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let lay = layout(area);
    if let Some(strip) = lay.strip {
        out.strip(font, strip, |i| if i < r.stage { 1.0 } else { 0.0 }, stages, None);
    }
    match lay.health {
        Some(health) => {
            paint_car(r, t, lay.car, font, out);
            paint_health(r, t, health, font, out);
        }
        None => paint_table(r, t, lay.car, font, out),
    }
}

fn paint_table(r: &DamageReport, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    let inner = panel(out, font, area, "Car");
    let mut rows = vec![
        Line::new("Engine", format!("{}%", counted_percent(r, t)), health_color(r.health), 0.0),
        Line::new("Radiator", radiator_word(r.radiator), severity_color(r.radiator), 0.1),
    ];
    for (i, name) in CORNERS.iter().enumerate() {
        let worst = r.tyres[i].max(r.dampers[i]);
        let words = format!("{} / {}", TYRE_WORDS[r.tyres[i] as usize], DAMPER_WORDS[r.dampers[i] as usize]);
        rows.push(Line::new(name, words, severity_color(worst), 0.2 + i as f32 * 0.1));
    }
    lines(out, font, inner, &rows, t);
}

fn health_color(hp: f32) -> Color {
    gauge_color(hp.clamp(0.0, 1.0) * HP_HUE_FULL)
}

fn stroke(out: &mut DrawList, a: [f32; 2], b: [f32; 2], c: Color) {
    let n = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()) / 2.0).ceil().max(1.0);
    for i in 0..=n as usize {
        let k = i as f32 / n;
        let snap = |a: f32, b: f32| ((a + (b - a) * k) / 2.0).round() * 2.0;
        out.solid(Rect::new(snap(a[0], b[0]), snap(a[1], b[1]), 2.0, 2.0), c);
    }
}

fn paint_tyre(out: &mut DrawList, c: [f32; 2], k: f32, degrees: f32, color: Color) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (hw, hh) = (TYRE[0] * 0.5 * k, TYRE[1] * 0.5 * k);
    let corners = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]].map(|[x, y]| [c[0] + x * cos - y * sin, c[1] + x * sin + y * cos]);
    for i in 0..4 {
        stroke(out, corners[i], corners[(i + 1) % 4], color);
    }
    let mut y = -hh + 4.0;
    while y < hh {
        let at = |x: f32| [c[0] + x * cos - y * sin, c[1] + x * sin + y * cos];
        let (a, b) = (at(-hw), at(hw));
        out.solid(Rect::new(a[0].round(), ((a[1] + b[1]) * 0.5).round(), (b[0] - a[0]).round(), 2.0), color);
        y += 6.0;
    }
}

fn car_scale(h: f32) -> f32 {
    ((h - 28.0) / (FULL_CAR_H - 28.0)).min(1.0)
}

fn car_centre(area: Rect, k: f32) -> [f32; 2] {
    let mid = area.center();
    [(mid[0] / 2.0).round() * 2.0, ((mid[1] + 6.0 * k) / 2.0).round() * 2.0]
}

fn word_rows(area: Rect, cy: f32, k: f32, line: f32) -> [f32; 3] {
    let radiator = (cy - 162.0 * k).max(area.y + WORDS_GAP);
    let front = (cy - 104.0 * k).max(radiator + 2.0 * line + WORDS_GAP);
    let rear = (cy + 62.0 * k).min(area.bottom() - 3.0 * line - WORDS_GAP);
    [radiator, front, rear].map(f32::round)
}

fn paint_car(r: &DamageReport, t: f32, area: Rect, font: &FontMetrics, out: &mut DrawList) {
    panel(out, font, area, "Car");
    let k = car_scale(area.h);
    let [cx, cy] = car_centre(area, k);
    let at = |[x, y]: [f32; 2]| [cx + x * k, cy + y * k];
    let line = |out: &mut DrawList, pts: &[[f32; 2]], c: Color| {
        for w in pts.windows(2) {
            stroke(out, at(w[0]), at(w[1]), c);
        }
    };
    line(out, &[[-36.0, -160.0], [36.0, -160.0], [60.0, -136.0], [60.0, 140.0], [40.0, 160.0], [-40.0, 160.0], [-60.0, 140.0], [-60.0, -136.0], [-36.0, -160.0]], theme::INK);
    line(out, &[[-50.0, -60.0], [50.0, -60.0], [42.0, -28.0], [42.0, 68.0], [-42.0, 68.0], [-42.0, -28.0], [-50.0, -60.0]], theme::MUTED);
    line(out, &[[-42.0, -28.0], [42.0, -28.0]], theme::MUTED);

    let body = font.height(theme::BODY) + 2.0;
    let [radiator_y, front_y, rear_y] = word_rows(area, cy, k, body);
    let words_x = (cx + LABEL_X * k).round();
    let radiator = severity_color(r.radiator);
    let shown = ease(t, 0.15, 0.25);
    let [x, y] = at([-34.0, -152.0]).map(f32::round);
    out.checker(Rect::new(x, y, (68.0 * k).round(), (36.0 * k).round()), fade(radiator, shown), [1.0, 1.0]);
    stroke(out, at([36.0, -140.0]), [words_x - 10.0, radiator_y + 12.0], fade(radiator, shown));
    out.text(font, &theme::caps("Radiator"), words_x, radiator_y, theme::BODY, fade(theme::INK, shown));
    out.text(font, &theme::caps(radiator_word(r.radiator)), words_x, radiator_y + body, theme::BODY, fade(radiator, shown));

    let engine = health_color(r.health);
    let engine_y = AXLE_Y * (1.0 - 2.0 * r.engine_pos);
    let [x, y] = at([-ENGINE[0] * 0.5, engine_y - ENGINE[1] * 0.5]).map(f32::round);
    out.checker(Rect::new(x, y, (ENGINE[0] * k).round(), (ENGINE[1] * k).round()), fade(engine, shown), [1.0, 1.0]);
    let words_right = (cx - LABEL_X * k).round();
    let beside_the_cabin = [-54.0, -126.0];
    line(out, &[[-ENGINE[0] * 0.5 - 2.0, engine_y], [beside_the_cabin[0], engine_y], beside_the_cabin], fade(engine, shown));
    stroke(out, at(beside_the_cabin), [words_right + 10.0, radiator_y + 12.0], fade(engine, shown));
    for (j, (word, color)) in [("Engine".to_string(), theme::INK), (format!("{}%", counted_percent(r, t)), engine)].iter().enumerate() {
        let word = theme::caps(word);
        out.text(font, &word, words_right - font.width(&word, theme::BODY), radiator_y + j as f32 * body, theme::BODY, fade(*color, shown));
    }

    for (i, name) in CORNERS.iter().enumerate() {
        let (sx, sy) = (if i % 2 == 0 { -1.0 } else { 1.0 }, if i < 2 { -1.0 } else { 1.0 });
        let (tyre, damper) = (r.tyres[i] as usize, r.dampers[i] as usize);
        let shown = ease(t, 0.25 + i as f32 * 0.1, 0.25);
        let c = severity_color(r.tyres[i]);
        paint_tyre(out, at([sx * 76.0, sy * AXLE_Y]), k, r.tyre_degrees_clockwise(i), fade(c, shown));
        let words = [(name.to_string(), theme::INK), (TYRE_WORDS[tyre].into(), c), (format!("Damper {}", crate::fitting::mid_sentence(DAMPER_WORDS[damper])), severity_color(r.dampers[i]))];
        let y = if sy < 0.0 { front_y } else { rear_y };
        for (j, (word, color)) in words.iter().enumerate() {
            let x = if sx < 0.0 { area.x + 28.0 } else { words_x };
            out.text(font, &theme::caps(word), x, y + j as f32 * body, theme::BODY, fade(*color, shown));
        }
    }
}

fn paint_health(r: &DamageReport, t: f32, card: Rect, font: &FontMetrics, out: &mut DrawList) {
    let inner = panel(out, font, card, "Engine health");
    centred(out, font, &format!("{}%", counted_percent(r, t)), inner, inner.y, BIG, fade(health_color(r.health), ease(t, 0.1, 0.25)));
    let line = font.height(theme::BODY);
    centred(out, font, "Over the stage", inner, inner.bottom() - line, theme::BODY, theme::MUTED);
    let top = inner.y + font.height(BIG) + 24.0;
    let bars = Rect::new(inner.x, top, inner.w, inner.bottom() - line - 14.0 - top);
    let step = bars.w / BLOCKS as f32;
    let w = (step * 0.5).round().max(1.0);
    for i in 0..r.scanned(t) {
        let hp = r.hp_at(i as f32 / (BLOCKS - 1) as f32).clamp(0.0, 1.0);
        let h = (hp * bars.h).round().max(2.0);
        out.solid(Rect::new((bars.x + i as f32 * step).round(), (bars.bottom() - h).round(), w, h), health_color(hp));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gdcompat::Vec3;
    use physics::dents::{Dents, Hit, Hub};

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
    fn a_phone_on_its_side_gets_the_drawn_car_and_an_upright_one_the_table() {
        let drawn = |w, h| layout(Rect::new(0.0, 0.0, w, h)).health.is_some();
        assert!(drawn(1110.0, 278.0) && drawn(1184.0, 458.0));
        assert!(!drawn(368.0, 400.0));
    }

    #[test]
    fn the_drawn_car_and_its_words_stay_apart_and_inside_the_panel_at_every_height() {
        for h in DRAWN_MIN[1] as i32..500 {
            let area = Rect::new(0.0, 0.0, 700.0, h as f32);
            let (k, line) = (car_scale(area.h), 22.0);
            let cy = car_centre(area, k)[1];
            assert!(cy - 160.0 * k >= area.y && cy + 160.0 * k <= area.bottom(), "{h}");
            let [radiator, front, rear] = word_rows(area, cy, k, line);
            assert!(radiator >= area.y && front >= radiator + 2.0 * line && rear >= front + 3.0 * line && rear + 3.0 * line <= area.bottom(), "{h}");
        }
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
        let r = |hp| DamageReport::new(1, Vec::new(), &car(hp, 1.0), 0.5, &grading());
        assert_eq!(r(0.5).percent(), 50);
        assert_eq!(r(0.0).percent(), 0);
        assert_eq!(r(1.0).percent(), 100);
        assert_eq!(r(0.634).percent(), 63);
    }

    #[test]
    fn the_count_up_lands_on_the_exact_percentage() {
        let r = DamageReport::new(1, Vec::new(), &car(0.634, 1.0), 0.5, &grading());
        assert_eq!(counted_percent(&r, 0.0), 0);
        assert!(counted_percent(&r, SCAN_S * 0.5) < 63);
        assert_eq!(counted_percent(&r, 1e6), 63);
    }

    #[test]
    fn an_empty_timeline_falls_back_to_the_final_health() {
        let r = DamageReport::new(1, Vec::new(), &car(0.4, 1.0), 0.5, &grading());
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
        assert_eq!(DamageReport::new(1, Vec::new(), &d, 0.5, &grading()).radiator, Grade::Ok);
        d.cooling_broken = true;
        assert_eq!(DamageReport::new(1, Vec::new(), &d, 0.5, &grading()).radiator, Grade::Severe);
    }

    #[test]
    fn a_wheel_knocked_in_at_its_front_is_drawn_with_its_nose_towards_the_car() {
        for (i, side) in [(0, -1.0), (1, 1.0)] {
            let mut dents = Dents::new(Vec3::new(-0.8, 0.0, -2.0), Vec3::new(0.8, 1.2, 2.0));
            dents.push(Hit { at: Vec3::new(side * 0.8, 0.3, -2.0), push: Vec3::new(-side, 0.0, 0.0) }, 0.4, 0.8, 0.4);
            let mut d = car(1.0, 1.0);
            d.wheel_toe[i] = dents.bend(Hub { at: Vec3::new(side * 0.7, 0.3, -1.4), radius: 0.3 }, 1.0, 1.0).0;
            let turned = DamageReport::new(1, Vec::new(), &d, 0.5, &Grading { toe_max: 0.1, ..grading() }).tyre_degrees_clockwise(i);
            assert!(turned * side < 0.0, "corner {i}: {turned}");
        }
    }

    #[test]
    fn each_corner_is_graded_from_its_own_alignment_and_damper_wear() {
        let mut d = car(1.0, 1.0);
        d.wheel_toe[2] = -1.0;
        d.damper_wear[1] = 1.0;
        let r = DamageReport::new(1, Vec::new(), &d, 0.5, &grading());
        assert_eq!(r.tyres, [Grade::Ok, Grade::Ok, Grade::Severe, Grade::Ok]);
        assert_eq!(r.dampers, [Grade::Ok, Grade::Severe, Grade::Ok, Grade::Ok]);
    }
}
