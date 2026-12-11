# Code notes: `crates/physics`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/physics/build.rs`

- `(top level)`: Compiles Jolt 5.4.0 (submodule at 036ea7b) and our shim into the crate.
- `main`: Same exclusion as Godot's jolt_physics build (godot 4.x thirdparty/jolt_physics): the ObjectStream serializer is left out, except SerializableObject.cpp which Jolt always needs. Jolt commit 036ea7b.
- `main`: Jolt needs a libc and libc++; wasm32-unknown-unknown has none, so compile against wasi-sdk's headers for its threaded target (shared memory, atomics) and link its libc/libc++ archives into the Rust module.
- `main`: Archives only contribute members that are referenced, so unused wasi imports stay out of the module.

## `crates/physics/src/bushes.rs`

- `BushField`: One bush layer of one cover tile, with the bushes the car was inside last tick (a bush fires once per entry).
- `drag_torque`: Signed yaw torque for a bush at `to_bush` from a car facing `forward`, turning the nose toward the bush.
- `step`: `BushField._timed_physics_process`: runs after the car's own physics process, before the step.
- `soft_drag`: `car.gd apply_soft_drag`: a central impulse shedding `strength` of the horizontal velocity Godot last synced.
- `Bushes`: The bush fields of the cover tiles built so far, keyed by tile.

## `crates/physics/src/car.rs`

- `YAW_CLOSE_S`: How soon a turn-rate gap counts as closed when it is turned into a yaw torque for the readout: the torque that would close it in this long.
- `YawReadout`: The turning story of one tick, in yaw torque about the centre of mass (N m, positive turns the nose left), for the H overlay.
- `wants`: What the steering input wants right now: the torque that would bring the car to its turn rate in `YAW_CLOSE_S`.
- `requested`: The same for what the handling model asks for, eased toward the input (`steer_request_rate`).
- `tyres`: What the tyres make: the yaw moment of every tyre force this tick.
- `assist`: The spin assist's push.
- `scale`: A full-scale torque for this car: its weight times half its wheelbase.
- `RackReadout`: What the tyres twist the steering with, about each steered wheel's own steering axis (N m, positive = towards a left turn).
- `torque`: The sum over the steered wheels: what a steering wheel's motor would be asked to push against.
- `wheels`: Each wheel's share, in the car's wheel order (0 for an unsteered wheel).
- `ANGULAR_DAMP`: The project default (`physics/3d/default_angular_damp`), which the body adds to its own 0 in combine mode.
- `CarInput`: One physics tick of driver input in `TickInput` layout: ten action strengths, then a bitmask of the actions that went down this tick.
- `Tuning`: The `config::Config` fields `car.gd` reads each tick.
- `Wind`: A weather condition's crosswind, as `Crosswind.wind_params` resolves it: a steady push plus a seeded gust along a world heading.
- `wind_magnitude`: `Crosswind.magnitude_at`: signed force along the wind heading, a pure function of metres driven and the seed.
- `yaw_hold_gain`: Godot dumps have no such key: off.
- `spin_assist_accel`: Godot dumps have no such key: off.
- `engine_heat_nitrous_c_per_s`: The recorded car setups predate the next keys read this way; fitting a car then supplies them.
- `peak_grip_angle`: The wheel angle, away from the front axle's own direction of travel, that gives the most cornering grip: where full steering points.
- `steer_assist`: The player's steering choice: on, the wheels chase the asked-for turn rate and catch slides; off, the input only picks a share of grip.
- `direct_steering`: A racing wheel is driving: the steering input is the front wheel angle as a share of full lock, with no turn-rate request, counter-steer or assists in between.
- `wheel_roll`: How far each wheel node turned this tick from ground roll (radians, forward positive); Godot's wheel node does this on its own and the drawn tyre ends up offset by it.
- `brake_lamp`: Brake lamp level 0..1: the driver's foot brake before it is scaled for steering, not the automatic hold that parks a stopped car (`car.gd` `brake_lamp`).
- `hull_points`: The collision hull's corners in body space, [top, bottom] per corner walked round the car.
- `steer_assist_readout`: This tick's spin-assist yaw torque (N m, positive turns the nose left), for the debug arrows.
- `rack`: The steering torque the tyres make this tick (see `read_rack`).
- `steer_request`: The steering input as the handling model asks for it: eased toward the real input at `steer_request_rate`.
- `yaw_rates`: This tick's wanted and requested turn rates about the car's up axis (rad/s), for `yaw`.
- `felled_trees`: Tree indices the car felled since the game last drained this.
- `front_axle`: The body without cargo, and the car and cargo mass it was last given.
- `HULL_MIN_THICKNESS_M`: The least height the collision hull keeps between its raised floor and its top.
- `raised_floor`: `hull` with every point below the floor lifted onto it: the floor is `clearance` above where the ground is when the highest wheel's suspension is fully compressed (hardpoint, less the compressed spring, less the tyre). Never past `HULL_MIN_THICKNESS_M` under the top.
- `spawn_from`: `spawn` for a `CarSetup` built by the `config` crate.
- `spawn`: Builds the car from its setup (`config::CarSetup::to_json`) and drops its body into `gw` at `pos`/`rot`.
- `spawn`: The body collides with a hull whose floor is raised clear of the ground at full bump, so a bottomed-out landing hits on the tyres and bump stops rather than the floor; its mass, centre of mass and inertia stay the authored hull's, so it handles the same.
- `spawn`: A car with a damping ratio gets its dampers worked out from its springs, rebound 1.5 times compression.
- `spawn`: How far each spring is compressed standing still: the axle's share of the weight over the spring's force per metre. The share comes from where the centre of mass sits between the axles, so a car with a heavy nose sits lower there.
- `physics_process`: `car.gd _physics_process`: read the input, step the drivetrain and queue every force and torque the car adds before Jolt steps.
- `physics_process`: The tyre's lean off the ground (its camber on the car plus how far the ground tilts under it), towards the car's right.
- `add_angular_accel`: Turns the body about `axis` at `accel` rad/s² whatever its inertia, returning the torque that took.
- `downforce`: The aero downforce as (world point, force) at the front and rear axle.
- `read_yaw`: Deep-snow bog, per wheel at its contact, weighted by how far off the road that wheel is. Fills `yaw` for the overlay from this tick's turn rates, tyre moment and assist.
- `read_rack`: The tyres' twist on each steered wheel about its steering axis: the patch's force times its lever arm from where the axis meets the ground, projected on the axis. The lever is the mechanical trail and scrub (from the geometry, which moves with suspension travel) plus the tyre's own pneumatic trail, which fades as the tyre reaches its grip limit.
- `read_rack`: From the axis's foot on the ground to the contact patch, in the car's frame (+z is behind the car).
- `apply_crosswind`: The storm's lateral push: fixed world heading, stronger the more broadside the car is.
- `reset_to`: `car.gd reset_to`: queue a teleport applied after the next step, zero motion and release the parking hold.
- `update_steering`: The hands do the driving: the wheel's angle is the road wheels' angle, at once (the wheel itself has the inertia).
- `update_steering`: The handling model asks for an eased copy of the input, so a key's full lock comes in over a moment rather than a tick.
- `update_steering`: The input asks for a turn rate, as a share of the fastest turn grip allows, on top of turning the nose back toward the direction of travel; the wheels aim to close the gap.
- `update_steering`: Pointing the nose back where the car is going only counts near a centred stick, so holding steer can hold a drift.
- `update_steering`: Near a standstill there is no direction of travel to aim from, so the input turns the wheels directly.
- `update_steering`: On the power in a slide, AWD fronts pull the way they point, so they turn into the corner while the driven rears keep pushing.
- `apply_wheel_steering`: Hands the steering angle (and the damage toe and damper wear) to each wheel.
- `after_step`: What follows the Jolt step: `car.gd _integrate_forces` (impact damage, regen, thermal) then the suspension sync.
- `update_wheel_roll`: `VehicleBody3D`'s own wheel turn: ground speed along the steered wheel's forward over the radius; an airborne wheel keeps its last turn, fading by 1% a tick.
- `react_to_trees`: The tree half of `_integrate_forces`: fell every tree the hull touched fast enough, and give back some of the shed forward speed when nothing solid is left. Returns the new linear velocity when it changes.
- `tick`: One whole game tick: `physics_process`, the Jolt step, then `after_step`.
- `snapshot`: The `Car.snapshot()` dictionary the Godot replay records at the top of a tick.
- `the_floor_clears_the_ground_at_full_bump_and_the_top_stays`: The highest wheel at full bump puts the ground at 0.05 - 0.1 - 0.3 = -0.35, so the floor is at -0.1.

## `crates/physics/src/contacts.rs`

- `last_contacts`: Each manifold point as `{collider, shape, local_pos, normal, impulse}`, like Godot's `get_contact_*`. The normal points from the other body toward `id`; the impulse is Jolt's `EstimateCollisionResponse` for that point, as Godot's contact listener stores it.

## `crates/physics/src/damage.rs`

- `(module)`: Per-car HP and attrition state plus the maths that degrade a damaged car; a whole-file port of `scripts/damage_model.gd` that `car.rs` owns the way it owns the drivetrain. GDScript signals become return values and counters: `register_deceleration` returns the HP lost (the caller emits the impact cue) and `gave_up_count` counts `gave_up` emissions.
- `DamageConfig`: The `config::Config` knobs the damage model reads, copied from their script defaults.
- `engine_cooling_still_share`: The share of that cooling a standing car gets; the rest comes with airflow, all of it by `engine_cooling_ref_mps`.
- `DamageSnapshot`: The recorded per-tick damage state, as `DamageModel.snapshot()` writes it.
- `impact_loss_total`: HP lost to impacts so far (what Godot's `damaged` signal carries); the game reads the difference per tick.
- `wear_rng`: Its own stream, so damper rolls leave the wheel-bend sequence alone.
- `new`: A fresh model whose RNG stream matches `RngStreams.make("damage")` under `game_seed`.
- `set_toe_from_slice`: Loads toe in `WHEEL_NAMES` order; a short slice leaves the remaining wheels straight.
- `nudge_wheels`: Bends each wheel by a random amount and direction, scaled by the hit's share of max HP and clamped to the toe limit.
- `wear_dampers`: Weakens each damper by a small random amount, scaled like the wheel bend.
- `damage_fraction`: 0 at full HP, 1 at 0 HP.
- `damage_ramp`: How far past the "damage starts costing power" point the car is, in [0, 1]; the one ramp behind misfire and the rev cap.
- `misfire_level`: The damage ramp scaled by the misfire cap, so even a 0 HP engine still makes progress.
- `rev_limit_fraction`: Fraction of redline still usable: 1 while healthy, falling with the ramp to a positive floor.
- `hp_loss_for_speed`: HP a shed velocity (m/s) costs: a square law reaching `impact_ref_hp_loss` at `impact_ref_speed_kmh`.
- `register_deceleration`: The unified entry point: HP lost for the velocity shed in one tick, free below the braking-proof g threshold and capped per hit. Returns the HP lost.
- `apply_loss`: Drains HP down to 0; with `thermal` on, reaching 0 counts one `gave_up` until a repair or a heal re-arms it.
- `thermal_step`: One tick of the thermal chain; `rpm_frac` is rpm over redline and `speed_mps` the air through the radiator. Returns the HP the overheat drained.
- `repair`: The rest-stop repair: full HP, cooling fixed, wheels straight, `gave_up` re-armed.
- `heal`: Gives back HP, shrinking wheel toe by the same share of the remaining damage. Returns the HP regained.
- `regen`: The self-heal tick. Returns the HP regained.

## `crates/physics/src/lib.rs`

- `Send`: A shape is an immutable Jolt object nobody else holds, so one built on a worker may move to the main thread.
- `new_godot`: Set up like Godot 4.6.3's `JoltSpace3D`: its default simulation settings, no Jolt gravity.
- `add_body_ex`: Layers and masks are Godot's collision bits; `mass <= 0` keeps the shape's own mass.
- `set_mass_from`: Gives dynamic body `id` the mass and inertia of `shape` scaled to `mass`, while it keeps colliding with its own shape.
- `set_body_state`: `pos` is the body origin (Godot's `global_position`), not its centre of mass.
- `ragdolls_ignore`: Ragdoll bodies (layer `1 << 4`) pass through `id`, like the collision exception Godot gives each ragdoll with the car.
- `add_force_at`: `offset` is relative to the body origin, as in Godot's `apply_force(force, position)`.
- `add_impulse_at`: `offset` is relative to the body origin, as in Godot's `apply_impulse(impulse, position)`.
- `cast_ray`: Closest hit along `from -> to` among bodies whose layer shares a bit with `mask`; back faces count.
- `contacts`: Contacts the last `step` found, in Jolt's report order.
- `contact_points`: Every manifold point of the last `step`, with Godot's impulse estimate (what `get_contact_impulse` reports).
- `body_state`: Position(3), rotation xyzw(4), linear velocity(3), angular velocity(3).
- `BoxPart`: One box of a compound shape.
- `sub_a`: The user data of the sub shape each body touched: a felled-tree box's tree index, 0 for plain shapes.
- `ContactPoint`: One point of a contact manifold. The impulse acts on body `b`; body `a` feels the negative.
- `normal`: World-space normal pointing from `a` toward `b`.
- `capsule`: Godot's `CapsuleShape3D`: `height` is the full length including both caps.
- `boxed_r`: A box with an explicit convex radius (Godot shrinks it for thin boxes).
- `convex_hull`: The convex hull of `points`, like Godot's `ConvexPolygonShape3D`.
- `triangle_mesh`: A concave triangle mesh, like Godot's `ConcavePolygonShape3D`; `tris` is three points per triangle, `None` with no triangles.
- `compound_boxes`: Boxes placed in one body; each reports its `id` in contacts. Needs at least one.
- `heightfield`: `n * n` samples, row-major; point (x, y) is `offset + scale * (x, samples[y * n + x], y)`.
- `height_map_godot`: Godot's `JoltHeightMapShape3D`: `width * depth` samples, row-major, unit cells centred on the origin.
- `with_center_of_mass`: Puts the centre of mass at `com` in this shape's frame.

## `crates/physics/src/ragdoll.rs`

- `RagdollSpec`: The capsule and collision bits of a ragdoll body (`GameConfig.spectator_params`: `ragdoll_mass_kg`, layer `1 << 4`, mask 1).
- `height`: Full capsule length including both caps, like `CapsuleShape3D.height` (at least `2 * radius`).
- `RagdollPose`: A ragdoll's pose as Godot's `RigidBody3D` would report it.
- `Ragdolls`: Owns the shared capsule shape and creates, reads and removes ragdoll bodies in a `GodotWorld`.
- `RULES`: `RigidBody3D` default damping (`project.godot` leaves `default_linear_damp` and `default_angular_damp` at 0.1).
- `body_y`: Body origin height for a capsule standing on `ground` (`SpectatorGroup.ragdoll_body_y`): the origin is the capsule centre.
- `spawn`: Adds an upright body at `pos` (origin = capsule centre) with the given velocities and returns its id.
- `knock_launch_velocity`: `SpectatorGroup.knock_launch_velocity`: `dir` (unit) tilted up by `lift_ratio`, at `speed * factor` clamped to `[speed_min, speed_max]`.
- `knock_spin_scale`: `SpectatorGroup.knock_spin_scale`: 0 for a crawl up to 1 at full launch speed; multiply a random unit axis by `knock_spin` and this.

## `crates/physics/src/restore.rs`

- `restore_car`: The body is set to the recorded pose and cached velocity, then the suspension sync runs once so the impulses it applies and each wheel's old suspension length match the recording.

## `crates/physics/src/spike.rs`

- `plane_height`: World height of the tilted plane at `x` (the heightfield is centred on the origin, 1 m cells).
- `build_heightfield_shape`: The tilted heightfield; building it touches no world, so it can run on a worker.
- `drop_box_states_on`: The box body's 13-float state after each of `ticks` steps, dropped onto `ground`.
- `drop_box_trace_on`: One SHA-256 per tick over the little-endian bytes of the box's state, on a prebuilt heightfield.

## `crates/physics/src/static_world.rs`

- `margin`: Godot's convex radius for a shape: the default margin, shrunk for thin shapes.
- `ids`: Tree index of each box currently in the compound, in compound order.
- `Trees`: Tree hitboxes near the car, one static compound body per 100 m tile, built and dropped the way `LevelTrees._update_collision` does.
- `saplings`: Spots of the trees too short for a hitbox inside the square at `min`: the car drags through them like bushes.
- `update`: Builds the tiles within `collision_m` of the car and drops those past twice that.
- `hit`: The tree a contact with static body `body`'s box number `sub` touched, and its size factor (1 at `full_height` and above).
- `standing_near`: Every standing tree with a hitbox within `reach` of a spot, and how far its trunk is.
- `fell`: Takes the tree's box out of its tile's body.
- `Fences`: The level's stock fences and hedges as one static compound per 250 m chunk (a port of `level_fences.gd`), built near the car.
- `new`: `height` is the ground height; `road` gives (metres to the nearest road, its half width) there.
- `chunk`: The boxes of chunk `key`, for comparing against Godot's bodies.

## `crates/physics/src/statics.rs`

- `StaticBody`: One Godot StaticBody3D: its boxes, already in world space.
- `rotated`: Godot's `Vector2.rotated`, in f32.
- `building`: A building's baked footprint (`LevelBuildings._building`): `height` is the tallest vertex of its mesh. `height_at` is the ground.
- `shop`: A shop's box (`LevelBuildings._shop`): `bx` is the baked `[x0, x1, z0, z1, height]` in the shop's own frame, turned by `yaw` about its origin on the ground.
- `parked_car`: A for-sale car's box (`park_stock`'s frozen display car): `half` extents about `center`, turned `yaw` about y.
- `START_LINE_MIN_SOLID_Y`: Start line triangles lower than this get no collision, so flat road paint snags no wheel (`LevelBuildings.MIN_SOLID_Y`).
- `start_line_faces`: The collision triangles of a baked start line (`LevelBuildings._start_line`): `p` is its baked points, three per triangle; triangles with any point above the `ground` under it are kept, with the winding flipped as `_convert` does.
- `log_pile`: Where a log pile stands (`LevelView._log_pile`), given the road pose under it: the pile is pushed out to `LOG_CLEAR_M` from the road, and its box turned a quarter turn off the road's heading. `road_basis` holds the pose's columns x, y, z; `road_xz` is the pose origin on the ground plane.
- `orthonormalized`: Godot's `Basis.orthonormalized`, on columns.
- `edge_wall`: The four slabs round the level (`LevelStreamer._ready`), `size` metres on a side and centred on the origin.
- `upright_boxes`: `ObstacleBody._upright_boxes`: ground points to the centres of boxes standing on them.
- `obstacle_parts`: An obstacle body of one shared box size standing on every point (`ObstacleBody.build`).
- `StaticBodies`: Every non-tree static body of the level, added to the Jolt world once at load.

## `crates/physics/src/sys.rs`

- `HEADER`: Each block is preceded by a 16-byte header holding (total size, alignment) so free needs no layout.

## `crates/physics/src/testing.rs`

- `FlatGround`: An infinite flat floor at height `y`, the `test_track.tscn` fixture reduced to what a test reads.
- `CarConfig`: The per-car fields the fixture roster authors; tests copy one and override what they exercise.
- `wheel_hardpoints`: Wheel hardpoints (x, z) in the order FL, FR, RL, RR, with the origin on the body centre.
- `fixture_cars`: The four fixture cars from `CarFixtures.cars()`: light RWD, FWD hatch, heavy RWD coupe, AWD.
- `baseline_car`: The baseline car `sim_test.gd` settles on the flat track.
- `template`: A whole car setup to start synthetic cars from: the default config on the catalogue's first car, whose own numbers `synthetic_setup` replaces. Its suspension geometry, tyre trail and camber loss, and dampers are neutral, so a test that needs them sets its own.
- `synthetic_setup`: A car setup for a synthetic car: body, hull and wheel geometry come from `car`, every other tunable from `template`, so tests never name a catalogue car.

## `crates/physics/src/tree_fall.rs`

- `should_fell_sized`: True when a crash at `speed_mps` fells a tree of visual `size`; a non-positive threshold never fells.
- `plough_keep`: Fraction of the shed forward momentum a felled tree of `size` gives back to the car, in [0, 1].
- `plough_restore_velocity`: The linear velocity after ploughing through felled trees: returns `keep` of the horizontal shed velocity, never above `approach_speed`.

## `crates/physics/src/vehicle.rs`

- `(module)`: Port of Godot's `VehicleBody3D` suspension (ray casts, springs, dampers, impulses) onto the Jolt shim; R3 result: the sync reads nothing from last tick except each wheel's old suspension length, so a restore re-runs it once. The friction and wheel-rotation half is a no-op for this game (friction slip, brake and engine force are all 0; the drivetrain applies the tyre forces) and is not ported.
- `bump_start`: Compression, as a share of rest length, where the bump stop starts, and how many spring rates it adds at full compression (0 = none).
- `geometry`: This axle's suspension geometry (all 0 = neutral) and which side the wheel is on (+1 right, -1 left).
- `ride_compression`: How far the spring is compressed with the car standing still (`g / (4 × spring rate)`): authored geometry holds at this ride height.
- `travel_from_ride`: Suspension travel from ride height in metres, positive = bumped: what the geometry curves are a function of.
- `bump_force`: The progressive extra push near the end of travel, growing with the square of how far into the stop it is.
- `damper_wear`: Share of the damper's strength lost to crashes.
- `sync`: `VehicleBody3D::_body_state_changed` after the rigid-body sync: caches the body's state, ray-casts every wheel and pushes the suspension impulses into the body.

## `crates/physics/src/wasm_stubs.rs`

- `__funcs_on_exit`: wasm-ld wraps every export in __wasm_call_ctors/__wasm_call_dtors; the dtors path calls through the function table before the module is set up. A browser module never exits, so nothing needs running. These replace the whole of libc's atexit.c, so that archive member is never linked (no duplicates).
- `_initialize`: With --entry=_initialize wasm-ld treats the module as a reactor and stops wrapping every export in __wasm_call_ctors/__wasm_call_dtors (which re-ran C++ static constructors on every call, in every worker).

## `crates/physics/src/world.rs`

- `set_name`: Names a body the way Godot names its node, so recorded contacts can say what the car touched.
- `pre_step`: `JoltBody3D::_integrate_forces` for every active dynamic body: damp the velocities, then add gravity as a force.

## `crates/physics/tests/car_behaviour.rs`

- `(module)`: Behaviour of the Rust car on flat ground, ported from `test_car.gd`, `test_grip_servo_steering.gd` and `test_car_snapshot.gd`. Cars are synthetic (`physics::testing`) on the default config.
- `wheel_off_travel`: How far the front wheels point away from their own direction of travel (positive = left), after `ticks` of `keys` from `v`. The yaw-hold assist and the AWD drift pull are off: they steer on purpose, and this measures the plain grip-servo aim.
- `yaw_rate_with_hold`: Yaw rate (positive = left) after `ticks` of `keys`, from 15 m/s straight ahead with the car already rotating at `spin`.
- `slide_angle_with`: The average angle between the nose and the direction of travel over ticks `from..to` on the throttle, from a sideways slide.
- `a_centred_stick_points_the_nose_where_the_car_is_going`: Averaged once the first swing of the slide is over: the car fishtails, so one instant could catch either run mid-swing.
- `biggest_drift_angle`: The largest angle between nose and travel in 4 s of full throttle and right lock from 20 m/s.
- `front_heading_x`: ---- suspension geometry (crates/engine_sim/src/geometry.rs) ----
- `front_heading_x`: The heading (x of the forward vector) of the left and right steered wheels after settling.
- `slide_left_over`: How much of a sideways slide is left after a short time: the less grip, the more.
- `the_tyres_own_pneumatic_trail_adds_to_the_pull_while_below_the_limit_and_fades_at_it`: The readout does not feed back into the physics, so two runs stay in step and can be compared tick by tick.
- `front_rear_travel`: Mean travel from ride height (+ = bumped) of the steered wheels and of the others.
- `travel_after`: Travel of the front and rear wheels after `ticks` from `speed`, braking or coasting, plus whether every wheel stayed on the ground.
- `travel_after`: Slow enough that the engine in its low start-up gear is not itself braking as hard as the tyres can.
- `braking_on_flat_ground_dives_the_nose_and_lifts_the_tail`: On flat ground, braking pitches the body forward: against a coasting car, the front springs are more compressed and the rear ones less, and every wheel stays on the ground.
- `wheel_input`: A tick of input with analog left/right strengths (the way a wheel drives the car) and the throttle.

## `crates/physics/tests/trees.rs`

- `row`: Three trees in the single 100 m tile, in a row along x at z = 0: two tall, then one too short for a hitbox.
