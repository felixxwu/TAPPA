# Per-car tuning

**Source:** the tuning step at the end of `fitting::field` (`crates/game/src/fitting.rs`,
helper `tune_axis`); the brake-bias split in `engine_sim::drivetrain::Drivetrain`
(`crates/engine_sim/src/drivetrain.rs`, the foot-brake split in its step); the per-car
`tuning` object on each owned car in the profile ([save-persistence.md](save-persistence.md)).

**UI:** `crates/game/src/pages/tune.rs` (the page), opened by the "Tune car" row of the pause menu (in free roam, of its Car submenu) (`View::Tune` in `crates/game/src/pages/menus.rs`); the slider effect `Effect::Tune` is applied in `crates/app/src/shell/effects.rs` through `fitting::set_tuning`.

**Tests:** `crates/game/tests/pages.rs` (tune page keyboard nav), `crates/game/tests/fitting.rs` (`set_tuning`, `tuning_mid_stage_does_not_mend_the_car`, `a_saved_tuning_past_the_end_of_its_slider_drives_like_the_end_of_the_slider`), `crates/game/tests/run.rs` (`a_cars_tuning_is_kept_through_runs_free_roam_and_other_cars`), `crates/game/tests/run_level.rs` (`a_run_starts_with_the_tuning_its_car_was_given_before`).

Tuning is a free, reversible per-car handling nudge, stored as a `tuning` object on each
owned car record and applied when the car is fitted. It is never written back to the
authored config.

**The pause menu sets it.** "Tune car" (under Car in free roam) opens a page with sliders for handling, brake
balance and aero grip (and torque split on an all-wheel drive car with the Gearbox upgrade) and a "Reset to car default" row. Each move calls `fitting::set_tuning`,
which writes the value onto the driven car's record (`profile.owned`) and into the `car_tuning`
setting, one entry per car, and re-fits the live car through `fitting::apply`. The page is open mid-stage too, so
`set_tuning` puts the car's damage and engine state back after the re-fit: a slider never mends
the car. Getting into a car (`fitting::drive`: a run, a continued run, free
roam, back to the menus) gives it its kept tuning, so it lasts until the player changes it. The
performance index and the garage's comparisons leave tuning out. Keyboard and pad step the sliders
with left/right. `engine_detune` has no slider (removed on purpose); a record that carries it
(old save) still has it applied, but `car_tuning` keeps only the sliders' values. A save from before
`car_tuning` has its cars' tuning copied there when it loads (`fitting::keep_tuning_of_old_records`).

## Per-car defaults

Each car in `config/catalogue/cars.json` has a `tuning` object (`grip_balance`, `brake_bias`, `aero_balance`, within the slider's reach, 0 = neutral) giving where its sliders start. `fitting::tune_axis` uses the car's saved value if the record has one and the car's default otherwise; `fitting::tuning_default_of` is what "Reset to car default" returns to. Today every car is neutral except the Focus (`focus`, +0.05 grip balance, a little towards oversteer) and the MX-5 (`mx5`) and Charger (`charger`), both -0.05, a little towards understeer. A saved value (including one set back to the default) always wins.

## The axes

`tuning = { grip_balance, brake_bias, aero_balance, torque_split, engine_detune }`. The first four are
sliders, default `0` = neutral. `fitting::TUNE_AXES` says how far each one reaches, and both the Tune page and the car use it, so a saved value past the end of its slider (saves from when every slider reached ±100%) drives like the end the slider shows: handling ±20% in 1% steps, brake and aero ±100% in 5% steps, torque split ±30% in 1% steps.
`engine_detune` is a direct `[0, 1]` torque scale, default `1` (full power).

| Axis | Range | Maps to |
|------|-------|---------|
| `grip_balance` | −0.2 understeer ↔ +0.2 oversteer | `wheel_friction_slip_front × (1 + t·tuning_grip_authority)`, `_rear × (1 − t·tuning_grip_authority)` |
| `brake_bias` | −1 rearward ↔ +1 forward | `brake_bias_front + t·tuning_brake_authority` (clamped 0..1) |
| `aero_balance` | −1 front ↔ +1 rear | `downforce_front × (1 − t·tuning_aero_authority)`, `downforce_rear × (1 + t·tuning_aero_authority)` |
| `torque_split` | −0.3 rear ↔ +0.3 front (all-wheel drive only) | `diff_center_split_front + t` (clamped 0..1; the base 0.4 = 60% rear, for stock and upgraded AWD alike), only with the Gearbox upgrade (`fitting::gearbox_upgraded`); `tune::Split` decides the row: hidden on non-AWD cars, a "unlock it with the Gearbox upgrade" hint on AWD cars without it, otherwise the slider reading "n% front" |
| `engine_detune` | 0–1 | `peak_torque × detune` |

On a car that makes no downforce (`fitting::makes_downforce`: no aero kit, no Downforce upgrade) the aero slider
is replaced by a greyed hint saying what it needs (`tune::AERO_LOCKED_HINT`), and the saved value is kept. Test:
`a_car_without_downforce_gets_a_hint_instead_of_the_aero_slider_and_the_focus_skips_it`.

Grip and aero are symmetric scalings, so a slider can never zero or invert a value at
authorities below 1. `grip_balance` trims each axle's μ (the force a tyre makes), not
where its slip peak sits, so with grip-servo steering ([car-physics.md](car-physics.md),
Steering) it changes how much force the car gets for a turn, not how far it can turn.

## Where it runs

`fitting::field` builds the fitted config from scratch every time: the catalogue car
(`Catalogue::apply_car`), an engine swap, the run's parts and boosts, then tuning, then the
drive mode and `gear_for_top_speed`. Because each fitting starts from the game's base
config, nothing compounds between fittings. `fitting::apply` pushes the result into the
live car (`push`).

Each car authors its own `brake_bias_front` in `config/catalogue/cars.json`; `apply_car` copies
it onto the config, falling back to the `game.toml` default. The tuning shifts it about
that baseline.

## The brake-bias split

`brake_bias_front` is the front axle's share (0.6 = 60% of braking at the front, 40% at the rear) of foot-brake torque. In the drivetrain step the
foot brake is `total = brake × brake_torque × 2`, split `front = total × brake_bias_front`,
`rear = total × (1 − brake_bias_front)` plus the handbrake's `handbrake_torque`. The `× 2`
makes `brake_bias_front = 0.5` an even split of `brake_torque` per axle. Each axle's share is halved between
its wheels, so the bias moves braking between the axles and never changes how much there is.

## Config knobs

`config/game.toml`: `brake_bias_front` (fallback front share for a car without one),
`tuning_grip_authority`, `tuning_brake_authority`, `tuning_aero_authority`.
