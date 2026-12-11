//! `Game::tick`: the call list of one physics tick, in the order the Godot nodes ran (Phase 1.1 audit).

use crate::camera::{LookInput, Mode, Target, View};
use crate::trace::{self, ActHost, CarTrace};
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
    ///
    /// The call list is `tools/parity/tick_order.gd`'s: the replay node (priority -100), then every node
    /// of `level_view.tscn` with a `_physics_process`, all at priority 0, in tree order. Each stub names its node.
    pub fn tick(&mut self, input: &TickInput) {
        if self.paused {
            return;
        }
        let tick = self.tick_no;
        self.trace_tick(tick);
        self.run_script(tick);
        self.feed_pose(tick as usize);
        self.node_level_view();
        self.step_flyover();
        self.stream_world();
        self.felled.step(1.0 / 60.0);
        self.node_bush_fields();
        self.node_spectators();
        if self.replaying() {
            self.tick_playback();
            self.node_level_weather();
            self.tick_no += 1;
            return;
        }
        self.node_car(input);
        self.node_wheel_force_debug();
        if !self.spectate_tick() {
            self.node_chase_camera();
        }
        self.node_wheel_particles();
        self.node_dust_puffs();
        self.node_engine_smoke();
        self.node_tire_marks();
        self.node_exhaust_flames();
        self.node_car_lamps();
        self.node_car_shadow();
        self.node_level_weather();
        self.node_road_recovery(input);
        self.tick_run();
        self.lobby_tick();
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

    /// `level_replay.gd` `_events_tick`: the state as the previous tick left it, diffed and tagged with this tick; tick 0 only sets the baseline.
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
        self.trace_state.beeps = self.audio.take_beeps();
        let now = trace::read(&self.profile, &self.trace_state);
        if let Some(prev) = &self.prev {
            self.events.extend(trace::diff(prev, &now, tick));
        }
        self.prev = Some(now);
    }

    /// `GameTrace.act` for every scripted step due this tick, after the event diff.
    fn run_script(&mut self, tick: i64) {
        while let Some(step) = self.script.get(self.script_step).cloned() {
            let at = step["tick"].as_i64().unwrap_or(0);
            if at > tick {
                break;
            }
            if at == tick {
                if let Err(e) = trace::act(self, &step) {
                    panic!("{e}");
                }
            }
            self.script_step += 1;
        }
    }

    /// `level_view.gd`: snow grip.
    fn node_level_view(&mut self) {
        if self.level.is_some() {
            self.tick_level_view();
        }
    }

    /// `bush_field.gd` (one per cover tile): runs inside `Car::tick` here.
    fn node_bush_fields(&mut self) {}

    /// `level_spectators.gd` and its groups: refresh by distance, steer, knock and ragdoll. Runs before the car, so it sees last tick's pose.
    fn node_spectators(&mut self) {
        let (Some(s), Some(streamer)) = (self.spectators.as_mut(), self.streamer.as_ref()) else { return };
        let pose = crate::spectators::CarPose::of(&self.car);
        let knocks = s.tick(1.0 / 60.0, &pose, &self.config, &streamer.terrain.bake, &mut self.world);
        self.systems.knocked += knocks;
        let strength = self.config.f64("spectator_drag_strength");
        for _ in 0..knocks {
            physics::bushes::soft_drag(&self.car, &mut self.world, strength);
        }
    }

    /// `car.gd` (the VehicleBody3D): its `_physics_process`, the bush step, the physics step, `after_step`.
    fn node_car(&mut self, input: &TickInput) {
        let idle = TickInput::default();
        let revving = TickInput::pack(&[input.strength(0), 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
        // On the line the handbrake is held, which declutches, so the throttle only revs the engine.
        // Past the finish line, and behind any menu, the driver stands on the brakes and the handbrake (just the
        // handbrake once stopped, so the brake pedal doesn't select reverse).
        let moving = self.car.vehicle.linear_velocity.length() > 1.0;
        let stopping = TickInput::pack(&[0.0, if moving { 1.0 } else { 0.0 }, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
        let parked = self.run_finishing() || self.menu_up;
        let input = if self.driverless() { &idle } else if parked { &stopping } else if self.run_held() { &revving } else { input };
        self.car.steer_assist = steer_assist_on(self);
        self.car.direct_steering = self.wheel_driving;
        self.record_stage_tick(input);
        // Past the finish line or behind a menu nothing the car meets damages it.
        let finished = parked.then(|| self.car.damage.clone());
        self.car.tick(&mut self.world, &input.car(), self.surface.as_deref(), self.trees.as_mut(), self.bushes.as_mut());
        if let Some(d) = finished {
            self.car.damage = d;
        }
        self.after_car();
    }

    /// `wheel_force_debug.gd`: the debug overlay; never ported.
    fn node_wheel_force_debug(&mut self) {}

    /// `chase_camera.gd`: follows the car after the physics step; the bonnet camera is not a node, it is read off the car by `view`.
    pub(crate) fn node_chase_camera(&mut self) {
        let (Some(chase), Some(cameras)) = (self.chase.as_mut(), self.cameras.as_ref()) else { return };
        let car = &self.car;
        let target = Target {
            transform: car.vehicle.transform,
            velocity: car.vehicle.linear_velocity,
            half_length: self.half_length,
            nitrous_delivering: car.drivetrain.engine.nitrous_delivering,
            wheelspin_excess: Some(car.drivetrain.drive_wheelspin_excess()),
        };
        chase.tick(&target, LookInput { stick: self.look_stick as f64, current: cameras.mode() == Mode::Chase }, 1.0 / 60.0);
    }

    /// Mouse motion of `dx` pixels swivels the chase camera; `may_look` is false when the pointer is not captured (web without a drag).
    pub fn look_mouse(&mut self, dx: f64, may_look: bool) {
        let current = self.cameras.as_ref().is_some_and(|c| c.mode() == Mode::Chase);
        if let Some(chase) = self.chase.as_mut() {
            chase.mouse_motion(dx, may_look && !self.menu_up, current);
        }
    }

    fn chase_current(&self) -> bool {
        self.cameras.as_ref().is_some_and(|c| c.mode() == Mode::Chase)
    }

    /// A finger went down; `on_controls` is true when it landed on something that drives the car, so it cannot look.
    pub fn look_touch_pressed(&mut self, id: u64, on_controls: bool) {
        let current = self.chase_current();
        if let Some(chase) = self.chase.as_mut() {
            chase.touch_pressed(id as i32, on_controls || self.menu_up, current);
        }
    }

    pub fn look_touch_released(&mut self, id: u64) {
        let current = self.chase_current();
        if let Some(chase) = self.chase.as_mut() {
            chase.touch_released(id as i32, current);
        }
    }

    /// A look finger moved `dx` pixels.
    pub fn look_touch_drag(&mut self, id: u64, dx: f64) {
        let current = self.chase_current();
        if let Some(chase) = self.chase.as_mut() {
            chase.touch_drag(id as i32, dx, current && !self.menu_up);
        }
    }

    /// A menu opens (`up`) or closes. Menus take the input; the world only freezes for a menu over a stage or free roam, where the player paused mid-drive.
    /// In a lobby it never freezes: the others are still driving.
    pub fn hold_for_menu(&mut self, up: bool) {
        self.menu_up = up;
        let on_stage = self.systems.run.is_some() && self.systems.run_screen == crate::world_systems::run::game::Screen::Stage;
        self.paused = up && (on_stage || self.systems.roam.is_some()) && self.systems.lobby.is_none();
    }

    /// The camera the player sees through, after this tick; `None` for a game made without cameras.
    pub fn view(&self) -> Option<View> {
        if let Some(v) = self.replay_view().or_else(|| self.spectate_view()).or_else(|| self.flyover_view()) {
            return Some(v);
        }
        let (chase, cameras) = (self.chase.as_ref()?, self.cameras.as_ref()?);
        Some(match cameras.mode() {
            Mode::Chase => View { transform: chase.transform, fov: chase.fov },
            Mode::Bonnet => {
                let row = config::Catalogue::by_id(&self.catalogue.cars, &crate::fitting::car_id(self));
                cameras.bonnet_view(&self.car.vehicle.transform, crate::camera::manager::per_car_offset(row))
            }
            Mode::Cockpit => cameras.cockpit_view(&self.car.vehicle.transform),
        })
    }

    /// Whether the player is looking from the driver's seat, so the renderer draws the cockpit and hides the body. Never
    /// during a stage replay, whose director camera films the whole car from outside.
    pub fn in_cockpit(&self) -> bool {
        !self.replaying() && self.cameras.as_ref().is_some_and(|c| c.mode() == Mode::Cockpit)
    }

    /// `wheel_particles.gd`. Not ported.
    fn node_wheel_particles(&mut self) {}

    /// `dust_puffs.gd` (tick side). Not ported; the renderer steps its own copy per frame.
    fn node_dust_puffs(&mut self) {}

    /// `engine_smoke.gd`. Not ported.
    fn node_engine_smoke(&mut self) {}

    /// `tire_marks.gd` (tick side). Not ported; the renderer steps its own copy per frame.
    fn node_tire_marks(&mut self) {}

    /// `exhaust_flames.gd`. Not ported.
    fn node_exhaust_flames(&mut self) {}

    /// `car_lamps.gd`. Not ported.
    fn node_car_lamps(&mut self) {}

    /// `car_shadow.gd`. Not ported.
    fn node_car_shadow(&mut self) {}

    /// `level_weather.gd`. Not ported.
    fn node_level_weather(&mut self) {
        if self.level.is_some() {
            self.tick_weather();
            self.sync_yard();
        }
    }

    /// `road_recovery.gd`. Not ported.
    fn node_road_recovery(&mut self, input: &TickInput) {
        if input.just_pressed(8) && !self.systems.wrecked {
            self.reset_to_road();
        }
        // A car left standing behind a menu is not put back on the road under the player's feet.
        if self.menu_up {
            return;
        }
        let locked = self.car.controls_locked || self.car.handbrake_locked;
        self.tick_road_recovery(input.0[0] > 0.5 && !locked);
    }
}

impl ActHost for Game {
    fn set_rally(&mut self, name: &str) {
        Game::set_rally(self, name);
    }

    fn set_money(&mut self, amount: i64) {
        self.profile.money = amount;
    }

    fn wreck(&mut self, hp: f64) {
        self.car.damage.apply_loss(hp);
    }
}

/// The profile setting that turns the steering assist off when false.
pub const STEER_ASSIST_KEY: &str = "steer_assist";

/// Whether steering chases a turn rate and catches slides (on unless switched off).
pub fn steer_assist_on(g: &Game) -> bool {
    g.profile.get_setting(STEER_ASSIST_KEY).and_then(serde_json::Value::as_bool).unwrap_or(true)
}
