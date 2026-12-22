//! Key, button and axis bindings, stored in Godot's key and button numbering so saves from the Godot version still load.

use super::actions::Ev;
use std::collections::BTreeMap;

const SPECIAL_KEYS: &[(u32, &str, &str)] = &[
    (32, "Space", "Space"),
    (39, "Quote", "Apostrophe"),
    (44, "Comma", "Comma"),
    (45, "Minus", "Minus"),
    (46, "Period", "Period"),
    (47, "Slash", "Slash"),
    (59, "Semicolon", "Semicolon"),
    (61, "Equal", "Equal"),
    (91, "BracketLeft", "Left Bracket"),
    (92, "Backslash", "Backslash"),
    (93, "BracketRight", "Right Bracket"),
    (96, "Backquote", "Backquote"),
    (4194305, "Escape", "Escape"),
    (4194306, "Tab", "Tab"),
    (4194308, "Backspace", "BackSpace"),
    (4194309, "Enter", "Enter"),
    (4194310, "NumpadEnter", "Kp Enter"),
    (4194311, "Insert", "Insert"),
    (4194312, "Delete", "Delete"),
    (4194317, "Home", "Home"),
    (4194318, "End", "End"),
    (4194319, "ArrowLeft", "Left"),
    (4194320, "ArrowUp", "Up"),
    (4194321, "ArrowRight", "Right"),
    (4194322, "ArrowDown", "Down"),
    (4194323, "PageUp", "PageUp"),
    (4194324, "PageDown", "PageDown"),
    (4194325, "ShiftLeft", "Shift"),
    (4194326, "ControlLeft", "Ctrl"),
    (4194327, "MetaLeft", "Meta"),
    (4194328, "AltLeft", "Alt"),
    (4194329, "CapsLock", "CapsLock"),
    (4194433, "NumpadMultiply", "Kp Multiply"),
    (4194434, "NumpadDivide", "Kp Divide"),
    (4194435, "NumpadSubtract", "Kp Subtract"),
    (4194436, "NumpadDecimal", "Kp Period"),
    (4194437, "NumpadAdd", "Kp Add"),
    (4194438, "Numpad0", "Kp 0"),
    (4194439, "Numpad1", "Kp 1"),
    (4194440, "Numpad2", "Kp 2"),
    (4194441, "Numpad3", "Kp 3"),
    (4194442, "Numpad4", "Kp 4"),
    (4194443, "Numpad5", "Kp 5"),
    (4194444, "Numpad6", "Kp 6"),
    (4194445, "Numpad7", "Kp 7"),
    (4194446, "Numpad8", "Kp 8"),
    (4194447, "Numpad9", "Kp 9"),
];

const RIGHT_MODIFIERS: &[(&str, u32)] =
    &[("ShiftRight", 4194325), ("ControlRight", 4194326), ("MetaRight", 4194327), ("AltRight", 4194328)];

const F1: u32 = 4194332;

pub fn godot_key_to_code(k: u32) -> Option<String> {
    if (65..=90).contains(&k) {
        return Some(format!("Key{}", k as u8 as char));
    }
    if (48..=57).contains(&k) {
        return Some(format!("Digit{}", k - 48));
    }
    if (F1..F1 + 12).contains(&k) {
        return Some(format!("F{}", k - F1 + 1));
    }
    SPECIAL_KEYS.iter().find(|s| s.0 == k).map(|s| s.1.to_string())
}

pub fn code_to_godot_key(code: &str) -> Option<u32> {
    if let Some(c) = code.strip_prefix("Key").filter(|c| c.len() == 1) {
        return Some(c.as_bytes()[0] as u32).filter(|b| (65..=90).contains(b));
    }
    if let Some(d) = code.strip_prefix("Digit").and_then(|d| d.parse::<u32>().ok()).filter(|d| *d < 10) {
        return Some(48 + d);
    }
    if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=12).contains(n)) {
        return Some(F1 + n - 1);
    }
    SPECIAL_KEYS
        .iter()
        .find(|s| s.1 == code)
        .map(|s| s.0)
        .or_else(|| RIGHT_MODIFIERS.iter().find(|s| s.0 == code).map(|s| s.1))
}

fn key_label(k: u32) -> Option<String> {
    if (65..=90).contains(&k) || (48..=57).contains(&k) {
        return Some((k as u8 as char).to_string());
    }
    if (F1..F1 + 12).contains(&k) {
        return Some(format!("F{}", k - F1 + 1));
    }
    SPECIAL_KEYS.iter().find(|s| s.0 == k).map(|s| s.2.to_string())
}

const PAD_BUTTONS: &[&str] = &[
    "South", "East", "West", "North", "Select", "Mode", "Start", "LeftStick", "RightStick", "LeftShoulder", "RightShoulder",
    "DPadUp", "DPadDown", "DPadLeft", "DPadRight",
];
const PAD_AXES: &[&str] = &["LeftX", "LeftY", "RightX", "RightY", "LeftTrigger", "RightTrigger"];
const BUTTON_LABELS: &[&str] = &[
    "A / Cross", "B / Circle", "X / Square", "Y / Triangle", "Back", "Guide", "Start", "L. Stick", "R. Stick", "Left Bumper",
    "Right Bumper", "D-Pad Up", "D-Pad Down", "D-Pad Left", "D-Pad Right",
];

pub fn pad_button_to_godot(name: &str) -> Option<i32> {
    PAD_BUTTONS.iter().position(|n| *n == name).map(|i| i as i32)
}

pub fn godot_to_pad_button(i: i32) -> Option<&'static str> {
    PAD_BUTTONS.get(usize::try_from(i).ok()?).copied()
}

pub fn pad_axis_to_godot(name: &str) -> Option<(i32, f32)> {
    let i = PAD_AXES.iter().position(|n| *n == name)?;
    Some((i as i32, if i == 1 || i == 3 { -1.0 } else { 1.0 }))
}

pub fn godot_to_pad_axis(i: i32) -> Option<&'static str> {
    PAD_AXES.get(usize::try_from(i).ok()?).copied()
}

pub fn describe(ev: Option<Ev>) -> String {
    match ev {
        None => "Unbound".into(),
        Some(Ev::Key(k)) => key_label(k).unwrap_or_else(|| format!("Key {k}")),
        Some(Ev::Button(b)) => {
            BUTTON_LABELS.get(b as usize).map(|s| s.to_string()).unwrap_or_else(|| format!("Button {b}"))
        }
        Some(Ev::Motion { axis, value }) => match axis {
            0 => format!("Left Stick {}", if value < 0.0 { "Left" } else { "Right" }),
            1 => format!("Left Stick {}", if value < 0.0 { "Up" } else { "Down" }),
            2 => format!("Right Stick {}", if value < 0.0 { "Left" } else { "Right" }),
            3 => format!("Right Stick {}", if value < 0.0 { "Up" } else { "Down" }),
            4 => "Left Trigger".into(),
            5 => "Right Trigger".into(),
            _ => format!("Axis {axis}"),
        },
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DictVal {
    Str(String),
    Num(f64),
}

pub type Dict = BTreeMap<String, DictVal>;

pub type Bindings = BTreeMap<String, BTreeMap<String, Dict>>;

fn num(d: &Dict, k: &str) -> Option<f64> {
    match d.get(k) {
        Some(DictVal::Num(n)) => Some(*n),
        _ => None,
    }
}

pub fn dict_to_event(d: &Dict) -> Option<Ev> {
    match d.get("type") {
        Some(DictVal::Str(t)) if t == "key" => Some(Ev::Key(num(d, "keycode")? as u32)),
        Some(DictVal::Str(t)) if t == "button" => Some(Ev::Button(num(d, "button_index")? as i32)),
        Some(DictVal::Str(t)) if t == "motion" => {
            Some(Ev::Motion { axis: num(d, "axis")? as i32, value: num(d, "axis_value")? as f32 })
        }
        _ => None,
    }
}

pub fn event_to_dict(ev: Ev) -> Dict {
    let s = |t: &str| ("type".to_string(), DictVal::Str(t.into()));
    let n = |k: &str, v: f64| (k.to_string(), DictVal::Num(v));
    match ev {
        Ev::Key(k) => [s("key"), n("keycode", k as f64)].into(),
        Ev::Button(b) => [s("button"), n("button_index", b as f64)].into(),
        Ev::Motion { axis, value } => [s("motion"), n("axis", axis as f64), n("axis_value", value as f64)].into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::actions::{action_index, Edges, Input};
    use crate::input::remap::*;
    use crate::input::*;

    fn d(entries: &[(&str, DictVal)]) -> Dict {
        entries.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }
    fn s(x: &str) -> DictVal {
        DictVal::Str(x.into())
    }
    fn n(x: f64) -> DictVal {
        DictVal::Num(x)
    }

    #[test]
    fn every_default_binding_round_trips_through_the_tables() {
        for a in ACTIONS.iter() {
            for e in a.events {
                match *e {
                    Ev::Key(k) => {
                        let c = godot_key_to_code(k).unwrap_or_else(|| panic!("{} key {k}", a.name));
                        assert_eq!(code_to_godot_key(&c), Some(k));
                    }
                    Ev::Button(b) => {
                        assert_eq!(pad_button_to_godot(godot_to_pad_button(b).unwrap()), Some(b));
                    }
                    Ev::Motion { axis, .. } => {
                        assert_eq!(pad_axis_to_godot(godot_to_pad_axis(axis).unwrap()).map(|x| x.0), Some(axis));
                    }
                }
            }
        }
        assert_eq!(code_to_godot_key("ShiftRight"), code_to_godot_key("ShiftLeft"));
    }

    #[test]
    fn a_punctuation_or_numpad_key_can_be_bound_and_drives_its_action() {
        let codes = [
            "Comma", "Period", "Slash", "Semicolon", "Quote", "BracketLeft", "BracketRight", "Backslash", "Minus", "Equal", "Backquote", "Numpad0", "Numpad8", "Numpad9",
            "NumpadAdd", "NumpadSubtract", "NumpadMultiply", "NumpadDivide", "NumpadDecimal",
        ];
        let mut seen = std::collections::HashSet::new();
        for code in codes {
            let k = code_to_godot_key(code).unwrap_or_else(|| panic!("{code} can't be bound"));
            assert!(seen.insert(k), "{code} shares a number with another key");
            assert_eq!(godot_key_to_code(k).as_deref(), Some(code));
            let label = describe(Some(Ev::Key(k)));
            assert!(!label.starts_with("Key "), "{code} shows as {label}");
            let mut r = Remap::default();
            assert!(r.rebind(ACCELERATE, SLOT_KEYBOARD, Ev::Key(k)));
            let mut i = Input::new(&r);
            i.key(code, true);
            assert!(i.pressed(ACCELERATE), "{code}");
        }
    }

    #[test]
    fn rebindable_actions_exist_and_have_both_slots() {
        let r = Remap::default();
        for (a, _) in REBINDABLE {
            assert!(r.current_event(a, SLOT_KEYBOARD).is_some() && r.current_event(a, SLOT_CONTROLLER).is_some());
        }
        assert_eq!(action_index("accelerate"), Some(ACCELERATE));
    }

    #[test]
    fn saved_godot_bindings_load_and_save_back_unchanged() {
        let mut saved = Bindings::new();
        saved.entry("accelerate".into()).or_default().insert("keyboard".into(), d(&[("type", s("key")), ("keycode", n(75.0))]));
        saved.entry("handbrake".into()).or_default().insert(
            "controller".into(),
            d(&[("type", s("motion")), ("axis", n(5.0)), ("axis_value", n(1.0))]),
        );
        let mut r = Remap::new(saved.clone());
        assert_eq!(r.current_event(ACCELERATE, SLOT_KEYBOARD), Some(Ev::Key(75)));
        assert_eq!(r.current_event(ACCELERATE, SLOT_CONTROLLER), Some(Ev::Motion { axis: 5, value: 1.0 }));
        assert_eq!(r.current_event(HANDBRAKE, SLOT_KEYBOARD), Some(Ev::Key(32)));
        assert!(r.rebind(ACCELERATE, SLOT_KEYBOARD, Ev::Key(75)));
        assert!(r.rebind(HANDBRAKE, SLOT_CONTROLLER, Ev::Motion { axis: 5, value: 1.0 }));
        assert_eq!(r.bindings, saved);
    }

    #[test]
    fn rebind_replaces_only_its_slot_and_rejects_a_mismatch() {
        let mut r = Remap::default();
        assert!(r.rebind(HANDBRAKE, SLOT_CONTROLLER, Ev::Button(3)));
        assert_eq!(r.current_event(HANDBRAKE, SLOT_CONTROLLER), Some(Ev::Button(3)));
        assert_eq!(r.current_event(HANDBRAKE, SLOT_KEYBOARD), Some(Ev::Key(32)));
        assert!(!r.rebind(ACCELERATE, SLOT_CONTROLLER, Ev::Key(74)));
        r.reset_defaults();
        assert_eq!(r.current_event(HANDBRAKE, SLOT_CONTROLLER), Some(Ev::Button(0)));
    }

    #[test]
    fn a_bad_saved_slot_leaves_the_slot_empty_and_non_rebindable_overrides_are_ignored() {
        let mut saved = Bindings::new();
        saved.entry("accelerate".into()).or_default().insert("keyboard".into(), d(&[("type", s("nonsense"))]));
        saved.entry("menu_up".into()).or_default().insert("keyboard".into(), d(&[("type", s("key")), ("keycode", n(75.0))]));
        let r = Remap::new(saved);
        assert_eq!(r.current_event(ACCELERATE, SLOT_KEYBOARD), None);
        assert_eq!(r.current_event(MENU_UP, SLOT_KEYBOARD), Some(Ev::Key(4194320)));
    }

    #[test]
    fn a_saved_slot_missing_its_value_is_left_empty_not_read_as_zero() {
        let mut saved = Bindings::new();
        saved.entry("accelerate".into()).or_default().insert("keyboard".into(), d(&[("type", s("key"))]));
        saved.entry("handbrake".into()).or_default().insert("controller".into(), d(&[("type", s("motion")), ("axis", n(5.0))]));
        let r = Remap::new(saved);
        assert_eq!(r.current_event(ACCELERATE, SLOT_KEYBOARD), None);
        assert_eq!(r.current_event(HANDBRAKE, SLOT_CONTROLLER), None);
    }

    #[test]
    fn describe_gives_human_labels() {
        assert_eq!(describe(Some(Ev::Key(87))), "W");
        assert_eq!(describe(Some(Ev::Key(4194305))), "Escape");
        assert_eq!(describe(Some(Ev::Button(0))), "A / Cross");
        assert_eq!(describe(Some(Ev::Motion { axis: 5, value: 1.0 })), "Right Trigger");
        assert_eq!(describe(None), "Unbound");
    }

    #[test]
    fn a_tap_shorter_than_a_tick_is_still_seen() {
        let mut i = Input::new(&Remap::default());
        i.key("KeyW", true);
        i.key("KeyW", false);
        assert!(!i.pressed(ACCELERATE));
        let t = i.take_tick_edges();
        assert!(t.just_pressed(ACCELERATE) && t.just_released(ACCELERATE));
        assert!(i.take_frame_edges().just_pressed(ACCELERATE));
        assert_eq!(i.take_tick_edges(), Edges::default());
    }

    #[test]
    fn pad_axes_press_by_sign_past_the_deadzone() {
        let mut i = Input::new(&Remap::default());
        i.pad_axis("LeftX", 0.1);
        assert!(!i.pressed(STEER_RIGHT));
        i.pad_axis("LeftX", -0.8);
        assert!(i.pressed(STEER_LEFT) && !i.pressed(STEER_RIGHT) && i.strength(STEER_LEFT) > 0.7);
        i.pad_axis("RightTrigger", 1.0);
        assert!(i.pressed(ACCELERATE));
        i.pad_button("South", true);
        assert!(i.pressed(MENU_SELECT) && i.pressed(HANDBRAKE));
    }

    #[test]
    fn releasing_all_held_inputs_ends_every_action_they_hold() {
        let mut i = Input::new(&Remap::default());
        i.key("KeyW", true);
        i.pad_axis("RightTrigger", 1.0);
        assert!(i.pressed(ACCELERATE));
        i.take_frame_edges();
        i.release_all();
        assert!(!i.pressed(ACCELERATE));
        assert_eq!(i.strength(ACCELERATE), 0.0);
        assert!(i.take_frame_edges().just_released(ACCELERATE));
    }
}
