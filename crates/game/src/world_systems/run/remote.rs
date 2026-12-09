//! Another player's car as their pose messages describe it, drawn a little in the past so it moves smoothly between packets.

use super::lobby::Pose;

#[derive(Clone, Debug, Default)]
pub struct Track {
    poses: Vec<(f64, Pose)>,
}

impl Track {
    pub fn push(&mut self, _pose: Pose, _now: f64) {
        todo!()
    }

    pub fn at(&self, _now: f64) -> Option<Pose> {
        todo!()
    }

    pub fn velocity(&self) -> [f32; 3] {
        todo!()
    }
}
