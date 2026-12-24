//! Watching another player's car once this player's stage is over.

use super::super::lobby::Pose;
use crate::camera::{LookInput, Target, View};
use crate::spectators::CarPose;
use crate::Game;
use gdcompat::{Transform3D, Vec3};

impl Game {
    pub(crate) fn spectate_view(&self) -> Option<View> {
        self.spectate_target()?;
        let chase = self.chase.as_ref()?;
        Some(View { transform: chase.transform, fov: chase.fov })
    }

    pub fn spectate_step(&mut self, dir: i32) {
        let Some(lobby) = &self.systems.lobby else { return };
        let driving = lobby.still_driving();
        if driving.is_empty() {
            return;
        }
        let at = self.systems.spectate.as_ref().and_then(|id| driving.iter().position(|d| d == id));
        let i = at.map_or(0, |i| (i as i32 + dir).rem_euclid(driving.len() as i32) as usize);
        self.systems.spectate = Some(driving[i].clone());
    }

    pub fn spectate_tick(&mut self) -> bool {
        self.spectate_follow_on();
        let Some(target) = self.spectate_target() else { return false };
        let look = LookInput { stick: self.free_look_stick(), current: true };
        let Some(chase) = self.chase.as_mut() else { return false };
        let times_moved = |id: &str| self.systems.remote.get(id).map_or(0, |t| t.times_moved);
        chase.follow(self.systems.spectate.as_deref().map(|id| (id, times_moved(id))));
        let shake = std::mem::replace(&mut chase.params.shake_max, 0.0);
        chase.tick(&target, look, 1.0 / 60.0);
        chase.params.shake_max = shake;
        true
    }

    pub fn spectate_hud(&self) -> Option<(String, Option<String>)> {
        let (lobby, id) = (self.systems.lobby.as_ref()?, self.systems.spectate.as_ref()?);
        let label = format!("Spectating · Player {}", lobby.player_number(id));
        let wait = lobby.wait_left(self.lobby_now()).map(|s| format!("Waiting {}", clock(s)));
        Some((label, wait))
    }

    pub fn spectate_delta(&self) -> Option<f64> {
        let pose = self.spectate_pose()?;
        let run = self.systems.run.as_ref().filter(|r| pose.stage == r.k)?;
        let facing = physics::vehicle::basis_from_quat(pose.rot).column(2);
        let pace = pace_at(&run.ghost_line, &run.pace, [pose.pos[0], pose.pos[2]], [-facing.x, -facing.z])?;
        Some(pose.t - pace)
    }

    pub fn lobby_wait_hud(&self) -> Option<String> {
        if self.systems.spectate.is_some() || self.systems.run_screen != super::Screen::Stage {
            return None;
        }
        let left = self.systems.lobby.as_ref()?.wait_left(self.lobby_now())?;
        Some(format!("A player finished · {} left", clock(left)))
    }

    pub fn spectate_ground(&self) -> Option<([f32; 2], [f32; 2])> {
        let t = self.spectate_target()?.transform;
        Some(([t.origin.x, t.origin.z], [-t.basis.column(2).x, -t.basis.column(2).z]))
    }

    pub(crate) fn spectate_crowd_pose(&self) -> Option<CarPose> {
        let t = self.spectate_target()?;
        Some(CarPose::at(self.car.id, &t.transform, t.velocity, t.half_length, self.half_width))
    }

    pub(crate) fn lobby_now(&self) -> f64 {
        self.tick_no as f64 / 60.0
    }

    fn spectate_follow_on(&mut self) {
        let (Some(lobby), Some(id)) = (&self.systems.lobby, &self.systems.spectate) else { return };
        let driving = lobby.still_driving();
        if driving.is_empty() || driving.contains(id) {
            return;
        }
        let n = lobby.player_number(id);
        let next = driving.iter().find(|d| lobby.player_number(d) > n).unwrap_or(&driving[0]).clone();
        self.systems.spectate = Some(next);
    }

    pub fn spectate_pose(&self) -> Option<Pose> {
        let id = self.systems.spectate.as_ref()?;
        self.systems.lobby.as_ref()?;
        self.systems.remote.get(id).and_then(|t| t.at(self.systems.net_now)).or_else(|| self.systems.lobby.as_ref()?.poses().into_iter().find(|p| &p.id == id).cloned())
    }

    fn spectate_target(&self) -> Option<Target> {
        let id = self.systems.spectate.as_ref()?;
        let pose = self.spectate_pose()?;
        let before = self.systems.remote.get(id).and_then(|t| t.at(self.systems.net_now - 0.1));
        let v = before.map_or([0.0; 3], |b| [0, 1, 2].map(|i| (pose.pos[i] - b.pos[i]) / 0.1));
        Some(Target {
            transform: Transform3D::new(physics::vehicle::basis_from_quat(pose.rot), Vec3::new(pose.pos[0], pose.pos[1], pose.pos[2])),
            velocity: Vec3::new(v[0], v[1], v[2]),
            half_length: self.run_car_half_length(&pose.car),
            nitrous_delivering: false,
            wheelspin_excess: None,
        })
    }
}

fn pace_at(line: &[[f32; 2]], pace: &[f64], pos: [f32; 2], forward: [f32; 2]) -> Option<f64> {
    let n = line.len().min(pace.len());
    if n < 2 {
        return None;
    }
    let mut facing = (f64::INFINITY, 0.0);
    let mut any = (f64::INFINITY, 0.0);
    for i in 0..n - 1 {
        let (a, b) = (line[i], line[i + 1]);
        let (ux, uz) = (b[0] - a[0], b[1] - a[1]);
        let den = ux * ux + uz * uz;
        let f = if den > 1e-9 { (((pos[0] - a[0]) * ux + (pos[1] - a[1]) * uz) / den).clamp(0.0, 1.0) } else { 0.0 };
        let d = ((pos[0] - a[0] - ux * f).powi(2) + (pos[1] - a[1] - uz * f).powi(2)) as f64;
        let p = pace[i] + (pace[i + 1] - pace[i]) * f as f64;
        if d < any.0 {
            any = (d, p);
        }
        if d < facing.0 && ux * forward[0] + uz * forward[1] > 0.0 {
            facing = (d, p);
        }
    }
    let best = if facing.0.is_finite() { facing } else { any };
    best.0.is_finite().then_some(best.1)
}

fn clock(s: f64) -> String {
    let s = s.ceil() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::pace_at;

    fn hairpin() -> (Vec<[f32; 2]>, Vec<f64>) {
        let out = (0..=10).map(|i| [i as f32 * 10.0, 0.0]);
        let back = (0..=10).rev().map(|i| [i as f32 * 10.0, 3.0]);
        let line: Vec<[f32; 2]> = out.chain(back).collect();
        let pace = (0..line.len()).map(|i| i as f64).collect();
        (line, pace)
    }

    #[test]
    fn a_hairpin_is_read_on_the_leg_the_car_is_facing_along() {
        let (line, pace) = hairpin();
        assert_eq!(pace_at(&line, &pace, [50.0, 1.2], [-1.0, 0.0]), Some(16.0));
        assert_eq!(pace_at(&line, &pace, [50.0, 1.2], [1.0, 0.0]), Some(5.0));
    }

    #[test]
    fn with_no_leg_ahead_of_the_car_the_nearest_point_is_used() {
        let line: Vec<[f32; 2]> = (0..=10).map(|i| [i as f32 * 10.0, 0.0]).collect();
        let pace: Vec<f64> = (0..line.len()).map(|i| i as f64).collect();
        assert_eq!(pace_at(&line, &pace, [50.0, 1.2], [0.0, 1.0]), Some(5.0));
    }
}
