# Car Physics & Control

**Source:** `crates/physics/src/car.rs` (`Car`: input, chassis forces, steering, assists, reset,
snapshot), `crates/physics/src/vehicle.rs` (the suspension), `crates/config/src/car.rs` (the car's
geometry from its catalogue entry: `apply_car`, `hull_points`, `wheels`, `body`),
`crates/engine_sim` (tyres, drivetrain, engine: [drivetrain-and-tires.md](drivetrain-and-tires.md)).

**Tests:** `crates/physics/tests/car_behaviour.rs` (synthetic cars on flat ground: driving,
steering, assists, aero, crosswind, deep snow, geometry, snapshot), `crates/physics/src/car.rs`
`raised_floor_tests`, `crates/physics/src/vehicle.rs` unit tests, `crates/physics/tests/no_alloc.rs`
(a tick never allocates), `crates/config/tests/config.rs`.

The car is one Jolt rigid body with Godot's `VehicleBody3D` suspension rebuilt on top
(`vehicle.rs`: ray casts, springs, dampers), whose own tyre friction is unused: every tyre force
comes from `engine_sim::drivetrain`. `Car` owns input handling, the chassis-level forces (drag,
downforce, crosswind, deep snow), steering and the assists, and the reset.

## One tick (`Car::tick`)

`physics_process` (forces queued before the step) → the Jolt step → `after_step` (pending reset,
tree felling, impact damage, regen, thermal, then the suspension sync). `physics_process`:

1. Captures `approach_velocity` (the pre-solve velocity that impact damage and tree felling read:
   after the solver a head-on hit's velocity is near zero).
2. **Pedals** (`resolve_drive_inputs`). With the automatic gearbox (`engine.auto`, the default
   setting) `Engine::select_forward` / `select_reverse` pick the gear, braking first while the car
   moves the other way, and `update_auto` shifts. The brake pedal brakes as hard as it is pressed,
   while the throttle brakes fully until a car rolling backwards has stopped. Throttle and brake held together drive
   forward with the brake on, so a car whose engine beats its rear brakes does a burnout (the
   parking hold stays off while there is drive). Below 2 m/s with no pedal the brakes go on. A manual box (`engine.auto = false`) shifts on its own keys (`shift_up` / `shift_down`); the throttle drives whichever gear is selected (reverse included) and the brake pedal brakes.
3. **Parking hold** (below).
4. Damage feeds the engine: `misfire_level` and the rev cap ([damage.md](damage.md)).
5. **Tyres:** `Drivetrain::step` with each wheel's contact, steered heading and camber lean (from
   the suspension geometry), returning a force per wheel, applied at its contact.
6. `read_rack`, aero (`apply_aero`: drag, rolling resistance, deep snow, downforce, crosswind),
   steering (`update_steering`), spin protection, level assist, `read_yaw`.

## Hitbox

`config::car::hull_points` returns 16 points: the 8 top-view corners of a box with its four
vertical corners cut off (an elongated octagon), clockwise from the front right (-z is forward),
each as top then bottom. The cut is the same inset on width and length,
`body.x × hitbox_chamfer_fraction`, so the corners are 45°; the bounding extents stay those of the
body box. The wheels are separate ray casts, so the hull only meets obstacles and feeds impact
damage: chamfered corners make a glancing hit deflect along the obstacle instead of snagging.

**Raised collision floor** (`raised_floor`). The body collides with a copy of the hull whose
underside is lifted to `hull_floor_clearance_m` above where the ground is when the highest wheel
is fully bumped, never closer than `HULL_MIN_THICKNESS_M` to the top. Mass, centre of mass and
inertia still come from the authored hull (`World::set_mass_from`), so handling is unchanged; a
landing that bottoms the suspension hits on tyres and bump stops, not the floor.

**Height for landings** (`stretched_up`). That leaves a hull only 0.1 m thick, and Jolt lets a hull
through a height map once its middle is below the surface, so a car landing on its roof or a corner
fell out of the world (until `recovery_void_depth_m` put it back). The colliding hull's top is
therefore raised to `HULL_LANDING_HEIGHT_M` above its floor, still inside the drawn body. On the
Hafren level every roof, corner, side and wheel landing at up to 10 m/s downward then holds;
reckless driving there reached about 11 m/s. From 12 m/s up a few still go through.

## Steering (`update_steering`)

Steering asks for a **turn rate**, not a wheel angle. The input is a share of the fastest turn grip
allows (`Drivetrain::grip_force` over mass over speed, so downforce counts, times
`yaw_rate_scale`), plus a turn that brings the nose back toward the direction of travel (the
chassis slip angle). The gap between that and the measured turn becomes a yaw torque, and the tyre
model says which wheel angle makes it:

- **Torque wanted** = `yaw_hold_gain × yaw inertia × (wanted − measured turn) / YAW_CLOSE_S`, less the
  yaw torque the rear tyres are making, so the fronts supply what the rears don't. It is re-measured
  every tick, so nothing winds up. With the stick centred this countersteers a spinning or sliding
  car until it points where it is going.
- **Wheel angle** (`Drivetrain::front_turn_for`): searches the angles up to 90° either side of the front
  axle's own direction of travel for the strongest left and right torque, then for the angle
  between them that makes the torque wanted. It uses the same force law as the tyres
  (`slip_push`), with each wheel's measured slip along itself, smoothed over `SLIP_SETTLE_S`
  (`WheelContact::steady_slip`) so ABS pulses and gear changes don't shake the wheels.
- **Out of reach**, it stops at `YAW_REACH` of the strongest torque: the last few percent cost a lot of
  angle, and so speed. For a rolling tyre that is just short of its peak-grip angle. A spinning
  front tyre pushes the way it points, so its best angle is much further into the corner: that is
  what keeps throttle from snapping a sliding FWD or AWD car straight. An FWD car's undriven rears
  still straighten it in the end.
- `yaw_rate_scale` sets how far a held stick can rotate the car. The wheels hold the car to the
  turn rate asked for, so RWD power slides grow with this value.
- The nose-back-to-travel part only counts near a centred stick: it fades out by a stick share of
  `yaw_straighten_until` (0 = always on), so holding steer can hold a big drift angle.
- `input` is not the raw stick but `Car::steer_request`, easing toward it at `steer_request_rate`
  per second (0 = at once), so a key's full lock asks for the turn over a moment.
- **At low speed** (below `tire_norm_floor`) the target blends toward `input × steer_limit`, so the
  wheels still reach full lock at a standstill and centre when released. Airborne (or no front
  grip), the wheels follow the raw input.
- **Rate limits:** `steer_speed` when winding lock on; `counter_steer_speed_fwd/rwd/awd` (by drive
  mode) when winding it off or crossing the null, measured from the null, not the centre.
  `steer_limit` is the mechanical stop.
- **Damage toe** rides on top of the angle (`apply_wheel_steering`), and the tyres measure in that
  toed frame, so the steering holds a bent car straight with the wheels visibly off centre.

Throttle and brake reach the tyres unscaled, so steering under power on a FWD/AWD car understeers
through the tyre model's own friction ellipse (the wheels turn in further, but there is less grip to share), and braking hard while turning with ABS off
(`abs_enabled`) locks the fronts.

The **steering assist** (Settings → Display, profile setting `steer_assist`, on by default;
`game::tick::steer_assist_on` copies it onto `Car::steer_assist` each tick) switches the yaw hold;
off, the input only picks a share of the yaw torque the front tyres can make. A racing wheel sets
`direct_steering`: the input is the wheel angle as a share of `steer_limit`, with nothing in
between ([wheel-input.md](wheel-input.md)).

**Yaw readout:** `Car::yaw` (`YawReadout`, filled by `read_yaw`) holds the driver's steering input
(-1 to 1, eased by `steer_request_rate` but before any assist) and, in N m about the centre of mass, the yaw torque the
steering asks the whole car for (front and rear tyres together, even when out of reach), what the
tyres make, and the spin assist's push, with a full scale of weight × half wheelbase. Asked is 0
with a racing wheel or no front tyre on the ground. The H overlay draws it
(`hud::chrome::paint_yaw`, `viewer --ui-shot=hud_yaw`), left turns to the left.

**Rack readout:** `Car::rack` (`RackReadout`, `read_rack`) is the tyres' twist on each steered
wheel about its steering axis: mechanical trail and scrub from the geometry plus
`tire_pneumatic_trail_m`, fading as the tyre reaches its limit. It is what a force-feedback wheel
would play.

## Assists

- **Spin protection** (`apply_spin_protection`; `spin_assist_accel`, `spin_assist_angle`). Once the
  car has rotated further than `spin_assist_angle` from its travel, a corrective yaw acceleration
  (scaled by the car's yaw inertia, so heavy and light cars get the same help) pulls the nose back,
  ramping from 0 at the threshold to full at twice it, with a yaw-rate damping term
  (`SPIN_ASSIST_DAMPING`). Off while the handbrake is held, so deliberate drifts work, and below
  2 m/s of travel. With a steering wheel (`direct_steering`) it uses `spin_assist_accel_wheel` (0 = off)
  instead of `spin_assist_accel`.
- **Level assist** (`apply_level_assist`; `level_assist_torque`). A roll and pitch torque about
  `car_up × reference_up`, so it never yaws, growing with the tilt, with damping
  (`LEVEL_ASSIST_DAMPING`). Airborne (any wheel off the ground) it is full strength toward world
  up, a landing aid. With all four wheels down it is `× level_assist_grounded` toward the average
  contact normal: a cheap anti-roll bar that doesn't fight a cambered corner. It damps body attitude
  only and moves no load between wheels.

## Aero (`apply_aero`)

- **Drag:** `−v × |v| × drag_coefficient`, plus rolling resistance (`rolling_resistance` × weight ×
  the share of wheels down). The body has no linear damping; its angular damping is `ANGULAR_DAMP`.
- **Downforce:** `v² × downforce_front/rear` at the axle midpoints, along the car's down. Either may
  be negative (lift). Stock cars carry their own values from the catalogue; the aero kit and the
  Downforce upgrade add to them ([loot.md](loot.md)).
- **Crosswind** and **deep snow**, below.

## Crosswind

A lateral force in a **fixed world direction** (`apply_crosswind`), so the car is blown off line
and has to be steered against. A broadside car catches more of it than a nose-on one
(`crosswind_nose_on_fraction` is how much still acts head-on). There is no shelter model.

The force is a **pure function of distance driven and the seed** (`wind_magnitude`): three
layered sines (`crosswind_gust_wavelength_m`, halving), phases from an integer hash of
(seed, octave), so it is smooth, bounded to `strength ± gust`, and the same gust waits at the same
point on the road every attempt. Distance is the car's own odometer (`wind_odometer`), which only
counts while there is wind.

A weather condition opts in with a `"wind"` block in `config/catalogue/weather.json` naming the
config fields for strength, gust and direction; `Game::show_weather` sets `Car::wind` from it (no
block, no wind). No weather has one at present.

## Deep snow

`apply_deep_snow_drag`: a drag on each wheel off the road, at its contact, weighted by how far off
the road it is (`engine_sim::drivetrain::deep_snow_force`). `Game::set_snow` sets
`deep_snow_drag` to `level_snow_drag ×` the snow amount, so it is 0 without snow. Low grip makes the
car slide; this makes it bog. See [snow-region.md](snow-region.md).

## Suspension

The wheels come from `config::car` `wheels`: each axle's spring rate is `suspension_stiffness × 2 ×`
that axle's weight share, so static compression (load / rate) comes out equal front and rear and a
nose-heavy car sits level. `suspension_travel` (or `suspension_travel_front/rear` when set) is both
the stroke and the rest length. Every mount sits `hidden_bump_travel` higher with that much longer a
spring, so hard hits have more stroke; the drawn tyre is kept inside its arch
([suspension-visuals.md](suspension-visuals.md), "Wheels stay inside their arches").

Dampers: compression `√rate`, rebound `1.5 × √rate`, unless the car has a `damping_ratio`
(`config/catalogue/cars.json`, old cars low, modern high): then `ratio × √rate`, ×0.8 compression
and ×1.2 rebound (`Car::spawn`). `bump_stop_start` / `bump_stop_rate` add a push growing with the
square of how far into the last part of the travel the wheel is (`vehicle.rs` `bump_force`).

### Suspension geometry

Full write-up: [suspension-geometry.md](suspension-geometry.md). Each axle can carry authored
geometry (`caster_deg`, `kingpin_deg`, `scrub_radius_m`, `mech_trail_m`, `static_camber_deg`,
`static_toe_deg`, and the curves `bump_steer_deg_per_m` / `camber_gain_deg_per_m` /
`caster_gain_deg_per_m` with `_m2` quadratic terms, as `<key>_front` / `<key>_rear` in `cars.json`,
defaults in `config/game.toml`). All 0 is neutral: the wheel heading is exactly the rack angle. One
pure function, `engine_sim::geometry::wheel_frame`, turns (travel from ride height, rack angle)
into heading, camber, hub offset and steering axis, and both the physics and the drawn wheel
(`game::car_visual::wheel_poses`) call it. An axle with mounting points
(`suspension_mounts_front/rear`) takes its camber, caster and bump steer from the solved arms instead
of the curves (`engine_sim::linkage`), and a `leaf_axle` leans both wheels with the axle. Travel is measured from ride height
(`WheelParams::travel_from_ride`; the static compression is worked out in `Car::spawn`), so
authored static values hold standing still. The strut stays a straight line: geometry changes the
wheel's angles and the drawn hub, not where the ray casts from.

## Weight distribution

`config::car` `body` puts the centre of mass at `z = wheelbase × (0.5 − weight_front)` (+z is
rearward) and at height `com_height`, global for every car. The lever a tyre force acts through is
the height from the contact patch to the centre of mass (`wheel_roll_influence` 1 = forces at the
contact patch), which sets the rollover threshold `track / (2 × CoG height)`; `com_height` keeps
it near a real car's, so a car slides before it tips. Each wheel's grip comes from its actual
spring compression, so a rearward centre of mass loads the rear tyres more.

An engine swap recomputes `mass` and `weight_front` (`fitting::field` →
`world_systems/loot.rs` `recompute_mass` / `recompute_weight_front`, the engine as a point mass at
the car's `engine_pos`) before the body is built, so a heavy V8 shifts the balance like a different
authored `weight_front` would ([engine-swap.md](engine-swap.md)).

## Holding still (`apply_parking_hold`)

When the car is braked (handbrake, or full brake) below `handbrake_lock_speed` with three wheels
down, it is anchored to the spot it stopped on by a **damped spring**
(`parking_hold_stiffness` / `parking_hold_damping`, in acceleration terms so they are
mass-independent), capped at `parking_hold_grip × m × g`. At the cap (a very steep grade, a shove)
the car slides and the anchor follows `parking_hold_slack` behind. The tyre model's longitudinal
force fades to nothing with slip, so without this the car would creep downhill at walking pace.

A spring, not a velocity cancel: cancelling last tick's velocity has no position feedback and runs
a tick behind, so a held car crept along at `a × dt` forever and rang against the cap. The spring
corrects displacement, so the resting offset is bounded (about `a / stiffness`), and it leaves body
roll alone.

The hold also anchors **heading** (`apply_heading_hold`): the yaw on the first held tick, sprung back
critically damped (damping `2√k` from the same stiffness). It needs the yaw inertia, from inverting
the inverse inertia tensor; a body that cannot yaw has a singular tensor, so `add_angular_accel`
skips the torque when the determinant is exactly zero (an epsilon test would also skip real cars,
whose determinant is around 1e-9).

## Control source

- **Player** input arrives as a `CarInput` per tick (ten action strengths and the actions that went
  down this tick), from `Game::tick`.
- During a run's countdown the game passes only the throttle with the handbrake held, so the player
  can rev on the line (a held handbrake opens the clutch, [engine-and-transmission.md](engine-and-transmission.md));
  a wrecked or parked car gets idle input (`tick.rs`).
- `controls_locked` (input ignored, handbrake on) and `handbrake_locked` (handbrake forced, input
  live) exist on `Car` and in its snapshot; nothing in the game sets them, the tests do.

## Reset (`reset_to`)

Moves the body at once and again after the next step (`pending_reset`), and sets
`suppress_impact_frames` so the move doesn't read as a crash. Everything left over from the drive is
cleared: steering, parking anchor, tyre slip, wheel spin, brake lamp, readouts and the engine.

`Car::stop_driving`, `Drivetrain::reset` and `Engine::reset` name every field of their struct, either
to clear it or as `field: _` to keep it. A new field therefore doesn't compile until someone decides
which it is; don't shorten the list with `..`.

## Braking summary

| Input | Torque | Target |
|-------|--------|--------|
| Brake | `brake_torque`, split front/rear by `brake_bias_front` | all 4 wheels |
| Handbrake | `handbrake_torque` | rear axle only |
| Auto parking | full brake | all 4 below 2 m/s with no pedal |

`brake_grip_mult` (default 1) multiplies a tyre's force along the wheel while the brake is down and
the wheel turns slower than the ground (`Drivetrain::tire_force`); the run's Brakes upgrade raises it.

## Snapshot

`Car::snapshot` returns the car's per-tick state as JSON (pose, velocities, sleeping, steering,
mass, parking anchor, pending reset, impact suppression, wind odometer, locks, each wheel, recorded
contacts, then the drivetrain and damage snapshots); `restore.rs` reads it back.
`last_contacts` is only filled while `record_contacts` is on. Tests:
`snapshot_is_stable_and_round_trips_through_restore`, and `crates/game/tests/game.rs`, which
compares two runs tick by tick.

## Related config

`mass`, `drag_coefficient`, `rolling_resistance`, `downforce_front/rear`, `steer_*`,
`yaw_hold_gain`, `yaw_rate_scale`, `yaw_straighten_until`, `steer_request_rate`,
`spin_assist_accel`, `spin_assist_angle`, `level_assist_torque`, `level_assist_grounded`,
`crosswind_gust_wavelength_m`, `crosswind_nose_on_fraction`, `suspension_*`, `damping_ratio`,
`bump_stop_*`, `hidden_bump_travel`, `hull_floor_clearance_m`, `hitbox_chamfer_fraction`,
`com_height`, `parking_hold_*`, `handbrake_lock_speed`, `brake_torque`, `handbrake_torque`. See
[configuration.md](configuration.md).
