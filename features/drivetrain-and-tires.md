# Drivetrain & Tire Model

**Source:** `crates/engine_sim/src/drivetrain.rs` (`Drivetrain`, `DrivetrainConfig`, `WheelContact`,
`step`, `tire_force`), `crates/engine_sim/src/tire.rs` (the curves and multipliers),
`crates/engine_sim/src/surface.rs` (`Surface`, `surface_tire_params`), fed by
`crates/physics/src/car.rs` (`Car::physics_process`). Notes per symbol:
[code-notes/engine_sim.md](code-notes/engine_sim.md).

**Tests:** `crates/engine_sim/src/tire.rs` (curve, boost, surface rules),
`crates/engine_sim/tests/drivetrain.rs` (forces, wheel speeds, diffs, brakes and ABS against hand calculation),
`crates/physics/tests/car_behaviour.rs` (driving, handbrake, steering, the camber and parked-car
tests named below), `crates/game/tests/fitting.rs` (gearing).

The drivetrain has no physics world of its own. Each tick `Car::physics_process` gives it a `Chassis`
(transform, velocities, mass), one `WheelIn` per wheel (the suspension raycast's contact, plus steering
yaw and lean from `geometry::wheel_frame`) and the `Controls`, and it returns the forces to apply to
the body (`DriveOut::forces`). All tyre forces and wheel spin are computed here: a combined-slip tyre
model with explicit RWD / AWD / FWD drivelines.

## Responsibilities

- Owns the `Engine` (see [engine-and-transmission.md](engine-and-transmission.md)).
- Splits wheels into steered fronts and traction rears (`WheelSpec::use_as_steering` /
  `use_as_traction`).
- Tracks wheel spin (`front_omega` per wheel, `rear_omega` for the rear spool) and `spin_angle` for
  drawing the wheels.
- Holds `drive_mode` (`DriveMode::Rwd` / `Awd` / `Fwd`).
- `front_axle_state()`: the steered axle's slip state as one set of numbers weighted by each front
  wheel's load, so the loaded outer tyre dominates. The steering closes its loop on it
  ([car-physics.md](car-physics.md) → Steering).
- `grip_force()`: the most sideways force all tyres on the ground can make right now (Σ μ·N); it caps
  how fast the steering lets the car turn.

## Live per-wheel tyre state

What each tyre is doing right now, read straight from the pooled `WheelContact`:

| Accessor | Reads | Used for |
|---|---|---|
| `wheel_force_n` | magnitude of the long + lat force applied this tick, in N | tyre marks and dust (`crates/app/src/viewer/effects.rs` → `render::emitters`; [tire-marks.md](tire-marks.md), [wheel-dust.md](wheel-dust.md)) |
| `wheel_grip_usage` | `slip_use`, how far up the grip curve (1 = at the limit) | tarmac skids; the debug overlay's tyre curves (`Shell::paint_debug`) |
| `wheel_long_grip_usage` | `grip_fraction(|slip_long_norm|, slip_peak)`, unsigned, not ellipse-weighted | has this tyre broken traction fore/aft (spinning or locked)? |
| `drive_wheelspin_excess` | the **max** of `wheel_long_grip_usage - 1` over **driven** wheels, floored at 0 | the camera's wheelspin shake (`crates/game/src/tick.rs`, [camera.md](camera.md)). Max, so one inside wheel spinning is felt; driven only, so a locked undriven wheel under braking isn't read as wheelspin |

The contacts persist for the drivetrain's life, so `step` clears `live` and `force_n` on every
contact first: an airborne wheel reads 0 everywhere instead of its last loaded tick.

## `step(chassis, wheels, surface, delta, controls)`

1. For each wheel in contact with a positive load: normal force (`wheel_normal_force`), contact
   frame, surface parameters, μ, slip (`prime_contact_slip`).
2. Integrate spin over **`SPIN_SUBSTEPS` (8)** substeps: tyre force from slip (`tire_force`),
   accumulated as an impulse and reacted onto the wheel spins; the ABS latch; `Engine::step` gives
   drive torque (a damaged engine misfires: `Car::physics_process` sets `misfire_level` from
   `Damage::misfire_level`, see [damage.md](damage.md)); the wheels are coupled per drive mode.
3. Apply the time-averaged force of each contact to the chassis, at the contact point with its
   vertical offset scaled by `wheel_roll_influence`.

## Tyre force model (`tire_force`)

- **Slip is normalised** by the patch's ground speed `v_ref = max(√(v_long² + s_lat²), tire_norm_floor)`:
  lateral slip becomes `sin(slip angle)`, longitudinal the slip ratio. Grip therefore peaks at a fixed
  slip angle / ratio, not a fixed slip speed; the floor avoids dividing by ~0 at a standstill.
- The combined slip `s` weights the longitudinal part by `traction_ellipse_ratio`.
- `grip_curve(slip_peak, slide_ratio, fall_span, s)`: rises to 1 at `slip_peak` along a rounded curve
  (`1.5x − 0.5x³`, so 1.5 times as steep at zero slip as a straight line and flat at the peak),
  then eases (smoothstep) to `slide_ratio` over `fall_span` × the peak (`tire_fall_span` and the `grass_` / `gravel_` / `tarmac_`
  versions; 3 on dirt, 1.5 on tarmac, so tarmac falls off about twice as steeply). The tarmac numbers
  (`tarmac_slip_peak` 0.14 ≈ 8° of slip angle, `tarmac_slide_ratio` 0.72, `tarmac_fall_span` 1.5) follow
  real road tyres: peak near 8°, about a quarter of the grip gone within another 12°.
- **The curve shape depends on the surface.** `slip_peak` and `slide_ratio` are blended per contact
  from `grass_*`, `gravel_*` and `tarmac_*` (`surface_tire_params`, `tire::surface_blend`) across the
  same feathered grass↔road and gravel↔tarmac bands as μ. Tarmac peaks early and drops off sharply;
  gravel and grass peak at a larger angle with a broad plateau, which is why rally is driven sideways.
  Off terrain (flat test ground) the shape is `tire_slip_peak` / `sliding_grip_ratio`.
- μ = axle `wheel_friction_slip_front/rear` × the surface multiplier × the load factor, then × the
  camber grip loss and the low-speed boost.
- **Low-speed grip boost** (`tire::low_speed_grip_boost`): up to `low_speed_grip_boost_max` at a
  standstill, fading to none at `low_speed_grip_boost_kmh`, and scaled by engine revs: none at or
  below `low_speed_grip_boost_rev_start` (share of redline), all of it at the redline. Off
  during a burnout (throttle and brake held together), so the driven wheels can break loose.
- While the brake is pressed, longitudinal force that opposes the wheel's travel is scaled by
  `brake_grip_mult` (the Brakes upgrade raises it).
- **Caps for stability:** the longitudinal force is capped at what stops the slip in one substep;
  the sideways force at **half** of what would stop the slide in one tick, because the body's
  velocity only changes once per tick (a looser cap made grippy parked cars shake). Test:
  `a_grippy_car_dropped_on_the_ground_comes_to_rest`.

### Compound, width and load sensitivity

A car authors one **`tire_compound`** (the rubber's μ) and **`wheel_width_front` / `_rear`**.
`Catalogue::apply_car` (`crates/config/src/car.rs`) seeds both `wheel_friction_slip_*` from the
compound; the Tyres upgrade scales both ([upgrade-catalogue.md](upgrade-catalogue.md)) and the
`grip_balance` tuning trims them apart ([tuning.md](tuning.md)).

The slip a tyre peaks at also grows with load: `tire::peak_slip_scale` is
`(normal_force / width / tire_ref_pressure) ^ tire_stiffness_load_exponent`, clamped to
`STIFFNESS_SCALE_MIN..MAX`. Peak force is unchanged, so only stiffness below the limit moves: a
nose-heavy car understeers more, a tail-heavy one less, a 50:50 one hardly changes
(`crates/physics/tests/skidpad.rs`; its ignored `print_the_skidpad_table_for_tuning` prints the
balance per weight split, exponent and speed).

μ is not load-independent: `tire::load_factor` is
`(tire_ref_pressure / (normal_force / width)) ^ tire_load_sensitivity`, above 1 for a lightly loaded
or wide tyre and below 1 for a heavily loaded or narrow one; 0 sensitivity turns it off. Because it
gets the live suspension load, weight transfer changes grip on its own (braking loads the fronts and
their μ dips), and front/rear balance comes from widths and `weight_front`. Adding mass on the same
tyres lowers grip; wider tyres recover it. `wheel_width_*` also sizes the drawn wheels.

## Per-wheel surface grip

Each wheel's μ is scaled by the surface under its own contact point, so two wheels on grass and two
on gravel feel the split. `surface_tire_params` asks the `Surface` (the level's bake,
`level::Bake::surface_at`; none on flat test ground, which means multiplier 1) for the road and
tarmac weights and blends `grass_grip`, `gravel_grip` and `tarmac_grip` across the same bands the road
colour uses ([level-streamer.md](level-streamer.md)). The weights are shares of the ground under the
tyre: `tarmac` is part of `road`, `SurfaceMix::gravel` is the rest of the road, and what is not road is
grass. So the edge of a tarmac road goes straight from tarmac to grass.

**Weather and global grip.** The surface μ is multiplied by the weather's grip (`DrivetrainConfig::weather_grip`,
from each `config/catalogue/weather.json` entry's `grip_mult` config field; 1 when unlisted or dry)
times `global_grip_mult`, the one knob for "every car is too grippy". The product is memoised and
re-resolved only when the weather id or global grip changes (`surface_params`). It applies on every
surface and on flat test ground. `slip_peak` and `slide_ratio` don't change with weather
([weather.md](weather.md)). The weather id is set live by `Game` when the weather changes
(`crates/game/src/world_systems/mod.rs`).

### Surface-specialised compounds

`tire_snow_grip_mult` and `tire_tarmac_grip_mult` let a compound be worth more on snow and less on
tarmac than on gravel (`tire::surface_mult`): the snow bonus applies in full whenever the ground has
deep snow (`deep_snow_depth_m > 0`); the tarmac factor is feathered by how much tarmac the contact is
on (`SurfaceMix::tarmac`); on snow the tarmac factor is skipped. The axes are listed in
`config/catalogue/tables.json` → `tire_axes`, and `apply_car` resets each to 1 when a car is fielded.
No part sets them today, so both stay 1.

## Helpers

- `wheel_normal_force`: spring × compression − damper × velocity (compression or rebound damping by
  direction), measured from the wheel's authored hardpoint, times the sprung mass.
- `wheel_forward`: the rolling direction in the contact plane, from the car's forward turned by the
  wheel's steering yaw.
- `Chassis::velocity_at(point)`: linear + angular × offset.
- `driveline_omega()`: the driven wheels' speed (rear for RWD/AWD, front for FWD), fed to the engine.

## Drive modes

| Mode | Driven | Free-rolling | Feel |
|------|--------|--------------|------|
| **RWD** | rear axle through its diff | fronts, each its own spin | wheelspin-prone, oversteer |
| **FWD** | front axle through its diff | rears, each its own spin | understeer bias |
| **AWD** | both axles through their diffs, joined by a centre diff | none | most grip, least drama |

Each car has a stock `drive_mode` in `cars.json`. A drivetrain conversion kit (part
`drivetrain:<mode>`, mode 0–2; other values are not kits, see `fitting::kit_mode`) replaces it when the car is fitted (`fitting::field`,
[upgrade-catalogue.md](upgrade-catalogue.md)).

**Differentials** (`Drivetrain::step`, `couple_axle`, `couple_centre`, config `diff_*` in `game.toml`). Every wheel has its own speed (`Drivetrain::wheel_w`; `rear_omega` is the rear average, kept for the gear-select standstill test). The drive torque is shared equally between the two wheels of a driven axle (AWD: between the axles by `diff_center_split_front` first), and a coupling then pulls the two speeds together: the torque it moves is capped at `lock × (torque through the diff + diff_preload_nm)`, and `lock` 0 is an open diff, 1 locks the two solid (the old spool behaviour). The engine sees the mean speed of the driven wheels (`driveline_omega`). A stock car is open (`diff_lock_axle` and `diff_lock_center` 0) unless its `cars.json` entry sets either field (`Catalogue::apply_car`): the MX-5, XJS, Charger, 911 and Viper have a limited-slip rear diff, the A6 and Acty a self-locking centre diff. The Gearbox upgrade (level 2) raises them in `fitting::field` to `diff_lock_rwd`, `diff_lock_fwd` or `diff_lock_awd` (+ `diff_lock_awd_centre` for the centre diff), one value per drivetrain; a stock lock already above that is kept. Snapshots save `wheel_omega` per wheel (older saves with `front_omega` still load). Tests: `drivetrain.rs` `diff_tests`, `car_behaviour.rs` (`a_locked_rear_diff_…`), `fitting.rs` (`a_car_without_stock_diffs_…`, `a_car_keeps_its_own_stock_diffs_…`).

**AWD handbrake:** while the handbrake is held the centre diff opens: the rear takes the handbrake
torque and locks, the front spool rolls free and stays steerable, so an AWD car can still be
handbraked round a hairpin. Releasing it locks the driveline again.

**The handbrake declutches:** in every mode, holding the handbrake passes `declutch` to
`Engine::step` (`Car::resolve_drive_inputs`), so the engine revs freely and sends no torque to the
wheels.

## Anti-lock braking (ABS)

`abs_enabled` is in `config/game.toml`, for every car. Each substep, after `tire_force` updates the
slip, `update_abs_active` runs a hysteresis latch per wheel (`WheelContact::abs_active`): it engages
when the slip against the wheel's travel (forwards or in reverse) passes `1 + abs_slip_margin` of the
peak and releases below `1 - abs_slip_margin`. Without the gap the latch would flip every substep and
feel like mush rather than a pulse. Only the foot brake can engage it, so a handbrake slide or
wheelspin in reverse doesn't light the ABS lamp or shake the wheel (tests: `drivetrain.rs`
`abs_tests`). A wheel off the ground drops its latch in `Drivetrain::step`, so the ABS light does
not stay on through a jump. Below `abs_min_speed` (so ABS doesn't fight the parking hold at a standstill,
[car-physics.md](car-physics.md)) the latch is off.

`abs_release_scale(group)` turns a latched wheel into a brake torque multiplier of
`1 - abs_release_ratio` for its group (rear, front or all). It only scales the **foot** brake; the
handbrake is always added unscaled, since its lock-up is the point. An undriven axle releases per
wheel, a driven axle as a pair (even with an open diff). AWD releases each axle on its own, so a front
wheel sliding on grass doesn't take the rear brakes off too; only a solid centre diff
(`diff_lock_center` 1, handbrake up) makes both axles release together (`AbsGroup::All`), as they then
share one speed.

## Gearing, top speed and resistance

Gearing (`gear_ratios`, `shift_time`) comes from the engine entry in `config/catalogue/engines.json`
(`Catalogue::apply_engine`), so an engine swap carries its gearbox
([engine-swap.md](engine-swap.md)). The ratios are the real cars' transmissions. `final_drive` is
computed for every car by `fitting::field` (`gear_for_top_speed`): top gear meets the limiter at
`gearing_headroom` × the car's drag-limited top speed ([rally-runs.md](rally-runs.md), "Gearing").

**No hidden resistance:** the physics world applies no linear damping to the car
(`crates/physics/src/world.rs`, `DynamicRules`). The only resistance is `Car::apply_aero`: air drag
`drag_coefficient × v²` and rolling resistance (`rolling_resistance` × weight, scaled by the wheels
on the ground, faded in over the first 1 m/s). `drag_coefficient` is derived in `apply_car` as
`half_air_density × cd × frontal_area` from the car's entry (`cd` defaults to `default_cd`).

## Camber

`WheelIn::lean` is how far the tyre leans off the ground in radians, positive towards the car's
right: its camber on the car (`wheel_frame`) plus the ground's tilt under the car
(`geometry::ground_camber`, bounded to `MAX_LEAN`). `tire_force` reads it only when
`tire_camber_grip_loss` or `tire_camber_thrust` is non-zero: grip is multiplied by
`max(0, 1 - grip_loss × lean²)`, and `thrust × lean` is added to the normalised lateral slip towards
the lean (and allowed past the sideways cap, which would otherwise zero it with no sideslip).
`slip_angle`, which steering reads, does not include thrust. Tests:
`camber_off_the_ground_costs_grip_only_when_the_tyre_is_set_to_lose_it` and
`crates/engine_sim/src/geometry.rs`.

## Snapshot

`Drivetrain::snapshot` / `restore` save the spins, spin angles, ABS latches, smoothed slips and the engine
(`Engine::snapshot`), part of the car's snapshot ([car-physics.md](car-physics.md)); test
`snapshot_is_stable_and_round_trips_through_restore`.

## Related config

`wheel_friction_slip_front/rear`, `grass_grip`, `gravel_grip`, `tarmac_grip`, `*_slip_peak`,
`*_slide_ratio`, `tire_norm_floor`, `traction_ellipse_ratio`, `tire_ref_pressure`,
`tire_load_sensitivity`, `tire_stiffness_load_exponent`, `wheel_roll_influence`, `drive_mode`, `suspension_*`, `brake_torque`,
`brake_bias_front`, `brake_grip_mult`, `handbrake_torque`, `axle_inertia`, `abs_*`,
`low_speed_grip_boost_*`, `global_grip_mult`, `gear_ratios`, `final_drive`, `drag_coefficient`,
`rolling_resistance`.
