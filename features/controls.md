# Controls / Input Map

Every action, its deadzone and its default keys and pad buttons live in
`crates/game/src/input/table.rs` (`ACTIONS`). `crates/game/src/input/actions.rs`
(`Input`) turns raw device events into action strengths and press edges;
`crates/app/src/local_player.rs` (`LocalPlayer::drive_input`, the same for the first player and every split-screen guest) packs the driving actions into the tick's
`TickInput` for the car (`crates/physics/src/car.rs` `Car::physics_process`).

Keys and pad buttons are stored in Godot's key and button numbering
(`crates/game/src/input/bindings.rs`), so binding overrides saved by the Godot version
still load.

**Tests:** `crates/app/src/play/every_action_tests.rs` tries every action on every device, for the first
player and for a guest, and lists the ones a device is meant to lack; a new action fails it until every
device reaches it or is listed. Also `#[cfg(test)]` in `crates/game/src/input/remap.rs` and
`crates/game/src/input/bindings.rs`; touch controls in `crates/game/tests/touch.rs`;
menu navigation in `crates/game/tests/pages.rs` and `crates/ui/tests/ui.rs`.

| Action | Keys | Controller | Effect |
|--------|------|------------|--------|
| `accelerate` | W, ↑ | Right trigger | Throttle (drives backward in R) |
| `brake_reverse` | S, ↓ | Left trigger | Brake / reverse |
| `steer_left` / `steer_right` | A / D, ← / → | Left stick X | Steer |
| `handbrake` | Space, E | A / Cross, B / Circle | Rear-axle handbrake |
| `nitrous` | Left Shift | X / Square | Held: full throttle plus nitrous; does nothing when nitrous is not fitted ([nitrous.md](nitrous.md)) |
| `cycle_camera` | C | Y / Triangle | Cycle cameras; the choice is saved |
| `reset_to_road` | R | Right stick click | Put the car back on the nearest road |
| `look_left` / `look_right` / `look_up` / `look_down` | — | Right stick | Looks where the stick points while it is held, in every driving camera ([camera.md](camera.md)); not rebindable |
| `pause` | Esc | Start | Open / close the pause menu |
| `shift_up` / `shift_down` | X / Q | Right / left bumper | Manual shifts; only act when the gearbox is manual (see below) |
| `toggle_map` | M | Back | Opens and closes the map (`crates/app/src/map_input.rs`) |
| `menu_*`, `ui_accept`, `ui_cancel` | — | — | In the table; no game code reads them |

Menus don't use the action table: `crates/app/src/shell/keys.rs` `action` maps arrows / WASD,
Enter / Space, Backspace / E and the D-pad, A and B straight to nav actions, and Esc /
Start toggle the pause menu ([menu-navigation.md](menu-navigation.md)).

When the window loses focus, `App::lifecycle` in `crates/app/src/play.rs` calls `Input::release_all` on the primary controls and every split-screen seat, because key-up events sent while unfocused never arrive and would leave the action held. The seats are released again whenever the split starts or ends (`Player::split_changed` in `play/local_players.rs`): between rallies they hear nothing, so a key let go there would still be held at the next start. The first player is released too when the keyboard starts or stops being shared, because their keys change meaning.

## Shared keyboard

Two local players can split one keyboard ([multiplayer.md](multiplayer.md), "Local split screen").
`seats::source` in `crates/app/src/seats.rs` says whose key it is, and `seats::right_half_key` turns the right half's
keys into the default ones, so the action table and menus need no second layout.

| | Left half | Right half |
|---|---|---|
| Drive | WASD | Arrows |
| Handbrake | Space | / |
| Nitrous | Left Shift | . |
| Shift down / up | Q / X | ; / ' |
| Camera / reset | C / R | L / P |
| Menu accept / back | Space / Esc or E | Enter / Backspace |
| Pause | Esc | Backspace |

- It applies only while the screen is split (`Player::keyboard_shared`). Between rallies the first player has the whole keyboard.
- Both halves use the default bindings; the saved ones come back when sharing ends (`LocalPlayer::sync_bindings`).
- Every other key (M, H, F-keys, typed letters outside the left half) goes to the right half. The left player has no map key, and photo mode's WASD does not reach the right player.
- Right Shift does nothing, and P resets instead of opening the perf overlay. Backspace still deletes while a text field is open.
- No key uses Ctrl or Alt, which browsers and the OS claim. Cheap keyboards may drop some three-key combinations; a controller avoids that.

All actions use a 0.2 deadzone. Triggers and the stick give proportional throttle,
brake and steering (`Input::strength`). Steering input is a demand on the front tyres'
available cornering grip, not a wheel angle ([car-physics.md](car-physics.md)).

`gilrs` treats a trigger as a button with a value, so `translate_pad_event` in
`crates/platform/src/input.rs` turns it into `DeviceEvent::PadAxis`; there is no trigger
`PadButton`. Its press also counts as a full pull because `gilrs` can drop the value that follows
the very first press; its release is ignored, since the value that follows says how far the
trigger still is. Tests: `a_trigger_reports_how_far_it_is_pulled_…` there, `trigger_tests` in `play/controls.rs`.

**DualShock 4 on a Mac over Bluetooth.** The pad has a simple report (`0x01`) and a full one (`0x11`), and any program
that asks it for more (it was already in this mode when the bug was found) switches it to the full one until it is turned off.
macOS passes the full report on as one opaque value, so `gilrs` lists the pad but hears nothing. `crates/platform/src/dualshock.rs` reads the full
report itself, and `Gamepads::read` sends it as the same `PadButton` / `PadAxis` events under the pad's `gilrs` id.
In the simple mode the reader stays silent and `gilrs` does the work. `viewer --pads` prints what it hears as `full report: …`.
A DualSense has a similar full mode with another layout, which is not read.

When a controller disconnects (flat battery, pulled cable), everything it held is released
(`PadReleases` in `crates/platform/src/input.rs`), so the throttle or steering does not stay on.
Test: `unplugging_a_pad_lets_go_of_what_it_held_and_leaves_the_other_pad_alone`.

Two keys are handled by the shell directly, not through the action table
(`crates/app/src/shell.rs`): **H** cycles the debug overlay (`game.debug_overlay`) and
**P** cycles the perf overlay (`Perf::cycle`). **F9** saves a state snapshot
(`crates/app/src/play/saving.rs`, see [debug-tools.md](debug-tools.md)).

**Gearbox.** The transmission is automatic unless Settings → Controls → `Gearbox` is set to
manual ([wheel-input.md](wheel-input.md)); on touch it is always automatic
(`Game::touch_driving`), as the on-screen controls have no shift buttons. `Car::physics_process` only calls
`Engine::request_shift` from the shift actions when the engine is not automatic. They are
not offered for rebinding.

**Reset.** R / right stick click and the pause menu's "Reset to road"
(`crates/game/src/pages/pause.rs`, `PauseEffect::ResetToRoad`) both put the car on the
nearest road, or on a stage back at the last checkpoint or the start ([rally-runs.md](rally-runs.md)).

## Rebinding (Settings → Controls → Key bindings)

Only the actions in `crates/game/src/input/remap.rs` `REBINDABLE` can be rebound:
`accelerate`, `brake_reverse`, `steer_left`, `steer_right`, `handbrake`, `nitrous`,
`cycle_camera`, `reset_to_road` and `pause`. The debug keys, `look_*`, `toggle_map`,
and `shift_*` are not, and menu keys are fixed.

The **Key bindings** page (`SettingsPage::Bindings`, opened from the Controls menu `SettingsPage::Controls`, in
`crates/game/src/pages/settings.rs`) is reachable from the title-screen Settings and the
pause menu. Each action has a **keyboard** button and a **controller** button showing
its current binding; pick one and press the new key or pad input
(`Menus::start_capture` / `Menus::capture` in `crates/game/src/pages/menus.rs`; Esc
cancels, and so does a back or pause press on the device the slot is not for, such as B / Circle or Start while
it waits for a key, so a player with only a gamepad is not stuck there). Letters, digits, punctuation, the numpad, F1-F12 and the `SPECIAL_KEYS` in
`crates/game/src/input/bindings.rs` can be bound; any other key is ignored and the button
keeps waiting. **Reset to defaults** clears all overrides (`Remap::reset_defaults`).

The model is `Remap` (`remap.rs`):

- Overrides are saved in the profile under `SETTING_KEY` (`"input_bindings"`) as
  `{ action: { keyboard: <event>, controller: <event> } }` (`bindings_to_json` /
  `bindings_from_json`). `LocalPlayer::sync_bindings` in `local_player.rs` reapplies them whenever the
  saved setting changes.
- Each action has two slots, a keyboard key and a controller button/axis. An override
  replaces only its slot's defaults (`Remap::events`), so rebinding the key leaves the
  controller binding alone and vice versa. A trigger or stick is stored as an axis and
  sign. A saved slot that is unknown or missing a field is left empty (shown as
  "Unbound") rather than read as a default value.
- One key or button does one driving job. `Remap::rebind` takes it from the rebindable action that
  had it: that action keeps its other default key if it has one, otherwise it gets the key just given
  up (a swap). Saves from before this rule can hold a shared key; picking the key an action already
  shows changes nothing, so no action ends up without one and a second default key (↑ beside W) stays. The actions that can't be rebound but share the controls (`YIELD_TO_REBINDS`: map,
  manual shifts, `look_*`, the H and P overlays) stop reacting to a key the player has bound, until
  it is bound elsewhere or reset.
- A rebound pause key is translated into an Esc press, and the stock Esc / Start are
  swallowed while they are no longer bound (`shell_event` in `play/controls.rs`, used by split-screen seats too), so the
  shell's pause toggle follows the binding. M / Back, H and P are swallowed the same way when bound to driving. Pause on a trigger or stick fires once per pull
  (`Input::pad_axis`).

The camera can also be **picked directly** on the Settings → Display → Camera page (see
[menus.md](menus.md)).

## Touch / mobile

On touch devices the same driving inputs come from on-screen controls
(`crates/game/src/touch.rs`, merged into the actions in `LocalPlayer::drive_input`), see
[mobile-controls.md](mobile-controls.md). A steering wheel is read by
`crates/game/src/input/wheel.rs` ([wheel-input.md](wheel-input.md)).

See also: [car-physics.md](car-physics.md),
[engine-and-transmission.md](engine-and-transmission.md),
[drivetrain-and-tires.md](drivetrain-and-tires.md),
[debug-tools.md](debug-tools.md).
