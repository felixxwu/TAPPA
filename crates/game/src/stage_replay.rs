//! The stage replay shown before the stage results: the stage just driven, played back on a loop under a director.

use crate::tick::TickInput;
use crate::trees::Felled;
use crate::world_systems::run::lobby::Pose;
use crate::Game;
use engine_sim::drivetrain::Drivetrain;
use gdcompat::{Basis, Transform3D, Vec3};

use physics::damage::Damage;
use physics::vehicle::WheelState;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub body: [f32; 13],
    pub vehicle: (Transform3D, Vec3, Vec3),
    pub input: TickInput,
    pub direct_steering: bool,
    pub steer_assist: bool,
    pub clock: f64,
}

#[derive(Clone, Debug)]
pub struct Other {
    pub pose: Pose,
    pub rolling: f32,
}

#[derive(Clone, Debug)]
pub struct CarState {
    body: [f32; 13],
    vehicle: (Transform3D, Vec3, Vec3),
    wheels: Vec<WheelState>,
    drivetrain: Drivetrain,
    damage: Damage,
    steering: f64,
    steer_request: f64,
    hold: (Vec3, bool, f64),
    suppress_impact_frames: i64,
    approach_velocity: Vec3,
    brake_lamp: f64,
    wind_odometer: f64,
}

impl CarState {
    pub fn of(game: &Game) -> CarState {
        let c = &game.car;
        CarState { body: game.world.world.body_state(c.id), vehicle: vehicle_of(game), wheels: c.vehicle.wheels.clone(), drivetrain: c.drivetrain.clone(), damage: c.damage.clone(), steering: c.steering, steer_request: c.steer_request, hold: (c.hold_anchor, c.hold_anchor_set, c.hold_anchor_yaw), suppress_impact_frames: c.suppress_impact_frames, approach_velocity: c.approach_velocity, brake_lamp: c.brake_lamp, wind_odometer: c.wind_odometer }
    }

    pub fn put(&self, game: &mut Game) {
        set_body(game, &self.body, &self.vehicle);
        let c = &mut game.car;
        c.vehicle.wheels = self.wheels.clone();
        let live = &c.drivetrain.engine;
        let unread_cues = (live.bov_event, live.nitrous_event);
        c.drivetrain = self.drivetrain.clone();
        let e = &mut c.drivetrain.engine;
        (e.bov_event, e.nitrous_event) = unread_cues;
        c.damage = self.damage.clone();
        c.steering = self.steering;
        c.steer_request = self.steer_request;
        (c.hold_anchor, c.hold_anchor_set, c.hold_anchor_yaw) = self.hold;
        c.suppress_impact_frames = self.suppress_impact_frames;
        c.approach_velocity = self.approach_velocity;
        c.brake_lamp = self.brake_lamp;
        c.wind_odometer = self.wind_odometer;
    }
}

fn vehicle_of(game: &Game) -> (Transform3D, Vec3, Vec3) {
    let v = &game.car.vehicle;
    (v.transform, v.linear_velocity, v.angular_velocity)
}

fn set_body(game: &mut Game, s: &[f32; 13], vehicle: &(Transform3D, Vec3, Vec3)) {
    let id = game.car.id;
    game.world.world.set_body_state(id, [s[0], s[1], s[2]], [s[3], s[4], s[5], s[6]], [s[7], s[8], s[9]], [s[10], s[11], s[12]]);
    let v = &mut game.car.vehicle;
    (v.transform, v.linear_velocity, v.angular_velocity) = *vehicle;
}

pub const KEY_EVERY: usize = 30;

#[derive(Clone, Debug, Default)]
pub struct Tape {
    pub keys: Vec<CarState>,
    pub frames: Vec<Frame>,
    others: Vec<Vec<Other>>,
    fells: Vec<(usize, Fell)>,
}

#[derive(Clone, Copy, Debug)]
pub struct Fell {
    pub id: u32,
    pub standing: Transform3D,
    pub dir: Vec3,
    pub duration: f64,
}

pub struct Playback {
    pub tape: Tape,
    after: CarState,
    felled_after: Felled,
    pub at: usize,
    pub camera: Director,
}

impl Game {
    pub(crate) fn record_stage_tick(&mut self, input: &TickInput) {
        if !self.run_driving() {
            return;
        }
        if self.systems.attempt.tape.frames.len() % KEY_EVERY == 0 {
            let key = CarState::of(self);
            self.systems.attempt.tape.keys.push(key);
        }
        let body = self.world.world.body_state(self.car.id);
        let vehicle = vehicle_of(self);
        let clock = self.systems.run().map_or(0.0, |r| r.elapsed_s);
        let others = self.live_cars(self.systems.net_now);
        self.systems.attempt.tape.others.push(others);
        self.systems.attempt.tape.frames.push(Frame { body, vehicle, input: *input, direct_steering: self.car.direct_steering, steer_assist: self.car.steer_assist, clock });
    }

    pub fn other_cars(&self, now_s: f64) -> Vec<Other> {
        match self.systems.playback() {
            Some(p) => p.tape.others.get(p.at.saturating_sub(1)).cloned().unwrap_or_default(),
            None => self.live_cars(now_s),
        }
    }

    fn live_cars(&self, now_s: f64) -> Vec<Other> {
        let tracks = self.systems.remote().iter();
        tracks.filter_map(|(id, t)| t.at(now_s).zip(t.rolling_speed(now_s)).map(|(pose, rolling)| Other { pose: Pose { id: id.clone(), ..pose }, rolling })).collect()
    }

    pub(crate) fn replay_clock(&self) -> Option<f64> {
        self.systems.playback().and_then(|p| p.tape.frames.get(p.at.saturating_sub(1))).map(|f| f.clock)
    }

    pub(crate) fn record_stage_fell(&mut self, fell: Fell) {
        if !self.run_driving() {
            return;
        }
        let tape = &mut self.systems.attempt.tape;
        tape.fells.push((tape.frames.len().saturating_sub(1), fell));
    }

    pub fn start_stage_replay(&mut self) -> bool {
        if self.systems.run().is_none() {
            return false;
        }
        let tape = std::mem::take(&mut self.systems.attempt.tape);
        if tape.keys.is_empty() || tape.frames.is_empty() {
            return false;
        }
        let after = CarState::of(self);
        let camera = Director::new(&self.config, self.half_width as f64);
        self.systems.play_back(Playback { tape, after, felled_after: self.felled.clone(), at: 0, camera });
        self.restart_playback();
        true
    }

    pub fn stop_stage_replay(&mut self) {
        if let Some(p) = self.systems.take_playback() {
            p.after.put(self);
            self.felled.put_back(p.felled_after);
            self.audio.falls.clear();
            self.crowds_afresh();
            self.car_swaps += 1;
            self.car.felled_trees.clear();
            self.systems.knocked = 0;
        }
    }

    pub fn replaying(&self) -> bool {
        self.systems.playback().is_some()
    }

    fn restart_playback(&mut self) {
        let Some(p) = self.systems.playback_mut() else { return };
        p.at = 0;
        p.camera.cut();
        self.car_swaps += 1;
    }

    pub(crate) fn tick_playback(&mut self) {
        let Some(p) = self.systems.playback() else { return };
        if p.at >= p.tape.frames.len() {
            self.restart_playback();
        }
        let Some(p) = self.systems.playback() else { return };
        let frame = p.tape.frames[p.at];
        let at = p.at;
        let fells: Vec<Fell> = p.tape.fells.iter().filter(|(tick, _)| *tick == at).map(|(_, f)| *f).collect();
        if p.at % KEY_EVERY == 0 {
            if let Some(key) = p.tape.keys.get(p.at / KEY_EVERY).cloned() {
                key.put(self);
            }
        }
        let damage = self.car.damage.clone();
        set_body(self, &frame.body, &frame.vehicle);
        if at == 0 {
            self.felled.stand_all();
            self.audio.falls.clear();
            self.crowds_afresh();
        }
        self.car.steer_assist = frame.steer_assist;
        self.car.direct_steering = frame.direct_steering;
        self.car.tick(&mut self.world, &frame.input.car(), self.surface.as_deref(), None, self.bushes.as_mut());
        self.car.damage = damage;
        for f in &fells {
            self.felled.knock_down(f.id, f.standing, f.dir, f.duration);
        }
        if let Some(f) = crate::audio::largest(&fells) {
            self.hear_tree(f);
        }
        self.hear_car(&frame.input);
        let car = self.car.vehicle.transform;
        let streamer = self.streamer.as_ref();
        let ground = |x: f64, z: f64| streamer.map(|s| s.terrain.bake.height(x, z));
        if let Some(p) = self.systems.playback_mut() {
            p.camera.step(&car, &ground, 1.0 / 60.0);
            p.at += 1;
        }
    }

    pub fn replay_view(&self) -> Option<crate::camera::View> {
        self.systems.playback().map(|p| p.camera.view())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    Orbit,
    Flyby,
    Wheel,
    HighWide,
    Roadside,
}

const SHOTS: [Shot; 5] = [Shot::Orbit, Shot::Flyby, Shot::Wheel, Shot::HighWide, Shot::Roadside];
pub const SHOT_DWELL_S: f64 = 4.0;
const ORBIT_RADIUS_M: f64 = 9.0;
const ORBIT_RATE: f64 = 0.4;
const ROADSIDE_AHEAD_M: f64 = 35.0;
const ROADSIDE_HEIGHT_M: f64 = 1.6;
const ROADSIDE_REPLANT_PAST_M: f64 = 40.0;
const ROADSIDE_PLANTS: u32 = 3;
const CLEARANCE_M: f64 = 0.4;

#[derive(Clone, Debug)]
struct Lens {
    base: f64,
    size: f64,
    fraction: f64,
    min: f64,
    max: f64,
    smoothing: f64,
}

#[derive(Clone, Debug)]
pub struct Director {
    lens: Lens,
    wheel_lateral: f64,
    pub shot: Shot,
    age: f64,
    orbit: f64,
    travel: Vec3,
    prev: Option<Vec3>,
    plant: Option<Vec3>,
    plants: u32,
    side: f64,
    snap: bool,
    pub transform: Transform3D,
    pub fov: f64,
}

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x as f32, y as f32, z as f32)
}

pub(crate) fn looking_at(from: Vec3, to: Vec3) -> Transform3D {
    let dir = to - from;
    if dir.length() < 0.01 {
        return Transform3D::new(Basis::IDENTITY, from);
    }
    let z = -dir.normalized();
    let x = Vec3::new(0.0, 1.0, 0.0).cross(z);
    let x = if x.length() < 1e-4 { Vec3::new(1.0, 0.0, 0.0) } else { x.normalized() };
    Transform3D::new(Basis::from_columns(x, z.cross(x), z), from)
}

impl Director {
    pub fn new(cfg: &config::Config, half_width: f64) -> Director {
        let lens = Lens {
            base: cfg.f64("replay_fov"),
            size: cfg.f64("replay_frame_subject_size"),
            fraction: cfg.f64("replay_frame_screen_fraction").max(0.001),
            min: cfg.f64("replay_frame_fov_min"),
            max: cfg.f64("replay_frame_fov_max"),
            smoothing: cfg.f64("replay_fov_smoothing"),
        };
        let fov = lens.base;
        Director { lens, wheel_lateral: half_width + cfg.f64("replay_wheel_cam_clearance_m"), shot: Shot::Orbit, age: 0.0, orbit: 0.0, travel: Vec3::ZERO, prev: None, plant: None, plants: 0, side: 1.0, snap: true, transform: Transform3D::IDENTITY, fov }
    }

    pub fn cut(&mut self) {
        self.shot = SHOTS[0];
        self.age = 0.0;
        self.prev = None;
        self.travel = Vec3::ZERO;
        self.reset_roadside();
        self.snap = true;
    }

    pub fn view(&self) -> crate::camera::View {
        crate::camera::View { transform: self.transform, fov: self.fov as f32 }
    }

    fn advance(&mut self) {
        self.age = 0.0;
        let i = SHOTS.iter().position(|s| *s == self.shot).unwrap_or(0);
        self.shot = SHOTS[(i + 1) % SHOTS.len()];
        self.snap = true;
        self.reset_roadside();
    }

    fn reset_roadside(&mut self) {
        self.plant = None;
        self.plants = 0;
        self.side = 1.0;
    }

    fn update_travel(&mut self, car: &Transform3D) {
        let c = car.origin;
        if let Some(prev) = self.prev {
            let step = c - prev;
            if step.length() > 1e-4 {
                let dir = step.normalized();
                self.travel = if self.travel == Vec3::ZERO { dir } else { self.travel.lerp(dir, 0.15).normalized() };
            }
        }
        self.prev = Some(c);
        if self.travel == Vec3::ZERO {
            let facing = -car.basis.column(2);
            self.travel = if facing.length() < 1e-4 { Vec3::new(0.0, 0.0, -1.0) } else { facing.normalized() };
        }
    }

    fn plant_at(&mut self, c: Vec3, ground: &dyn Fn(f64, f64) -> Option<f64>) {
        let spot = c + self.travel * ROADSIDE_AHEAD_M as f32;
        let floor = ground(spot.x as f64, spot.z as f64).map_or(c.y as f64, |h| h.max(c.y as f64));
        self.plant = Some(v(spot.x as f64, floor + ROADSIDE_HEIGHT_M, spot.z as f64));
        self.snap = true;
    }

    pub fn step(&mut self, car: &Transform3D, ground: &dyn Fn(f64, f64) -> Option<f64>, dt: f64) {
        self.update_travel(car);
        self.age += dt;
        if self.shot != Shot::Roadside && self.age >= SHOT_DWELL_S {
            self.advance();
        }
        self.orbit += dt * ORBIT_RATE;
        let c = car.origin;
        let mut look = c;
        let pos = match self.shot {
            Shot::Orbit => c + v(self.orbit.cos(), 0.35, self.orbit.sin()) * ORBIT_RADIUS_M as f32,
            Shot::Flyby => c + v(6.0, 2.0, 6.0),
            Shot::Wheel => {
                let b = car.basis;
                let (fwd, right, up) = ((-b.column(2)).normalized(), b.column(0).normalized(), b.column(1).normalized());
                look = c + fwd * 14.0 + right * 0.5;
                c + fwd * 0.2 + right * self.wheel_lateral as f32 + up * 0.2
            }
            Shot::HighWide => c + v(0.0, 14.0, 16.0),
            Shot::Roadside => {
                if self.plant.is_none() {
                    self.plant_at(c, ground);
                }
                let along = (c - self.plant.unwrap_or(c)).dot(self.travel) as f64;
                if along > ROADSIDE_REPLANT_PAST_M {
                    self.plants += 1;
                    if self.plants >= ROADSIDE_PLANTS {
                        self.advance();
                        return self.step(car, ground, 0.0);
                    }
                    self.side = -self.side;
                    self.plant_at(c, ground);
                }
                self.plant.unwrap_or(c)
            }
        };
        let pos = match (self.shot, ground(pos.x as f64, pos.z as f64)) {
            (Shot::Wheel, _) | (_, None) => pos,
            (_, Some(h)) => v(pos.x as f64, (pos.y as f64).max(h + CLEARANCE_M), pos.z as f64),
        };
        self.transform = looking_at(pos, look);
        self.update_fov(((pos - c).length()) as f64, dt);
    }

    pub fn target_fov(&self, distance: f64) -> f64 {
        if !matches!(self.shot, Shot::Roadside | Shot::HighWide) {
            return self.lens.base;
        }
        let half_tan = self.lens.size / (2.0 * distance.max(0.01) * self.lens.fraction);
        (2.0 * half_tan.atan()).to_degrees().clamp(self.lens.min, self.lens.max)
    }

    fn update_fov(&mut self, distance: f64, dt: f64) {
        let target = self.target_fov(distance);
        if self.snap || self.lens.smoothing <= 0.0 {
            self.snap = false;
            self.fov = target;
        } else {
            self.fov += (target - self.fov) * (1.0 - (-self.lens.smoothing * dt).exp());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{sounds, Audio};
    use physics::car::Car;
    use physics::testing::{baseline_car, synthetic_setup};
    use physics::world::GameWorld;
    use physics::Shape;
    use synth::mix::Command;

    fn replay_of(frames: usize, felled_at_the_start: Option<Fell>) -> Game {
        let mut gw = GameWorld::new();
        gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let setup = synthetic_setup(&baseline_car(), &physics::testing::template());
        let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut g = Game::new(gw, car);
        g.audio = Audio::new(&g.config, 0, false, false);
        let key = CarState::of(&g);
        g.systems.attempt.tape.keys.push(key);
        let body = g.world.world.body_state(g.car.id);
        let vehicle = vehicle_of(&g);
        let frame = Frame { body, vehicle, input: TickInput::default(), direct_steering: false, steer_assist: false, clock: 0.0 };
        g.systems.attempt.tape.frames = vec![frame; frames];
        g.systems.attempt.tape.fells.extend(felled_at_the_start.map(|f| (0, f)));
        g.systems.start_run(crate::world_systems::run::Run::new("car", "rival", 1.0, 1, crate::world_systems::run::Params::from_config(&g.config)));
        assert!(g.start_stage_replay());
        g
    }

    fn fell() -> Fell {
        Fell { id: 1, standing: Transform3D::IDENTITY, dir: Vec3::new(1.0, 0.0, 0.0), duration: 1.0 }
    }

    #[test]
    fn a_tree_felled_in_the_replay_cracks_and_thuds_as_the_drawn_tree_reaches_the_ground() {
        let mut g = replay_of(200, Some(fell()));
        let ids = ["tree_crack", "tree_land"];
        let mut heard = Vec::new();
        let mut drawn_flat = None;
        for tick in 0..120 {
            g.tick(&TickInput::default());
            if g.felled.pose(1).is_some_and(|t| t.basis.column(1).y <= 0.0) {
                drawn_flat.get_or_insert(tick);
            }
            g.update_engine_audio(None);
            for c in g.audio.take_commands() {
                let Command::Shot(shot) = c else { continue };
                heard.extend(ids.iter().filter(|id| sounds::shot(id).is_some_and(|s| s.parts == shot.parts)).map(|id| (*id, tick)));
            }
        }
        assert_eq!(heard.iter().map(|h| h.0).collect::<Vec<_>>(), ids, "{heard:?}");
        assert_eq!(heard[0].1, 0);
        let drawn_flat: i32 = drawn_flat.expect("the tree goes down");
        assert!(heard[1].1.abs_diff(drawn_flat) <= 1, "{heard:?} {drawn_flat}");
    }

    #[test]
    fn a_tree_still_falling_when_the_replay_closes_never_lands() {
        let mut g = replay_of(1, None);
        g.tick_playback();
        g.hear_tree(&fell());
        g.stop_stage_replay();
        assert!(g.audio.falls.step(10.0, &g.config).is_empty());
    }
}
