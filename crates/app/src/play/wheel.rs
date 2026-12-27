//! The racing wheel: its saved calibration, and the force and rumble sent back to it.

use super::Player;
use crate::seats;
use game::Game;
use platform::storage::Storage;

const FFB_RETRY_MS: f64 = 1000.0;

pub(super) struct SentForce {
    pub(super) force: f32,
    pub(super) spring: f32,
    pub(super) send_ms: f64,
}

pub(super) fn saved_wheel() -> game::input::wheel::WheelConfig {
    use game::input::wheel::{WheelConfig, WHEEL_FILE};
    let Some(text) = Storage::new(platform::storage::save_dir()).get(WHEEL_FILE) else { return WheelConfig::default() };
    WheelConfig::from_json(&text).unwrap_or_else(|| {
        platform::warn(&format!("{WHEEL_FILE} in the save folder does not parse, so the wheel is not set up: run viewer --setup-wheel to set it up again"));
        WheelConfig::default()
    })
}

pub(super) fn unplug_wheel<F>(wheel: &mut game::input::wheel::Wheel, ffb: &mut Option<F>, pad: usize) -> bool {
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
    pub(super) fn wheel_drives(&self) -> bool {
        self.wheel.active() && seats::first_player_holds_wheel(self.first.device, &self.wheel)
    }

    pub(super) fn apply_wheel_settings(&mut self) {
        let (Some(view), Some(play)) = (&mut self.first.view, &self.first.play) else { return };
        if std::mem::take(&mut view.shell.ffb_retry) {
            self.ffb_next_try_ms = 0.0;
        }
        if std::mem::take(&mut view.shell.wheel_off) {
            self.wheel.disabled = true;
            self.ffb_error = None;
        }
        if let Some(json) = view.shell.wheel_config.take() {
            if let Some(config) = game::input::wheel::WheelConfig::from_json(&json) {
                self.wheel.config = config;
                self.wheel.disabled = false;
                if let Err(e) = Storage::new(platform::storage::save_dir()).set(game::input::wheel::WHEEL_FILE, &json) {
                    self.log.line(format_args!("wheel calibration not saved, it will be lost on restart: {e}"));
                }
            }
        }
        game::persist::apply_wheel_feel(&play.game, &mut self.wheel.config);
    }

    pub(super) fn open_force_feedback(&mut self) {
        let wheel_drives = self.wheel_drives();
        let (Some(view), Some(play)) = (&mut self.first.view, &self.first.play) else { return };
        let now_ms = platform::now_ms();
        if self.ffb.is_none() && wheel_drives && !self.opts.wheel_script && now_ms >= self.ffb_next_try_ms && self.window.as_deref().is_some_and(|w| w.has_focus()) {
            match self.window.as_deref().map_or(Err("no window".to_string()), platform::ffb::Ffb::open) {
                Ok(f) => {
                    self.log.line(format_args!("ffb opened on {}", f.name));
                    self.ffb = Some(f);
                    self.ffb_error = None;
                    view.shell.dismiss_ffb_failed();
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
        if !view.shell.is_loading() && !play.game.menu_up {
            let _ = self.ffb_error.take_if(|e| view.shell.show_ffb_failed(e));
        }
    }

    pub(super) fn send_force_feedback(&mut self, dt: f64) -> SentForce {
        let wheel_drives = self.wheel_drives();
        let mut sent = SentForce { force: f32::NAN, spring: f32::NAN, send_ms: 0.0 };
        let (Some(view), Some(play)) = (&mut self.first.view, &self.first.play) else { return sent };
        if self.ffb.is_none() && !self.opts.wheel_script {
            return sent;
        }
        let game = &play.game;
        let live = game::input::wheel::ffb_live(game::input::wheel::FfbGates {
            wheel_active: wheel_drives,
            menu_up: game.menu_up,
            paused: game.paused,
            replaying: game.systems.playback().is_some(),
            spectating: game.systems.spectating().is_some(),
            loading: view.shell.is_loading(),
        });
        let out = self.feel.step(feel_in(game, live, dt as f32));
        (sent.force, sent.spring) = (out.force, out.spring);
        view.shell.feed_ffb(out.force);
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
}

#[cfg(test)]
mod force_feedback_tests {
    use super::*;
    use crate::play::test_game;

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
