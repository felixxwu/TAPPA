//! The frame loop: a fixed 60 Hz accumulator drives the simulation, then every frame presents. The replay benchmark runs it.

use crate::perf::Perf;
use crate::present;
use crate::viewer::{Options, World};
use config::{Catalogue, Config, Value};
use game::{Game, LevelFiles, Spawn};
use physics::vehicle::{arr, quat_from_basis};
use render::Gpu;

pub const TICK_S: f64 = 1.0 / 60.0;
pub const MAX_TICKS_PER_FRAME: u32 = 8;
const WARMUP_FRAMES: usize = 60;

/// Banks real time and pays it out in whole ticks; a backlog past the cap is dropped, not caught up.
#[derive(Default)]
pub struct Clock {
    acc: f64,
}

impl Clock {
    pub fn advance(&mut self, dt_s: f64) -> u32 {
        self.acc += dt_s;
        let due = (self.acc / TICK_S + 1e-9).floor() as u32;
        if due > MAX_TICKS_PER_FRAME {
            self.acc = 0.0;
            return MAX_TICKS_PER_FRAME;
        }
        self.acc = (self.acc - due as f64 * TICK_S).max(0.0);
        due
    }

    pub fn reset(&mut self) {
        self.acc = 0.0;
    }
}

/// What the loop needs from the simulation, so it can be tested without a physics world.
pub trait Sim {
    fn paused(&self) -> bool;
    /// One tick; false when there is nothing left to play.
    fn step(&mut self) -> bool;
    fn tick_no(&self) -> usize;
    fn game(&self) -> Option<&Game> {
        None
    }
}

impl Sim for Game {
    fn paused(&self) -> bool {
        self.paused
    }

    fn step(&mut self) -> bool {
        self.tick_replay()
    }

    fn tick_no(&self) -> usize {
        self.tick_no as usize
    }

    fn game(&self) -> Option<&Game> {
        Some(self)
    }
}

/// Stands in for the game when no car setup is available: it only counts ticks along the camera path.
#[derive(Default)]
pub struct PathSim {
    pub tick: usize,
}

impl Sim for PathSim {
    fn paused(&self) -> bool {
        false
    }

    fn step(&mut self) -> bool {
        self.tick += 1;
        true
    }

    fn tick_no(&self) -> usize {
        self.tick
    }
}

pub struct Frame {
    pub ticks: u32,
    pub ended: bool,
}

/// One frame: the due ticks (none while paused, and the backlog is forgotten), then `present` regardless.
pub fn run_frame<S: Sim>(clock: &mut Clock, dt_s: f64, sim: &mut S, present: &mut dyn FnMut(&S)) -> Frame {
    let mut frame = Frame { ticks: 0, ended: false };
    if sim.paused() {
        clock.reset();
    } else {
        for _ in 0..clock.advance(dt_s) {
            if !sim.step() {
                frame.ended = true;
                break;
            }
            frame.ticks += 1;
        }
    }
    present(sim);
    frame
}

/// Plays the recorded drive through `sim` and times every frame after 60 unsampled warm-up frames held at tick 0.
pub async fn replay<S: Sim>(gpu: &Gpu, world: &mut World, sim: &mut S, target: Option<(&render::present::Present, &wgpu::Surface<'_>)>, opts: &Options) -> Perf {
    let total = if opts.ticks == 0 { world.ticks() } else { opts.ticks.min(world.ticks()) };
    let mut perf = Perf::default();
    let mut clock = Clock::default();
    let mut t0 = platform::now_ms();
    let mut prev_start = t0;
    let mut prev_end = t0;
    let mut frame = 0usize;
    let mut warm = WARMUP_FRAMES;
    let mut best_draws = 0u64;
    loop {
        let start = platform::now_ms();
        let dt = if opts.fixed { TICK_S } else { (start - prev_start) / 1000.0 };
        prev_start = start;
        let t_s = sim.tick_no() as f64 / world.hz();
        let mut present_ms = 0.0;
        let mut draw_ms = 0.0;
        let stepped = if warm > 0 {
            let at = platform::now_ms();
            draw_ms = present::frame(gpu, world, sim.game(), target, sim.tick_no(), t_s as f32, &mut |_| {});
            present_ms = platform::now_ms() - at;
            Frame { ticks: 0, ended: false }
        } else {
            run_frame(&mut clock, dt, sim, &mut |s| {
                let at = platform::now_ms();
                draw_ms = present::frame(gpu, world, s.game(), target, s.tick_no(), t_s as f32, &mut |_| {});
                present_ms = platform::now_ms() - at;
            })
        };
        let busy = platform::now_ms() - start;
        #[cfg(not(target_arch = "wasm32"))]
        let _ = gpu.device.poll(wgpu::PollType::Wait);
        platform::next_frame().await;
        let end = platform::now_ms();
        if warm > 0 {
            warm -= 1;
            if warm == 0 {
                t0 = end;
            }
            prev_end = end;
            continue;
        }
        if stepped.ended || sim.tick_no() >= total {
            break;
        }
        perf.frame_ms.push(end - prev_end);
        perf.busy_ms.push(busy);
        perf.draw_phase_ms.push(draw_ms);
        perf.t_s.push((end - t0) / 1000.0);
        perf.physics_ms.push((busy - present_ms).max(0.0));
        perf.track("game.tick", (busy - present_ms).max(0.0));
        perf.track("present", present_ms - draw_ms);
        perf.track("draw", draw_ms);
        frame += 1;
        if frame % 30 == 0 {
            let b = world.breakdown(t_s).await;
            let draws = b["draws"].as_u64().unwrap_or(0);
            if draws > best_draws {
                (best_draws, perf.peak) = (draws, Some(b));
            }
        }
        prev_end = platform::now_ms();
    }
    perf
}

/// Where the replay's game inputs live: the recording, a car setup JSON (its wheel and body geometry) and the level's files.
#[derive(Clone)]
pub struct GameFiles {
    pub rec: String,
    pub car_setup: String,
    pub levels: String,
    /// A catalogue car id to drive instead of the recording's.
    pub car: Option<String>,
}

impl Default for GameFiles {
    fn default() -> GameFiles {
        GameFiles { rec: "benchmark/runs/hafren.rec".into(), car_setup: "build/parity/car_setup.json".into(), levels: "tools/levels".into(), car: None }
    }
}

const LEVEL: &str = "hafren_5km";

/// Godot's `car_setups/<id>.json` beside the `car_setup.json` file; a car with no file of its own falls back to that one file's (wrong-sized) geometry.
async fn load_car_dump(files: &GameFiles, id: &str) -> Result<serde_json::Value, String> {
    let dir = files.car_setup.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
    let own = platform::load(&format!("{dir}car_setups/{id}.json")).await;
    let bytes = match own {
        Ok(b) => b,
        Err(_) => {
            eprintln!("car setup: no {dir}car_setups/{id}.json, using the single {} (wheel geometry will not match the car)", files.car_setup);
            platform::load(&files.car_setup).await?
        }
    };
    serde_json::from_slice(&bytes).map_err(|e| format!("car setup: {e}"))
}

/// The catalogue car `id` with its geometry, for swapping it into a running game.
pub async fn load_setup(files: &GameFiles, id: &str) -> Result<config::CarSetup, String> {
    let dump = load_car_dump(files, id).await?;
    let catalogue = Catalogue::authored();
    let index = catalogue.cars.iter().position(|c| c.get("id").and_then(Value::as_str) == Some(id)).ok_or_else(|| format!("no car '{id}' in the catalogue"))?;
    let authored = Config::defaults();
    Ok(catalogue.apply_car(&mut authored.clone(), &authored, index).with_geometry(dump["wheels"].clone(), dump["body"].clone()))
}

/// The recorded car on the real level, spawned from the catalogue with the recording's poses fed in.
pub async fn load_game(files: &GameFiles) -> Result<Game, String> {
    let paths = [
        format!("{}/{LEVEL}.bake.bin", files.levels),
        files.rec.clone(),
        format!("{}/{LEVEL}.json", files.levels),
        format!("{}/{LEVEL}.buildings.bin", files.levels),
        "build/neutral/models/spectators/spectators.glb.tapn".to_string(),
    ];
    let (mut got, rec_car) = (platform::load_many(&paths).await.into_iter(), files.car.clone());
    let (bake, rec_bytes, level, buildings, spectators) = (got.next().unwrap()?, got.next().unwrap()?, got.next().unwrap()?, got.next().unwrap()?, got.next().unwrap());
    let rec = game::replay::Recording::parse(&rec_bytes)?;
    let id = rec_car.unwrap_or_else(|| rec.car.clone());
    let dump = load_car_dump(files, &id).await?;
    let catalogue = Catalogue::authored();
    let index = catalogue.cars.iter().position(|c| c.get("id").and_then(Value::as_str) == Some(id.as_str())).ok_or_else(|| format!("no car '{id}' in the catalogue"))?;
    let authored = Config::defaults();
    let mut cfg = authored.clone();
    let setup = catalogue.apply_car(&mut cfg, &authored, index).with_geometry(dump["wheels"].clone(), dump["body"].clone());
    let first = rec.pose(0).ok_or("recording has no poses")?;
    let at = arr(first.origin());
    let spawn = Spawn { pos: at, rot: quat_from_basis(&first.basis()) };
    let mut game = Game::load(&LevelFiles { bake: &bake, level: &level, buildings: &buildings }, cfg, &setup, spawn, rec.seed)?;
    if let (Some(sp), Ok(bytes)) = (game.spectators.as_mut(), spectators) {
        sp.set_models(game::spectators::Models::from_neutral(&bytes)?, &game.config);
    }
    game.pose_feed = true;
    game.replay = Some(rec);
    Ok(game)
}

/// Replays through the real `Game` when its files load, else along the camera path alone; returns the perf and which one ran.
pub async fn replay_auto(gpu: &Gpu, world: &mut World, files: &GameFiles, target: Option<(&render::present::Present, &wgpu::Surface<'_>)>, opts: &Options) -> (Perf, &'static str) {
    match load_game(files).await {
        Ok(mut game) => (replay(gpu, world, &mut game, target, opts).await, "game"),
        Err(_) => (replay(gpu, world, &mut PathSim::default(), target, opts).await, "camera-path"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        paused: bool,
        ticks: usize,
    }

    impl Sim for Fake {
        fn paused(&self) -> bool {
            self.paused
        }
        fn step(&mut self) -> bool {
            self.ticks += 1;
            true
        }
        fn tick_no(&self) -> usize {
            self.ticks
        }
    }

    #[test]
    fn a_long_frame_runs_at_most_eight_ticks() {
        let (mut clock, mut sim) = (Clock::default(), Fake::default());
        let f = run_frame(&mut clock, 1.0, &mut sim, &mut |_| {});
        assert_eq!((f.ticks, sim.ticks), (MAX_TICKS_PER_FRAME, 8));
        let f = run_frame(&mut clock, 0.0, &mut sim, &mut |_| {});
        assert_eq!(f.ticks, 0, "the backlog is dropped");
    }

    #[test]
    fn short_frames_add_up_to_whole_ticks() {
        let (mut clock, mut sim) = (Clock::default(), Fake::default());
        for _ in 0..60 {
            run_frame(&mut clock, 1.0 / 120.0, &mut sim, &mut |_| {});
        }
        assert_eq!(sim.ticks, 30);
    }

    #[test]
    fn pause_stops_ticks_but_not_present() {
        let (mut clock, mut sim) = (Clock::default(), Fake { paused: true, ticks: 0 });
        let mut presented = 0;
        for _ in 0..5 {
            run_frame(&mut clock, 0.1, &mut sim, &mut |_| presented += 1);
        }
        assert_eq!((sim.ticks, presented), (0, 5));
        sim.paused = false;
        run_frame(&mut clock, 1.0 / 60.0, &mut sim, &mut |_| {});
        assert_eq!(sim.ticks, 1, "no backlog from the paused time");
    }

    #[test]
    fn a_finished_sim_ends_the_frame() {
        struct Done;
        impl Sim for Done {
            fn paused(&self) -> bool {
                false
            }
            fn step(&mut self) -> bool {
                false
            }
            fn tick_no(&self) -> usize {
                0
            }
        }
        assert!(run_frame(&mut Clock::default(), 0.1, &mut Done, &mut |_| {}).ended);
    }
}
