//! Split screen: every extra local player is a full game of their own (world, HUD, menus) joined to the host's lobby in-process, and the window shows them side by side.

use crate::game_loop::{self, GameFiles, Level};
use crate::local_player::LocalPlayer;
use crate::play::{later, shell_event, Play};
use crate::shell::Shell;
use crate::viewer::{self, Inputs, Paths, World};
use game::input::wheel::Wheel;
use game::input::{ACCELERATE, BRAKE_REVERSE, CYCLE_CAMERA, HANDBRAKE, LOOK_LEFT, LOOK_RIGHT, NITROUS, PAUSE, RESET_TO_ROAD, SHIFT_DOWN, SHIFT_UP, STEER_LEFT, STEER_RIGHT};
use game::tick::TickInput;
use game::Game;
use platform::input::{DeviceEvent, PadButton};
use render::present::Present;
use render::Gpu;
use std::sync::mpsc::Receiver;

pub const MAX_SEATS: usize = game::world_systems::run::lobby::MAX_LOCAL_PLAYERS - 1;

pub fn can_add_seat(local_seats: usize, lobby_count: Option<usize>) -> bool {
    local_seats < MAX_SEATS && lobby_count.is_none_or(|n| n < game::world_systems::run::lobby::MAX_PLAYERS)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Device {
    Keyboard,
    KeyboardLeft,
    Pad(usize),
}

const LEFT_HALF: [&str; 12] = ["KeyW", "KeyA", "KeyS", "KeyD", "Space", "ShiftLeft", "KeyQ", "KeyX", "KeyC", "KeyR", "KeyE", "Escape"];
const RIGHT_HALF_MEANS: [(&str, &str); 7] = [("Slash", "Space"), ("Period", "ShiftLeft"), ("Semicolon", "KeyQ"), ("Quote", "KeyX"), ("KeyL", "KeyC"), ("KeyP", "KeyR"), ("Backspace", "Escape")];

pub fn source(ev: &DeviceEvent, shared: bool) -> Option<Device> {
    match ev {
        DeviceEvent::Key { code, .. } if shared && LEFT_HALF.contains(&code.as_str()) => Some(Device::KeyboardLeft),
        _ => Device::of(ev),
    }
}

pub fn right_half_key(ev: DeviceEvent, typing: bool) -> Option<DeviceEvent> {
    let DeviceEvent::Key { code, pressed } = ev else { return Some(ev) };
    if code == "ShiftRight" {
        return None;
    }
    let means = RIGHT_HALF_MEANS.iter().find(|(from, _)| *from == code && !(typing && code == "Backspace"));
    Some(DeviceEvent::Key { code: means.map_or(code, |(_, to)| (*to).into()), pressed })
}

impl Device {
    pub fn of(ev: &DeviceEvent) -> Option<Device> {
        match ev {
            DeviceEvent::Key { .. } | DeviceEvent::Text(_) => Some(Device::Keyboard),
            DeviceEvent::PadButton { pad, .. } | DeviceEvent::PadAxis { pad, .. } | DeviceEvent::PadRawButton { pad, .. } | DeviceEvent::PadRawAxis { pad, .. } => Some(Device::Pad(*pad)),
            _ => None,
        }
    }

    pub fn is_keyboard(self) -> bool {
        matches!(self, Device::Keyboard | Device::KeyboardLeft)
    }

    pub fn label(self, shared: bool) -> String {
        match self {
            Device::Keyboard if shared => "Keyboard (right)".into(),
            Device::Keyboard => "Keyboard".into(),
            Device::KeyboardLeft => "Keyboard (left)".into(),
            Device::Pad(n) => format!("Controller {}", n + 1),
        }
    }
}

pub fn join_request(ev: &DeviceEvent, active: bool, claimed: impl Fn(Device) -> bool, can_add: bool) -> Option<(Device, bool)> {
    let dev = match ev {
        DeviceEvent::PadButton { pad, button: PadButton::South, pressed: true } => Device::Pad(*pad),
        DeviceEvent::Key { code, pressed: true } if code == "Enter" || code == "NumpadEnter" => Device::Keyboard,
        DeviceEvent::Key { code, pressed: true } if code == "KeyE" && claimed(Device::Keyboard) => Device::KeyboardLeft,
        _ => return None,
    };
    active.then_some((dev, !claimed(dev) && can_add))
}

pub fn first_player_hears(ev: &DeviceEvent, first: Option<Device>, guest: impl Fn(Device) -> bool, wheel: &Wheel) -> bool {
    let (Some(mine), Some(from)) = (first, Device::of(ev)) else { return true };
    if mine == from {
        return true;
    }
    match (mine, ev) {
        (Device::Pad(pad), DeviceEvent::PadRawAxis { code, .. } | DeviceEvent::PadRawButton { code, .. }) => !guest(from) && wheel.has_separate_part(pad, code),
        _ => false,
    }
}

pub fn first_player_holds_wheel(first: Option<Device>, wheel: &Wheel) -> bool {
    match first {
        None => true,
        Some(Device::Pad(pad)) => wheel.is_on(pad),
        Some(_) => false,
    }
}

pub type SeatLoad = Option<(Device, Receiver<Result<SeatParts, String>>)>;

pub fn pane_rects(count: usize, window: (u32, u32)) -> Vec<[u32; 4]> {
    let (w, h) = window;
    if count == 3 {
        let cw = w / 2;
        let ch = h / 2;
        return vec![[0, 0, cw, h], [cw, 0, w - cw, ch], [cw, ch, w - cw, h - ch]];
    }
    let (cols, rows) = match count {
        0 | 1 => (1, 1),
        2 => (2, 1),
        _ => (2, 2),
    };
    let (cw, ch) = (w / cols, h / rows);
    (0..count.max(1) as u32)
        .map(|i| {
            let (c, r) = (i % cols, i / cols);
            let pw = if c == cols - 1 { w - c * cw } else { cw };
            let ph = if r == rows - 1 { h - r * ch } else { ch };
            [c * cw, r * ch, pw, ph]
        })
        .collect()
}

fn pane_window(rect: [u32; 4]) -> (u32, u32) {
    (rect[2].max(1), rect[3].max(1))
}

pub struct SeatParts {
    inputs: Inputs,
    game: Game,
    font: ui::FontMetrics,
}

pub fn load_parts(paths: Paths, files: GameFiles, car: String, shared: Option<std::sync::Arc<game::SharedLevel>>) -> Receiver<Result<SeatParts, String>> {
    later(async move {
        let files = GameFiles { car: Some(car.clone()), ..files };
        let bake = shared.as_ref().map(|s| s.bake.clone());
        let level = shared.map_or(Level::Files, Level::Shared);
        let (inputs, font) = platform::join2(platform::join2(viewer::load_car_on(&paths, Some(&car), bake), game_loop::load_game_on(&files, level)), crate::shell::load_font(&paths.assets)).await;
        let (inputs, game) = inputs;
        Ok(SeatParts { inputs: inputs?, game: game?, font: font? })
    })
}

pub struct Seat {
    pub id: String,
    pub player: LocalPlayer,
    pub world: World,
    pub shell: Shell,
    pub present: Present,
}

pub(crate) fn prepare_scene(gpu: &Gpu, shell: &mut Shell, world: &mut World, play: &Play, dt_s: f32, seconds: f32) {
    let game = &play.game;
    shell.prepare(gpu, Some(game), world.size, dt_s, seconds);
    world.alpha = play.alpha as f32;
    world.mirror_away = shell.mirror_away();
    world.set_beam(shell.beam());
    world.set_arrow(shell.arrow_rows(game));
    shell.sync_signs(game, world);
    world.set_tape(&game::world_systems::run::game::tape_points(game), &game::world_systems::run::game::coin_points(game), seconds);
    let chevrons: Vec<_> = game::world_systems::run::game::racing_line_chevrons(game).into_iter().map(|c| render::props::Chevron { at: c.at, dir: c.dir, brake: c.brake }).collect();
    world.set_racing_line(&chevrons);
}

impl Seat {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, parts: SeatParts, id: String, device: Device, car: &str, rect: [u32; 4]) -> Result<Seat, String> {
        let SeatParts { inputs, mut game, font } = parts;
        let mut world = World::new(gpu, inputs, 0, 0)?;
        let window = pane_window(rect);
        world.fit_window(window);
        let present = Present::new(&gpu.device, world.renderer.color_view(), world.size, format);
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
        game.run_menu_boot();
        game.set_yard(world.yard().to_vec());
        world.settle_game(gpu, &game);
        let player = LocalPlayer::guest(&id, device, game, &car);
        Ok(Seat { id, player, world, shell, present })
    }

    pub fn resize(&mut self, gpu: &Gpu, rect: [u32; 4]) {
        let window = pane_window(rect);
        self.world.fit_window(window);
        self.present.set_source(&gpu.device, self.world.renderer.color_view(), self.world.size);
        self.shell.set_window(window);
    }

    pub fn input(&mut self, ev: &DeviceEvent) {
        let controls = &mut self.player.controls;
        let mut pause_pulled = false;
        match ev {
            DeviceEvent::PadButton { button, pressed, .. } => controls.pad_button(&format!("{button:?}"), *pressed),
            DeviceEvent::PadAxis { axis, value, .. } => pause_pulled = controls.pad_axis(&format!("{axis:?}"), *value).just_pressed(PAUSE),
            DeviceEvent::Key { code, pressed } => controls.key(code, *pressed),
            _ => {}
        }
        let Some(play) = &mut self.player.play else { return };
        if let Some(ev) = shell_event(&self.player.controls, play.game.menu_up, pause_pulled, ev) {
            self.shell.input(&ev, &mut play.game);
        }
    }

    pub fn drive_input(&mut self) -> TickInput {
        let c = &self.player.controls;
        let s = [c.strength(ACCELERATE), c.strength(BRAKE_REVERSE), c.strength(STEER_LEFT), c.strength(STEER_RIGHT), c.strength(HANDBRAKE), c.strength(SHIFT_UP), c.strength(SHIFT_DOWN), c.strength(NITROUS), 0.0, 0.0];
        let edges = self.player.controls.take_tick_edges();
        let pressed: Vec<usize> = [(RESET_TO_ROAD, game::tick::TICK_RESET), (SHIFT_UP, game::tick::TICK_SHIFT_UP), (SHIFT_DOWN, game::tick::TICK_SHIFT_DOWN)].into_iter().filter(|(a, _)| edges.just_pressed(*a)).map(|(_, bit)| bit).collect();
        let fitted = self.player.game().is_some_and(|g| g.car.drivetrain.engine.config.has_nitrous());
        TickInput::pack(&s, &pressed).with_nitrous_throttle(fitted)
    }

    pub fn frame(&mut self, gpu: &Gpu, dt_s: f64, seconds: f32) {
        let input = self.drive_input();
        let LocalPlayer { play: Some(play), controls, clock, .. } = &mut self.player else { return };
        play.take_input(input);
        play.game.look_stick = controls.strength(LOOK_RIGHT) - controls.strength(LOOK_LEFT);
        if controls.take_frame_edges().just_pressed(CYCLE_CAMERA) {
            play.game.cycle_camera(platform::now_ms() / 1000.0);
        }
        let (world, shell) = (&mut self.world, &mut self.shell);
        game_loop::run_frame(clock, dt_s, play, &mut |s| prepare_scene(gpu, shell, world, s, dt_s as f32, seconds));
        shell.run_step(&mut play.game);
    }

    pub fn sync(&mut self, gpu: &Gpu, paths: &Paths, now_s: f64, shared: bool) {
        if let Some(game) = self.player.game_mut() {
            game.systems.net_now = now_s;
        }
        self.player.sync_bindings(shared);
        self.player.sync_players(&mut self.world, paths);
        self.player.sync_car(&mut self.world, paths);
        self.player.sync_ghost(&mut self.world, paths);
        self.player.sync_previews(gpu, &mut self.shell, paths);
        self.player.pump_streaming();
    }
}

#[cfg(test)]
pub(crate) fn test_seat(device: Device) -> Option<(Gpu, Seat)> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
    let gpu = assets::testing::or_skip(pollster::block_on(Gpu::new(false)))?;
    let host = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files)))?;
    let car = game::fitting::car_id(&host);
    let Ok(parts) = load_parts(paths, files, car.clone(), host.shared.clone()).recv() else { panic!("the loader stopped without an answer") };
    let parts = assets::testing::or_skip(parts)?;
    let seat = Seat::new(&gpu, wgpu::TextureFormat::Rgba8Unorm, parts, "local2".into(), device, &car, [640, 0, 640, 720]).unwrap();
    Some((gpu, seat))
}

#[cfg(test)]
mod tests {
    use super::*;
    use game::input::actions::Input;
    use game::input::remap::Remap;

    #[test]
    fn one_player_fills_the_window() {
        assert_eq!(pane_rects(1, (1280, 720)), [[0, 0, 1280, 720]]);
    }

    #[test]
    fn two_players_share_it_side_by_side() {
        assert_eq!(pane_rects(2, (1280, 720)), [[0, 0, 640, 720], [640, 0, 640, 720]]);
    }

    #[test]
    fn four_players_get_quadrants() {
        assert_eq!(pane_rects(4, (1280, 720)), [[0, 0, 640, 360], [640, 0, 640, 360], [0, 360, 640, 360], [640, 360, 640, 360]]);
    }

    #[test]
    fn three_players_give_player_one_the_full_left_half() {
        assert_eq!(pane_rects(3, (1280, 720)), [[0, 0, 640, 720], [640, 0, 640, 360], [640, 360, 640, 360]]);
    }

    #[test]
    fn two_and_four_panes_cover_an_odd_sized_window() {
        for count in [2, 4] {
            for (w, h) in [(1001, 563), (641, 481)] {
                let r = pane_rects(count, (w, h));
                let area: u64 = r.iter().map(|p| p[2] as u64 * p[3] as u64).sum();
                assert_eq!(area, w as u64 * h as u64, "{count} panes cover {w}x{h}");
            }
        }
    }

    #[test]
    fn three_player_panes_cover_the_window_without_overlap() {
        for (w, h) in [(1280, 720), (1001, 563), (641, 481), (1920, 1080)] {
            let r = pane_rects(3, (w, h));
            assert_eq!(r[0], [0, 0, w / 2, h], "player 1 gets the full-height left half at {w}x{h}");
            assert_eq!(r[1][0], r[0][2]);
            assert_eq!(r[1][1], 0);
            assert_eq!(r[2][0], r[0][2]);
            assert_eq!(r[2][1] + r[2][3], h);
            assert_eq!(r[1][1] + r[1][3], r[2][1]);
            assert_eq!(r[1][0] + r[1][2], w);
            assert_eq!(r[2][0] + r[2][2], w);
            let area: u64 = r.iter().map(|p| p[2] as u64 * p[3] as u64).sum();
            assert_eq!(area, w as u64 * h as u64, "the three panes cover {w}x{h}");
            for i in 0..r.len() {
                assert!(r[i][0] + r[i][2] <= w && r[i][1] + r[i][3] <= h);
                for j in i + 1..r.len() {
                    let overlap_w = (r[i][0] + r[i][2]).min(r[j][0] + r[j][2]).saturating_sub(r[i][0].max(r[j][0]));
                    let overlap_h = (r[i][1] + r[i][3]).min(r[j][1] + r[j][3]).saturating_sub(r[i][1].max(r[j][1]));
                    assert_eq!(overlap_w * overlap_h, 0, "panes {i} and {j} overlap at {w}x{h}");
                }
            }
        }
    }

    #[test]
    fn a_collapsed_pane_still_gets_a_one_pixel_window() {
        assert_eq!(pane_window([0, 0, 0, 0]), (1, 1));
        assert_eq!(pane_window([640, 0, 640, 720]), (640, 720));
    }

    #[test]
    fn no_pane_leaves_the_window() {
        for n in 1..=4 {
            for r in pane_rects(n, (1001, 563)) {
                assert!(r[0] + r[2] <= 1001 && r[1] + r[3] <= 563);
            }
        }
    }

    #[test]
    fn local_split_screen_caps_at_four_panes() {
        let local = game::world_systems::run::lobby::MAX_LOCAL_PLAYERS;
        assert_eq!(MAX_SEATS, local - 1);
        assert_eq!(pane_rects(1 + MAX_SEATS, (1280, 720)).len(), local);
        assert!(game::world_systems::run::lobby::MAX_PLAYERS > local, "more players join online than fit on one screen");
    }

    #[test]
    fn local_seats_respect_both_the_pane_cap_and_the_lobby_cap() {
        let max = game::world_systems::run::lobby::MAX_PLAYERS;
        assert!(!can_add_seat(MAX_SEATS, Some(1)), "no fifth local pane");
        assert!(!can_add_seat(0, Some(max)), "a full lobby takes no more local players");
        assert!(can_add_seat(0, Some(max - 1)), "the last online slot can still be a local seat");
        assert!(can_add_seat(MAX_SEATS - 1, Some(1)));
    }

    fn pump(h: &mut Game, s: &mut Game) {
        loop {
            let (ho, so) = (std::mem::take(&mut h.systems.net_out), std::mem::take(&mut s.systems.net_out));
            if ho.is_empty() && so.is_empty() {
                return;
            }
            for o in ho {
                if let game::world_systems::run::lobby::Out::Send { msg, .. } = o {
                    s.lobby_receive("host", msg);
                }
            }
            for o in so {
                if let game::world_systems::run::lobby::Out::Send { msg, .. } = o {
                    h.lobby_receive("local2", msg);
                }
            }
        }
    }

    #[test]
    fn a_local_seat_opens_its_menus_and_picks_a_car_with_its_own_device() {
        use game::world_systems::run::game::Screen;
        use game::world_systems::run::lobby::Lobby;
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
        let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
        let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
        let Some(mut host) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
        let Some(font) = assets::testing::or_skip(pollster::block_on(crate::shell::load_font(&paths.assets))) else { return };
        let car = game::fitting::car_id(&host);
        host.profile.cars = vec![serde_json::json!(car)];
        host.run_menu_boot();
        let Ok(parts) = load_parts(paths.clone(), files.clone(), car.clone(), host.shared.clone()).recv() else { panic!("the loader stopped without an answer") };
        let Some(parts) = assets::testing::or_skip(parts) else { return };
        let mut seat = Seat::new(&gpu, wgpu::TextureFormat::Rgba8Unorm, parts, "local2".into(), Device::Pad(0), &car, [640, 0, 640, 720]).unwrap();
        let shared = &host.shared.as_ref().unwrap().bake;
        assert!(std::sync::Arc::ptr_eq(shared, &seat.world.bake()), "the seat draws the host's level bake, not a copy");
        host.systems.enter_lobby(Lobby::host("K7Q2", "host"));
        seat.player.game_mut().unwrap().systems.enter_lobby(Lobby::guest("K7Q2", "local2", "host"));
        seat.player.game_mut().unwrap().lobby_joined("host");
        pump(&mut host, &mut seat.player.game_mut().unwrap());
        let mut host_shell = Shell::with_font(&gpu, font);
        host_shell.prepare(&gpu, Some(&host), (1280, 720), 1.0 / 60.0, 1.0);
        host_shell.run_step(&mut host);
        let _ = host.config.set("run_entry_below", config::Value::Float(10_000.0));
        host.run_key("start");
        let opponent = host.opponents().into_iter().find(|o| host.opponent_open(o)).expect("a rally open");
        host.run_key(&format!("opp:{opponent}"));
        pump(&mut host, &mut seat.player.game_mut().unwrap());
        assert_eq!(seat.player.game_mut().unwrap().systems.run_screen, Screen::Cars);
        for _ in 0..3 {
            seat.frame(&gpu, 1.0 / 60.0, 1.0);
        }
        let picked = seat.player.game_mut().unwrap().systems.parts_car.clone();
        assert_eq!(picked, car);
        seat.input(&DeviceEvent::PadButton { pad: 0, button: PadButton::South, pressed: true });
        for _ in 0..3 {
            seat.frame(&gpu, 1.0 / 60.0, 1.0);
        }
        assert_eq!(seat.player.game_mut().unwrap().systems.run_screen, Screen::WaitStart);
        pump(&mut host, &mut seat.player.game_mut().unwrap());
        host_shell.prepare(&gpu, Some(&host), (1280, 720), 1.0 / 60.0, 1.0);
        host_shell.run_step(&mut host);
        host_shell.prepare(&gpu, Some(&host), (1280, 720), 1.0 / 60.0, 1.0);
        host_shell.input(&DeviceEvent::Key { code: "Enter".into(), pressed: true }, &mut host);
        pump(&mut host, &mut seat.player.game_mut().unwrap());
        assert!(!host.systems.invited() && !seat.player.game_mut().unwrap().systems.invited(), "picking both cars starts the rally");
    }

    #[test]
    fn a_split_screen_guests_own_bindings_reach_the_pause_menu() {
        let Some((_gpu, mut seat)) = test_seat(Device::Pad(0)) else { return };
        seat.player.game_mut().unwrap().menu_up = false;
        let mut remap = Remap::default();
        let trigger = game::input::actions::Ev::Motion { axis: 5, value: 1.0 };
        assert!(remap.rebind(PAUSE, "controller", trigger));
        seat.player.controls.set_bindings(&remap);
        seat.input(&DeviceEvent::PadButton { pad: 0, button: PadButton::Start, pressed: true });
        assert!(!seat.shell.menu_open(), "Start no longer pauses");
        seat.input(&DeviceEvent::PadAxis { pad: 0, axis: platform::input::PadAxis::RightTrigger, value: 1.0 });
        assert!(seat.shell.menu_open(), "the trigger the guest chose pauses");
    }

    #[test]
    fn typed_text_belongs_to_the_player_on_the_keyboard() {
        assert_eq!(Device::of(&DeviceEvent::Text("a".into())), Some(Device::Keyboard));
    }

    fn key(code: &str, pressed: bool) -> DeviceEvent {
        DeviceEvent::Key { code: code.into(), pressed }
    }

    #[test]
    fn a_shared_keyboard_is_split_down_the_middle_and_a_whole_one_is_not() {
        for code in ["KeyW", "KeyA", "KeyS", "KeyD", "Space", "ShiftLeft", "KeyQ", "KeyX", "KeyC", "KeyR", "KeyE", "Escape"] {
            assert_eq!(source(&key(code, true), true), Some(Device::KeyboardLeft), "{code}");
            assert_eq!(source(&key(code, false), false), Some(Device::Keyboard), "{code}");
        }
        for code in ["ArrowUp", "ArrowLeft", "Slash", "Period", "Semicolon", "Quote", "KeyL", "KeyP", "Enter", "NumpadEnter", "Backspace", "F11", "KeyM"] {
            assert_eq!(source(&key(code, true), true), Some(Device::Keyboard), "{code}");
        }
        let pad = DeviceEvent::PadButton { pad: 1, button: PadButton::South, pressed: true };
        assert_eq!(source(&pad, true), Some(Device::Pad(1)));
    }

    #[test]
    fn the_right_half_reaches_every_driving_action_with_the_default_bindings() {
        for (code, action) in [
            ("ArrowUp", ACCELERATE), ("ArrowDown", BRAKE_REVERSE), ("ArrowLeft", STEER_LEFT), ("ArrowRight", STEER_RIGHT), ("Slash", HANDBRAKE), ("Period", NITROUS),
            ("Semicolon", SHIFT_DOWN), ("Quote", SHIFT_UP), ("KeyL", CYCLE_CAMERA), ("KeyP", RESET_TO_ROAD), ("Backspace", PAUSE),
        ] {
            let mut controls = Input::new(&Remap::default());
            for pressed in [true, false] {
                let Some(DeviceEvent::Key { code: sent, pressed: p }) = right_half_key(key(code, pressed), false) else { panic!("{code} is dropped") };
                controls.key(&sent, p);
                assert_eq!(controls.pressed(action), pressed, "{code}");
            }
        }
    }

    #[test]
    fn right_shift_does_nothing_on_a_shared_keyboard_and_backspace_still_deletes_while_typing() {
        assert_eq!(right_half_key(key("ShiftRight", true), false), None, "Windows can lose its release while the other shift is held");
        assert_eq!(right_half_key(key("Backspace", true), true), Some(key("Backspace", true)));
        let text = DeviceEvent::Text("a".into());
        assert_eq!(right_half_key(text.clone(), false), Some(text));
    }

    #[test]
    fn e_asks_to_share_the_keyboard_only_once_someone_holds_it() {
        let e = key("KeyE", true);
        let keyboard = |d| d == Device::Keyboard;
        assert_eq!(join_request(&e, true, |_| false, true), None, "E is still Back");
        assert_eq!(join_request(&e, true, keyboard, true), Some((Device::KeyboardLeft, true)));
        assert_eq!(join_request(&e, true, keyboard, false), Some((Device::KeyboardLeft, false)));
        assert_eq!(join_request(&e, true, |_| true, true), Some((Device::KeyboardLeft, false)), "both halves are taken");
        assert_eq!(join_request(&e, false, keyboard, true), None);
    }

    #[test]
    fn join_presses_are_consumed_when_no_seat_can_be_claimed() {
        let enter = DeviceEvent::Key { code: "Enter".into(), pressed: true };
        assert_eq!(join_request(&enter, true, |_| false, true), Some((Device::Keyboard, true)));
        assert_eq!(join_request(&enter, true, |_| true, true), Some((Device::Keyboard, false)));
        assert_eq!(join_request(&enter, true, |_| false, false), Some((Device::Keyboard, false)));
    }

    fn wheel_with_separate_pedals() -> Wheel {
        use game::input::wheel::{ButtonBind, PedalCal, SteerCal, WheelButton, WheelConfig};
        let pedal = |code: &str| Some(PedalCal { code: code.into(), released: -1.0, pressed: 1.0 });
        let mut wheel = Wheel::new(WheelConfig {
            steer: Some(SteerCal { code: "Axis(0)@046d:c24f".into(), left: -1.0, centre: 0.0, right: 1.0 }),
            throttle: pedal("Axis(1)@30b7:1001"),
            brake: pedal("Axis(2)@046d:c24f"),
            buttons: vec![ButtonBind { button: WheelButton::Handbrake, code: "gp:1@30b7:1001".into() }],
            ..WheelConfig::default()
        });
        wheel.feed_from(4, "Axis(0)@046d:c24f", 0.0);
        wheel
    }

    #[test]
    fn a_wheel_and_its_separate_pedals_are_one_players_controls() {
        let wheel = wheel_with_separate_pedals();
        let axis = |pad, code: &str| DeviceEvent::PadRawAxis { pad, code: code.into(), value: 1.0 };
        let hears = |ev: &DeviceEvent, first| first_player_hears(ev, Some(first), |d| d == Device::Pad(2), &wheel);
        let throttle = axis(5, "Axis(1)@30b7:1001");
        assert!(hears(&axis(4, "Axis(0)@046d:c24f"), Device::Pad(4)));
        assert!(hears(&throttle, Device::Pad(4)), "the pedals are on their own USB device");
        assert!(hears(&DeviceEvent::PadRawButton { pad: 5, code: "gp:1@30b7:1001".into(), pressed: true }, Device::Pad(4)));
        assert!(!hears(&throttle, Device::Pad(0)), "the first player holds a gamepad, not the wheel");
        assert!(!hears(&throttle, Device::Keyboard));
    }

    #[test]
    fn another_players_controller_never_reaches_the_first_players_wheel() {
        let wheel = wheel_with_separate_pedals();
        let axis = |pad, code: &str| DeviceEvent::PadRawAxis { pad, code: code.into(), value: 1.0 };
        let hears = |ev: &DeviceEvent, wheel: &Wheel| first_player_hears(ev, Some(Device::Pad(4)), |d| d == Device::Pad(2), wheel);
        assert!(!hears(&axis(2, "Axis(1)@045e:028e"), &wheel), "a gamepad's stick");
        assert!(!hears(&axis(2, "Axis(1)@30b7:1001"), &wheel), "a device another player joined with");
        assert!(!hears(&axis(6, "Axis(0)@046d:c24f"), &wheel), "a second wheel of the same model");
        assert!(!hears(&axis(6, "Axis(2)@046d:c24f"), &wheel), "that wheel's own pedals");
        assert!(!hears(&DeviceEvent::PadButton { pad: 5, button: PadButton::South, pressed: true }, &wheel));
        let mut old = wheel_with_separate_pedals();
        old.config.throttle.as_mut().unwrap().code = "Axis(1)".into();
        assert!(!hears(&axis(6, "Axis(1)@045e:028e"), &old), "a calibration without device names cannot tell pedals from a gamepad");
        assert!(first_player_hears(&axis(2, "Axis(1)"), None, |_| false, &old), "nobody has joined yet");
    }
}
