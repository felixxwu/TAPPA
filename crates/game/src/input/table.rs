//! Every input action: its name, deadzone and default keys and pad buttons. Edit here to add an action or change a default.

use super::actions::{ActionDef, Ev};

pub const UI_ACCEPT: usize = 0;
pub const UI_CANCEL: usize = 1;
pub const ACCELERATE: usize = 2;
pub const BRAKE_REVERSE: usize = 3;
pub const STEER_LEFT: usize = 4;
pub const STEER_RIGHT: usize = 5;
pub const PAUSE: usize = 6;
pub const TOGGLE_DEBUG_ARROWS: usize = 7;
pub const TOGGLE_PERF_OVERLAY: usize = 8;
pub const TOGGLE_MAP: usize = 9;
pub const HANDBRAKE: usize = 10;
pub const SHIFT_UP: usize = 11;
pub const SHIFT_DOWN: usize = 12;
pub const NITROUS: usize = 13;
pub const CYCLE_CAMERA: usize = 14;
pub const RESET_TO_ROAD: usize = 15;
pub const LOOK_LEFT: usize = 16;
pub const LOOK_RIGHT: usize = 17;
pub const MENU_LEFT: usize = 18;
pub const MENU_RIGHT: usize = 19;
pub const MENU_SELECT: usize = 20;
pub const MENU_BACK: usize = 21;
pub const MENU_UP: usize = 22;
pub const MENU_DOWN: usize = 23;
pub const LOOK_UP: usize = 24;
pub const LOOK_DOWN: usize = 25;

pub const LOOK_DEADZONE: f32 = 0.35;

pub static ACTIONS: [ActionDef; 26] = [
    ActionDef { name: "ui_accept", deadzone: 0.2, events: &[Ev::Key(4194309), Ev::Key(4194310), Ev::Key(32), Ev::Button(0)] },
    ActionDef { name: "ui_cancel", deadzone: 0.2, events: &[Ev::Key(4194305), Ev::Button(1)] },
    ActionDef { name: "accelerate", deadzone: 0.2, events: &[Ev::Key(87), Ev::Key(4194320), Ev::Motion { axis: 5, value: 1.0 }] },
    ActionDef { name: "brake_reverse", deadzone: 0.2, events: &[Ev::Key(83), Ev::Key(4194322), Ev::Motion { axis: 4, value: 1.0 }] },
    ActionDef { name: "steer_left", deadzone: 0.2, events: &[Ev::Key(65), Ev::Key(4194319), Ev::Motion { axis: 0, value: -1.0 }] },
    ActionDef { name: "steer_right", deadzone: 0.2, events: &[Ev::Key(68), Ev::Key(4194321), Ev::Motion { axis: 0, value: 1.0 }] },
    ActionDef { name: "pause", deadzone: 0.2, events: &[Ev::Key(4194305), Ev::Button(6)] },
    ActionDef { name: "toggle_debug_arrows", deadzone: 0.2, events: &[Ev::Key(72)] },
    ActionDef { name: "toggle_perf_overlay", deadzone: 0.2, events: &[Ev::Key(80)] },
    ActionDef { name: "toggle_map", deadzone: 0.2, events: &[Ev::Key(77), Ev::Button(4)] },
    ActionDef { name: "handbrake", deadzone: 0.2, events: &[Ev::Key(32), Ev::Key(69), Ev::Button(0), Ev::Button(1)] },
    ActionDef { name: "shift_up", deadzone: 0.2, events: &[Ev::Key(88), Ev::Button(10)] },
    ActionDef { name: "shift_down", deadzone: 0.2, events: &[Ev::Key(81), Ev::Button(9)] },
    ActionDef { name: "nitrous", deadzone: 0.2, events: &[Ev::Key(4194325), Ev::Button(2)] },
    ActionDef { name: "cycle_camera", deadzone: 0.2, events: &[Ev::Key(67), Ev::Button(3)] },
    ActionDef { name: "reset_to_road", deadzone: 0.2, events: &[Ev::Key(82), Ev::Button(8)] },
    ActionDef { name: "look_left", deadzone: LOOK_DEADZONE, events: &[Ev::Motion { axis: 2, value: -1.0 }] },
    ActionDef { name: "look_right", deadzone: LOOK_DEADZONE, events: &[Ev::Motion { axis: 2, value: 1.0 }] },
    ActionDef { name: "menu_left", deadzone: 0.2, events: &[Ev::Key(4194319), Ev::Key(65), Ev::Button(13)] },
    ActionDef { name: "menu_right", deadzone: 0.2, events: &[Ev::Key(4194321), Ev::Key(68), Ev::Button(14)] },
    ActionDef { name: "menu_select", deadzone: 0.2, events: &[Ev::Key(4194309), Ev::Button(0)] },
    ActionDef { name: "menu_back", deadzone: 0.2, events: &[Ev::Key(4194305), Ev::Button(1)] },
    ActionDef { name: "menu_up", deadzone: 0.2, events: &[Ev::Key(4194320), Ev::Key(87), Ev::Button(11)] },
    ActionDef { name: "menu_down", deadzone: 0.2, events: &[Ev::Key(4194322), Ev::Key(83), Ev::Button(12)] },
    ActionDef { name: "look_up", deadzone: LOOK_DEADZONE, events: &[Ev::Motion { axis: 3, value: -1.0 }] },
    ActionDef { name: "look_down", deadzone: LOOK_DEADZONE, events: &[Ev::Motion { axis: 3, value: 1.0 }] },
];
