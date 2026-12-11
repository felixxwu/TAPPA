//! The interactive game, native, web, iOS and Android: a window (the page's canvas on web), keyboard, gamepad and touch (hold = throttle, left/right of the screen steers, two fingers brake) driving `Game` on a fixed 60 Hz clock, with the HUD, pause page, loading page and sound over it.

use crate::game_loop::{self, Clock, GameFiles, Sim};
use crate::present;
use crate::shell::Shell;
use crate::link::{HttpTransport, PlatformStore, Sound};
use game::persist::Persist;
use platform::storage::Storage;
use std::rc::Rc;
use crate::viewer::{self, Paths, World};
use game::audio::Context;
use game::input::actions::{Ev, Input};
use game::input::remap::{bindings_from_json, Remap, SETTING_KEY as BINDINGS_KEY};
use game::input::{ACCELERATE, BRAKE_REVERSE, CYCLE_CAMERA, HANDBRAKE, LOOK_LEFT, LOOK_RIGHT, NITROUS, PAUSE, RESET_TO_ROAD, SHIFT_DOWN, SHIFT_UP, STEER_LEFT, STEER_RIGHT, TOGGLE_MAP};
use game::tick::TickInput;
use game::Game;
use platform::input::{Button, DeviceEvent, PadButton, TouchKind};
use platform::window::{self, App, WindowConfig};
use platform::lifecycle::Lifecycle;
use platform::{Job, Workers};
use render::present::Present;
use render::Gpu;
use std::future::Future;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use terrain::planner::JobId;
use terrain::Chunk;

/// The finger id the forced-mouse stand-in uses; real touch ids are small.
const MOUSE_FINGER: u64 = u64::MAX;
use winit::window::Window;

pub struct PlayOptions {
    pub paths: Paths,
    pub files: GameFiles,
    /// Quit after this many frames (0 = play until the window closes).
    pub frames: usize,
    pub screenshot: Option<String>,
    /// Holds the throttle down, for unattended runs.
    pub autodrive: bool,
    /// A snapshot's `inputs.txt`: replayed tick by tick in place of the keyboard.
    pub inputs: Option<String>,
    /// `side|front|rear|three_quarter`: a fixed camera on the car instead of the game camera.
    pub cam: Option<String>,
    pub spikes: bool,
    /// Open in a window instead of fullscreen (desktop starts fullscreen otherwise, unless `frames` caps the run).
    pub windowed: bool,
}

struct Play {
    game: Game,
    input: TickInput,
    log: Vec<TickInput>,
    replay: Vec<TickInput>,
}

const LOG_TICKS: usize = 36_000;
/// How many frames in a row nothing new must be built before the loading page lifts.
const SETTLED_FRAMES: u32 = 30;

/// A game behind a menu gets no driver input, so nothing held before the menu opened lingers in it.
fn neutral_while_paused(paused: bool, input: TickInput) -> TickInput {
    if paused { TickInput::default() } else { input }
}

#[cfg(test)]
mod pause_tests {
    use super::*;

    #[test]
    fn paused_game_gets_neutral_input() {
        let held = TickInput::pack(&[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0], &[8]);
        assert_eq!(neutral_while_paused(true, held), TickInput::default());
        assert_eq!(neutral_while_paused(false, held), held);
    }
}

impl Sim for Play {
    fn paused(&self) -> bool {
        self.game.paused
    }
    fn step(&mut self) -> bool {
        if let Some(t) = self.replay.get(self.game.tick_no as usize) {
            self.input = *t;
        }
        self.game.tick(&self.input);
        if self.log.len() >= LOG_TICKS {
            self.log.drain(..LOG_TICKS / 2);
        }
        self.log.push(self.input);
        self.input.0[10] = 0.0;
        true
    }
    fn tick_no(&self) -> usize {
        self.game.tick_no as usize
    }
    fn game(&self) -> Option<&Game> {
        Some(&self.game)
    }
}

struct Gfx {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    present: Present,
    world: World,
    shell: Shell,
}

struct Player {
    /// While the loading page waits on streaming: quiet frames so far and the ground cover's last revision.
    settling: Option<(u32, u32)>,
    opts: PlayOptions,
    window: Option<Arc<Window>>,
    gfx_rx: Option<Receiver<Result<(Gfx, Option<Sound>), String>>>,
    game_rx: Option<Receiver<Result<Game, String>>>,
    /// The car model the physics and the renderer currently have, by catalogue id.
    car_id: String,
    car_rx: Option<(String, Receiver<Result<(render::car::CarSource, Option<config::CarSetup>), String>>)>,
    /// The car picture being loaded for a menu card, and the ids that failed so they are not asked for again.
    preview_rx: Option<(String, Receiver<Result<render::car::CarSource, String>>)>,
    /// The pace ghost's car: the id shown, and a model still loading.
    ghost_id: String,
    ghost_rx: Option<(String, Receiver<Result<render::car::CarSource, String>>)>,
    mp: crate::multiplayer::Mp,
    preview_failed: Vec<String>,
    gfx: Option<Gfx>,
    play: Option<Play>,
    sound: Option<Sound>,
    clock: Clock,
    controls: Input,
    /// A racing wheel, once `wheel.json` (from `viewer --setup-wheel`) has calibrated one.
    wheel: game::input::wheel::Wheel,
    /// The `input_bindings` setting last handed to `controls`, to notice a rebind.
    bound: Option<serde_json::Value>,
    last_mouse_x: Option<f32>,
    mouse_pos: [f32; 2],
    mouse_down: bool,
    look_touch: Option<(u64, f32)>,
    jobs: Vec<Job<(JobId, Chunk)>>,
    frame_no: usize,
    last_ms: f64,
    start_ms: f64,
    snapshot: bool,
    keyboard_up: bool,
    /// Save and cloud session; the account page reaches the cloud through `persist.cloud`.
    pub persist: Persist,
}

/// The binding a raw press stands for, in the saved Godot numbering.
fn raw_binding(ev: &DeviceEvent) -> Option<Ev> {
    use game::input::bindings::{code_to_godot_key, pad_button_to_godot};
    match ev {
        DeviceEvent::Key { code, pressed: true } => code_to_godot_key(code).map(Ev::Key),
        DeviceEvent::PadButton { button, pressed: true, .. } => pad_button_to_godot(&format!("{button:?}")).map(Ev::Button),
        _ => None,
    }
}

/// Runs `f` to the end: blocking natively, in the background on web (where the result lands on a later frame).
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

/// Android unpacks the game data on a thread while the window opens; the one job lives here until it ends.
#[cfg(target_os = "android")]
pub static STARTUP_JOB: std::sync::Mutex<Option<std::thread::JoinHandle<Result<(), String>>>> = std::sync::Mutex::new(None);

/// `None` when nothing is being unpacked, `Ok(false)` while it runs, `Ok(true)` the moment it finishes, `Err` if it failed.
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

async fn setup(window: Arc<Window>, paths: Paths, cam: Option<String>, car: Option<String>) -> Result<(Gfx, Option<Sound>), String> {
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
    let present = Present::new(&gpu.device, world.renderer.color_view(), format);
    let mut shell = shell?;
    shell.attach_surface(&gpu, format);
    shell.begin_loading();
    let mut sound = Sound::open().ok();
    if let Some(s) = &mut sound {
        s.load_music(&paths.assets).await;
    }
    shell.set_window((size.width.max(1), size.height.max(1)));
    Ok((Gfx { gpu, surface, present, world, shell }, sound))
}

impl Player {
    /// The car a session opens in: `--car`, else the saved one or the new-player starter (never the recording's); none when replaying inputs.
    fn start_car(&self) -> Option<String> {
        if self.opts.files.car.is_some() || self.opts.inputs.is_some() {
            return self.opts.files.car.clone();
        }
        let known = |id: &str| config::Catalogue::authored().cars.iter().any(|c| c.get("id").and_then(|v| v.as_str()) == Some(id));
        let default = config::Config::defaults().get("level_car_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        self.persist.starting_car(known, &default)
    }

    /// Follows the game's chosen car (`level_car_id`): after a wipe, a first purchase or a cloud save with another car, loads that car's model and geometry and swaps both the drawn and the physics car.
    fn sync_car(&mut self) {
        let (Some(play), Some(gfx)) = (self.play.as_mut(), self.gfx.as_mut()) else { return };
        // A model key (`fitting::model_key`): the kit can come and go on the same car.
        let want = game::fitting::drawn_car(&play.game);
        let car_of = |model: &str| model.split('+').next().unwrap_or_default().to_string();
        if let Some((id, rx)) = &self.car_rx {
            let Ok(done) = rx.try_recv() else { return };
            let id = id.clone();
            self.car_rx = None;
            match done {
                Ok((src, setup)) if id == want => {
                    if let Err(e) = gfx.world.set_car_source(src) {
                        eprintln!("car {id}: {e}");
                    }
                    if let Some(setup) = setup {
                        play.game.swap_car(&setup);
                    }
                    self.car_id = id;
                }
                Ok(_) => {}
                Err(e) => {
                    eprintln!("car {id}: {e}");
                    if id == want {
                        game::fitting::switch_to(&mut play.game, &car_of(&self.car_id));
                    }
                }
            }
        } else if !want.is_empty() && want != self.car_id {
            let (paths, files) = (self.opts.paths.clone(), self.opts.files.clone());
            let model = want.clone();
            // Only another car needs new physics geometry; swapping it would also reset the car on the road.
            let id = Some(car_of(&want)).filter(|id| *id != car_of(&self.car_id));
            self.car_rx = Some((want, later(async move {
                let setup = match id {
                    Some(id) => Some(game_loop::load_setup(&files, &id).await?),
                    None => None,
                };
                Ok((viewer::load_car_source(&paths, &model).await?, setup))
            })));
        }
    }

    fn sync_multiplayer(&mut self, now_s: f64) {
        let (Some(play), Some(gfx)) = (self.play.as_mut(), self.gfx.as_mut()) else { return };
        self.mp.step(&mut play.game, &mut self.persist, now_s);
        self.mp.sync_players(&play.game, &mut gfx.world, &self.opts.paths);
    }

    /// Loads the model of the car the stage's pace ghost shows, when it changes.
    fn sync_ghost(&mut self) {
        let (Some(play), Some(gfx)) = (self.play.as_ref(), self.gfx.as_mut()) else { return };
        let want = game::world_systems::run::game::ghost_car(&play.game).unwrap_or("").to_string();
        if let Some((id, rx)) = &self.ghost_rx {
            let Ok(done) = rx.try_recv() else { return };
            let id = id.clone();
            self.ghost_rx = None;
            if let Err(e) = done.and_then(|src| gfx.world.set_ghost_source(Some(&src))) {
                eprintln!("ghost car {id}: {e}");
            }
            self.ghost_id = id;
        } else if !want.is_empty() && want != self.ghost_id {
            let paths = self.opts.paths.clone();
            let id = want.clone();
            self.ghost_rx = Some((want, later(async move { viewer::load_car_source(&paths, &id).await })));
        }
    }

    /// Loads, one at a time, the cars the page on screen shows in 3D on its cards, and hands each to the shell.
    fn sync_previews(&mut self) {
        let Some(gfx) = self.gfx.as_mut() else { return };
        if let Some((id, rx)) = &self.preview_rx {
            let Ok(done) = rx.try_recv() else { return };
            let id = id.clone();
            self.preview_rx = None;
            if let Err(e) = done.and_then(|src| gfx.shell.add_preview(&gfx.gpu, &id, &src)) {
                eprintln!("car preview {id}: {e}");
                self.preview_failed.push(id);
            }
        } else if let Some(id) = gfx.shell.missing_previews().into_iter().find(|id| !self.preview_failed.contains(id)) {
            let paths = self.opts.paths.clone();
            let want = id.clone();
            self.preview_rx = Some((id, later(async move { viewer::load_car_source(&paths, &want).await })));
        }
    }

    fn start_play(&mut self, mut game: Game) {
        if self.car_id.is_empty() {
            self.car_id = game::fitting::car_id(&game);
        }
        game.pose_feed = false;
        game.replay = None;
        game.systems.launch_seed = platform::now_ms() as u64;
        game.stream_out = Some(Vec::new());
        if let Some(s) = &mut self.sound {
            s.attach(&mut game, 1);
        }
        let replay = self.opts.inputs.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(Vec::new, |text| {
            text.lines()
                .map(|l| {
                    let mut t = TickInput::default();
                    for (slot, v) in t.0.iter_mut().zip(l.split_whitespace()) {
                        *slot = v.parse().unwrap_or(0.0);
                    }
                    t
                })
                .collect()
        });
        let gfx = self.gfx.as_mut().unwrap();
        game.set_yard(gfx.world.yard().to_vec());
        gfx.world.settle_game(&gfx.gpu, &game);
        self.settling = Some((0, 0));
        // Desktop windows can close themselves; a browser tab or a phone app is closed by the player.
        game.systems.can_quit = !cfg!(any(target_arch = "wasm32", target_os = "ios", target_os = "android"));
        game.systems.can_multiplayer = true;
        let query = Some(platform::storage::take_page_query()).filter(|q| !q.is_empty()).or_else(platform::storage::take_launch_link).unwrap_or_default();
        self.persist.start(&mut game, &query);
        if self.opts.inputs.is_none() {
            self.persist.place_saved(&mut game);
        }
        self.persist.cloud.set_suspended(self.opts.inputs.is_some());
        gfx.shell.touch.active = platform::input::touchscreen() || game.config.bool("mobile_controls_force");
        self.play = Some(Play { game, input: TickInput::default(), log: Vec::new(), replay });
    }

    /// Picks up a changed `input_bindings` setting, so a rebind applies at once and saved bindings apply at startup.
    fn sync_bindings(&mut self) {
        let Some(p) = &self.play else { return };
        let saved = p.game.profile.get_setting(BINDINGS_KEY);
        if saved != self.bound.as_ref() {
            self.bound = saved.cloned();
            self.controls.set_bindings(&Remap::new(saved.map(bindings_from_json).unwrap_or_default()));
        }
    }

    /// Pause and map are opened by the shell on Escape / Start and M / Select; this makes the bound input stand in for them.
    fn shell_event(&self, ev: &DeviceEvent) -> Option<DeviceEvent> {
        let paused = self.play.as_ref().is_none_or(|p| p.game.menu_up);
        let Some(raw) = raw_binding(ev).filter(|_| !paused) else { return Some(ev.clone()) };
        for (action, code, button) in [(PAUSE, "Escape", PadButton::Start), (TOGGLE_MAP, "KeyM", PadButton::Select)] {
            let stock = matches!(ev, DeviceEvent::Key { code: c, .. } if c == code) || matches!(ev, DeviceEvent::PadButton { button: b, .. } if *b == button);
            match (self.controls.binds(action, raw), stock) {
                (true, false) => return Some(DeviceEvent::Key { code: code.into(), pressed: true }),
                (false, true) => return None,
                _ => {}
            }
        }
        Some(ev.clone())
    }

    /// Routes one finger: on a control it drives that control, anywhere else it looks around, and it stays with whichever took it until it lifts.
    fn touch(&mut self, id: u64, kind: TouchKind, window_pos: [f32; 2]) {
        let (Some(gfx), Some(play)) = (self.gfx.as_mut(), self.play.as_mut()) else { return };
        if play.game.menu_up {
            gfx.shell.touch.clear();
            self.look_touch = None;
            return;
        }
        let pos = gfx.shell.hud_logical(window_pos);
        let looking = self.look_touch.is_some_and(|(l, _)| l == id);
        match kind {
            TouchKind::Down if gfx.shell.pause_button_hit(window_pos) || gfx.shell.fullscreen_button_hit(window_pos) => {}
            TouchKind::Down if gfx.shell.touch.owns(pos) => gfx.shell.touch.press(id, pos),
            TouchKind::Down if self.look_touch.is_none() => {
                play.game.look_touch_pressed(id, false);
                self.look_touch = Some((id, pos[0]));
            }
            TouchKind::Down => {}
            TouchKind::Move if looking => {
                let last = self.look_touch.replace((id, pos[0])).map_or(pos[0], |(_, x)| x);
                play.game.look_touch_drag(id, (pos[0] - last) as f64);
            }
            TouchKind::Move => gfx.shell.touch.drag(id, pos),
            TouchKind::Up | TouchKind::Cancel => {
                if looking {
                    play.game.look_touch_released(id);
                    self.look_touch = None;
                }
                gfx.shell.touch.release(id);
            }
        }
    }

    fn drive_input(&mut self) -> TickInput {
        let c = &self.controls;
        let t = match self.gfx.as_mut().map(|g| &mut g.shell.touch) {
            Some(t) if t.active => {
                let tilt = (t.scheme() == game::touch::SCHEME_TILT_GAS_BRAKE).then(platform::input::tilt).flatten();
                t.update(tilt.map(|(b, g, a)| game::touch::gravity_from_orientation(b, g, a)))
            }
            _ => game::touch::Outputs::default(),
        };
        let on = |b: bool| b as u8 as f32;
        let throttle = c.strength(ACCELERATE).max(on(self.opts.autodrive)).max(on(t.gas));
        let brake = c.strength(BRAKE_REVERSE).max(on(t.brake));
        let wheel = self.wheel.active();
        let (throttle, brake) = if wheel { (throttle.max(self.wheel.throttle()), brake.max(self.wheel.brake())) } else { (throttle, brake) };
        // A wheel steers on its own: the keys and sticks would add to its angle.
        let (left, right) = if wheel {
            let s = self.wheel.steer();
            ((-s).max(0.0), s.max(0.0))
        } else {
            (c.strength(STEER_LEFT).max((-t.steer).max(0.0)), c.strength(STEER_RIGHT).max(t.steer.max(0.0)))
        };
        if let Some(p) = &mut self.play {
            p.game.wheel_driving = wheel;
        }
        let s = [throttle, brake, left, right, c.strength(HANDBRAKE), c.strength(SHIFT_UP), c.strength(SHIFT_DOWN), c.strength(NITROUS).max(on(t.nitrous)), 0.0, 0.0];
        let reset = self.controls.take_tick_edges().just_pressed(RESET_TO_ROAD);
        TickInput::pack(&s, if reset { &[8] } else { &[] })
    }

    /// The world streams in behind the loading page, which stays up until the ground and its cover stop arriving.
    fn lift_loading_when_settled(&mut self) {
        let (Some((quiet, cover_rev)), Some(play), Some(gfx)) = (self.settling, &self.play, &mut self.gfx) else { return };
        let rev = play.game.cover.rev();
        let busy = !self.jobs.is_empty() || play.game.streamer.as_ref().is_some_and(|s| !s.planner.queue.is_empty()) || rev != cover_rev;
        let quiet = if busy { 0 } else { quiet + 1 };
        self.settling = (quiet < SETTLED_FRAMES).then_some((quiet, rev));
        if self.settling.is_none() {
            gfx.shell.end_loading();
        }
    }

    fn pump_streaming(&mut self) {
        let Some(play) = &mut self.play else { return };
        let game = &mut play.game;
        let terrain = game.streamer.as_ref().map(|s| s.terrain.clone());
        if let (Some(out), Some(t)) = (game.stream_out.as_mut(), terrain) {
            for w in out.drain(..) {
                let t = t.clone();
                self.jobs.push(Workers::spawn(move || w.run(&t)));
            }
        }
        let done = &mut game.stream_done;
        self.jobs.retain(|j| match j.try_take() {
            Some(r) => {
                done.push(r);
                false
            }
            None => true,
        });
    }

    /// F9 on web: sends the frame's state to the dev server, which serves it back as `state.json`.
    #[cfg(target_arch = "wasm32")]
    fn save_snapshot(&mut self) {
        let (Some(p), Some(g)) = (&self.play, &mut self.gfx) else { return };
        let state = g.world.capture(&p.game, ((platform::now_ms() - self.start_ms) / 1000.0) as f32).to_string();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = platform::post("/state", state).await;
        });
        g.shell.banner.show("State sent", "?state=state.json");
    }

    #[cfg(target_arch = "wasm32")]
    fn save_photo(&mut self) {}

    /// Photo mode's shot: the last frame as a PNG in the Pictures folder under "Rally Photos".
    #[cfg(not(target_arch = "wasm32"))]
    fn save_photo(&mut self) {
        let Some(g) = &mut self.gfx else { return };
        let rgba = pollster::block_on(g.world.renderer.read_color());
        let png = crate::shot::encode_png(g.world.size.0, g.world.size.1, &rgba);
        let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
        let dir = std::path::PathBuf::from(home).join("Pictures").join("Rally Photos");
        let file = dir.join(format!("rally_{}.png", platform::now_ms() as u64 / 1000));
        match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, png)) {
            Ok(()) => g.shell.banner.show("Photo saved", &file.display().to_string()),
            Err(e) => g.shell.banner.show("Photo failed", &e.to_string()),
        }
    }

    /// F9: writes `snapshots/<unix seconds>/` with the car's physics state, the recent inputs and a screenshot, for debugging.
    #[cfg(not(target_arch = "wasm32"))]
    fn save_snapshot(&mut self) {
        let (Some(p), Some(g)) = (&self.play, &self.gfx) else { return };
        let dir = std::path::PathBuf::from(format!("snapshots/{}", platform::now_ms() as u64 / 1000));
        let v = &p.game.car.vehicle;
        let mut state = format!("tick {}\ntransform {:?}\nlinear_velocity {:?}\nangular_velocity {:?}\nspin_angle {:?}\n", p.game.tick_no, v.transform, v.linear_velocity, v.angular_velocity, p.game.car.drivetrain.spin_angle);
        for (i, (params, wheel)) in v.params.iter().zip(&v.wheels).enumerate() {
            state += &format!("wheel {i} params {params:?}\nwheel {i} state {wheel:?}\n");
        }
        let inputs: String = p.log.iter().map(|t| t.0.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ") + "\n").collect();
        let png = {
            let rgba = pollster::block_on(g.world.renderer.read_color());
            crate::shot::encode_png(g.world.size.0, g.world.size.1, &rgba)
        };
        let frame = g.world.capture(&p.game, ((platform::now_ms() - self.start_ms) / 1000.0) as f32).to_string();
        let written = std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join("state.json"), frame))
            .and_then(|_| std::fs::write(dir.join("state.txt"), state))
            .and_then(|_| std::fs::write(dir.join("inputs.txt"), inputs))
            .and_then(|_| std::fs::write(dir.join("screenshot.png"), png));
        let Some(g) = &mut self.gfx else { return };
        match written {
            Ok(()) => {
                println!("snapshot saved to {}", dir.display());
                g.shell.banner.show("Snapshot saved", &dir.display().to_string());
            }
            Err(e) => {
                eprintln!("snapshot failed: {e}");
                g.shell.banner.show("Snapshot failed", &e.to_string());
            }
        }
    }

    fn finish(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(path), Some(g)) = (&self.opts.screenshot, &self.gfx) {
            let rgba = pollster::block_on(g.world.renderer.read_color());
            let png = crate::shot::encode_png(g.world.size.0, g.world.size.1, &rgba);
            match std::fs::write(path, png) {
                Ok(()) => println!("wrote {path}"),
                Err(e) => eprintln!("{path}: {e}"),
            }
        }
        if let Some(p) = &self.play {
            let v = &p.game.car.vehicle;
            println!("ticks {} speed {:.1} m/s at {:.1} {:.1} {:.1}", p.game.tick_no, v.linear_velocity.length(), v.transform.origin.x, v.transform.origin.y, v.transform.origin.z);
        }
    }

    /// Touch controls show while the player is using touch, and give way to keyboard or pad (and drop any held finger).
    fn touch_mode(&mut self, on: bool) {
        if let Some(g) = &mut self.gfx {
            if g.shell.touch.active && !on {
                g.shell.touch.clear();
            }
            g.shell.touch.active = on;
        }
    }

    /// Android takes the window's native surface away while the app is in the background, so a resume needs a fresh wgpu surface on it.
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

    /// `mobile_controls_force`: a left-click drag stands in for a finger, so the overlay can be tried on a desktop.
    fn mouse_forced(&self) -> bool {
        self.play.as_ref().is_some_and(|p| p.game.config.bool("mobile_controls_force"))
    }
}

impl Player {
    /// Left click is gas and right click brake while driving (a Steam Deck's triggers in its desktop layouts); they act as the pad triggers, so remapping applies.
    fn mouse_pedal(&mut self, trigger: &str, pressed: bool) {
        let driving = !self.mouse_forced() && self.gfx.as_ref().is_some_and(|g| g.shell.pedal_click(self.mouse_pos));
        if driving || !pressed {
            self.controls.pad_axis(trigger, pressed as u8 as f32);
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
        match &ev {
            DeviceEvent::Key { code, pressed } => {
                self.touch_mode(false);
                self.controls.key(code, *pressed);
                if *pressed && code == "F9" {
                    self.snapshot = true;
                }
            }
            DeviceEvent::Touch { id, kind, x, y } => {
                self.touch_mode(true);
                self.touch(*id, *kind, [*x, *y]);
            }
            DeviceEvent::MouseButton { button: Button::Right, pressed } => self.mouse_pedal("LeftTrigger", *pressed),
            DeviceEvent::MouseButton { button: Button::Left, pressed } => {
                self.mouse_pedal("RightTrigger", *pressed);
                self.mouse_down = *pressed;
                if self.mouse_forced() {
                    self.touch_mode(true);
                    self.touch(MOUSE_FINGER, if *pressed { TouchKind::Down } else { TouchKind::Up }, self.mouse_pos);
                }
            }
            DeviceEvent::MouseMove { x, y } => {
                self.mouse_pos = [*x, *y];
                if self.mouse_down && self.mouse_forced() {
                    self.touch(MOUSE_FINGER, TouchKind::Move, self.mouse_pos);
                }
                let dx = self.last_mouse_x.replace(*x).map_or(0.0, |last| (*x - last) as f64);
                if let Some(p) = &mut self.play {
                    p.game.look_mouse(dx, !cfg!(target_arch = "wasm32") || self.mouse_down);
                }
            }
            DeviceEvent::PadButton { button: b @ (PadButton::LeftTrigger | PadButton::RightTrigger), pressed, .. } => {
                self.controls.pad_axis(&format!("{b:?}"), *pressed as u8 as f32);
            }
            DeviceEvent::PadButton { button, pressed, .. } => {
                self.touch_mode(false);
                self.controls.pad_button(&format!("{button:?}"), *pressed);
            }
            DeviceEvent::PadAxis { axis, value, .. } => self.controls.pad_axis(&format!("{axis:?}"), *value),
            DeviceEvent::PadRawAxis { code, value, .. } => self.wheel.feed(code, *value),
            _ => {}
        }
        let Some(ev) = self.shell_event(&ev) else { return };
        if let (Some(g), Some(p)) = (&mut self.gfx, &mut self.play) {
            g.shell.input(&ev, &mut p.game);
        }
        let toggle = matches!(&ev, DeviceEvent::Key { code, pressed: true } if code == "F11");
        let asked = self.gfx.as_mut().and_then(|g| g.shell.take_fullscreen_request());
        let on = asked.or_else(|| toggle.then(|| self.window.as_ref().is_some_and(|w| w.fullscreen().is_none())));
        if let (Some(on), Some(w)) = (on, &self.window) {
            w.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
        }
    }

    fn lifecycle(&mut self, ev: Lifecycle) {
        if matches!(ev, Lifecycle::Resumed | Lifecycle::Shown) {
            self.persist.cloud.resume();
            if let Some(url) = platform::storage::take_launch_link() {
                self.persist.open_link(&url);
            }
        }
        if let (Lifecycle::FocusLost | Lifecycle::FocusGained, Some(g)) = (ev, &mut self.gfx) {
            g.shell.set_away(ev == Lifecycle::FocusLost);
        }
        if let (true, Some(g)) = (ev.should_flush(), &mut self.gfx) {
            g.shell.touch.clear();
        }
        if let (true, Some(p)) = (ev.should_flush(), &mut self.play) {
            self.persist.flush(&mut p.game, platform::now_ms() / 1000.0);
        }
    }

    fn resized(&mut self, width: u32, height: u32) {
        if let (Some(g), true) = (&mut self.gfx, width > 0 && height > 0) {
            render::present::configure(&g.gpu.adapter, &g.gpu.device, &g.surface, width, height);
            g.world.fit_window((width, height));
            g.present.set_source(&g.gpu.device, g.world.renderer.color_view());
            g.shell.set_window((width, height));
        }
    }

    fn runs_hidden(&self) -> bool {
        self.play.as_ref().is_some_and(|p| p.game.systems.lobby.is_some())
    }

    fn frame(&mut self) -> bool {
        if let (None, None, Some(window)) = (&self.gfx, &self.gfx_rx, self.window.clone()) {
            match startup_pending() {
                Some(Ok(false)) => return true,
                Some(Err(e)) => return fail(&e),
                _ => self.gfx_rx = Some(later(setup(window, self.opts.paths.clone(), self.opts.cam.clone(), self.start_car()))),
            }
        }
        if self.gfx.is_none() {
            match self.gfx_rx.as_ref().map(|rx| rx.try_recv()) {
                Some(Ok(Ok((g, sound)))) => {
                    self.gfx = Some(g);
                    self.sound = sound;
                    if let Some(size) = self.window.as_ref().map(|w| w.inner_size()) {
                        self.resized(size.width, size.height);
                    }
                }
                Some(Ok(Err(e))) => return fail(&e),
                _ => return true,
            }
        }
        self.sync_bindings();
        if let (Some(g), Some(w)) = (&mut self.gfx, &self.window) {
            g.shell.sync_fullscreen(w.fullscreen().is_some());
            g.shell.set_safe_area(platform::window::safe_area(w));
            g.shell.poll_paste();
            let want = g.shell.wants_keyboard(self.play.as_ref().map(|p| &p.game));
            if std::mem::replace(&mut self.keyboard_up, want) != want {
                platform::window::set_soft_keyboard(want);
            }
        }
        // The driver can't see the road behind the loading page.
        let input = Some(self.drive_input()).filter(|_| self.settling.is_none()).unwrap_or_default();
        if let Some(p) = &mut self.play {
            p.game.look_stick = self.controls.strength(LOOK_RIGHT) - self.controls.strength(LOOK_LEFT);
        }
        let edges = self.controls.take_frame_edges();
        let Some(gfx) = self.gfx.as_mut() else { return true };
        let now = platform::now_ms();
        let dt = ((now - self.last_ms) / 1000.0).min(0.25);
        self.last_ms = now;
        let seconds = ((now - self.start_ms) / 1000.0) as f32;
        let target = Some((&gfx.present, &gfx.surface));

        if self.play.is_none() {
            // The loading page gets two frames on screen before the (natively blocking) load starts.
            gfx.shell.prepare(&gfx.gpu, None, gfx.world.size, dt as f32, seconds);
            let shell = &gfx.shell;
            present::frame(&gfx.gpu, &mut gfx.world, None, target, seconds, &mut |p| shell.draw(p));
            platform::signal_ready();
            self.frame_no += 1;
            if self.frame_no >= 2 && self.game_rx.is_none() {
                let mut files = self.opts.files.clone();
                files.car = self.start_car();
                self.game_rx = Some(later(async move { game_loop::load_game(&files).await }));
            }
            match self.game_rx.as_ref().map(|rx| rx.try_recv()) {
                Some(Ok(Ok(game))) => self.start_play(game),
                Some(Ok(Err(e))) => return fail(&e),
                _ => {}
            }
            return true;
        }

        let play = self.play.as_mut().unwrap();
        play.input = neutral_while_paused(play.game.menu_up, input);
        if !play.game.menu_up {
            if let (true, Some(c)) = (edges.just_pressed(CYCLE_CAMERA), play.game.cameras.as_mut()) {
                let mode = c.cycle() as i64;
                play.game.profile.set_setting(game::camera::manager::SETTING_KEY, mode.into(), now / 1000.0);
            }
        }
        if let Some(eye) = gfx.shell.photo_eye(&play.game, gfx.world.clip) {
            gfx.world.eye = eye;
        }
        let size = gfx.world.size;
        let started = platform::now_ms();
        let (mut draw_ms, mut wait_ms) = (0.0, 0.0);
        game_loop::run_frame(&mut self.clock, dt, play, &mut |s| {
            gfx.shell.prepare(&gfx.gpu, s.game(), size, dt as f32, seconds);
            gfx.world.set_beam(gfx.shell.beam());
            gfx.world.set_arrow(s.game().and_then(|g| gfx.shell.arrow_rows(g)));
            if let Some(g) = s.game() {
                gfx.shell.sync_signs(g, &mut gfx.world);
                gfx.world.set_tape(&game::world_systems::run::game::tape_points(g), &game::world_systems::run::game::coin_points(g), seconds);
                let chevrons: Vec<_> = game::world_systems::run::game::racing_line_chevrons(g).into_iter().map(|c| render::props::Chevron { at: c.at, dir: c.dir, brake: c.brake }).collect();
                gfx.world.set_racing_line(&chevrons);
            }
            let shell = &gfx.shell;
            let at = platform::now_ms();
            wait_ms += present::frame(&gfx.gpu, &mut gfx.world, s.game(), target, seconds, &mut |p| shell.draw(p)).1;
            draw_ms += platform::now_ms() - at;
        });
        let frame_ms = platform::now_ms() - started;
        if self.opts.spikes && frame_ms > 25.0 {
            eprintln!("spike tick {} frame {:.1} ms (draw+present {:.1}, sim and prepare {:.1}))", play.game.tick_no, frame_ms, draw_ms, frame_ms - draw_ms);
        }
        gfx.world.renderer.stats_on = gfx.shell.perf_wants_stats();
        if gfx.world.renderer.stats_on {
            let building = play.game.stream_out.is_some().then_some(self.jobs.len());
            gfx.shell.feed_perf(gfx.world.renderer.poll_stats(), building, gfx.world.scenery_counts());
        }
        self.persist.frame(&mut play.game, now / 1000.0);
        gfx.shell.drive_cloud(&mut play.game, &mut self.persist);
        // After drive_cloud, so the main screen is already open when the loading page lifts; both count as menus.
        if let Some(sound) = &mut self.sound {
            let menu_open = play.game.menu_up || gfx.shell.is_loading();
            sound.frame(&mut play.game, Context { in_scene: true, menu_open, loading: false });
        }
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
        self.sync_multiplayer(now / 1000.0);
        self.pump_streaming();
        self.lift_loading_when_settled();
        if let Some(gfx) = &mut self.gfx {
            gfx.shell.feed_busy((platform::now_ms() - now - wait_ms) as f32);
        }
        if std::mem::take(&mut self.snapshot) {
            self.save_snapshot();
        }
        if gfx_shot(&mut self.gfx) {
            self.save_photo();
        }
        self.frame_no += 1;
        if self.opts.frames > 0 && self.frame_no >= self.opts.frames {
            self.finish();
            return false;
        }
        true
    }
}

/// Opens the window and plays until it is closed (or `opts.frames` frames have run).
pub fn run(opts: PlayOptions) -> Result<(), String> {
    let fullscreen = !opts.windowed && opts.frames == 0;
    let player = Player {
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
        preview_failed: vec![],
        gfx: None,
        play: None,
        sound: None,
        clock: Clock::default(),
        controls: Input::new(&Remap::default()),
        wheel: game::input::wheel::Wheel::new(Storage::new(platform::storage::godot_user_dir()).get(game::input::wheel::WHEEL_FILE).and_then(|s| game::input::wheel::WheelConfig::from_json(&s)).unwrap_or_default()),
        bound: None,
        mouse_pos: [0.0; 2],
        last_mouse_x: None,
        mouse_down: false,
        look_touch: None,
        jobs: Vec::new(),
        frame_no: 0,
        last_ms: 0.0,
        start_ms: 0.0,
        snapshot: false,
        keyboard_up: false,
        persist: Persist::new(
            Rc::new(PlatformStore(Storage::new(platform::storage::godot_user_dir()))),
            Rc::new(HttpTransport),
            game::cloud::codec::Config::new(cfg!(target_arch = "wasm32"), std::env::consts::OS, cfg!(any(target_os = "ios", target_os = "android"))).with_emulators_from_env(),
        ),
    };
    window::run(player, WindowConfig { title: "Tappa".into(), width: 960, height: 720, fullscreen })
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
