//! The rebinding model behind the settings "Key bindings" page: factory defaults plus the player's saved changes.

use super::actions::{ActionDef, Ev};
use super::bindings::{dict_to_event, event_to_dict, Bindings};
use super::*;

pub const SETTING_KEY: &str = "input_bindings";
pub const SLOT_KEYBOARD: &str = "keyboard";
pub const SLOT_CONTROLLER: &str = "controller";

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

const YIELD_TO_REBINDS: [usize; 9] = [TOGGLE_DEBUG_ARROWS, TOGGLE_PERF_OVERLAY, TOGGLE_MAP, SHIFT_UP, SHIFT_DOWN, LOOK_LEFT, LOOK_RIGHT, LOOK_UP, LOOK_DOWN];

fn same_input(a: Ev, b: Ev) -> bool {
    match (a, b) {
        (Ev::Motion { axis: a, value: x }, Ev::Motion { axis: b, value: y }) => a == b && x * y > 0.0,
        _ => a == b,
    }
}

pub fn slot_for_event(ev: Ev) -> &'static str {
    match ev {
        Ev::Key(_) => SLOT_KEYBOARD,
        Ev::Button(_) | Ev::Motion { .. } => SLOT_CONTROLLER,
    }
}

pub fn bindings_to_json(b: &Bindings) -> serde_json::Value {
    let dict = |d: &super::bindings::Dict| -> serde_json::Value {
        d.iter().map(|(k, v)| (k.clone(), match v {
            super::bindings::DictVal::Str(s) => serde_json::json!(s),
            super::bindings::DictVal::Num(n) => serde_json::json!(n),
        })).collect::<serde_json::Map<_, _>>().into()
    };
    b.iter().map(|(a, slots)| (a.clone(), slots.iter().map(|(s, d)| (s.clone(), dict(d))).collect::<serde_json::Map<_, _>>().into())).collect::<serde_json::Map<_, _>>().into()
}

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
        if YIELD_TO_REBINDS.contains(&action) {
            out.retain(|e| !self.chosen_by_player(*e));
        }
        out
    }

    fn chosen_by_player(&self, ev: Ev) -> bool {
        REBINDABLE
            .iter()
            .filter_map(|(a, _)| self.bindings.get(ACTIONS[*a].name)?.get(slot_for_event(ev)))
            .filter_map(dict_to_event)
            .any(|e| same_input(e, ev))
    }

    pub fn rebind(&mut self, action: usize, slot: &str, ev: Ev) -> bool {
        if slot_for_event(ev) != slot {
            return false;
        }
        let given_up = self.current_event(action, slot);
        if given_up.is_some_and(|e| same_input(e, ev)) {
            return true;
        }
        for (other, _) in REBINDABLE.into_iter().filter(|r| r.0 != action) {
            let (taken, kept): (Vec<Ev>, Vec<Ev>) =
                self.events(other).into_iter().filter(|e| slot_for_event(*e) == slot).partition(|e| same_input(*e, ev));
            if !taken.is_empty() {
                self.set_slot(other, slot, kept.first().copied().or(given_up));
            }
        }
        self.set_slot(action, slot, Some(ev));
        true
    }

    fn set_slot(&mut self, action: usize, slot: &str, ev: Option<Ev>) {
        let saved = ev.map(event_to_dict).unwrap_or_default();
        self.bindings.entry(ACTIONS[action].name.into()).or_default().insert(slot.into(), saved);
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
    fn taking_another_actions_only_key_swaps_the_two() {
        let mut r = Remap::default();
        r.rebind(NITROUS, SLOT_KEYBOARD, Ev::Key(67));
        assert_eq!(r.events(NITROUS)[0], Ev::Key(67));
        assert_eq!(r.current_event(CYCLE_CAMERA, SLOT_KEYBOARD), Some(Ev::Key(4194325)));
        let mut i = Input::new(&Remap::new(bindings_from_json(&bindings_to_json(&r.bindings))));
        i.key("KeyC", true);
        assert!(i.pressed(NITROUS) && !i.pressed(CYCLE_CAMERA));

        r.rebind(BRAKE_REVERSE, SLOT_CONTROLLER, Ev::Motion { axis: 5, value: 1.0 });
        assert_eq!(r.current_event(ACCELERATE, SLOT_CONTROLLER), Some(Ev::Motion { axis: 4, value: 1.0 }));
        assert_eq!(r.current_event(CYCLE_CAMERA, SLOT_CONTROLLER), Some(Ev::Button(3)), "only the taken slot changes");
    }

    #[test]
    fn an_action_with_a_second_key_keeps_that_one_when_the_first_is_taken() {
        let mut r = Remap::default();
        r.rebind(ACCELERATE, SLOT_KEYBOARD, Ev::Key(32));
        let mut i = Input::new(&r);
        i.key("Space", true);
        assert!(i.pressed(ACCELERATE) && !i.pressed(HANDBRAKE));
        i.key("KeyE", true);
        assert!(i.pressed(HANDBRAKE));
    }

    #[test]
    fn picking_the_input_a_slot_already_shows_keeps_its_second_default() {
        let mut r = Remap::default();
        for (action, _) in REBINDABLE {
            for slot in [SLOT_KEYBOARD, SLOT_CONTROLLER] {
                let before = r.events(action);
                assert!(r.rebind(action, slot, r.current_event(action, slot).unwrap()));
                assert_eq!(r.events(action), before, "{} {slot}", ACTIONS[action].name);
            }
        }
    }

    #[test]
    fn opposite_stick_directions_do_not_clash() {
        let mut r = Remap::default();
        r.rebind(STEER_LEFT, SLOT_CONTROLLER, Ev::Motion { axis: 0, value: -1.0 });
        assert_eq!(r.current_event(STEER_RIGHT, SLOT_CONTROLLER), Some(Ev::Motion { axis: 0, value: 1.0 }));
    }

    #[test]
    fn a_fixed_action_gives_up_a_key_the_player_binds_and_gets_it_back() {
        let mut r = Remap::default();
        r.rebind(ACCELERATE, SLOT_KEYBOARD, Ev::Key(77));
        r.rebind(NITROUS, SLOT_CONTROLLER, Ev::Button(10));
        let mut i = Input::new(&r);
        i.key("KeyM", true);
        i.pad_button("RightShoulder", true);
        assert!(i.pressed(ACCELERATE) && !i.pressed(TOGGLE_MAP));
        assert!(i.pressed(NITROUS) && !i.pressed(SHIFT_UP));
        i.key("KeyX", true);
        assert!(i.pressed(SHIFT_UP), "the other shift key still works");
        r.reset_defaults();
        i.set_bindings(&r);
        assert!(i.pressed(TOGGLE_MAP));
    }

    #[test]
    fn the_right_stick_looks_exactly_where_it_points() {
        let mut i = Input::new(&Remap::default());
        assert_eq!(i.look(), None);
        for deg in (-175..=175).step_by(5) {
            let (left, up) = (deg as f32).to_radians().sin_cos();
            for push in [0.5, 1.0] {
                i.pad_axis("RightX", -left * push);
                i.pad_axis("RightY", up * push);
                let yaw = i.look().expect("the stick is held").to_degrees();
                assert!((yaw - deg as f32).abs() < 0.01, "{push} of the way to {deg} looks {yaw}");
            }
        }
        i.pad_axis("RightX", 0.0);
        i.pad_axis("RightY", -1.0);
        assert_eq!(i.look().map(|yaw| yaw.abs().to_degrees()), Some(180.0), "down looks back");
        i.pad_axis("RightY", 0.0);
        assert_eq!(i.look(), None);
    }

    #[test]
    fn a_stick_that_does_not_rest_quite_in_the_middle_looks_nowhere() {
        let mut i = Input::new(&Remap::default());
        i.pad_axis("RightX", LOOK_DEADZONE * 0.6);
        i.pad_axis("RightY", LOOK_DEADZONE * 0.6);
        assert_eq!(i.look(), None);
        i.pad_axis("RightX", LOOK_DEADZONE * 0.9);
        i.pad_axis("RightY", LOOK_DEADZONE * 0.9);
        assert!(i.look().is_some(), "both axes together are past the deadzone");
    }

    #[test]
    fn a_look_direction_the_player_drives_with_no_longer_looks() {
        let mut r = Remap::default();
        r.rebind(ACCELERATE, SLOT_CONTROLLER, Ev::Motion { axis: 3, value: -1.0 });
        let mut i = Input::new(&r);
        i.pad_axis("RightY", 1.0);
        assert_eq!(i.look(), None);
        i.pad_axis("RightY", -1.0);
        assert!(i.look().is_some());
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
