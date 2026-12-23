//! What a raw key, pad button or stick push means to the shell: a menu action, a typed letter or a binding.

use game::shell::photo::STICK_DEADZONE;
use platform::input::{DeviceEvent, PadAxis, PadButton};
use ui::nav::Action;

pub(super) fn stick_push(axis: PadAxis, value: f32) -> (usize, i8) {
    let (i, v) = match axis {
        PadAxis::LeftX => (0, value),
        _ => (1, -value),
    };
    (i, if v > 0.5 { 1 } else if v < -0.5 { -1 } else { 0 })
}

pub(super) fn is_press(ev: &DeviceEvent) -> bool {
    match ev {
        DeviceEvent::MouseMove { .. } => false,
        DeviceEvent::PadAxis { value, .. } => value.abs() >= STICK_DEADZONE,
        _ => true,
    }
}

pub(super) fn event_from_device(ev: &DeviceEvent) -> Option<game::input::actions::Ev> {
    use game::input::actions::Ev;
    use game::input::bindings::{code_to_godot_key, pad_axis_to_godot, pad_button_to_godot};
    match ev {
        DeviceEvent::Key { code, pressed: true } => code_to_godot_key(code).map(Ev::Key),
        DeviceEvent::PadButton { button, pressed: true, .. } => pad_button_to_godot(&format!("{button:?}")).map(Ev::Button),
        DeviceEvent::PadAxis { axis, value, .. } if value.abs() > 0.6 => {
            let (axis, sign) = pad_axis_to_godot(&format!("{axis:?}"))?;
            Some(Ev::Motion { axis, value: value.signum() * sign })
        }
        _ => None,
    }
}

pub(super) fn key_char(code: &str, shift: bool) -> Option<char> {
    let c = if let Some(l) = code.strip_prefix("Key") {
        let l = l.chars().next()?.to_ascii_lowercase();
        if shift { l.to_ascii_uppercase() } else { l }
    } else if let Some(d) = code.strip_prefix("Digit") {
        let d = d.chars().next()?;
        if shift { ")!@#$%^&*(".chars().nth(d.to_digit(10)? as usize)? } else { d }
    } else {
        match (code, shift) {
            ("Period", false) => '.',
            ("Period", true) => '>',
            ("Comma", false) => ',',
            ("Comma", true) => '<',
            ("Minus", false) => '-',
            ("Minus", true) => '_',
            ("Equal", false) => '=',
            ("Equal", true) => '+',
            ("Slash", false) => '/',
            ("Slash", true) => '?',
            ("Space", _) => ' ',
            _ => return None,
        }
    };
    Some(c)
}

pub(super) fn is_toggle(ev: &DeviceEvent) -> bool {
    matches!(ev, DeviceEvent::Key { code, pressed: true } if code == "Escape") || matches!(ev, DeviceEvent::PadButton { button: PadButton::Start, pressed: true, .. })
}

pub(super) fn action(ev: &DeviceEvent) -> Option<Action> {
    match ev {
        DeviceEvent::Key { code, pressed: true } => Some(match code.as_str() {
            "ArrowUp" | "KeyW" => Action::Up,
            "ArrowDown" | "KeyS" => Action::Down,
            "ArrowLeft" | "KeyA" => Action::Left,
            "ArrowRight" | "KeyD" => Action::Right,
            "Enter" | "NumpadEnter" | "Space" => Action::Accept,
            "Backspace" | "KeyE" => Action::Back,
            _ => return None,
        }),
        DeviceEvent::PadButton { button, pressed: true, .. } => Some(match button {
            PadButton::DPadUp => Action::Up,
            PadButton::DPadDown => Action::Down,
            PadButton::DPadLeft => Action::Left,
            PadButton::DPadRight => Action::Right,
            PadButton::South => Action::Accept,
            PadButton::East => Action::Back,
            _ => return None,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_type_letters_digits_and_the_at_sign() {
        assert_eq!(key_char("KeyA", false), Some('a'));
        assert_eq!(key_char("KeyA", true), Some('A'));
        assert_eq!(key_char("Digit2", true), Some('@'));
        assert_eq!(key_char("Digit7", false), Some('7'));
        assert_eq!(key_char("Enter", false), None);
    }

    #[test]
    fn escape_and_start_toggle_but_enter_does_not() {
        let key = |c: &str| DeviceEvent::Key { code: c.into(), pressed: true };
        assert!(is_toggle(&key("Escape")));
        assert!(is_toggle(&DeviceEvent::PadButton { pad: 0, button: PadButton::Start, pressed: true }));
        assert!(!is_toggle(&key("Enter")));
    }

    #[test]
    fn stick_up_is_up_for_menus_and_left_and_right_keep_their_sign() {
        assert_eq!(stick_push(PadAxis::LeftY, 1.0), (1, -1), "stick up reads positive from the pad, which is the negative (up) direction");
        assert_eq!(stick_push(PadAxis::LeftY, -1.0), (1, 1));
        assert_eq!(stick_push(PadAxis::LeftX, 1.0), (0, 1), "right is positive");
        assert_eq!(stick_push(PadAxis::LeftX, -1.0), (0, -1));
    }

    #[test]
    fn keys_and_pad_map_to_the_same_actions() {
        let key = |c: &str| DeviceEvent::Key { code: c.into(), pressed: true };
        let pad = |b| DeviceEvent::PadButton { pad: 0, button: b, pressed: true };
        assert_eq!(action(&key("ArrowDown")), action(&pad(PadButton::DPadDown)));
        assert_eq!(action(&key("Enter")), action(&pad(PadButton::South)));
        assert_eq!(action(&key("KeyQ")), None);
        assert_eq!(action(&key("KeyE")), Some(Action::Back));
        assert_eq!(action(&DeviceEvent::Key { code: "Enter".into(), pressed: false }), None);
    }
}
