# Car Physics & Control

**Source:** `scripts/car.gd` (extends `VehicleBody3D`), scene `car.tscn`.

**Tests:** `tests/headless/test_car.gd`, `tests/headless/test_car_types.gd`, `tests/headless/test_crosswind.gd`, `tests/headless/test_drivetrain.gd`

The car is a Godot `VehicleBody3D`, but its tire friction is custom — see
[drivetrain-and-tires.md](drivetrain-and-tires.md). `car.gd` owns input
handling, chassis-level forces (drag, downforce, steering, yaw assist), and the
reset feature, and delegates wheel/engine simulation to `Drivetrain`.

## Lifecycle

- `_ready()` — caches wheels, builds the `Drivetrain` (which owns the
  `EngineSim`), sets up the debug overlay, records `_start_transform`, and
  computes `_front_axle` / `_rear_axle` local midpoints (downforce application
  points).
- `_physics_process(delta)` — the per-step control loop (below).
- `_reset()` — restores `_start_transform`, zeroes linear/angular velocity, and
  resets the drivetrain/engine. Bound to **R**.

### Hitbox shape (chamfered octagon)

Rust: `config::car::hull_points` returns 16 points, the 8 top-view corners clockwise from the front right (-z is forward), each as top then bottom. `config::car` `wheels` puts each mount `hidden_bump_travel` above where the tyre may be drawn and makes the springs that much longer, so hard hits have more stroke.

The chassis collision hull is **not a plain box** — it's a box with its four
**vertical** corners chamfered, so from the top it's an elongated octagon
(`_chassis_hull_points` in `car.gd`). `_apply_body_meshes` swaps the scene's default
`BoxShape3D` for a per-car `ConvexPolygonShape3D` whose 16 points (8 top-view corners ×
top/bottom) are rebuilt from the body dims each `apply_car`. The corner cut is an
**equal absolute inset on both width (X) and length (Z)** — `body.x ×
GameConfig.hitbox_chamfer_fraction` (default **1/3**) — so the cut is 45° and the
nose/tail read as a regular octagon (a third-of-width chamfer leaves a flat front edge
one-third the car's width). The inset is clamped so every face keeps a positive flat
edge. The hull's **bounding extents are unchanged** (the mid-edge points still reach
`body.x`, `body.y − 0.3`, `body.z`), so weight/CoM/ride-height are unaffected — only the
corners are pulled in.

Why: the hull is only ever hit by *obstacles* (trees, signs, spectators, other cars) and
feeds the damage model's contact impulses — the wheels are independent raycasts, so this
shape has **zero effect on grip, top speed, or cornering**. Chamfering makes a glancing
corner clip **deflect along** the obstacle instead of catching the square corner and
snapping the car, and (being a glancing rather than square contact) costs marginally less
HP on side-swipes. The [debug overlay](debug-tools.md) draws the octagon prism, rebuilt
from the same hull points. Geometry is covered by `test_chassis_hull_*` in
`tests/headless/test_car_types.gd`.

**Raised collision floor (Rust, `crates/physics/src/car.rs` → `raised_floor`).** The body
collides with a copy of the hull whose underside is lifted to `hull_floor_clearance_m`
(config/game.toml) above where the ground sits when the highest wheel is fully bumped
(`hardpoint.y − (rest_length − travel) − radius`), capped so the hull keeps
`HULL_MIN_THICKNESS_M`. Mass, centre of mass and inertia still come from the authored hull
(`World::set_mass_from`, shim `body_set_mass_from`), so handling is unchanged; only hard
bumps that bottom the suspension no longer scrape the hull into the ground and deal damage.
Tested by `raised_floor_tests`.

### Per-instance resource isolation

`car.tscn` authors the chassis/cabin boxes, the wheel tyre/spoke meshes, and the
chassis **collision shape** as `[sub_resource]`s. Godot shares one copy of a
sub-resource across **every instance** of the scene, and `apply_car()` reshapes these
in place per car (`_apply_body_meshes` / `_relocate_wheels`). So without isolation, a
second live car — the start-line (deleted with the free-roam pivot) queue leader/trailer, spawned and
`apply_car`'d **after** the player is already sized — reshapes the shared resource and
the change bleeds back onto the player: wrong wheel visuals, or (the subtler one) the
player's **hitbox** taking the last-applied car's body size while the meshes still look
right. `car.gd._ready()` defends against this by giving each instance its own copies up
front (`.duplicate()` of the Chassis/Cabin meshes, each wheel's tyre/spoke mesh, and
the collision shape) before any `apply_car` can run. The hitbox is doubly safe now that
`_apply_body_meshes` assigns a **fresh** `ConvexPolygonShape3D` per instance (the scene
`BoxShape3D` is only the un-applied fallback), but the duplicate still covers a car that
never gets `apply_car`'d. Any *new* shared sub-resource that `apply_car` mutates must be
added to that list, or it will silently leak across instances — this class of bug has
bitten wheels and the hitbox already (`tests/headless/test_car_types.gd` has a regression
for each).

## Per-step loop (`_physics_process`)

1. **Mode inputs:** `engine.auto` comes from `game.toml` `auto_gearbox` (see
   [controls.md](controls.md)) — there is no manual gearbox option, so
   `shift_up`/`shift_down` (E/Q) never fire.
2. **Throttle/brake resolution:**
   - *Auto:* `engine.select_forward/select_reverse` pick a gear at low speed;
	 `engine.update_auto` handles upshifts based on ground speed.
   - *Manual:* W accelerates (or reverses in R gear); S brakes / reverses.
   - Near-zero speed engages a parking brake.
3. **Steering — a grip servo, not an angle:** steering input is the **share of the front
   tires' available cornering grip** the driver is asking for; `Car._update_steering` works
   the wheel angle until the tires deliver it. It runs **after** `drivetrain.step()` so it
   closes its loop on this tick's own tire measurements. The derivation spec is gone
   with the pivot; the behaviour is pinned by
   `tests/headless/test_grip_servo_steering.gd`, and this section is its surviving
   prose account.
   - **The Rust game no longer servos and never cuts the pedals** (December 2026; `crates/physics/src/car.rs` `update_steering`, `peak_grip_angle`). Steering asks for a turn rate, not a wheel angle: the input is a share of the fastest turn grip allows (`Drivetrain::grip_force` over mass over speed, so downforce counts), plus a turn that brings the nose back toward the direction of travel (the chassis slip angle, removed at its own size per second). The wheels aim at `null + share * asin(slip_peak)`, where `share = input + yaw_hold_gain * (wanted - measured turn)` clamped to ±1, so they never pass the peak-grip angle off the front axle's own travel. With the stick centred this countersteers a spinning or sliding car until it points where it is going. The nose-back-to-travel part only counts near a centred stick: it fades from full at 0 to nothing at a stick share of `yaw_straighten_until` (0 = always on), so holding steer can hold a big drift angle (`a_held_stick_lets_a_car_that_can_drift_keep_a_big_angle`). `yaw_rate_scale` multiplies that fastest turn (1 = the tightest turn grip allows; above 1 the wheels let the car rotate faster before countersteering, `a_higher_yaw_rate_scale_lets_a_held_stick_rotate_the_car_further`); `yaw_hold_gain = 0` (and Godot dumps, which lack the key) gives the old open-loop `null + input * asin(slip_peak)`. The `input` in all of that is not the raw stick but `Car::steer_request`, which eases toward it at `steer_request_rate` per second (exponential; 0 = at once, as in Godot dumps and the parity fixtures), so a key's full lock asks for the turn over a moment instead of a tick; airborne or stopped, the wheels still follow the raw input. **Yaw readout:** `Car::yaw` (`YawReadout`, filled each tick by `read_yaw`) holds, in N m about the centre of mass, the yaw torque the raw input wants and the eased request asks for (each the torque that would close the gap between that turn rate and the car's in `YAW_CLOSE_S`, from the body's yaw inertia), what the tyres make (the yaw moment of every drivetrain force this tick) and the spin assist's push, with a full scale of weight × half wheelbase. The H overlay draws it bottom middle (`hud::chrome::paint_yaw`, `viewer --ui-shot=hud_yaw`). The player can switch it off in Settings → Display ("Steering assist", the `steer_assist` profile setting, on by default): `game::tick::steer_assist_on` copies it onto `Car::steer_assist` every tick, and off drops the gain to 0. All of it is blended toward `input * steer_limit` below `tire_norm_floor` so it still reaches full lock at a standstill. **Drift pull (AWD only; on FWD it mostly just scrubbed speed):** a spinning front tyre pushes the way it points, so aiming only at peak grip let throttle drag the nose straight. While sliding nose-in toward the held side, the wheel target moves toward full lock by `drift_pull_awd` × throttle × stick × a fade that is full at `drift_pull_angle` of slide; off with the assist off. `longitudinal_demand_scale`, `lateral_grip_share` and `grip_servo_step` are gone. Throttle and brake reach the tyres unscaled, so steering under power on a FWD/AWD car understeers through `tire_force`'s own friction ellipse, and braking hard while turning with ABS switched off (`abs_enabled`) locks the fronts. Because nothing reads `long_used`, the climbing trap described below cannot return. The bullets below are the Godot version's account. Tests: `crates/physics/tests/car_behaviour.rs` (`throttle_never_changes_where_the_steered_wheels_point` with the gain off, `steering_holds_its_side_while_sliding_under_power_either_way`, `a_centred_stick_countersteers_a_rotating_car`, `a_centred_stick_points_the_nose_where_the_car_is_going`, `holding_left_still_turns_left_with_the_yaw_hold_on`, `the_steering_request_eases_toward_the_input_…`, `the_yaw_readout_points_the_way_…`).
   - **The zero point.** There is one wheel angle at which the front tires do no sideways
     work: pointing them along the direction they are already travelling. `null = steering +
     slip_angle`, from each front wheel's OWN measured slip angle
     (`Drivetrain.front_axle_state()`, load-weighted by normal force — the loaded outer tire
     dominates, since it does most of the work). Every command is measured out from there,
     which is why countersteer needs no rule: releasing the wheel targets the null and the
     slide catches. It also makes the controller **stateless** — the current offset from the
     null is just `|slip_angle|`, re-measured every tick, so there is nothing to wind up.
   - **The setpoint is a LATERAL share**, not a share of total usage. The wheel angle only
     moves the lateral component, so charging the driver for longitudinal spend would mean a
     pinned pedal drives the wheels straight.
   - **The longitudinal spend competes for the circle; it does not reserve it.**
     `Car.lateral_grip_share(steer_demand, long_used)` normalises the pair
     `(long_used, steer_demand)` onto the unit circle when it falls outside — the *same*
     normalisation `longitudinal_demand_scale` applies to two pedal demands, which it
     delegates to, with the **measured** spend standing in for the assumed one. The lateral
     share is therefore never below `steer_demand / sqrt(2)`.
     This replaced a reservation, `steer_demand * sqrt(1 - long_used²)`, which was correct
     only while something bounded `long_used` below 1. Nothing does: the longitudinal force
     a tire must make is set by the **world** as much as by the pedal. On a climb a driven
     front axle spends nearly all its grip holding the car up the hill (on this project's
     flat test fixture, first gear at full throttle alone reaches `long_used ≈ 1.4` with the
     wheels dead straight), so the remainder read ~0, the setpoint collapsed with it, and the
     servo drove the wheels to the null — the car tracked whichever way it was already sliding
     and **could not be steered out in either direction**. That was a controller artifact, not
     physics: `_tire_force`'s own ellipse trades longitudinal force for lateral as the wheel
     turns, so the grip was there; the servo just stopped asking. `long_used` is clamped to 1
     first — past peak the friction vector is saturated, so further slip does not reserve grip
     that turning could have used, and without the clamp a spinning axle walks the authority
     back toward zero.
   - **The measured lateral share is taken against the spin, once the spin is past peak.**
     `front_axle_state` reports `lat_used = |slip_lat| / max(slip_peak, |slip_long · ellipse
     ratio|)`. A free-rolling axle (RWD fronts) reads plain `|slip_lat| / slip_peak`, but a
     spinning one is saturated and its force points along the slip vector, so the sideways
     share is lateral slip relative to the spin. Measuring against `slip_peak` alone made a
     powerful FWD/AWD car sliding on dirt read "cornering hard" a few degrees off its travel,
     so the servo stopped there and full steering gave no rotation.
   - **The step is `error * slip_peak`** (`Car.grip_servo_step`) — the usage error converted
     into radians, a Newton step of gain 1. Requiring that a tick never move further than the
     remaining angular error collapses any gain term to exactly this, so **there is no gain
     knob**; it self-scales with the surface and the frame rate. Its small-angle approximation
     errs toward under-correcting, which is the safe direction.
   - **At rest the null is undefined** — `atan2(0, 0)` is 0, so `null == steering` and released
     wheels would stay cocked. Below `tire_norm_floor` the null fades toward straight ahead
     (the same floor at which the tire model stops treating slip as meaningful), so parked
     wheels centre themselves. Confined to the zero-input branch: pinning the null while a
     demand is held would stop it walking out to full lock at a standstill.
   - **`steer_limit`** is the mechanical stop and the only hard bound. There are two rate
     limits — the model of how fast a hand can turn the wheel, and also the input smoothing
     (there is no separate easing stage): **`steer_speed`** applies when the target angle winds
     MORE lock on; **`counter_steer_speed_fwd/rwd/awd`** (by drive mode) applies when it winds lock back off, or flicks to
     the opposite side — real countersteering/slide-catching happens faster than winding lock
     on, so it is tuned higher. Both are measured **relative to `null_angle`, not center** —
     during a slide the null itself sits off zero, so a single continuous correction toward it
     can cross center, and a center-relative test would wrongly slow down exactly at that
     crossing. `car.gd _update_steering` computes `counter_steering` from `signf(target -
     null_angle) != signf(steering - null_angle)` (crossed to the far side of the null) or a
     smaller `absf(target - null_angle)` than `absf(steering - null_angle)` (still approaching
     it). The airborne fallback has no null to servo on, so it defaults `null_angle` to 0.0 and
     the split degrades to a plain center-relative read there. Because the servo only has to
     cover the tire's slip angle (~8.6° on tarmac) rather than most of full lock, `steer_speed`
     is the dominant feel parameter and both are tuned well below a lock-to-lock rate.
   - **Damage toe rides inside the loop.** `_apply_wheel_toe` bends each wheel on top of the
     servo's angle and the drivetrain measures in that toed frame, so the servo corrects the
     symmetric front component exactly as a real driver holds a correction on a car with bent
     alignment — it tracks straight with the wheels visibly off-centre. Rear toe is beyond its
     authority and a front pair bent opposite ways nets out of the load-weighted average, so a
     damaged car still crabs and scrubs. See [damage.md](damage.md).
   - **Longitudinal and lateral demand share one circle.** Every input is 0% or 100% on a
     keyboard or touch screen, so `Car.longitudinal_demand_scale` scales the longitudinal side
     to fit: a pedal alone is untouched, a pedal pinned with full steering scales to 0.71 (the
     friction-circle optimum). The **brake** always counts; the **throttle** counts only when
     the steered axle is also driven (`Drivetrain.front_axle_driven()` — FWD/AWD, not RWD), so
     RWD power-oversteer is untouched. Only the longitudinal side is scaled, because
     `lateral_grip_share` already normalises the lateral side (against the *measured* spend)
     and scaling both would double-count.
     Trail braking and power-out emerge from this rather than being scripted. It is demand
     arbitration, **not** ABS or traction control: pedal torque is untouched when the player
     isn't steering, so lockup and wheelspin remain.
   - **Spin protection** (`spin_assist_accel`, set in `config/game.toml`; `0.0` = off). Without it the grip servo plus a lowered centre of mass (`com_height`) and the grounded
     anti-roll bar (`level_assist_grounded = 1.0`) keep the car recoverable without a yaw aid,
     are what keep the car recoverable. The code below is
     retained and still correct if a car or difficulty setting ever wants it back. When
     enabled it solves what
     the servo cannot: a player who holds steering *into* a slide until the car rotates past
     recovery. Once the car has rotated further than `spin_assist_angle` from its travel
     direction, a corrective yaw acceleration (rad/s², scaled by each car's yaw inertia so heavy and light
     cars get the same help) pulls the nose back, ramping in linearly from 0 at the
     threshold to full at twice it, with a yaw-rate damping term (`SPIN_ASSIST_DAMPING`) so the
     slide settles instead of oscillating. Suppressed while the handbrake is held (so
     deliberate drifts work), and gated by `Car.chassis_slip_angle`'s own 2 m/s
     forward-motion floor, which keeps it out of low-speed manoeuvring — it prevents reaching a
     spin rather than unwinding a completed one.

   **Deleted with this redesign** (do not look for them): the `_steer` input-smoothing stage,
   `steer_travel_alignment`, `Car.optimum_steer_limit`, `steer_lock_blend_end_speed`,
   `Car.steer_authority`, `Car.optimum_slip_angle`, `Drivetrain.steering_axle_slip_peak`,
   `steer_assist_min_speed`, and the understeer aid `_apply_steer_assist` /
   `steer_assist_torque` (which was already `0` on every shipped car).
4. **Aero forces:**
   - *Drag:* `-velocity * |velocity| * drag_coefficient` (quadratic). `linear_damp`
	 is forced to 0 so this is the only speed-dependent linear loss. The body's
	 `angular_damp` is likewise forced to 0 in `_ready` (Godot's implicit default is
	 0.1) so a launched car keeps its spin mid-air instead of being passively slowed;
	 grounded rotation is governed by the tire model + the steer/spin/level assists.
   - *Downforce:* `v² * downforce_{front,rear}` applied at the axle midpoints;
	 also recorded in `downforce_readouts` for the debug overlay. Either
	 coefficient may be negative, which produces lift (an upward force that
	 unloads that axle at speed). The coefficients are **per-car**: `apply_car`
	 *sets* `cfg.downforce_{front,rear}` from the CarLibrary spec (so a car with 0
	 has none — no hidden global), and the aero_kit upgrade adds on top. As shipped,
	 **every catalogue car has `downforce_rear: 0`** — downforce exists in the game
	 only via the `aero_kit` upgrade, so a stock car makes none at all. (This
	 previously claimed every car carried a small `downforce_rear`; it never did.)
   - *Crosswind:* on a windy condition only — see "Crosswind" below.
5. **Self-righting assist:** a roll+pitch torque (`level_assist_torque`) eases the
   chassis back toward level (`car.gd` → `_apply_level_assist`). The torque axis is
   `car_up × reference_up`, perpendicular to the car's own up (so it never yaws),
   with magnitude `sin(tilt)`, so the correction grows the further the car is from
   flat; a damping term (`LEVEL_ASSIST_DAMPING`) opposing the roll+pitch rate keeps
   it from overshooting. It runs in **two regimes off one strength knob**:
   - **Airborne** (any wheel off the ground) — full strength, referenced to **world
     up**. A landing / anti-flip aid: world-flat is the attitude that lands on four
     wheels.
   - **Grounded** (all four planted) — `level_assist_torque × level_assist_grounded`,
     referenced to the **average wheel contact normal** (`_ground_normal()`). Here it
     acts as a cheap **anti-roll bar**: it resists cornering roll and braking dive and
     stands the car back up on its springs. Referencing the *surface* rather than world
     up is what stops it fighting a cambered corner or off-camber verge, where
     levelling to the world would mean a permanent torque trying to peel the car off
     the slope. At realistic body-roll angles the `sin(tilt)` term is small, so the
     **damping term dominates** the feel. Note this damps the chassis *attitude* only —
     unlike a real anti-roll bar it does not shift left/right suspension load, so it
     cannot be used to trim understeer/oversteer balance (that would need a load-
     transfer term in `Drivetrain.wheel_normal_force()`). It also resists **pitch** as
     well as roll, so a high setting flattens dive/squat too; splitting the roll and
     pitch weights would need separate knobs. `level_assist_grounded = 0` (the script
     default) makes the aid airborne-only, as it originally was.
6. **Tire/engine step:** `drivetrain.step(delta, throttle, brake, handbrake)`
   computes and applies all wheel contact forces.

## Crosswind (storm)

**Source:** `scripts/crosswind.gd` (the pure profile), `car.gd` → `_apply_crosswind`
(applied inside `_apply_aero`, alongside drag and downforce, so it composes with the
existing physics instead of fighting it).

A lateral **body force in a fixed world direction**, so on a windy stage the car is
blown off line and has to be steered against — not a drag term that turns with the car.
Because the heading is world-fixed, a broadside car catches more of it than a nose-on
one (`crosswind_nose_on_fraction` sets how much still acts head-on). That exposure
factor is deliberately a constant: there is **no shelter/occlusion model** (open ground
vs. tree cover). Possible future work, but it needs a cheap way to know cover — do not
build a new occlusion system for it.

### Determinism — the load-bearing property

The force is a **pure function of distance along the stage and the event seed**
(`Crosswind.force_at` / `magnitude_at`): never `randf()`, never the clock or a frame
count, and no `RandomNumberGenerator` state carried between ticks (phases come from an
integer hash of `(seed, octave)`, so evaluation order cannot matter). Two runs of the
same stage therefore meet the identical gust at the identical point on the road.

Why it matters (the original global leaderboards are deleted, but the reasoning
stands): keying on *distance* rather than time makes gusts **learnable** — the same
gust waits in the same place every attempt — which is fairer play, and every run of
the same stage meeting the identical gust keeps stage target times honest against
the pace line they are computed from. Distance comes from the car's own odometer (`car.gd` → `_wind_odometer`).

The gust profile is `strength + gust × (normalised sum of `OCTAVES` layered sines)`,
so it is smooth (a gust builds and eases rather than snapping) and provably bounded to
`strength ± gust`.

### Opting in, and the zero-cost default

Nothing here ever tests a weather id by name. A condition opts in by carrying a
**`"wind"` block** in its `WeatherLibrary` entry, naming the GameConfig fields that
supply strength / gust / direction (per the project rule the table names fields, never
numbers). `Crosswind.wind_params(cfg)` returns `{}` for any condition without one —
dry, rain, fog, everything non-storm — and the car then applies nothing.

`car.gd` memoises that resolution the same way `Drivetrain` memoises `_weather_mu`:
re-read only when `cfg.weather` or the config object changes. **On a non-storm stage
the per-tick cost is two comparisons and a bool test** — no dictionary lookup, no
allocation, no force. Wind never reaches `TrackGenParams` or the track cache; it is not
a shape determinant.

Tests: `tests/headless/test_crosswind.gd` (determinism incl. order-independence,
distance variation, monotonicity in strength, the `strength ± gust` bound, and "no wind
block ⇒ no wind").

## Suspension

**Rust: dampers by era and bump stops.** `damping_ratio` in `config/catalogue/cars.json` (old cars low, modern high) replaces the
recorded dampers in `Car::spawn`: ratio x √rate, x0.8 compression and x1.2 rebound. `bump_stop_start` / `bump_stop_rate` add a
squared push near full compression (`vehicle.rs` `bump_force`). Rust's `hidden_bump_travel` only affects drawing: the car setup
dumps already include 0.15 m of it. The next paragraph describes Godot.

Springs configured from `suspension_stiffness` / `suspension_travel`. Damping is
derived in `config::Config`: compression = √rate (critically damped), rebound =
1.5× compression. Per-wheel normal force is computed in
`Drivetrain.wheel_normal_force()`.

**Per-axle spring rates.** The authored `suspension_stiffness` is the car's
*overall* rate; the front/rear rates are not authored but **split from it by the
weight distribution** — `GameConfig.axle_stiffness(front)` returns
`suspension_stiffness × 2 × axle_weight_fraction` (the ×2 keeps the two-axle mean
at the base rate, so a 50/50 car gets the base rate on both). Because static
compression is `load / rate` and both scale with the axle's weight fraction, the
compression works out **equal front and rear** (`≈ g/(4·rate)`, independent of
distribution) — so a nose-heavy car sits **level** instead of drooping onto its
heavy end. Dampers are re-derived per axle from the resolved rate. This is the
partner to the per-car centre of mass (see "Weight distribution"): `weight_front`
drives both.

`suspension_travel` doubles as the wheel raycast / rest length, so a shorter
travel also lowers ride height. Optional `suspension_travel_front` /
`suspension_travel_rear` overrides (0 = inherit `suspension_travel`) let a body run
a longer front or rear stroke for rake / wheel-well fit; `axle_travel(front)`
resolves them per wheel.

**Hidden bump travel.** `game.toml` `hidden_bump_travel` gives every car extra
compression stroke that never shows. `_relocate_wheels` raises each wheel mount that far
above its scene position, and `_apply_suspension` adds the same amount
(`Car.hidden_travel(wheel)`) to `suspension_travel` and `wheel_rest_length`. The car gets
about that much more stroke before a hard hit bottoms it out, while the body settles
only ~11% of the extra travel higher (≈1.7 cm at 0.15 m). The tyre visual is clamped at
the scene mount (`Car.visible_bump_y`, applied in `Drivetrain._update_visuals`), so it never
rises into the arch. Covered by `test_hidden_bump_travel.gd`. These values are all **per-car**: each `CarLibrary` entry
carries its own `suspension_travel` + `suspension_stiffness` (+ optional per-axle
travel), overlaid onto the live config by `car.gd`'s `apply_car()` and pushed onto
each wheel per axle via `_apply_suspension()` (dampers re-derived; the standalone
`_sync_suspension_to_wheels()` re-pushes after an upgrade mutates the rate). Soft &
tall roadster/muscle (MX-5, Charger) vs stiff & low supercars (911, Viper,
XJS). The `scripts/game_config.gd` values are the baseline/fallback.

### Suspension geometry (Rust, December 2026)

Full write-up, screenshots and edge cases: [suspension-geometry.md](suspension-geometry.md).

Each axle can carry authored geometry (`caster_deg`, `kingpin_deg`, `scrub_radius_m`, `mech_trail_m`, `static_camber_deg`, `static_toe_deg`, and the curves `bump_steer_deg_per_m` / `camber_gain_deg_per_m` / `caster_gain_deg_per_m` with `_m2` quadratic terms, each as `<key>_front` / `<key>_rear` in `config/catalogue/cars.json`, defaults in `config/game.toml`). All 0 = **neutral**: the wheel heading is exactly the rack angle (bit for bit), so a car without geometry drives and draws as before. One pure function, `engine_sim::geometry::wheel_frame`, turns (travel from ride height, rack angle) into the wheel's heading, camber, hub offset and steering axis, and both the physics (`Car::physics_process` builds `WheelIn.steering` from it) and the drawn wheel (`game::car_visual::wheel_poses`) call it, so they cannot disagree. Travel is measured from **ride height** (`WheelParams::travel_from_ride`; the static compression is the axle's weight share over the spring's rate, worked out in `Car::spawn`), so authored static values hold when the car stands still. The strut itself is still a straight line (`vehicle.rs`): geometry changes the wheel's angles and the drawn hub, not where the ray casts from. The hub offset from scrub and trail is visual only.

`Car::rack` (`RackReadout`, filled by `read_rack` each tick, not snapshotted) is the tyre force about each steered wheel's steering axis: mechanical trail and scrub from the geometry plus `tire_pneumatic_trail_m` fading as the tyre reaches its limit. It is the signal a force-feedback wheel would play (`todo/2026-12-10-steering-wheel-ffb.md`).

### The mount a compression is measured from (`Car.wheel_mount`)

`VehicleBody3D` **repaints `wheel.position` every physics step** with the connection point
plus the current suspension travel, so a settled wheel reads about one travel *lower* than
where it is actually mounted. Anything that needs the mount must therefore read
`Car.wheel_mount(wheel)` — the authored mount, recorded in `_ready()` before physics ever
runs and re-recorded by `_relocate_wheels()` for each car spec — and never the live
`wheel.position`.

Two consumers depend on it, and BOTH run on every drivetrain rebuild:

- `Drivetrain._init` seeds `hardpoints` from it; `wheel_normal_force()` measures suspension
  compression against that hardpoint, and every tyre force scales with the resulting load.
- `Car._recompute_axles()` averages it into `_front_axle` / `_rear_axle`, the points the
  per-axle **downforce** is applied at (so a drifted mount would quietly change the car's
  aero pitch lever as well as its grip).

`Car.wheel_mount()` **has no silent fallback**: a wheel with no recorded mount `push_error`s
rather than quietly substituting the drifting live transform, because a plausible-looking
wrong number is precisely how the original bug behaved. `_ready()` records the mount as the
FIRST thing it does per wheel, before anything that resolves an axle (`_apply_suspension` →
`_wheel_is_front`) can read it.

### Rebuild only at fielding time

`Car._rebuild_drivetrain()` is legal at **fielding time only** (`apply_car`, `_apply_engine_swap`): it
constructs a fresh `Drivetrain` + `EngineSim`, re-captures wheel geometry, re-resolves terrain and
recomputes the axle midpoints. On a running car that would re-capture drifted wheel geometry AND
discard the car's revs, gear, boost, nitrous tank, wheel spin and mirrored gearbox mode. A live
change goes through `Car.retune()`, which only re-derives config fields read each physics step.

`_rebuild_drivetrain` carries a debug-build **tripwire**
(`_assert_wheel_geometry_is_fresh`): it `push_error`s when a rebuild happens on a body that
has simulated (`_has_simulated`, set in `_integrate_forces`) *and* whose wheel transforms have
actually drifted from their mounts. It stays silent for every legitimate caller — a
fielding-time build has not simulated, and `apply_car` relocates the wheels back onto their
mounts immediately beforehand — so if it ever fires, someone has reintroduced the hazard.

**The bug this fixed:** a drivetrain rebuilt on a car that had been standing still
captured `wheel.position`, i.e. the *drifted* transform, so the rebuilt drivetrain measured
compression from a mount a whole travel too low and over-reported EVERY wheel's normal force
by ~60%. `_recompute_axles()` read the live position the same way, so the downforce points
drifted too; both now read `wheel_mount()`.

## Weight distribution (centre of mass)

Each `CarLibrary` entry carries a real `weight_front` — the car's published static
front-axle weight fraction (0.50 = 50/50, >0.5 nose-heavy, <0.5 tail-heavy).
`apply_car()` switches the body to `CENTER_OF_MASS_MODE_CUSTOM` and places the CoM
along the wheelbase: for static balance the CoM sits behind the front axle by
`wheelbase × rear_fraction`, so from the wheelbase-centred body origin (front axle at
−Z, rear at +Z) the offset is `center_of_mass.z = wheelbase × (rear_frac − 0.5)`
(+Z = rearward). Only the front/rear split is authored per car; the CoM **height** is
global, from `game.toml` `com_height` (−0.25 m, i.e. below the body origin).

### CoG height and the rollover threshold

The height matters because the roll lever a tyre force acts through is the vertical
CoM-to-contact-patch distance (see `wheel_roll_influence` below), which sets the static
rollover threshold `track / (2 × CoG height)`. A real car slides before it tips because
that lands at ~1.4 g while its tyres only make ~1 g. The body origin sits high —
the body origin sits ~1 m above the ground with the wheels fully drooped (shipped 0.6 m suspension travel), ~0.75 m
settled — so leaving the CoM at `y = 0` gave a ~0.8–0.9 g threshold against 1.21–1.6 m
authored tracks, and cars tipped over as soon as grip rose. `com_height` lowers it to a
real car's ~0.5 m and restores the margin. This is the reason the shipped
`wheel_roll_influence` is **1** (the physical setting — tyre forces act at the contact
patch); the `0.1` script default is a legacy arcade fudge that faked rollover-immunity
by pretending the tyres pushed at hub height, and is only needed when the CoG is too
high. Note the two knobs are not orthogonal below 1: `com_height` is applied outside the
`wheel_roll_influence` scaling, so at a low influence an over-lowered CoM can drive the
lever through zero and make the car lean *into* corners. At `influence = 1` they compose
correctly. Shortening `suspension_travel` also lowers the CoG, since it is most of what
jacks the body up. A per-car CoG height (a `CarLibrary` field) would be the next step if
tall vans should roll more than low coupes.

This is **not cosmetic**: `Drivetrain.wheel_normal_force()` derives each wheel's grip
from its actual suspension compression, and the suspension settles around wherever the
CoM sits — so a rearward CoM compresses the rear springs more, loads the rear tyres
more, and shifts the car toward oversteer (and vice-versa). The transient effects (dive
/ squat / roll load-transfer) are deliberately muted by the low `wheel_roll_influence`;
the static front/rear balance comes through regardless. Nose-heavy FWD (Focus, Twingo)
and nose-heavy front-engine GT (XJS) vs tail-heavy mid-engine (Acty) vs
near-50/50 (MX-5, Viper).

**Recompute on engine swap.** [engine-swap.md](engine-swap.md) lets a player move an
engine from one owned car to another. `car.gd`'s `_apply_engine_swap` treats the
engine as an independent point mass at the car's `engine_pos` (a `CarLibrary` field —
the ENGINE's own front-weight fraction, distinct from the car's overall `weight_front`)
and re-derives both `mass` and `weight_front` from the authored baseline via
`EngineSwap.recompute_mass` / `EngineSwap.recompute_weight_front`, then re-applies the
same `center_of_mass.z = wheelbase × (0.5 − weight_front)` formula above with the new
`weight_front`. This runs before the upgrade/tuning steps and before the suspension
re-sync, so a swapped-in heavy V8 (or a lightweight rear-engined flat-6) shifts the
car's static balance — and hence its suspension load split and handling bias — exactly
like a different authored `weight_front` would.

## Damage effects

`car.gd` owns a `DamageModel` (see [damage.md](damage.md)) that degrades the car
as its HP falls. Two effects fold into the per-step loop above: physically **bent
wheels** (per-wheel toe on `VehicleWheel3D.steering`, step 3) and an **engine
misfire** — `car.gd` feeds the damage fraction to `engine.misfire_level` (step 6)
and `EngineSim` cuts fuel in stumbling bursts. Both are 0 at full HP. `car.gd` also
enables contact monitoring and reads obstacle-contact impulses in
`_integrate_forces` to drain HP.

## Control source (player / locked / scripted)

`_physics_process` reads its throttle / steer / handbrake from one of three sources:
- **Player** (default) — global `Input` actions.
- **Locked** (`controls_locked`, set by `LevelView` while the level loads or a menu owns
  the input) — input neutralised and the handbrake forced, so the car holds fully still
  while the rest of the sim (suspension, drag, camera) keeps running.
- **Scripted** (`ai_controlled`) — the car ignores `Input` and drives from
  `ai_throttle` / `ai_steer` / `ai_handbrake` (same axes/sign as the player inputs).
  Used for the start-line (deleted with the free-roam pivot) queue cars, which run full physics (real
  suspension load) under script while axis-locked to a straight line. Discrete actions
  (shift / mode / reset) are ignored when locked or scripted.

A lighter **handbrake-only hold** (`handbrake_locked`) forces the handbrake while leaving
driver input fully live, so the player can rev the engine (a held handbrake opens the
clutch in [`Engine.step`](engine-and-transmission.md)) and steer. Nothing in the game sets
it since the stage countdown was deleted; the tests still use it as a hold.

Regardless of source, a car that is fully braked (handbrake **or** the low-speed
parking brake) and below `game.toml` `handbrake_lock_speed` gets a **static-friction
hold** — `_apply_parking_hold` anchors it to the spot it stopped on and ties it there
with a **damped spring** (`parking_hold_stiffness` / `parking_hold_damping`, both in
acceleration terms so they are mass-independent), clamped to `parking_hold_grip · m · g`.
The anchor is taken on the first engaged tick and dropped the moment the hold
disengages; when the clamp is reached (a very steep grade, or a shove) the car slides
and the anchor follows `parking_hold_slack` behind it, so no unbounded slack builds up.
The hold anchors **heading as well as position** (`_apply_heading_hold`): the yaw the
car was facing on the first engaged tick, sprung back with a **critically damped**
term whose damping is derived as `2·√k` from `parking_hold_stiffness` rather than
authored, so the heading half can never be tuned into a wobble. Without it the
positional anchor left rotation completely free, and anything that turned a held car
— a kerb, a steering input during the countdown, an uneven surface — left it turned:
measured at **16.6° of drift in two seconds** from one nudge, which is how a car could
be pointing the wrong way by the time the 3·2·1 reached GO.

**A body with no yaw freedom is skipped, and this is load-bearing.** The heading term
needs the yaw inertia, which it gets by inverting `get_inverse_inertia_tensor()` — and
that tensor is SINGULAR whenever the body cannot yaw: `axis_lock_angular_y` zeroes that
axis, and a frozen body zeroes all three. Inverting it trips Godot's
`Condition "det == 0" is true` in `Basis::invert`, which returns a garbage basis that
then goes straight into `apply_torque` and corrupts the physics state. So
`_apply_heading_hold` bails when the tensor's determinant is EXACTLY zero — mirroring
the engine's own condition, so it fires precisely when inverting would fail. Which is
also the correct behaviour, since a car that cannot yaw has no heading to hold.
(`is_zero_approx` is wrong here: its 1e-6 epsilon swallows the legitimately tiny
determinant of a real car's inverse inertia tensor — entries ~1e-3 for a ~1000 kg car,
so det ~1e-9 — which disables the hold for every car.)

That was not hypothetical. `start_line.gd::_stage_player` sets `axis_lock_angular_y`
while the grid rolls up, so **every career start** hit it on every physics frame. The
corrupted transform left the car pinned at the world origin for the entire stage, and
the chase camera — which follows the car — sat below the terrain rendering a flat grey
screen; the symptom reported from an Android build was "the cars on the start line are
all inside each other and pressing play shows pure grey". Regression:
`test_car.gd::test_heading_hold_survives_a_locked_yaw_axis`, which asserts the car's
transform and velocities stay FINITE with yaw locked (a garbage basis shows up as
NaN/INF) — it fails without the guard.

This is needed because the tire model's longitudinal force fades to zero as slip does
(`_tire_force` caps it at `|slip|·m/h`), so at creep speed gravity's slope component
would otherwise win and the car would dribble downhill. The hold behaves like real
stiction: it pins the car on any sane grade (a centimetre or so of slack) but a
wall-steep slope still slides, and — unlike the old `freeze` hack — the car stays a
**live rigid body** (no snap on release, still collidable). This keeps a settling
start-line (deleted with the free-roam pivot) queue car from creeping into the car ahead and holds the
player put during the countdown (`handbrake_locked` forces the handbrake).

> **Why a spring and not a velocity cancel** (the countdown-vibration fix — don't
> regress it). The hold used to be `F = -m·v_h/dt` sized off the **previous** tick's
> velocity: "erase whatever velocity the car had". That has no position feedback and
> always runs a tick behind the disturbance, so every tick it wiped last tick's velocity
> while the grade/drivetrain added a fresh `a·dt` — a held car therefore lurched along at
> a steady `v ≈ a·dt` **forever** (measured: ~3 cm/s under an ~12° grade's worth of pull),
> which is exactly the countdown "vibration + sideways creep". It also double-counted the
> pinned tires' own friction (both cancel the same velocity in the same step), so the body
> could overshoot through zero and ring, and the `μ·m·g` clip rectified that ringing into
> yet more drift. The anchored spring fixes both: it corrects **displacement**, so the
> resting offset is bounded (`≈ a / parking_hold_stiffness`), and its per-tick authority is
> `k·offset·dt² ≪ offset`, so it converges instead of oscillating. It also leaves the
> chassis's own roll/pitch sway alone — a velocity cancel stiffened the body and killed
> body roll dead. Regression test: `test_held_car_stays_put_under_steady_disturbance`
> in `tests/headless/test_car.gd` (it fails on the old velocity-cancel hold).

## Braking summary

| Input | Torque | Target |
|-------|--------|--------|
| S (foot brake) | `brake_torque` (300) per axle, split front/rear by the car's `brake_bias` | all 4 wheels |
| Space (handbrake) | `handbrake_torque` (400) | rear axle only (drift) |
| Auto parking | `brake_torque` | all 4 below ~2 m/s |

## Tests

`tests/headless/test_car.gd` (launch, speed, steering, reset),
`tests/headless/test_crosswind.gd` (the storm wind profile + its determinism).

## Related config

`mass`, `drag_coefficient`, `downforce_front/rear`, `steer_*`,
`spin_assist_accel`, `spin_assist_angle`, `level_assist_torque`,
`level_assist_grounded`,
`crosswind_gust_wavelength_m`, `crosswind_nose_on_fraction`,
`suspension_*`, `brake_torque`, `handbrake_torque`. See
[configuration.md](configuration.md).


## Deep-snow drag

`car.gd._apply_deep_snow_drag`, applied next to the lake soft hazard in `_apply_aero`.
A linear drag on the chassis while off-road, feathered by the terrain's road weight so it
ramps in across the same band the visual snow is drawn rising — the bog appears exactly
where the snow does.

Deliberately separate from the snow region's low grip: low μ makes the car **slide**, this
makes it **bog**, and neither alone reads as deep snow. `cfg.deep_snow_drag` is `0.0`
outside the Alps, so elsewhere it costs one float compare. Player-only — no drag term
exists in the lap-time model and a rival never leaves the road. See
[snow-region.md](snow-region.md).

## Snapshot

`car.gd` → `snapshot()` returns every piece of per-tick car state (pose, velocities, sleeping, steering, mass,
parking-hold anchor, reset/impact counters, crosswind odometer, locks, each wheel's contact by name,
`last_contacts`, then `drivetrain.snapshot()` and `damage.snapshot()`) as JSON-safe plain values, for the
replay traces and a future port to restore. `last_contacts` is only filled while `record_contacts` is on
(`_record_contacts`), so normal play allocates nothing. Tests: `tests/headless/test_car_snapshot.gd`.

**Braking grip:** `brake_grip_mult` (default 1) multiplies a tyre's force along the wheel while the brake pedal is down and the wheel turns slower than the ground (`Drivetrain::tire_force`). The run's Brakes upgrade raises it.
