//! Photo mode: the free camera, the keys, sticks and fingers that steer it, and the picture it takes.

use super::{eye_row, shift_quads, Shell};
use game::hud::chrome;
use game::shell::photo::{pad_move, PhotoCamera, PhotoParams, STICK_DEADZONE};
use game::Game;
use gdcompat::Vec3;
use platform::input::{Button, DeviceEvent, PadButton, TouchKind};
use ui::{DrawList, FontMetrics};

pub(super) struct Photo {
    cam: PhotoCamera,
    held: std::collections::HashSet<String>,
    pad: [f32; 6],
    pad_zoom: [bool; 2],
    pointers: Vec<(Pointer, [f32; 2])>,
    look: [f64; 2],
    legend: bool,
    shot: Shot,
}

#[derive(Clone, Copy, PartialEq)]
enum Pointer {
    Mouse,
    Finger(u64),
}

#[derive(PartialEq)]
enum Shot {
    Idle,
    Asked,
    Ready,
}

const PHOTO_LEGEND: [&str; 3] = ["Photo mode   WASD move   Shift / Ctrl up / down   drag look   wheel zoom   B boost", "P photo   H hide this   Esc exit", "Pad: sticks move and look   triggers up / down   LB / RB zoom   X photo   Start exit"];

impl Photo {
    pub(super) fn enter(game: &Game) -> Option<Photo> {
        let v = game.view()?;
        let cam = PhotoCamera::enter(PhotoParams::from_config(&game.config), &v.transform, v.fov as f64);
        Some(Photo::with(cam, [game.config.f64("photo_look_sensitivity"), game.config.f64("photo_touch_look_sensitivity")]))
    }

    fn with(cam: PhotoCamera, look: [f64; 2]) -> Photo {
        Photo { cam, held: Default::default(), pad: [0.0; 6], pad_zoom: [false; 2], pointers: Vec::new(), look, legend: true, shot: Shot::Idle }
    }

    fn input(&mut self, ev: &DeviceEvent, mouse: [f32; 2]) -> bool {
        match ev {
            DeviceEvent::Key { code, pressed } => {
                if *pressed {
                    self.held.insert(code.clone());
                } else {
                    self.held.remove(code);
                }
                match (code.as_str(), *pressed) {
                    ("Escape", true) => return true,
                    ("KeyP", true) => self.shot = Shot::Asked,
                    ("KeyH", true) => self.legend = !self.legend,
                    ("KeyB", _) => self.cam.boost = *pressed,
                    _ => {}
                }
            }
            DeviceEvent::PadButton { button, pressed, .. } => match (button, *pressed) {
                (PadButton::Start, true) => return true,
                (PadButton::West, true) => self.shot = Shot::Asked,
                (PadButton::LeftStick, b) => self.cam.boost = b,
                (PadButton::LeftShoulder, b) => self.pad_zoom[0] = b,
                (PadButton::RightShoulder, b) => self.pad_zoom[1] = b,
                _ => {}
            },
            DeviceEvent::PadAxis { axis, value, .. } => self.pad[*axis as usize] = *value,
            DeviceEvent::Wheel { dy, .. } => self.cam.wheel(*dy),
            DeviceEvent::MouseButton { button: Button::Left, pressed: false } => self.let_go_of(Pointer::Mouse),
            DeviceEvent::MouseButton { button: Button::Left, .. } => self.put_down(Pointer::Mouse, mouse),
            DeviceEvent::MouseMove { x, y } => self.drag_to(Pointer::Mouse, [*x, *y], self.look[0]),
            DeviceEvent::Touch { id, kind, x, y } => match kind {
                TouchKind::Down => self.put_down(Pointer::Finger(*id), [*x, *y]),
                TouchKind::Move => self.drag_to(Pointer::Finger(*id), [*x, *y], self.look[1]),
                TouchKind::Up | TouchKind::Cancel => self.let_go_of(Pointer::Finger(*id)),
            },
            _ => {}
        }
        false
    }

    fn put_down(&mut self, pointer: Pointer, at: [f32; 2]) {
        self.let_go_of(pointer);
        self.pointers.push((pointer, at));
    }

    fn drag_to(&mut self, by: Pointer, to: [f32; 2], sensitivity: f64) {
        let Some(i) = self.pointers.iter().position(|(held, _)| *held == by) else { return };
        let from = std::mem::replace(&mut self.pointers[i].1, to);
        match self.pointers[..] {
            [_] => self.cam.look_by(-(to[0] - from[0]) as f64 * sensitivity, -(to[1] - from[1]) as f64 * sensitivity),
            [a, b] => {
                let still = if i == 0 { b.1 } else { a.1 };
                let gap = |p: [f32; 2]| (p[0] - still[0]).hypot(p[1] - still[1]) as f64;
                if gap(from) > 0.0 {
                    self.cam.zoom_by(gap(to) / gap(from));
                }
            }
            _ => {}
        }
    }

    fn let_go_of(&mut self, pointer: Pointer) {
        self.pointers.retain(|(held, _)| *held != pointer);
    }

    pub(super) fn step(&mut self, dt: f32) {
        let dead = |v: f32| if v.abs() < STICK_DEADZONE { 0.0 } else { v };
        let k = |c: &str| self.held.contains(c) as u8 as f32;
        let held = Vec3::new(k("KeyD") - k("KeyA"), k("ShiftLeft") - k("ControlLeft"), k("KeyW") - k("KeyS"));
        let [lx, ly, rx, ry, lt, rt] = self.pad;
        let a = pad_move(dead(lx), -dead(ly), lt, rt);
        self.cam.apply_move(Vec3::new(a.x + held.x, a.y + held.y, a.z + held.z), dt as f64);
        self.cam.look_stick(dead(rx), -dead(ry), dt as f64);
        let notches = self.cam.params.pad_zoom_notches_per_s as f32 * dt;
        match self.pad_zoom {
            [true, false] => self.cam.wheel(-notches),
            [false, true] => self.cam.wheel(notches),
            _ => {}
        }
        if self.shot == Shot::Asked {
            self.shot = Shot::Ready;
        }
    }

    pub(super) fn let_go(&mut self) {
        self.held.clear();
        self.pad_zoom = [false; 2];
        self.pointers.clear();
        self.cam.boost = false;
    }

    pub(super) fn eye(&self, clip: [f32; 2]) -> [f32; 15] {
        eye_row(&self.cam.transform().basis, self.cam.position, self.cam.fov as f32, clip)
    }

    pub(super) fn take_shot(&mut self) -> bool {
        let ready = self.shot == Shot::Ready;
        if ready {
            self.shot = Shot::Idle;
        }
        ready
    }

    pub(super) fn framing(&self) -> bool {
        self.shot == Shot::Idle
    }

    pub(super) fn paint(&self, touch: bool, safe: [f32; 2], start: [f32; 2], font: &FontMetrics, list: &mut DrawList) {
        if touch {
            let from = list.quads.len();
            chrome::paint_photo_buttons(safe, font, list);
            shift_quads(&mut list.quads[from..], start);
        } else if self.legend {
            for (i, line) in PHOTO_LEGEND.iter().enumerate() {
                list.shadowed_text(font, line, 18.0, 18.0 + i as f32 * (font.height(1) + ui::theme::LINE_SPACING), 1, ui::theme::GREEN);
            }
        }
    }
}

impl Shell {
    pub(super) fn photo_input(&mut self, ev: &DeviceEvent) -> bool {
        if let DeviceEvent::Touch { kind: TouchKind::Down, x, y, .. } = ev {
            if self.touch.active && self.photo.is_some() {
                let (safe, at) = (self.safe_size(), self.hud_logical([*x, *y]));
                if chrome::photo_exit(safe).contains(at) {
                    return true;
                }
                if chrome::photo_shoot(safe).contains(at) {
                    if let Some(p) = &mut self.photo {
                        p.shot = Shot::Asked;
                    }
                    return false;
                }
            }
        }
        self.photo.as_mut().is_some_and(|p| p.input(ev, self.mouse))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{game, shell};
    use super::*;

    fn photo() -> Photo {
        let params = PhotoParams { move_speed: 10.0, boost_multiplier: 3.0, fov_min: 10.0, fov_max: 90.0, wheel_zoom_step: 5.0, pad_zoom_notches_per_s: 1.0, look_stick_speed_deg: 90.0 };
        Photo::with(PhotoCamera::enter(params, &gdcompat::Transform3D::IDENTITY, 60.0), [0.01; 2])
    }

    #[test]
    fn the_photo_camera_stops_when_the_window_loses_focus_with_keys_and_mouse_held() {
        let Some((_gpu, mut shell)) = shell() else { return };
        shell.photo = Some(photo());
        for code in ["KeyW", "KeyB"] {
            shell.photo_input(&DeviceEvent::Key { code: code.into(), pressed: true });
        }
        shell.photo_input(&DeviceEvent::MouseButton { button: Button::Left, pressed: true });
        shell.photo.as_mut().unwrap().step(0.1);
        let pose = |s: &Shell| s.photo.as_ref().map(|p| (p.cam.position, p.cam.yaw(), p.cam.boost)).unwrap();
        let before = pose(&shell);
        assert!(before.0.length() > 0.0 && before.2);
        shell.set_away(true);
        shell.photo.as_mut().unwrap().step(0.1);
        shell.photo_input(&DeviceEvent::MouseMove { x: 300.0, y: 0.0 });
        assert_eq!(pose(&shell), (before.0, before.1, false));
    }

    #[test]
    fn a_second_finger_or_a_thumb_on_shoot_does_not_swing_the_photo_camera() {
        let Some((_gpu, mut shell)) = shell() else { return };
        shell.touch.active = true;
        shell.photo = Some(photo());
        let shoot = chrome::photo_shoot(shell.safe_size());
        let (o, s) = (shell.hud_logical([0.0, 0.0]), shell.hud_logical([1.0, 1.0]));
        let on_shoot = [(shoot.x + shoot.w * 0.5 - o[0]) / (s[0] - o[0]), (shoot.y + shoot.h * 0.5 - o[1]) / (s[1] - o[1])];
        let touch = |shell: &mut Shell, id, kind, [x, y]: [f32; 2]| shell.photo_input(&DeviceEvent::Touch { id, kind, x, y });
        let aim = |s: &Shell| s.photo.as_ref().map(|p| (p.cam.yaw(), p.cam.pitch())).unwrap();
        touch(&mut shell, 1, TouchKind::Down, [0.2, 0.3]);
        touch(&mut shell, 1, TouchKind::Move, [0.4, 0.3]);
        let aimed = aim(&shell);
        assert_ne!(aimed, (0.0, 0.0), "one finger looks");
        touch(&mut shell, 2, TouchKind::Down, on_shoot);
        assert!(shell.photo.as_ref().unwrap().shot == Shot::Asked);
        touch(&mut shell, 2, TouchKind::Move, on_shoot);
        assert_eq!(aim(&shell), aimed, "the picture is taken where the player aimed");
        touch(&mut shell, 2, TouchKind::Up, on_shoot);
        assert_eq!(aim(&shell), aimed, "lifting the thumb leaves the view alone");
        touch(&mut shell, 1, TouchKind::Move, [0.5, 0.3]);
        assert_ne!(aim(&shell), aimed, "the looking finger still looks after the thumb lifts");
        let aimed = aim(&shell);
        touch(&mut shell, 3, TouchKind::Down, [0.9, 0.9]);
        touch(&mut shell, 1, TouchKind::Move, [0.5, 0.3]);
        assert_eq!(aim(&shell), aimed, "two still fingers do not turn the camera");
    }

    #[test]
    fn two_fingers_pinch_to_zoom_without_turning_and_the_one_left_looks_again() {
        let mut p = photo();
        let touch = |p: &mut Photo, id, kind, [x, y]: [f32; 2]| p.input(&DeviceEvent::Touch { id, kind, x, y }, [0.0; 2]);
        touch(&mut p, 1, TouchKind::Down, [100.0, 100.0]);
        touch(&mut p, 2, TouchKind::Down, [200.0, 100.0]);
        touch(&mut p, 2, TouchKind::Move, [300.0, 100.0]);
        assert!((p.cam.fov - 30.0).abs() < 1e-6, "fingers twice as far apart halve the lens angle");
        touch(&mut p, 1, TouchKind::Move, [200.0, 100.0]);
        assert!((p.cam.fov - 60.0).abs() < 1e-6, "pinching back together undoes it");
        assert_eq!((p.cam.yaw(), p.cam.pitch()), (0.0, 0.0));
        touch(&mut p, 2, TouchKind::Up, [300.0, 100.0]);
        touch(&mut p, 1, TouchKind::Move, [210.0, 100.0]);
        assert!(p.cam.yaw() != 0.0 && (p.cam.fov - 60.0).abs() < 1e-6);
    }

    #[test]
    fn a_held_shoulder_button_zooms_until_it_is_let_go_or_the_window_loses_focus() {
        let mut p = photo();
        p.cam.fov = 100.0;
        p.step(0.5);
        assert_eq!(p.cam.fov, 100.0, "a lens wider than the zoom range stays as seen until the player zooms");
        p.cam.fov = 60.0;
        let press = |p: &mut Photo, button, pressed| p.input(&DeviceEvent::PadButton { pad: 0, button, pressed }, [0.0; 2]);
        press(&mut p, PadButton::RightShoulder, true);
        p.step(0.5);
        let closer = p.cam.fov;
        assert!(closer < 60.0);
        press(&mut p, PadButton::RightShoulder, false);
        p.step(0.5);
        assert_eq!(p.cam.fov, closer);
        press(&mut p, PadButton::LeftShoulder, true);
        p.step(0.5);
        assert!((p.cam.fov - 60.0).abs() < 1e-3, "the left one undoes the right one");
        p.let_go();
        p.step(0.5);
        assert!((p.cam.fov - 60.0).abs() < 1e-3);
    }

    #[test]
    fn photo_mode_does_not_hold_back_the_menu_sounds_already_asked_for() {
        let Some((_gpu, mut shell)) = shell() else { return };
        let mut game = game();
        shell.menus.toggle();
        shell.photo = Some(photo());
        shell.run_step(&mut game);
        assert!(shell.menus.take_sounds().is_empty());
    }

    #[test]
    fn the_car_stays_frozen_every_frame_of_photo_mode() {
        let Some((_gpu, mut shell)) = shell() else { return };
        let mut game = game();
        let cloud = game::cloud::codec::Config::new(false, "linux", false);
        let mut persist = game::persist::Persist::new(std::rc::Rc::new(game::save::MemStore::default()), std::rc::Rc::new(crate::link::HttpTransport), cloud);
        shell.photo = Some(photo());
        shell.hold(&mut game);
        let start = game.car.vehicle.transform.origin;
        for _ in 0..10 {
            shell.drive_cloud(&mut game, &mut persist);
            game.tick(&Default::default());
        }
        assert!(game.paused && game.menu_up);
        assert_eq!(game.car.vehicle.transform.origin, start);
    }

    #[test]
    fn photo_mode_and_the_end_of_a_run_silence_the_driving_sounds() {
        let Some((_gpu, mut shell)) = shell() else { return };
        let mut game = game();
        game.audio = game::audio::Audio::new(&game.config, 0, false, false);
        game.car.vehicle.linear_velocity.z = 40.0;
        let mut heard = |shell: &Shell| {
            shell.hold(&mut game);
            let menu_up = game.menu_up;
            let update = crate::link::EngineMix::default().frame(&mut [&mut game], &[], menu_up, 1.0);
            update.layers.iter().any(|l| l.amp > 0.0)
        };
        assert!(heard(&shell));
        shell.photo = Some(photo());
        assert!(!heard(&shell), "photo mode");
        shell.photo = None;
        assert!(heard(&shell));
        shell.menus.open_run(crate::ui_shot::game_page("failed").unwrap());
        assert!(!heard(&shell), "the end of a run");
    }

    #[test]
    fn photo_mode_ends_on_escape_or_start_and_p_or_x_takes_one_picture() {
        let Some((gpu, mut shell)) = shell() else { return };
        let mut game = game();
        let key = |c: &str| DeviceEvent::Key { code: c.into(), pressed: true };
        let pad = |button| DeviceEvent::PadButton { pad: 0, button, pressed: true };
        for (shoot, leave) in [(key("KeyP"), key("Escape")), (pad(PadButton::West), pad(PadButton::Start))] {
            shell.photo = Some(photo());
            shell.input(&shoot, &mut game);
            assert!(!shell.take_photo_shot(), "the frame with the legend still up is not the picture");
            shell.prepare(&gpu, Some(&game), (640, 360), 0.0, 0.0);
            assert!(shell.take_photo_shot());
            assert!(!shell.take_photo_shot(), "one press is one picture");
            shell.menus.take_sounds();
            shell.input(&leave, &mut game);
            assert!(shell.photo.is_none() && shell.menu_open());
            assert_eq!(shell.menus.take_sounds(), [game::pages::menu_sound::MenuSound::Back]);
        }
    }

    #[test]
    fn the_photo_saved_band_shows_in_photo_mode_but_never_in_the_next_picture() {
        let Some((gpu, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        shell.photo = Some(photo());
        shell.input(&DeviceEvent::Key { code: "KeyH".into(), pressed: true }, &mut game);
        shell.prepare(&gpu, Some(&game), (640, 360), 0.1, 0.0);
        assert!(shell.list.quads.is_empty(), "with the legend hidden nothing covers the view");
        shell.banner.show("Photo saved", "rally.png");
        shell.prepare(&gpu, Some(&game), (640, 360), 0.1, 0.0);
        assert!(!shell.list.quads.is_empty(), "the player is told at once, not after leaving photo mode");
        shell.input(&DeviceEvent::Key { code: "KeyP".into(), pressed: true }, &mut game);
        shell.prepare(&gpu, Some(&game), (640, 360), 0.1, 0.0);
        assert!(shell.take_photo_shot() && shell.list.quads.is_empty());
    }

    fn left_stick_y(shell: &mut Shell, game: &mut Game, value: f32) {
        shell.input(&DeviceEvent::PadAxis { pad: 0, axis: platform::input::PadAxis::LeftY, value }, game);
    }

    #[test]
    fn a_stick_moved_in_photo_mode_presses_once_per_push_back_in_the_menu() {
        let Some((_gpu, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        shell.menus.open_at("Reset to road");
        left_stick_y(&mut shell, &mut game, -1.0);
        assert_eq!(shell.stick, [0, 1]);
        shell.photo = Some(photo());
        left_stick_y(&mut shell, &mut game, 0.0);
        shell.photo = None;
        let before = shell.menus.tree.focus;
        left_stick_y(&mut shell, &mut game, -1.0);
        let moved = shell.menus.tree.focus;
        assert_ne!(moved, before, "the first push after photo mode moves the focus");
        left_stick_y(&mut shell, &mut game, 0.0);
        shell.photo = Some(photo());
        left_stick_y(&mut shell, &mut game, -0.9);
        shell.photo = None;
        left_stick_y(&mut shell, &mut game, -1.0);
        assert_eq!(shell.menus.tree.focus, moved, "a stick still pushed from flying the camera presses nothing");
    }

    fn control(shell: &mut Shell, game: &mut Game, pressed: bool) {
        shell.input(&DeviceEvent::Key { code: "ControlLeft".into(), pressed }, game);
    }

    #[test]
    fn a_modifier_let_go_in_photo_mode_does_not_stop_typing_later() {
        let Some((_gpu, mut shell)) = shell() else { return };
        let mut game = game();
        shell.loading = None;
        control(&mut shell, &mut game, true);
        shell.photo = Some(photo());
        control(&mut shell, &mut game, false);
        assert!(!shell.shortcut());
    }
}
