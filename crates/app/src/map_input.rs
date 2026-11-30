//! Turns a device event into what the full map reacts to; `mouse` is the pointer in logical screen pixels.

use game::hud::map_page::MapInput;
use platform::input::{Button, DeviceEvent, PadButton, TouchKind};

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

/// Tracks fingers on the open map: one finger drags like the mouse, two pinch-zoom; `k` converts window pixels to logical ones.
#[derive(Default)]
pub struct MapTouch {
    fingers: Vec<(u64, [f32; 2])>,
    pinched: bool,
}

impl MapTouch {
    pub fn feed(&mut self, ev: &DeviceEvent, k: f32) -> Option<MapInput> {
        let DeviceEvent::Touch { id, kind, x, y } = ev else { return None };
        let p = [x * k, y * k];
        let slot = self.fingers.iter().position(|f| f.0 == *id);
        match kind {
            TouchKind::Down => {
                self.fingers.push((*id, p));
                (self.fingers.len() == 1).then_some(MapInput::Down(p))
            }
            TouchKind::Move => {
                let i = slot?;
                let before = self.fingers.iter().map(|f| f.1).collect::<Vec<_>>();
                self.fingers[i].1 = p;
                if self.fingers.len() == 2 {
                    self.pinched = true;
                    return Some(MapInput::Pinch { from: [before[0], before[1]], to: [self.fingers[0].1, self.fingers[1].1] });
                }
                (self.fingers.len() == 1 && !self.pinched).then_some(MapInput::Move(p))
            }
            TouchKind::Up | TouchKind::Cancel => {
                let i = slot?;
                let was_single = self.fingers.len() == 1 && !self.pinched;
                self.fingers.remove(i);
                if self.fingers.is_empty() {
                    self.pinched = false;
                }
                was_single.then_some(MapInput::Up(p))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(id: u64, kind: TouchKind, x: f32, y: f32) -> DeviceEvent {
        DeviceEvent::Touch { id, kind, x, y }
    }

    #[test]
    fn two_fingers_pinch_and_the_lifted_one_does_not_click() {
        let mut t = MapTouch::default();
        assert_eq!(t.feed(&touch(1, TouchKind::Down, 100.0, 100.0), 0.5), Some(MapInput::Down([50.0, 50.0])));
        assert_eq!(t.feed(&touch(2, TouchKind::Down, 200.0, 100.0), 0.5), None);
        let m = t.feed(&touch(2, TouchKind::Move, 300.0, 100.0), 0.5);
        assert_eq!(m, Some(MapInput::Pinch { from: [[50.0, 50.0], [100.0, 50.0]], to: [[50.0, 50.0], [150.0, 50.0]] }));
        assert_eq!(t.feed(&touch(2, TouchKind::Up, 300.0, 100.0), 0.5), None);
        assert_eq!(t.feed(&touch(1, TouchKind::Move, 90.0, 100.0), 0.5), None);
        assert_eq!(t.feed(&touch(1, TouchKind::Up, 90.0, 100.0), 0.5), None);
        assert_eq!(t.feed(&touch(3, TouchKind::Down, 10.0, 10.0), 1.0), Some(MapInput::Down([10.0, 10.0])));
    }
}
