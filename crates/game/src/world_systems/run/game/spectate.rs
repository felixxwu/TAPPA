//! Watching another player's car once this player's stage is over.

use super::super::lobby::Pose;
use crate::camera::{LookInput, Target, View};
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
        let look = LookInput { stick: self.look_stick as f64, current: true };
        let Some(chase) = self.chase.as_mut() else { return false };
        let shake = std::mem::replace(&mut chase.params.shake_max, 0.0);
        chase.tick(&target, look, 1.0 / 60.0);
        chase.params.shake_max = shake;
        self.systems.net_now += 1.0 / 60.0;
        true
    }

    pub fn spectate_hud(&self) -> Option<(String, Option<String>)> {
        let (lobby, id) = (self.systems.lobby.as_ref()?, self.systems.spectate.as_ref()?);
        let label = format!("Spectating · Player {}", lobby.player_number(id));
        let wait = lobby.wait_left(self.lobby_now()).map(|s| format!("Waiting {}", clock(s)));
        Some((label, wait))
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
            half_length: self.half_length,
            nitrous_delivering: false,
            wheelspin_excess: None,
        })
    }
}

fn clock(s: f64) -> String {
    let s = s.ceil() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}
