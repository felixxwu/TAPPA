//! The stage replay shown before the stage results: the stage just driven, played back on a loop under a director
//! camera until the player presses Continue (`features/stage-replay.md`).
//!
//! Recording keeps, per tick, the body's pose and velocities before the physics step and the input the car was given.
//! Playback sets that pose each tick, then runs the real car tick with that input (the benchmark's pose feed), so the
//! engine note, gear changes, suspension, wheel spin, dust, exhaust flames and smoke all come out of the live simulation.
//! Each loop starts from the car as it stood at the green light; after the replay the car is put back as it finished.

use crate::tick::TickInput;
use crate::Game;
use engine_sim::drivetrain::Drivetrain;
use gdcompat::{Basis, Transform3D, Vec3};

use physics::damage::Damage;
use physics::vehicle::WheelState;

/// One recorded tick: the body's state (position, rotation xyzw, linear and angular velocity) and the car's input.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub body: [f32; 13],
    /// The car's own pose and velocities, which can differ from the body's (`Vehicle::transform` and its velocities).
    pub vehicle: (Transform3D, Vec3, Vec3),
    pub input: TickInput,
    /// Whether a racing wheel was steering the car directly, with none of the steering assists: the same input steers differently otherwise.
    pub direct_steering: bool,
}

/// Everything about the car a replay changes, so it can be put back.
#[derive(Clone, Debug)]
pub struct CarState {
    body: [f32; 13],
    vehicle: (Transform3D, Vec3, Vec3),
    wheels: Vec<WheelState>,
    drivetrain: Drivetrain,
    damage: Damage,
    steering: f64,
    hold: (Vec3, bool, f64),
    suppress_impact_frames: i64,
    approach_velocity: Vec3,
    wheel_roll: Vec<f32>,
    brake_lamp: f64,
    wind_odometer: f64,
}

impl CarState {
    pub fn of(game: &Game) -> CarState {
        let c = &game.car;
        CarState { body: game.world.world.body_state(c.id), vehicle: vehicle_of(game), wheels: c.vehicle.wheels.clone(), drivetrain: c.drivetrain.clone(), damage: c.damage.clone(), steering: c.steering, hold: (c.hold_anchor, c.hold_anchor_set, c.hold_anchor_yaw), suppress_impact_frames: c.suppress_impact_frames, approach_velocity: c.approach_velocity, wheel_roll: c.wheel_roll.clone(), brake_lamp: c.brake_lamp, wind_odometer: c.wind_odometer }
    }

    pub fn put(&self, game: &mut Game) {
        set_body(game, &self.body, &self.vehicle);
        let c = &mut game.car;
        c.vehicle.wheels = self.wheels.clone();
        c.drivetrain = self.drivetrain.clone();
        c.damage = self.damage.clone();
        c.steering = self.steering;
        (c.hold_anchor, c.hold_anchor_set, c.hold_anchor_yaw) = self.hold;
        c.suppress_impact_frames = self.suppress_impact_frames;
        c.approach_velocity = self.approach_velocity;
        c.wheel_roll = self.wheel_roll.clone();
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
    // Not `Vehicle::sync`: that re-casts the suspension and would step the springs a second time in the tick.
    let v = &mut game.car.vehicle;
    (v.transform, v.linear_velocity, v.angular_velocity) = *vehicle;
}

/// Ticks between full car keyframes. The physics engine keeps state of its own that can't be copied (contact caches),
/// so a replayed tick can differ a hair from the driven one; snapping to a keyframe this often keeps the engine and wheels
/// in step with the drive (a gear change lands within this many ticks of where it was).
pub const KEY_EVERY: usize = 30;

/// A stage being recorded: each tick since the green light, and the whole car every `KEY_EVERY` ticks from the first.
#[derive(Clone, Debug, Default)]
pub struct Tape {
    pub keys: Vec<CarState>,
    pub frames: Vec<Frame>,
}

/// A replay on screen.
pub struct Playback {
    pub tape: Tape,
    /// The car as it finished, put back when the replay ends.
    after: CarState,
    pub at: usize,
    pub camera: Director,
}

impl Game {
    /// Records this tick of a stage being driven; call before the car's tick with the input it is given.
    pub(crate) fn record_stage_tick(&mut self, input: &TickInput) {
        if !self.run_driving() {
            return;
        }
        if self.systems.tape.frames.len() % KEY_EVERY == 0 {
            let key = CarState::of(self);
            self.systems.tape.keys.push(key);
        }
        let body = self.world.world.body_state(self.car.id);
        let vehicle = vehicle_of(self);
        self.systems.tape.frames.push(Frame { body, vehicle, input: *input, direct_steering: self.car.direct_steering });
    }

    /// Starts playing the recorded stage, if there is one; false when there is nothing to show.
    pub fn start_stage_replay(&mut self) -> bool {
        let tape = std::mem::take(&mut self.systems.tape);
        if tape.keys.is_empty() || tape.frames.is_empty() {
            return false;
        }
        let after = CarState::of(self);
        let camera = Director::new(&self.config, self.half_width as f64);
        self.systems.playback = Some(Playback { tape, after, at: 0, camera });
        self.restart_playback();
        true
    }

    /// Ends the replay and puts the car back as it finished the stage.
    pub fn stop_stage_replay(&mut self) {
        if let Some(p) = self.systems.playback.take() {
            p.after.put(self);
            self.car_swaps += 1;
            self.car.felled_trees.clear();
            self.systems.knocked = 0;
        }
    }

    pub fn replaying(&self) -> bool {
        self.systems.playback.is_some()
    }

    fn restart_playback(&mut self) {
        let Some(p) = self.systems.playback.as_mut() else { return };
        p.at = 0;
        p.camera.cut();
        // The car jumps back to the start line: the renderer starts its dust and tyre marks afresh rather than streaking.
        self.car_swaps += 1;
    }

    /// One tick of the replay in place of the driven tick: the recorded pose, then the car's own tick on the recorded input.
    pub(crate) fn tick_playback(&mut self) {
        let Some(p) = self.systems.playback.as_ref() else { return };
        if p.at >= p.tape.frames.len() {
            self.restart_playback();
        }
        let Some(p) = self.systems.playback.as_ref() else { return };
        let frame = p.tape.frames[p.at];
        // The car takes no damage in the replay: it stays as it was at the green light.
        let damage = p.tape.keys[0].damage.clone();
        if p.at % KEY_EVERY == 0 {
            if let Some(key) = p.tape.keys.get(p.at / KEY_EVERY).cloned() {
                key.put(self);
            }
        }
        set_body(self, &frame.body, &frame.vehicle);
        self.car.steer_assist = crate::tick::steer_assist_on(self);
        self.car.direct_steering = frame.direct_steering;
        self.car.tick(&mut self.world, &frame.input.car(), self.surface.as_deref(), self.trees.as_mut(), self.bushes.as_mut());
        // The replayed car is a ghost of the run: it takes no further damage and fells nothing.
        self.car.damage = damage;
        self.car.felled_trees.clear();
        let car = self.car.vehicle.transform;
        let streamer = self.streamer.as_ref();
        let ground = |x: f64, z: f64| streamer.map(|s| s.terrain.bake.height(x, z));
        if let Some(p) = self.systems.playback.as_mut() {
            p.camera.step(&car, &ground, 1.0 / 60.0);
            p.at += 1;
        }
    }

    /// The replay camera's view, while a replay is on.
    pub fn replay_view(&self) -> Option<crate::camera::View> {
        self.systems.playback.as_ref().map(|p| p.camera.view())
    }
}

/// The shots the replay cuts between, in turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    /// Circles the car.
    Orbit,
    /// A fixed offset off to one side and above.
    Flyby,
    /// Low at the front wheel, looking down the road.
    Wheel,
    /// High and pulled back: the helicopter.
    HighWide,
    /// Planted on the verge up the road, holding still while the car passes.
    Roadside,
}

const SHOTS: [Shot; 5] = [Shot::Orbit, Shot::Flyby, Shot::Wheel, Shot::HighWide, Shot::Roadside];
/// Seconds each tracking shot holds; the roadside shot cuts when the car has passed instead.
pub const SHOT_DWELL_S: f64 = 4.0;
const ORBIT_RADIUS_M: f64 = 9.0;
const ORBIT_RATE: f64 = 0.4;
const ROADSIDE_AHEAD_M: f64 = 35.0;
const ROADSIDE_HEIGHT_M: f64 = 1.6;
const ROADSIDE_REPLANT_PAST_M: f64 = 40.0;
const ROADSIDE_PLANTS: u32 = 3;
/// The least height a camera keeps over the ground under it.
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

/// The replay's camera director, ported from `replay_camera.gd`: the same five shots, the same dwell and roadside rules,
/// and the constant-subject-size zoom on the roadside and helicopter shots.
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

    /// Back to the first shot, as at the start of a loop.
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
        // On a bank above the road the camera stands on top; in a dip it is lifted to the road's height so it can see.
        let floor = ground(spot.x as f64, spot.z as f64).map_or(c.y as f64, |h| h.max(c.y as f64));
        self.plant = Some(v(spot.x as f64, floor + ROADSIDE_HEIGHT_M, spot.z as f64));
        self.snap = true;
    }

    /// One step of `dt` seconds following the car at `car`; `ground` gives the terrain height under a point.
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
        // Never under the ground (the wheel camera rides with the car, so it is left alone).
        let pos = match (self.shot, ground(pos.x as f64, pos.z as f64)) {
            (Shot::Wheel, _) | (_, None) => pos,
            (_, Some(h)) => v(pos.x as f64, (pos.y as f64).max(h + CLEARANCE_M), pos.z as f64),
        };
        self.transform = looking_at(pos, look);
        self.update_fov(((pos - c).length()) as f64, dt);
    }

    /// The lens for this shot at `distance` from the car: the base lens for tracking shots, the framing zoom for the others.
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
