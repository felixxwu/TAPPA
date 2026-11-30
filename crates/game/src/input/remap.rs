//! Rebinding model behind the settings "Key bindings" page: factory defaults from the action table plus the player's saved
//! overrides (one keyboard slot and one controller slot per rebindable action). Port of `input_remap.gd`.

use super::actions::{ActionDef, Ev};
use super::bindings::{dict_to_event, event_to_dict, Bindings};
use super::*;

pub const SETTING_KEY: &str = "input_bindings";
pub const SLOT_KEYBOARD: &str = "keyboard";
pub const SLOT_CONTROLLER: &str = "controller";

/// Rebindable actions in display order, with their labels.
pub const REBINDABLE: [(usize, &str); 9] = [
    (ACCELERATE, "Accelerate"),
    (BRAKE_REVERSE, "Brake / Reverse"),
    (STEER_LEFT, "Steer left"),
    (STEER_RIGHT, "Steer right"),
    (HANDBRAKE, "Handbrake"),
    (NITROUS, "Nitrous"),
    (CYCLE_CAMERA, "Cycle camera"),
    (RESET_TO_ROAD, "Reset to road"),
    (PAUSE, "Pause"),
];

pub fn slot_for_event(ev: Ev) -> &'static str {
    match ev {
        Ev::Key(_) => SLOT_KEYBOARD,
        Ev::Button(_) | Ev::Motion { .. } => SLOT_CONTROLLER,
    }
}

/// The saved `input_bindings` setting as JSON: `{action: {slot: {"type": "key", "keycode": 75}}}`.
pub fn bindings_to_json(b: &Bindings) -> serde_json::Value {
    let dict = |d: &super::bindings::Dict| -> serde_json::Value {
        d.iter().map(|(k, v)| (k.clone(), match v {
            super::bindings::DictVal::Str(s) => serde_json::json!(s),
            super::bindings::DictVal::Num(n) => serde_json::json!(n),
        })).collect::<serde_json::Map<_, _>>().into()
    };
    b.iter().map(|(a, slots)| (a.clone(), slots.iter().map(|(s, d)| (s.clone(), dict(d))).collect::<serde_json::Map<_, _>>().into())).collect::<serde_json::Map<_, _>>().into()
}

/// Reads the saved setting back; anything that isn't an action, slot and event object is skipped.
pub fn bindings_from_json(v: &serde_json::Value) -> Bindings {
    use super::bindings::{Dict, DictVal};
    let mut out = Bindings::new();
    for (action, slots) in v.as_object().into_iter().flatten() {
        for (slot, d) in slots.as_object().into_iter().flatten() {
            let d: Dict = d.as_object().into_iter().flatten().filter_map(|(k, x)| Some((k.clone(), match x {
                serde_json::Value::String(s) => DictVal::Str(s.clone()),
                serde_json::Value::Number(n) => DictVal::Num(n.as_f64()?),
                _ => return None,
            }))).collect();
            out.entry(action.clone()).or_default().insert(slot.clone(), d);
        }
    }
    out
}

#[derive(Default, Clone, Debug)]
pub struct Remap {
    pub bindings: Bindings,
}

impl Remap {
    pub fn new(bindings: Bindings) -> Self {
        Remap { bindings }
    }

    /// The events an action responds to now: defaults, with each overridden slot replaced.
    pub fn events(&self, action: usize) -> Vec<Ev> {
        let def: &ActionDef = &ACTIONS[action];
        let over = self.bindings.get(def.name).filter(|_| REBINDABLE.iter().any(|r| r.0 == action));
        let mut out = Vec::new();
        for slot in [SLOT_KEYBOARD, SLOT_CONTROLLER] {
            match over.and_then(|o| o.get(slot)) {
                Some(d) => out.extend(dict_to_event(d)),
                None => out.extend(def.events.iter().copied().filter(|e| slot_for_event(*e) == slot)),
            }
        }
        out
    }

    /// Binds `ev` to the slot it belongs to; false (a no-op) if `slot` is not that slot.
    pub fn rebind(&mut self, action: usize, slot: &str, ev: Ev) -> bool {
        if slot_for_event(ev) != slot {
            return false;
        }
        self.bindings.entry(ACTIONS[action].name.into()).or_default().insert(slot.into(), event_to_dict(ev));
        true
    }

    pub fn reset_defaults(&mut self) {
        self.bindings.clear();
    }

    pub fn current_event(&self, action: usize, slot: &str) -> Option<Ev> {
        self.events(action).into_iter().find(|e| slot_for_event(*e) == slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::actions::Input;

    #[test]
    fn rebound_key_drives_the_action_and_the_old_key_does_not() {
        let mut r = Remap::default();
        assert!(r.rebind(ACCELERATE, SLOT_KEYBOARD, Ev::Key(75)));
        let mut i = Input::new(&r);
        i.key("KeyW", true);
        assert!(!i.pressed(ACCELERATE));
        i.key("KeyK", true);
        assert_eq!(i.strength(ACCELERATE), 1.0);
        assert!(i.take_tick_edges().just_pressed(ACCELERATE));
    }

    #[test]
    fn rebind_applies_live_and_survives_the_saved_json() {
        let mut r = Remap::default();
        let mut i = Input::new(&r);
        i.key("KeyR", true);
        assert!(i.pressed(RESET_TO_ROAD));
        r.rebind(RESET_TO_ROAD, SLOT_CONTROLLER, Ev::Button(3));
        r.rebind(CYCLE_CAMERA, SLOT_KEYBOARD, Ev::Key(86));
        i.set_bindings(&Remap::new(bindings_from_json(&bindings_to_json(&r.bindings))));
        assert!(i.pressed(RESET_TO_ROAD), "the keyboard slot was not rebound");
        i.pad_button("North", true);
        assert!(i.binds(RESET_TO_ROAD, Ev::Button(3)));
        i.pad_button("North", false);
        i.key("KeyC", true);
        assert!(!i.pressed(CYCLE_CAMERA));
        i.key("KeyV", true);
        assert!(i.pressed(CYCLE_CAMERA));
    }

    #[test]
    fn rebound_pad_button_replaces_the_default_one() {
        let mut r = Remap::default();
        r.rebind(HANDBRAKE, SLOT_CONTROLLER, Ev::Button(2));
        let mut i = Input::new(&r);
        i.pad_button("South", true);
        assert!(!i.pressed(HANDBRAKE));
        i.pad_button("West", true);
        assert!(i.pressed(HANDBRAKE));
    }
}
