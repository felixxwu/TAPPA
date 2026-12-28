# Code notes: `crates/engine_sim`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/engine_sim/src/drivetrain.rs`

- `(module)`: Wheel spin states, ABS and the combined-slip tyre forces, with no physics world behind it. A `Chassis` and per-wheel `WheelIn`s go in (the body state and wheel raycasts `crates/physics/src/car.rs` → `Car::physics_process` gathers); the forces to apply come out.
- `DrivetrainConfig`: The slice of `config::Config` the drivetrain reads. `weather`, `deep_snow_depth_m` and `global_grip_mult` are live values that change mid-drive.
- `brake_grip_mult`: Tyre grip along the wheel while the brake pedal is down, against its grip otherwise.
- `weather_grip`: `WeatherLibrary.grip_mult` per condition id; an id missing here (or dry) is 1.0.
- `low_speed_grip_boost_rev_start`: A config without this key ramps from zero revs.
- `WheelSpec`: A wheel's fixed properties: its rest-pose mount and the suspension numbers `wheel_normal_force` reads.
- `WheelIn`: What a wheel's raycast reported this tick, plus its steering yaw and lean from `geometry::wheel_frame`.
- `lean`: The tyre's lean off the ground in radians, positive towards the car's right (its `side` axis); 0 for an upright tyre.
- `sprung_mass`: The mass the springs were made for: the car without cargo.
- `WheelContact`: One wheel's context for a tick: chassis-derived values fixed across the spin substeps, and what the substeps accumulate.
- `lean`: Lean off the ground, radians, positive towards `side`.
- `forces`: `(force, offset from the chassis origin)` in the order `car.apply_force` was called: longitudinal then lateral, per live contact.
- `Scratch`, `Drivetrain::out`: Buffers `step` refills every tick, so driving never allocates (`crates/physics/tests/no_alloc.rs`). `step` returns a borrow of `out`; clone it to keep it past the next step.
- `grip_force`: The most sideways force all the tyres on the ground can make right now, in newtons: what caps how fast the car can turn.
- `front_turn_for`: How far to turn the front wheels from where they point now to make the yaw torque wanted. In reverse the torque from a wheel angle flips, so the search runs mirrored.
- `FrontAim::torque`: The front yaw torque that was asked for, before it is cut to what the tyres can reach.
- `YawWant::Share`: Part of the strongest torque available that way, measured from wheels pointing along their travel.
- `front_yaw_torque`: Keeps each wheel's slip along itself as the angle changes, because its engine or brake torque does not change with the angle. Holding the wheel's speed instead made braked wheels look as if full lock would grip.
- `steady_slip`: The slip along the wheel smoothed over `SLIP_SETTLE_S`, so ABS pulses do not shake the steering.
- `YAW_REACH`: The share of the strongest torque the steering settles for; the rest costs much more angle, and so speed.
- `slip_push`: A tyre's combined slip and its push along and across the wheel, as a share of its grip.
- `tire_force`: A leaning tyre pushes sideways towards its lean, as if it carried a little extra lateral slip; the push is also let past the "stop the slide in one tick" cap below, which would otherwise zero it at no sideslip.
- `tire_force`: Never push sideways harder than stops the slide in one tick, or a parked car shakes; half, as a push at the ground also rolls the car.
- `surface_params`: The memoised weather μ times the global grip multiplier, re-resolved only when either changes.
- `rotated`: Uses the `libm` crate's `sinf`/`cosf`, not the platform's, which differ by an ulp on some angles, so every platform computes the same forces.
- `prime_contact_slip`: The chassis-derived half of a contact's slip state, resolved once per tick; `tire_force` needs it filled first.
- `engine_config_from_json`: An `EngineConfig` from a `config::Config` dump; a field the dump lacks panics by name.

## `crates/engine_sim/src/engine.rs`

- `torque_fraction`: The share of peak torque the engine makes at `at_rpm`: rising to 1 at `peak_rpm`, falling to 0.7 at the redline, none past it.
- `peak_power_share`: Peak power as a share of peak torque × redline: where torque × rpm is greatest on the curve above.

## `crates/engine_sim/src/geometry.rs`

- `(module)`: Suspension geometry: where a wheel points and sits for a given suspension travel and rack angle. One pure function, [`wheel_frame`], is used by BOTH the physics (the tyre's heading) and the renderer (the drawn wheel pose), so what is drawn can never disagree with what the tyre does. Every number defaults to 0; an all-zero [`AxleGeometry`] is *neutral* and gives back exactly the rack angle with no camber and no hub offset, so a car without authored geometry steers by the plain rack angle. Conventions (the car's own frame, as the physics and the renderer use it): +X right, +Y up, -Z forward. `side` is +1 for a right wheel and -1 for a left one. A positive rack angle turns the nose to the left (rotation about +Y). Toe is positive when toed *in*; camber is positive when the top of the tyre leans *out*; caster is positive when the steering axis leans back at the top; kingpin is positive when it leans in at the top; scrub radius is positive when the axis meets the ground inboard of the tyre centre. Compression `x` is `rest_length - suspension_length` in metres (positive = bumped).
- `mounted`: Solves the axle's mounting points, after which the table replaces the three curves. `set` on a `_per_m` key drops the table, so `--rig-geometry` can still try a curve.
- `AxleGeometry`: One axle's authored geometry. Angles in degrees as authored; the curves are `a·x + b·x²` of compression `x` in metres.
- `grip_loss`: Grip lost per radian² of camber off the ground.
- `thrust`: Sideways slip added per radian of camber (towards the lean), as a share of the normalised lateral slip.
- `pneumatic_trail_m`: How far behind the mechanical trail the tyre's own pull sits at zero slip, in metres.
- `yaw`: The heading of the wheel about the car's up axis (rack angle, toe and bump steer together), radians, positive left.
- `camber`: Lean of the tyre relative to the car, radians, positive = top out.
- `hub_offset`: How far the hub moves from its rest mount because the wheel pivots about an axis that is not through its centre (car space).
- `axis_dir`: The steering axis direction (unit, pointing up the axis) in the car's frame.
- `trail_m`: Mechanical trail at this travel, metres (positive: the axis meets the ground ahead of the patch).
- `from_json`: The geometry of one axle read from the merged config (`<key>_front` or `<key>_rear`); missing keys are 0.
- `set`: Sets one authored number by its config key name (without the axle suffix); false when the name is unknown. Lets a test rig or lab try values.
- `is_neutral`: True when every number is 0: the frame is then exactly the rack angle.
- `wheel_frame`: The wheel's frame for suspension compression `x` (metres, positive = bumped) and rack angle `rack` (radians, positive left). `side` is +1 right, -1 left; `wheel_radius` turns a caster change into a trail change; `steered` is whether this wheel turns with the rack.
- `wheel_frame`: Toe in turns a right wheel's nose left (positive yaw) and a left wheel's nose right; bump steer adds to it.
- `wheel_frame`: Positive caster: the outside wheel of a left turn (right wheel) leans in; the inside wheel leans out.
- `wheel_frame`: The axis leans back by caster and in by kingpin at the top.
- `wheel_frame`: Mechanical trail grows with the caster change: the axis foot slides forward by radius·(tan c − tan c0).
- `wheel_frame`: The axis meets the ground `scrub` inboard and `trail` ahead of the patch. The hub, relative to that point, swings round it by the rack angle.
- `MAX_LEAN`: The most a tyre is ever treated as leaning off the ground, radians (about 34 degrees). A tyre on its side wall or a car on its roof is no longer a cambered tyre, and an unbounded angle would let `tire_camber_grip_loss` take all of its grip.
- `ground_camber`: The lean of a tyre off the ground, radians, positive = top out: its lean on the car, minus how far the ground tilts under the car. `normal_local` is the contact normal in the car's frame. Always within `±MAX_LEAN`, and finite for a car upside down.
- `ground_camber`: The tilt is measured against the car's up axis whichever way up it is, so a roof-down car reads as a steep tilt, not as ±180 degrees.

## `crates/engine_sim/src/linkage.rs`

- `Mounts`: Body-side points. `TravelTable::solve` takes x from the car's middle and shifts it to the hub.
- `Upright`: Wheel-side ball joints, relative to the hub. For a strut the upper one is replaced by the strut top, because the strut is the steering axis.
- `Solver::gaps`: Six numbers that are all zero when every arm has its own length and the hub is at the wanted height. A strut swaps the two upper arms for "the strut top stays on the upright's line".
- `Solver::settle`: Newton's method from the last solved height, so each step starts close. It gives up when the arms cannot reach, and the table then holds the last good angle.
- `TravelTable::reach`: The travel the arms cover, cut at the bump stop.

## `crates/engine_sim/src/tire.rs`

- `low_speed_grip_boost`: Extra grip for pulling away: `boost_max` at a standstill with the engine at its limit (`rev` 1), fading to none by `boost_kmh` or at `rev_start` revs and below.
- `surface_mult`: The product of the fitted tyre's snow and tarmac multipliers, each feathered by how much of its surface the contact is on.
