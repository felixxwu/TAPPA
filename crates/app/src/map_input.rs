//! Turns a device event into what the full map reacts to; `mouse` is the pointer in logical screen pixels.

use game::hud::map_page::MapInput;
use platform::input::{Button, DeviceEvent, PadButton};

const PAN_PX: f32 = 60.0;
const STEP: f32 = 1.5;

pub fn map_input(ev: &DeviceEvent, mouse: [f32; 2]) -> Option<MapInput> {
    Some(match ev {
        DeviceEvent::Key { code, pressed: true } => match code.as_str() {
            "KeyM" => MapInput::Toggle,
            "Escape" => MapInput::Cancel,
            "Enter" | "NumpadEnter" | "Space" => MapInput::Accept,
            "Equal" | "NumpadAdd" => MapInput::Zoom(STEP),
            "Minus" | "NumpadSubtract" => MapInput::Zoom(1.0 / STEP),
            "ArrowLeft" | "KeyA" => MapInput::Pan([-PAN_PX, 0.0]),
            "ArrowRight" | "KeyD" => MapInput::Pan([PAN_PX, 0.0]),
            "ArrowUp" | "KeyW" => MapInput::Pan([0.0, -PAN_PX]),
            "ArrowDown" | "KeyS" => MapInput::Pan([0.0, PAN_PX]),
            _ => return None,
        },
        DeviceEvent::PadButton { button, pressed: true, .. } => match button {
            PadButton::Select => MapInput::Toggle,
            PadButton::East => MapInput::Cancel,
            PadButton::South => MapInput::Accept,
            PadButton::RightShoulder => MapInput::Zoom(STEP),
            PadButton::LeftShoulder => MapInput::Zoom(1.0 / STEP),
            PadButton::DPadLeft => MapInput::Pan([-PAN_PX, 0.0]),
            PadButton::DPadRight => MapInput::Pan([PAN_PX, 0.0]),
            PadButton::DPadUp => MapInput::Pan([0.0, -PAN_PX]),
            PadButton::DPadDown => MapInput::Pan([0.0, PAN_PX]),
            _ => return None,
        },
        DeviceEvent::Wheel { dy, .. } => MapInput::Wheel { dy: *dy, at: mouse },
        DeviceEvent::MouseMove { .. } => MapInput::Move(mouse),
        DeviceEvent::MouseButton { button: Button::Left, pressed: true } => MapInput::Down(mouse),
        DeviceEvent::MouseButton { button: Button::Left, pressed: false } => MapInput::Up(mouse),
        _ => return None,
    })
}
