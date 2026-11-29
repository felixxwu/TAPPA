//! `Game::tick`: the call list of one physics tick, in the order the Godot nodes ran (Phase 1.1 audit).

use crate::trace::{self, CarTrace};
use crate::Game;
use physics::car::CarInput;
use physics::vehicle::{arr, quat_from_basis};

/// The driver's input actions in `TickInput` order (`benchmark/tick_input.gd` `ACTIONS`).
pub const ACTIONS: [&str; 10] =
    ["accelerate", "brake_reverse", "steer_left", "steer_right", "handbrake", "shift_up", "shift_down", "nitrous", "reset_to_road", "pause"];

/// One tick of driver input: a strength per action, then a bitmask of the actions that went down this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TickInput(pub [f32; 11]);

impl TickInput {
    pub fn pack(strengths: &[f32; 10], just_pressed: &[usize]) -> TickInput {
        let mut row = [0.0; 11];
        row[..10].copy_from_slice(strengths);
        row[10] = just_pressed.iter().fold(0u32, |bits, &i| bits | 1 << i) as f32;
        TickInput(row)
    }

    pub fn strength(&self, action: usize) -> f32 {
        self.0[action]
    }

    pub fn just_pressed(&self, action: usize) -> bool {
        (self.0[10] as u32) >> action & 1 == 1
    }

    pub fn car(&self) -> CarInput {
        CarInput(self.0)
    }
}

impl Game {
    /// Advances the game one physics tick. A paused game does nothing; `present` and the UI still run.
    pub fn tick(&mut self, input: &TickInput) {
        if self.paused {
            return;
        }
        let tick = self.tick_no;
        // level_replay.gd _play_tick (priority -100): the recorded pose, written before the car moves
        self.feed_pose(tick as usize);
        // VehicleBody3D (Car.tick): _physics_process, bush step, the physics step, after_step
        self.car.tick(&mut self.world, &input.car(), self.surface.as_deref(), self.trees.as_mut(), self.bushes.as_mut());
        // streamer.apply_finished(): not ported yet (WP8)
        // game_trace.gd read / diff
        self.trace_tick(tick);
        self.tick_no += 1;
    }

    /// One tick of the loaded recording, driven by its own input row; false when it has ended.
    pub fn tick_replay(&mut self) -> bool {
        let at = self.tick_no as usize;
        let Some(rec) = self.replay.as_ref().filter(|r| at < r.len()) else { return false };
        let input = rec.inputs.get(at).copied().unwrap_or_default();
        self.tick(&input);
        true
    }

    fn feed_pose(&mut self, tick: usize) {
        if !self.pose_feed {
            return;
        }
        let Some(p) = self.replay.as_ref().and_then(|r| r.pose(tick)) else { return };
        let q = quat_from_basis(&p.basis());
        self.world.world.set_body_state(self.car.id, arr(p.origin()), q, p.linear, p.angular);
        self.car.vehicle.sync(&mut self.world);
    }

    fn trace_tick(&mut self, tick: i64) {
        let e = &self.car.drivetrain.engine;
        self.trace_state.car = Some(CarTrace {
            hp: self.car.damage.hp,
            engine_temp: self.car.damage.engine_temp,
            wrecked: self.car.damage.gave_up,
            bov: e.bov_event,
            nitrous: e.nitrous_event,
            emptied: e.nitrous_emptied,
            misfires: e.misfire_count,
            limiter_cuts: e.limiter_cut_count,
        });
        let now = trace::read(&self.trace_state);
        if let Some(prev) = &self.prev {
            self.events.extend(trace::diff(prev, &now, tick));
        }
        self.prev = Some(now);
    }
}
