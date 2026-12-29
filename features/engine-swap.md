# Engine Swap & Detune

**Source:** `crates/game/src/world_systems/run/garage.rs` (`engine_choices`, `bought_engine`, `fit_engine`,
`part_price`, `split_one_off_swaps`), `crates/game/src/world_systems/run/game.rs` (`Screen::Engines`,
`engines_page`, `engines_key`, `buy_confirm`), `crates/game/src/world_systems/run/game/roam.rs` (free roam's engine
rows: `roam_engines`, the `engine:` keys in `roam_key`), `crates/game/src/fitting.rs` (`SWAP`, `swap_part`,
`swap_donor`, `field`), `crates/game/src/world_systems/loot.rs` (`recompute_mass`, `recompute_weight_front`) and
`crates/config/src/car.rs` (`Catalogue::apply_engine`).

**Tests:** `crates/game/tests/fitting.rs` (the `swap_game` tests, on synthetic cars and engines),
`crates/game/tests/pages.rs` (`the_engine_list_opens_on_the_fitted_engine_and_moves_with_the_pad`),
`crates/game/tests/world_systems.rs` (`engine_swap_conserves_mass_and_balance`),
`crates/game/tests/run.rs` (`free_roam_upgrades_swap_in_another_cars_engine_and_take_it_back_out`).

**In the Garage, each engine is bought on its own.** The "Engine swap" row (the `swap` row in
`config/catalogue/parts.json`) costs nothing itself: it opens **the engine list** (`Screen::Engines`), a flat
list like the parts one. A row's title is the engine's name, with "From the <car>" under it and the PI the car
would have. The first row is the car's own engine, which takes the swap out and frees the slot. Then there is
one row per other engine in the catalogue (cars sharing an engine share a row): first those from cars the
player owns, then the rest, greyed and marked **Locked**; each group is ordered by the donor's stock PI.

- **Price:** `run_swap_price` × the money scale of the **donor's** stock PI ([rally-runs.md](rally-runs.md)),
  whatever car it goes into.
- **Buying** asks first, then fits the engine if a slot is free. It is paid once per car and engine;
  **switching back to a bought engine is free**. The donor keeps its engine.
- **Slots:** a fitted engine takes one of the car's part slots. With none free, a bought one reads "Owned,
  no free slot". Changing from one swap to another needs no spare slot.
- **Old saves** had one purchase, `swap`, that fitted any engine. On load it becomes the engine that was
  fitted, or, with none fitted, is refunded at the car's own money scale (`split_one_off_swaps`).

`viewer --ui-shot=engines` and `engines_buy` draw the list and its confirm.

**In free roam, the car can run any other catalogue car's engine**, owned or not. The Upgrades page
(Pause → Upgrades, `Screen::RoamParts`) lists, after the parts, one row per distinct engine other than the
driven car's own. Picking a row fits that engine; picking it again, or "Take all off", puts the car's own
back. Changing car starts the new car with its own engine.

The fitted engine is an entry in the record's `parts` with the id **`swap:<donor car id>`**
(`fitting::swap_part`), so runs, saved runs and PI carry it like any part. An unknown donor means the car's
own engine. The garage's bought list holds the same ids.

**Balance:** `cargo test --release -p game --test run_level measure_engine_swaps -- --ignored --nocapture`
prints the PI of every car with every engine, beside its other parts.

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
2. **The engine swap**, when a `swap:` part names a car whose engine differs from the stock one:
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
sound follows on its own: `EngineMix` (`crates/app/src/link.rs`) sends the
audio thread a new voice whenever the fitted config's synth settings change
([engine-audio.md](engine-audio.md)). Other players hear the swapped engine too: each `Pose` names the
donor car in `engine_from`.

**The live body takes the new weight balance.** `fitting::field` rebuilds the setup's body and wheels
from the swapped `weight_front` (`Catalogue::refit_mass_layout`), and `push` respawns the body in place
(`Game::swap_car`) when that differs from what the live body was built with (`Game::body_layout`), so
the centre of mass and the front/rear spring split move with the engine.
