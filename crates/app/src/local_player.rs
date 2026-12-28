//! One player on this machine: their game, controls, connection and the downloads in progress for them.

use crate::game_loop::{self, Clock};
use crate::multiplayer::Mp;
use crate::play::{later, shell_event, Play};
use crate::seats::Device;
use crate::shell::Shell;
use crate::viewer::{self, Paths, World};
use game::input::actions::Input;
use game::input::remap::{bindings_from_json, Remap, SETTING_KEY as BINDINGS_KEY};
use game::input::wheel::apply_pedal_deadzone;
use game::input::{ACCELERATE, BRAKE_REVERSE, CYCLE_CAMERA, HANDBRAKE, NITROUS, PAUSE, RESET_TO_ROAD, SHIFT_DOWN, SHIFT_UP, STEER_LEFT, STEER_RIGHT};
use game::tick::{TickInput, TICK_RESET, TICK_SHIFT_DOWN, TICK_SHIFT_UP};
use game::Game;
use platform::input::DeviceEvent;
use platform::{Job, Workers};
use render::car::CarSource;
use render::present::Present;
use render::Gpu;
use std::sync::mpsc::Receiver;
use game::build_jobs::Done;

type CarLoad = Option<(String, Receiver<Result<(CarSource, Option<config::CarSetup>), String>>)>;
type SourceLoad = Option<(String, Receiver<Result<CarSource, String>>)>;

pub struct View {
    pub world: World,
    pub shell: Shell,
    pub present: Present,
}

impl View {
    pub fn fit(&mut self, gpu: &Gpu, window: (u32, u32)) {
        self.world.fit_window(window);
        self.present.set_source(&gpu.device, self.world.renderer.color_view(), self.world.size);
        self.shell.set_window(window);
    }

    fn prepare(&mut self, gpu: &Gpu, play: &Play, dt_s: f32, seconds: f32) {
        let View { world, shell, present } = self;
        let game = &play.game;
        shell.show_photos(gpu, world.photos.taken(), world.renderer.photos());
        shell.prepare(gpu, Some(game), world.size, dt_s, seconds);
        world.alpha = play.alpha as f32;
        world.mirror_away = shell.mirror_away();
        world.set_beam(shell.beam());
        world.set_arrow(shell.arrow_rows(game));
        shell.sync_signs(game, world);
        world.set_tape(&game::world_systems::run::game::tape_points(game), &game::world_systems::run::game::coin_points(game), seconds);
        let chevrons: Vec<_> = game::world_systems::run::game::racing_line_chevrons(game).into_iter().map(|c| render::props::Chevron { at: c.at, dir: c.dir, brake: c.brake }).collect();
        world.set_racing_line(&chevrons);
        present.soft = shell.softens_world();
    }
}

pub struct LocalPlayer {
    pub play: Option<Play>,
    pub view: Option<View>,
    pub device: Option<Device>,
    pub controls: Input,
    pub clock: Clock,
    pub mp: Mp,
    pub car_id: String,
    pub jobs: Vec<Job<Done>>,
    car_rx: CarLoad,
    ghost_id: String,
    ghost_rx: SourceLoad,
    preview_rx: SourceLoad,
    preview_failed: Vec<String>,
    bound: Option<serde_json::Value>,
}

pub struct Heard {
    pub for_menus: Option<DeviceEvent>,
    pub axis_pushed: bool,
}

#[derive(Clone, Copy, Default)]
pub struct ExtraInput {
    pub throttle: f32,
    pub brake: f32,
    pub steer: f32,
    pub steers_alone: bool,
    pub handbrake: f32,
    pub nitrous: f32,
    pub clutch: f32,
    pub pedal_deadzone: f32,
}

impl Default for LocalPlayer {
    fn default() -> LocalPlayer {
        LocalPlayer {
            play: None,
            view: None,
            device: None,
            controls: Input::new(&Remap::default()),
            clock: Clock::default(),
            mp: Mp::default(),
            car_id: String::new(),
            jobs: Vec::new(),
            car_rx: None,
            ghost_id: String::new(),
            ghost_rx: None,
            preview_rx: None,
            preview_failed: Vec::new(),
            bound: None,
        }
    }
}

impl LocalPlayer {
    pub fn guest(id: &str, device: Device, game: Game, view: Option<View>, car_id: &str) -> LocalPlayer {
        LocalPlayer { play: Some(Play::new(game)), view, device: Some(device), mp: Mp::local(id), car_id: car_id.to_string(), ..LocalPlayer::default() }
    }

    pub fn game(&self) -> Option<&Game> {
        self.play.as_ref().map(|p| &p.game)
    }

    pub fn game_mut(&mut self) -> Option<&mut Game> {
        self.play.as_mut().map(|p| &mut p.game)
    }

    pub fn sync_bindings(&mut self, keyboard_shared: bool) {
        let Some(play) = &self.play else { return };
        let half_keyboard = keyboard_shared && self.device.is_some_and(Device::is_keyboard);
        let saved = play.game.profile.get_setting(BINDINGS_KEY).filter(|_| !half_keyboard);
        if saved != self.bound.as_ref() {
            self.bound = saved.cloned();
            self.controls.set_bindings(&Remap::new(saved.map(bindings_from_json).unwrap_or_default()));
        }
    }

    pub fn hear(&mut self, ev: &DeviceEvent) -> Heard {
        let edges = match ev {
            DeviceEvent::Key { code, pressed } => {
                self.controls.key(code, *pressed);
                None
            }
            DeviceEvent::PadButton { button, pressed, .. } => {
                self.controls.pad_button(&format!("{button:?}"), *pressed);
                None
            }
            DeviceEvent::PadAxis { axis, value, .. } => Some(self.controls.pad_axis(&format!("{axis:?}"), *value)),
            _ => None,
        };
        let menu_up = self.game().is_none_or(|g| g.menu_up);
        let pause_pulled = edges.as_ref().is_some_and(|e| e.just_pressed(PAUSE));
        Heard { for_menus: shell_event(&self.controls, menu_up, pause_pulled, ev), axis_pushed: edges.is_some_and(|e| e.any_pressed()) }
    }

    pub fn drive_input(&mut self, extra: ExtraInput) -> TickInput {
        let c = &self.controls;
        let own = |action: usize| if extra.steers_alone { 0.0 } else { c.strength(action) };
        let strengths = [
            apply_pedal_deadzone(c.strength(ACCELERATE).max(extra.throttle), extra.pedal_deadzone),
            apply_pedal_deadzone(c.strength(BRAKE_REVERSE).max(extra.brake), extra.pedal_deadzone),
            own(STEER_LEFT).max(-extra.steer),
            own(STEER_RIGHT).max(extra.steer),
            c.strength(HANDBRAKE).max(extra.handbrake),
            c.strength(SHIFT_UP),
            c.strength(SHIFT_DOWN),
            c.strength(NITROUS).max(extra.nitrous),
            0.0,
            extra.clutch,
        ];
        let edges = self.controls.take_tick_edges();
        let taps = [(RESET_TO_ROAD, TICK_RESET), (SHIFT_UP, TICK_SHIFT_UP), (SHIFT_DOWN, TICK_SHIFT_DOWN)];
        let pressed: Vec<usize> = taps.into_iter().filter(|(action, _)| edges.just_pressed(*action)).map(|(_, bit)| bit).collect();
        let fitted = self.game().is_some_and(|g| g.car.drivetrain.engine.config.has_nitrous());
        TickInput::pack(&strengths, &pressed).with_nitrous_throttle(fitted)
    }

    pub fn take_input(&mut self, input: TickInput) {
        let edges = self.controls.take_frame_edges();
        let Some(play) = &mut self.play else { return };
        play.take_input(input);
        play.game.look_stick = self.controls.look();
        if edges.just_pressed(CYCLE_CAMERA) {
            play.game.cycle_camera(platform::now_ms() / 1000.0);
        }
    }

    pub fn step(&mut self, gpu: &Gpu, dt: f64, seconds: f32, shown: &mut dyn FnMut(&Play, &mut View)) {
        let (Some(play), Some(view)) = (&mut self.play, &mut self.view) else { return };
        game_loop::run_frame(&mut self.clock, dt, play, &mut |s| {
            view.prepare(gpu, s, dt as f32, seconds);
            shown(s, view);
        });
    }

    pub fn draw(&mut self, seconds: f32, enc: &mut wgpu::CommandEncoder) {
        let (Some(play), Some(view)) = (&self.play, &mut self.view) else { return };
        view.world.draw_game(&play.game, seconds, enc);
    }

    pub fn sync_players(&mut self, paths: &Paths) {
        let (Some(play), Some(view)) = (&self.play, &mut self.view) else { return };
        self.mp.sync_players(&play.game, &mut view.world, paths);
    }

    pub fn sync_loads(&mut self, gpu: &Gpu, paths: &Paths) {
        let (Some(play), Some(View { world, shell, .. })) = (&mut self.play, &mut self.view) else { return };
        sync_car(&mut play.game, world, &mut self.car_id, &mut self.car_rx, paths);
        sync_ghost(&play.game, world, &mut self.ghost_id, &mut self.ghost_rx, paths);
        sync_previews(gpu, shell, &mut self.preview_rx, &mut self.preview_failed, paths);
    }

    pub fn pump_streaming(&mut self) {
        let Some(play) = &mut self.play else { return };
        pump_streaming(&mut play.game, &mut self.jobs);
    }
}

fn sync_car(game: &mut Game, world: &mut World, car_id: &mut String, car_rx: &mut CarLoad, paths: &Paths) {
    let want = game::fitting::drawn_car(game);
    let car_of = |model: &str| game::fitting::car_in_model_key(model).to_string();
    if let Some((id, rx)) = car_rx.as_ref() {
        let Ok(done) = rx.try_recv() else { return };
        let id = id.clone();
        *car_rx = None;
        match done {
            Ok((src, setup)) if id == want => {
                if let Err(e) = world.set_car_source(src) {
                    platform::warn(&format!("car {id}: {e}"));
                }
                if let Some(setup) = setup {
                    game.swap_car(&setup);
                }
                *car_id = id;
            }
            Ok(_) => {}
            Err(e) => {
                platform::warn(&format!("car {id}: {e}"));
                if car_of(&id) == car_of(car_id) {
                    *car_id = id;
                } else if id == want {
                    game::fitting::switch_to(game, &car_of(car_id));
                }
            }
        }
    } else if !want.is_empty() && want != *car_id {
        let paths = paths.clone();
        let model = want.clone();
        let id = Some(car_of(&want)).filter(|id| *id != car_of(car_id));
        *car_rx = Some((want, later(async move {
            let setup = match id {
                Some(id) => Some(game_loop::load_setup(&id)?),
                None => None,
            };
            Ok((viewer::load_car_source(&paths, &model).await?, setup))
        })));
    }
}

fn sync_ghost(game: &Game, world: &mut World, ghost_id: &mut String, ghost_rx: &mut SourceLoad, paths: &Paths) {
    let want = game::world_systems::run::game::ghost_car(game).unwrap_or("").to_string();
    if let Some((id, rx)) = ghost_rx.as_ref() {
        let Ok(done) = rx.try_recv() else { return };
        let id = id.clone();
        *ghost_rx = None;
        if let Err(e) = done.and_then(|src| world.set_ghost_source(Some(&src))) {
            platform::warn(&format!("ghost car {id}: {e}"));
            let _ = world.set_ghost_source(None);
        }
        *ghost_id = id;
    } else if !want.is_empty() && want != *ghost_id {
        let paths = paths.clone();
        let id = want.clone();
        *ghost_rx = Some((want, later(async move { viewer::load_car_source(&paths, &id).await })));
    }
}

fn sync_previews(gpu: &Gpu, shell: &mut Shell, preview_rx: &mut SourceLoad, failed: &mut Vec<String>, paths: &Paths) {
    if let Some((id, rx)) = preview_rx.as_ref() {
        let Ok(done) = rx.try_recv() else { return };
        let id = id.clone();
        *preview_rx = None;
        if let Err(e) = done.and_then(|src| shell.add_preview(gpu, &id, &src)) {
            platform::warn(&format!("car preview {id}: {e}"));
            failed.push(id);
        }
    } else if let Some(id) = shell.missing_previews().into_iter().find(|id| !failed.contains(id)) {
        let paths = paths.clone();
        let want = id.clone();
        *preview_rx = Some((id, later(async move { viewer::load_car_source(&paths, &want).await })));
    }
}

fn pump_streaming(game: &mut Game, jobs: &mut Vec<Job<Done>>) {
    let terrain = game.streamer.as_ref().map(|s| s.terrain.clone());
    if let (Some(out), Some(t)) = (game.stream_out.as_mut(), terrain) {
        for w in out.drain(..) {
            let t = t.clone();
            jobs.push(Workers::spawn(move || w.run(&t)));
        }
    }
    let done = &mut game.stream_done;
    jobs.retain(|j| match j.try_take() {
        Some(Ok(r)) => {
            done.push(r);
            false
        }
        Some(Err(e)) => {
            platform::warn(&format!("building the world round the car: {e}"));
            false
        }
        None => true,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_loop::GameFiles;

    #[test]
    fn an_upgraded_look_that_fails_to_download_costs_no_upgrades() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
        let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
        let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
        let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
        let car = game::fitting::car_id(&game);
        let Some(inputs) = assets::testing::or_skip(pollster::block_on(viewer::load_car_as(&paths, Some(&car)))) else { return };
        let mut world = World::new(&gpu, inputs, 64, 64).unwrap();
        game::fitting::switch_to(&mut game, &car);
        game.profile.owned = game::fitting::with_part(&game.profile.owned, "drivetrain:1", 1);
        game::fitting::apply(&mut game);
        let owned = game.profile.owned.clone();
        let offline = Paths { assets: "no/such/folder".into(), ..paths };
        let (mut car_id, mut car_rx) = (car, None);
        sync_car(&mut game, &mut world, &mut car_id, &mut car_rx, &offline);
        assert!(car_rx.is_some(), "the converted car has its own model");
        while car_rx.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(1));
            sync_car(&mut game, &mut world, &mut car_id, &mut car_rx, &offline);
        }
        assert_eq!(game.profile.owned, owned);
        sync_car(&mut game, &mut world, &mut car_id, &mut car_rx, &offline);
        assert!(car_rx.is_none(), "a failed download is not asked for again every frame");
    }

    #[test]
    fn a_car_and_a_season_changed_after_the_load_are_both_drawn() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
        let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
        let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
        let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
        let car = game::fitting::car_id(&game);
        let Some(inputs) = assets::testing::or_skip(pollster::block_on(viewer::load_car_as(&paths, Some(&car)))) else { return };
        let mut world = World::new(&gpu, inputs, 160, 90).unwrap();
        world.cam = Some("side".into());
        let picture = |world: &mut World, game: &Game| {
            world.settle_game(&gpu, game);
            pollster::block_on(world.renderer.read_color())
        };
        let first = picture(&mut world, &game);
        let other = game.catalogue.cars.iter().filter_map(|c| c.get("id")?.as_str()).find(|id| *id != car).unwrap().to_string();
        game::fitting::switch_to(&mut game, &other);
        let (mut car_id, mut car_rx) = (car, None);
        while car_id != other {
            sync_car(&mut game, &mut world, &mut car_id, &mut car_rx, &paths);
            assert_eq!(game::fitting::drawn_car(&game), other, "the swap was given up");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let swapped = picture(&mut world, &game);
        assert_ne!(first, swapped, "the other car looks different");
        game.show_weather("snow");
        assert_ne!(swapped, picture(&mut world, &game), "snow changes the ground, trees and sky");
    }
}

#[cfg(test)]
mod drive_input_tests {
    use super::*;

    fn steering(extra: ExtraInput) -> [f32; 2] {
        let mut player = LocalPlayer::default();
        player.controls.key("KeyA", true);
        let slots = player.drive_input(extra).0;
        [slots[2], slots[3]]
    }

    #[test]
    fn a_finger_steers_beside_the_keys_and_a_wheel_steers_instead_of_them() {
        assert_eq!(steering(ExtraInput::default()), [1.0, 0.0]);
        assert_eq!(steering(ExtraInput { steer: 0.5, ..ExtraInput::default() }), [1.0, 0.5]);
        assert_eq!(steering(ExtraInput { steer: 0.5, steers_alone: true, ..ExtraInput::default() }), [0.0, 0.5]);
        assert_eq!(steering(ExtraInput { steer: -0.5, steers_alone: true, ..ExtraInput::default() }), [0.5, 0.0]);
    }

    #[test]
    fn the_harder_of_two_pedals_counts_and_a_resting_one_reads_nothing() {
        let mut player = LocalPlayer::default();
        let drive = |player: &mut LocalPlayer, throttle| player.drive_input(ExtraInput { throttle, pedal_deadzone: 0.1, ..ExtraInput::default() }).0[0];
        assert_eq!(drive(&mut player, 0.05), 0.0);
        assert!((drive(&mut player, 0.55) - 0.5).abs() < 1e-6);
        player.controls.key("KeyW", true);
        assert_eq!(drive(&mut player, 0.55), 1.0);
    }

    #[test]
    fn the_camera_button_moves_on_one_camera_a_press_and_the_look_stick_reaches_the_game() {
        use game::camera::manager::{CameraManager, Mode};
        let mut game = crate::play::test_game();
        game.cameras = Some(CameraManager::new(&config::Config::defaults(), None));
        let mut player = LocalPlayer::guest("local2", Device::Keyboard, game, None, "");
        player.controls.key("KeyC", true);
        player.controls.pad_axis("RightX", -1.0);
        for _ in 0..3 {
            player.take_input(TickInput::default());
        }
        let game = player.game().unwrap();
        assert_eq!(game.cameras.as_ref().unwrap().mode(), Mode::Bonnet);
        assert_eq!(game.look_stick, Some(std::f32::consts::FRAC_PI_2));
        player.controls.pad_axis("RightX", 0.0);
        player.take_input(TickInput::default());
        assert_eq!(player.game().unwrap().look_stick, None);
    }
}
