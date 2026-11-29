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
