//! `Game::tick`: the call list of one physics tick, in the fixed order replays depend on.

use crate::audio::noise::Noise;
use crate::camera::{Look, LookInput, Mode, View};
use crate::trace::{self, ActHost};
use crate::world_systems::run::game::roam::ROAM_MIN_HP;
use crate::Game;
use physics::car::CarInput;
use physics::vehicle::{arr, quat_from_basis};

pub const ACTIONS: [&str; 10] =
    ["accelerate", "brake_reverse", "steer_left", "steer_right", "handbrake", "shift_up", "shift_down", "nitrous", "reset_to_road", "clutch"];

pub const TICK_SHIFT_UP: usize = 5;
pub const TICK_SHIFT_DOWN: usize = 6;
pub const TICK_RESET: usize = 8;
pub const TICK_DT: f64 = 1.0 / 60.0;
const WRECK_VIEW_PULL_IN: f32 = 0.85;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TickInput(pub [f32; 11]);

impl TickInput {
    pub fn pack(strengths: &[f32; 10], just_pressed: &[usize]) -> TickInput {
        let mut row = [0.0; 11];
        row[..10].copy_from_slice(strengths);
        row[10] = just_pressed.iter().fold(0u32, |bits, &i| bits | 1 << i) as f32;
        TickInput(row)
    }

    pub fn with_nitrous_throttle(mut self, fitted: bool) -> TickInput {
        if fitted && self.strength(CarInput::NITROUS) > 0.0 {
            self.0[CarInput::ACCELERATE] = 1.0;
        }
        self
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
    pub fn tick(&mut self, input: &TickInput) {
        if self.paused {
            return;
        }
        let tick = self.tick_no;
        self.run_script(tick);
        self.feed_pose(tick as usize);
        self.step_snow();
        self.step_flyover();
        self.stream_world();
        self.felled.step(TICK_DT);
        self.step_spectators();
        if self.replaying() {
            self.tick_playback();
            self.step_weather();
            self.tick_no += 1;
            return;
        }
        self.step_car(input);
        if !self.spectate_tick() {
            self.step_chase_camera();
        }
        self.step_weather();
        self.step_road_recovery(input);
        self.tick_run();
        self.lobby_tick();
        self.hear_warnings();
        self.tick_no += 1;
    }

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

    fn step_snow(&mut self) {
        if self.level.is_some() {
            self.tick_snow();
        }
    }

    pub(crate) fn course_afresh(&mut self) {
        self.audio.falls.clear();
        self.felled.stand_all();
        if let Some(trees) = self.trees.as_mut() {
            trees.stand_all(&mut self.world);
        }
        self.crowds_afresh();
    }

    pub(crate) fn crowds_afresh(&mut self) {
        let (Some(s), Some(streamer)) = (self.spectators.as_mut(), self.streamer.as_ref()) else { return };
        let pose = crate::spectators::CarPose::of(&self.car, self.half_length, self.half_width);
        s.restart(&pose, &self.config, &streamer.terrain.bake, &mut self.world);
    }

    fn step_spectators(&mut self) {
        let car = self.shown_car();
        let pose = crate::spectators::CarPose::at(self.car.id, &car.body.transform, car.body.velocity, car.body.half_length, self.half_width);
        let (Some(s), Some(streamer)) = (self.spectators.as_mut(), self.streamer.as_ref()) else { return };
        s.set_weather(&self.systems.shown);
        let knocks = s.tick(TICK_DT, &pose, &self.config, &streamer.terrain.bake, &mut self.world);
        if car.watched {
            return;
        }
        self.systems.knocked += knocks;
        if knocks > 0 {
            self.audio.note(Noise { id: "knock_person", gain_db: 0.0, pan: 0.0, at: None });
        }
        let strength = self.config.f64("spectator_drag_strength");
        for _ in 0..knocks {
            physics::bushes::soft_drag(&self.car, &mut self.world, strength);
        }
    }

    fn step_car(&mut self, input: &TickInput) {
        let idle = TickInput::default();
        let revving = TickInput::pack(&[input.strength(0), 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
        let moving = self.car.vehicle.linear_velocity.length() > 1.0;
        let stopping = TickInput::pack(&[0.0, if moving { 1.0 } else { 0.0 }, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
        let parked = self.run_finishing() || self.menu_up;
        let rolling = self.launch_input();
        let driven = if self.driverless() { &idle } else if parked { &stopping } else if let Some(roll) = &rolling { roll } else if self.run_held() { &revving } else { input };
        self.car.steer_assist = steer_assist_on(self);
        self.car.drivetrain.engine.auto = rolling.is_some() || self.touch_driving || !manual_gearbox_on(self);
        self.car.direct_steering = self.wheel_driving;
        self.record_stage_tick(driven);
        self.car.damage.min_hp = if self.roaming() { ROAM_MIN_HP } else { 0.0 };
        let finished = parked.then(|| self.car.damage.clone());
        self.car.tick(&mut self.world, &driven.car(), self.surface.as_deref(), self.trees.as_mut(), self.bushes.as_mut());
        if let Some(d) = finished {
            self.car.damage = d;
        }
        self.after_car();
        self.hear_car(input);
    }

    pub(crate) fn step_chase_camera(&mut self) {
        let stick = self.free_look_stick();
        let target = self.own_car().body;
        let (Some(chase), Some(cameras)) = (self.chase.as_mut(), self.cameras.as_ref()) else { return };
        chase.follow(None);
        chase.tick(&target, LookInput { stick, current: cameras.mode() == Mode::Chase }, TICK_DT);
    }

    pub(crate) fn free_look_stick(&self) -> Option<f64> {
        self.look_stick.filter(|_| !self.menu_up).map(f64::from)
    }

    pub fn look_mouse(&mut self, dx: f64, may_look: bool) {
        let current = self.chase_current();
        if let Some(chase) = self.chase.as_mut() {
            chase.mouse_motion(dx, may_look && !self.menu_up, current);
        }
    }

    fn chase_current(&self) -> bool {
        self.spectate_pose().is_some() || self.cameras.as_ref().is_some_and(|c| c.mode() == Mode::Chase)
    }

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

    pub fn look_touch_drag(&mut self, id: u64, dx: f64) {
        let current = self.chase_current();
        if let Some(chase) = self.chase.as_mut() {
            chase.touch_drag(id as i32, dx, current && !self.menu_up);
        }
    }

    pub fn hold_for_menu(&mut self, up: bool) {
        self.menu_up = up;
        if up {
            if let Some(chase) = self.chase.as_mut() {
                chase.paused();
            }
        }
        let on_stage = self.systems.run().is_some() && self.systems.run_screen == crate::world_systems::run::game::Screen::Stage;
        self.paused = up && (on_stage || self.roaming()) && self.systems.lobby().is_none();
    }

    pub fn cycle_camera(&mut self, now_s: f64) {
        if self.menu_up || self.borrowed_view().is_some() {
            return;
        }
        if let Some(cameras) = self.cameras.as_mut() {
            let mode = cameras.cycle() as i64;
            self.profile.set_setting(crate::camera::manager::SETTING_KEY, mode.into(), now_s);
        }
    }

    fn borrowed_view(&self) -> Option<View> {
        self.intro_view().or_else(|| self.replay_view()).or_else(|| self.spectate_view()).or_else(|| self.flyover_view()).or_else(|| self.wreck_view())
    }

    fn wreck_view(&self) -> Option<View> {
        let attempt = &self.systems.attempt;
        let (since_s, chase) = (attempt.wreck_s?, self.chase.as_ref()?);
        let centre = self.car.vehicle.transform.origin;
        let orbit = crate::shell::orbit::Orbit::round_wreck(&self.config, centre, attempt.wreck_facing_rad);
        let transform = orbit.transform_moved(since_s, |p| {
            let eye = self.above_ground(p);
            let seen = self.seen_share(centre, eye);
            if seen < 1.0 { centre + (eye - centre) * (seen * WRECK_VIEW_PULL_IN) } else { eye }
        });
        Some(View { transform, fov: chase.fov })
    }

    fn above_ground(&self, mut p: gdcompat::Vec3) -> gdcompat::Vec3 {
        p.y = p.y.max((self.ground_height(p.x as f64, p.z as f64) + self.config.f64("wreck_orbit_clearance_m")) as f32);
        p
    }

    fn seen_share(&self, car: gdcompat::Vec3, eye: gdcompat::Vec3) -> f32 {
        self.world.world.cast_ray(physics::vehicle::arr(car), physics::vehicle::arr(eye), 1, Some(self.car.id)).map_or(1.0, |hit| hit.fraction)
    }

    pub(crate) fn clearest_wreck_angle(&self, facing_rad: f64) -> f64 {
        let centre = self.car.vehicle.transform.origin;
        let lasts_s = self.config.f64("wreck_page_delay_s");
        let mut best = (facing_rad, 0.0);
        for step in [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0, 4.0, -4.0, 5.0, -5.0, 6.0] {
            let from_rad = facing_rad + step * std::f64::consts::FRAC_PI_6;
            let orbit = crate::shell::orbit::Orbit::round_wreck(&self.config, centre, from_rad);
            let seen = (0..=4).map(|i| self.seen_share(centre, self.above_ground(orbit.transform(lasts_s * i as f64 / 4.0).origin))).fold(1.0, f32::min);
            if seen > best.1 {
                best = (from_rad, seen);
            }
        }
        best.0
    }

    pub fn view(&self) -> Option<View> {
        if let Some(v) = self.borrowed_view() {
            return Some(v);
        }
        let (chase, cameras) = (self.chase.as_ref()?, self.cameras.as_ref()?);
        Some(match cameras.mode() {
            Mode::Chase => View { transform: chase.transform, fov: chase.fov },
            Mode::Bonnet => {
                let row = config::Catalogue::by_id(&self.catalogue.cars, &crate::fitting::car_id(self));
                self.look_round(cameras.bonnet_view(&self.car.vehicle.transform, crate::camera::manager::per_car_offset(row)))
            }
            Mode::Cockpit => self.look_round(cameras.cockpit_view(&self.car.vehicle.transform)),
        })
    }

    fn look_round(&self, view: View) -> View {
        let (Some(yaw), Some(cameras)) = (self.free_look_stick(), self.cameras.as_ref()) else { return view };
        cameras.look_round(&self.car.vehicle.transform, view, Look { yaw: yaw as f32, half_width: self.half_width, half_length: self.half_length })
    }

    pub fn in_cockpit(&self) -> bool {
        self.borrowed_view().is_none() && self.cameras.as_ref().is_some_and(|c| c.mode() == Mode::Cockpit)
    }

    fn step_weather(&mut self) {
        if self.level.is_some() {
            self.tick_weather();
        }
    }

    fn step_road_recovery(&mut self, input: &TickInput) {
        if input.just_pressed(8) && !self.systems.wrecked() {
            self.reset_to_road();
        }
        if self.menu_up {
            return;
        }
        let locked = self.car.controls_locked || self.car.handbrake_locked || self.run_held();
        let burnout = input.0[1] > 0.0;
        let in_gear = self.car.drivetrain.engine.in_gear();
        self.tick_road_recovery(input.0[0] > 0.5 && in_gear && !burnout && !locked);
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

pub const STEER_ASSIST_KEY: &str = "steer_assist";

pub const MANUAL_GEARBOX_KEY: &str = "manual_gearbox";

pub fn manual_gearbox_on(g: &Game) -> bool {
    g.profile.get_setting(MANUAL_GEARBOX_KEY).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

pub fn steer_assist_on(g: &Game) -> bool {
    g.profile.get_setting(STEER_ASSIST_KEY).and_then(serde_json::Value::as_bool).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use crate::{Game, TickInput};
    use physics::car::Car;
    use physics::testing::{baseline_car, synthetic_setup};
    use physics::world::GameWorld;
    use physics::Shape;

    fn stuck_holding(pedals: [f32; 10], manual_gear: Option<i32>) -> f64 {
        let setup = synthetic_setup(&baseline_car(), &physics::testing::template());
        let mut gw = GameWorld::new();
        gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut game = Game::new(gw, car);
        for _ in 0..150 {
            game.tick(&TickInput::default());
        }
        if let Some(gear) = manual_gear {
            game.profile.set_setting(super::MANUAL_GEARBOX_KEY, serde_json::json!(true), 0.0);
            game.car.drivetrain.engine.gear = gear;
        }
        let held = TickInput::pack(&pedals, &[]);
        for _ in 0..30 {
            game.tick(&held);
        }
        game.systems.attempt.stuck_s
    }

    fn stuck_after(throttle: f32, brake: f32, handbrake: f32) -> f64 {
        stuck_holding([throttle, brake, 0.0, 0.0, handbrake, 0.0, 0.0, 0.0, 0.0, 0.0], None)
    }

    fn stuck_in_manual(gear: i32, clutch: f32) -> f64 {
        stuck_holding([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, clutch], Some(gear))
    }

    #[test]
    fn the_nitrous_button_alone_opens_the_throttle_only_when_nitrous_is_fitted() {
        let row = |gas: f32, nitrous: f32| TickInput::pack(&[gas, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, nitrous, 0.0, 0.0], &[8]);
        assert_eq!(row(0.0, 1.0).with_nitrous_throttle(true), row(1.0, 1.0));
        assert_eq!(row(0.3, 1.0).with_nitrous_throttle(true), row(1.0, 1.0));
        assert_eq!(row(0.0, 1.0).with_nitrous_throttle(false), row(0.0, 1.0));
        assert_eq!(row(0.3, 0.0).with_nitrous_throttle(true), row(0.3, 0.0));
    }

    #[test]
    fn throttle_held_at_a_standstill_counts_toward_the_road_reset_but_a_burnout_does_not() {
        assert!(stuck_after(1.0, 0.0, 1.0) > 0.0);
        assert_eq!(stuck_after(1.0, 1.0, 0.0), 0.0);
    }

    #[test]
    fn revving_out_of_gear_does_not_count_toward_the_road_reset() {
        assert!(stuck_in_manual(1, 0.0) > 0.0);
        assert_eq!(stuck_in_manual(0, 0.0), 0.0, "in neutral");
        assert_eq!(stuck_in_manual(1, 1.0), 0.0, "clutch pressed");
    }
}
