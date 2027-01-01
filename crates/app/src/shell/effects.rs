//! Carries out what a menu asked for, and shows the menu the settings the player has saved.

use super::photo::Photo;
use super::{Shell, DEV_MODE_KEY};
use game::hud::live::teleport_anywhere;
use game::input::remap::SETTING_KEY as BINDINGS_KEY;
use game::pages::menus::Effect;
use game::Game;

impl Shell {
    pub(super) fn apply(&mut self, fx: Vec<Effect>, game: &mut Game) {
        let save = |game: &mut Game, key: &str, value: serde_json::Value| game.profile.set_setting(key, value, platform::now_ms() / 1000.0);
        for e in fx {
            match e {
                Effect::ResetToRoad => game.reset_to_road(),
                Effect::Respawn => game.respawn(),
                Effect::Tune(key, v) => game::fitting::set_tuning(game, &key, v as f64),
                Effect::FfbRetry => self.ffb_retry = true,
                Effect::FfbWheelOff => self.wheel_off = true,
                Effect::WheelConfig(json) => self.wheel_config = Some(json),
                Effect::RunKey(k) => game.run_key(&k),
                Effect::QuitRun => game.run_quit(),
                Effect::DevMode(on) => {
                    save(game, DEV_MODE_KEY, on.into());
                    if on {
                        game.dev_own_all_cars();
                    }
                }
                Effect::DevMoney => game.dev_add_money(game::pages::settings::DEV_MONEY_GRANT),
                Effect::DevWeather(id) => game.dev_force_weather(&id),
                Effect::OpenMap if !game.can_open_map() => {}
                Effect::OpenMap => {
                    let screen = self.safe_size();
                    if let Some(l) = &mut self.live {
                        let t = &game.car.vehicle.transform;
                        l.page.anywhere = teleport_anywhere(game);
                        l.open_at([t.origin.x, t.origin.z], screen);
                    }
                }
                Effect::DevTeleportAnywhere(on) => save(game, game::hud::live::TELEPORT_ANYWHERE_KEY, on.into()),
                Effect::Master(v) => {
                    game.audio.set_master_volume(v as f64);
                    save(game, game::audio::MASTER_VOLUME_KEY, (v as f64).into());
                }
                Effect::FfbScale(v) => save(game, game::persist::FFB_SCALE_KEY, (v as f64).into()),
                Effect::FfbInvert(on) => save(game, game::persist::FFB_INVERT_KEY, on.into()),
                Effect::WheelLock(v) => save(game, game::persist::WHEEL_LOCK_KEY, (v as f64).into()),
                Effect::PedalDeadzone(v) => save(game, game::persist::PEDAL_DEADZONE_KEY, (v as f64).into()),
                Effect::WheelLinearity(v) => save(game, game::persist::WHEEL_LINEARITY_KEY, (v as f64).into()),
                Effect::FfbRumble(v) => save(game, game::persist::FFB_RUMBLE_KEY, (v as f64).into()),
                Effect::FfbDamper(v) => save(game, game::persist::FFB_DAMPER_KEY, (v as f64).into()),
                Effect::Music(v) => {
                    game.audio.set_music_volume(v as f64);
                    save(game, game::audio::MUSIC_VOLUME_KEY, (v as f64).into());
                }
                Effect::Effects(v) => {
                    game.audio.set_effects_volume(v as f64);
                    save(game, game::audio::EFFECTS_VOLUME_KEY, (v as f64).into());
                }
                Effect::Engine(v) => {
                    game.audio.set_engine_volume(v as f64);
                    save(game, game::audio::ENGINE_VOLUME_KEY, (v as f64).into());
                }
                Effect::Camera(m) => {
                    if game.cameras.as_mut().is_some_and(|c| c.set_mode(m)) {
                        save(game, game::camera::manager::SETTING_KEY, m.into());
                    }
                }
                Effect::Fps(v) => save(game, game::shell::fps::SETTING_KEY, v.into()),
                Effect::Bindings(v) => save(game, BINDINGS_KEY, v),
                Effect::PhotoMode => {
                    if let Some(p) = Photo::enter(game) {
                        self.photo = Some(p);
                    }
                }
                Effect::Scheme(v) => save(game, game::touch::SETTING_KEY, v.into()),
                Effect::Fullscreen(on) => self.fullscreen_request = Some(on),
                Effect::Landscape => self.landscape_request = true,
                Effect::RacingLine(v) => save(game, game::world_systems::run::game::RACING_LINE_KEY, v.into()),
                Effect::Mirror(on) => save(game, game::hud::live::MIRROR_KEY, on.into()),
                Effect::TrapFlash(on) => save(game, game::trap_scene::FLASH_KEY, on.into()),
                Effect::SteerAssist(on) => save(game, game::tick::STEER_ASSIST_KEY, on.into()),
                Effect::ManualGearbox(on) => save(game, game::tick::MANUAL_GEARBOX_KEY, on.into()),
                Effect::WipeProgress => {}
            }
        }
        self.hold(game);
    }

    pub(super) fn show_saved_settings(&mut self, game: &Game) {
        let m = &mut self.menus.model;
        m.racing_line = game::world_systems::run::game::racing_line(game) as i64;
        m.mirror = game::hud::live::mirror_on(game);
        m.trap_flash = game::trap_scene::flash_on(game);
        m.steer_assist = game::tick::steer_assist_on(game);
        m.manual_gearbox = game::tick::manual_gearbox_on(game);
        let (master, music, effects, engine) = game::persist::saved_volumes(game);
        m.master = master as f32;
        m.music = music as f32;
        m.effects = effects as f32;
        m.engine = engine as f32;
        m.ffb = game::persist::saved_ffb_slider(game) as f32;
        m.ffb_damper = game::persist::saved_ffb_damper(game) as f32;
        m.ffb_rumble = game::persist::saved_ffb_rumble(game) as f32;
        m.ffb_invert = game::persist::saved_ffb_invert(game);
        m.wheel_lock = game::persist::saved_wheel_feel(game, game::persist::WHEEL_LOCK_KEY).unwrap_or(m.wheel_lock);
        m.wheel_linearity = game::persist::saved_wheel_feel(game, game::persist::WHEEL_LINEARITY_KEY).unwrap_or(m.wheel_linearity);
        m.pedal_deadzone = game::persist::saved_wheel_feel(game, game::persist::PEDAL_DEADZONE_KEY).unwrap_or(m.pedal_deadzone);
        m.fps = game::shell::fps::saved_or_default(&game.profile, &game.config, self.touch.active);
        if let Some(c) = &game.cameras {
            m.camera = c.mode() as i64;
        }
        m.scheme = game::touch::scheme_from_setting(game.profile.get_setting(game::touch::SETTING_KEY));
        m.touch = self.touch.active;
        let bindings = game.profile.get_setting(BINDINGS_KEY);
        if bindings != self.shown_bindings.as_ref() {
            self.shown_bindings = bindings.cloned();
            self.menus.set_bindings(bindings.unwrap_or(&serde_json::Value::Null));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{game, shell};
    use super::*;

    #[test]
    fn a_setting_changed_in_the_menu_is_what_the_menu_shows_next_frame() {
        let Some((gpu, mut shell)) = shell() else { return };
        let mut game = game();
        type Slider = (fn(f32) -> Effect, fn(&Shell) -> f32);
        type Switch = (fn(bool) -> Effect, fn(&Shell) -> bool);
        let sliders: [Slider; 10] = [
            (Effect::Master, |s| s.menus.model.master),
            (Effect::Music, |s| s.menus.model.music),
            (Effect::Effects, |s| s.menus.model.effects),
            (Effect::Engine, |s| s.menus.model.engine),
            (Effect::FfbScale, |s| s.menus.model.ffb),
            (Effect::FfbDamper, |s| s.menus.model.ffb_damper),
            (Effect::FfbRumble, |s| s.menus.model.ffb_rumble),
            (Effect::WheelLock, |s| s.menus.model.wheel_lock),
            (Effect::PedalDeadzone, |s| s.menus.model.pedal_deadzone),
            (Effect::WheelLinearity, |s| s.menus.model.wheel_linearity),
        ];
        let switches: [Switch; 5] = [
            (Effect::FfbInvert, |s| s.menus.model.ffb_invert),
            (Effect::Mirror, |s| s.menus.model.mirror),
            (Effect::TrapFlash, |s| s.menus.model.trap_flash),
            (Effect::SteerAssist, |s| s.menus.model.steer_assist),
            (Effect::ManualGearbox, |s| s.menus.model.manual_gearbox),
        ];
        let values: Vec<f32> = (0..sliders.len()).map(|i| 0.125 + i as f32 / 16.0).collect();
        for line in 0..4 {
            shell.apply(vec![Effect::RacingLine(line)], &mut game);
            shell.prepare(&gpu, Some(&game), (640, 360), 0.0, 0.0);
            assert_eq!(shell.menus.model.racing_line, line);
        }
        for on in [true, false] {
            let fx = sliders.iter().zip(&values).map(|((set, _), v)| set(*v)).chain(switches.iter().map(|(set, _)| set(on))).collect();
            shell.apply(fx, &mut game);
            shell.prepare(&gpu, Some(&game), (640, 360), 0.0, 0.0);
            assert_eq!(sliders.map(|(_, shown)| shown(&shell)).to_vec(), values);
            assert_eq!(switches.map(|(_, shown)| shown(&shell)), [on; 5]);
        }
    }

    #[test]
    fn resetting_the_audio_settings_applies_and_saves_the_default_volumes_and_nothing_else() {
        use game::pages::{common::Entry, run::RunPage};
        use ui::nav::Action;
        let Some((_, mut shell)) = shell() else { return };
        let mut game = game();
        let volumes = |g: &Game| {
            let (master, music, effects, engine) = game::persist::saved_volumes(g);
            [master, music, effects, engine].map(|v| v as f32)
        };
        let fresh = volumes(&game);
        shell.apply(vec![Effect::Master(0.9), Effect::Music(0.9), Effect::Engine(0.9), Effect::Effects(0.2), Effect::Mirror(true)], &mut game);
        shell.menus.open_run(RunPage { id: "main".into(), entries: vec![Entry::new("settings", "Settings")], ..Default::default() });
        let mut fx = Vec::new();
        for key in ["settings", "audio", "reset_audio"] {
            shell.menus.tree.focus = shell.menus.page.as_ref().unwrap().node(key);
            fx = shell.menus.press(Action::Accept);
        }
        shell.apply(fx, &mut game);
        assert_eq!(volumes(&game), fresh);
        assert!(game::hud::live::mirror_on(&game), "other settings stay");
    }

    #[test]
    fn typing_or_deleting_a_join_code_letter_is_heard() {
        use game::pages::menu_sound::MenuSound;
        use platform::input::DeviceEvent;
        let Some((_, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        game.systems.run_screen = game::world_systems::run::game::Screen::JoinCode;
        for ev in [DeviceEvent::Text("q".into()), DeviceEvent::Key { code: "Backspace".into(), pressed: true }] {
            shell.input(&ev, &mut game);
            assert_eq!(shell.menus.take_sounds(), [MenuSound::Move], "{ev:?}");
        }
        shell.input(&DeviceEvent::Key { code: "Backspace".into(), pressed: true }, &mut game);
        assert!(shell.menus.take_sounds().is_empty(), "nothing left to delete");
    }

    #[test]
    fn a_menu_sound_asked_for_is_sent_to_the_audio_device() {
        let Some((_, mut shell)) = shell() else { return };
        let mut game = game();
        game.audio = game::audio::Audio::new(&game.config, 0, false, false);
        game.audio.take_commands();
        shell.menus.code_typed();
        shell.run_step(&mut game);
        assert!(game.audio.take_commands().iter().any(|c| matches!(c, synth::mix::Command::Shot(_))));
    }

    #[test]
    fn cancelling_a_key_capture_from_the_keyboard_or_pad_sounds_like_back() {
        use game::pages::{common::Entry, menu_sound::MenuSound, run::RunPage};
        use platform::input::{DeviceEvent, PadButton};
        use ui::nav::Action;
        let Some((_, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        let pad = |button| DeviceEvent::PadButton { pad: 0, button, pressed: true };
        shell.menus.open_run(RunPage { id: "main".into(), entries: vec![Entry::new("settings", "Settings")], ..Default::default() });
        for key in ["settings", "controls", "bindings"] {
            shell.menus.tree.focus = shell.menus.page.as_ref().unwrap().node(key);
            shell.menus.press(Action::Accept);
        }
        for ev in [DeviceEvent::Key { code: "Escape".into(), pressed: true }, pad(PadButton::East), pad(PadButton::Start)] {
            shell.menus.tree.focus = shell.menus.page.as_ref().unwrap().node("keyboard:handbrake");
            shell.menus.press(Action::Accept);
            assert!(shell.menus.is_capturing());
            shell.menus.take_sounds();
            shell.input(&ev, &mut game);
            assert!(!shell.menus.is_capturing());
            assert_eq!(shell.menus.take_sounds(), [MenuSound::Back], "{ev:?}");
        }
    }

    #[test]
    fn a_player_with_only_a_gamepad_can_leave_a_slot_that_waits_for_a_key() {
        use game::pages::{common::Entry, run::RunPage};
        use platform::input::{DeviceEvent, PadButton};
        use ui::nav::Action;
        let Some((_, mut shell)) = shell() else { return };
        let mut game = game();
        let press = |button| DeviceEvent::PadButton { pad: 0, button, pressed: true };
        shell.menus.open_run(RunPage { id: "main".into(), entries: vec![Entry::new("settings", "Settings")], ..Default::default() });
        for key in ["settings", "controls", "bindings"] {
            shell.menus.tree.focus = shell.menus.page.as_ref().unwrap().node(key);
            shell.menus.press(Action::Accept);
        }
        for (slot, button, waits) in [
            ("keyboard:handbrake", PadButton::East, false),
            ("keyboard:handbrake", PadButton::Start, false),
            ("keyboard:handbrake", PadButton::North, true),
            ("controller:handbrake", PadButton::East, false),
        ] {
            shell.menus.cancel_capture();
            shell.menus.tree.focus = shell.menus.page.as_ref().unwrap().node(slot);
            shell.menus.press(Action::Accept);
            assert!(shell.menus.is_capturing());
            shell.input(&press(button), &mut game);
            assert_eq!(shell.menus.is_capturing(), waits, "{slot} {button:?}");
            assert!(shell.menus.page.as_ref().unwrap().node(slot).is_some(), "{slot} {button:?} stays on the page");
            assert_eq!(shell.menus.remap.bindings.is_empty(), slot.starts_with("keyboard"), "{slot} {button:?}");
        }
    }

    #[test]
    fn a_rebind_from_the_main_menus_settings_keeps_the_ones_saved_before() {
        use game::input::actions::Ev;
        use game::input::remap::{bindings_from_json, bindings_to_json, Remap, SLOT_KEYBOARD};
        use game::input::{ACCELERATE, HANDBRAKE};
        use game::pages::{common::Entry, run::RunPage};
        use ui::nav::Action;
        let Some((gpu, mut shell)) = shell() else { return };
        let mut game = game();
        let mut saved = Remap::default();
        saved.rebind(ACCELERATE, SLOT_KEYBOARD, Ev::Key(75));
        game.profile.set_setting(BINDINGS_KEY, bindings_to_json(&saved.bindings), 0.0);
        game.profile.set_setting(game::touch::SETTING_KEY, game::touch::SCHEME_TILT_GAS_BRAKE.into(), 0.0);
        shell.touch.active = true;
        shell.prepare(&gpu, Some(&game), (640, 360), 0.0, 0.0);
        assert_eq!((shell.menus.model.scheme, shell.menus.model.touch), (game::touch::SCHEME_TILT_GAS_BRAKE, true));

        shell.touch.active = false;
        shell.prepare(&gpu, Some(&game), (640, 360), 0.0, 0.0);
        shell.menus.open_run(RunPage { id: "main".into(), entries: vec![Entry::new("settings", "Settings")], ..Default::default() });
        for key in ["settings", "controls", "bindings", "keyboard:handbrake"] {
            if let Some(n) = shell.menus.page.as_ref().unwrap().node(key) {
                shell.menus.tree.focus = Some(n);
            }
            shell.menus.press(Action::Accept);
        }
        assert!(shell.menus.is_capturing());
        let fx = shell.menus.capture(Ev::Key(76));
        shell.apply(fx, &mut game);
        let kept = Remap::new(bindings_from_json(game.profile.get_setting(BINDINGS_KEY).unwrap()));
        assert_eq!(kept.current_event(HANDBRAKE, SLOT_KEYBOARD), Some(Ev::Key(76)));
        assert_eq!(kept.current_event(ACCELERATE, SLOT_KEYBOARD), Some(Ev::Key(75)));

        game.profile.erase_setting(BINDINGS_KEY, 0.0);
        shell.prepare(&gpu, Some(&game), (640, 360), 0.0, 0.0);
        assert!(shell.menus.remap.bindings.is_empty(), "a save without rebinds shows the defaults");
    }
}
