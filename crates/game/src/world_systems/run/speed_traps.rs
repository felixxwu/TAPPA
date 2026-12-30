//! Speed traps: where they stand on a stage, the speed each one asks for, and which the player beat, all from simulated drivers of known skill in the player's own car.

use super::target::{self, Car};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

pub const SKILLS: [f64; 15] = [0.5, 0.55, 0.6, 0.65, 0.7, 0.75, 0.8, 0.85, 0.9, 0.95, 1.0, 1.05, 1.1, 1.15, 1.2];
pub const PERFECT: f64 = 1.0;
pub const SLOPPY: f64 = 0.75;
const NEAR_SAMPLES: usize = 8;
const NEAR_SAMPLES_OFF_ROUTE: usize = 4;
pub const MPH_PER_MPS: f64 = 2.236_936;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FirstPass {
    mps: Vec<Option<f32>>,
}

impl FirstPass {
    pub fn reach(&mut self, sample: usize, mps: f32) {
        if sample >= self.mps.len() {
            self.mps.resize(sample, None);
            self.mps.push(Some(mps));
        }
    }

    pub fn speeds(&self, samples: usize) -> Vec<Option<f32>> {
        let mut out = self.mps.clone();
        out.resize(samples, None);
        out
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageLog {
    pub car: String,
    pub pi: i64,
    pub weather: String,
    pub stage: usize,
    pub clock_s: f64,
    pub penalty_s: f64,
    pub hp: f64,
    pub nitrous: bool,
    pub along_m: Vec<f64>,
    pub driven_mps: Vec<Option<f32>>,
    pub simulated_mps: Vec<Vec<f64>>,
}

impl StageLog {
    pub fn append(&self, path: &Path) -> std::io::Result<()> {
        let line = serde_json::to_string(self)? + "\n";
        std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(line.as_bytes())
    }

    pub fn perfect(&self) -> Vec<f64> {
        (0..self.along_m.len()).map(|i| self.speed_at(i, PERFECT)).collect()
    }

    pub fn speed_at(&self, sample: usize, skill: f64) -> f64 {
        let j = SKILLS.partition_point(|s| *s < skill).clamp(1, SKILLS.len() - 1);
        let t = ((skill - SKILLS[j - 1]) / (SKILLS[j] - SKILLS[j - 1])).clamp(0.0, 1.0);
        let (low, high) = (self.simulated_mps[j - 1][sample], self.simulated_mps[j][sample]);
        low + (high - low) * t
    }

    pub fn skill_shown(&self, sample: usize) -> Option<f64> {
        let mps = self.driven_mps.get(sample).copied().flatten()? as f64;
        let speed = |j: usize| self.simulated_mps[j][sample];
        let Some(j) = (0..SKILLS.len()).find(|&j| speed(j) >= mps) else { return SKILLS.last().copied() };
        if j == 0 {
            return Some(SKILLS[0]);
        }
        Some(SKILLS[j - 1] + (SKILLS[j] - SKILLS[j - 1]) * (mps - speed(j - 1)) / (speed(j) - speed(j - 1)))
    }

    pub fn trap_spots(&self, placing: Placing) -> Vec<usize> {
        let sloppy: Vec<f64> = (0..self.along_m.len()).map(|i| self.speed_at(i, SLOPPY)).collect();
        spots(&self.along_m, &self.perfect(), &sloppy, placing)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Placing {
    pub most: usize,
    pub apart_m: f64,
    pub least_gap: f64,
}

pub fn spots(along_m: &[f64], perfect: &[f64], sloppy: &[f64], placing: Placing) -> Vec<usize> {
    let gap = |i: usize| 1.0 - sloppy[i] / perfect[i].max(1e-6);
    let first_braking = perfect.windows(2).position(|w| w[1] < w[0]).unwrap_or(perfect.len());
    let gaining = |i: usize| perfect[i - 1] < perfect[i] && perfect[i] < perfect[i + 1];
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut corner = 0;
    for i in first_braking.max(1)..perfect.len().saturating_sub(1) {
        if perfect[i] < perfect[i - 1] {
            corner = i;
        }
        if gaining(i) && gap(i) >= placing.least_gap {
            open.push((i, corner));
        }
    }
    open.sort_by(|a, b| gap(b.0).total_cmp(&gap(a.0)));
    let mut taken: Vec<(usize, usize)> = Vec::new();
    for (i, corner) in open {
        if taken.len() < placing.most && taken.iter().all(|&(j, other)| other != corner && (along_m[i] - along_m[j]).abs() >= placing.apart_m) {
            taken.push((i, corner));
        }
    }
    let mut spots: Vec<usize> = taken.into_iter().map(|(i, _)| i).collect();
    spots.sort_unstable();
    spots
}

pub fn rising(spots: &[usize], first: &[f64], last: &[f64]) -> Vec<f64> {
    let mut out = first.to_vec();
    let steps = spots.len().saturating_sub(1).max(1) as f64;
    for (n, &i) in spots.iter().enumerate() {
        out[i] = first[i] + (last[i] - first[i]) * n as f64 / steps;
    }
    out
}

pub fn mph(mps: f64) -> i64 {
    (mps * MPH_PER_MPS).round_ties_even() as i64
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Passed {
    At(i64),
    Skipped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trap {
    pub sample: usize,
    pub at: [f32; 2],
    pub dir: [f32; 2],
    pub target_mph: i64,
    pub passed: Option<Passed>,
    pub passed_s: f64,
}

impl Trap {
    pub fn beaten(&self) -> bool {
        matches!(self.passed, Some(Passed::At(mph)) if mph >= self.target_mph)
    }

    fn past(&self, p: [f32; 2]) -> bool {
        self.beyond_m(p) >= 0.0
    }

    pub fn beyond_m(&self, p: [f32; 2]) -> f32 {
        (p[0] - self.at[0]) * self.dir[0] + (p[1] - self.at[1]) * self.dir[1]
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Course {
    pub traps: Vec<Trap>,
    last: Option<[f32; 2]>,
}

pub struct Moment {
    pub at: [f32; 2],
    pub mps: f64,
    pub progress: usize,
    pub on_route: bool,
    pub clock_s: f64,
}

impl Course {
    pub fn new(line: &[[f32; 2]], spots: &[usize], target_mps: &[f64]) -> Course {
        let trap = |&i: &usize| {
            let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(line.len() - 1)]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-6);
            Trap { sample: i, at: line[i], dir: [(b[0] - a[0]) / len, (b[1] - a[1]) / len], target_mph: mph(target_mps[i]), passed: None, passed_s: 0.0 }
        };
        Course { traps: spots.iter().map(trap).collect(), last: None }
    }

    pub fn beaten(&self) -> i64 {
        self.traps.iter().filter(|t| t.beaten()).count() as i64
    }

    pub fn next(&self) -> Option<usize> {
        self.traps.iter().position(|t| t.passed.is_none())
    }

    pub fn over(&self, p: [f32; 2]) -> bool {
        self.next().is_none() || self.traps.last().is_some_and(|t| t.past(p))
    }

    pub fn drive(&mut self, now: &Moment) {
        let from = self.last.replace(now.at);
        let slack = if now.on_route { NEAR_SAMPLES } else { NEAR_SAMPLES_OFF_ROUTE };
        while let Some(i) = self.next() {
            let trap = &self.traps[i];
            let near = now.progress.abs_diff(trap.sample) <= slack;
            let crossed = now.on_route && near && from.is_some_and(|p| !trap.past(p)) && trap.past(now.at);
            if crossed {
                self.settle(i, Passed::At(mph(now.mps)), now.clock_s);
            } else if now.progress > trap.sample + slack {
                self.settle(i, Passed::Skipped, now.clock_s);
            } else {
                break;
            }
        }
    }

    pub fn lose_next(&mut self, clock_s: f64) {
        self.last = None;
        if let Some(i) = self.next() {
            self.settle(i, Passed::Skipped, clock_s);
        }
    }

    pub fn close(&mut self, clock_s: f64) {
        while let Some(i) = self.next() {
            self.settle(i, Passed::Skipped, clock_s);
        }
    }

    pub fn restart(&mut self) {
        self.last = None;
        for trap in &mut self.traps {
            trap.passed = None;
        }
    }

    fn settle(&mut self, i: usize, passed: Passed, clock_s: f64) {
        let trap = &mut self.traps[i];
        (trap.passed, trap.passed_s) = (Some(passed), clock_s);
    }
}

pub fn along(line: &[[f32; 2]]) -> Vec<f64> {
    let mut at = 0.0;
    let steps = line.windows(2).map(|w| ((w[1][0] - w[0][0]) as f64).hypot((w[1][1] - w[0][1]) as f64));
    std::iter::once(0.0).chain(steps.map(|d| { at += d; at })).collect()
}

pub fn at_skill(line: &[[f32; 2]], height: &[f32], grip: &[f32], car: &Car, skill: f64) -> Vec<f64> {
    target::speeds(line, height, grip, &Car { grip: car.grip * skill, brake_n: car.brake_n * skill, ..car.clone() })
}

pub fn simulate(line: &[[f32; 2]], height: &[f32], grip: &[f32], car: &Car) -> Vec<Vec<f64>> {
    SKILLS.iter().map(|&skill| at_skill(line, height, grip, car, skill)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car() -> Car {
        Car { mass_kg: 1200.0, power_w: 100_000.0, drag: 0.4, grip: 1.0, driven: 0.6, top_mps: 60.0, roll: 0.0, downforce: 0.0, load_sens: 0.0, brake_n: 12_000.0, brake_grip: 1.0, pull: Vec::new(), shift_s: 0.0, balance: None }
    }

    fn two_straights_and_a_bend() -> Vec<[f32; 2]> {
        let bend = (1..16).map(|i| { let a = i as f32 * 0.1; [400.0 + 20.0 * a.sin(), 20.0 - 20.0 * a.cos()] });
        (0..201).map(|i| [i as f32 * 2.0, 0.0]).chain(bend).chain((1..200).map(|i| [420.0, 20.0 + i as f32 * 2.0])).collect()
    }

    fn log() -> StageLog {
        let line = two_straights_and_a_bend();
        let simulated_mps = simulate(&line, &[], &[], &car());
        StageLog { car: "c".into(), pi: 1, weather: "dry".into(), stage: 1, clock_s: 1.0, penalty_s: 0.0, hp: 1.0, nitrous: false, along_m: along(&line), driven_mps: vec![None; line.len()], simulated_mps }
    }

    #[test]
    fn only_the_first_pass_of_a_spot_counts_and_skipped_ones_stay_empty() {
        let mut pass = FirstPass::default();
        for (sample, mps) in [(0, 5.0), (0, 9.0), (3, 20.0), (1, 30.0), (3, 40.0), (4, 21.0)] {
            pass.reach(sample, mps);
        }
        assert_eq!(pass.speeds(6), [Some(5.0), None, None, Some(20.0), Some(21.0), None]);
    }

    #[test]
    fn a_drive_at_a_known_skill_is_read_back_as_that_skill() {
        let mut log = log();
        let spot = log.trap_spots(Placing { most: 1, apart_m: 50.0, least_gap: 0.05 })[0];
        for skill in [0.62, 0.9, 1.0, 1.08] {
            log.driven_mps[spot] = Some(log.speed_at(spot, skill) as f32);
            assert!((log.skill_shown(spot).unwrap() - skill).abs() < 1e-3, "{skill}: {:?}", log.skill_shown(spot));
        }
        log.driven_mps[spot] = Some(0.0);
        assert_eq!(log.skill_shown(spot), Some(SKILLS[0]));
        log.driven_mps[spot] = None;
        assert_eq!(log.skill_shown(spot), None, "a spot that was never passed says nothing");
    }

    #[test]
    fn a_corner_gets_one_trap_just_after_it_however_long_the_straight_that_follows() {
        let log = log();
        let (spots, perfect) = (log.trap_spots(Placing { most: 10, apart_m: 40.0, least_gap: 0.0 }), log.perfect());
        assert_eq!(spots.len(), 1, "one bend, one trap, and none on the finish line for its own sake");
        assert!(perfect[spots[0] + 1] > perfect[spots[0]], "not in a braking zone");
        assert!((400.0..450.0).contains(&log.along_m[spots[0]]), "{}", log.along_m[spots[0]]);
    }

    #[test]
    fn a_slow_corner_beats_a_fast_one_that_costs_a_sloppy_driver_a_smaller_share_of_the_speed() {
        let along_m: Vec<f64> = (0..10).map(|i| i as f64 * 50.0).collect();
        let perfect = [40.0, 38.0, 39.0, 40.0, 20.0, 10.0, 11.0, 12.0, 13.0, 14.0];
        let sloppy = [40.0, 34.0, 35.0, 36.5, 18.0, 8.0, 9.0, 10.5, 12.0, 13.5];
        let at = |most: usize, apart_m: f64, least_gap: f64| spots(&along_m, &perfect, &sloppy, Placing { most, apart_m, least_gap });
        assert_eq!(at(1, 0.0, 0.0), [6]);
        assert_eq!(at(5, 0.0, 0.0), [2, 6]);
        assert_eq!(at(5, 0.0, 0.15), [6], "a corner that tests too little has no trap");
        assert_eq!(at(5, 250.0, 0.0), [6], "too near the better one");
    }

    #[test]
    fn stages_are_added_to_the_end_of_the_log() {
        let path = std::env::temp_dir().join(format!("tappa-speed-log-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let log = StageLog { along_m: vec![0.0, 2.5], driven_mps: vec![None, Some(3.5)], simulated_mps: vec![vec![1.0, 2.0]; SKILLS.len()], ..log() };
        log.append(&path).unwrap();
        log.append(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let back: Vec<StageLog> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(back, [log.clone(), log]);
    }

    fn course(targets: &[f64]) -> (Vec<[f32; 2]>, Course) {
        let line: Vec<[f32; 2]> = (0..100).map(|i| [i as f32 * 4.0, 0.0]).collect();
        let (spots, speeds): (Vec<usize>, Vec<f64>) = ((0..targets.len()).map(|i| 20 + i * 20).collect(), (0..100).map(|i: usize| targets.get((i / 20).saturating_sub(1)).copied().unwrap_or(1.0)).collect());
        let course = Course::new(&line, &spots, &speeds);
        (line, course)
    }

    fn drive(course: &mut Course, samples: std::ops::Range<usize>, mps: f64) {
        for x in samples.start * 4..samples.end * 4 {
            course.drive(&Moment { at: [x as f32, 1.0], mps, progress: x / 4, on_route: true, clock_s: x as f64 });
        }
    }

    #[test]
    fn a_trap_counts_for_a_car_that_takes_the_bend_wide_and_so_reaches_it_later_on_the_road_than_the_racing_line_does() {
        for late in [0, 5, 7] {
            let (_, mut c) = course(&[10.0]);
            for x in 60..140 {
                c.drive(&Moment { at: [x as f32, 0.0], mps: 12.0, progress: x / 4 + late, on_route: true, clock_s: 0.0 });
            }
            assert_eq!(c.traps[0].passed, Some(Passed::At(mph(12.0))), "{late} samples on");
        }
    }

    #[test]
    fn a_trap_is_beaten_by_the_speed_the_dial_shows_as_the_car_crosses_it() {
        let (_, mut c) = course(&[20.0, 20.0]);
        drive(&mut c, 0..21, 19.9);
        drive(&mut c, 21..60, 19.0);
        assert_eq!((mph(20.0), mph(19.9)), (45, 45));
        assert_eq!(c.traps.iter().map(|t| t.passed).collect::<Vec<_>>(), [Some(Passed::At(45)), Some(Passed::At(43))]);
        assert_eq!((c.traps[0].beaten(), c.beaten()), (true, 1), "the same whole mph is enough");
    }

    #[test]
    fn only_the_first_pass_of_a_trap_counts() {
        let (_, mut c) = course(&[20.0]);
        drive(&mut c, 0..30, 10.0);
        drive(&mut c, 10..30, 40.0);
        assert_eq!(c.traps[0].passed, Some(Passed::At(mph(10.0))));
    }

    #[test]
    fn a_trap_driven_round_is_skipped_and_the_ones_after_it_still_count() {
        let (_, mut c) = course(&[20.0, 20.0]);
        for x in 0..120 {
            c.drive(&Moment { at: [x as f32, 30.0], mps: 40.0, progress: x / 4, on_route: false, clock_s: 0.0 });
        }
        assert_eq!(c.traps[0].passed, Some(Passed::Skipped));
        drive(&mut c, 30..60, 40.0);
        assert!(c.traps[1].beaten());
    }

    #[test]
    fn a_lost_trap_cannot_be_won_back() {
        let (_, mut c) = course(&[20.0, 20.0]);
        c.lose_next(3.0);
        drive(&mut c, 0..60, 40.0);
        assert_eq!((c.traps[0].passed, c.beaten()), (Some(Passed::Skipped), 1));
        c.restart();
        assert_eq!(c.next(), Some(0));
    }

    #[test]
    fn the_first_trap_asks_for_the_easy_speed_and_the_last_for_the_hard_one() {
        let (easy, hard) = (vec![10.0; 6], vec![20.0; 6]);
        let asked = rising(&[1, 3, 4], &easy, &hard);
        assert_eq!([1, 3, 4].map(|i| asked[i]), [10.0, 15.0, 20.0]);
        assert_eq!(rising(&[2], &easy, &hard)[2], 10.0);
    }

    #[test]
    fn a_driver_above_the_asked_skill_beats_every_trap_and_one_below_beats_none() {
        let line = two_straights_and_a_bend();
        let speeds = |skill| at_skill(&line, &[], &[], &car(), skill);
        let spots = spots(&along(&line), &speeds(PERFECT), &speeds(SLOPPY), Placing { most: 3, apart_m: 40.0, least_gap: 0.05 });
        assert!(!spots.is_empty());
        for (skill, beaten) in [(0.9, spots.len() as i64), (0.7, 0)] {
            let (mut c, driven) = (Course::new(&line, &spots, &speeds(0.8)), speeds(skill));
            for (i, p) in line.iter().enumerate() {
                c.drive(&Moment { at: *p, mps: driven[i], progress: i, on_route: true, clock_s: 0.0 });
            }
            assert_eq!(c.beaten(), beaten, "{skill}");
        }
    }
}
