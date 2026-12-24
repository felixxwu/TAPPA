//! The interactive game, native, web, iOS and Android: a window (the page's canvas on web), keyboard, gamepad and touch (hold = throttle, left/right of the screen steers, two fingers brake) driving `Game` on a fixed 60 Hz clock, with the HUD, pause page, loading page and sound over it.

use crate::game_loop::{self, Clock, GameFiles, Sim};
use crate::present;
use crate::seats::{self, Seat};
use crate::shell::Shell;
use crate::link::{attach_seat, HttpTransport, PlatformStore, Sound};
use game::persist::Persist;
use platform::storage::Storage;
use std::rc::Rc;
use crate::viewer::{self, Paths, World};
use game::audio::Context;
use game::input::actions::{Ev, Input};
use game::input::remap::{bindings_from_json, Remap, SETTING_KEY as BINDINGS_KEY};
use game::input::{ACCELERATE, BRAKE_REVERSE, CYCLE_CAMERA, HANDBRAKE, LOOK_LEFT, LOOK_RIGHT, NITROUS, PAUSE, RESET_TO_ROAD, SHIFT_DOWN, SHIFT_UP, STEER_LEFT, STEER_RIGHT, TOGGLE_DEBUG_ARROWS, TOGGLE_MAP, TOGGLE_PERF_OVERLAY};
use game::tick::TickInput;
use game::Game;
use platform::input::{Button, DeviceEvent, PadButton, TouchKind};
use platform::window::{self, App, WindowConfig};
use platform::lifecycle::Lifecycle;
use platform::Job;
use render::present::Present;
use render::Gpu;
use std::future::Future;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use terrain::planner::JobId;
use terrain::Chunk;

const FFB_RETRY_MS: f64 = 1000.0;
const MONITOR_RECHECK_MS: f64 = 2000.0;
const MOUSE_FINGER: u64 = u64::MAX;
use winit::window::Window;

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

pub struct Play {
    pub(crate) game: Game,
    pub(crate) input: TickInput,
    log: Vec<TickInput>,
    replay: Vec<TickInput>,
    pub(crate) alpha: f64,
}

impl Play {
    pub(crate) fn new(game: Game) -> Play {
        Play { game, input: TickInput::default(), log: Vec::new(), replay: Vec::new(), alpha: 1.0 }
    }

    pub(crate) fn take_input(&mut self, input: TickInput) {
        let unread_taps = self.input.0[10] as u32;
        self.input = neutral_while_paused(self.game.menu_up, input);
        if !self.game.menu_up {
            self.input.0[10] = (unread_taps | input.0[10] as u32) as f32;
        }
    }
}

const LOG_TICKS: usize = 36_000;
const SETTLED_FRAMES: u32 = 3;
const SETTLE_GIVE_UP_FRAMES: u32 = 120;

fn settle_step(quiet: u32, waited: u32, menu_open: bool) -> Option<(u32, u32)> {
    let quiet = if menu_open { quiet + 1 } else { 0 };
    let waited = waited + 1;
    (quiet < SETTLED_FRAMES && waited < SETTLE_GIVE_UP_FRAMES).then_some((quiet, waited))
}

fn neutral_while_paused(paused: bool, input: TickInput) -> TickInput {
    if paused { TickInput::default() } else { input }
}

fn load_replay(path: &str) -> Result<Vec<TickInput>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    text.lines()
        .enumerate()
        .map(|(i, l)| {
            let mut t = TickInput::default();
            let values: Vec<&str> = l.split_whitespace().collect();
            if values.len() != t.0.len() {
                return Err(format!("{path}: line {}: expected {} numbers, found {}", i + 1, t.0.len(), values.len()));
            }
            for (slot, v) in t.0.iter_mut().zip(values) {
                *slot = v.parse().map_err(|_| format!("{path}: line {}: not a number: {v}", i + 1))?;
            }
            Ok(t)
        })
        .collect()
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

#[cfg(test)]
mod replay_tests {
    use super::*;

    #[test]
    fn a_missing_inputs_file_is_reported_by_its_path() {
        let err = load_replay("no-such-inputs-file.txt").unwrap_err();
        assert!(err.starts_with("no-such-inputs-file.txt:"), "{err}");
    }

    #[test]
    fn each_line_fills_the_input_slots_in_order() {
        let path = std::env::temp_dir().join(format!("replay-inputs-{}.txt", std::process::id()));
        std::fs::write(&path, "1 0.5 0 0 0 0 0 0 0 0 0\n0 0.25 0 0 0 0 0 0 0 0 0\n").unwrap();
        let frames = load_replay(path.to_str().unwrap());
        std::fs::remove_file(&path).ok();
        let frames = frames.unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].0[0], 1.0);
        assert_eq!(frames[0].0[1], 0.5);
        assert_eq!(frames[1].0[1], 0.25);
    }

    #[test]
    fn a_failed_save_is_announced_as_failed_with_its_reason() {
        assert_eq!(notice("Sent", "Not sent", Ok("here".into())), ("Sent", "here".to_string()));
        assert_eq!(notice("Sent", "Not sent", Err("HTTP 404".into())), ("Not sent", "HTTP 404".to_string()));
    }

    #[test]
    fn a_line_with_a_bad_number_fails_the_load_and_names_the_line() {
        let path = std::env::temp_dir().join(format!("replay-bad-{}.txt", std::process::id()));
        std::fs::write(&path, "1 0.5 0 0 0 0 0 0 0 0 0\n0 oops 0 0 0 0 0 0 0 0 0\n").unwrap();
        let err = load_replay(path.to_str().unwrap()).unwrap_err();
        std::fs::remove_file(&path).ok();
        assert!(err.contains("line 2"), "{err}");
        assert!(err.contains("oops"), "{err}");
    }

    #[test]
    fn a_line_with_the_wrong_count_of_numbers_fails_the_load() {
        let path = std::env::temp_dir().join(format!("replay-short-{}.txt", std::process::id()));
        std::fs::write(&path, "1 0.5\n").unwrap();
        let err = load_replay(path.to_str().unwrap()).unwrap_err();
        std::fs::remove_file(&path).ok();
        assert!(err.contains("line 1"), "{err}");
        assert!(err.contains("expected 11 numbers"), "{err}");
    }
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

pub(crate) fn test_game() -> Game {
    let setup = physics::testing::synthetic_setup(&physics::testing::baseline_car(), &physics::testing::template());
    let mut world = physics::world::GameWorld::new();
    let car = physics::car::Car::spawn(&mut world, &setup, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 1);
    Game::new(world, car)
}

#[cfg(test)]
mod frame_input_tests {
    use super::*;
    use game::tick::{TICK_RESET, TICK_SHIFT_UP};

    fn tapped(bits: &[usize]) -> TickInput {
        TickInput::pack(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], bits)
    }

    #[test]
    fn a_tap_waits_for_the_next_tick_when_a_frame_runs_none() {
        let mut play = Play::new(test_game());
        play.game.menu_up = false;
        play.take_input(tapped(&[TICK_RESET]));
        play.take_input(tapped(&[TICK_SHIFT_UP]));
        assert_eq!(play.input, tapped(&[TICK_RESET, TICK_SHIFT_UP]));
    }

    #[test]
    fn opening_a_menu_drops_held_input_and_waiting_taps() {
        let mut play = Play::new(test_game());
        play.game.menu_up = false;
        play.take_input(tapped(&[TICK_RESET]));
        play.game.menu_up = true;
        play.take_input(tapped(&[TICK_SHIFT_UP]));
        assert_eq!(play.input, TickInput::default());
    }
}

#[cfg(test)]
mod force_feedback_tests {
    use super::*;

    #[test]
    fn inverting_force_feedback_flips_the_gain_and_nothing_else() {
        let mut game = test_game();
        game.profile.set_setting(game::persist::FFB_SCALE_KEY, 1.0.into(), 0.0);
        game.profile.set_setting(game::persist::FFB_INVERT_KEY, false.into(), 0.0);
        let normal = feel_in(&game, true, 0.01);
        game.profile.set_setting(game::persist::FFB_INVERT_KEY, true.into(), 0.0);
        let inverted = feel_in(&game, true, 0.01);
        assert_eq!(inverted.gain, -normal.gain);
        assert_eq!((inverted.damper, inverted.centre_spring), (normal.damper, normal.centre_spring));
    }

    #[test]
    fn unplugging_the_wheel_lets_go_of_its_force_feedback_and_another_controller_does_not() {
        let mut wheel = game::input::wheel::Wheel::new(game::input::wheel::script_config());
        wheel.feed_from(1, game::input::wheel::SCRIPT_STEER, 0.0);
        let mut ffb = Some("open device");
        assert!(!unplug_wheel(&mut wheel, &mut ffb, 2));
        assert!(ffb.is_some());
        assert!(unplug_wheel(&mut wheel, &mut ffb, 1));
        assert!(ffb.is_none(), "plugged back in, the wheel is opened afresh");
    }

    #[test]
    fn a_calibrated_wheel_ignores_another_controllers_stick_on_the_same_axis() {
        use game::input::wheel::{SteerCal, Wheel, WheelConfig};
        use platform::input::device_code;
        let code = |product| device_code("Axis(0)", Some(0x046d), Some(product));
        let steer = |code| Some(SteerCal { code, left: -1.0, centre: 0.0, right: 1.0 });
        let mut wheel = Wheel::new(WheelConfig { steer: steer(code(0xc24f)), ..WheelConfig::default() });
        wheel.feed_from(2, &code(0xc21d), 1.0);
        assert!(!wheel.active());
        wheel.feed_from(1, &code(0xc24f), 0.5);
        assert_eq!(wheel.steer(), 0.5);
        let mut old = Wheel::new(WheelConfig { steer: steer("Axis(0)".into()), ..WheelConfig::default() });
        old.feed_from(1, &code(0xc24f), 0.5);
        assert_eq!(old.steer(), 0.5, "a calibration saved without the device's ids still works");
        assert_eq!(device_code("Axis(0)", None, None), "Axis(0)");
    }

    #[test]
    fn the_wheel_gets_speed_in_kmh_and_the_rumble_in_metres_per_second() {
        let mut game = test_game();
        game.car.vehicle.linear_velocity.x = 10.0;
        assert!((feel_in(&game, true, 0.01).speed_kmh - 36.0).abs() < 1e-3);
        assert!((rumble_in(&game, true, 1.0).speed_ms - 10.0).abs() < 1e-3);
    }
}

#[cfg(test)]
mod first_player_wheel_tests {
    use super::*;
    use game::input::wheel::{script_config, ButtonBind, WheelButton, SCRIPT_STEER, SCRIPT_THROTTLE};

    const WHEEL_PAD: usize = 4;

    fn player_with_a_turned_wheel() -> Player {
        let opts = PlayOptions { paths: Paths { assets: String::new(), levels: String::new() }, files: Default::default(), frames: 0, screenshot: None, autodrive: false, inputs: None, cam: None, spikes: false, windowed: true, fullscreen: false, wheel_script: false };
        let mut config = script_config();
        config.buttons.push(ButtonBind { button: WheelButton::Handbrake, code: "lever".into() });
        let persist = Persist::new(Rc::new(game::save::MemStore::default()), Rc::new(HttpTransport), game::cloud::codec::Config::new(false, "test", false));
        let mut player = Player::new(opts, config, Default::default(), persist);
        for (code, value) in [(SCRIPT_STEER, -0.5), (SCRIPT_THROTTLE, 1.0)] {
            player.input(DeviceEvent::PadRawAxis { pad: WHEEL_PAD, code: code.into(), value });
        }
        player.input(DeviceEvent::PadRawButton { pad: WHEEL_PAD, code: "lever".into(), pressed: true });
        player
    }

    fn steer_throttle_handbrake(player: &mut Player) -> (f32, f32, f32) {
        let s = player.drive_input().0;
        (s[3] - s[2], s[0], s[4])
    }

    #[test]
    fn a_first_player_who_joined_with_the_keyboard_or_a_gamepad_is_not_steered_by_the_wheel() {
        for first in [seats::Device::Keyboard, seats::Device::Pad(0)] {
            let mut player = player_with_a_turned_wheel();
            player.primary_dev = Some(first);
            assert_eq!(steer_throttle_handbrake(&mut player), (0.0, 0.0, 0.0), "{first:?}: the wheel's last readings are nobody's");
            match first {
                seats::Device::Keyboard => player.input(DeviceEvent::Key { code: "KeyD".into(), pressed: true }),
                seats::Device::Pad(pad) => player.input(DeviceEvent::PadAxis { pad, axis: platform::input::PadAxis::LeftX, value: 1.0 }),
            }
            assert_eq!(steer_throttle_handbrake(&mut player).0, 1.0, "{first:?} steers");
        }
    }

    #[test]
    fn the_wheel_drives_the_first_player_alone_or_joined_with_it_until_it_is_unplugged() {
        for first in [None, Some(seats::Device::Pad(WHEEL_PAD))] {
            let mut player = player_with_a_turned_wheel();
            player.primary_dev = first;
            assert_eq!(steer_throttle_handbrake(&mut player), (-0.5, 1.0, 1.0));
            player.input(DeviceEvent::PadConnected { pad: WHEEL_PAD, connected: false });
            assert_eq!(steer_throttle_handbrake(&mut player), (0.0, 0.0, 0.0));
        }
    }
}

#[cfg(test)]
mod local_slot_tests {
    use super::*;

    #[test]
    fn the_first_slot_marks_the_menu_changed() {
        let mut game = test_game();
        assert!(update_local_slots(&mut game, vec!["Keyboard".into()]));
        assert_eq!(game.systems.local_slots, ["Keyboard"]);
        assert!(!update_local_slots(&mut game, vec!["Keyboard".into()]));
    }

    #[test]
    fn a_slot_label_names_only_the_device() {
        assert_eq!(slot_label(&seats::Device::Keyboard), "Keyboard");
        assert_eq!(slot_label(&seats::Device::Pad(1)), "Controller 2");
    }

    #[test]
    fn a_player_still_loading_takes_the_next_slot() {
        use seats::Device::{Keyboard, Pad};
        assert_eq!(slot_labels(Some(Keyboard), [Pad(0)].into_iter(), Some(Pad(1))), ["Keyboard", "Controller 1", "Controller 2 · joining"]);
        assert_eq!(slot_labels(Some(Keyboard), [].into_iter(), None), ["Keyboard"]);
    }

    #[test]
    fn removing_the_last_player_calls_off_one_still_loading_before_anyone_seated() {
        let mut game = test_game();
        let (_loader, rx) = std::sync::mpsc::channel();
        let (mut joining, mut seated, mut first) = (Some((seats::Device::Pad(0), rx)), Vec::new(), Some(seats::Device::Keyboard));
        remove_last_player(&mut game, &mut joining, &mut seated, &mut first);
        assert!(joining.is_none(), "the loading player is dropped");
        assert_eq!(first, Some(seats::Device::Keyboard), "the first player keeps their slot");
        remove_last_player(&mut game, &mut joining, &mut seated, &mut first);
        assert_eq!(first, None);
    }
}

#[cfg(test)]
mod trigger_tests {
    use super::*;

    #[test]
    fn a_key_bound_to_driving_no_longer_opens_the_map_or_an_overlay() {
        let key = |c: &str| DeviceEvent::Key { code: c.into(), pressed: true };
        let start = DeviceEvent::PadButton { pad: 0, button: PadButton::Start, pressed: true };
        let mut remap = Remap::default();
        let stock = Input::new(&remap);
        for ev in [key("KeyM"), key("KeyH"), key("KeyP"), key("Escape"), key("KeyL"), start.clone()] {
            assert_eq!(follow_bindings(&stock, &ev), Some(ev));
        }
        for (action, code) in [(ACCELERATE, "KeyM"), (NITROUS, "KeyH"), (HANDBRAKE, "KeyP"), (PAUSE, "KeyL")] {
            assert!(remap.rebind(action, "keyboard", raw_binding(&key(code)).unwrap()));
        }
        let c = Input::new(&remap);
        for code in ["KeyM", "KeyH", "KeyP", "Escape"] {
            assert_eq!(follow_bindings(&c, &key(code)), None, "{code}");
        }
        assert_eq!(follow_bindings(&c, &key("KeyL")), Some(key("Escape")));
        assert_eq!(follow_bindings(&c, &start), Some(start));
    }

    #[test]
    fn pause_on_a_trigger_fires_once_per_pull() {
        let mut remap = Remap::default();
        assert!(remap.rebind(PAUSE, "controller", Ev::Motion { axis: 5, value: 1.0 }));
        let mut c = Input::new(&remap);
        let starts: Vec<bool> = [0.05, 0.5, 0.9, 1.0, 0.6, 0.0, 0.7].into_iter().map(|v| axis_starts(&mut c, PAUSE, "RightTrigger", v)).collect();
        assert_eq!(starts, [false, true, false, false, false, false, true]);
    }

    #[test]
    fn half_a_trigger_is_part_throttle() {
        let mut c = Input::new(&Remap::default());
        axis_starts(&mut c, PAUSE, "RightTrigger", 0.6);
        let throttle = c.strength(ACCELERATE);
        assert!(throttle > 0.0 && throttle < 1.0, "{throttle}");
    }
}

#[cfg(test)]
mod wheel_button_tests {
    use super::*;
    use game::input::wheel::WheelButton;

    #[test]
    fn every_wheel_button_becomes_a_different_pad_button() {
        let mut seen = Vec::new();
        for b in WheelButton::ALL {
            let pad = pad_button_of(b);
            assert!(!seen.contains(&pad), "{b:?} shares a pad button");
            seen.push(pad);
        }
    }

    #[test]
    fn a_wheel_button_press_reaches_the_shift_action_like_a_pad_shoulder() {
        let up = format!("{:?}", pad_button_of(WheelButton::ShiftUp).unwrap());
        let down = format!("{:?}", pad_button_of(WheelButton::ShiftDown).unwrap());
        let mut c = game::input::actions::Input::new(&Remap::default());
        c.pad_button(&up, true);
        assert!(c.pressed(game::input::SHIFT_UP) && !c.pressed(game::input::SHIFT_DOWN));
        c.pad_button(&up, false);
        c.pad_button(&down, true);
        assert!(c.pressed(game::input::SHIFT_DOWN));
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
    fn set_alpha(&mut self, alpha: f64) {
        self.alpha = alpha;
    }
    fn game(&self) -> Option<&Game> {
        Some(&self.game)
    }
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

pub(crate) fn axis_starts(controls: &mut Input, action: usize, axis: &str, value: f32) -> bool {
    let was = controls.pressed(action);
    controls.pad_axis(axis, value);
    !was && controls.pressed(action)
}

fn raw_binding(ev: &DeviceEvent) -> Option<Ev> {
    use game::input::bindings::{code_to_godot_key, pad_button_to_godot};
    match ev {
        DeviceEvent::Key { code, pressed: true } => code_to_godot_key(code).map(Ev::Key),
        DeviceEvent::PadButton { button, pressed: true, .. } => pad_button_to_godot(&format!("{button:?}")).map(Ev::Button),
        _ => None,
    }
}

pub(crate) fn shell_event(controls: &Input, menu_up: bool, pause_pulled: bool, ev: &DeviceEvent) -> Option<DeviceEvent> {
    match (menu_up, pause_pulled) {
        (true, _) => Some(ev.clone()),
        (false, true) => Some(DeviceEvent::Key { code: "Escape".into(), pressed: true }),
        (false, false) => follow_bindings(controls, ev),
    }
}

fn follow_bindings(controls: &Input, ev: &DeviceEvent) -> Option<DeviceEvent> {
    let Some(raw) = raw_binding(ev) else { return Some(ev.clone()) };
    let shell_keys = [
        (PAUSE, "Escape", Some(PadButton::Start)),
        (TOGGLE_MAP, "KeyM", Some(PadButton::Select)),
        (TOGGLE_DEBUG_ARROWS, "KeyH", None),
        (TOGGLE_PERF_OVERLAY, "KeyP", None),
    ];
    let is_default = |code: &str, button: Option<PadButton>| match ev {
        DeviceEvent::Key { code: c, .. } => c == code,
        DeviceEvent::PadButton { button: b, .. } => Some(*b) == button,
        _ => false,
    };
    match shell_keys.into_iter().find(|k| controls.binds(k.0, raw)) {
        Some((_, code, button)) if !is_default(code, button) => Some(DeviceEvent::Key { code: code.into(), pressed: true }),
        None if shell_keys.into_iter().any(|(_, code, button)| is_default(code, button)) => None,
        _ => Some(ev.clone()),
    }
}

type Notice = (&'static str, String);

fn notice(done: &'static str, failed: &'static str, result: Result<String, String>) -> Notice {
    match result {
        Ok(detail) => (done, detail),
        Err(e) => {
            platform::warn(&format!("{failed}: {e}"));
            (failed, e)
        }
    }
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
    let present = Present::new(&gpu.device, world.renderer.color_view(), world.size, format);
    let mut shell = shell?;
    shell.attach_surface(&gpu, format);
    shell.begin_loading();
    let mut sound = Sound::open().map_err(|e| platform::warn(&format!("no sound: {e}"))).ok();
    if let Some(s) = &mut sound {
        s.load_music(&paths.assets).await;
    }
    shell.set_window((size.width.max(1), size.height.max(1)));
    Ok((Gfx { format, gpu, surface, present, world, shell }, sound))
}

fn slot_label(device: &seats::Device) -> String {
    device.label()
}

fn slot_labels(first: Option<seats::Device>, seated: impl Iterator<Item = seats::Device>, joining: Option<seats::Device>) -> Vec<String> {
    let settled = first.into_iter().chain(seated).map(|d| slot_label(&d));
    settled.chain(joining.map(|d| format!("{} · joining", slot_label(&d)))).collect()
}

fn remove_last_player(game: &mut Game, joining: &mut seats::SeatLoad, seated: &mut Vec<Seat>, first: &mut Option<seats::Device>) -> bool {
    if joining.take().is_some() {
        return false;
    }
    let Some(seat) = seated.pop() else {
        *first = None;
        return false;
    };
    game.lobby_left(&seat.id);
    true
}

fn update_local_slots(game: &mut Game, slots: Vec<String>) -> bool {
    if game.systems.local_slots == slots {
        return false;
    }
    game.systems.local_slots = slots;
    true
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

    fn start_car(&self) -> Option<String> {
        if self.opts.files.car.is_some() || self.opts.inputs.is_some() {
            return self.opts.files.car.clone();
        }
        let known = |id: &str| config::Catalogue::authored().cars.iter().any(|c| c.get("id").and_then(|v| v.as_str()) == Some(id));
        let default = config::Config::defaults().get("level_car_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        self.persist.starting_car(known, &default)
    }

    fn sync_car(&mut self) {
        let (Some(play), Some(gfx)) = (self.play.as_mut(), self.gfx.as_mut()) else { return };
        seats::sync_car(&mut play.game, &mut gfx.world, &mut self.car_id, &mut self.car_rx, &self.opts.paths);
    }

    fn window_size(&self) -> (u32, u32) {
        self.window.as_ref().map_or((1, 1), |w| (w.inner_size().width.max(1), w.inner_size().height.max(1)))
    }

    fn split_active(&self) -> bool {
        !self.seats.is_empty() && self.play.as_ref().is_some_and(|p| p.game.systems.run.is_some() || p.game.systems.lobby_offer.is_some())
    }

    fn relayout(&mut self) {
        let panes = if self.split_active() { 1 + self.seats.len() } else { 1 };
        let rects = seats::pane_rects(panes, self.window_size());
        let Some(g) = self.gfx.as_mut() else { return };
        let size = (rects[0][2].max(1), rects[0][3].max(1));
        g.world.fit_window(size);
        g.present.set_source(&g.gpu.device, g.world.renderer.color_view(), g.world.size);
        g.shell.set_window(size);
        for (s, r) in self.seats.iter_mut().zip(rects.iter().skip(1)) {
            s.resize(&g.gpu, *r);
        }
    }

    fn claim_seat(&mut self, ev: &DeviceEvent) -> bool {
        let active = self.play.as_ref().is_some_and(|p| p.game.systems.local_join && p.game.systems.lobby.as_ref().is_some_and(|l| l.is_host()));
        let lobby_count = self.play.as_ref().and_then(|p| p.game.systems.lobby.as_ref()).map(|l| l.count());
        let can_add = seats::can_add_seat(self.seats.len(), lobby_count) && self.seat_rx.is_none();
        let Some((dev, claim)) = seats::join_request(ev, active, |d| self.primary_dev == Some(d) || self.seats.iter().any(|s| s.device == d), can_add) else { return false };
        if !claim {
            return true;
        }
        let play = self.play.as_ref().unwrap();
        if self.primary_dev.is_none() {
            self.primary_dev = Some(dev);
            return true;
        }
        self.seat_files.get_or_insert_with(platform::share_loads);
        let car = play.game.config.get("level_car_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        self.seat_rx = Some((dev, seats::load_parts(self.opts.paths.clone(), self.opts.files.clone(), car, play.game.shared.clone())));
        true
    }

    fn manage_seats(&mut self, now_s: f64) {
        let window = self.window_size();
        let (Some(play), Some(gfx)) = (self.play.as_mut(), self.gfx.as_ref()) else { return };
        play.game.systems.can_split = cfg!(not(any(target_os = "ios", target_os = "android")));
        let host = play.game.systems.lobby.as_ref().is_some_and(|l| l.is_host());
        let mut changed = false;
        if !host {
            self.seat_rx = None;
            self.seat_files = None;
            if !self.seats.is_empty() || self.primary_dev.is_some() {
                self.seats.clear();
                self.primary_dev = None;
                changed = true;
            }
        }
        if std::mem::take(&mut play.game.systems.local_remove) {
            changed |= remove_last_player(&mut play.game, &mut self.seat_rx, &mut self.seats, &mut self.primary_dev);
        }
        let ready = self.seat_rx.as_ref().and_then(|(d, rx)| rx.try_recv().ok().map(|r| (*d, r)));
        if let Some((device, parts)) = ready {
            self.seat_rx = None;
            let rects = seats::pane_rects(2 + self.seats.len(), window);
            let car = play.game.config.get("level_car_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let id = format!("local{}", self.seats.len() + 2);
            match parts.and_then(|p| Seat::new(&gfx.gpu, gfx.format, p, id.clone(), device, &car, rects[rects.len() - 1])) {
                Ok(mut seat) => {
                    if let Some(l) = play.game.systems.lobby.as_ref() {
                        let (code, host_id) = (l.code().to_string(), l.me().to_string());
                        seat.play.game.systems.lobby = Some(game::world_systems::run::lobby::Lobby::guest(&code, &id, &host_id));
                        seat.play.game.lobby_joined(&host_id);
                        if self.sound.is_some() {
                            attach_seat(&mut seat.play.game);
                        }
                        self.seats.push(seat);
                        changed = true;
                    }
                }
                Err(e) => platform::warn(&format!("local player: {e}")),
            }
        }
        let slots = slot_labels(self.primary_dev, self.seats.iter().map(|s| s.device), self.seat_rx.as_ref().map(|(d, _)| *d));
        if update_local_slots(&mut play.game, slots) {
            changed = true;
        }
        for s in &mut self.seats {
            s.sync(&gfx.gpu, &self.opts.paths, now_s);
        }
        let split = self.split_active();
        if changed || split != self.was_split {
            self.was_split = split;
            if let Some(p) = self.play.as_mut() {
                p.game.systems.run_rev += 1;
            }
            self.relayout();
        }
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

    fn start_play(&mut self, mut game: Game) -> Result<(), String> {
        let replay = self.opts.inputs.as_deref().map(load_replay).transpose().map_err(|e| format!("inputs: {e}"))?.unwrap_or_default();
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
        let gfx = self.gfx.as_mut().unwrap();
        game.set_yard(gfx.world.yard().to_vec());
        gfx.world.settle_game(&gfx.gpu, &game);
        self.settling = Some((0, 0));
        game.systems.can_quit = !cfg!(any(target_arch = "wasm32", target_os = "ios", target_os = "android"));
        game.systems.can_multiplayer = true;
        let query = Some(platform::storage::take_page_query()).filter(|q| !q.is_empty()).or_else(platform::storage::take_launch_link).unwrap_or_default();
        self.persist.start_in(&mut game, &query, self.opts.files.car.as_deref());
        self.persist.cloud.set_suspended(self.opts.inputs.is_some());
        gfx.shell.touch.active = platform::input::touchscreen() || game.config.bool("mobile_controls_force");
        self.play = Some(Play { game, input: TickInput::default(), log: Vec::new(), replay, alpha: 1.0 });
        Ok(())
    }

    fn sync_bindings(&mut self) {
        let Some(p) = &self.play else { return };
        let saved = p.game.profile.get_setting(BINDINGS_KEY);
        if saved != self.bound.as_ref() {
            self.bound = saved.cloned();
            self.controls.set_bindings(&Remap::new(saved.map(bindings_from_json).unwrap_or_default()));
        }
    }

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

    fn wheel_drives(&self) -> bool {
        self.wheel.active() && seats::first_player_holds_wheel(self.primary_dev, &self.wheel)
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
        if self.opts.wheel_script {
            if !self.scripted {
                self.scripted = true;
                self.wheel = game::input::wheel::Wheel::new(game::input::wheel::script_config());
            }
            if let Some(p) = self.play.as_mut().filter(|p| p.game.menu_up && self.script_from_tick.is_none() && self.gfx.is_some()) {
                p.game.run_key("roam");
                self.script_from_tick = Some(p.game.tick_no as u64);
                self.log.line(format_args!("script: free roam started at tick {}", p.game.tick_no));
            }
            let t = match (self.script_from_tick, self.play.as_ref()) {
                (Some(from), Some(p)) if !p.game.menu_up => (p.game.tick_no as u64).saturating_sub(from) as f64 / 60.0,
                _ => -1.0,
            };
            let (steer, throttle, brake) = if t < 0.0 { (0.0, 0.0, 0.0) } else { game::input::wheel::script_drive(t) };
            self.wheel.feed(game::input::wheel::SCRIPT_STEER, steer);
            self.wheel.feed(game::input::wheel::SCRIPT_THROTTLE, throttle * 2.0 - 1.0);
            self.wheel.feed(game::input::wheel::SCRIPT_BRAKE, brake * 2.0 - 1.0);
        }
        let wheel = self.wheel_drives();
        let wheel_handbrake = self.wheel.handbrake() && seats::first_player_holds_wheel(self.primary_dev, &self.wheel);
        let (throttle, brake) = if wheel { (throttle.max(self.wheel.throttle()), brake.max(self.wheel.brake())) } else { (throttle, brake) };
        let pedal_dz = self.play.as_ref().and_then(|p| game::persist::saved_wheel_feel(&p.game, game::persist::PEDAL_DEADZONE_KEY)).unwrap_or(game::input::wheel::DEFAULT_PEDAL_DEADZONE);
        let (throttle, brake) = (game::input::wheel::apply_pedal_deadzone(throttle, pedal_dz), game::input::wheel::apply_pedal_deadzone(brake, pedal_dz));
        let (left, right) = if wheel {
            let s = self.wheel.steer();
            ((-s).max(0.0), s.max(0.0))
        } else {
            (c.strength(STEER_LEFT).max((-t.steer).max(0.0)), c.strength(STEER_RIGHT).max(t.steer.max(0.0)))
        };
        if let Some(p) = &mut self.play {
            p.game.wheel_driving = wheel;
        }
        let s = [throttle, brake, left, right, c.strength(HANDBRAKE).max(on(wheel_handbrake)), c.strength(SHIFT_UP), c.strength(SHIFT_DOWN), c.strength(NITROUS).max(on(t.nitrous)), 0.0, if wheel { self.wheel.clutch() } else { 0.0 }];
        let edges = self.controls.take_tick_edges();
        let pressed: Vec<usize> = [(RESET_TO_ROAD, game::tick::TICK_RESET), (SHIFT_UP, game::tick::TICK_SHIFT_UP), (SHIFT_DOWN, game::tick::TICK_SHIFT_DOWN)].into_iter().filter(|(a, _)| edges.just_pressed(*a)).map(|(_, bit)| bit).collect();
        let fitted = self.play.as_ref().is_some_and(|p| p.game.car.drivetrain.engine.config.has_nitrous());
        TickInput::pack(&s, &pressed).with_nitrous_throttle(fitted)
    }

    fn lift_loading_when_settled(&mut self) {
        let (Some((quiet, waited)), Some(_), Some(gfx)) = (self.settling, &self.play, &mut self.gfx) else { return };
        self.settling = settle_step(quiet, waited, gfx.shell.menu_open());
        if self.settling.is_none() {
            gfx.shell.end_loading();
        }
    }

    fn pump_streaming(&mut self) {
        let Some(play) = &mut self.play else { return };
        seats::pump_streaming(&mut play.game, &mut self.jobs);
    }

    #[cfg(target_arch = "wasm32")]
    fn save_snapshot(&mut self) {
        let (Some(p), Some(g)) = (&self.play, &self.gfx) else { return };
        let state = g.world.capture(&p.game, ((platform::now_ms() - self.start_ms) / 1000.0) as f32).to_string();
        self.saved_rx = Some(later(async move {
            let sent = platform::post("/state", state).await;
            notice("State sent", "State not sent", sent.map(|()| "?state=state.json".into()))
        }));
    }

    fn save_photo(&mut self) {
        let Some(g) = &self.gfx else { return };
        let (width, height) = g.shell.window;
        let look = render::bloom::Look::from_config(&config::Config::defaults());
        let pixels = render::present::picture(&g.gpu, g.world.renderer.color_view(), g.world.size, (width, height), look);
        self.saved_rx = Some(later(async move {
            let saved = platform::pictures::save(&crate::shot::encode_png(width, height, &pixels.await));
            notice("Photo saved", "Photo failed", saved)
        }));
    }

    fn report_saved(&mut self) {
        let Some((title, detail)) = self.saved_rx.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.saved_rx = None;
        let Some(g) = &mut self.gfx else { return };
        g.shell.banner.show(title, &detail);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_snapshot(&mut self) {
        let (Some(p), Some(g)) = (&self.play, &self.gfx) else { return };
        let dir = std::path::PathBuf::from(format!("snapshots/{}", platform::unix_s() as u64));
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

    fn touch_mode(&mut self, on: bool) {
        if let Some(g) = &mut self.gfx {
            if g.shell.touch.active && !on {
                g.shell.touch.clear();
            }
            g.shell.touch.active = on;
        }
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

    fn mouse_forced(&self) -> bool {
        self.play.as_ref().is_some_and(|p| p.game.config.bool("mobile_controls_force"))
    }
}

impl Player {
    fn mouse_pedal(&mut self, trigger: &str, pressed: bool) {
        let slot = (trigger == "RightTrigger") as usize;
        if pressed {
            let driving = !self.mouse_forced() && self.gfx.as_ref().is_some_and(|g| g.shell.pedal_click(self.mouse_pos));
            if driving {
                self.mouse_pedal_held[slot] = true;
                self.controls.pad_axis(trigger, 1.0);
            }
        } else if std::mem::take(&mut self.mouse_pedal_held[slot]) {
            self.controls.pad_axis(trigger, 0.0);
        }
    }
}

struct FrameTimes {
    period_ms: f64,
    prev_body_ms: f64,
    slept_ms: f64,
    pre_ms: f64,
    frame_ms: f64,
    draw_ms: f64,
    present: present::Timing,
}

impl FrameTimes {
    fn outside_ms(&self) -> f64 {
        self.period_ms - self.prev_body_ms - self.slept_ms - self.pre_ms
    }

    fn is_spike(&self) -> bool {
        self.frame_ms > 25.0 || self.period_ms > 25.0
    }
}

struct SentForce {
    force: f32,
    spring: f32,
    send_ms: f64,
}

fn spike_line(tick: i64, t: &FrameTimes, ffb: &SentForce) -> String {
    format!(
        "spike tick {} period {:.1} ms (slept {:.1}, input {:.1}, outside the frame {:.1}, force feedback send {:.1}) frame {:.1} ms (sim and prepare {:.1}, draw+present {:.1} = encode {:.1} + acquire {:.1} + submit {:.1} + present {:.1} + other {:.1})",
        tick,
        t.period_ms,
        t.slept_ms,
        t.pre_ms,
        t.outside_ms(),
        ffb.send_ms,
        t.frame_ms,
        t.frame_ms - t.draw_ms,
        t.draw_ms,
        t.present.draw_ms,
        t.present.wait_ms,
        t.present.submit_ms,
        t.present.present_ms,
        t.draw_ms - t.present.draw_ms - t.present.wait_ms - t.present.submit_ms - t.present.present_ms
    )
}

#[cfg(test)]
mod spike_tests {
    use super::*;

    #[test]
    fn a_long_stall_is_reported_at_its_full_length_with_the_time_outside_the_frame() {
        let t = FrameTimes { period_ms: 2000.0, prev_body_ms: 400.0, slept_ms: 5.0, pre_ms: 1.0, frame_ms: 8.0, draw_ms: 3.0, present: Default::default() };
        assert!(t.is_spike());
        let line = spike_line(7, &t, &SentForce { force: 0.0, spring: 0.0, send_ms: 0.0 });
        assert!(line.contains("period 2000.0 ms"), "{line}");
        assert!(line.contains("outside the frame 1594.0"), "{line}");
    }
}

fn unplug_wheel<F>(wheel: &mut game::input::wheel::Wheel, ffb: &mut Option<F>, pad: usize) -> bool {
    wheel.unplugged(pad);
    ffb.take_if(|_| !wheel.active()).is_some()
}

fn feel_in(game: &Game, live: bool, dt_s: f32) -> game::input::wheel::FeelIn {
    let c = &game.config;
    let direction = if game::persist::saved_ffb_invert(game) { -1.0 } else { 1.0 };
    game::input::wheel::FeelIn {
        rack_nm: game.car.rack.torque,
        full_nm: c.f64("ffb_full_torque_nm"),
        gain: c.f64("ffb_gain") * game::input::wheel::fitted_grip_scale(game) * game::persist::saved_ffb_scale(game) * direction,
        live,
        dt_s,
        speed_kmh: game.car.vehicle.linear_velocity.length() as f64 * 3.6,
        centre_spring: c.f64("ffb_centre_spring"),
        centre_fade_kmh: c.f64("ffb_centre_fade_kmh"),
        damper: game::persist::saved_ffb_damper(game),
        smoothing_s: c.f64("ffb_smoothing_s"),
        finishing: game.run_finishing(),
    }
}

fn rumble_in(game: &Game, live: bool, fade: f64) -> game::input::rumble::RumbleIn {
    let axle = game.car.drivetrain.front_axle_state();
    game::input::rumble::RumbleIn {
        live,
        in_contact: axle.in_contact,
        speed_ms: game.car.vehicle.linear_velocity.length() as f64,
        road_weight: axle.road_weight,
        tarmac_weight: axle.tarmac_weight,
        lat_used: axle.lat_used,
        abs_active: axle.abs_active,
        strength: game::persist::saved_ffb_rumble(game),
        fade,
    }
}

impl Player {
    fn graphics_ready(&mut self) -> Result<bool, String> {
        if let (None, None, Some(window)) = (&self.gfx, &self.gfx_rx, self.window.clone()) {
            match startup_pending() {
                Some(Ok(false)) => return Ok(false),
                Some(Err(e)) => return Err(e),
                _ => self.gfx_rx = Some(later(setup(window, self.opts.paths.clone(), self.opts.cam.clone(), self.start_car()))),
            }
        }
        if self.gfx.is_none() {
            match self.gfx_rx.as_ref().map(|rx| rx.try_recv()) {
                Some(Ok(Ok((g, sound)))) => {
                    self.log.line(format_args!("adapter {}", g.gpu.adapter_name));
                    self.gfx = Some(g);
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
            let want = g.shell.wants_keyboard();
            if std::mem::replace(&mut self.keyboard_up, want) != want {
                platform::window::set_soft_keyboard(want);
            }
        }
    }

    fn loading_frame(&mut self, dt: f64, seconds: f32) -> Result<(), String> {
        let Some(gfx) = &mut self.gfx else { return Ok(()) };
        gfx.shell.prepare(&gfx.gpu, None, gfx.world.size, dt as f32, seconds);
        let shell = &gfx.shell;
        present::frame(&gfx.gpu, &mut gfx.world, None, Some((&gfx.present, &gfx.surface)), seconds, &mut |p| shell.draw(p));
        platform::signal_ready();
        self.frame_no += 1;
        if self.frame_no >= 2 && self.game_rx.is_none() {
            let mut files = self.opts.files.clone();
            files.car = self.start_car();
            let level = self.gfx.as_ref().map_or(game_loop::Level::Files, |g| game_loop::Level::Baked(g.world.bake()));
            self.game_rx = Some(later(async move { game_loop::load_game_on(&files, level).await }));
        }
        match self.game_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(game)) => self.start_play(game?),
            _ => Ok(()),
        }
    }

    fn draw_split_screen(&mut self, period_s: f64, dt: f64, seconds: f32) {
        let rects = seats::pane_rects(1 + self.seats.len(), self.window_size());
        let (Some(gfx), Some(play)) = (&mut self.gfx, &self.play) else { return };
        gfx.present.soft = gfx.shell.softens_world();
        for s in &mut self.seats {
            s.shell.feed_period(period_s as f32);
            s.frame(&gfx.gpu, dt, seconds);
            s.present.soft = s.shell.softens_world();
        }
        let mut enc = gfx.gpu.device.create_command_encoder(&Default::default());
        gfx.world.draw_game(&play.game, seconds, &mut enc);
        for s in &mut self.seats {
            s.world.draw_game(&s.play.game, seconds, &mut enc);
        }
        let primary_ui = |p: &mut wgpu::RenderPass<'_>| gfx.shell.draw(p);
        let seat_uis: Vec<_> = self.seats.iter().map(|s| move |p: &mut wgpu::RenderPass<'_>| s.shell.draw(p)).collect();
        let mut panes = vec![present::Pane { present: &gfx.present, rect: rects[0], ui: &primary_ui }];
        for ((s, ui), r) in self.seats.iter().zip(&seat_uis).zip(&rects[1..]) {
            panes.push(present::Pane { present: &s.present, rect: *r, ui });
        }
        present::finish_panes(&gfx.gpu, enc, &gfx.surface, &panes);
    }

    fn apply_wheel_settings(&mut self) {
        let (Some(gfx), Some(play)) = (&mut self.gfx, &self.play) else { return };
        if std::mem::take(&mut gfx.shell.ffb_retry) {
            self.ffb_next_try_ms = 0.0;
        }
        if std::mem::take(&mut gfx.shell.wheel_off) {
            self.wheel.disabled = true;
            self.ffb_error = None;
        }
        if let Some(json) = gfx.shell.wheel_config.take() {
            if let Some(config) = game::input::wheel::WheelConfig::from_json(&json) {
                self.wheel.config = config;
                self.wheel.disabled = false;
                if let Err(e) = Storage::new(platform::storage::save_dir()).set(game::input::wheel::WHEEL_FILE, &json) {
                    self.log.line(format_args!("wheel calibration not saved, it will be lost on restart: {e}"));
                }
            }
        }
        for (key, field) in [
            (game::persist::WHEEL_LOCK_KEY, &mut self.wheel.config.lock_share),
            (game::persist::WHEEL_DEADZONE_KEY, &mut self.wheel.config.deadzone),
            (game::persist::WHEEL_LINEARITY_KEY, &mut self.wheel.config.linearity),
        ] {
            if let Some(v) = game::persist::saved_wheel_feel(&play.game, key) {
                *field = v;
            }
        }
    }

    fn open_force_feedback(&mut self) {
        let wheel_drives = self.wheel_drives();
        let (Some(gfx), Some(play)) = (&mut self.gfx, &self.play) else { return };
        let now_ms = platform::now_ms();
        if self.ffb.is_none() && wheel_drives && !self.opts.wheel_script && now_ms >= self.ffb_next_try_ms && self.window.as_deref().is_some_and(|w| w.has_focus()) {
            match self.window.as_deref().map_or(Err("no window".to_string()), platform::ffb::Ffb::open) {
                Ok(f) => {
                    self.log.line(format_args!("ffb opened on {}", f.name));
                    self.ffb = Some(f);
                    self.ffb_error = None;
                    gfx.shell.dismiss_ffb_failed();
                }
                Err(e) => {
                    self.ffb_next_try_ms = now_ms + FFB_RETRY_MS;
                    if !self.ffb_warned {
                        self.log.line(format_args!("ffb not opened (retrying every {:.0} s): {e}", FFB_RETRY_MS / 1000.0));
                        self.ffb_warned = true;
                    }
                    self.ffb_error = Some(e);
                }
            }
        }
        if !gfx.shell.is_loading() && !play.game.menu_up {
            let _ = self.ffb_error.take_if(|e| gfx.shell.show_ffb_failed(e));
        }
    }

    fn send_force_feedback(&mut self, dt: f64) -> SentForce {
        let wheel_drives = self.wheel_drives();
        let mut sent = SentForce { force: f32::NAN, spring: f32::NAN, send_ms: 0.0 };
        let (Some(gfx), Some(play)) = (&mut self.gfx, &self.play) else { return sent };
        if self.ffb.is_none() && !self.opts.wheel_script {
            return sent;
        }
        let game = &play.game;
        let live = game::input::wheel::ffb_live(game::input::wheel::FfbGates {
            wheel_active: wheel_drives,
            menu_up: game.menu_up,
            paused: game.paused,
            replaying: game.systems.playback.is_some(),
            spectating: game.systems.spectate.is_some(),
            loading: gfx.shell.is_loading(),
        });
        let out = self.feel.step(feel_in(game, live, dt as f32));
        (sent.force, sent.spring) = (out.force, out.spring);
        gfx.shell.feed_ffb(out.force);
        if let Some(ffb) = &mut self.ffb {
            let at = platform::now_ms();
            ffb.set(out.force, out.spring, out.damper);
            let params = game::input::rumble::RumbleParams::from_config(&game.config);
            let rumble = game::input::rumble::rumble(&params, &rumble_in(game, live, self.feel.fade() as f64));
            ffb.set_rumble(rumble.amp, rumble.hz);
            sent.send_ms = platform::now_ms() - at;
        }
        sent
    }

    fn log_frame(&mut self, t: &FrameTimes, ffb: &SentForce) {
        let Some(play) = &self.play else { return };
        let look_yaw = play.game.chase.as_ref().map_or(0.0, |c| c.look_yaw());
        let speed_kmh = play.game.car.vehicle.linear_velocity.length() * 3.6;
        self.log.line(format_args!(
            "frame tick={} period_ms={:.1} speed_kmh={:.1} menu={} wheel={} steer={:+.3} thr={:.2} brk={:.2} car_steer_deg={:+.1} rack_nm={:+.2} fade={:.2} smoothed={:+.3} ffb={:+.3} spring={:.2} look_yaw={:+.3} look_stick={:+.2} mouse=({:.0},{:.0}) mouse_dx={:+.1} mouse_moves={} slept_ms={:.1} pre_ms={:.1} ffb_ms={:.1} outside_ms={:.1} alpha={:.2}",
            play.game.tick_no,
            t.period_ms,
            speed_kmh,
            play.game.menu_up,
            self.wheel_drives(),
            self.wheel.steer(),
            self.wheel.throttle(),
            self.wheel.brake(),
            play.game.car.vehicle.params.iter().zip(&play.game.car.vehicle.wheels).find(|(p, _)| p.steers).map_or(0.0, |(_, w)| w.steering.to_degrees()),
            play.game.car.rack.torque,
            self.feel.fade(),
            self.feel.smoothed(),
            ffb.force,
            ffb.spring,
            look_yaw,
            play.game.look_stick,
            self.mouse_pos[0],
            self.mouse_pos[1],
            std::mem::take(&mut self.mouse_dx_sum),
            std::mem::take(&mut self.mouse_moves),
            t.slept_ms,
            t.pre_ms,
            ffb.send_ms,
            t.outside_ms(),
            play.alpha,
        ));
        self.log.flush();
    }

    fn print_spike(&self, t: &FrameTimes, ffb: &SentForce) {
        let Some(play) = &self.play else { return };
        eprintln!("{}", spike_line(play.game.tick_no, t, ffb));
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
        let split = self.split_active();
        if let Some(seat) = self.seats.iter_mut().filter(|_| split).find(|s| s.owns(&ev)) {
            seat.input(&ev);
            return;
        }
        if self.claim_seat(&ev) {
            return;
        }
        if !seats::first_player_hears(&ev, self.primary_dev, |d| self.seats.iter().any(|s| s.device == d), &self.wheel) {
            return;
        }
        if let DeviceEvent::PadRawButton { pad, code, pressed } = &ev {
            if let (Some(g), Some(p)) = (&mut self.gfx, &mut self.play) {
                if g.shell.wheel_setup_takes_button(*pressed) {
                    g.shell.wheel_press(code, &mut p.game);
                    return;
                }
            }
            self.wheel.feed_from(*pad, code, if *pressed { 1.0 } else { 0.0 });
            if let Some(button) = self.wheel.button_for(code, *pressed).and_then(pad_button_of).filter(|_| !self.opts.wheel_script) {
                let pad = if let Some(seats::Device::Pad(first)) = self.primary_dev { first } else { *pad };
                self.input(DeviceEvent::PadButton { pad, button, pressed: *pressed });
            }
            return;
        }
        let mut pause_pulled = false;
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
                self.mouse_dx_sum += dx;
                self.mouse_moves += 1;
                if let Some(p) = &mut self.play {
                    p.game.look_mouse(dx, !cfg!(target_arch = "wasm32") || self.mouse_down);
                }
            }
            DeviceEvent::PadButton { button, pressed, .. } => {
                self.touch_mode(false);
                self.controls.pad_button(&format!("{button:?}"), *pressed);
            }
            DeviceEvent::PadAxis { axis, value, .. } => {
                self.log.line(format_args!("pad_axis {axis:?} {value:+.3}"));
                pause_pulled = axis_starts(&mut self.controls, PAUSE, &format!("{axis:?}"), *value);
            }
            DeviceEvent::PadConnected { pad, connected: false } => {
                if unplug_wheel(&mut self.wheel, &mut self.ffb, *pad) {
                    self.log.line(format_args!("ffb released (wheel unplugged)"));
                }
            }
            DeviceEvent::PadRawAxis { pad, code, value } if !self.opts.wheel_script => {
                self.wheel.feed_from(*pad, code, *value);
                if let Some(g) = &mut self.gfx {
                    g.shell.wheel_axis(code, *value);
                }
            }
            _ => {}
        }
        let menu_up = self.play.as_ref().is_none_or(|p| p.game.menu_up);
        let Some(ev) = shell_event(&self.controls, menu_up, pause_pulled, &ev) else { return };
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
        self.play.as_ref().is_some_and(|p| p.game.systems.lobby.is_some())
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

pub fn pad_button_of(b: game::input::wheel::WheelButton) -> Option<PadButton> {
    use game::input::wheel::WheelButton as W;
    Some(match b {
        W::ShiftUp => PadButton::RightShoulder,
        W::ShiftDown => PadButton::LeftShoulder,
        W::Nitrous => PadButton::West,
        W::Accept => PadButton::South,
        W::Back => PadButton::East,
        W::DPadUp => PadButton::DPadUp,
        W::DPadDown => PadButton::DPadDown,
        W::DPadLeft => PadButton::DPadLeft,
        W::DPadRight => PadButton::DPadRight,
        W::Pause => PadButton::Start,
        W::Handbrake => return None,
    })
}

fn saved_wheel() -> game::input::wheel::WheelConfig {
    use game::input::wheel::{WheelConfig, WHEEL_FILE};
    let Some(text) = Storage::new(platform::storage::save_dir()).get(WHEEL_FILE) else { return WheelConfig::default() };
    WheelConfig::from_json(&text).unwrap_or_else(|| {
        platform::warn(&format!("{WHEEL_FILE} in the save folder does not parse, so the wheel is not set up: run viewer --setup-wheel to set it up again"));
        WheelConfig::default()
    })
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
