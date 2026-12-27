//! The interactive game, native, web, iOS and Android: a window (the page's canvas on web), keyboard, gamepad and touch (hold = throttle, left/right of the screen steers, two fingers brake) driving `Game` on a fixed 60 Hz clock, with the HUD, pause page, loading page and sound over it.

mod controls;
mod driven_game;
#[cfg(test)]
mod every_action_tests;
mod local_players;
mod saving;
mod startup;
mod timing;
mod wheel;

pub(crate) use controls::shell_event;
pub(crate) use driven_game::Play;
#[cfg(target_os = "android")]
pub use startup::STARTUP_JOB;

use crate::game_loop::{self, Clock, GameFiles};
use crate::link::{HttpTransport, PlatformStore, Sound};
use crate::present;
use crate::seats::{self, Seat};
use crate::shell::Shell;
use crate::viewer::{Paths, World};
use game::audio::Context;
use game::input::actions::Input;
use game::input::remap::Remap;
use game::input::{CYCLE_CAMERA, LOOK_LEFT, LOOK_RIGHT};
use game::persist::Persist;
use game::Game;
use platform::input::{DeviceEvent, TouchKind};
use platform::lifecycle::Lifecycle;
use platform::storage::Storage;
use platform::window::{self, App, WindowConfig};
use platform::Job;
use render::present::Present;
use render::Gpu;
use saving::Notice;
use startup::setup;
use std::future::Future;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use terrain::planner::JobId;
use terrain::Chunk;
use timing::FrameTimes;
use wheel::saved_wheel;
use winit::window::Window;

const MONITOR_RECHECK_MS: f64 = 2000.0;

pub struct PlayOptions {
    pub paths: Paths,
    pub files: GameFiles,
    pub frames: usize,
    pub screenshot: Option<String>,
    pub autodrive: bool,
    pub inputs: Option<String>,
    pub cam: Option<String>,
    pub spikes: bool,
    pub windowed: bool,
    pub fullscreen: bool,
    pub wheel_script: bool,
}

#[cfg(test)]
pub(crate) fn offer_rally(game: &mut Game, on: bool) {
    game.systems.leave_lobby();
    if on {
        game.systems.enter_lobby(game::world_systems::run::lobby::Lobby::host("ABCD", "me"));
        game.systems.lobby_mut().unwrap().propose("rival", 1);
    }
}

pub(crate) fn test_game() -> Game {
    let setup = physics::testing::synthetic_setup(&physics::testing::baseline_car(), &physics::testing::template());
    let mut world = physics::world::GameWorld::new();
    let car = physics::car::Car::spawn(&mut world, &setup, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 1);
    Game::new(world, car)
}

#[cfg(test)]
fn idle_player() -> Player {
    let opts = PlayOptions { paths: Paths { assets: String::new(), levels: String::new() }, files: Default::default(), frames: 0, screenshot: None, autodrive: false, inputs: None, cam: None, spikes: false, windowed: true, fullscreen: false, wheel_script: false };
    let persist = Persist::new(Rc::new(game::save::MemStore::default()), Rc::new(HttpTransport), game::cloud::codec::Config::new(false, "test", false));
    Player::new(opts, Default::default(), Default::default(), persist)
}

struct Gfx {
    format: wgpu::TextureFormat,
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    present: Present,
    world: World,
    shell: Shell,
}

struct Player {
    settling: Option<(u32, u32)>,
    opts: PlayOptions,
    window: Option<Arc<Window>>,
    gfx_rx: Option<Receiver<Result<(Gfx, Option<Sound>), String>>>,
    game_rx: Option<Receiver<Result<Game, String>>>,
    car_id: String,
    car_rx: Option<(String, Receiver<Result<(render::car::CarSource, Option<config::CarSetup>), String>>)>,
    preview_rx: Option<(String, Receiver<Result<render::car::CarSource, String>>)>,
    ghost_id: String,
    ghost_rx: Option<(String, Receiver<Result<render::car::CarSource, String>>)>,
    mp: crate::multiplayer::Mp,
    seats: Vec<Seat>,
    was_split: bool,
    was_shared: bool,
    primary_dev: Option<seats::Device>,
    seat_rx: seats::SeatLoad,
    seat_files: Option<platform::SharedLoads>,
    preview_failed: Vec<String>,
    gfx: Option<Gfx>,
    play: Option<Play>,
    sound: Option<Sound>,
    clock: Clock,
    controls: Input,
    wheel: game::input::wheel::Wheel,
    ffb: Option<platform::ffb::Ffb>,
    ffb_next_try_ms: f64,
    ffb_warned: bool,
    monitor_mhz: Option<u32>,
    monitor_checked_ms: f64,
    ffb_error: Option<String>,
    prev_body_ms: f64,
    feel: game::input::wheel::Feel,
    log: crate::debug_log::DebugLog,
    scripted: bool,
    script_from_tick: Option<u64>,
    mouse_dx_sum: f64,
    mouse_moves: u32,
    bound: Option<serde_json::Value>,
    last_mouse_x: Option<f32>,
    mouse_pos: [f32; 2],
    mouse_down: bool,
    mouse_pedal_held: [bool; 2],
    look_touch: Option<(u64, f32)>,
    jobs: Vec<Job<(JobId, Chunk)>>,
    frame_no: usize,
    last_ms: f64,
    start_ms: f64,
    snapshot: bool,
    saved_rx: Option<Receiver<Notice>>,
    keyboard_up: bool,
    pub persist: Persist,
}

pub(crate) fn later<T: 'static>(f: impl Future<Output = T> + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    #[cfg(not(target_arch = "wasm32"))]
    let _ = tx.send(pollster::block_on(f));
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move {
        let _ = tx.send(f.await);
    });
    rx
}

fn gfx_shot(g: &mut Option<Gfx>) -> bool {
    g.as_mut().is_some_and(|g| g.shell.take_photo_shot())
}

#[cfg(not(target_arch = "wasm32"))]
fn fail(e: &str) -> bool {
    eprintln!("{e}");
    std::process::exit(1);
}

#[cfg(target_arch = "wasm32")]
fn fail(e: &str) -> bool {
    if let Some(out) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("out")) {
        out.set_text_content(Some(e));
    }
    false
}

impl Player {
    fn new(opts: PlayOptions, wheel: game::input::wheel::WheelConfig, log: crate::debug_log::DebugLog, persist: Persist) -> Player {
        Player {
            opts,
            window: None,
            gfx_rx: None,
            game_rx: None,
            car_id: String::new(),
            car_rx: None, settling: None,
            preview_rx: None,
            ghost_id: String::new(),
            ghost_rx: None,
            mp: Default::default(),
            seats: Vec::new(),
            was_split: false,
            was_shared: false,
            primary_dev: None,
            seat_rx: None,
            seat_files: None,
            preview_failed: vec![],
            gfx: None,
            play: None,
            sound: None,
            clock: Clock::default(),
            controls: Input::new(&Remap::default()),
            wheel: game::input::wheel::Wheel::new(wheel),
            ffb: None,
            ffb_next_try_ms: 0.0,
            ffb_warned: false,
            monitor_mhz: None,
            monitor_checked_ms: f64::NEG_INFINITY,
            ffb_error: None,
            prev_body_ms: 0.0,
            feel: Default::default(),
            log,
            scripted: false,
            script_from_tick: None,
            mouse_dx_sum: 0.0,
            mouse_moves: 0,
            bound: None,
            mouse_pos: [0.0; 2],
            last_mouse_x: None,
            mouse_down: false,
            mouse_pedal_held: [false; 2],
            look_touch: None,
            jobs: Vec::new(),
            frame_no: 0,
            last_ms: 0.0,
            start_ms: 0.0,
            snapshot: false,
            saved_rx: None,
            keyboard_up: false,
            persist,
        }
    }

    fn sync_car(&mut self) {
        let (Some(play), Some(gfx)) = (self.play.as_mut(), self.gfx.as_mut()) else { return };
        seats::sync_car(&mut play.game, &mut gfx.world, &mut self.car_id, &mut self.car_rx, &self.opts.paths);
    }

    fn sync_multiplayer(&mut self, now_s: f64) {
        let (Some(play), Some(gfx)) = (self.play.as_mut(), self.gfx.as_mut()) else { return };
        self.mp.step(&mut play.game, &mut self.persist, now_s, &mut self.seats);
        self.mp.sync_players(&play.game, &mut gfx.world, &self.opts.paths);
    }

    fn sync_ghost(&mut self) {
        let (Some(play), Some(gfx)) = (self.play.as_ref(), self.gfx.as_mut()) else { return };
        seats::sync_ghost(&play.game, &mut gfx.world, &mut self.ghost_id, &mut self.ghost_rx, &self.opts.paths);
    }

    fn sync_previews(&mut self) {
        let Some(gfx) = self.gfx.as_mut() else { return };
        seats::sync_previews(&gfx.gpu, &mut gfx.shell, &mut self.preview_rx, &mut self.preview_failed, &self.opts.paths);
    }

    fn pump_streaming(&mut self) {
        let Some(play) = &mut self.play else { return };
        seats::pump_streaming(&mut play.game, &mut self.jobs);
    }

    fn recreate_surface(&mut self) {
        #[cfg(target_os = "android")]
        if let (Some(g), Some(w)) = (&mut self.gfx, self.window.clone()) {
            match g.gpu.instance.create_surface(wgpu::SurfaceTarget::Window(Box::new(w.clone()))) {
                Ok(surface) => g.surface = surface,
                Err(e) => return eprintln!("surface: {e}"),
            }
            let size = w.inner_size();
            self.resized(size.width, size.height);
        }
    }

    fn frame_cap_wait_ms(&mut self) -> f64 {
        let Some(p) = &self.play else { return 0.0 };
        let now = platform::now_ms();
        if now - self.monitor_checked_ms > MONITOR_RECHECK_MS {
            self.monitor_checked_ms = now;
            self.monitor_mhz = self.window.as_deref().and_then(|w| w.current_monitor()).and_then(|m| m.refresh_rate_millihertz());
        }
        let cap = game::shell::fps::resolve_auto(game::shell::fps::saved_or_default(&p.game.profile, &p.game.config, platform::input::touchscreen()), self.monitor_mhz);
        game::shell::fps::wait_ms(cap, platform::now_ms() - self.last_ms)
    }

    fn sync_window(&mut self) {
        if let (Some(g), Some(w)) = (&mut self.gfx, &self.window) {
            g.shell.sync_fullscreen(w.fullscreen().is_some());
            g.shell.set_safe_areas(platform::window::current_safe_areas(w));
            g.shell.poll_paste();
        }
        self.sync_keyboard(false);
    }

    fn sync_keyboard(&mut self, tapped: bool) {
        let Some(g) = &self.gfx else { return };
        let want = g.shell.typed_text().filter(|_| platform::input::touchscreen());
        let was_up = std::mem::replace(&mut self.keyboard_up, want.is_some());
        if was_up != want.is_some() || (tapped && was_up && cfg!(target_os = "android")) {
            platform::soft_keyboard::show(want);
        } else if let Some((_, text)) = want {
            platform::soft_keyboard::keep_text(text);
        }
    }

    fn play_sound(&mut self) {
        let (Some(gfx), Some(play)) = (&mut self.gfx, &mut self.play) else { return };
        if let Some(sound) = &mut self.sound {
            let loading = gfx.shell.is_loading();
            let menu_open = play.game.menu_up || loading;
            let seat_ids: Vec<String> = self.seats.iter().map(|s| s.id.clone()).collect();
            let mut seat_games: Vec<&mut Game> = self.seats.iter_mut().map(|s| &mut s.play.game).collect();
            sound.frame(&mut play.game, &mut seat_games, &seat_ids, Context { in_scene: true, menu_open, loading });
        }
    }
}

impl App for Player {
    fn window_ready(&mut self, window: Arc<Window>) {
        if self.window.is_some() {
            self.recreate_surface();
            return;
        }
        self.window = Some(window.clone());
        if !cfg!(target_os = "android") {
            self.gfx_rx = Some(later(setup(window, self.opts.paths.clone(), self.opts.cam.clone(), self.start_car())));
        }
        self.start_ms = platform::now_ms();
        self.last_ms = self.start_ms;
    }

    fn input(&mut self, ev: DeviceEvent) {
        let tapped = matches!(ev, DeviceEvent::Touch { kind: TouchKind::Up, .. });
        self.hear(ev);
        self.sync_keyboard(tapped);
    }

    fn lifecycle(&mut self, ev: Lifecycle) {
        if matches!(ev, Lifecycle::Resumed | Lifecycle::Shown) {
            self.persist.cloud.resume();
            if let Some(url) = platform::storage::take_launch_link() {
                self.persist.open_link(&url);
            }
        }
        if ev == Lifecycle::FocusLost {
            self.controls.release_all();
            for seat in &mut self.seats {
                seat.controls.release_all();
            }
        }
        if ev == Lifecycle::FocusLost && self.ffb.take().is_some() {
            self.log.line(format_args!("ffb released (window lost focus)"));
        }
        if let (Lifecycle::FocusLost | Lifecycle::FocusGained, Some(g)) = (ev, &mut self.gfx) {
            g.shell.set_away(ev == Lifecycle::FocusLost);
        }
        if matches!(ev, Lifecycle::FocusLost | Lifecycle::FocusGained) {
            self.last_mouse_x = None;
        }
        if ev.should_flush() {
            self.let_go_of_look();
        }
        if let (true, Some(g)) = (ev.should_flush(), &mut self.gfx) {
            g.shell.touch.clear();
            g.shell.map_touch = Default::default();
        }
        if let (true, Some(p)) = (ev.should_flush(), &mut self.play) {
            self.persist.flush(&mut p.game, platform::now_ms() / 1000.0);
        }
    }

    fn resized(&mut self, width: u32, height: u32) {
        if let (Some(g), true) = (&mut self.gfx, width > 0 && height > 0) {
            render::present::configure(&g.gpu.adapter, &g.gpu.device, &g.surface, width, height);
        }
        self.relayout();
    }

    fn runs_hidden(&self) -> bool {
        self.play.as_ref().is_some_and(|p| p.game.systems.lobby().is_some())
    }

    fn frame(&mut self) -> bool {
        if platform::graphics_lost() {
            if let Some(p) = &mut self.play {
                self.persist.flush(&mut p.game, platform::now_ms() / 1000.0);
            }
            platform::show_graphics_lost(&crate::graphics_lost::message(self.play.as_ref().map(|p| &p.game)));
            return false;
        }
        match self.graphics_ready() {
            Ok(true) => {}
            Ok(false) => return true,
            Err(e) => return fail(&e),
        }
        let entered_ms = platform::now_ms();
        let mut slept_ms = 0.0;
        let left = self.frame_cap_wait_ms();
        if left > 0.0 {
            if cfg!(target_arch = "wasm32") {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_secs_f64(left / 1000.0));
            slept_ms = platform::now_ms() - entered_ms;
        }
        if self.opts.autodrive && self.frame_no % 20 == 0 && self.play.as_ref().is_some_and(|p| p.game.menu_up) {
            self.input(DeviceEvent::Key { code: "Enter".into(), pressed: true });
            self.input(DeviceEvent::Key { code: "Enter".into(), pressed: false });
        }
        self.sync_bindings();
        self.sync_window();
        let input = Some(self.drive_input()).filter(|_| self.settling.is_none()).unwrap_or_default();
        if let Some(p) = &mut self.play {
            p.game.look_stick = self.controls.strength(LOOK_RIGHT) - self.controls.strength(LOOK_LEFT);
        }
        let edges = self.controls.take_frame_edges();
        let split = self.split_active();
        let Some(gfx) = self.gfx.as_mut() else { return true };
        let now = platform::now_ms();
        let period_s = (now - self.last_ms) / 1000.0;
        let dt = period_s.min(0.25);
        gfx.shell.feed_period(period_s as f32);
        self.last_ms = now;
        let seconds = ((now - self.start_ms) / 1000.0) as f32;
        let pre_ms = now - entered_ms - slept_ms;

        let Some(play) = self.play.as_mut() else {
            return match self.loading_frame(dt, seconds) {
                Ok(()) => true,
                Err(e) => fail(&e),
            };
        };
        play.take_input(input);
        if edges.just_pressed(CYCLE_CAMERA) {
            play.game.cycle_camera(now / 1000.0);
        }
        if let Some(eye) = gfx.shell.photo_eye(&play.game, gfx.world.clip) {
            gfx.world.eye = eye;
        }
        let started = platform::now_ms();
        let (mut draw_ms, mut timing) = (0.0, present::Timing::default());
        game_loop::run_frame(&mut self.clock, dt, play, &mut |s| {
            seats::prepare_scene(&gfx.gpu, &mut gfx.shell, &mut gfx.world, s, dt as f32, seconds);
            gfx.present.soft = gfx.shell.softens_world();
            let shell = &gfx.shell;
            let at = platform::now_ms();
            if !split {
                timing.add(present::frame(&gfx.gpu, &mut gfx.world, Some(&s.game), Some((&gfx.present, &gfx.surface)), seconds, &mut |p| shell.draw(p)));
            }
            draw_ms += platform::now_ms() - at;
        });
        if split {
            self.draw_split_screen(period_s, dt, seconds);
        }
        self.apply_wheel_settings();
        self.open_force_feedback();
        let ffb = self.send_force_feedback(dt);
        let mut times = FrameTimes { period_ms: period_s * 1000.0, prev_body_ms: self.prev_body_ms, slept_ms, pre_ms, frame_ms: 0.0, draw_ms, present: timing };
        self.log_frame(&times, &ffb);
        times.frame_ms = platform::now_ms() - started;
        self.prev_body_ms = times.frame_ms;
        if self.opts.spikes && times.is_spike() {
            self.print_spike(&times, &ffb);
        }
        let (Some(gfx), Some(play)) = (&mut self.gfx, &mut self.play) else { return true };
        gfx.world.renderer.stats_on = gfx.shell.perf_wants_stats();
        if gfx.world.renderer.stats_on {
            let building = play.game.stream_out.is_some().then_some(self.jobs.len());
            gfx.shell.feed_perf(gfx.world.renderer.poll_stats(), building, gfx.world.scenery_counts());
        }
        self.persist.frame(&mut play.game, now / 1000.0);
        gfx.shell.drive_cloud(&mut play.game, &mut self.persist);
        self.play_sound();
        let (Some(gfx), Some(play)) = (&mut self.gfx, &mut self.play) else { return true };
        if std::mem::take(&mut play.game.systems.quit) {
            self.persist.flush(&mut play.game, now / 1000.0);
            return false;
        }
        if std::mem::take(&mut self.persist.reboot) {
            self.persist.flush(&mut play.game, now / 1000.0);
            self.play = None;
            self.game_rx = None;
            self.jobs.clear();
            gfx.shell.reboot();
            return true;
        }
        self.sync_car();
        self.sync_previews();
        self.sync_ghost();
        self.manage_seats(now / 1000.0);
        self.sync_multiplayer(now / 1000.0);
        self.pump_streaming();
        self.lift_loading_when_settled();
        if let Some(gfx) = &mut self.gfx {
            gfx.shell.feed_busy((platform::now_ms() - now - times.present.wait_ms) as f32);
        }
        if std::mem::take(&mut self.snapshot) {
            self.save_snapshot();
        }
        if gfx_shot(&mut self.gfx) {
            self.save_photo();
        }
        self.report_saved();
        self.frame_no += 1;
        if self.opts.frames > 0 && self.frame_no >= self.opts.frames {
            self.finish();
            return false;
        }
        true
    }
}

pub fn run(opts: PlayOptions) -> Result<(), String> {
    let fullscreen = opts.fullscreen || (!opts.windowed && opts.frames == 0);
    let persist = Persist::new(
        Rc::new(PlatformStore(Storage::new(platform::storage::save_dir()))),
        Rc::new(HttpTransport),
        game::cloud::codec::Config::new(cfg!(target_arch = "wasm32"), std::env::consts::OS, cfg!(any(target_os = "ios", target_os = "android"))).with_emulators_from_env(),
    );
    let player = Player::new(opts, saved_wheel(), crate::debug_log::DebugLog::open(), persist);
    window::run(player, WindowConfig { title: "Tappa".into(), width: 960, height: 720, fullscreen })
}
