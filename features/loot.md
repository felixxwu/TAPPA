# Parts on a car, and stunt money

**Source:** `crates/game/src/fitting.rs` (a car's record → its config, pushed into the running
car), `config/catalogue/parts.json` (the systems, parts and drivetrain kits),
`crates/game/src/world_systems/run/garage.rs` (bought and fitted parts per car),
`crates/game/src/world_systems/stunts.rs` (`Stunts`).

**Tests:** `crates/game/tests/fitting.rs`, `crates/game/tests/run.rs` (garage, upgrades and part
levels), `crates/game/tests/stunts.rs`, `crates/physics/tests/trees.rs` (`Trees::standing_near`).

Money is earned on rally runs and by stunts, and only buys car parts. How runs, the garage and the
upgrades use parts is in [rally-runs.md](rally-runs.md); this page is the part maths.

## The catalogue

`parts.json` holds:

- **`boosts`**: one row per upgrade. A row with a `system` (engine `power`, tyres `grip`, brakes,
  `chassis` (`hp`), weight, downforce, gearbox, streamline (`drag`), nitrous) is a stock system every
  car has, levelled by the upgrade cards speeding tickets buy (`fitting::systems`). A row without one is a bought part (turbo,
  supercharger, aero kit; lightweight panels is no longer sold) with a `mass_kg`, and the config fields it
  changes: `levelled` (grows with the part's level by `run_part_level_step`), `set` (set once,
  when the part switches a feature on through `enable`) and `mult`. Its `follows` names the system
  it levels with. `max` caps a system's level.
- **`kits`**: one drivetrain conversion per drive mode with its `mass_kg`; part id
  `drivetrain:<mode>` (`fitting::kit_mode`, `AWD_KIT`). A car is never
  sold a kit for its own layout (`fitting::shop_parts`).

All kits are one part type (`fitting::part_type`), so a car holds at most one, and fitting another
replaces it (`fitting::with_part`, `Game::toggle_part`).

## Fielding a car (`fitting::field`)

A car's record is `{model_id, parts: [{id, level}], tuning}` (`fitting::record`;
the run builds it from the garage's fitted parts at level 1, `Game::run_record`). `field` turns it
into a `Fielded` config:

1. `Catalogue::apply_car` for the model, then an engine swap if a `swap:<car>` part names another car's
   engine (mass and weight balance through `world_systems/loot.rs` `recompute_mass` /
   `recompute_weight_front`, see [engine-swap.md](engine-swap.md)).
2. Each part in turn (`apply_part`): systems scale their fields by their `step` key per level; parts
   apply `levelled` / `set` / `mult`. A part's level is its system's level when it `follows` one.
   Each part adds its `mass_kg`; a kit adds the difference from the stock layout's kit mass.
3. Engine levels add a fixed share of level-1 power: as forced-induction boost grows with them,
   base torque is taken back down to match, never below stock. The supercharger's engine drag
   shrinks for engines under `run_boost_supercharger_torque_ref`.
4. Tuning axes (`grip_balance`, `brake_bias`, `aero_balance`, `engine_detune`), the drive mode, then
   the final drive (`gear_for_top_speed`, see [rally-runs.md](rally-runs.md)). An `hp` system above
   level 1 makes the car `invulnerable`.

`fitting::apply` pushes the result into the running car (`push`: drivetrain, engine, tuning,
damage config, mass, max HP). `fitting::change_line` writes the before/after line an upgrade or
part shows. `drawn_car` / `model_key` pick the `+aero` model when the aero kit or downforce is on.

## Stunt money

**Source:** `Stunts::step`, fed by `Game::tick_stunts` (`world_systems/mod.rs`) at the end of each
car tick; trees come from `physics` `Trees::standing_near`. Tuning: `stunt_*` in `config/game.toml`.

- **Drift, Speed, Jump** are streaks (slip angle with three wheels down; holding a speed; all four
  wheels off the ground after the car has once been down). Each pays seconds × rate once it has been
  off for `stunt_grace_s`, if it lasted long enough.
- **Reverse entry:** the biggest rate. A streak travelling tail first (slip 90° to
  `stunt_reverse_max_angle_deg`, so straight reversing doesn't count), paid only if the car ends it
  nose first and still at drift speed.
- **360:** a full turn of the car against its direction of travel, on the ground or level in the air, pays
  `stunt_spin_money`, and twice that for a 720. Measuring against the direction of travel keeps an ordinary long
  bend from counting. It pays once the turning stops, starts again if the car turns back, and needs
  `stunt_drift_min_speed_mps`. Past halfway round it drops the drift and reverse entry under way, so one spin never
  pays twice; a jump still pays. A car that tips past about 60° starts over (`Reading::tipped`).
- **Near miss:** a standing tree that came within `stunt_near_miss_radius_m` of the car's side
  (`Game::half_width`, the car taken as a circle) pays once it is behind, more the closer it came,
  if the car was above `stunt_near_miss_min_speed_mps` when it got near.
- **Bowling:** each spectator the car knocks down (`Spectators::tick`, added to
  `systems.knocked` in `tick.rs` `step_spectators`) is worth `stunt_bowling_money`; a run of hits
  pays as one once `stunt_grace_s` passes without another.
- Impact damage spoils everything but a jump and bowling (`Stunts::hit`; every landing is a hit, so a 360 made in the
  air survives one within `LANDING_S` of touching down);
  felling a tree spoils the near misses (`spoil_near`); being placed (reset, teleport, respawn, car
  swap: `suppress_impact_frames`) clears everything (`reset`). A wrecked car and free roam earn
  nothing.
- The end of a stage ends whatever is under way (`Stunts::settle`, `Game::settle_stunts`), so a drift, jump or
  top-speed run across the finish line counts in that stage's pay, also when a lobby's wait ends the stage.
  Every such ending goes through `Run::end_driving`, which asks for that final sum; quitting (`Run::halt`) or
  restarting drops what is under way, and a wreck pays nothing for it. Nothing scores after it until the next stage.
- Pay goes straight into `profile.money` with a beep (`stunt_sfx_*`) and "Drift +£n" above the
  minimap (`hud/live.rs` → `chrome::paint_stunt`). `Stunts::earned` lets a run count the stunt
  money made on a stage (`systems.attempt.stunt_base`), and `Stunts::ended` feeds the Stats page.
