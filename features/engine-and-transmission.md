# Engine & Transmission

**Source:** `crates/engine_sim/src/engine.rs` (`Engine`, `torque_fraction`, `peak_power_share`), owned by
`engine_sim::drivetrain::Drivetrain` and stepped each physics substep; gear and pedal handling in
`crates/physics/src/car.rs` (`Car::physics_process`); the engine catalogue `config/catalogue/engines.json`,
applied by `config::Catalogue::apply_engine` (`crates/config/src/car.rs`).

**Tests:** the `#[cfg(test)]` module in `crates/engine_sim/src/engine.rs` (limiter bounce, misfires,
shift points, auto box, engine braking, handbrake declutch, lift-off, snapshot round trip).

Models a flywheel + gearbox + clutch: a torque curve over RPM, sequential gears, an automatic box and a
bouncing rev limiter.

## State

| Field | Meaning |
|-------|---------|
| `omega` | flywheel speed (rad/s) |
| `gear` | -1 = reverse, 0 = neutral, 1..N = forward |
| `auto` | automatic gearbox (from `auto_gearbox`) |
| `shift_timer` | seconds of clutch-open throttle cut left in a shift |
| `throttle` | last drive request (0..1), read by the audio synth |
| `limiting` | rev-limiter fuel-cut latch |
| `fuel_cut` | limiter or damage misfire cutting fuel this step |
| `torque_ramp` | 0..1 multiplier on the combustion torque (see below) |
| `killed` | the engine has given up (0 HP): no torque, spins down on friction |
| `rev_limit_scale` | share of the redline this engine may rev to (damage rev cap; 1.0 = healthy) |
| `shift_up_speeds` | upshift ground speed per gear |

## Key functions

- `idle_omega()` / `rpm()`: unit conversions.
- `redline_omega()`: **the** redline every consumer reads: `redline_rpm × rev_limit_scale`, floored at
  `idle_omega() × MIN_REDLINE_IDLE_RATIO`.
- `ratio()`: total engine→axle ratio (gear × final drive), 0 in neutral.
- `in_gear()`: a gear is selected and the clutch pedal isn't pressed. The clutch only engages then, and revving
  otherwise doesn't count as being stuck (`Game::step_road_recovery`).
- `request_shift(direction)`: sequential ±1 shift unless already shifting; starts `shift_timer`.
- `update_auto(throttle, airspeed)`: upshift past the gear's `shift_up_speeds` entry with throttle above
  0.1, downshift below the previous gear's upshift speed × (1 − `shift_hysteresis`). Driven by **ground
  speed**, not revs, so wheelspin doesn't trigger false upshifts.
- `select_reverse`: engages R only below 1 m/s at the wheels. `select_forward`: engages 1st unless the wheels
  roll backwards faster than 1 m/s, so a car left in reverse that already rolls forwards (down a hill, or after
  a reverse spin) drives on instead of braking.
- `reset()`: back to idle and 1st gear, nitrous tank refilled.
- `step(h, throttle, driveline_omega, declutch)`: integrate the flywheel and return the clutch torque
  at the axle. `declutch` (the handbrake) opens the clutch, so the engine revs freely and sends no torque.
- `update_limiter(h)`: cut fuel at `redline_omega()` for `rev_limiter_cut_time` seconds, and for as long as
  the revs stay at or over it (a downhill pushing the car). Timed rather than waiting for a set rpm drop,
  so it stutters in every gear: in top gear the whole car has to slow before the revs fall.
  `limiter_cut_count` counts onsets (exhaust flames read it).
- `update_misfire(h)`: damage misfires, drawn from the engine's seeded `rng` (see
  [damage.md](damage.md), [determinism.md](determinism.md)).
- `compute_shift_speeds()`: upshift speed per gear = speed at `redline_omega()` ×
  `upshift_redline_fraction`; top gear never upshifts.

## Gears and pedals (`Car::physics_process`)

With `auto` on (the default; Settings → Controls → `Gearbox`, see [wheel-input.md](wheel-input.md)), the brake pedal at a
standstill selects reverse and the throttle selects 1st (`select_reverse` / `select_forward`; while the car
still rolls the other way they brake instead), and below 2 m/s with neither pedal the car holds on the
brakes. With `auto` off, `shift_up` / `shift_down` (`crates/game/src/input/table.rs`) call `request_shift`;
the throttle then drives in the selected gear, reverse included, and the brake pedal brakes.

## Damage rev cap

A damaged engine is rev-capped as well as misfiring (see [damage.md](damage.md)): each gear runs out
early and the car is slower everywhere.

- `Car::physics_process` writes `set_rev_limit_scale(Damage::rev_limit_fraction(..))` every tick. The
  setter clamps to 0.05..1.0 and, on a real change, recomputes the shift speeds, so the automatic box
  follows the redline down instead of holding a gear the engine can no longer pull.
- Every consumer reads `redline_omega()`: the limiter, the clutch-engagement gate
  (`input_omega < redline_omega() × 1.05`), the crank clamp (`≤ redline_omega() × 1.02`) and the shift
  speeds.
- `MIN_REDLINE_IDLE_RATIO` (1.5) keeps a usable rev range even at the worst damage.
- The torque **curve** still keys off the uncapped `redline_rpm`; the limiter just stops you earlier.

## Torque curve

`torque_fraction(rpm, peak_rpm, redline_rpm)`:

```
rpm ≤ peak_torque_rpm           : 70% → 100%  (linear in rpm / peak_torque_rpm)
peak_torque_rpm < rpm < redline : 100% → 70%  (linear)
rpm ≥ redline                   : 0%
```

That is the gross output. An always-on friction torque, affine in RPM like a real engine's FMEP, is
subtracted every substep:

```
friction = engine_friction_base + engine_friction_slope × rpm / 1000 (+ turbo / supercharger parasitic drag)
crank    = torque_ramp × throttle × peak_torque × global_torque_scale × torque_fraction(rpm)
           × boost factors × nitrous factor − friction
```

Forced induction and nitrous multiply the combustion term without changing `torque_fraction` or the
published `peak_torque`: see [forced-induction.md](forced-induction.md) and [nitrous.md](nitrous.md).
`global_torque_scale` is a hidden de-rate on every car's drive torque, a balance knob for overall pace
that leaves the published figures alone (1.0 disables it).

**Lifting off with the wheels spinning keeps driving them.** Closing the throttle ends combustion, but the
engine and wheels stay coupled through the clutch: while the wheels turn faster than the road, the tyres
slow them and the flywheel's stored energy feeds through as drive. Once wheel speed matches the road, the
same coupling becomes engine braking. The clutch passes at most what the flywheel holds above idle
(`sustainable` in `step`).

**Torque ramp.** When combustion stops (fuel cut or a shift with the pedal held), `torque_ramp` falls to 0
over `TORQUE_RAMP_TIME` (100 ms) instead of cutting instantly, so `crank` settles to `−friction`, the
engine braking, which is stronger at high RPM. When combustion resumes the ramp snaps straight back to 1:
only the cut is smoothed. A lift-off isn't ramped, since the term is scaled by the pedal too.

### Coasting vs. fuel cut vs. mid-shift

`step` names three distinct conditions, and confusing them is the classic bug here:

| Question | Where | Means |
|---|---|---|
| "has the driver lifted off?" | `Engine::is_lifting_off(throttle)` | throttle position only: coasting, engine braking, lift-off feel |
| "is combustion suppressed?" | `fuel_cut` | rev limiter or damage misfire, usually with the throttle wide open |
| "is the engine making torque?" | the `combusting` local | pedal down, not mid-shift, not fuel-cut |

`!combusting` is not "the driver lifted off": it is also true mid-shift and under a fuel cut. Lift-off
feel must gate on `is_lifting_off`, never on `!combusting`, or it retunes gearchanges and the limiter too.

The friction term has two customers: it is both the coasting engine braking and the only thing that pulls
the revs back down off the limiter. Scaling it changes limiter bounce too, so a lift-off-only
change belongs behind `is_lifting_off`, where it cannot reach the cut path. Tests:
`limiter_releases_through_friction_under_a_sustained_cut`,
`a_fuel_cut_at_wide_open_throttle_still_drags_the_revs_down`, `lifting_off_is_throttle_position_only`,
`engine_braking_grows_with_rpm`.

## The engine catalogue

Each car in `config/catalogue/cars.json` names an `engine` id; `Catalogue::apply_car` looks it up in
`engines.json` and `apply_engine` writes it onto the car's `config::Config`: `redline_rpm`,
`peak_torque`, `peak_torque_rpm`, `engine_inertia`, the sound fields, `gear_ratios`, and (when the engine
authors them, else the config's value stays) `engine_friction_base`, `final_drive`, `shift_time` and the
turbo / supercharger fields. So **the gearbox and flywheel live on the engine**, not the car.

- `engine_friction_base` is per engine (more drag for big engines; one global value either starved the
  big ones or stalled the tiny ones); `engine_friction_slope` stays global.
- **Cylinder count is not authored**: `apply_engine` derives `engine_cylinders` from the length of the
  layout's firing table (`tables.json` `firing`), the same table the audio uses, and writes it with
  `engine_firing_angles`.
- `displacement_l` and `mass` describe the engine.
- Displayed power is derived, not authored: `game::fitting::power_w` = `peak_torque` × redline speed ×
  `peak_power_share` (the curve's best torque × rpm over the band) × the boost multipliers, so retuning
  torque moves the stats and the physics together.
- The `gearbox` part (`fitting.rs` `apply_part`, system `"gearbox"`) caps `shift_time` at the part's
  figure (`min`, so an already quicker box is unchanged) and adds a gear and spaces them all afresh
  (`close_ratios`). See [upgrade-catalogue.md](upgrade-catalogue.md).

## Related config

`config/game.toml`: `idle_rpm`, `rev_limiter_cut_time`, `engine_friction_base`, `engine_friction_slope`,
`global_torque_scale`, `gear_ratios`, `reverse_ratio`, `final_drive`, `clutch_max_torque`,
`clutch_engage_speed`, `shift_time`, `auto_gearbox`, `upshift_redline_fraction`, `shift_hysteresis`,
`damage_rev_limit_min_fraction` (the damage rev cap's floor). The engine-owned values are only the
baseline before a car is applied.

**Snapshot:** `Engine::snapshot` / `restore` carry every per-tick engine variable plus the misfire
`rng` state (`snapshot_restore_round_trips_including_rng_state`). A restored gear is clamped to the
current box's gears (`restore_clamps_a_gear_the_current_gearbox_does_not_have`), since a save can name
a gear the car's gearbox no longer has and `ratio()` indexes `gear_ratios` with it.
