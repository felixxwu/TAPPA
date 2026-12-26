# Nitrous

A held-button torque boost with a tank. A small part: it makes hard stretches easier rather than
reshaping the car.

**Source:** `crates/engine_sim/src/engine.rs` (`Engine::step_nitrous`, `nitrous_fraction`, `reset`),
`crates/engine_sim/src/config.rs` (`EngineConfig::has_nitrous`), `crates/game/src/fitting.rs`
(`apply_part`, system `nitrous`), `crates/physics/src/car.rs` (`Car::physics_process` reads the button).

**Tests:** `crates/engine_sim/src/engine.rs` (`nitrous_drains_only_while_combusting_and_refills_on_reset`,
`unlimited_nitrous_never_drains`), `crates/physics/src/car.rs` (`nitrous_heat_tests`),
`crates/game/tests/run.rs` (`free_roam_mends_the_car_steadily_and_its_nitrous_never_runs_out`,
`firing_nitrous_heats_the_engine`, `unlimited_nitrous_fires_on_its_own_while_the_throttle_is_on`, `unlimited_nitrous_does_not_fire_while_reversing_on_the_brake`),
`crates/game/tests/fitting.rs` (`nitrous_turns_heatless_at_the_second_pick_and_unlimited_at_the_max`, `a_nitrous_change_keeps_every_piece_on_the_narrowest_roomy_card`, `an_engine_pick_says_which_of_its_power_figures_is_the_unlimited_nitrous`), `crates/game/tests/touch.rs`
(`nitrous_counts_as_gas_when_there_is_a_gas_button`, `nitrous_sits_beside_the_gas_button_on_its_row_at_its_height`),
`crates/game/tests/hud.rs` (`dial_scale_and_gauges`), `crates/game/tests/audio.rs` (the trigger cue),
`crates/synth/src/lib.rs` (`silent_nitrous_stays_silent_until_delivering`).

## How a car gets it

Nitrous is a draft card in a run: the `nitrous` row in `config/catalogue/parts.json` (system
`nitrous`, `max` 4, so three picks; [rally-runs.md](rally-runs.md)). In free roam it is a row on the
Upgrades page. `fitting::apply_part` writes two config fields from the second level up:

| Field | Meaning |
|---|---|
| `nitrous_boost_gain` | extra torque share while firing: delivered torque × `(1 + gain)`. Set to `run_nitrous_gain` (does not grow with level). |
| `nitrous_tank_seconds` | seconds a full tank fires. Each pick adds `run_nitrous_level_tank_s`. |
| `nitrous_heatless` | from the second pick (level 3 of 4) on: nitrous adds no engine heat. |
| `nitrous_unlimited` | at the max pick (level 4 of 4): the tank never drains and nitrous fires whenever the accelerator is on. |

Pick table: level 2 adds power and a tank; level 3 adds `nitrous_heatless`; level 4 adds
`nitrous_unlimited` (the NOS button is hidden, since nitrous is automatic).

Both are 0 in `config/game.toml` (no stock car has nitrous), and `Catalogue::apply_engine` zeroes
them, so only the upgrade writes them. `EngineConfig::has_nitrous()` is true only when **both** are
positive; it is the one "is nitrous fitted" test, used by the sim, the dial and the touch layout.

The first pick's card reads "+N hp for N s"; later picks only lengthen the tank, so theirs read
"+N s tank". A pick that turns heatless on adds ", no engine heat"; the max pick reads
"Unlimited, auto, no heat" (`fitting::change_line`), "auto" saying nitrous fires on its own. The
max wording is kept short so it fits the narrowest roomy card (about 182 px of text, `ready::layout`;
"Unlimited, auto, no engine heat" is 204 px and does not fit): `fit_change` drops whole pieces from
the end. An engine pick or swap raises the burst too: its card reads "+34 hp, +21 hp for 60 s", or
"+34 hp, +21 hp on nitrous" once the nitrous is unlimited. The comparison figure reads "+N hp" with the same suffixes, ", unlimited, auto" at the
max (`compare.rs`, `nitrous_figure`). It is green or red by the power times the share of a stage the
tank lasts (`nitrous_share`), since the power alone is the same at every level.

Unlike forced induction it is not part of the car's torque curve. It does show in a car's comparison
lines (`crates/game/src/world_systems/run/compare.rs`, "+N hp"), and the stage target-time sim counts
the tank as extra torque spread over `run_sim_nitrous_full_s` of a stage (`sim_fielded` in
`crates/game/src/world_systems/run/game.rs`).

## Tank refills

- A fresh `Engine` (`Engine::new`, every `fitting::apply`) and `Engine::reset` fill the tank.
  `Car::reset_to` calls `reset`, so every placement of the car (stage start, teleport) refills it.
- **Reset to road does not refill it.** `Game::reset_to_road` and
  `Game::run_reset_to_checkpoint` save `nitrous_charge` before the reset and put it back after.
- In free roam `Game::roam_tick` keeps the tank full every tick.

## The sim (`Engine`)

| Member | Meaning |
|---|---|
| `nitrous_charge` | seconds left in the tank |
| `nitrous_active` | the button is held this tick (set by `Car::physics_process` while the driver input is live) |
| `nitrous_delivering` | nitrous fired on the last substep |
| `nitrous_event` | delivery started (the trigger crack); stays set until the audio frame reads it |
| `nitrous_emptied` | the tank ran dry (the cutoff cue); stays set until the audio frame reads it |
| `nitrous_fraction()` | `charge / tank_seconds`, clamped; 0 when not fitted |

The three event and delivery flags are cleared while the engine is `killed` (`Engine::step_killed`), so a dead engine reports no nitrous.

`step_nitrous(h, combusting)` runs once per substep: it delivers only when the button is held **and**
the engine is combusting (throttle open, not mid-shift, no fuel cut) **and** there is charge, so the
tank can't be emptied off-throttle. A delivering substep drains `h` seconds and multiplies crank torque
by `(1 + nitrous_boost_gain)`, on top of the turbo and supercharger factors. While firing, the engine
also heats by `engine_heat_nitrous_c_per_s` (`Car::after_step`, [damage.md](damage.md)), unless
`nitrous_heatless`. With `nitrous_unlimited` the drain is skipped and the tank never empties; the
car sets `nitrous_active` whenever the accelerator (`CarInput::ACCELERATE`) is on (`Car::physics_process`), so no button is needed. The brake/reverse pedal does not count: in automatic it drives reverse, so only the accelerator fires it.

## Input

- **Keyboard: Shift**, **controller: X / Square (button 2)**: the `nitrous` action in
  `crates/game/src/input/table.rs`. Key numbers there are Godot keycodes, which the saved bindings
  use; both Shift keys map to the same code (`crates/game/src/input/bindings.rs`). The action is
  `nitrous`; gear changes are `shift_up` / `shift_down`. See [controls.md](controls.md).
- **The button is also the throttle.** With nitrous fitted, holding it on keys, pad or wheel gives full
  throttle, as on touch (`TickInput::with_nitrous_throttle` in `crates/game/src/tick.rs`, applied by both
  `drive_input`s, `play/controls.rs` and `seats.rs`). It is applied before the input is recorded, so old replays are unchanged.
- **Touch: a "NOS" button** (`crates/game/src/touch.rs`, `Region::Nitrous`), only while nitrous is
  fitted and not unlimited (`crates/app/src/shell/hud_paint.rs`). `compute_layout` puts it left of the gas pedal (or the brake in auto-gas schemes), drops it
  when narrower than `MIN_NITROUS_W`, and `Layout::region_at` hit-tests it first so it wins over the
  simple scheme's steering halves. Holding it also holds the gas where there is a gas button.
  `Controls::configure` rebuilds the layout when fitment changes. See [mobile-controls.md](mobile-controls.md).

## The dial

`NITROUS_PIPS` (10) violet pips ring the gear digit on the HUD dial (`crates/game/src/hud/dial.rs`,
`Dial::nitrous`, `pips_lit`), one per tenth of the tank, drawn larger while delivering and hidden when
not fitted. `Shell` fills `Dial::nitrous` and `nitrous_on` each frame (`crates/app/src/shell/hud_paint.rs`).
`NITROUS_HUE` (0.70) differs from `BOOST_HUE` (0.58) in `crates/game/src/hud/hud.rs` so a turbo car
with nitrous shows two readable gauges. See [hud.md](hud.md).

## Camera and exhaust

While nitrous delivers, the chase camera (`crates/game/src/camera/chase.rs`) adds a fixed
`chase_fov_nitrous_boost` degrees of field of view and `shake_nitrous_gain` of shake. Both read
`nitrous_delivering`, not the button, so the view only reacts when torque is really made. See
[camera.md](camera.md). The exhaust flames stay lit and burn blue while it fires (`crates/render/src/emitters.rs`,
`CarIn::nitrous`).

## Audio

A synth layer in `crates/synth/src/lib.rs` (`NITROUS_*` constants), all hiss and no tone, so it stays
distinct from a turbo whistle and a supercharger whine on the same car, and with no loudness layer,
since the faster-climbing revs already sound faster:

1. **Trigger crack** when delivery starts (`Cue::NitrousTrigger`).
2. **Sustain hiss** while delivering, low-passed noise ramped in by `NITROUS_HISS_ATTACK_RATE`.
3. **Cutoff** on release and on an empty tank (`Cue::NitrousEmpty`): the low-pass slides from
   `NITROUS_HISS_LP_HZ` down to `NITROUS_TAIL_LP_HZ`, a falling hiss rather than a fade.

`local_frame` (`crates/game/src/audio/engine_feed.rs`) bridges the sim to the audio
thread: `nitrous_on` is `nitrous_delivering`, never "fitted", and reading `nitrous_event` and
`nitrous_emptied` clears them, so each cue plays once. The layer's level is `engine_nitrous_hiss_gain` in `config/game.toml`; judge
it against the engine alone, since the turbo and supercharger layers it sits beside may be silent.
