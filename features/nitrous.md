# Nitrous

A held-button torque boost with no tank: it fires for as long as the button is held, and the heat it
puts into the engine is what limits it.

**Source:** `crates/engine_sim/src/engine.rs` (`Engine::step_nitrous`),
`crates/engine_sim/src/config.rs` (`EngineConfig::has_nitrous`), `crates/game/src/fitting.rs`
(`apply_part`, system `nitrous`), `crates/physics/src/car.rs` (`Car::physics_process` reads the button, `Car::after_step` adds the heat).

**Tests:** `crates/engine_sim/src/engine.rs` (`nitrous_fires_for_as_long_as_it_is_held_and_the_engine_is_burning`,
`a_killed_engine_reports_no_nitrous`), `crates/game/tests/run.rs`
(`nitrous_fires_only_while_held_and_a_higher_level_heats_the_engine_less`,
`the_nitrous_time_on_the_card_is_how_long_it_takes_to_overheat_the_engine`),
`crates/game/tests/fitting.rs` (`each_nitrous_pick_heats_the_engine_less_and_the_card_says_so`,
`a_nitrous_change_keeps_every_piece_on_the_narrowest_roomy_card`,
`an_engine_pick_says_which_of_its_power_figures_is_the_nitrous`), `crates/game/tests/touch.rs`
(`nitrous_counts_as_gas_when_there_is_a_gas_button`, `nitrous_sits_beside_the_gas_button_on_its_row_at_its_height`),
`crates/game/tests/audio.rs` (`a_nitrous_cue_fires_once_when_several_frames_are_drawn_between_ticks`),
`crates/synth/src/lib.rs` (`silent_nitrous_stays_silent_until_delivering`).

## How a car gets it

Speeding tickets buy it in a run: the `nitrous` row in `config/catalogue/parts.json` (system
`nitrous`, `max` 4, so up to three levels, bought in small steps, [rally-runs.md](rally-runs.md)). In free roam it is a row on the
Upgrades page. `fitting::apply_part` writes two config fields from the first step up:

| Field | Meaning |
|---|---|
| `nitrous_boost_gain` | extra torque share while firing: delivered torque × `(1 + gain)`. Rises to `run_nitrous_gain` over the first level, then stays. |
| `nitrous_heat_c_per_s` | extra engine heat while firing, from the list `run_nitrous_heat_c_per_s` (one number per level, each lower than the last, blended between levels). |

So a later level adds no power, only a longer burst before the engine overheats. Both are 0 in
`config/game.toml` (no stock car has nitrous), and `Catalogue::apply_engine` zeroes them, so only the
upgrade writes them. `EngineConfig::has_nitrous()` (the gain is positive) is the one "is nitrous
fitted" test, used by the sim and the touch layout.

The first level's change line reads "+N hp, heats the engine", later ones "Less nitrous heat"
(`fitting::change_line`). An engine upgrade or swap raises the burst too: "+34 hp, +21 hp on nitrous".
`fit_change` drops whole pieces from the end when a card is too narrow.

On a speed trap stage the touch button is hidden and the button no longer adds throttle (`Game::nitrous_allowed`), and trap targets are worked out without nitrous.

Unlike forced induction it is not part of the car's torque curve. The before-and-after table shows it
as "+N hp for N s" (`compare.rs`, `nitrous_figure`), the seconds being how long it can be held from
normal driving temperature before the engine overheats (`nitrous_hold_s` in
`crates/game/src/world_systems/run/game.rs`). The figure is green or red by the power times
`nitrous_share`, the share of the time nitrous can fire without ever overheating, as the power alone is
the same at every level. The stage target-time sim adds the torque times that share (`sim_fielded`).
Both sums come from `nitrous_heat`, which solves `Damage::thermal_step` for an engine at
`run_sim_nitrous_rev_share` of its top revs with full airflow.

## The sim (`Engine`)

| Member | Meaning |
|---|---|
| `nitrous_active` | the button is held this tick (set by `Car::physics_process` while the driver input is live) |
| `nitrous_delivering` | nitrous fired on the last substep |
| `nitrous_event` | delivery started (the trigger crack); stays set until the audio frame reads it |

The event and delivery flags are cleared while the engine is `killed` (`Engine::step_killed`), so a dead engine reports no nitrous.

`step_nitrous(combusting)` runs once per substep: it delivers only when the button is held **and**
the engine is combusting (throttle open, not mid-shift, no fuel cut). A delivering substep multiplies
crank torque by `(1 + nitrous_boost_gain)`, on top of the turbo and supercharger factors. While firing,
`Car::after_step` adds `nitrous_heat_c_per_s` to the engine's temperature. Past the overheat threshold
the usual misfires and health drain start ([damage.md](damage.md)); nothing cuts the nitrous itself.

## Input

- **Keyboard: Shift**, **controller: X / Square (button 2)**: the `nitrous` action in
  `crates/game/src/input/table.rs`. Key numbers there are Godot keycodes, which the saved bindings
  use; both Shift keys map to the same code (`crates/game/src/input/bindings.rs`). The action is
  `nitrous`; gear changes are `shift_up` / `shift_down`. See [controls.md](controls.md).
- **The button is also the throttle.** With nitrous fitted, holding it on keys, pad or wheel gives full
  throttle, as on touch (`TickInput::with_nitrous_throttle` in `crates/game/src/tick.rs`, applied by
  `LocalPlayer::drive_input`). It is applied before the input is recorded, so old replays are unchanged.
- **Touch: a "NOS" button** (`crates/game/src/touch.rs`, `Region::Nitrous`), only while nitrous is
  fitted (`crates/app/src/shell/hud_paint.rs`). `compute_layout` puts it left of the gas pedal (or the brake in auto-gas schemes), drops it
  when narrower than `MIN_NITROUS_W`, and `Layout::region_at` hit-tests it first so it wins over the
  simple scheme's steering halves. Holding it also holds the gas where there is a gas button.
  `Controls::configure` rebuilds the layout when fitment changes. See [mobile-controls.md](mobile-controls.md).

## On screen

Nitrous has no gauge. What it costs shows as the heat it makes: the dial's face glows red and reads
**HOT** ([hud.md](hud.md)).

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
3. **Cutoff** on release: the low-pass slides from
   `NITROUS_HISS_LP_HZ` down to `NITROUS_TAIL_LP_HZ`, a falling hiss rather than a fade.

`local_frame` (`crates/game/src/audio/engine_feed.rs`) bridges the sim to the audio
thread: `nitrous_on` is `nitrous_delivering`, never "fitted", and reading `nitrous_event`
clears it, so the cue plays once. The layer's level is `engine_nitrous_hiss_gain` in `config/game.toml`; judge
it against the engine alone, since the turbo and supercharger layers it sits beside may be silent.
