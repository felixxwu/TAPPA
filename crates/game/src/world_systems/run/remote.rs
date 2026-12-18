//! Another player's car as their pose messages describe it, drawn a little in the past so it moves smoothly between packets.

use super::lobby::Pose;

const DELAY: f64 = 0.2;
const TIMEOUT: f64 = 0.5;
const KEEP: usize = 10;
const OFFSET_DRIFT: f64 = 0.02;
const OFFSET_CATCH_UP: f64 = 0.1;

#[derive(Clone, Debug, Default)]
pub struct Track {
    poses: Vec<(f64, Pose)>,
    offset_s: f64,
}

impl Track {
    pub fn push(&mut self, pose: Pose, now: f64) {
        let sample_s = now - pose.t;
        let restarted = self.poses.last().is_none_or(|(_, last)| pose.stage != last.stage || pose.t < last.t);
        if restarted {
            self.poses.clear();
            self.offset_s = sample_s;
        } else {
            let rate = if sample_s < self.offset_s { OFFSET_CATCH_UP } else { OFFSET_DRIFT };
            self.offset_s += (sample_s - self.offset_s) * rate;
        }
        let key = (pose.t + self.offset_s).max(self.poses.last().map_or(f64::MIN, |(k, _)| *k));
        self.poses.push((key, pose));
        if self.poses.len() > KEEP {
            self.poses.remove(0);
        }
    }

    pub fn at(&self, now: f64) -> Option<Pose> {
        let (last_t, last) = self.poses.last()?;
        if now - last_t > TIMEOUT {
            return None;
        }
        let draw = now - DELAY;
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

    pub fn velocity(&self) -> [f32; 3] {
        let n = self.poses.len();
        if n < 2 {
            return [0.0; 3];
        }
        let (t0, a) = &self.poses[n - 2];
        let (t1, b) = &self.poses[n - 1];
        let dt = (t1 - t0) as f32;
        if dt <= 0.0 {
            return [0.0; 3];
        }
        [0, 1, 2].map(|j| (b.pos[j] - a.pos[j]) / dt)
    }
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
        let mut t = Track::default();
        t.push(timed(pose(0.0, ID), 1.0), 1.0);
        t.push(timed(pose(10.0, ID), 1.2), 1.2);
        let p = t.at(1.3).unwrap();
        assert!((p.pos[0] - 5.0).abs() < 1e-4, "{:?}", p.pos);
        assert!((p.speed - 5.0).abs() < 1e-4);
    }

    #[test]
    fn a_late_packet_does_not_hold_the_car_still() {
        let mut t = Track::default();
        t.push(timed(pose(0.0, ID), 1.0), 1.0);
        t.push(timed(pose(10.0, ID), 1.0 + 1.0 / 15.0), 1.0 + 1.0 / 15.0);
        t.push(timed(pose(20.0, ID), 1.0 + 0.25), 1.0 + 0.25);
        let p = t.at(1.25).unwrap();
        assert!(p.pos[0] > 5.0 && p.pos[0] < 20.0, "held then jumped: {:?}", p.pos);
    }

    #[test]
    fn a_track_goes_quiet_after_half_a_second_without_poses() {
        let mut t = Track::default();
        assert!(t.at(0.0).is_none());
        t.push(timed(pose(3.0, ID), 1.0), 1.0);
        assert_eq!(t.at(1.4).unwrap().pos[0], 3.0);
        assert!(t.at(1.6).is_none());
    }

    #[test]
    fn rotation_stays_unit_length_between_poses() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let mut t = Track::default();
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
        let mut t = Track::default();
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
    fn velocity_follows_the_last_two_poses() {
        let mut t = Track::default();
        assert_eq!(t.velocity(), [0.0; 3]);
        t.push(timed(pose(0.0, ID), 0.0), 0.0);
        t.push(timed(pose(100.0, ID), 0.5), 0.5);
        t.push(timed(pose(102.0, ID), 1.0), 1.0);
        assert!((t.velocity()[0] - 4.0).abs() < 1e-4);
    }

    #[test]
    fn poses_that_arrive_in_the_same_frame_never_give_a_non_finite_pose() {
        let mut t = Track::default();
        t.push(timed(pose(0.0, ID), 1.0), 1.0);
        t.push(timed(pose(10.0, ID), 1.0), 1.0);
        t.push(timed(pose(20.0, ID), 1.0), 1.0);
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
}
