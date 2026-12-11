# Drivetrain & Tire Model

**Source:** `scripts/drivetrain.gd` (`class_name Drivetrain extends RefCounted`).

**Tests:** `tests/headless/test_drivetrain.gd`, `tests/headless/test_drive_mode.gd`, `tests/headless/test_grip_servo_steering.gd`, `tests/headless/test_tire_surface_axes.gd`

Godot's built-in `VehicleWheel3D` friction is **disabled** (friction slip set to
0). All contact forces and wheel-spin integration are computed here, giving a
custom combined-slip tire model and explicit RWD/AWD/FWD behavior.

## Responsibilities

- Owns the `EngineSim` (see [engine-and-transmission.md](engine-and-transmission.md)).
- Classifies wheels into `front_wheels` / `rear_wheels` by `use_as_traction`.
- Tracks per-wheel spin (`front_omega`, `rear_omega`), spin angle, and `Visual`
  nodes for mesh rotation.
- Holds `drive_mode` (RWD / AWD / FWD) and `readouts` (per-wheel force data for
  the debug overlays: `normal`, `demand`, `applied`, and `grip` — how far up its grip
  curve the tire is, slip over `slip_peak` via the pure static `grip_fraction`, which
  the HUD's 2x2 grip grid reads; see [debug-tools.md](debug-tools.md)).
- Exposes `front_axle_state()` — the steering axle's slip state as ONE load-weighted set of
  numbers (`slip_angle`, `slip_lat`, `slip_long`, `slip_peak`, `v_long`, `in_contact`),
  weighted by each front wheel's normal force so the loaded outer tire dominates. This is what
  the grip-servo steering closes its loop on ([car-physics.md](car-physics.md) → Steering).
  Deliberately NOT sourced from `readouts`, which is gated on `publish_readouts` (the debug
  overlay's visibility) — steering needs these numbers every tick in every build. Both read
  the same `WheelContact` fields, so the debug grid and the servo cannot disagree.
- `front_axle_driven()` — whether the steered axle is also driven (FWD/AWD, not RWD), i.e.
  whether throttle and steering compete for the same tires' grip. Used by the
  longitudinal-demand arbitration.
- **Live per-wheel tire state** — `wheel_force_n(wheel)`, `wheel_grip_usage(wheel)`,
  `wheel_long_grip_usage(wheel)` (see below).

## Live per-wheel tire state

What each tire is doing *right now*, for the surface effects — tire-mark opacity
([tire-marks.md](tire-marks.md)) and the debris gate ([wheel-dust.md](wheel-dust.md)):

| Accessor | Reads | Used for |
|---|---|---|
| `wheel_force_n` | magnitude of the combined long+lat force applied this tick, in **N** (`WheelContact.force_n`) | gravel rut opacity — shear work, not proximity to the limit |
| `wheel_grip_usage` | `slip_use`, how far up the grip curve (1.0 = on the limit) | tarmac skid opacity — the tire giving up |
| `wheel_long_grip_usage` | `grip_fraction(abs(slip_long_norm), slip_peak)` — the slip ratio over the peak ratio, **unsigned** and NOT ellipse-weighted | the debris gate: has this tire broken traction fore/aft (spinning up, or locked)? |
| `drive_wheelspin_excess` | the **max** of `wheel_long_grip_usage - 1` over the **driven** wheels, floored at 0 | the camera-shake wheelspin term ([camera.md](camera.md)). Max, not load-weighted: one wheel lighting up is felt as a judder, and weighting would hide an unloaded inside wheel spinning freely. Gated on `is_wheel_driven`, so a locked undriven wheel under braking is not mistaken for wheelspin — braking reaches the camera through the g-force term instead |

Same contract as `front_axle_state`, and for the same reason: these read the pooled
`WheelContact` directly, **not** the `readouts` dict, which only exists while
`publish_readouts` (the debug overlay's visibility) is on — the effects need these
numbers in every build. Both sides read the same fields, so the HUD grip grid and what
the marks/particles do cannot disagree; `force_n` is literally the magnitude of the
vector the overlay publishes as `applied`.

The contact pool is persistent (one `WheelContact` per wheel for the drivetrain's life),
so `step()` clears `live`/`force_n` on every pooled contact **before** any early-out.
Without that a wheel that goes airborne would keep serving the last tick it was loaded,
and a jumping car would go on laying marks and throwing dirt in mid-air. All three
accessors return `0.0` for a wheel with no live contact — the value that reads as "no
effect" at every call site.

## Main entry: `step(delta, throttle, brake, handbrake)`

1. Build a contact context for each in-contact wheel: normal force, contact
   velocity, slip.
2. Integrate spin over **8 substeps** (`SPIN_SUBSTEPS`) for stability:
   - Compute tire force from slip + grip curve (`_tire_force`).
   - Accumulate force impulse; react on wheel spin states.
   - `engine.step()` supplies drive/brake torque. A damaged engine cuts this
     torque in stumbling bursts via the **misfire** (`engine.misfire_level`, set
     each tick by `car.gd` from the damage fraction; see [damage.md](damage.md)).
   - Couple wheels per `drive_mode`.
3. Apply the time-averaged tire force to the chassis.

## Tire force model

- `_tire_force(contact, surface_vel, h)` — combined-slip force from the grip
  curve, capped for stability. Longitudinal slip velocity = (wheel surface speed
  − ground speed) along rolling dir; lateral slip velocity = transverse contact
  velocity. Long slip is weighted to approximate a traction ellipse.
- **Slip is normalized before the curve.** Both slip velocities are divided by
  the patch's planar ground speed `v_ref = max(√(v_long² + s_lat²), tire_norm_floor)`,
  turning them into dimensionless slip: lateral → `sin(slip angle)`, longitudinal
  → slip ratio `Δv/v`. So grip peaks at a constant slip **angle**/ **ratio**,
  not a constant slip **speed** — a real tyre peaks at ~a fixed angle regardless
  of speed. The `tire_norm_floor` floor avoids dividing by ~0 at creep (a
  stationary tyre has no defined slip angle); the stability caps still key off
  the RAW velocities, so the standstill guarantee is unchanged.
- `_grip_curve(slip_peak, slide_ratio, s)` (s is the combined normalized slip):
  - `s ≤ slip_peak`: grip rises linearly 0 → 1.
  - `s > slip_peak`: grip rolls off 1.0 → `slide_ratio` over ~3× peak.
- **The curve shape is surface-dependent.** `slip_peak` (optimum-slip location)
  and `slide_ratio` (post-peak plateau) are resolved *per contact* from the
  terrain by `surface_tire_params(cp)` — one `surface_at` query, blended across
  the same feathered grass↔road / gravel↔tarmac bands as μ, and stashed in the
  contact. Rubber on hard **tarmac** peaks at a low slip angle then drops off
  sharply (`tarmac_slip_peak ≈ 0.14 ≈ sin(8°)`, `tarmac_slide_ratio ≈ 0.6`);
  loose **gravel/grass** shear a wedge of material and peak at a much larger
  angle with a broad, forgiving plateau (`gravel_slip_peak ≈ 0.31 ≈ sin(18°)`,
  `gravel_slide_ratio ≈ 0.85`) — which is why rally is driven sideways. Off
  terrain (flat fixtures) the shape falls back to the global `tire_slip_peak` /
  `sliding_grip_ratio`. `surface_grip(cp)` is now a thin wrapper returning the
  same query's μ multiplier.
- **Sideways force cap (Rust only):** `drivetrain.rs` `tire_force` limits each tyre's sideways push to half of what would stop its slide in one tick. The car's velocity only changes once per tick, so a looser cap (it used to be per substep, 8x too much) made grippy parked cars overshoot and shake, which the chase camera's roll showed as a flicker. Test: `car_behaviour.rs` `a_grippy_car_dropped_on_the_ground_comes_to_rest`.
- **Low-speed grip boost** (`Drivetrain.low_speed_grip_boost`, applied to μ in `_tire_force` for every
  car): `game.toml` `low_speed_grip_boost_max` at a standstill, falling linearly to 1.0 at
  `low_speed_grip_boost_kmh`, none above it. In Rust the extra also scales linearly with engine revs: none at or below `low_speed_grip_boost_rev_start` (fraction of redline, `config/game.toml`), all of it at the redline (`Engine::redline_omega`).
- Peak grip scaled by `wheel_friction_slip_front` / `_rear` (μ), then by a
  **per-wheel surface multiplier** (`surface_grip`), then by a **per-wheel
  load-sensitivity factor** (`GameConfig.tire_load_factor`, see below).

### Compound, width and load sensitivity

A car authors **one `tire_compound`** (the rubber's intrinsic μ, ~0.85 hard economy
→ ~1.30 track) plus **`wheel_width_front` / `wheel_width_rear`** (real section widths).
`car.gd:apply_car` seeds BOTH `wheel_friction_slip_front/rear` from the single compound
(the `grip_balance` tuning slider then trims them apart) and copies the widths onto the
config.

**The compound is upgradeable.** The tyre compounds (`LootRules.TIRES`, bought in the Shop, see
[loot.md](loot.md)) carry a `tire_grip_mult` effect that
multiplies **both** axle μ figures in pipeline step 2 — i.e. *after* `apply_car` seeds them and *before* the `grip_balance`
slider shifts them apart, so a player's front/rear balance is scaled, never overwritten.
Race tyres are that flat term and nothing else; snow tyres carry two further,
**surface-dependent** figures on top of it (next section), which is why the two are a
per-rally choice rather than two rungs of one ladder.
It gets its own slot rather than sharing `aero` because rubber grip and downforce are not
alternatives: a car wants both, and one-enabled-part-per-slot would have made them
mutually exclusive. See [upgrade-catalogue.md](upgrade-catalogue.md).

Effective μ is **not** the textbook load-independent `μN`. A real tyre's μ falls as the
load pressed through its contact patch rises, and a wider tyre spreads that load over
more rubber. `tire_load_factor(normal_force, width)` models this as
`(tire_ref_pressure / (normal_force/width))^tire_load_sensitivity` — >1 when a tyre is
lightly loaded or wide, <1 when heavily loaded or narrow, 1.0 at the reference pressure.
The exponent (~0.12) keeps it gentle, matching real tyres (a few percent, not a cliff);
set it to 0 to disable the effect.

Because the physics feeds it the **live** suspension `n_force`, weight transfer emerges
for free (braking loads the fronts → their μ dips), and front/rear grip **balance** now
comes from the widths + `weight_front` rather than a per-axle grip knob. Consequences:
**adding mass on the same tyres lowers grip; widening the tyres recovers it** — so both
the lateral-G and the power-to-weight stats are genuinely driven by weight.

Note `wheel_width_*` is dual-purpose: it sizes
the wheel meshes AND drives grip, so staggered cars both look and handle staggered.

## Per-wheel surface grip

Each wheel's μ is scaled by the surface under ITS OWN contact point, so the car
can run e.g. two wheels on grass and two on gravel and feel the split. `car.gd`
hands the drivetrain the `Floor` (`drivetrain.terrain`, found as the sibling
exposing `surface_at`; null on the flat test fixtures → multiplier 1.0).
`surface_grip(cfg, cp)` asks `LevelView.surface_at(x, z)` for the
`(road_weight, tarmac_weight)` there and blends the configured scales:
`lerp(grass_grip, lerp(gravel_grip, tarmac_grip, tarmac_weight), road_weight)`.
So **gravel = `gravel_grip` (1.0, the baseline)**, **grass = `grass_grip` (0.7)**,
**tarmac = `tarmac_grip` (1.3)**, cross-faded across the same feathered bands the
road colour uses (grass↔road and gravel↔tarmac — see [level-streamer.md](level-streamer.md)).

**Weather.** `surface_tire_params` multiplies the resolved `mu_mult` by
`WeatherLibrary.grip_mult(cfg, cfg.weather)` — **unconditionally**, because dry
resolves to exactly 1.0, so there is no per-condition `if` in this file at all. A
single global penalty applied on top of whatever surface grip was already blended,
in BOTH branches (terrain-backed and the no-terrain flat-fixture fallback), so a wet
stage is wet everywhere including in test fixtures. The multiplier is memoised
(`_weather_mu`, keyed on the condition string + the config resource) so the
allocation-free per-contact hot path never does a table lookup — it re-resolves only
on a stage transition. `slip_peak` and `slide_ratio` are untouched by weather — this version
ships one global grip multiplier rather than per-surface wet curves (see
[weather.md](weather.md) for the design rationale and the per-surface
alternative it defers).

**Global grip.** `game.toml` `global_grip_mult` (0.8 in `game_config.gd`) rides in the same
memoised product (`_weather_mu` = weather multiplier × global grip, re-resolved when either
changes), so it scales every tyre's μ for every car, on every surface and in every weather,
by the same factor — the one knob for "the cars are too grippy". Tested by
`test_drivetrain.gd::test_global_grip_scales_every_contact_alike`.

## Surface-specialised compounds (the snow-tyre rule)

**In free roam these are the Shop's tires:** `LootRules.TIRES` authors `tire_grip_mult`, `tire_snow_grip_mult` and `tire_tarmac_grip_mult` from `config::Config`'s `shop_tire_*` fields (see [loot.md](loot.md)). Snow Tires and Race Tires below are the roguelike-era parts this rule was written for; neither is sold now.

A tyre compound used to be a single number: one multiplier on μ, the same everywhere. That
made **Snow Tires** a strictly weaker rung of the same ladder Race Tires topped — the
choice between them was trivial the moment both were owned, and a part called "Snow Tires"
behaved identically on a glacier and on dry asphalt. A compound can now also carry a
**surface-dependent** pair alongside its flat term:

| effect key | what it means |
|---|---|
| `tire_grip_mult` | the flat term — what the compound is worth on **gravel**, the neutral surface |
| `tire_snow_grip_mult` | an extra bonus on **snow ground** |
| `tire_tarmac_grip_mult` | a penalty on **tarmac** (below 1.0 for winter rubber) |

Snow tyres author all three: a modest flat gain, a large snow bonus, and a tarmac penalty
big enough that on asphalt they are **net worse than the car's own rubber**. That is the
trade. Race tyres author only the flat term, so nothing about them changes.

**`GameConfig.TIRE_SURFACE_AXES` is the registry of which surface axes exist**, and
**`GameConfig.tire_surface_mult_for(source, tarmac_weight, snowy)` is the one place that
knows the rule**. The resolver is `static` and takes its `source` as an argument precisely
so the two callers can supply it differently — the physics passes the live `config::Config`,
the lap-time model passes a rival's `car_meta` Dictionary, and both resolve identically.
Neither caller names an axis. The rule:

- The **snow bonus is all-or-nothing on the region** — snow ground is snow ground, and the
  packed-snow "road" is the same white stuff as the verge, so there is nothing to feather
  against.
- The **tarmac penalty is feathered** by how much tarmac the contact is actually on, so a
  pure gravel stage costs the compound nothing and a mixed stage costs it in proportion to
  the asphalt it crosses.
- The two are **mutually exclusive**: on a snow stage the tarmac channel is a dusting over
  asphalt, so charging the tarmac penalty there would cancel the whole point of the part.

Both rules live in `GameConfig._channel_weight`, keyed by the axis's `channel`.

**Adding an axis** (wet, gravel, ice, …) is three edits, all in `game_config.gd` and all
within twenty lines of each other: the `@export` for the live multiplier, its row in
`TIRE_SURFACE_AXES`, and its arm in `_channel_weight`. No consumer file changes — every
consumer iterates the registry. It used to be a six-site edit across five files whose
first step (the `@export`) compiled, applied, and did nothing; that shape is guarded from
both directions by `tests/headless/test_tire_surface_axes.gd` (a row naming no property,
and a `tire_*_grip_mult` property with no row).

**What "three edits" is conditional on — read this before starting.** An axis's arm reads
the stage context built by `GameConfig.fill_tire_context`, which carries the contact's
tarmac weight, whether the region is snowy, and the stage weather. An axis keyed on any of
those three is genuinely three edits in one file. An axis keyed on anything else — altitude,
tyre temperature, time of day — also needs that value added to `fill_tire_context` and to
its fill site in `drivetrain.gd`. Still no change to the resolver and no consumer *logic*
change, but more edits across more files than three in one.

This paragraph exists because the previous version of it said "Nothing else changes" and
named **wet** as its first example — while the context at the time carried only surface
information, so a weather axis was the one case the mechanism could not serve. A probe
followed that promise and hit a wall the documentation said was not there. Weather is now
carried in the context precisely so the headline example is true.

"Snowy" is `GameConfig.ground_is_snow()`, derived from `deep_snow_depth_m > 0.0` — i.e.
the region seated a deep-snow block ([snow-region.md](snow-region.md)). No new flag to
keep in sync.

**Lifecycle.** The axis fields are live `config::Config` fields defaulting to `1.0`, the
identity on every surface. A car spec has no source for them (a car brings one compound
coefficient, not a per-surface curve), so `car.gd::_apply_physics_spec`
**re-seeds every registered axis to 1.0 at pipeline step 1**, right next to the axle μ seeds — without that
reset, re-fielding a car would compound the fitted part's figures every time. `UpgradeLibrary.apply`
then multiplies the fitted compound's figures in at **step 2**, via ordinary `EFFECTS` rows
(op `mult`, `feeds_pw: false`, `feeds_grip: true`, meta and config sharing the field name so
no `cfg_fields` override is needed). `feeds_pw` stays false for the same reason the flat
compound's does — rubber must never move a car's rally eligibility. They deliberately do
**not** move the upgrades menu's GRIP row, which reads `tire_compound` alone: one headline
number cannot honestly state a figure that changes with the surface.

**Where it is applied.** `Drivetrain.surface_tire_params` folds it into `mu_mult` in **both**
branches, for the same reason weather is folded in unconditionally — this is the
single per-contact resolver every wheel goes through:

| branch | tarmac weight passed | note |
|---|---|---|
| no terrain (flat fixtures) | 0 | so a fixture still gets the compound's behaviour instead of neutral rubber |
| normal blend | `s.x * s.y` | road weight × tarmac-within-road = how much tarmac this contact is really on |

## Helper functions

- `wheel_normal_force(wheel)` — suspension force measured against the wheel's
  `hardpoints` entry, which `_init` seeds from **`Car.wheel_mount(wheel)`** (the authored
  mount) and NOT from the live `wheel.position` — the body repaints that with the settled
  travel each step, so a drivetrain rebuilt on a running car would
  otherwise over-report every wheel's load. See
  [car-physics.md](car-physics.md) → *The mount a compression is measured from*.
  Spring×compression −
  damper×velocity.
- `wheel_forward(wheel)` / `wheel_side(wheel)` — rolling and lateral axes in the
  contact plane (includes caster + steering).
- `velocity_at(point)` — linear + angular×offset.
- `driveline_omega()` — effective driven-wheel speed (rear for RWD/AWD, front for
  FWD), fed to the engine.
- `_update_visuals()` — rotates wheel meshes from simulated spin (not Godot's
  ground estimate).

## Drive modes

| Mode | Driven | Free-rolling | Feel |
|------|--------|--------------|------|
| **RWD** (default) | rear spool | fronts (open) | wheelspin-prone, oversteer |
| **FWD** | front spool | rear | understeer bias |
| **AWD** | front+rear locked (no center diff) | — | most grip, least drama |

Each car ships with an authored stock `drive_mode`. A layout switch is a **drivetrain
part** a car carries (`drivetrain:<mode>` in its `parts`): `LootRules.fielded(owned)` writes
the switched-on one onto the DUPLICATED owned-car dict as `drivetrain_override` (never the
persisted car), `UpgradeLibrary.resolve_drive_override` reads it with a bare range check
against `Drivetrain.DriveMode.values()` (`-1` = the car's own stock layout), and
`car.gd.apply_owned` threads it through the drivetrain rebuild (member
`_owned_drive_override`, honoured by `_rebuild_drivetrain`).

**AWD handbrake exception:** AWD is normally one rigid locked driveline, so a
foot-brake lockup takes all four wheels together. The handbrake is the one
exception — while it's held it opens the centre diff, splitting the axles into
two undriven braked spools (engine torque cut for that tick). The rear takes the
handbrake torque and **locks**, while the **front spool free-rolls** and stays
steerable — enabling handbrake rotation in AWD. Releasing the handbrake restores
the rigid locked driveline. (RWD/FWD already brake the rear only.)

**Handbrake opens the clutch:** whenever the handbrake is held (any drive mode),
`step` passes it to `EngineSim.step` as `declutch`, which forces the clutch fully
open like neutral. The engine revs freely against the throttle (handbrake-rev /
flat-shift launch feel) and delivers **no** drive torque to the wheels while the
handbrake locks the driven axle.

## Anti-lock braking (ABS)

Every car has it (December 2026): `abs_enabled` comes from `config/game.toml` and `cars.json`
has no per-car `abs` key any more (the Godot version read one through `CarLibrary.has_abs`).

`step` splits the foot brake into `rear_brake_foot` / `front_brake` and the
handbrake into `rear_brake_hb`, then — each of the 8 spin substeps, right after
`_tire_force` refreshes `c.slip_long_norm` — calls `_update_abs_active(cfg, c)`
per wheel. That's a hysteresis latch on `c.abs_active` (pooled on the
`WheelContact`, so it survives across substeps): engages when the wheel's
BRAKING-side slip (`slip_long_norm < 0`) passes `1.0 + abs_slip_margin` on
`grip_fraction`, releases below `1.0 - abs_slip_margin`, holds in between —
without the gap the substeps (several hundred Hz) would flip the latch every
one of them and read as mush instead of a pulse. Below `abs_min_speed` (so ABS
doesn't fight the standstill `brake_hold` in [car-physics.md](car-physics.md))
or with `abs_enabled = false`, the latch is forced off — `abs_min_speed` exists
specifically so ABS doesn't fight `car.gd`'s standstill `brake_hold` (parking /
finish-line auto-stop, which asks for full lock torque at rest on purpose).

`_abs_release_scale(cfg, contacts, group)` turns latched wheels into a brake
torque multiplier (`1.0 - abs_release_ratio` if ANY wheel in the group is
latched, else `1.0`) for a group — `ABS_GROUP_REAR`, `ABS_GROUP_FRONT`, or
`ABS_GROUP_ALL`. **Only ever scales the FOOT-brake share** (`rear_brake_foot`,
`front_brake`/`front_spool_brake`) — `rear_brake_hb` (the handbrake) is always
added back in unscaled, since handbrake lockup is the intended drift/turn
mechanic, not something ABS should undo.

Granularity follows whatever the spin state already is per drive mode:
- **RWD fronts** are genuinely per-wheel (`front_omega` is per-wheel), so ABS
  reads `c.abs_active` directly per wheel there instead of the shared scale.
- **FWD/AWD front spool** and **rear** are each one locked axle (one omega),
  so ABS there is axle-level: `ABS_GROUP_FRONT` / `ABS_GROUP_REAR`.
- **AWD without handbrake** locks front+rear into ONE combined driveline (one
  inertia, one `move_toward`) — ABS can only release that whole pair together
  (`ABS_GROUP_ALL`, `combined_abs_scale`), not the axles independently,
  without opening the centre diff (a separate, larger change).
- **AWD with handbrake** already opens the centre diff for the pull (see
  above); ABS there scales the rear's foot-brake share and the front spool's
  brake independently, same as RWD/FWD.

See [game_config.gd](../scripts/game_config.gd) → `abs_enabled`,
`abs_release_ratio`, `abs_slip_margin`, `abs_min_speed`.

`tools/measure_braking.tscn` stops every car from 100 km/h at full foot brake on the flat
test track and prints, per axle, the brake force it used as a share of its tyres' peak
(`mu × load`), the average slip relative to the grip limit, and how often a wheel was past it.
With `-- solve` it finds each car's `brake_torque` / `brake_bias` that put both axles at 75% of
their limit (the shipped values in `CarLibrary.CARS`), leaving headroom for the Big brakes upgrade.

## Gearing, top speed & resistance

Gearing (`gear_ratios` + `final_drive` + `shift_time`) lives on the **engine**
(`EngineLibrary`), written by `EngineLibrary.apply()` (see
[engine-and-transmission.md](engine-and-transmission.md)), so an **engine swap
carries its gearbox** ([engine-swap.md](engine-swap.md)). Each engine
carries its car's real published transmission — e.g. the MX-5's real ND 6-speed
ratios (`5.087 / 2.991 / 2.035 / 1.594 / 1.286 / 1.000`), the Charger's 3-speed
TorqueFlite (`2.45 / 1.45 / 1.00`), the 911 Turbo's classic 4-speed, the Focus's MTX-75
5-speed. Only `final_drive` is a game-tuned value (see below); the internal
ratios are real and differ per car, so gearing character now varies across the
roster instead of every car sharing one box. (An earlier iteration had every
car share the MX-5's box outright, and before that a single fictional shared
gearbox, `[6, 4, 2.9, 2.4, 2.0] × 3.0`, that was far too short — tractive force
= `peak_torque × gear × final_drive ÷ wheel_radius`, so its short ratios
over-multiplied the light cars' torque into violent low/mid-gear acceleration.)

**No hidden resistance:** `car.gd` sets `linear_damp = 0.0` with
`linear_damp_mode = REPLACE`. Under the default COMBINE mode Godot adds the
project's `physics/3d/default_linear_damp` (0.1/s, about 0.2 g at 20 m/s) on top —
that was the "built-in rolling resistance" earlier docs blamed on Jolt. Each engine's `final_drive`
is set by `tools/measure_top_speed.tscn`, which drives every car flat out on the flat test track and
picks the final drive that puts its drag-limited top speed at 95% of the redline in top gear; re-run it
after changing a car's drag, mass or engine (engines no car ships with are scaled by hand). That is the Godot build: the Rust game computes every final drive itself ([rally-runs.md](rally-runs.md), "Gearing").

**Aero drag** is derived, not authored: `car.gd` `_apply_physics_spec` sets
`drag_coefficient = GameConfig.half_air_density × spec.cd × spec.frontal_area` (real air drag), where
`cd` is the real car's drag coefficient (`game.toml` `default_cd` if omitted) and `frontal_area` (m²) is its model's
head-on silhouette, measured by `tools/measure_frontal_area.gd` (re-run it when a model changes or a car is added).
`_apply_aero` then applies `drag_coefficient × v²` against the velocity, plus tyre rolling resistance
(`game.toml` `rolling_resistance` × weight, scaled by the wheels on the ground, faded in over the first 1 m/s).

## Tests

`tests/headless/test_drivetrain.gd` (wheelspin, brake lockup, handbrake,
parking brake, and the live per-wheel state above: published without the debug
overlay, agreeing with the overlay's `applied`/`grip` when it IS up, and zeroed for
an airborne wheel), `tests/headless/test_drive_mode.gd` (per-mode torque). Gearing
is covered by `tests/headless/test_engine_library.gd` (each engine's transmission:
descending positive ratios, positive final_drive/shift_time) and
`tests/headless/test_car_library.gd` (the engine's ratios overlaid onto the live
config by `apply_car`).

## Related config

`wheel_friction_slip_front/rear`, `grass_grip`, `gravel_grip`, `tarmac_grip`,
`wheel_roll_influence`, `drive_mode`, `suspension_*`, `brake_torque`,
`handbrake_torque`, `abs_enabled`, `abs_release_ratio`, `abs_slip_margin`,
`abs_min_speed`, `gear_ratios`, `final_drive`, `drag_coefficient`.


## Region grip overrides

The per-surface μ scales can be replaced for snow (see [snow-region.md](snow-region.md)).
A region may override `grass_grip` / `gravel_grip` /
  `tarmac_grip`. `LevelView.set_snow` seats the
  values, so `surface_tire_params` needs no change at all — it reads the same live config
  fields it always did.

**Snapshot:** `Drivetrain.snapshot()` returns the axle/wheel spins, spin angles and ABS latches keyed by
wheel name, the weather-μ memo and `engine.snapshot()`; part of `car.gd` → `snapshot()` (see car-physics.md).

## Camber (Rust)

`WheelIn.lean` is how far the tyre leans off the ground, in radians, positive towards the car's right: its camber on the car (`wheel_frame`) plus how far the ground tilts under the car (`geometry::ground_camber`, bounded to `MAX_LEAN` so a car on its roof or side is not read as a huge camber). `tire_force` reads it only when `tire_camber_grip_loss` or `tire_camber_thrust` is non-zero (both 0 in `config/game.toml`, so camber changes nothing about handling until they are tuned): the grip multiplier is `max(0, 1 - grip_loss * lean^2)`, and the thrust adds `thrust * lean` to the normalised lateral slip, towards the lean (it is also allowed past the "stop the slide in one tick" cap, which would otherwise zero it with no sideslip). `slip_angle` (which feeds `update_steering`'s null angle) does not include thrust. Tests: `crates/physics/tests/car_behaviour.rs` (`camber_off_the_ground_costs_grip_only_when_the_tyre_is_set_to_lose_it`) and `crates/engine_sim/src/geometry.rs`.
