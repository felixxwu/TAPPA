//! Every action in the input table, tried on every device a local player can hold.

use super::{idle_player, test_game, Play, Player};
use crate::local_player::ExtraInput;
use crate::seats::{self, Device, Seat};
use game::input::bindings::godot_key_to_code;
use game::input::{ACTIONS, HANDBRAKE, ACCELERATE, BRAKE_REVERSE, NITROUS, RESET_TO_ROAD, SHIFT_DOWN, SHIFT_UP, STEER_LEFT, STEER_RIGHT};
use game::tick::TickInput;
use platform::input::{DeviceEvent, PadAxis, PadButton};

const DRIVING: [usize; 9] = [ACCELERATE, BRAKE_REVERSE, STEER_LEFT, STEER_RIGHT, HANDBRAKE, NITROUS, SHIFT_UP, SHIFT_DOWN, RESET_TO_ROAD];
const LOOK: [&str; 4] = ["look_left", "look_right", "look_up", "look_down"];
const BUTTONS: [PadButton; 15] = [
    PadButton::South, PadButton::East, PadButton::West, PadButton::North, PadButton::LeftShoulder, PadButton::RightShoulder, PadButton::Select, PadButton::Start,
    PadButton::Mode, PadButton::LeftStick, PadButton::RightStick, PadButton::DPadUp, PadButton::DPadDown, PadButton::DPadLeft, PadButton::DPadRight,
];
const AXES: [PadAxis; 6] = [PadAxis::LeftX, PadAxis::LeftY, PadAxis::RightX, PadAxis::RightY, PadAxis::LeftTrigger, PadAxis::RightTrigger];

fn presses(device: Device) -> Vec<(DeviceEvent, DeviceEvent)> {
    if let Device::Pad(pad) = device {
        let buttons = BUTTONS.into_iter().map(|button| [true, false].map(|pressed| DeviceEvent::PadButton { pad, button, pressed }));
        let axes = AXES.into_iter().flat_map(|axis| [-1.0, 1.0].map(|push| [push, 0.0].map(|value| DeviceEvent::PadAxis { pad, axis, value })));
        return buttons.chain(axes).map(|[down, up]| (down, up)).collect();
    }
    let codes = (0..128).chain(4194304..4194500).filter_map(godot_key_to_code);
    codes.map(|code| [true, false].map(|pressed| DeviceEvent::Key { code: code.clone(), pressed })).map(|[down, up]| (down, up)).collect()
}

fn is_down(player: &Player, guest: bool, action: usize) -> bool {
    if guest { &player.seats[0].player.controls } else { &player.first.controls }.pressed(action)
}

fn read(player: &mut Player, guest: bool) -> TickInput {
    if guest { player.seats[0].player.drive_input(ExtraInput::default()) } else { player.drive_input() }
}

fn session(first: Device, guest: Option<(Device, Seat)>) -> Player {
    let mut player = idle_player();
    let mut game = test_game();
    game.car.drivetrain.engine.config.nitrous_boost_gain = 0.3;
    player.first.device = Some(first);
    player.first.play = Some(Play::new(game));
    if let Some((device, mut seat)) = guest {
        seat.player.device = Some(device);
        seat.player.controls.release_all();
        seat.player.game_mut().unwrap().car.drivetrain.engine.config.nitrous_boost_gain = 0.3;
        player.seats.push(seat);
        crate::play::offer_rally(&mut player.first.play.as_mut().unwrap().game, true);
        assert!(player.split_changed());
    }
    player
}

fn try_everything(player: &mut Player, device: Device, guest: bool, but: &[&str]) -> Vec<(usize, TickInput)> {
    let who = format!("{device:?}, guest {guest}, {} guests", player.seats.len());
    let idle = read(player, guest);
    let mut reached = Vec::new();
    for (down, up) in presses(device) {
        player.hear(down.clone());
        let input = read(player, guest);
        for action in 0..ACTIONS.len() {
            if is_down(player, guest, action) {
                assert!(!DRIVING.contains(&action) || input != idle, "{who}: {down:?} is {} and the car is not told", ACTIONS[action].name);
                assert!(player.seats.is_empty() || !is_down(player, !guest, action), "{who}: {down:?} reaches both players");
                reached.push((action, input));
            }
        }
        player.hear(up);
        read(player, guest);
    }
    let missing: Vec<&str> = (0..ACTIONS.len()).filter(|a| reached.iter().all(|r| r.0 != *a)).map(|a| ACTIONS[a].name).collect();
    assert_eq!(missing, but, "{who}: the actions no press reaches");
    reached.retain(|r| DRIVING.contains(&r.0));
    reached
}

#[test]
fn a_player_alone_reaches_every_action_from_the_keyboard_or_a_pad() {
    let keyboard = Device::Keyboard;
    try_everything(&mut session(keyboard, None), keyboard, false, &LOOK);
    let pad = Device::Pad(0);
    try_everything(&mut session(pad, None), pad, false, &["toggle_debug_arrows", "toggle_perf_overlay"]);
}

#[test]
fn players_sharing_a_screen_reach_every_action_and_a_guest_drives_like_the_first() {
    let (pad, other_pad, right, left) = (Device::Pad(0), Device::Pad(1), Device::Keyboard, Device::KeyboardLeft);
    let Some((_gpu, seat)) = seats::test_seat(left) else { return };
    let no_pad_keys = ["toggle_debug_arrows", "toggle_perf_overlay"];
    let not_on_the_right = ["toggle_perf_overlay", "look_left", "look_right", "look_up", "look_down"];
    let not_on_the_left = ["toggle_debug_arrows", "toggle_perf_overlay", "toggle_map", "look_left", "look_right", "menu_select", "look_up", "look_down"];

    let mut player = session(right, Some((left, seat)));
    try_everything(&mut player, right, false, &not_on_the_right);
    try_everything(&mut player, left, true, &not_on_the_left);

    let mut player = session(pad, player.seats.pop().map(|s| (right, s)));
    let first_pad = try_everything(&mut player, pad, false, &no_pad_keys);
    let whole_keyboard = try_everything(&mut session(right, None), right, false, &LOOK);
    assert_eq!(try_everything(&mut player, right, true, &LOOK), whole_keyboard);

    let mut player = session(pad, player.seats.pop().map(|s| (other_pad, s)));
    assert_eq!(try_everything(&mut player, other_pad, true, &no_pad_keys), first_pad);
}
