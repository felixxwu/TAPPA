# Per-car tuning

**Source:** the tuning step at the end of `fitting::field` (`crates/game/src/fitting.rs`,
helper `tune_axis`); the brake-bias split in `engine_sim::drivetrain::Drivetrain`
(`crates/engine_sim/src/drivetrain.rs`, the foot-brake split in its step); the per-car
`tuning` object on each owned car in the profile ([save-persistence.md](save-persistence.md)).

**Tests:** none.

Tuning is a free, reversible per-car handling nudge, stored as a `tuning` object on each
owned car record and applied when the car is fitted. It is never written back to the
authored config.

**No screen sets it.** There is no tune page and no code that writes it, so every car's `tuning` stays `{}` and the step below is a no-op in play. A car record that
carries values (an old save, a hand-edited profile) still has them applied.

## The axes

`tuning = { grip_balance, brake_bias, aero_balance, engine_detune }`. The first three are
handling sliders in `[-1, +1]` (clamped by `tune_axis`), default `0` = neutral.
`engine_detune` is a direct `[0, 1]` torque scale, default `1` (full power).

| Axis | Range | Maps to |
|------|-------|---------|
| `grip_balance` | −1 understeer ↔ +1 oversteer | `wheel_friction_slip_front × (1 + t·tuning_grip_authority)`, `_rear × (1 − t·tuning_grip_authority)` |
| `brake_bias` | −1 rearward ↔ +1 forward | `brake_bias_front + t·tuning_brake_authority` |
| `aero_balance` | −1 front ↔ +1 rear | `downforce_front × (1 − t·tuning_aero_authority)`, `downforce_rear × (1 + t·tuning_aero_authority)` |
| `engine_detune` | 0–1 | `peak_torque × detune` |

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

`brake_bias_front` is the front axle's share (0.45 = 45% of braking at the front, 55% at the rear) of foot-brake torque. In the drivetrain step the
foot brake is `total = brake × brake_torque × 2`, split `front = total × brake_bias_front`,
`rear = total × (1 − brake_bias_front)` plus the handbrake's `handbrake_torque`. The `× 2`
makes `brake_bias_front = 0.5` an even split of `brake_torque` per axle.

## Config knobs

`config/game.toml`: `brake_bias_front` (fallback front share for a car without one),
`tuning_grip_authority`, `tuning_brake_authority`, `tuning_aero_authority`.
