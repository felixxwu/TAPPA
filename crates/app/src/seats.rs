//! Split screen: every extra local player is a full game of their own (world, HUD, menus) joined to the host's lobby in-process, and the window shows them side by side.

use crate::game_loop::{self, Clock, GameFiles, Sim};
use crate::multiplayer::Mp;
use crate::play::{later, Play};
use crate::shell::Shell;
use crate::viewer::{self, Inputs, Paths, World};
use game::input::actions::Input;
use game::input::remap::Remap;
use game::input::{ACCELERATE, BRAKE_REVERSE, CYCLE_CAMERA, HANDBRAKE, LOOK_LEFT, LOOK_RIGHT, NITROUS, RESET_TO_ROAD, SHIFT_DOWN, SHIFT_UP, STEER_LEFT, STEER_RIGHT};
use game::tick::TickInput;
use game::Game;
use platform::input::{DeviceEvent, PadButton};
use platform::{Job, Workers};
use render::car::CarSource;
use render::present::Present;
use render::Gpu;
use std::sync::mpsc::Receiver;
use terrain::planner::JobId;
use terrain::Chunk;

pub const MAX_SEATS: usize = game::world_systems::run::lobby::MAX_PLAYERS - 1;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Device {
    Keyboard,
    Pad(usize),
}

impl Device {
    pub fn of(ev: &DeviceEvent) -> Option<Device> {
        match ev {
            DeviceEvent::Key { .. } => Some(Device::Keyboard),
            DeviceEvent::PadButton { pad, .. } | DeviceEvent::PadAxis { pad, .. } | DeviceEvent::PadRawButton { pad, .. } | DeviceEvent::PadRawAxis { pad, .. } => Some(Device::Pad(*pad)),
            _ => None,
        }
    }

    pub fn label(self) -> String {
        match self {
            Device::Keyboard => "Keyboard".into(),
            Device::Pad(n) => format!("Controller {}", n + 1),
        }
    }
}

pub type CarLoad = Option<(String, Receiver<Result<(CarSource, Option<config::CarSetup>), String>>)>;
pub type SourceLoad = Option<(String, Receiver<Result<CarSource, String>>)>;

pub fn pane_rects(count: usize, window: (u32, u32)) -> Vec<[u32; 4]> {
    let (w, h) = window;
    let (cols, rows) = match count {
        0 | 1 => (1, 1),
        2 => (2, 1),
        _ => (2, 2),
    };
    let (cw, ch) = (w / cols, h / rows);
    (0..count.max(1) as u32).map(|i| [i % cols * cw, i / cols * ch, cw, ch]).collect()
}

pub struct SeatParts {
    inputs: Inputs,
    game: Game,
    font: ui::FontMetrics,
}

pub fn load_parts(paths: Paths, files: GameFiles, car: String) -> Receiver<Result<SeatParts, String>> {
    later(async move {
        let files = GameFiles { car: Some(car.clone()), ..files };
        let (inputs, font) = platform::join2(platform::join2(viewer::load_car_as(&paths, Some(&car)), game_loop::load_game(&files)), crate::shell::load_font(&paths.assets)).await;
        let (inputs, game) = inputs;
        Ok(SeatParts { inputs: inputs?, game: game?, font: font? })
    })
}

pub struct Seat {
    pub id: String,
    pub device: Device,
    pub play: Play,
    pub world: World,
    pub shell: Shell,
    pub present: Present,
    pub controls: Input,
    pub clock: Clock,
    pub mp: Mp,
    car_id: String,
    car_rx: CarLoad,
    ghost_id: String,
    ghost_rx: SourceLoad,
    preview_rx: SourceLoad,
    preview_failed: Vec<String>,
    jobs: Vec<Job<(JobId, Chunk)>>,
}

impl Seat {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, parts: SeatParts, id: String, device: Device, car: &str, rect: [u32; 4], cache: Option<std::sync::Arc<terrain::cache::ChunkCache>>) -> Result<Seat, String> {
        let SeatParts { inputs, mut game, font } = parts;
        if let (Some(c), Some(st)) = (cache, game.streamer.as_ref()) {
            st.terrain.use_cache(c);
        }
        let mut world = World::new(gpu, inputs, 0, 0)?;
        let window = (rect[2], rect[3]);
        world.fit_window(window);
        let present = Present::new(&gpu.device, world.renderer.color_view(), format);
        let mut shell = Shell::with_font(gpu, font);
        shell.attach_surface(gpu, format);
        shell.set_window(window);
        game.pose_feed = false;
        game.replay = None;
        game.systems.launch_seed = platform::now_ms() as u64;
        game.stream_out = Some(Vec::new());
        game.systems.can_quit = false;
        game.systems.can_multiplayer = false;
        game.systems.local_seat = true;
        game::persist::start_guest(&mut game);
        game.respawn_at_spawn();
        game.set_yard(world.yard().to_vec());
        world.settle_game(gpu, &game);
        let mp = Mp::local(&id);
        Ok(Seat {
            id,
            device,
            play: Play::new(game),
            world,
            shell,
            present,
            controls: Input::new(&Remap::default()),
            clock: Clock::default(),
            mp,
            car_id: car.to_string(),
            car_rx: None,
            ghost_id: String::new(),
            ghost_rx: None,
            preview_rx: None,
            preview_failed: Vec::new(),
            jobs: Vec::new(),
        })
    }

    pub fn resize(&mut self, gpu: &Gpu, rect: [u32; 4]) {
        let window = (rect[2].max(1), rect[3].max(1));
        self.world.fit_window(window);
        self.present.set_source(&gpu.device, self.world.renderer.color_view());
        self.shell.set_window(window);
    }

    pub fn owns(&self, ev: &DeviceEvent) -> bool {
        Device::of(ev) == Some(self.device)
    }

    pub fn input(&mut self, ev: &DeviceEvent) {
        match ev {
            DeviceEvent::PadButton { button: b @ (PadButton::LeftTrigger | PadButton::RightTrigger), pressed, .. } => self.controls.pad_axis(&format!("{b:?}"), *pressed as u8 as f32),
            DeviceEvent::PadButton { button, pressed, .. } => self.controls.pad_button(&format!("{button:?}"), *pressed),
            DeviceEvent::PadAxis { axis, value, .. } => self.controls.pad_axis(&format!("{axis:?}"), *value),
            DeviceEvent::Key { code, pressed } => self.controls.key(code, *pressed),
            _ => {}
        }
        self.shell.input(ev, &mut self.play.game);
    }

    pub fn drive_input(&mut self) -> TickInput {
        let c = &self.controls;
        let s = [c.strength(ACCELERATE), c.strength(BRAKE_REVERSE), c.strength(STEER_LEFT), c.strength(STEER_RIGHT), c.strength(HANDBRAKE), c.strength(SHIFT_UP), c.strength(SHIFT_DOWN), c.strength(NITROUS), 0.0, 0.0];
        let edges = self.controls.take_tick_edges();
        let pressed: Vec<usize> = [(RESET_TO_ROAD, game::tick::TICK_RESET), (SHIFT_UP, game::tick::TICK_SHIFT_UP), (SHIFT_DOWN, game::tick::TICK_SHIFT_DOWN)].into_iter().filter(|(a, _)| edges.just_pressed(*a)).map(|(_, bit)| bit).collect();
        TickInput::pack(&s, &pressed)
    }

    pub fn frame(&mut self, gpu: &Gpu, dt_s: f64, seconds: f32) {
        let input = self.drive_input();
        let play = &mut self.play;
        play.input = if play.game.menu_up { TickInput::default() } else { input };
        play.game.look_stick = self.controls.strength(LOOK_RIGHT) - self.controls.strength(LOOK_LEFT);
        let edges = self.controls.take_frame_edges();
        if let (true, false, Some(c)) = (edges.just_pressed(CYCLE_CAMERA), play.game.menu_up, play.game.cameras.as_mut()) {
            let mode = c.cycle() as i64;
            play.game.profile.set_setting(game::camera::manager::SETTING_KEY, mode.into(), platform::now_ms() / 1000.0);
        }
        let (world, shell) = (&mut self.world, &mut self.shell);
        let size = world.size;
        game_loop::run_frame(&mut self.clock, dt_s, play, &mut |s| {
            shell.prepare(gpu, s.game(), size, dt_s as f32, seconds);
            world.alpha = s.alpha as f32;
            world.set_beam(shell.beam());
            world.set_arrow(s.game().and_then(|g| shell.arrow_rows(g)));
            if let Some(g) = s.game() {
                shell.sync_signs(g, world);
                world.set_tape(&game::world_systems::run::game::tape_points(g), &game::world_systems::run::game::coin_points(g), seconds);
                let chevrons: Vec<_> = game::world_systems::run::game::racing_line_chevrons(g).into_iter().map(|c| render::props::Chevron { at: c.at, dir: c.dir, brake: c.brake }).collect();
                world.set_racing_line(&chevrons);
            }
        });
    }

    pub fn sync(&mut self, gpu: &Gpu, paths: &Paths, now_s: f64) {
        self.play.game.systems.net_now = now_s;
        self.mp.sync_players(&self.play.game, &mut self.world, paths);
        sync_car(&mut self.play.game, &mut self.world, &mut self.car_id, &mut self.car_rx, paths);
        sync_ghost(&self.play.game, &mut self.world, &mut self.ghost_id, &mut self.ghost_rx, paths);
        sync_previews(gpu, &mut self.shell, &mut self.preview_rx, &mut self.preview_failed, paths);
        pump_streaming(&mut self.play.game, &mut self.jobs);
    }
}

pub fn cycle_car(game: &mut Game, step: isize) {
    let ids: Vec<String> = game.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str)).map(String::from).collect();
    if ids.is_empty() {
        return;
    }
    let at = ids.iter().position(|i| *i == game::fitting::car_id(game)).unwrap_or(0) as isize;
    let next = (at + step).rem_euclid(ids.len() as isize) as usize;
    game::fitting::switch_to(game, &ids[next]);
}

pub fn sync_car(game: &mut Game, world: &mut World, car_id: &mut String, car_rx: &mut CarLoad, paths: &Paths) {
    let want = game::fitting::drawn_car(game);
    let car_of = |model: &str| model.split('+').next().unwrap_or_default().to_string();
    if let Some((id, rx)) = car_rx.as_ref() {
        let Ok(done) = rx.try_recv() else { return };
        let id = id.clone();
        *car_rx = None;
        match done {
            Ok((src, setup)) if id == want => {
                if let Err(e) = world.set_car_source(src) {
                    eprintln!("car {id}: {e}");
                }
                if let Some(setup) = setup {
                    game.swap_car(&setup);
                }
                *car_id = id;
            }
            Ok(_) => {}
            Err(e) => {
                eprintln!("car {id}: {e}");
                if id == want {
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

pub fn sync_ghost(game: &Game, world: &mut World, ghost_id: &mut String, ghost_rx: &mut SourceLoad, paths: &Paths) {
    let want = game::world_systems::run::game::ghost_car(game).unwrap_or("").to_string();
    if let Some((id, rx)) = ghost_rx.as_ref() {
        let Ok(done) = rx.try_recv() else { return };
        let id = id.clone();
        *ghost_rx = None;
        if let Err(e) = done.and_then(|src| world.set_ghost_source(Some(&src))) {
            eprintln!("ghost car {id}: {e}");
        }
        *ghost_id = id;
    } else if !want.is_empty() && want != *ghost_id {
        let paths = paths.clone();
        let id = want.clone();
        *ghost_rx = Some((want, later(async move { viewer::load_car_source(&paths, &id).await })));
    }
}

pub fn sync_previews(gpu: &Gpu, shell: &mut Shell, preview_rx: &mut SourceLoad, failed: &mut Vec<String>, paths: &Paths) {
    if let Some((id, rx)) = preview_rx.as_ref() {
        let Ok(done) = rx.try_recv() else { return };
        let id = id.clone();
        *preview_rx = None;
        if let Err(e) = done.and_then(|src| shell.add_preview(gpu, &id, &src)) {
            eprintln!("car preview {id}: {e}");
            failed.push(id);
        }
    } else if let Some(id) = shell.missing_previews().into_iter().find(|id| !failed.contains(id)) {
        let paths = paths.clone();
        let want = id.clone();
        *preview_rx = Some((id, later(async move { viewer::load_car_source(&paths, &want).await })));
    }
}

pub fn pump_streaming(game: &mut Game, jobs: &mut Vec<Job<(JobId, Chunk)>>) {
    let terrain = game.streamer.as_ref().map(|s| s.terrain.clone());
    if let (Some(out), Some(t)) = (game.stream_out.as_mut(), terrain) {
        for w in out.drain(..) {
            let t = t.clone();
            jobs.push(Workers::spawn(move || w.run(&t)));
        }
    }
    let done = &mut game.stream_done;
    jobs.retain(|j| match j.try_take() {
        Some(r) => {
            done.push(r);
            false
        }
        None => true,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_player_fills_the_window() {
        assert_eq!(pane_rects(1, (1280, 720)), [[0, 0, 1280, 720]]);
    }

    #[test]
    fn two_players_share_it_side_by_side() {
        assert_eq!(pane_rects(2, (1280, 720)), [[0, 0, 640, 720], [640, 0, 640, 720]]);
    }

    #[test]
    fn three_and_four_players_get_quadrants() {
        let r = pane_rects(4, (1280, 720));
        assert_eq!(r, [[0, 0, 640, 360], [640, 0, 640, 360], [0, 360, 640, 360], [640, 360, 640, 360]]);
        assert_eq!(pane_rects(3, (1280, 720)), r[..3]);
    }

    #[test]
    fn no_pane_leaves_the_window() {
        for n in 1..=4 {
            for r in pane_rects(n, (1001, 563)) {
                assert!(r[0] + r[2] <= 1001 && r[1] + r[3] <= 563);
            }
        }
    }
}
