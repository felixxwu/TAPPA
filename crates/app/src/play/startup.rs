//! From an open window to a running game: graphics setup, the loading page, and the start of play.

use super::driven_game::load_replay;
use super::{later, Gfx, Play, Player};
use crate::game_loop;
use crate::link::Sound;
use crate::present;
use crate::local_player::View;
use crate::shell::Shell;
use crate::viewer::{self, Paths, World};
use game::tick::TickInput;
use game::Game;
use platform::window::App;
use render::present::Present;
use render::Gpu;
use std::sync::Arc;
use winit::window::Window;

const SETTLED_FRAMES: u32 = 3;

const SETTLE_GIVE_UP_FRAMES: u32 = 120;

#[cfg(target_os = "android")]
pub static STARTUP_JOB: std::sync::Mutex<Option<std::thread::JoinHandle<Result<(), String>>>> = std::sync::Mutex::new(None);

fn startup_pending() -> Option<Result<bool, String>> {
    #[cfg(target_os = "android")]
    {
        let mut job = STARTUP_JOB.lock().unwrap();
        let handle = job.take()?;
        if !handle.is_finished() {
            *job = Some(handle);
            return Some(Ok(false));
        }
        return Some(handle.join().map_err(|_| "unpacking the game data panicked".to_string()).and_then(|r| r).map(|_| true));
    }
    #[cfg(not(target_os = "android"))]
    None
}

pub(super) type Loaded = (Gfx, View, Option<Sound>);

pub(super) async fn setup(window: Arc<Window>, paths: Paths, cam: Option<String>, car: Option<String>) -> Result<Loaded, String> {
    #[cfg(not(target_arch = "wasm32"))]
    let target = wgpu::SurfaceTarget::Window(Box::new(window.clone()));
    #[cfg(target_arch = "wasm32")]
    let target = {
        use winit::platform::web::WindowExtWebSys;
        wgpu::SurfaceTarget::Canvas(window.canvas().ok_or("the window has no canvas")?)
    };
    let (gpu, surface) = Gpu::with_surface(target).await?;
    let (inputs, shell) = platform::join2(viewer::load_car_as(&paths, car.as_deref()), Shell::load(&gpu, &paths.assets)).await;
    let inputs = inputs?;
    let mut world = World::new(&gpu, inputs, 0, 0)?;
    world.cam = cam;
    let size = window.inner_size();
    let format = render::present::configure(&gpu.adapter, &gpu.device, &surface, size.width.max(1), size.height.max(1));
    world.fit_window((size.width.max(1), size.height.max(1)));
    let present = Present::new(&gpu.device, world.renderer.color_view(), world.size, format);
    let mut shell = shell?;
    shell.attach_surface(&gpu, format);
    shell.begin_loading();
    let mut sound = Sound::open().map_err(|e| platform::warn(&format!("no sound: {e}"))).ok();
    if let Some(s) = &mut sound {
        s.load_music(&paths.assets).await;
    }
    shell.set_window((size.width.max(1), size.height.max(1)));
    Ok((Gfx { format, gpu, surface }, View { world, shell, present }, sound))
}

fn settle_step(quiet: u32, waited: u32, menu_open: bool) -> Option<(u32, u32)> {
    let quiet = if menu_open { quiet + 1 } else { 0 };
    let waited = waited + 1;
    (quiet < SETTLED_FRAMES && waited < SETTLE_GIVE_UP_FRAMES).then_some((quiet, waited))
}

impl Player {
    pub(super) fn start_car(&self) -> Option<String> {
        if self.opts.files.car.is_some() || self.opts.inputs.is_some() {
            return self.opts.files.car.clone();
        }
        let known = |id: &str| config::Catalogue::authored().cars.iter().any(|c| c.get("id").and_then(|v| v.as_str()) == Some(id));
        let default = config::Config::defaults().get("level_car_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        self.persist.starting_car(known, &default)
    }

    pub(super) fn graphics_ready(&mut self) -> Result<bool, String> {
        if let (None, None, Some(window)) = (&self.gfx, &self.gfx_rx, self.window.clone()) {
            match startup_pending() {
                Some(Ok(false)) => return Ok(false),
                Some(Err(e)) => return Err(e),
                _ => self.gfx_rx = Some(later(setup(window, self.opts.paths.clone(), self.opts.cam.clone(), self.start_car()))),
            }
        }
        if self.gfx.is_none() {
            match self.gfx_rx.as_ref().map(|rx| rx.try_recv()) {
                Some(Ok(Ok((g, view, sound)))) => {
                    self.log.line(format_args!("adapter {}", g.gpu.adapter_name));
                    self.gfx = Some(g);
                    self.first.view = Some(view);
                    self.sound = sound;
                    if let Some(size) = self.window.as_ref().map(|w| w.inner_size()) {
                        self.resized(size.width, size.height);
                    }
                }
                Some(Ok(Err(e))) => return Err(e),
                Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => return Err("graphics setup stopped without a result".into()),
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    pub(super) fn loading_frame(&mut self, dt: f64, seconds: f32) -> Result<(), String> {
        let (Some(gfx), Some(view)) = (&self.gfx, &mut self.first.view) else { return Ok(()) };
        view.shell.prepare(&gfx.gpu, None, view.world.size, dt as f32, seconds);
        let shell = &view.shell;
        present::frame(&gfx.gpu, &mut view.world, None, Some((&view.present, &gfx.surface)), seconds, &mut |p| shell.draw(p));
        platform::signal_ready();
        self.frame_no += 1;
        if self.frame_no >= 2 && self.game_rx.is_none() {
            let mut files = self.opts.files.clone();
            files.car = self.start_car();
            let level = self.first.view.as_ref().map_or(game_loop::Level::Files, |view| game_loop::Level::Baked(view.world.bake()));
            self.game_rx = Some(later(async move { game_loop::load_game_on(&files, level).await }));
        }
        match self.game_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(game)) => self.start_play(game?),
            _ => Ok(()),
        }
    }

    fn start_play(&mut self, mut game: Game) -> Result<(), String> {
        let replay = self.opts.inputs.as_deref().map(load_replay).transpose().map_err(|e| format!("inputs: {e}"))?.unwrap_or_default();
        if self.first.car_id.is_empty() {
            self.first.car_id = game::fitting::car_id(&game);
        }
        game.pose_feed = false;
        game.replay = None;
        game.systems.launch_seed = platform::now_ms() as u64;
        game.stream_out = Some(Vec::new());
        if let Some(s) = &mut self.sound {
            s.attach(&mut game, 1);
        }
        let (gfx, view) = (self.gfx.as_ref().unwrap(), self.first.view.as_mut().unwrap());
        game.set_yard(view.world.yard().to_vec());
        view.world.settle_game(&gfx.gpu, &game);
        self.settling = Some((0, 0));
        game.systems.can_quit = !cfg!(any(target_arch = "wasm32", target_os = "ios", target_os = "android"));
        game.systems.can_multiplayer = true;
        let query = Some(platform::storage::take_page_query()).filter(|q| !q.is_empty()).or_else(platform::storage::take_launch_link).unwrap_or_default();
        self.persist.start_in(&mut game, &query, self.opts.files.car.as_deref());
        self.persist.cloud.set_suspended(self.opts.inputs.is_some());
        view.shell.touch.active = platform::input::touchscreen() || game.config.bool("mobile_controls_force");
        self.first.play = Some(Play { game, input: TickInput::default(), log: Vec::new(), replay, alpha: 1.0 });
        Ok(())
    }

    pub(super) fn lift_loading_when_settled(&mut self) {
        let (Some((quiet, waited)), Some(_), Some(view)) = (self.settling, &self.first.play, &mut self.first.view) else { return };
        self.settling = settle_step(quiet, waited, view.shell.menu_open());
        if self.settling.is_none() {
            view.shell.end_loading();
        }
    }
}

#[cfg(test)]
mod settle_tests {
    use super::*;

    fn frames_until_lifted(menu_open: bool) -> u32 {
        let mut state = Some((0, 0));
        let mut n = 0;
        while let Some((quiet, waited)) = state {
            state = settle_step(quiet, waited, menu_open);
            n += 1;
            assert!(n < 100_000, "the loading page never lifts");
        }
        n
    }

    #[test]
    fn the_loading_page_lifts_once_the_menu_has_been_open_for_a_few_frames() {
        assert_eq!(frames_until_lifted(true), SETTLED_FRAMES);
    }

    #[test]
    fn the_loading_page_still_lifts_when_the_game_resumes_without_opening_a_menu() {
        assert_eq!(frames_until_lifted(false), SETTLE_GIVE_UP_FRAMES);
    }
}

#[cfg(all(test, target_os = "android"))]
mod tests {
    use super::*;

    #[test]
    fn startup_pending_reports_running_then_done_then_nothing() {
        assert!(startup_pending().is_none());
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        *STARTUP_JOB.lock().unwrap() = Some(std::thread::spawn(move || rx.recv().map_err(|e| e.to_string())));
        assert_eq!(startup_pending(), Some(Ok(false)));
        tx.send(()).unwrap();
        while startup_pending() == Some(Ok(false)) {
            std::thread::yield_now();
        }
        assert!(startup_pending().is_none());
    }

    #[test]
    fn startup_pending_passes_on_a_failed_unpack() {
        *STARTUP_JOB.lock().unwrap() = Some(std::thread::spawn(|| Err("disk full".to_string())));
        while STARTUP_JOB.lock().unwrap().as_ref().is_some_and(|h| !h.is_finished()) {
            std::thread::yield_now();
        }
        assert_eq!(startup_pending(), Some(Err("disk full".to_string())));
    }
}
