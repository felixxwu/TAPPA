//! Another player's car as their pose messages describe it, drawn a little in the past so it moves smoothly between packets.

use super::lobby::Pose;
use gdcompat::Vec3;

const DELAY: f64 = 0.2;
const MIN_DELAY_S: f64 = 0.06;
const MAX_DELAY_S: f64 = 0.5;
const LATENESS_MARGIN: f64 = 1.5;
const LATENESS_DECAY: f64 = 0.97;
const INTERVAL_SMOOTHING: f64 = 0.1;
const DELAY_SLEW: f64 = 0.2;
const START_INTERVAL_S: f64 = 1.0 / 30.0;
const TIMEOUT: f64 = 0.5;
const OVERTAKEN_S: f64 = 0.5;
const KEEP: usize = 10;
const OFFSET_DRIFT: f64 = 0.02;
const OFFSET_CATCH_UP: f64 = 0.1;
const TOP_SPEED_MPS: f64 = 150.0;
const MOVED_SLACK_M: f64 = 5.0;
const VELOCITY_SPAN_S: f64 = 0.1;

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub dents: physics::dents::Dents,
    pub times_moved: u32,
    poses: Vec<(f64, Pose)>,
    newest_came_s: f64,
    offset_s: f64,
    delay_s: Option<f64>,
    fixed_delay_s: Option<f64>,
    interval_s: f64,
    lateness_peak_s: f64,
}

impl Track {
    pub fn push(&mut self, pose: Pose, now: f64) {
        if self.was_overtaken(&pose, now) {
            return;
        }
        self.newest_came_s = now;
        let gap_s = self.poses.last().map_or(0.0, |(_, last)| (pose.t - last.t).max(0.0));
        let sample_s = now - pose.t;
        let restarted = self.poses.last().is_none_or(|(_, last)| pose.stage != last.stage || pose.t < last.t);
        let lateness_s = if restarted { 0.0 } else { (sample_s - self.offset_s).max(0.0) };
        if restarted {
            self.poses.clear();
            self.offset_s = sample_s;
        } else {
            let rate = if sample_s < self.offset_s { OFFSET_CATCH_UP } else { OFFSET_DRIFT };
            self.offset_s += (sample_s - self.offset_s) * rate;
        }
        if self.poses.last().is_some_and(|(_, last)| was_moved(last, &pose, gap_s)) {
            self.poses.clear();
            self.times_moved += 1;
        }
        self.adapt_delay(gap_s, lateness_s);
        let key = (pose.t + self.offset_s).max(self.poses.last().map_or(f64::MIN, |(k, _)| *k));
        self.poses.push((key, pose));
        if self.poses.len() > KEEP {
            self.poses.remove(0);
        }
    }

    fn was_overtaken(&self, pose: &Pose, now: f64) -> bool {
        let Some((_, last)) = self.poses.last() else { return false };
        let behind_s = last.t - pose.t;
        pose.stage == last.stage && behind_s > 0.0 && behind_s < OVERTAKEN_S && now - self.newest_came_s < OVERTAKEN_S
    }

    fn adapt_delay(&mut self, gap_s: f64, lateness_s: f64) {
        if self.interval_s <= 0.0 {
            self.interval_s = START_INTERVAL_S;
        }
        if gap_s > 0.0 && gap_s < 1.0 {
            self.interval_s += (gap_s - self.interval_s) * INTERVAL_SMOOTHING;
        }
        self.lateness_peak_s = lateness_s.max(self.lateness_peak_s * LATENESS_DECAY);
        let target = (self.interval_s + LATENESS_MARGIN * self.lateness_peak_s).clamp(MIN_DELAY_S, MAX_DELAY_S);
        let now = self.delay_s.unwrap_or(DELAY);
        let step = DELAY_SLEW * gap_s;
        self.delay_s = Some(now + (target - now).clamp(-step, step));
    }

    pub fn delay_s(&self) -> f64 {
        self.fixed_delay_s.or(self.delay_s).unwrap_or(DELAY)
    }

    pub fn with_fixed_delay(delay_s: f64) -> Self {
        Self { fixed_delay_s: Some(delay_s), ..Self::default() }
    }

    pub fn at(&self, now: f64) -> Option<Pose> {
        let (last_t, last) = self.poses.last()?;
        if now - last_t > TIMEOUT {
            return None;
        }
        let draw = now - self.delay_s();
        let i = match self.poses.iter().position(|(t, _)| *t > draw) {
            None => return Some(last.clone()),
            Some(0) => return Some(self.poses[0].1.clone()),
            Some(i) => i,
        };
        let (t0, a) = &self.poses[i - 1];
        let (t1, b) = &self.poses[i];
        if t1 <= t0 {
            return Some(b.clone());
        }
        let kf = (draw - t0) / (t1 - t0);
        let k = kf as f32;
        let lerp = |x: f32, y: f32| x + (y - x) * k;
        let sign = if dot(a.rot, b.rot) < 0.0 { -1.0 } else { 1.0 };
        let mut rot = [0.0; 4];
        for j in 0..4 {
            rot[j] = lerp(a.rot[j], b.rot[j] * sign);
        }
        let len = dot(rot, rot).sqrt().max(1e-6);
        Some(Pose {
            t: a.t + (b.t - a.t) * kf,
            pos: [lerp(a.pos[0], b.pos[0]), lerp(a.pos[1], b.pos[1]), lerp(a.pos[2], b.pos[2])],
            rot: rot.map(|c| c / len),
            speed: lerp(a.speed, b.speed),
            steer: lerp(a.steer, b.steer),
            rpm: lerp(a.rpm, b.rpm),
            throttle: lerp(a.throttle, b.throttle),
            brake: lerp(a.brake, b.brake),
            ..b.clone()
        })
    }

    pub fn rolling_speed(&self, now: f64) -> Option<f32> {
        let speed = self.at(now)?.speed;
        let draw = now - self.delay_s();
        let newest = self.poses.len() - 1;
        let next = self.poses.iter().position(|(t, _)| *t > draw).unwrap_or(newest).max(1).min(newest);
        let (from, to) = (&self.poses[next.saturating_sub(1)].1, &self.poses[next].1);
        let tail = physics::vehicle::basis_from_quat(to.rot).column(2);
        let at = |p: &Pose| Vec3::new(p.pos[0], p.pos[1], p.pos[2]);
        let moved = at(to) - at(from);
        Some(if moved.dot(tail) > 0.0 { -speed } else { speed })
    }

    pub fn velocity(&self, now: f64) -> [f32; 3] {
        let Some((before, here)) = self.at(now - VELOCITY_SPAN_S).zip(self.at(now)) else { return [0.0; 3] };
        [0, 1, 2].map(|j| (here.pos[j] - before.pos[j]) / VELOCITY_SPAN_S as f32)
    }
}

fn was_moved(from: &Pose, to: &Pose, gap_s: f64) -> bool {
    let at = |p: &Pose| Vec3::new(p.pos[0], p.pos[1], p.pos[2]);
    (at(to) - at(from)).length() as f64 > TOP_SPEED_MPS * gap_s + MOVED_SLACK_M
}

fn dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(x: f32, rot: [f32; 4]) -> Pose {
        Pose {
            id: "p".into(),
            car: "c".into(),
            stage: 0,
            t: 0.0,
            pos: [x, 0.0, 0.0],
            rot,
            speed: x,
            ..Default::default()
        }
    }

    fn timed(mut p: Pose, t: f64) -> Pose {
        p.t = t;
        p
    }

    const ID: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    #[test]
    fn a_track_draws_two_tenths_of_a_second_behind() {
        let mut t = Track::with_fixed_delay(DELAY);
        t.push(timed(pose(0.0, ID), 1.0), 1.0);
        t.push(timed(pose(10.0, ID), 1.2), 1.2);
        let p = t.at(1.3).unwrap();
        assert!((p.pos[0] - 5.0).abs() < 1e-4, "{:?}", p.pos);
        assert!((p.speed - 5.0).abs() < 1e-4);
    }

    #[test]
    fn a_late_packet_does_not_hold_the_car_still() {
        let mut t = Track::with_fixed_delay(DELAY);
        t.push(timed(pose(0.0, ID), 1.0), 1.0);
        t.push(timed(pose(10.0, ID), 1.0 + 1.0 / 15.0), 1.0 + 1.0 / 15.0);
        t.push(timed(pose(20.0, ID), 1.0 + 0.25), 1.0 + 0.25);
        let p = t.at(1.25).unwrap();
        assert!(p.pos[0] > 5.0 && p.pos[0] < 20.0, "held then jumped: {:?}", p.pos);
    }

    #[test]
    fn a_track_goes_quiet_after_half_a_second_without_poses() {
        let mut t = Track::with_fixed_delay(DELAY);
        assert!(t.at(0.0).is_none());
        t.push(timed(pose(3.0, ID), 1.0), 1.0);
        assert_eq!(t.at(1.4).unwrap().pos[0], 3.0);
        assert!(t.at(1.6).is_none());
    }

    #[test]
    fn rotation_stays_unit_length_between_poses() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let mut t = Track::with_fixed_delay(DELAY);
        t.push(timed(pose(0.0, ID), 0.0), 0.0);
        t.push(timed(pose(0.0, [0.0, -h, 0.0, -h]), 0.2), 0.2);
        for i in 0..10 {
            let r = t.at(0.1 + 0.02 * i as f64).unwrap().rot;
            assert!((dot(r, r) - 1.0).abs() < 1e-4, "{r:?}");
            assert!(r[3] > 0.0, "took the long way round: {r:?}");
        }
    }

    #[test]
    fn a_track_lerps_the_brake_lamp_and_keeps_the_latest_effect_counters() {
        let mut t = Track::with_fixed_delay(DELAY);
        let mut a = pose(0.0, ID);
        a.t = 10.0;
        a.brake = 0.0;
        a.misfires = 1;
        a.limiter_cuts = 2;
        let mut b = pose(10.0, ID);
        b.t = 10.4;
        b.brake = 1.0;
        b.misfires = 5;
        b.limiter_cuts = 9;
        b.nitrous = true;
        t.push(a, 1.0);
        t.push(b, 1.4);
        let p = t.at(1.4).unwrap();
        assert!((p.brake - 0.5).abs() < 1e-4, "brake {}", p.brake);
        assert!((p.t - 10.2).abs() < 1e-6, "the stage clock is interpolated too: {}", p.t);
        assert_eq!((p.misfires, p.limiter_cuts, p.nitrous), (5, 9, true), "counters stay at the newest pose");
    }

    #[test]
    fn a_car_moving_towards_its_tail_rolls_backwards_whichever_way_it_faces() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        for (facing, forward) in [(ID, [0.0, -1.0]), ([0.0, h, 0.0, h], [-1.0, 0.0]), ([0.0, 1.0, 0.0, 0.0], [0.0, 1.0])] {
            for way in [1.0, -1.0] {
                let mut t = Track::with_fixed_delay(DELAY);
                for i in 0..3 {
                    let gone_m = way * i as f32;
                    let at = Pose { pos: [forward[0] * gone_m, 0.0, forward[1] * gone_m], speed: 10.0, ..pose(0.0, facing) };
                    t.push(timed(at, 1.0 + i as f64 * 0.1), 1.0 + i as f64 * 0.1);
                }
                for now in [1.25, 1.35, 1.45] {
                    assert_eq!(t.rolling_speed(now), Some(10.0 * way), "facing {facing:?} at {now}");
                }
            }
        }
    }

    #[test]
    fn a_car_with_one_pose_or_none_rolls_forwards_or_not_at_all() {
        let mut t = Track::with_fixed_delay(DELAY);
        assert_eq!(t.rolling_speed(1.0), None);
        t.push(timed(pose(3.0, ID), 1.0), 1.0);
        assert_eq!(t.rolling_speed(1.1), Some(3.0));
    }

    #[test]
    fn velocity_follows_the_last_two_poses() {
        let mut t = Track::with_fixed_delay(DELAY);
        assert_eq!(t.velocity(0.0), [0.0; 3]);
        t.push(timed(pose(0.0, ID), 0.0), 0.0);
        t.push(timed(pose(50.0, ID), 0.5), 0.5);
        t.push(timed(pose(52.0, ID), 1.0), 1.0);
        assert!((t.velocity(1.0 + DELAY)[0] - 4.0).abs() < 1e-3);
    }

    #[test]
    fn a_car_put_back_at_a_checkpoint_is_there_at_once_and_stands_still() {
        let mut t = Track::default();
        stream(&mut t, 30, |_| 0.0);
        let delay_s = t.delay_s();
        let sent_s = 1.0;
        t.push(timed(pose(-300.0, ID), sent_s), 1.0 + sent_s);
        for k in 0..12 {
            let now = 2.0 + k as f64 / 60.0;
            assert_eq!(t.at(now).unwrap().pos[0], -300.0, "drawn on the way there");
            assert_eq!(t.velocity(now), [0.0; 3]);
        }
        assert!((t.delay_s() - delay_s).abs() < 0.01, "the link is as fast as it was");
    }

    #[test]
    fn a_fast_car_is_not_taken_for_a_moved_one_when_messages_are_lost() {
        let mut t = Track::with_fixed_delay(DELAY);
        t.push(timed(pose(0.0, ID), 1.0), 1.0);
        t.push(timed(pose(40.0, ID), 1.4), 1.4);
        assert!((t.at(1.4).unwrap().pos[0] - 20.0).abs() < 1e-3);
    }

    #[test]
    fn poses_that_arrive_in_the_same_frame_never_give_a_non_finite_pose() {
        let mut t = Track::default();
        t.push(timed(pose(0.0, ID), 1.0), 1.0);
        t.push(timed(pose(1.0, ID), 1.0), 1.0);
        t.push(timed(pose(2.0, ID), 1.0), 1.0);
        for now in [1.0, 1.1, 1.2, 1.3] {
            let p = t.at(now).unwrap();
            assert!(p.pos.iter().chain(p.rot.iter()).all(|c| c.is_finite()), "{now}: {p:?}");
        }
    }

    #[test]
    fn arrival_jitter_does_not_make_the_car_stutter() {
        let mut t = Track::default();
        let arrivals = [0.000, 0.041, 0.062, 0.105, 0.121, 0.170, 0.190, 0.239, 0.251, 0.300];
        for (i, a) in arrivals.iter().enumerate() {
            let sent_s = i as f64 / 30.0;
            let mut p = pose(sent_s as f32 * 30.0, ID);
            p.t = sent_s;
            t.push(p, 1.0 + a);
        }
        let mut last = None;
        for k in 0..20 {
            let x = t.at(1.25 + k as f64 / 120.0).map(|p| p.pos[0]);
            if let (Some(a), Some(b)) = (last, x) {
                let step: f32 = b - a;
                assert!((step - 0.25).abs() < 0.08, "step {step}");
            }
            last = x;
        }
    }

    fn stream(t: &mut Track, n: usize, late_s: impl Fn(usize) -> f64) {
        for i in 0..n {
            let sent_s = i as f64 / 30.0;
            t.push(timed(pose(i as f32, ID), sent_s), 1.0 + sent_s + late_s(i));
        }
    }

    #[test]
    fn a_message_overtaken_by_a_newer_one_changes_nothing() {
        let (mut in_order, mut swapped) = (Track::default(), Track::default());
        for t in [&mut in_order, &mut swapped] {
            stream(t, 30, |_| 0.0);
        }
        swapped.push(timed(pose(27.0, ID), 27.0 / 30.0), 2.0);
        for k in 0..12 {
            let now = 2.0 + k as f64 / 60.0;
            assert_eq!(swapped.at(now), in_order.at(now), "at {now}");
        }
        assert_eq!(swapped.delay_s(), in_order.delay_s());
    }

    #[test]
    fn a_stage_started_again_soon_after_its_start_is_shown_from_the_start() {
        let mut t = Track::default();
        stream(&mut t, 10, |_| 0.0);
        let again_s = 3.0;
        t.push(timed(pose(0.0, ID), 0.0), again_s);
        assert_eq!(t.at(again_s).unwrap().pos[0], 0.0);
    }

    #[test]
    fn a_steady_fast_connection_gets_a_short_delay() {
        let mut t = Track::default();
        stream(&mut t, 120, |_| 0.0);
        assert!(t.delay_s() < 0.1, "{}", t.delay_s());
    }

    #[test]
    fn a_connection_with_late_bursts_gets_a_delay_that_covers_them() {
        let mut t = Track::default();
        stream(&mut t, 240, |i| if i % 10 == 0 { 0.15 } else { 0.0 });
        assert!(t.delay_s() >= 0.15, "{}", t.delay_s());
    }

    #[test]
    fn the_delay_is_capped_and_never_makes_a_car_jump_back() {
        let mut t = Track::default();
        let mut last_draw = f64::MIN;
        for i in 0..300 {
            let sent_s = i as f64 / 30.0;
            let late = if i > 100 { 2.0 } else { 0.0 };
            let now = 1.0 + sent_s + late;
            t.push(timed(pose(i as f32, ID), sent_s), now);
            let draw = now - t.delay_s();
            assert!(draw >= last_draw - 1e-9, "draw time went back at {i}");
            last_draw = draw;
        }
        assert!(t.delay_s() <= MAX_DELAY_S + 1e-9);
    }
}
