//! The graph on the stage-cleared screen: every player's distance along the stage against the stage clock, over the target's pace.

use super::panels::fade;
use crate::world_systems::run::game::time_text;
use crate::world_systems::run::lobby::Lobby;
use crate::world_systems::run::Run;
use ui::theme::{self, Color};
use ui::{DrawList, FontMetrics, Rect};

const PIXEL: f32 = 2.0;
const PLOT_MIN: [f32; 2] = [120.0, 56.0];
const SWATCH: f32 = 8.0;
const SWATCH_GAP: f32 = 6.0;
const KEY_GAP: f32 = 14.0;
const KEY_BELOW: f32 = 8.0;
const TARGET_ALPHA: f32 = 0.6;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageGraph {
    pub stage_m: f64,
    pub curves: Vec<Curve>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub name: String,
    pub color: Color,
    pub points: Vec<[f64; 2]>,
}

impl StageGraph {
    pub fn of(run: &Run, lobby: Option<&Lobby>) -> StageGraph {
        let stage_m = run.stage_m();
        let longest_penalty_s = run.params.cut_mult * run.target_s;
        let mut others: Vec<(usize, Vec<[f64; 2]>)> = lobby.map_or(vec![], |l| l.traces().filter(|(id, _)| *id != l.me()).map(|(id, t)| (l.player_number(id), t.over_with_finish_by(stage_m, l.latest_clock_s() + longest_penalty_s))).collect());
        others.sort_by_key(|(n, _)| if *n == 0 { usize::MAX } else { *n });
        let others = others.into_iter().zip(theme::PLAYERS).map(|((n, points), color)| Curve { name: if n == 0 { "Left".into() } else { format!("P{n}") }, color, points });
        let you = Curve { name: "You".into(), color: theme::GREEN, points: run.trace.over(stage_m) };
        let target = Curve { name: "Target".into(), color: fade(theme::MUTED, TARGET_ALPHA), points: run.pace_points() };
        let curves = std::iter::once(you).chain(others).chain([target]).filter(|c| c.points.len() > 1).collect();
        StageGraph { stage_m, curves }
    }

    pub fn paint(&self, out: &mut DrawList, font: &FontMetrics, r: Rect, alpha: f32) {
        let end_s = self.curves.iter().flat_map(|c| &c.points).map(|p| p[0]).fold(0.0, f64::max);
        if end_s <= 0.0 || self.stage_m <= 0.0 {
            return;
        }
        let text_h = font.height(theme::BODY);
        let r = Rect::new(r.x.round(), r.y.round(), r.w.floor(), r.h.floor());
        let key = self.key(font, r.w);
        let key_h = key.last().map_or(0.0, |(at, _)| at[1] + text_h + KEY_BELOW);
        let plot_h = |key_h: f32| r.h - key_h - text_h - PIXEL;
        let key_h = if plot_h(key_h) >= PLOT_MIN[1] { key_h } else { 0.0 };
        let plot = Rect::new(r.x, r.y + key_h, r.w, plot_h(key_h));
        if plot.w < PLOT_MIN[0] || plot.h < PLOT_MIN[1] {
            return;
        }
        for (at, curve) in key.iter().filter(|_| key_h > 0.0) {
            let (x, y) = (r.x + at[0], r.y + at[1]);
            out.solid(Rect::new(x, (y + (text_h - SWATCH) * 0.5).round(), SWATCH, SWATCH), fade(curve.color, alpha));
            out.text(font, &theme::caps(&curve.name), x + SWATCH + SWATCH_GAP, y, theme::BODY, fade(theme::MUTED, alpha));
        }
        out.solid(Rect::new(plot.x, plot.y, PIXEL, plot.h), fade(theme::LINE, alpha));
        out.solid(Rect::new(plot.x, plot.bottom() - PIXEL, plot.w, PIXEL), fade(theme::LINE, alpha));
        let end = time_text(end_s);
        out.text(font, &time_text(0.0), plot.x, plot.bottom() + PIXEL, theme::BODY, fade(theme::MUTED, alpha));
        out.text(font, &end, plot.right() - font.width(&end, theme::BODY), plot.bottom() + PIXEL, theme::BODY, fade(theme::MUTED, alpha));
        let inner = Rect::new(plot.x + PIXEL, plot.y, plot.w - PIXEL, plot.h - PIXEL);
        for curve in self.curves.iter().rev() {
            let points: Vec<[f32; 2]> = curve.points.iter().map(|p| [(p[0] / end_s) as f32, (p[1] / self.stage_m) as f32]).collect();
            paint_curve(out, inner, &points, fade(curve.color, alpha));
        }
    }

    fn key(&self, font: &FontMetrics, w: f32) -> Vec<([f32; 2], &Curve)> {
        let mut at = [0.0, 0.0];
        self.curves
            .iter()
            .map(|c| {
                let item = SWATCH + SWATCH_GAP + font.width(&theme::caps(&c.name), theme::BODY).ceil();
                if at[0] > 0.0 && at[0] + item > w {
                    at = [0.0, at[1] + font.height(theme::BODY)];
                }
                let here = at;
                at[0] += item + KEY_GAP;
                (here, c)
            })
            .collect()
    }
}

fn paint_curve(out: &mut DrawList, r: Rect, points: &[[f32; 2]], color: Color) {
    let (across, down) = ((r.w / PIXEL).floor() - 1.0, (r.h / PIXEL).floor() - 1.0);
    let mut spans: Vec<Option<[f32; 2]>> = vec![None; across as usize + 1];
    for w in points.windows(2) {
        let [a, b] = [w[0], w[1]].map(|p| [p[0] * across, (1.0 - p[1]) * down]);
        let y_at = |x: f32| a[1] + (b[1] - a[1]) * ((x - a[0]) / (b[0] - a[0]).max(1e-6)).clamp(0.0, 1.0);
        for column in a[0].round() as usize..=b[0].round() as usize {
            let (from, to) = (y_at(column as f32 - 0.5).round(), y_at(column as f32 + 0.5).round());
            let span = spans[column].get_or_insert([f32::MAX, f32::MIN]);
            *span = [span[0].min(from).min(to), span[1].max(from).max(to)];
        }
    }
    let mut column = 0;
    for run in spans.chunk_by(|a, b| a == b) {
        if let Some([top, bottom]) = run[0] {
            out.solid(Rect::new(r.x + column as f32 * PIXEL, r.y + top * PIXEL, run.len() as f32 * PIXEL, (bottom - top + 1.0) * PIXEL), color);
        }
        column += run.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_systems::run::lobby::{Msg, Pose, PROTOCOL};
    use crate::world_systems::run::{stage::Stage, Params};

    fn driven() -> Run {
        let mut run = Run::new("a", "b", 1.0, 1, Params::from_config(&config::Config::defaults()));
        let line = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
        run.begin_stage(Stage { ids: (0..11).collect(), length_m: 100.0, line, exits: vec![] }, (0..12).map(f64::from).collect());
        for t in 0..4 {
            run.trace.add(t as f64, t as f64 * 10.0);
        }
        run
    }

    fn racing(guests: &[&str]) -> Lobby {
        let mut l = Lobby::host("K7Q2", "h");
        for g in guests {
            l.receive(g, Msg::Hello { version: PROTOCOL, bake: String::new() }, 0.0);
        }
        l.propose("rival", 1);
        l.accept("car");
        for g in guests {
            l.receive(g, Msg::Accept { car: "car".into() }, 0.0);
        }
        l.ready(0);
        for g in guests {
            l.receive(g, Msg::Ready { stage: 0 }, 0.0);
        }
        l.tick(0.0);
        l
    }

    fn drives(l: &mut Lobby, id: &str, samples: usize) {
        for t in 1..=samples {
            l.receive(id, Msg::Pose(Pose { id: id.into(), t: t as f64, along_m: Some(t as f32), ..Pose::default() }), t as f64);
        }
    }

    fn names(g: &StageGraph) -> Vec<&str> {
        g.curves.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn players_come_in_number_order_after_you_and_one_who_left_comes_last() {
        let mut l = racing(&["z", "m", "a", "c"]);
        for id in ["h", "a", "c", "m", "z"] {
            drives(&mut l, id, 3);
        }
        l.finished(0, true, 5.0, 5.0);
        assert_eq!(names(&StageGraph::of(&driven(), Some(&l))), ["You", "P2", "P3", "P4", "P5", "Target"]);
        l.left("m", 5.0);
        assert_eq!(names(&StageGraph::of(&driven(), Some(&l))), ["You", "P2", "P3", "P4", "Left", "Target"]);
    }

    #[test]
    fn a_line_of_fewer_than_two_points_is_hidden() {
        let mut l = racing(&["a", "b"]);
        drives(&mut l, "a", 1);
        drives(&mut l, "b", 2);
        assert_eq!(names(&StageGraph::of(&driven(), Some(&l))), ["You", "P3", "Target"]);
    }

    #[test]
    fn an_impossible_finish_time_is_left_out_and_one_with_a_big_penalty_is_kept() {
        for (time, end) in [(1e12, [3.0, 3.0]), (9.0, [9.0, 100.0])] {
            let mut l = racing(&["a"]);
            drives(&mut l, "a", 3);
            l.receive("a", Msg::Finished { id: "a".into(), stage: 0, beat: false, time }, 3.0);
            let g = StageGraph::of(&driven(), Some(&l));
            assert_eq!(g.curves[1].points.last(), Some(&end));
        }
    }

    fn painted(points: &[[f32; 2]]) -> Vec<Rect> {
        let mut out = DrawList::default();
        paint_curve(&mut out, Rect::new(10.0, 20.0, 200.0, 100.0), points, theme::GREEN);
        out.quads.iter().map(|q| Rect::new(q.rect[0], q.rect[1], q.rect[2], q.rect[3])).collect()
    }

    #[test]
    fn a_curve_is_one_unbroken_line_of_whole_pixels_from_corner_to_corner() {
        let quads = painted(&[[0.0, 0.0], [0.3, 0.1], [0.31, 0.7], [1.0, 1.0]]);
        assert!(quads.iter().all(|q| [q.x, q.y, q.w, q.h].iter().all(|v| v % PIXEL == 0.0)), "{quads:?}");
        assert_eq!((quads[0].x, quads[0].bottom()), (10.0, 120.0));
        let last = quads.last().unwrap();
        assert_eq!((last.right(), last.y), (210.0, 20.0));
        for w in quads.windows(2) {
            assert_eq!(w[0].right(), w[1].x);
            assert!(w[0].y <= w[1].bottom() && w[1].y <= w[0].bottom(), "a gap between {w:?}");
        }
    }

    #[test]
    fn a_reset_to_a_checkpoint_drops_straight_down() {
        let quads = painted(&[[0.0, 0.0], [0.5, 0.8], [0.502, 0.4], [1.0, 1.0]]);
        assert!(quads.iter().any(|q| q.w <= 2.0 * PIXEL && q.h >= 36.0), "{quads:?}");
    }
}
