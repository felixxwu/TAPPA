# Adaptive graphics

**Source:** `crates/game/src/adaptive/` (`controller.rs` `Controller`, `knob.rs` `Knob`,
`level_knobs.rs` `build`). The path corridor of full-detail terrain is in
`crates/terrain/src/planner.rs` (`Planner::wanted_near_tiles`).

**Tests:** `crates/game/tests/adaptive.rs` (the controller and the level's knobs; the same file
also holds unrelated display, update-check and photo-camera tests), `crates/terrain/tests/planner.rs`.

**Status: not running.** The controller is pure logic with its tests, but nothing in the game feeds
it frame samples or applies its levels: the game draws at its authored settings, and the P overlay's
second page only says "adaptive graphics: not running" (`crates/app/src/shell/perf_overlay.rs` `adaptive_text`).
There is no Graphics page either. What follows is how the controller decides, for whoever wires it.

## How the controller decides

- **Inputs.** Each frame the caller passes a `Sample`: clock, the frame's cost and GPU time in ms,
  the budget, the gap since the last frame, draw calls and primitives, whether the frame is `quiet`
  (nothing on the car's path still loading) and the count of terrain near-misses. Nothing in the
  controller reads a clock. It aims for `budget × adaptive_margin`.
- **Settings (`level_knobs::build`).** Each `Knob` has levels, a look weight per step
  (`adaptive_weights`) and a first cost guess (`adaptive_priors_ms`); it starts in the middle.

  | id | meant to change |
  |----|-----------------|
  | `trees`, `cover_near`, `cover_far` | a draw distance, as a share of the authored one (`adaptive_distance_levels` steps down to `adaptive_distance_floor`, `level_knobs::share`) |
  | `terrain` | the far ring radius, from 3 to the authored one; also cut when the car rolls onto a tile without full detail (`miss_target`) |
  | `surface_fx`, `smoke`, `flames`, `spectators`, `weather` | effect amounts or on/off |
  | `resolution` | render scale; the last resort, starts at the top |

  A distance step whose reach lies past the fog (`LevelInputs::fog_end_m`) weighs nothing, so it is
  cut first and never raised.
- **Cutting (`Controller::feed` → `drop`).** Over budget (p90 of the last `adaptive_window_s`, or
  `adaptive_miss_count` frame gaps over `adaptive_miss_factor` × budget) for `adaptive_over_hold_s`
  → a raise less than `adaptive_revert_window_s` old is undone and backed off; otherwise the knob
  with the most estimated ms per unit of look lost goes down a step. Resolution is cut only when
  every other knob is at its floor. Cuts are at least `adaptive_drop_cooldown_s` apart.
- **Raising (`raise`).** Room to spare for `adaptive_raise_hold_s` (or `adaptive_settle_s` when the
  room is `adaptive_fast_climb_factor` times the step's cost) → resolution first if it is below its
  top, else the step with the most look per ms that fits in the room.
- **Learning (`measure`).** After each change, the mean cost of quiet frames over
  `adaptive_experiment_s` (starting `adaptive_settle_s` after it) against the mean before gives the
  step's cost, blended with a running fit of ms per draw call and per thousand primitives
  (`fit_add`). A resolution cut that saves nothing backs off. Failed raises back a knob off along
  `adaptive_backoff_s`; an empty or non-numeric `adaptive_backoff_s` falls back to a single 30 s step (`Params::from_config`); failures shrink after `adaptive_backoff_shrink_s` and estimates drift back to
  their prior over `adaptive_estimate_decay_s` (`decay`), so nothing stays low for good.
- **Pauses.** A frame gap over `adaptive_pause_ms`, or a call to `disturbed` (meant for a teleport,
  reload or weather swap), clears the window and waits `adaptive_settle_s`.
- **Memory.** `to_dict(now_s)` / `from_dict(d, now_s)` save and restore each knob's level, cost,
  samples, fails and the back-off time it has left (the clock starts over each session), clamping junk.

## Full detail on the car's path

This part does run. `Planner::wanted_near_tiles` wants near (full-detail) tiles round the car and
along its velocity for `PlanSettings::near_lead_s` of travel, each ranked by seconds until the car
reaches it (`NEAR_AHEAD_PRIORITY + eta`), above everything but collision. The strip narrows from a
tile each side to half a tile by `NARROW_AT_MPS`. A tile the path stopped wanting stays built for
`NEAR_WANT_HOLD_US` so steering doesn't churn it. See [level-streamer.md](level-streamer.md).
