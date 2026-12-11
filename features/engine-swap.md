# Engine Swap & Detune

**Sources:** `crates/game/src/world_systems/run/game/roam.rs` (the free-roam Upgrades page's engine rows:
`roam_engines`, the `engine:` keys in `roam_key`), `crates/game/src/fitting.rs` (`field`, which fits the
swapped engine), `crates/game/src/world_systems/loot.rs` (`recompute_mass`, `recompute_weight_front`) and
`crates/config/src/car.rs` (`Catalogue::apply_engine`).

**Tests:** `crates/game/tests/world_systems.rs` (`engine_swap_conserves_mass_and_balance`),
`crates/game/tests/run.rs` (`free_roam_upgrades_swap_in_another_cars_engine_and_take_it_back_out`).

**In free roam, the car can run any other catalogue car's engine.** The free-roam Upgrades page
(Pause → Upgrades, `Screen::RoamParts`) lists, after the parts, one row per distinct engine in the car
catalogue other than the driven car's own ("<engine name> engine", "From the <car>, <torque> Nm").
Picking a row fits that engine; picking it again, or "Take all off", puts the car's own engine back.
Changing car (Pause → Change car) starts the new car with its own engine. Engines are not sold or won
anywhere else.

The choice is stored on the driven car's record (`Profile::owned`) as **`engine_from`**: the id of the
car whose engine is fitted (absent or null means its own).

**Engine detune** is a per-car value (0–1) in the record's `tuning` bag (`tuning.engine_detune`,
default 1) that scales the fitted engine's torque. No screen sets it; `fitting::field` only reads it
(see [tuning.md](tuning.md)).

## Data

- Engine entries in `config/catalogue/engines.json` carry a **`mass`** (kg) alongside `layout`,
  `peak_torque`, `redline_rpm`, `gear_ratios`, `final_drive`, `shift_time` and the voice numbers.
- Car entries in `config/catalogue/cars.json` may carry an **`engine_pos`**: the share of the
  ENGINE's weight on the front axle (high for front-engined, low for rear-engined). Without it the
  engine is assumed to sit at the car's own `weight_front`, so a swap only changes mass.

## Fitting (`fitting::field`)

`field` turns the car record into the fitted config, in this order:

1. The car's catalogue baseline (`Catalogue::apply_car`).
2. **The engine swap**, when `engine_from` names a car whose engine differs from the stock one:
   - `Catalogue::apply_engine` overwrites the engine profile: torque curve, redline, inertia,
     cylinder count and firing angles, voice numbers, and **the gearbox bolted to that engine**
     (`gear_ratios`, `shift_time`; see [engine-and-transmission.md](engine-and-transmission.md)).
     Turbo and supercharger settings come from the new engine (off unless it has them), and
     nitrous is cleared.
   - `mass` and `weight_front` are recomputed from the two engines' `mass` and the car's `engine_pos`:

     ```
     M'  = M - m0 + m1
     WF' = (WF·M - m0·EF + m1·EF) / M'
     ```

     When `EF == WF` the balance is unchanged. `recompute_weight_front` returns `WF` untouched if
     `M'` would not be positive.
3. Installed parts (kits, boosts), whose mass and multipliers then act on the swapped engine.
4. Tuning: grip/brake/aero balance and `engine_detune` (`peak_torque *= detune`, clamped to 0–1),
   so detune scales whatever torque the swapped engine and parts produced.
5. `final_drive` is re-derived for the car's top speed (`gear_for_top_speed`).

`fitting::apply` then pushes the result onto the live car (`push`): a new `Engine` from the config
(keeping the current revs and a valid gear), the drivetrain config, mass and damage. The engine
sound follows on its own: `EngineAudio::new_voice` (`crates/game/src/audio/engine_feed.rs`) sends the
audio thread a new voice whenever the fitted config's synth settings change
([engine-audio.md](engine-audio.md)).

**The live body takes the new weight balance.** `fitting::field` rebuilds the setup's body and wheels
from the swapped `weight_front` (`Catalogue::refit_mass_layout`), and `push` respawns the body in place
(`Game::swap_car`) when that differs from what the live body was built with (`Game::body_layout`), so
the centre of mass and the front/rear spring split move with the engine.
