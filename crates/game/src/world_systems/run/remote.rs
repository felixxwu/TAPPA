//! Another player's car as their pose messages describe it, drawn a little in the past so it moves smoothly between packets.

use super::lobby::Pose;

const DELAY: f64 = 0.1;
const TIMEOUT: f64 = 0.5;
const KEEP: usize = 4;

#[derive(Clone, Debug, Default)]
pub struct Track {
    poses: Vec<(f64, Pose)>,
}

impl Track {
    pub fn push(&mut self, pose: Pose, now: f64) {
        self.poses.push((now, pose));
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
        let k = ((draw - t0) / (t1 - t0)) as f32;
        let lerp = |x: f32, y: f32| x + (y - x) * k;
        // Flip one quaternion when they point apart so the car turns the short way.
        let sign = if dot(a.rot, b.rot) < 0.0 { -1.0 } else { 1.0 };
        let mut rot = [0.0; 4];
        for j in 0..4 {
            rot[j] = lerp(a.rot[j], b.rot[j] * sign);
        }
        let len = dot(rot, rot).sqrt().max(1e-6);
        Some(Pose {
            pos: [lerp(a.pos[0], b.pos[0]), lerp(a.pos[1], b.pos[1]), lerp(a.pos[2], b.pos[2])],
            rot: rot.map(|c| c / len),
            speed: lerp(a.speed, b.speed),
            steer: lerp(a.steer, b.steer),
            rpm: lerp(a.rpm, b.rpm),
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

    const ID: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    #[test]
    fn a_track_draws_a_tenth_of_a_second_behind() {
        let mut t = Track::default();
        t.push(pose(0.0, ID), 1.0);
        t.push(pose(10.0, ID), 1.2);
        let p = t.at(1.2).unwrap();
        assert!((p.pos[0] - 5.0).abs() < 1e-4, "{:?}", p.pos);
        assert!((p.speed - 5.0).abs() < 1e-4);
    }

    #[test]
    fn a_track_goes_quiet_after_half_a_second_without_poses() {
        let mut t = Track::default();
        assert!(t.at(0.0).is_none());
        t.push(pose(3.0, ID), 1.0);
        assert_eq!(t.at(1.4).unwrap().pos[0], 3.0);
        assert!(t.at(1.6).is_none());
    }

    #[test]
    fn rotation_stays_unit_length_between_poses() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let mut t = Track::default();
        t.push(pose(0.0, ID), 0.0);
        // The same turn written as the negated quaternion; the short way round is near identity.
        t.push(pose(0.0, [0.0, -h, 0.0, -h]), 0.2);
        // Up to just before the second pose; at it, the received quaternion is returned as written.
        for i in 0..10 {
            let r = t.at(0.1 + 0.02 * i as f64).unwrap().rot;
            assert!((dot(r, r) - 1.0).abs() < 1e-4, "{r:?}");
            assert!(r[3] > 0.0, "took the long way round: {r:?}");
        }
    }

    #[test]
    fn velocity_follows_the_last_two_poses() {
        let mut t = Track::default();
        assert_eq!(t.velocity(), [0.0; 3]);
        t.push(pose(0.0, ID), 0.0);
        t.push(pose(100.0, ID), 0.5);
        t.push(pose(102.0, ID), 1.0);
        assert!((t.velocity()[0] - 4.0).abs() < 1e-4);
    }
}
