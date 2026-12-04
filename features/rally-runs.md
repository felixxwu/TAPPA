# Rally runs

**Source:** `crates/game/src/world_systems/run/` (`mod.rs` the pure run state machine, `stage.rs` the route builder, `rng.rs`, `game.rs` the glue to the car, world and profile), `crates/game/src/pages/run.rs` (the card page), `crates/game/src/pages/menus.rs` (`View::Run`, `Effect::RunKey`, `Effect::QuitRun`), `crates/app/src/shell.rs` (`run_step`, `start_car_orbit`), `crates/game/src/hud/live.rs` (delta readout).
**Tests:** `crates/game/src/world_systems/run/{mod,stage}.rs` (unit tests), `crates/game/tests/run.rs`, `crates/game/tests/pages.rs` (`menus::run_screens_…`, `the_run_pause_menu_quits_the_run`).
**Plan:** `todo/2026-12-04-rally-run-mode.md` (decisions and later phases).

The game is menu-only: Roguelike Rally's loop on Hafren. A run is a chain of timed stages (`run_stages`, 8). There is no free roam.

## Loop
1. **Main screen** (`Screen::Main`): New run, Car shop, Stats, Settings. It sits over an orbiting camera round the car, parked at a random rally start line (`run_scenic`).
2. **Pick a car** (`Screen::Cars`): any owned car; its `class` (1..4 in `config/catalogue/cars.json`, with a `price`) is the run's class. A class opens by owning a car in it; higher classes pay more (`run_class_pay`).
3. **Stage** (`Run`, `Phase::Countdown` → `Driving`): `Game::run_start` fields a **stock car** (`fitting::switch_to`, parts emptied) and `run_build_stage` puts it on the line. During the countdown `run_held` feeds the car idle input. The HUD shows only a live **delta** against the target pace at your point on the route (green ahead, red behind) plus the existing minimap with the distance left, and the gauge dial. A knocked spectator adds `run_spectator_penalty_s` (`WorldSystems::run_knocked`, counted in `node_spectators`).
4. **Cleared** (`Screen::Cleared`): pay is `run_stage_pay_base × run_stage_pay_growth^k × class multiplier`, plus `run_fast_bonus_per_s` per second under the target, plus stunt money earned on the stage. Added to `profile.money` once.
5. **Draft** (`Screen::Draft`): Repair (restores `repair_frac(k)` of max HP, falling over the run) plus `run_cards` random cards from the pool (`Game::run_pool`): catalogue boosts and drivetrain kits, never tyres; a kit or ABS already fitted isn't offered again. A card is a normal part item in `profile.owned["parts"]` put on through `fitting::got_part`, so every effect goes through `fitting::field`; taking a boost again raises its `level` (scaled by `boost_level_magnitude_step`). Cards last for the run: ending it re-fields the garage car (`run_restore_car`).
6. The next stage is built and the car teleported to it. After the last stage: **Victory** (bonus `run_victory_bonus × class multiplier`).
7. **Over** (too slow at the finish, wrecked, or Quit run from the pause menu): the run is lost; money earned stays. Result screen → main menu, car mended and parked at a new scenic start.

`Stats` (runs, wins, stages cleared, best run, earned) live in the profile setting `run_stats`.

## Stage routes (`stage.rs`)
`stage::build(graph, start, heading, target_m, clear_m, tail_m, rng)`: a random depth-first walk over the road graph (`deliveries::graph`: samples joined along a chain and across junctions) from a rally start/finish point. At each junction the branches are tried in random order; a step is refused if it comes within `clear_m` of any route sample more than `tail_m` behind (a spatial grid), so the route never crosses or touches itself; dead ends back up. It stops mid-road at exactly `target_m` (`run_stage_first_m` + `run_stage_step_m` per stage). `Stage.exits` lists the junction roads the route doesn't take (each gets a tape, below). `stage::progress` follows the car along the line within `run_progress_window` samples, never backwards. Hafren: 45,560 road samples 2 m apart. `cargo run --release -p bake --example stage_check` builds the road graph from the save (no visibility bake) and runs the builder: 27-39 of 40 starts give a stage for every length from 2 to 5.5 km, exact to 3 m, each in under 50 ms, with 10-25 untaken exits per stage. A neighbour of a junction node on another chain sits within 2 m, so `reach` follows it out to `MIN_EXIT_M` to find the road's direction.

## Junction tape
`stage::tapes(exits, run_tape_offset_m, run_tape_half_m, run_tape_crowd_behind_m)` puts a tape across each untaken junction road, with a spectator group behind it (`Game::set_tapes` → `Spectators::set_extra`, the same hook the rally crowds use; both are cleared when the run goes back to the main screen). No hitbox, so the car drives through it. The renderer draws all tapes as one draw: `Props::set_tape` (`crates/render/src/props.rs`, `tape_mesh`: 0.3 m red and white stripes, flat vertex-colour quads, no texture) fed each frame from `run::game::tape_points` by `play.rs`; P overlay entry "junction tape". No LOD levels: a stage has about four tapes of about 100 triangles in one draw, so a coarser level would save nothing a draw call doesn't already cost. Capacity `TAPE_VERTS` (8192); more are dropped, never overflow.

## Target time
Placeholder: `Params::target_s` = length ÷ `run_target_speed_mps` × `run_target_slack` × `run_target_tighten^k`. Later: an AI-driver simulation per class reference car (plan phase 7). `Run::delta_s` is `time − target × (route done)` so it moves smoothly.

## Menus
Run screens are one `RunPage` (title, header lines, entries, back key) built by `Game::run_page` and shown by `Menus::open_run`; a press comes back as `Effect::RunKey(key)` and `Game::run_key` moves the run on. `Game::systems.run_rev` bumps on every screen change; `Shell::run_step` polls it, opens the page over an orbit camera of the car (`intro_cam`) and pauses the game, or closes it when a stage is on (`run_page` is `None`). Esc during a stage opens the pause menu (`PauseModel::run`: Resume, Reset to road, Photo Mode, Quit run, Settings). Every screen is a card page, so keyboard, gamepad and touch navigation come with `card_page`; the `run` page is in `pages::registry()` for the navigation check.

## Weather
`run_stage_weather` (a comma list of weather ids, one per stage, the last holding) sets `systems.forced_weather` when a stage is built (`Params::weather_for`); the main screen clears it. Placeholder: dry, then rain, then fog, then night.

## Config
All `run_*` keys sit under "# Rally runs" in `config/game.toml` and are placeholders. Tests never pin them.

## Not yet (plan phases)
Checkpoints (4), more stage variety and coins (5), perks, permanent part levels and AI-simulated targets (6, 7). The old shop, garage, parts, tune and deliveries pages are unreachable but their code is still there (`pages/{store,garage,rest_stop,tuning,deliveries}.rs`, their `Menus` views).
