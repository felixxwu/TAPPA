//! Turns key, pad, wheel, mouse and finger events into the driving input each tick reads, and passes on what the menus should hear.

use super::wheel::unplug_wheel;
use super::Player;
use crate::seats;
use game::input::actions::{Ev, Input};
use game::input::remap::{bindings_from_json, Remap, SETTING_KEY as BINDINGS_KEY};
use game::input::{ACCELERATE, BRAKE_REVERSE, HANDBRAKE, NITROUS, PAUSE, RESET_TO_ROAD, SHIFT_DOWN, SHIFT_UP, STEER_LEFT, STEER_RIGHT, TOGGLE_DEBUG_ARROWS, TOGGLE_MAP, TOGGLE_PERF_OVERLAY};
use game::tick::TickInput;
use platform::input::{Button, DeviceEvent, PadButton, TouchKind};

const MOUSE_FINGER: u64 = u64::MAX;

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

fn pad_button_of(b: game::input::wheel::WheelButton) -> Option<PadButton> {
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

impl Player {
    pub(super) fn hear(&mut self, ev: DeviceEvent) {
        let (split, shared) = (self.split_active(), self.keyboard_shared());
        let from = seats::source(&ev, shared);
        if let Some(seat) = self.seats.iter_mut().filter(|_| split).find(|s| Some(s.device) == from) {
            let ev = if shared && seat.device == seats::Device::Keyboard { seats::right_half_key(ev, seat.shell.wants_keyboard()) } else { Some(ev) };
            if let Some(ev) = ev {
                seat.input(&ev);
            }
            return;
        }
        if self.claim_seat(&ev) {
            return;
        }
        if !seats::first_player_hears(&ev, self.primary_dev, |d| self.seats.iter().any(|s| s.device == d), &self.wheel) {
            return;
        }
        let typing = self.gfx.as_ref().is_some_and(|g| g.shell.wants_keyboard());
        let Some(ev) = (if shared { seats::right_half_key(ev, typing) } else { Some(ev) }) else { return };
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
                self.hear(DeviceEvent::PadButton { pad, button, pressed: *pressed });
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
                let moved = self.controls.pad_axis(&format!("{axis:?}"), *value);
                pause_pulled = moved.just_pressed(PAUSE);
                if moved.any_pressed() {
                    self.touch_mode(false);
                }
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

    pub(super) fn sync_bindings(&mut self) {
        let whole_keyboard = !(self.keyboard_shared() && self.primary_dev.is_some_and(seats::Device::is_keyboard));
        let Some(p) = &self.play else { return };
        let saved = p.game.profile.get_setting(BINDINGS_KEY).filter(|_| whole_keyboard);
        if saved != self.bound.as_ref() {
            self.bound = saved.cloned();
            self.controls.set_bindings(&Remap::new(saved.map(bindings_from_json).unwrap_or_default()));
        }
    }

    pub(super) fn drive_input(&mut self) -> TickInput {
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
            p.game.touch_driving = !wheel && self.gfx.as_ref().is_some_and(|g| g.shell.touch.active);
        }
        let s = [throttle, brake, left, right, c.strength(HANDBRAKE).max(on(wheel_handbrake)), c.strength(SHIFT_UP), c.strength(SHIFT_DOWN), c.strength(NITROUS).max(on(t.nitrous)), 0.0, if wheel { self.wheel.clutch() } else { 0.0 }];
        let edges = self.controls.take_tick_edges();
        let pressed: Vec<usize> = [(RESET_TO_ROAD, game::tick::TICK_RESET), (SHIFT_UP, game::tick::TICK_SHIFT_UP), (SHIFT_DOWN, game::tick::TICK_SHIFT_DOWN)].into_iter().filter(|(a, _)| edges.just_pressed(*a)).map(|(_, bit)| bit).collect();
        let fitted = self.play.as_ref().is_some_and(|p| p.game.car.drivetrain.engine.config.has_nitrous());
        TickInput::pack(&s, &pressed).with_nitrous_throttle(fitted)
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

    fn touch_mode(&mut self, on: bool) {
        if let Some(g) = &mut self.gfx {
            if g.shell.touch.active && !on {
                g.shell.touch.clear();
            }
            g.shell.touch.active = on;
        }
    }

    pub(super) fn let_go_of_look(&mut self) {
        self.mouse_down = false;
        self.look_touch = None;
        if let Some(chase) = self.play.as_mut().and_then(|p| p.game.chase.as_mut()) {
            chase.paused();
        }
    }

    fn mouse_forced(&self) -> bool {
        self.play.as_ref().is_some_and(|p| p.game.config.bool("mobile_controls_force"))
    }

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

#[cfg(test)]
mod trigger_tests {
    use super::*;
    use crate::play::{idle_player, test_game, Play};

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
    fn a_saved_rebind_reaches_the_controls() {
        let mut remap = Remap::default();
        assert!(remap.rebind(ACCELERATE, "keyboard", raw_binding(&DeviceEvent::Key { code: "KeyT".into(), pressed: true }).unwrap()));
        let mut game = test_game();
        game.profile.set_setting(BINDINGS_KEY, game::input::remap::bindings_to_json(&remap.bindings), 0.0);
        let mut player = idle_player();
        player.play = Some(Play::new(game));
        player.sync_bindings();
        player.controls.key("KeyT", true);
        assert_eq!(player.controls.strength(ACCELERATE), 1.0);
    }

    #[test]
    fn a_shared_keyboard_drives_with_the_default_keys_and_the_saved_ones_return_afterwards() {
        use crate::seats::{test_seat, Device};
        let Some((_gpu, seat)) = test_seat(Device::KeyboardLeft) else { return };
        let mut remap = Remap::default();
        assert!(remap.rebind(ACCELERATE, "keyboard", raw_binding(&DeviceEvent::Key { code: "KeyT".into(), pressed: true }).unwrap()));
        let mut game = test_game();
        game.profile.set_setting(BINDINGS_KEY, game::input::remap::bindings_to_json(&remap.bindings), 0.0);
        let mut player = idle_player();
        player.primary_dev = Some(Device::Keyboard);
        player.seats.push(seat);
        player.play = Some(Play::new(game));
        let mut drives = |shared: bool, code: &str| {
            player.play.as_mut().unwrap().game.systems.lobby_offer = shared.then(Default::default);
            player.sync_bindings();
            player.controls.key(code, true);
            let strength = player.controls.strength(ACCELERATE);
            player.controls.key(code, false);
            strength
        };
        assert_eq!((drives(false, "KeyT"), drives(false, "ArrowUp")), (1.0, 0.0));
        assert_eq!((drives(true, "KeyT"), drives(true, "ArrowUp")), (0.0, 1.0));
        assert_eq!((drives(false, "KeyT"), drives(false, "ArrowUp")), (1.0, 0.0));
    }

    #[test]
    fn pause_on_a_trigger_fires_once_per_pull() {
        let mut remap = Remap::default();
        assert!(remap.rebind(PAUSE, "controller", Ev::Motion { axis: 5, value: 1.0 }));
        let mut c = Input::new(&remap);
        let starts: Vec<bool> = [0.05, 0.5, 0.9, 1.0, 0.6, 0.0, 0.7].into_iter().map(|v| c.pad_axis("RightTrigger", v).just_pressed(PAUSE)).collect();
        assert_eq!(starts, [false, true, false, false, false, false, true]);
    }

    #[test]
    fn a_push_on_a_stick_or_trigger_counts_as_using_the_pad_and_a_drifting_one_does_not() {
        let mut c = Input::new(&Remap::default());
        for axis in ["LeftX", "RightX", "LeftTrigger", "RightTrigger"] {
            let used: Vec<bool> = [0.0, 0.05, -0.05, 0.7, 0.8, 0.0].into_iter().map(|v| c.pad_axis(axis, v).any_pressed()).collect();
            assert_eq!(used, [false, false, false, true, false, false], "{axis}");
        }
    }

    #[test]
    fn half_a_trigger_is_part_throttle() {
        let mut c = Input::new(&Remap::default());
        c.pad_axis("RightTrigger", 0.6);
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

#[cfg(test)]
mod first_player_wheel_tests {
    use super::*;
    use crate::play::idle_player;
    use game::input::wheel::{script_config, ButtonBind, WheelButton, SCRIPT_STEER, SCRIPT_THROTTLE};

    const WHEEL_PAD: usize = 4;

    fn player_with_a_turned_wheel() -> Player {
        let mut player = idle_player();
        player.wheel = game::input::wheel::Wheel::new(script_config());
        player.wheel.config.buttons.push(ButtonBind { button: WheelButton::Handbrake, code: "lever".into() });
        for (code, value) in [(SCRIPT_STEER, -0.5), (SCRIPT_THROTTLE, 1.0)] {
            player.hear(DeviceEvent::PadRawAxis { pad: WHEEL_PAD, code: code.into(), value });
        }
        player.hear(DeviceEvent::PadRawButton { pad: WHEEL_PAD, code: "lever".into(), pressed: true });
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
                seats::Device::Keyboard | seats::Device::KeyboardLeft => player.hear(DeviceEvent::Key { code: "KeyD".into(), pressed: true }),
                seats::Device::Pad(pad) => player.hear(DeviceEvent::PadAxis { pad, axis: platform::input::PadAxis::LeftX, value: 1.0 }),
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
            player.hear(DeviceEvent::PadConnected { pad: WHEEL_PAD, connected: false });
            assert_eq!(steer_throttle_handbrake(&mut player), (0.0, 0.0, 0.0));
        }
    }
}

#[cfg(test)]
mod look_focus_tests {
    use super::*;
    use crate::play::{idle_player, test_game, Play};
    use game::camera::{CameraManager, ChaseCamera, ChaseParams};
    use platform::{lifecycle::Lifecycle, window::App};

    fn driving_player() -> Player {
        let mut game = test_game();
        game.menu_up = false;
        game.chase = Some(ChaseCamera::new(ChaseParams::from_config(&game.config, 9.8)));
        game.cameras = Some(CameraManager::new(&game.config, None));
        let mut player = idle_player();
        player.play = Some(Play::new(game));
        player
    }

    fn yaw(player: &Player) -> f64 {
        player.play.as_ref().unwrap().game.chase.as_ref().unwrap().look_yaw()
    }

    #[test]
    fn a_pointer_that_comes_back_somewhere_else_does_not_swing_the_camera() {
        let mut player = driving_player();
        player.hear(DeviceEvent::MouseMove { x: 10.0, y: 0.0 });
        player.lifecycle(Lifecycle::FocusLost);
        player.hear(DeviceEvent::MouseMove { x: 310.0, y: 0.0 });
        assert_eq!(yaw(&player), 0.0, "the first move after leaving");
        player.lifecycle(Lifecycle::FocusGained);
        player.hear(DeviceEvent::MouseMove { x: 110.0, y: 0.0 });
        assert_eq!(yaw(&player), 0.0, "the first move after returning");
        player.hear(DeviceEvent::MouseMove { x: 120.0, y: 0.0 });
        assert_ne!(yaw(&player), 0.0, "the mouse still looks");
    }

    #[test]
    fn a_button_or_finger_held_while_the_window_goes_away_stops_looking() {
        for away in [Lifecycle::FocusLost, Lifecycle::Hidden, Lifecycle::Paused] {
            let mut player = driving_player();
            player.hear(DeviceEvent::MouseButton { button: Button::Left, pressed: true });
            player.play.as_mut().unwrap().game.look_touch_pressed(1, false);
            player.look_touch = Some((1, 0.0));
            player.lifecycle(away);
            assert!(!player.mouse_down && player.look_touch.is_none(), "{away:?}");
            player.play.as_mut().unwrap().game.look_touch_drag(1, 50.0);
            assert_eq!(yaw(&player), 0.0, "{away:?}");
        }
    }
}
