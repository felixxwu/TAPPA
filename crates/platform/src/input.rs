//! Raw device events (keys, mouse, touch, gamepad) in engine-independent form; the app maps them to actions.

use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadButton {
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    Select,
    Start,
    Mode,
    LeftStick,
    RightStick,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Other(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchKind {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeviceEvent {
    Key { code: String, pressed: bool },
    Text(String),
    SoftText(String),
    SoftDone,
    SoftCancel,
    MouseMove { x: f32, y: f32 },
    MouseDelta { dx: f32, dy: f32 },
    MouseButton { button: Button, pressed: bool },
    Wheel { dx: f32, dy: f32 },
    Touch { id: u64, kind: TouchKind, x: f32, y: f32 },
    PadButton { pad: usize, button: PadButton, pressed: bool },
    PadAxis { pad: usize, axis: PadAxis, value: f32 },
    PadConnected { pad: usize, connected: bool },
    PadRawAxis { pad: usize, code: String, value: f32 },
    PadRawButton { pad: usize, code: String, pressed: bool },
}

pub fn key_code(key: PhysicalKey) -> Option<String> {
    match key {
        PhysicalKey::Code(KeyCode::SuperLeft) => Some("MetaLeft".into()),
        PhysicalKey::Code(KeyCode::SuperRight) => Some("MetaRight".into()),
        PhysicalKey::Code(c) => Some(format!("{c:?}")),
        PhysicalKey::Unidentified(_) => None,
    }
}

pub fn translate_button(b: MouseButton) -> Button {
    match b {
        MouseButton::Left => Button::Left,
        MouseButton::Right => Button::Right,
        MouseButton::Middle => Button::Middle,
        MouseButton::Back => Button::Other(3),
        MouseButton::Forward => Button::Other(4),
        MouseButton::Other(n) => Button::Other(n),
    }
}

pub fn translate_touch(phase: TouchPhase) -> TouchKind {
    match phase {
        TouchPhase::Started => TouchKind::Down,
        TouchPhase::Moved => TouchKind::Move,
        TouchPhase::Ended => TouchKind::Up,
        TouchPhase::Cancelled => TouchKind::Cancel,
    }
}

pub fn typed_text(ev: &WindowEvent) -> Option<DeviceEvent> {
    match ev {
        WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => printable(event.text.as_deref()?),
        _ => None,
    }
}

fn printable(text: &str) -> Option<DeviceEvent> {
    (!text.is_empty() && !text.chars().any(char::is_control)).then(|| DeviceEvent::Text(text.into()))
}

const WHEEL_NOTCH_PX: f32 = 200.0;

pub fn translate_window_event(ev: &WindowEvent) -> Option<DeviceEvent> {
    Some(match ev {
        WindowEvent::KeyboardInput { event, .. } if !event.repeat => {
            DeviceEvent::Key { code: key_code(event.physical_key)?, pressed: event.state == ElementState::Pressed }
        }
        WindowEvent::CursorMoved { position, .. } => DeviceEvent::MouseMove { x: position.x as f32, y: position.y as f32 },
        WindowEvent::MouseInput { state, button, .. } => {
            DeviceEvent::MouseButton { button: translate_button(*button), pressed: *state == ElementState::Pressed }
        }
        WindowEvent::MouseWheel { delta, .. } => match delta {
            winit::event::MouseScrollDelta::LineDelta(dx, dy) => DeviceEvent::Wheel { dx: *dx, dy: *dy },
            winit::event::MouseScrollDelta::PixelDelta(p) => DeviceEvent::Wheel { dx: p.x as f32 / WHEEL_NOTCH_PX, dy: p.y as f32 / WHEEL_NOTCH_PX },
        },
        WindowEvent::Touch(t) => {
            DeviceEvent::Touch { id: t.id, kind: translate_touch(t.phase), x: t.location.x as f32, y: t.location.y as f32 }
        }
        _ => return None,
    })
}

pub fn translate_pad_button(b: gilrs::Button) -> Option<PadButton> {
    use gilrs::Button as B;
    Some(match b {
        B::South => PadButton::South,
        B::East => PadButton::East,
        B::West => PadButton::West,
        B::North => PadButton::North,
        B::LeftTrigger => PadButton::LeftShoulder,
        B::RightTrigger => PadButton::RightShoulder,
        B::Select => PadButton::Select,
        B::Start => PadButton::Start,
        B::Mode => PadButton::Mode,
        B::LeftThumb => PadButton::LeftStick,
        B::RightThumb => PadButton::RightStick,
        B::DPadUp => PadButton::DPadUp,
        B::DPadDown => PadButton::DPadDown,
        B::DPadLeft => PadButton::DPadLeft,
        B::DPadRight => PadButton::DPadRight,
        _ => return None,
    })
}

pub fn translate_pad_axis(a: gilrs::Axis) -> Option<PadAxis> {
    use gilrs::Axis as A;
    Some(match a {
        A::LeftStickX => PadAxis::LeftX,
        A::LeftStickY => PadAxis::LeftY,
        A::RightStickX => PadAxis::RightX,
        A::RightStickY => PadAxis::RightY,
        A::LeftZ => PadAxis::LeftTrigger,
        A::RightZ => PadAxis::RightTrigger,
        _ => return None,
    })
}

pub fn device_code(code: &str, vendor: Option<u16>, product: Option<u16>) -> String {
    match (vendor, product) {
        (Some(v), Some(p)) => format!("{code}@{v:04x}:{p:04x}"),
        _ => code.to_string(),
    }
}

fn trigger_axis(b: gilrs::Button) -> Option<PadAxis> {
    match b {
        gilrs::Button::LeftTrigger2 => Some(PadAxis::LeftTrigger),
        gilrs::Button::RightTrigger2 => Some(PadAxis::RightTrigger),
        _ => None,
    }
}

fn trigger_pull(ev: &gilrs::EventType) -> Option<(PadAxis, f32)> {
    use gilrs::EventType as E;
    match *ev {
        E::ButtonPressed(b, _) => Some((trigger_axis(b)?, 1.0)),
        E::ButtonChanged(b, value, _) => Some((trigger_axis(b)?, value)),
        _ => None,
    }
}

pub fn translate_pad_event(id: usize, ev: gilrs::EventType) -> Option<DeviceEvent> {
    use gilrs::EventType as E;
    if let Some((axis, value)) = trigger_pull(&ev) {
        return Some(DeviceEvent::PadAxis { pad: id, axis, value });
    }
    Some(match ev {
        E::ButtonPressed(b, _) => DeviceEvent::PadButton { pad: id, button: translate_pad_button(b)?, pressed: true },
        E::ButtonReleased(b, _) => DeviceEvent::PadButton { pad: id, button: translate_pad_button(b)?, pressed: false },
        E::AxisChanged(a, v, _) => DeviceEvent::PadAxis { pad: id, axis: translate_pad_axis(a)?, value: v },
        E::Connected => DeviceEvent::PadConnected { pad: id, connected: true },
        E::Disconnected => DeviceEvent::PadConnected { pad: id, connected: false },
        _ => return None,
    })
}

fn release_of(ev: &DeviceEvent) -> Option<(usize, DeviceEvent)> {
    Some(match ev {
        DeviceEvent::PadButton { pad, button, .. } => (*pad, DeviceEvent::PadButton { pad: *pad, button: *button, pressed: false }),
        DeviceEvent::PadAxis { pad, axis, .. } => (*pad, DeviceEvent::PadAxis { pad: *pad, axis: *axis, value: 0.0 }),
        DeviceEvent::PadRawButton { pad, code, .. } => (*pad, DeviceEvent::PadRawButton { pad: *pad, code: code.clone(), pressed: false }),
        _ => return None,
    })
}

#[derive(Default)]
struct PadReleases(Vec<(usize, DeviceEvent)>);

impl PadReleases {
    fn forward(&mut self, events: Vec<DeviceEvent>, out: &mut Vec<DeviceEvent>) {
        for ev in events {
            if let DeviceEvent::PadConnected { pad, connected: false } = ev {
                out.extend(self.0.extract_if(.., |(p, _)| *p == pad).map(|(_, release)| release));
            } else if let Some(release) = release_of(&ev) {
                let held = release.1 != ev;
                self.0.retain(|r| *r != release);
                if held {
                    self.0.push(release);
                }
            }
            out.push(ev);
        }
    }
}

pub struct Gamepads {
    gilrs: Option<gilrs::Gilrs>,
    wheel: crate::dinput::Reader,
    releases: PadReleases,
    #[cfg(target_os = "macos")]
    dualshock: Option<crate::dualshock::Reader>,
}

impl Gamepads {
    pub fn new() -> Self {
        Self {
            gilrs: gilrs::Gilrs::new().ok(),
            wheel: Default::default(),
            releases: Default::default(),
            #[cfg(target_os = "macos")]
            dualshock: crate::dualshock::Reader::open(),
        }
    }

    pub fn poll(&mut self, out: &mut Vec<DeviceEvent>) {
        let mut events = Vec::new();
        self.read(&mut events);
        self.releases.forward(events, out);
    }

    fn read(&mut self, out: &mut Vec<DeviceEvent>) {
        let (mut wheel, mut wheel_buttons) = (Vec::new(), Vec::new());
        let had_wheel = self.wheel.has_wheel();
        self.wheel.poll(&mut wheel, &mut wheel_buttons);
        if had_wheel && !self.wheel.has_wheel() {
            out.push(DeviceEvent::PadConnected { pad: crate::dinput::READER_PAD, connected: false });
        }
        out.extend(wheel.into_iter().map(|(code, value)| DeviceEvent::PadRawAxis { pad: crate::dinput::READER_PAD, code, value }));
        out.extend(wheel_buttons.into_iter().map(|(code, pressed)| DeviceEvent::PadRawButton { pad: crate::dinput::READER_PAD, code, pressed }));
        let wheel_vendor = self.wheel.wheel_vendor();
        let has_wheel = self.wheel.has_wheel();
        let Some(g) = &mut self.gilrs else { return };
        while let Some(ev) = g.next_event() {
            let pad = g.gamepad(ev.id);
            let is_wheel = wheel_vendor.is_some() && pad.vendor_id() == wheel_vendor;
            if is_wheel && matches!(ev.event, gilrs::EventType::AxisChanged(..) | gilrs::EventType::ButtonChanged(..) | gilrs::EventType::ButtonPressed(..) | gilrs::EventType::ButtonReleased(..)) {
                continue;
            }
            if let (false, gilrs::EventType::AxisChanged(_, value, code)) = (has_wheel, ev.event) {
                out.push(DeviceEvent::PadRawAxis { pad: usize::from(ev.id), code: device_code(&code.to_string(), pad.vendor_id(), pad.product_id()), value });
            }
            if let (false, gilrs::EventType::ButtonPressed(_, code) | gilrs::EventType::ButtonReleased(_, code)) = (has_wheel, ev.event) {
                let pressed = matches!(ev.event, gilrs::EventType::ButtonPressed(..));
                out.push(DeviceEvent::PadRawButton { pad: usize::from(ev.id), code: device_code(&format!("gp:{code}"), pad.vendor_id(), pad.product_id()), pressed });
            }
            if let Some(e) = translate_pad_event(usize::from(ev.id), ev.event) {
                out.push(e);
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(dualshock) = &mut self.dualshock {
            dualshock.poll(g, out);
        }
    }
}

impl Default for Gamepads {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_arch = "wasm32")]
pub fn tilt() -> Option<(f32, f32, f32)> {
    use std::cell::Cell;
    use wasm_bindgen::{closure::Closure, JsCast};
    thread_local! {
        static TILT: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
    }
    let w = web_sys::window()?;
    if !INSTALLED.with(|i| i.replace(true)) {
        let cb = Closure::<dyn FnMut(web_sys::DeviceOrientationEvent)>::new(|e: web_sys::DeviceOrientationEvent| {
            if let (Some(b), Some(g)) = (e.beta(), e.gamma()) {
                TILT.with(|t| t.set(Some((b as f32, g as f32))));
            }
        });
        let _ = w.add_event_listener_with_callback("deviceorientation", cb.as_ref().unchecked_ref());
        cb.forget();
        let ask = Closure::<dyn FnMut()>::new(|| {
            let Some(w) = web_sys::window() else { return };
            let Ok(ctor) = js_sys::Reflect::get(&w, &"DeviceOrientationEvent".into()) else { return };
            if let Ok(f) = js_sys::Reflect::get(&ctor, &"requestPermission".into()).and_then(|f| f.dyn_into::<js_sys::Function>()) {
                let _ = f.call0(&ctor);
            }
        });
        for ev in ["click", "touchend"] {
            let _ = w.add_event_listener_with_callback_and_bool(ev, ask.as_ref().unchecked_ref(), true);
        }
        ask.forget();
    }
    let angle = js_sys::Reflect::get(&w, &"screen".into())
        .and_then(|s| js_sys::Reflect::get(&s, &"orientation".into()))
        .and_then(|o| js_sys::Reflect::get(&o, &"angle".into()))
        .ok()
        .and_then(|a| a.as_f64())
        .or_else(|| js_sys::Reflect::get(&w, &"orientation".into()).ok().and_then(|a| a.as_f64()).map(|a| -a))
        .unwrap_or(0.0) as f32;
    TILT.with(|t| t.get()).map(|(b, g)| (b, g, angle))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn tilt() -> Option<(f32, f32, f32)> {
    None
}

pub fn touchscreen() -> bool {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    return true;
    #[cfg(target_arch = "wasm32")]
    return web_sys::window().is_some_and(|w| w.navigator().max_touch_points() > 0);
    #[cfg(not(any(target_os = "ios", target_os = "android", target_arch = "wasm32")))]
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::NativeKeyCode;

    #[test]
    fn keys_use_dom_code_names() {
        assert_eq!(key_code(PhysicalKey::Code(KeyCode::KeyW)).as_deref(), Some("KeyW"));
        assert_eq!(key_code(PhysicalKey::Code(KeyCode::ArrowUp)).as_deref(), Some("ArrowUp"));
        assert_eq!(key_code(PhysicalKey::Code(KeyCode::SuperLeft)).as_deref(), Some("MetaLeft"));
        assert_eq!(key_code(PhysicalKey::Code(KeyCode::SuperRight)).as_deref(), Some("MetaRight"));
        assert_eq!(key_code(PhysicalKey::Unidentified(NativeKeyCode::Unidentified)), None);
    }

    #[test]
    fn only_printable_text_is_typed() {
        assert_eq!(printable("é"), Some(DeviceEvent::Text("é".into())));
        for control in ["", "\r", "\u{8}", "\u{7f}", "\u{16}"] {
            assert_eq!(printable(control), None);
        }
    }

    #[test]
    fn pad_events_translate_and_unknowns_drop() {
        assert_eq!(translate_pad_event(2, gilrs::EventType::Connected), Some(DeviceEvent::PadConnected { pad: 2, connected: true }));
        assert_eq!(translate_pad_button(gilrs::Button::South), Some(PadButton::South));
        assert_eq!(translate_pad_button(gilrs::Button::C), None);
        assert_eq!(translate_pad_axis(gilrs::Axis::LeftStickX), Some(PadAxis::LeftX));
    }

    #[test]
    fn a_trigger_reports_how_far_it_is_pulled_with_no_dip_to_zero_as_it_eases_off() {
        use gilrs::{Button as B, EventType as E};
        let (b, code) = (B::RightTrigger2, B::RightTrigger2.to_nec().unwrap());
        let pull = |value| DeviceEvent::PadAxis { pad: 0, axis: PadAxis::RightTrigger, value };
        let gilrs_sends = [E::ButtonChanged(b, 0.4, code), E::ButtonPressed(b, code), E::ButtonChanged(b, 0.8, code), E::ButtonReleased(b, code), E::ButtonChanged(b, 0.6, code), E::ButtonChanged(b, 0.0, code)];
        let got: Vec<_> = gilrs_sends.into_iter().filter_map(|e| translate_pad_event(0, e)).collect();
        assert_eq!(got, [pull(0.4), pull(1.0), pull(0.8), pull(0.6), pull(0.0)]);
    }

    #[test]
    fn a_plain_button_is_pressed_once_and_its_value_is_not_sent_twice() {
        use gilrs::{Button as B, EventType as E};
        let code = B::South.to_nec().unwrap();
        assert_eq!(translate_pad_event(0, E::ButtonPressed(B::South, code)), Some(DeviceEvent::PadButton { pad: 0, button: PadButton::South, pressed: true }));
        assert_eq!(translate_pad_event(0, E::ButtonChanged(B::South, 1.0, code)), None);
    }

    #[test]
    fn unplugging_a_pad_lets_go_of_what_it_held_and_leaves_the_other_pad_alone() {
        let button = |pad, button, pressed| DeviceEvent::PadButton { pad, button, pressed };
        let stick = |pad, value| DeviceEvent::PadAxis { pad, axis: PadAxis::LeftX, value };
        let raw = |pressed| DeviceEvent::PadRawButton { pad: 0, code: "gp:1".into(), pressed };
        let unplugged = DeviceEvent::PadConnected { pad: 0, connected: false };
        let mut pads = PadReleases::default();
        let mut out = Vec::new();
        pads.forward(vec![button(0, PadButton::RightShoulder, true), button(0, PadButton::South, true), button(0, PadButton::South, false), stick(0, 0.4), stick(0, 0.9), raw(true), button(1, PadButton::RightShoulder, true)], &mut out);
        assert_eq!(out.len(), 7, "a connected pad's events pass through unchanged");

        out.clear();
        pads.forward(vec![unplugged.clone()], &mut out);
        assert_eq!(out, [button(0, PadButton::RightShoulder, false), stick(0, 0.0), raw(false), unplugged.clone()]);

        out.clear();
        pads.forward(vec![unplugged.clone()], &mut out);
        assert_eq!(out, [unplugged], "nothing is released twice");
    }

    #[test]
    fn touch_phases_map() {
        assert_eq!(translate_touch(TouchPhase::Cancelled), TouchKind::Cancel);
        assert_eq!(translate_button(MouseButton::Back), Button::Other(3));
    }
}
