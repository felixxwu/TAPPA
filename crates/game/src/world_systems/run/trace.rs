//! How far along the stage a player was at each moment of the stage clock, kept for the graph on the results page.

const EVERY_S: f64 = 0.5;
const MAX_POINTS: usize = 512;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    points: Vec<[f64; 2]>,
    halvings: i32,
    finish_s: Option<f64>,
}

impl Trace {
    pub fn add(&mut self, t: f64, along_m: f64) {
        if !(t.is_finite() && along_m.is_finite() && t >= 0.0) {
            return;
        }
        let i = self.points.partition_point(|p| p[0] <= t);
        let slot = self.slot(t);
        if self.points[i.saturating_sub(1)..].iter().take(2).any(|p| self.slot(p[0]) == slot) {
            return;
        }
        self.points.insert(i, [t, along_m]);
        while self.points.len() > MAX_POINTS {
            self.halvings += 1;
            let every_s = self.every_s();
            self.points.dedup_by_key(|p| slot_of(p[0], every_s));
        }
    }

    pub fn finish(&mut self, t: f64) {
        self.finish_s = Some(t);
    }

    pub fn over(&self, stage_m: f64) -> Vec<[f64; 2]> {
        self.over_with_finish_by(stage_m, f64::INFINITY)
    }

    pub fn over_with_finish_by(&self, stage_m: f64, latest_s: f64) -> Vec<[f64; 2]> {
        let finish_s = self.finish_s.filter(|t| (0.0..=latest_s).contains(t));
        if self.points.is_empty() {
            return vec![];
        }
        let before = self.points.iter().filter(|p| finish_s.is_none_or(|f| p[0] < f)).map(|p| [p[0], p[1].clamp(0.0, stage_m)]);
        before.chain(finish_s.map(|t| [t, stage_m])).collect()
    }

    fn every_s(&self) -> f64 {
        EVERY_S * 2f64.powi(self.halvings)
    }

    fn slot(&self, t: f64) -> u64 {
        slot_of(t, self.every_s())
    }
}

fn slot_of(t: f64, every_s: f64) -> u64 {
    (t / every_s) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn driven(seconds: f64) -> Trace {
        let mut trace = Trace::default();
        for i in 0..(seconds * 60.0) as usize {
            let t = i as f64 / 60.0;
            trace.add(t, t * 10.0);
        }
        trace
    }

    #[test]
    fn a_stage_is_sampled_twice_a_second() {
        let points = driven(10.0).over(1000.0);
        assert_eq!(points.len(), 20);
        assert!(points.windows(2).all(|w| (w[1][0] - w[0][0] - EVERY_S).abs() < 0.02), "{points:?}");
    }

    #[test]
    fn a_very_long_stage_is_kept_whole_in_a_bounded_number_of_points() {
        let trace = driven(3600.0);
        assert!(trace.points.len() <= MAX_POINTS && trace.points.len() > MAX_POINTS / 4, "{}", trace.points.len());
        assert_eq!(trace.points[0][0], 0.0);
        assert!(trace.points.last().unwrap()[0] > 3590.0);
        assert!(trace.points.windows(2).all(|w| w[1][0] > w[0][0]));
    }

    #[test]
    fn late_and_repeated_samples_end_up_in_order() {
        let mut trace = Trace::default();
        for t in [0.0, 1.6, 1.1, 1.1, 3.0, 2.2] {
            trace.add(t, t * 10.0);
        }
        assert_eq!(trace.over(100.0), [[0.0, 0.0], [1.1, 11.0], [1.6, 16.0], [2.2, 22.0], [3.0, 30.0]]);
    }

    #[test]
    fn a_finish_ends_the_line_at_the_official_time_whatever_arrives_after() {
        let mut trace = Trace::default();
        trace.add(1.0, 40.0);
        trace.finish(2.3);
        trace.add(1.6, 70.0);
        trace.add(2.5, 99.0);
        assert_eq!(trace.over(100.0), [[1.0, 40.0], [1.6, 70.0], [2.3, 100.0]]);
    }

    #[test]
    fn a_finish_alone_draws_nothing() {
        let mut trace = Trace::default();
        trace.finish(2.3);
        assert!(trace.over(100.0).is_empty());
    }

    #[test]
    fn nonsense_from_the_network_is_left_out_or_held_to_the_stage() {
        let mut trace = Trace::default();
        for (t, m) in [(f64::NAN, 1.0), (1.0, f64::INFINITY), (-1.0, 5.0), (2.0, -50.0), (3.0, 1e9)] {
            trace.add(t, m);
        }
        assert_eq!(trace.over(100.0), [[2.0, 0.0], [3.0, 100.0]]);
    }
}
