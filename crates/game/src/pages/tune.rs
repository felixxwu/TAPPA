//! The car tuning page opened from the pause menu: grip, brake and aero balance sliders.

use super::common::{Entry, Page, Rows};
use crate::fitting::TUNE_AXES;
use ui::{NodeId, Tree};

pub const RESET: &str = "reset";

const LABELS: [(&str, &str, &str); 4] = [
    ("Handling", "Understeer", "Oversteer"),
    ("Brake balance", "Rear", "Front"),
    ("Aero grip", "Front", "Rear"),
    ("Torque split", "Rear", "Front"),
];

const SPLIT_AXIS: usize = 3;

const AERO_AXIS: usize = 2;

const STEPS: [f32; 4] = [0.01, 0.05, 0.05, 0.01];

pub fn shown(v: f32) -> String {
    let p = (v * 100.0).round() as i32;
    if p == 0 { "Neutral".into() } else { format!("{p:+}%") }
}

pub fn split_shown(base: f32, v: f32) -> String {
    format!("{}% front", ((base + v).clamp(0.0, 1.0) * 100.0).round() as i32)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Split {
    Hidden,
    Locked,
    Open(f32),
}

pub const SPLIT_LOCKED_HINT: &str = "Torque split: unlock it with the Gearbox upgrade.";

pub const AERO_LOCKED_HINT: &str = "Aero grip: needs the Aero kit or a Downforce upgrade.";

pub fn build(tree: &mut Tree, values: [f32; 4], split: Split, aero: bool) -> Page {
    let mut r = Rows::new(tree, "Tune car", "Changes apply straight away to the car you are driving");
    for (i, (key, reach)) in TUNE_AXES.into_iter().enumerate() {
        let ((name, lo, hi), step, v, reach) = (LABELS[i], STEPS[i], values[i], reach as f32);
        let mut text = shown(v);
        if i == AERO_AXIS && !aero {
            r.info(&Entry::new("", AERO_LOCKED_HINT).greyed());
            continue;
        }
        if i == SPLIT_AXIS {
            match split {
                Split::Hidden => continue,
                Split::Locked => {
                    r.info(&Entry::new("", SPLIT_LOCKED_HINT).greyed());
                    continue;
                }
                Split::Open(base) => text = split_shown(base, v),
            }
        }
        r.slider(key, name, v, (-reach, reach), step, &text, (lo, hi));
    }
    r.row(Entry::new(RESET, "Reset to car default"));
    r.finish(None)
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree, [0.0; 4], Split::Hidden, true).root
}
