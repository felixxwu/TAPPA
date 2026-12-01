//! Turns a device event into what the full map reacts to; `mouse` is the pointer in logical screen pixels.

use game::hud::map_page::MapInput;
use platform::input::{Button, DeviceEvent, PadAxis, PadButton, TouchKind};
use std::collections::HashSet;

const STEP: f32 = 1.5;

pub fn map_input(ev: &DeviceEvent, mouse: [f32; 2]) -> Option<MapInput> {
    Some(match ev {
        DeviceEvent::Key { code, pressed: true } => match code.as_str() {
            "KeyM" => MapInput::Toggle,
            "Escape" => MapInput::Cancel,
            "Enter" | "NumpadEnter" | "Space" => MapInput::Accept,
            "Equal" | "NumpadAdd" => MapInput::Zoom(STEP),
            "Minus" | "NumpadSubtract" => MapInput::Zoom(1.0 / STEP),
            _ => return None,
        },
        DeviceEvent::PadButton { button, pressed: true, .. } => match button {
            PadButton::Select => MapInput::Toggle,
            PadButton::East => MapInput::Cancel,
            PadButton::South => MapInput::Accept,
            PadButton::RightShoulder => MapInput::Zoom(STEP),
            PadButton::LeftShoulder => MapInput::Zoom(1.0 / STEP),
            _ => return None,
        },
        DeviceEvent::Wheel { dy, .. } => MapInput::Wheel { dy: *dy, at: mouse },
        DeviceEvent::MouseMove { .. } => MapInput::Move(mouse),
        DeviceEvent::MouseButton { button: Button::Left, pressed: true } => MapInput::Down(mouse),
        DeviceEvent::MouseButton { button: Button::Left, pressed: false } => MapInput::Up(mouse),
        _ => return None,
    })
}

/// Tracks fingers on the open map: one finger drags like the mouse, two pinch-zoom; `k` converts window pixels to logical ones and `off` is the safe area's corner the map is drawn from.
#[derive(Default)]
pub struct MapTouch {
    fingers: Vec<(u64, [f32; 2])>,
    pinched: bool,
    held: HashSet<String>,
    stick: [f32; 2],
}

impl MapTouch {
    /// Remembers which pan keys, D-pad buttons and stick directions are down (call for every event).
    pub fn track(&mut self, ev: &DeviceEvent) {
        match ev {
            DeviceEvent::Key { code, pressed } => self.set(code.clone(), *pressed),
            DeviceEvent::PadButton { button, pressed, .. } => self.set(format!("{button:?}"), *pressed),
            DeviceEvent::PadAxis { axis: PadAxis::LeftX, value, .. } => self.stick[0] = *value,
            DeviceEvent::PadAxis { axis: PadAxis::LeftY, value, .. } => self.stick[1] = *value,
            _ => {}
        }
    }

    fn set(&mut self, name: String, down: bool) {
        if down {
            self.held.insert(name);
        } else {
            self.held.remove(&name);
        }
    }

    /// The pan direction now held: arrows, WASD, D-pad and left stick together, at most unit length (y grows downward).
    pub fn pan_dir(&self) -> [f32; 2] {
        let k = |names: &[&str]| names.iter().any(|n| self.held.contains(*n)) as u8 as f32;
        let dead = |v: f32| if v.abs() < 0.2 { 0.0 } else { v };
        let x = k(&["ArrowRight", "KeyD", "DPadRight"]) - k(&["ArrowLeft", "KeyA", "DPadLeft"]) + dead(self.stick[0]);
        let y = k(&["ArrowDown", "KeyS", "DPadDown"]) - k(&["ArrowUp", "KeyW", "DPadUp"]) + dead(self.stick[1]);
        let len = x.hypot(y);
        if len > 1.0 { [x / len, y / len] } else { [x, y] }
    }

    pub fn feed(&mut self, ev: &DeviceEvent, k: [f32; 2], off: [f32; 2]) -> Option<MapInput> {
        let DeviceEvent::Touch { id, kind, x, y } = ev else { return None };
        let p = [x * k[0] - off[0], y * k[1] - off[1]];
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
    fn held_keys_and_stick_make_one_pan_direction() {
        let mut t = MapTouch::default();
        let key = |code: &str, pressed| DeviceEvent::Key { code: code.into(), pressed };
        t.track(&key("KeyD", true));
        t.track(&key("ArrowDown", true));
        let d = t.pan_dir();
        assert!(d[0] > 0.0 && d[1] > 0.0 && d[0].hypot(d[1]) <= 1.0 + 1e-6);
        t.track(&key("KeyD", false));
        t.track(&key("ArrowDown", false));
        assert_eq!(t.pan_dir(), [0.0, 0.0]);
        t.track(&DeviceEvent::PadAxis { pad: 0, axis: PadAxis::LeftX, value: -1.0 });
        assert_eq!(t.pan_dir(), [-1.0, 0.0]);
    }

    #[test]
    fn two_fingers_pinch_and_the_lifted_one_does_not_click() {
        let mut t = MapTouch::default();
        assert_eq!(t.feed(&touch(1, TouchKind::Down, 100.0, 100.0), [0.5, 0.5], [0.0, 0.0]), Some(MapInput::Down([50.0, 50.0])));
        assert_eq!(t.feed(&touch(2, TouchKind::Down, 200.0, 100.0), [0.5, 0.5], [0.0, 0.0]), None);
        let m = t.feed(&touch(2, TouchKind::Move, 300.0, 100.0), [0.5, 0.5], [0.0, 0.0]);
        assert_eq!(m, Some(MapInput::Pinch { from: [[50.0, 50.0], [100.0, 50.0]], to: [[50.0, 50.0], [150.0, 50.0]] }));
        assert_eq!(t.feed(&touch(2, TouchKind::Up, 300.0, 100.0), [0.5, 0.5], [0.0, 0.0]), None);
        assert_eq!(t.feed(&touch(1, TouchKind::Move, 90.0, 100.0), [0.5, 0.5], [0.0, 0.0]), None);
        assert_eq!(t.feed(&touch(1, TouchKind::Up, 90.0, 100.0), [0.5, 0.5], [0.0, 0.0]), None);
        assert_eq!(t.feed(&touch(3, TouchKind::Down, 10.0, 10.0), [1.0, 1.0], [0.0, 0.0]), Some(MapInput::Down([10.0, 10.0])));
    }

    #[test]
    fn a_touch_on_the_close_button_closes_the_open_map_and_a_drag_pans_it() {
        use game::hud::map_page::MapPage;
        let (screen, size_m) = ([800.0, 400.0], 1000.0);
        let mut page = MapPage::default();
        page.open_at([0.0, 0.0], screen, size_m);
        let off = [10.0, 20.0];
        let mut t = MapTouch::default();
        let before = page.center;
        for (kind, x, y) in [(TouchKind::Down, 400.0, 200.0), (TouchKind::Move, 380.0, 200.0), (TouchKind::Up, 380.0, 200.0)] {
            if let Some(m) = t.feed(&touch(1, kind, x + off[0], y + off[1]), [1.0, 1.0], off) {
                page.input(m, screen, size_m, &[], &[]);
            }
        }
        assert!(page.open && page.center != before);
        let c = game::hud::chrome::map_close(screen);
        let (x, y) = (c.x + 5.0 + off[0], c.y + 5.0 + off[1]);
        let m = t.feed(&touch(2, TouchKind::Down, x, y), [1.0, 1.0], off).unwrap();
        page.input(m, screen, size_m, &[], &[]);
        assert!(!page.open);
    }
}
