//! The frame loop: a fixed 60 Hz accumulator drives the simulation, then every frame presents. The replay benchmark runs it.

use crate::perf::Perf;
use crate::present;
use crate::viewer::{Options, World};
use config::{Catalogue, Config, Value};
use game::{Game, LevelFiles, SharedLevel, Spawn};
use physics::vehicle::{arr, quat_from_basis};
use render::Gpu;
use std::sync::Arc;

pub const TICK_S: f64 = 1.0 / 60.0;
pub const MAX_TICKS_PER_FRAME: u32 = 8;
const WARMUP_FRAMES: usize = 60;

#[derive(Default)]
pub struct Clock {
    acc: f64,
    pacer: Pacer,
}

impl Clock {
    pub fn advance(&mut self, dt_s: f64) -> u32 {
        self.acc += self.pacer.smooth(dt_s);
        let due = (self.acc / TICK_S + 1e-9).floor() as u32;
        if due > MAX_TICKS_PER_FRAME {
            self.acc = 0.0;
            return MAX_TICKS_PER_FRAME;
        }
        self.acc = (self.acc - due as f64 * TICK_S).max(0.0);
        due
    }

    pub fn reset(&mut self) {
        *self = Clock::default();
    }

    pub fn alpha(&self) -> f64 {
        (self.acc / TICK_S).clamp(0.0, 1.0)
    }
}

const PACE_WINDOW: usize = 6;
const PACE_RESET_S: f64 = 0.1;

#[derive(Default)]
struct Pacer {
    recent: std::collections::VecDeque<f64>,
}

impl Pacer {
    fn smooth(&mut self, dt_s: f64) -> f64 {
        if dt_s > PACE_RESET_S {
            self.recent.clear();
            return dt_s;
        }
        self.recent.push_back(dt_s);
        if self.recent.len() > PACE_WINDOW {
            self.recent.pop_front();
        }
        self.recent.iter().sum::<f64>() / self.recent.len() as f64
    }
}

pub trait Sim {
    fn paused(&self) -> bool;
    fn step(&mut self) -> bool;
    fn tick_no(&self) -> usize;
    fn set_alpha(&mut self, _alpha: f64) {}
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

pub struct Frame {
    pub ticks: u32,
    pub ended: bool,
}

pub fn run_frame<S: Sim>(clock: &mut Clock, dt_s: f64, sim: &mut S, present: &mut dyn FnMut(&S)) -> Frame {
    let mut frame = Frame { ticks: 0, ended: false };
    if sim.paused() {
        clock.reset();
        sim.set_alpha(1.0);
    } else {
        for _ in 0..clock.advance(dt_s) {
            if !sim.step() {
                frame.ended = true;
                break;
            }
            frame.ticks += 1;
        }
    }
    if !sim.paused() {
        sim.set_alpha(clock.alpha());
    }
    present(sim);
    frame
}

#[derive(Debug, PartialEq)]
enum Next {
    Go,
    Restart,
    Stop,
}

fn after_frame(recording_over: bool, elapsed_s: f64, minutes: f64) -> Next {
    if minutes > 0.0 && elapsed_s >= minutes * 60.0 {
        Next::Stop
    } else if !recording_over {
        Next::Go
    } else if minutes > 0.0 {
        Next::Restart
    } else {
        Next::Stop
    }
}

async fn replay<S: Sim>(gpu: &Gpu, world: &mut World, mut sim: S, again: impl Fn() -> Result<S, String>, target: Option<(&render::present::Present, &wgpu::Surface<'_>)>, opts: &Options) -> Result<Perf, String> {
    let total = if opts.ticks == 0 { world.ticks() } else { opts.ticks.min(world.ticks()) };
    let long = opts.minutes > 0.0;
    let mut perf = Perf { long, ..Perf::default() };
    let mut clock = Clock::default();
    let mut t0 = None;
    let mut prev_start = platform::now_ms();
    let mut prev_end = prev_start;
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
        let mut draw = |game: Option<&Game>| {
            let at = platform::now_ms();
            draw_ms = present::frame(gpu, world, game, target, t_s as f32, &mut |_| {}).draw_ms;
            present_ms = platform::now_ms() - at;
        };
        let stepped = if warm > 0 {
            draw(sim.game());
            Frame { ticks: 0, ended: false }
        } else {
            run_frame(&mut clock, dt, &mut sim, &mut |s| draw(s.game()))
        };
        let busy = platform::now_ms() - start;
        #[cfg(not(target_arch = "wasm32"))]
        let _ = gpu.device.poll(wgpu::PollType::Wait);
        loop {
            platform::next_frame().await;
            if game::shell::fps::wait_ms(opts.fps_cap, platform::now_ms() - start) <= 0.0 {
                break;
            }
        }
        let gpu_ms = world.renderer.gpu_timer.as_ref().and_then(|t| t.poll());
        let end = platform::now_ms();
        if warm > 0 {
            warm -= 1;
            prev_end = end;
            continue;
        }
        let elapsed_s = (end - *t0.get_or_insert(prev_end)) / 1000.0;
        match after_frame(stepped.ended || sim.tick_no() >= total, elapsed_s, opts.minutes) {
            Next::Go => {}
            Next::Stop => break,
            Next::Restart => {
                sim = again()?;
                clock.reset();
                warm = WARMUP_FRAMES;
                continue;
            }
        }
        perf.frame_ms.push(end - prev_end);
        perf.busy_ms.push(busy);
        perf.draw_phase_ms.push(draw_ms);
        perf.t_s.push(elapsed_s);
        perf.gpu_ms.extend(gpu_ms.map(|ms| (elapsed_s, ms)));
        perf.physics_ms.push((busy - present_ms).max(0.0));
        perf.track("game.tick", (busy - present_ms).max(0.0));
        perf.track("present", present_ms - draw_ms);
        perf.track("draw", draw_ms);
        frame += 1;
        if !long && frame % 30 == 0 {
            let b = world.breakdown(t_s).await;
            let draws = b["draws"].as_u64().unwrap_or(0);
            if draws > best_draws {
                (best_draws, perf.peak) = (draws, Some(b));
            }
        }
        prev_end = platform::now_ms();
    }
    Ok(perf)
}

#[derive(Clone)]
pub struct GameFiles {
    pub rec: String,
    pub levels: String,
    pub car: Option<String>,
}

impl Default for GameFiles {
    fn default() -> GameFiles {
        GameFiles { rec: "benchmark/runs/hafren.rec".into(), levels: "tools/levels".into(), car: None }
    }
}

const LEVEL: &str = "hafren_5km";

fn car_index(catalogue: &Catalogue, id: &str) -> Result<usize, String> {
    catalogue.cars.iter().position(|c| c.get("id").and_then(Value::as_str) == Some(id)).ok_or_else(|| format!("no car '{id}' in the catalogue"))
}

pub fn load_setup(id: &str) -> Result<config::CarSetup, String> {
    let catalogue = Catalogue::authored();
    let index = car_index(&catalogue, id)?;
    let authored = Config::defaults();
    Ok(catalogue.apply_car(&mut authored.clone(), &authored, index))
}

pub async fn load_game(files: &GameFiles) -> Result<Game, String> {
    load_game_on(files, Level::Files).await
}

pub enum Level {
    Files,
    Baked(Arc<level::Bake>),
    Shared(Arc<SharedLevel>),
}

pub async fn load_game_on(files: &GameFiles, level: Level) -> Result<Game, String> {
    let missing: &[&str] = match level {
        Level::Files => &["json", "buildings.bin", "bake.bin"],
        Level::Baked(_) => &["json", "buildings.bin"],
        Level::Shared(_) => &[],
    };
    let paths: Vec<String> = std::iter::once(files.rec.clone()).chain(missing.iter().map(|kind| format!("{}/{LEVEL}.{kind}", files.levels))).collect();
    let (mut got, rec_car) = (platform::load_many(&paths).await.into_iter(), files.car.clone());
    let rec_bytes = got.next().unwrap()?;
    let mut next = || got.next().expect("one result per path");
    let shared = match level {
        Level::Shared(shared) => shared,
        Level::Baked(bake) => Arc::new(SharedLevel::on_bake(bake, &next()?, &next()?)?),
        Level::Files => {
            let (level, buildings, bake) = (next()?, next()?, next()?);
            Arc::new(SharedLevel::build(&LevelFiles { bake: &bake, level: &level, buildings: &buildings })?)
        }
    };
    let rec = game::replay::Recording::parse(&rec_bytes)?;
    recorded_game(shared, rec, rec_car.as_deref())
}

fn recorded_game(shared: Arc<SharedLevel>, rec: game::replay::Recording, car: Option<&str>) -> Result<Game, String> {
    let id = car.unwrap_or(&rec.car);
    let catalogue = Catalogue::authored();
    let index = car_index(&catalogue, id)?;
    let authored = Config::defaults();
    let mut cfg = authored.clone();
    let setup = catalogue.apply_car(&mut cfg, &authored, index);
    let first = rec.pose(0).ok_or("recording has no poses")?;
    let at = arr(first.origin());
    let spawn = Spawn { pos: at, rot: quat_from_basis(&first.basis()) };
    let mut game = Game::load_shared(shared, cfg, &setup, spawn, rec.seed)?;
    game.pose_feed = true;
    game.replay = Some(rec);
    Ok(game)
}

pub async fn replay_game(gpu: &Gpu, world: &mut World, files: &GameFiles, target: Option<(&render::present::Present, &wgpu::Surface<'_>)>, opts: &Options) -> Result<Perf, String> {
    let game = load_game_on(files, Level::Baked(world.bake())).await?;
    let (shared, rec) = (game.shared.clone().ok_or("the replay has no level")?, game.replay.clone().ok_or("the replay has no recording")?);
    let again = || recorded_game(shared.clone(), rec.clone(), files.car.as_deref());
    replay(gpu, world, game, again, target, opts).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_plays_on_the_bake_the_renderer_already_decoded() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: format!("{root}/tools/levels"), car: None };
        let Some(bytes) = assets::testing::repo_file("tools/levels/hafren_5km.bake.bin") else { return };
        let drawn = Arc::new(level::Bake::new(assets::bake::LevelBake::load(&bytes).unwrap()));
        let Some(game) = assets::testing::or_skip(pollster::block_on(load_game_on(&files, Level::Baked(drawn.clone())))) else { return };
        assert!(Arc::ptr_eq(&game.shared.as_ref().unwrap().bake, &drawn));
        assert!(!game.level.as_ref().unwrap().stale_bake);
    }

    #[derive(Default)]
    struct Fake {
        paused: bool,
        ticks: usize,
        alpha: f64,
    }

    impl Sim for Fake {
        fn set_alpha(&mut self, alpha: f64) {
            self.alpha = alpha;
        }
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
        let (mut clock, mut sim) = (Clock::default(), Fake { paused: true, ..Fake::default() });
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
    fn the_frame_is_drawn_at_the_leftover_fraction_of_a_tick_and_a_paused_one_at_the_end() {
        let (mut clock, mut sim) = (Clock::default(), Fake::default());
        run_frame(&mut clock, TICK_S * 1.25, &mut sim, &mut |_| {});
        assert!((sim.alpha - 0.25).abs() < 1e-6);
        sim.paused = true;
        run_frame(&mut clock, TICK_S, &mut sim, &mut |_| {});
        assert_eq!(sim.alpha, 1.0);
    }

    #[test]
    fn a_repeating_uneven_frame_pattern_advances_the_sim_evenly() {
        let mut pacer = Pacer::default();
        let raw = [0.0157, 0.0157, 0.019];
        let used: Vec<f64> = (0..60).map(|i| pacer.smooth(raw[i % 3])).skip(PACE_WINDOW).collect();
        let (lo, hi) = used.iter().fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
        assert!(hi - lo < 1e-9, "{lo} {hi}");
        assert!((lo - 0.016_8).abs() < 1e-4);
    }

    #[test]
    fn every_clock_moves_its_sim_evenly_through_uneven_frames() {
        let (mut clock, mut sim) = (Clock::default(), Fake::default());
        let raw = [0.0157, 0.0157, 0.019];
        let shown: Vec<f64> = (0..60)
            .map(|i| {
                run_frame(&mut clock, raw[i % 3], &mut sim, &mut |_| {});
                sim.ticks as f64 + sim.alpha
            })
            .skip(PACE_WINDOW)
            .collect();
        let steps: Vec<f64> = shown.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(steps.iter().all(|s| (s - steps[0]).abs() < 1e-6), "{steps:?}");
    }

    #[test]
    fn smoothing_does_not_drift_from_real_time() {
        let mut pacer = Pacer::default();
        let raw: Vec<f64> = (0..600).map(|i| if i % 7 == 0 { 0.022 } else { 0.0158 }).collect();
        let used: f64 = raw.iter().map(|d| pacer.smooth(*d)).sum();
        let real: f64 = raw.iter().sum();
        assert!((used - real).abs() < 0.03, "{used} vs {real}");
    }

    #[test]
    fn a_long_stall_is_taken_at_face_value_and_restarts_the_average() {
        let mut pacer = Pacer::default();
        for _ in 0..10 {
            pacer.smooth(0.016);
        }
        assert_eq!(pacer.smooth(0.5), 0.5);
        assert_eq!(pacer.smooth(0.020), 0.020);
    }

    #[test]
    fn a_long_replay_starts_again_until_its_time_is_up_and_a_short_one_never_does() {
        assert_eq!(after_frame(false, 5.0, 0.0), Next::Go);
        assert_eq!(after_frame(true, 5.0, 0.0), Next::Stop);
        assert_eq!(after_frame(true, 5.0, 1.0), Next::Restart);
        assert_eq!(after_frame(false, 60.0, 1.0), Next::Stop);
        assert_eq!(after_frame(true, 61.0, 1.0), Next::Stop);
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
