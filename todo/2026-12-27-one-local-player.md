# The first player becomes a seat like any other

**Status:** 2026-12-27. Approved: do all five steps. All five steps are built (`crates/app/src/local_player.rs`).

**Depends on:** nothing. Touches the same files as any split-screen or controls work, so don't run it beside that.

## 1. Why

There are two versions of "a person playing on this machine". The first is `Player` in `crates/app/src/play.rs`,
which is also the whole application. The others are `Seat` in `crates/app/src/seats.rs`. A feature is written for
the first player, and the guests get it only if someone remembers. These fixes were all that kind of miss:
`f4cee41`, `4ed9691`, `5f68292`, `dd512c3`, `cb4b9e0`, `6dcc13f`, `e368fd5`, `dab2cc9`.

`crates/app/src/play/every_action_tests.rs` now catches a control that reaches one and not the other. It does not
catch a missed step in the frame, the sound or the drawing.

## 2. What was there twice

| | First player | Guest |
|---|---|---|
| Game, controls, clock, network | `Player::{play, controls, clock, mp}` | `Seat::{play, controls, clock, mp}` |
| Device | `Player::primary_dev` | `Seat::device` |
| Drawing | `Player::gfx` (`Gfx::{world, shell, present}`) | `Seat::{world, shell, present}` |
| Loads in progress | `car_id`, `car_rx`, `ghost_id`, `ghost_rx`, `preview_rx`, `preview_failed`, `jobs`, `bound` | the same names |
| Saved key bindings | `Player::sync_bindings` | `Seat::sync_bindings` |
| Driving input | `Player::drive_input` | `Seat::drive_input` |
| Key and pad events | the end of `Player::hear` | `Seat::input` |
| Look, camera button, step the game | inside `Player::frame` | `Seat::frame` |

`prepare_scene`, `sync_car`, `sync_ghost`, `sync_previews`, `pump_streaming`, `shell_event` and
`game_loop::run_frame` are already shared functions.

## 3. What belongs to the machine, not to a player

These stay on `Player`, once: the window, `Gpu` and surface, sound, saving and the cloud (`persist`), the debug
log, frame timing and the frame cap, seat loading, the split flags, `--autodrive` and the scripted wheel.

The mouse, touch and the racing wheel also stay there, because only the first player has them. They reach that
player's car as extra input (section 4, step 2).

## 4. The change

Each step is its own commit, leaves the game working and can be the last one.

1. **(Built) Move the shared fields into one struct.** `LocalPlayer { play, controls, clock, mp, device, bound, jobs }`
   plus the loads in progress. `Player` holds one as `first`; `Seat` holds one too. `sync_bindings` becomes one
   method. No behaviour changes.
2. **(Built) One `drive_input`.** `LocalPlayer::drive_input(extra)` reads the controls and merges `extra`: what the wheel,
   touch and autodrive ask for. A guest passes nothing. The scripted wheel's set-up leaves this function.
3. **(Built) One way to hear an event.** `LocalPlayer::hear(ev)` updates the controls and says what the menus should get.
   `Player::hear` keeps the routing (whose device is it?) and the mouse, touch and wheel cases.
4. **(Built) One frame step.** `LocalPlayer::take_input` does look, camera button and driving input; `run_frame`
   was already shared, and the idle and fly-in views are worked out between the two, so it stays its own call. The first
   player's extras (photo mode, `FrameTimes`, drawing inside the step when not split) stay in `Player::frame`.
5. **(Built) Move `world`, `shell` and `present` in as well**, as `LocalPlayer::view` (`View`, an `Option`).
   `Gfx` keeps the format, `Gpu` and surface.
   `draw_split_screen` and `relayout` then loop over all the panes instead of treating `rects[0]` apart, and
   `Seat` is only an id and a `LocalPlayer`.

Steps 1 to 3 remove most of the copies that caused bugs. Step 5 is the largest and the riskiest.

## 5. What must stay different

`Seat::new` sets a guest up differently on purpose, and this work must keep it: `pose_feed` off, no `replay`,
`can_quit` and `can_multiplayer` off, `local_seat` on, a guest profile (`persist::start_guest`) and `Mp::local`.
Saving runs only for the first player.

## 6. Risks

- **The first player's drawing appears before their game.** `gfx` and `play` are each an `Option` and load
  separately, and the loading page draws with no game. A guest always has both. Step 5 has to keep that, so
  `LocalPlayer` can't simply own both without `Option`.
- **Tests build a `Player` with no graphics** (`idle_player`). Steps 1 to 4 must not need a `World` or `Shell`.
- **Android recreates the surface** when the app returns (`Player::recreate_surface`), so the surface must not
  move into `LocalPlayer`.
- **Order inside `Player::frame` matters** (input before `run_frame`, saving after it). Move calls without
  reordering them.

## 7. Tests

- `every_action_tests.rs`, `local_slot_tests`, `trigger_tests` and `first_player_wheel_tests` must pass unchanged
  through every step, apart from field paths.
- Step 4 adds one test: the same look and camera presses move the first player's and a guest's game alike.
- Step 5: compare a one-player and a two-player render before and after, and run the web replay benchmark
  (`features/benchmark.md`), because it touches the draw path.

## 8. Decided

All five steps. The wheel, mouse and touch stay first-player only.

## 9. Docs

Update `features/multiplayer.md` ("Local split screen"), `features/controls.md` and
`features/code-notes/app.md` with each step.
