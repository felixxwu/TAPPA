# Code notes: `crates/physics`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/physics/build.rs`

- `(top level)`: Compiles Jolt 5.4.0 (submodule at 036ea7b) and our shim into the crate.
- `main`: The ObjectStream serializer is left out (as Godot 4's own Jolt build does), except SerializableObject.cpp which Jolt always needs. Jolt commit 036ea7b.
- `main`: Jolt needs a libc and libc++; wasm32-unknown-unknown has none, so compile against wasi-sdk's headers for its threaded target (shared memory, atomics) and link its libc/libc++ archives into the Rust module.
- `main`: Archives only contribute members that are referenced, so unused wasi imports stay out of the module.

## `crates/physics/cpp/shim.cpp`

- `kStepScratchBytes`: Every seat's world holds one of these buffers. Almost all of a step's use is fixed by the limits given to `system.Init` in `world_new_game`: 20480 contact constraints of 864 bytes are 16.9 MiB. On the Hafren level the peak was 17.1 MiB (on the first tick, off the road into trees, into 40 buildings, and with 300 knocked-over spectators piled on the car) and 17.3 MiB with 9300 moving bodies. Raise it with those limits. Running out only costs time: a run with a 64 KiB buffer, so nearly everything came from the heap, gave bit-identical physics.

## `crates/physics/src/bushes.rs`

- `BushField`: The bushes and saplings of one cover tile, with the bushes the car was inside last tick (a bush fires once per entry). `Soft` is the part of a `props::Bush` the car needs, kept small because every one is read each tick; `top` is the world height it is drawn up to.
- `CarSpine`: The line down the middle of the car from bumper to bumper. A bush is hit within its radius of the nearest point on it, so the nose and tail count as much as the middle.
- `lowest_point`: World height of the car's lowest hull or tyre point. A bush whose top is below it is flown over and isn't entered, so coming down into it still counts.
- `drag_torque`: Signed yaw torque for a bush at `to_bush` from a car facing `forward`, turning the nose toward the bush.
- `step`: Runs after the car's own physics process, before the world step.
- `soft_drag`: A central impulse shedding `strength` of the car's horizontal velocity as of the last body sync.
- `Bushes`: The bush fields of the cover tiles round the car, keyed by tile.
- `Bushes::stream`: Builds here and now the tiles next to the car (not the camera, which can be far away) and drops the ones it has left. They are kept one tile further than they are built, so driving along a tile edge doesn't rebuild them.
- `Bushes::request`, `attach`: `stream` with the building done elsewhere: which tiles to build, each asked for once, and the answers. An answer for a tile the car has since left is ignored.
- `Bushes::guard`: Builds here any tile within `GUARD_M` of the car that no worker has delivered yet.

## `crates/physics/src/car.rs`

- `hardest_touch`: Has to run before `react_to_trees`: felling a tree rebuilds its tile's shape, after which the same contact names another tree or none.
- `impacts`: Left empty while `suppress_impact_frames` runs, or a reset would sound like a crash.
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
- `Tuning`: The `config::Config` fields the car reads each tick.
- `Wind`: A weather condition's crosswind: a steady push plus a seeded gust along a world heading.
- `wind_magnitude`: Signed force along the wind heading, a pure function of metres driven and the seed.
- `spin_assist_accel`: A setup without the key leaves it off.
- `engine_heat_nitrous_c_per_s`: The recorded car setups predate the next keys read this way; fitting a car then supplies them.
- `peak_grip_angle`: The wheel angle, away from the front axle's own direction of travel, that gives the most cornering grip: where full steering points.
- `steer_assist`: The player's steering choice: on, the wheels chase the asked-for turn rate and catch slides; off, the input only picks a share of grip.
- `direct_steering`: A racing wheel is driving: the steering input is the front wheel angle as a share of full lock, with no turn-rate request, counter-steer or assists in between.
- `brake_lamp`: Brake lamp level 0..1: the driver's foot brake before it is scaled for steering, not the automatic hold that parks a stopped car.
- `hull_points`: The collision hull's corners in body space, [top, bottom] per corner walked round the car.
- `steer_assist_readout`: This tick's spin-assist yaw torque (N m, positive turns the nose left), for the debug arrows.
- `rack`: The steering torque the tyres make this tick (see `read_rack`).
- `steer_request`: The steering input as the handling model asks for it: eased toward the real input at `steer_request_rate`.
- `yaw_rates`: This tick's wanted and requested turn rates about the car's up axis (rad/s), for `yaw`.
- `felled_trees`: Tree indices the car felled since the game last drained this.
- `mass_shape`: The authored hull, which `set_mass` works the inertia out from (the body collides with the raised one).
- `set_mass`: The only way to change a spawned car's mass: the suspension and the Jolt body each hold it, and parts change it after the spawn.
- `HULL_MIN_THICKNESS_M`: The least height the collision hull keeps between its raised floor and its top.
- `HULL_LANDING_HEIGHT_M`: How tall the hull that collides is at least. Half of it must be more than the car falls in one step, or it passes through a height map; it must stay lower than the drawn roofs.
- `stretched_up`: `hull` with its top raised until it is `height` tall; the floor stays. Mass and inertia come from the authored hull, so driving doesn't change.
- `raised_floor`: `hull` with every point below the floor lifted onto it: the floor is `clearance` above where the ground is when the highest wheel's suspension is fully compressed (hardpoint, less the compressed spring, less the tyre). Never past `HULL_MIN_THICKNESS_M` under the top.
- `spawn_from`: `spawn` for a `CarSetup` built by the `config` crate.
- `spawn`: Builds the car from its setup (`config::CarSetup::to_json`) and drops its body into `gw` at `pos`/`rot`.
- `spawn`: The body collides with a hull whose floor is raised clear of the ground at full bump, so a bottomed-out landing hits on the tyres and bump stops rather than the floor; its mass, centre of mass and inertia stay the authored hull's, so it handles the same.
- `spawn`: A car with a damping ratio gets its dampers worked out from its springs, rebound 1.5 times compression.
- `spawn`: How far each spring is compressed standing still: the axle's share of the weight over the spring's force per metre. The share comes from where the centre of mass sits between the axles, so a car with a heavy nose sits lower there.
- `physics_process`: Read the input, step the drivetrain and queue every force and torque the car adds before Jolt steps.
- `physics_process`: The tyre's lean off the ground (its camber on the car plus how far the ground tilts under it), towards the car's right.
- `add_angular_accel`: Turns the body about `axis` at `accel` rad/s² whatever its inertia, returning the torque that took.
- `downforce`: The aero downforce as (world point, force) at the front and rear axle.
- `read_yaw`: Deep-snow bog, per wheel at its contact, weighted by how far off the road that wheel is. Fills `yaw` for the overlay from this tick's turn rates, tyre moment and assist.
- `read_rack`: The tyres' twist on each steered wheel about its steering axis: the patch's force times its lever arm from where the axis meets the ground, projected on the axis. The lever is the mechanical trail and scrub (from the geometry, which moves with suspension travel) plus the tyre's own pneumatic trail, which fades as the tyre reaches its grip limit.
- `read_rack`: From the axis's foot on the ground to the contact patch, in the car's frame (+z is behind the car).
- `apply_crosswind`: The storm's lateral push: fixed world heading, stronger the more broadside the car is.
- `reset_to`: Queue a teleport applied after the next step, and clear what the drive left behind (`stop_driving`).
- `update_steering`: The hands do the driving: the wheel's angle is the road wheels' angle, at once (the wheel itself has the inertia).
- `update_steering`: The handling model asks for an eased copy of the input, so a key's full lock comes in over a moment rather than a tick.
- `update_steering`: The input asks for a turn rate, as a share of the fastest turn grip allows, on top of turning the nose back toward the direction of travel; the wheels aim to close the gap.
- `update_steering`: Pointing the nose back where the car is going only counts near a centred stick, so holding steer can hold a drift.
- `update_steering`: Near a standstill there is no direction of travel to aim from, so the input turns the wheels directly.
- `update_steering`: On the power in a slide, AWD fronts pull the way they point, so they turn into the corner while the driven rears keep pushing.
- `apply_wheel_steering`: Hands the steering angle (and the damage toe and damper wear) to each wheel.
- `after_step`: What follows the Jolt step: impact damage, regen, thermal and tree felling, then the suspension sync.
- `react_to_trees`: Fell every tree the hull touched fast enough, and give back some of the shed forward speed when nothing solid is left. Returns the new linear velocity when it changes.
- `react_to_trees`: Reads the touches a second time, before anything is felled, only when a tree gives way. That keeps an ordinary scrape free of allocations.
- `tick`: One whole game tick: `physics_process`, the Jolt step, then `after_step`. It must not allocate while driving or scraping; reuse a buffer on `Car` or `Drivetrain` (such as `wheels_in`) instead of collecting a `Vec`.
- `snapshot`: The car's state as JSON at the top of a tick, for comparing two runs tick by tick (`crates/game/tests/game.rs`).
- `the_floor_clears_the_ground_at_full_bump_and_the_top_stays`: The highest wheel at full bump puts the ground at 0.05 - 0.1 - 0.3 = -0.35, so the floor is at -0.1.

## `crates/physics/src/contacts.rs`

- `last_contacts`: Each manifold point as `{collider, shape, local_pos, normal, impulse}`. The normal points from the other body toward `id`; the impulse is Jolt's `EstimateCollisionResponse` for that point, the estimate Godot's Jolt contact listener stored.

## `crates/physics/src/damage.rs`

- `(module)`: Per-car HP and attrition state plus the maths that degrade a damaged car, owned by `car.rs` the way it owns the drivetrain. Events are return values and counters: `register_deceleration` returns the HP lost (the caller plays the impact cue) and `gave_up_count` counts each time the car gave up.
- `DamageConfig`: The `config::Config` knobs the damage model reads.
- `engine_cooling_still_share`: The share of that cooling a standing car gets; the rest comes with airflow, all of it by `engine_cooling_ref_mps`.
- `DamageSnapshot`: The per-tick damage state `Damage::snapshot` writes and `restore` reads back.
- `impact_loss_total`: HP lost to impacts so far; the game reads the difference per tick.
- `wear_rng`: The damper rolls' own stream.
- `new`: A fresh model whose damper RNG stream is seeded from `game_seed` the way `gdcompat` names streams (`<seed>/dampers/0`).
- `set_toe_from_slice`: Loads toe in `WHEEL_NAMES` order; a short slice leaves the remaining wheels straight.
- `fit_body`: Tells the model the body box and where the hubs are; without it (unit tests) hits dent nothing.
- `dent`: Pushes the body in where it was hit, breaks the radiator if the nose is now far enough back, then bends the wheels to match.
- `take_wear`: Copies dents, damper wear and a broken radiator from the car this one replaces (`Game::swap_car`).
- `load_dents`: Dents from a saved list; an empty or malformed one is an undamaged body.
- `corners_hurt`: How far this hit pushed each wheel's corner in, 0 to 1; 1 for a car with no known body.
- `wear_dampers`: Weakens each damper by a small random amount, scaled by the crash and by `corners_hurt`.
- `damage_fraction`: 0 at full HP, 1 at 0 HP.
- `damage_ramp`: How far past the "damage starts costing power" point the car is, in [0, 1]; the one ramp behind misfire and the rev cap.
- `misfire_level`: The damage ramp scaled by the misfire cap, so even a 0 HP engine still makes progress.
- `rev_limit_fraction`: Fraction of redline still usable: 1 while healthy, falling with the ramp to a positive floor.
- `hp_loss_for_speed`: HP a shed velocity (m/s) costs: a square law reaching `impact_ref_hp_loss` at `impact_ref_speed_kmh`.
- `register_deceleration`: The unified entry point: HP lost for the velocity shed in one tick, free below the braking-proof g threshold and capped per hit. Returns the HP lost.
- `apply_loss`: Drains HP down to 0; with `thermal` on, reaching 0 counts one `gave_up` until a repair or a heal re-arms it.
- `thermal_step`: One tick of the thermal chain; `rpm_frac` is rpm over redline, `speed_mps` the air through the radiator, `working_mult` scales working cooling (snow) and `ambient_retain` is the per-second retain a broken radiator gets (1.0 in dry weather). Returns the HP the overheat drained.
- `repair`: The Repair upgrade's fix: full HP, cooling fixed, wheels straight, `gave_up` re-armed.
- `heal`: Gives back HP, shrinking the dents by the same share of the remaining damage and bending the wheels to match them. Returns the HP regained.
- `regen`: The self-heal tick. Returns the HP regained.

## `crates/physics/src/dents.rs`

- `Dents`: Offsets on a grid over the body box; `sample` blends between grid points, so the shape is smooth.
- `gap`: The furthest any grid point differs between two shapes; infinite when their body boxes differ.
- `Mount`: A wheel's bent suspension: how far its top moved and which way it now points. `STRAIGHT` is exact, so an undamaged car drives bit for bit as before.
- `bend`: Reads the grid around a hub to get its toe and mount.
- `nose_pushed_back`: How far back the middle of the front face has gone, in metres; the radiator sits there.

## `crates/physics/src/impact.rs`

- `Impact`: `at` is in the car's own space, above 0 in x is right; `dv_ms` is the speed lost in that tick. For sounds only: nothing in the physics reads it, and it isn't in snapshots.
- `Scrape`: `speed_ms` is the car's speed along the surface at the contact.
- `Struck::from_body_name`: Trees, field fences and shop yard fences share the name `Collision`, so a tree has to be recognised through `Trees` first. Ground has no name. People can't touch the car (`ragdolls_ignore`), so they never show up here.

## `crates/physics/src/lib.rs`

- `Send`: A shape is an immutable Jolt object nobody else holds, so one built on a worker may move to the main thread.
- `for_game`: Set up like Godot 4.6.3's `JoltSpace3D`, which the car's handling was tuned in: its default simulation settings, no Jolt gravity.
- `add_body_ex`: Layers and masks are Godot's collision bits; `mass <= 0` keeps the shape's own mass.
- `set_mass_from`: Gives dynamic body `id` the mass and inertia of `shape` scaled to `mass`, while it keeps colliding with its own shape.
- `reports_contacts`: Every box touched gets its own contact. Without it Jolt merges contacts that push the same way into one that names only the first box, so of two trees hit at once the car would see one. Only contacts with such a body on at least one side are recorded for `contact_points`; a spectator lying on the ground costs no impulse estimate. The car sets it.
- `set_body_state`: `pos` is the body origin (Godot's `global_position`), not its centre of mass.
- `ragdolls_ignore`: Ragdoll bodies (layer `1 << 4`) pass through `id`.
- `add_force_at`: `offset` is relative to the body origin, as in Godot's `apply_force(force, position)`.
- `add_impulse_at`: `offset` is relative to the body origin, as in Godot's `apply_impulse(impulse, position)`.
- `cast_ray`: Closest hit along `from -> to` among bodies whose layer shares a bit with `mask`; back faces count.
- `contact_points`: Every manifold point of the contacts the last `step` found that touch a `reports_contacts` body, in Jolt's report order, with Godot's impulse estimate (what `get_contact_impulse` reports).
- `body_state`: Position(3), rotation xyzw(4), linear velocity(3), angular velocity(3).
- `BoxPart`: One box of a compound shape.
- `sub_a`: Which box of a compound shape was touched (its `BoxPart::id`), 0 for plain shapes. `Trees::hit` turns it into a tree.
- `ContactPoint`: One point of a contact manifold. The impulse acts on body `b`; body `a` feels the negative.
- `normal`: World-space normal pointing from `a` toward `b`.
- `capsule`: Godot's `CapsuleShape3D`: `height` is the full length including both caps.
- `boxed_r`: A box with an explicit convex radius (Godot shrinks it for thin boxes).
- `convex_hull`: The convex hull of `points`, like Godot's `ConvexPolygonShape3D`.
- `triangle_mesh`: A concave triangle mesh, like Godot's `ConcavePolygonShape3D`; `tris` is three points per triangle, `None` with no triangles.
- `compound_boxes`: Boxes placed in one body; each reports its `id` in contacts. Needs at least one.
- `heightfield`: `n * n` samples, row-major; point (x, y) is `offset + scale * (x, samples[y * n + x], y)`.
- `height_map`: Laid out like Godot's `JoltHeightMapShape3D`: `width * depth` samples, row-major, unit cells centred on the origin.
- `with_center_of_mass`: Puts the centre of mass at `com` in this shape's frame.

## `crates/physics/src/ragdoll.rs`

- `RagdollSpec`: The capsule and collision bits of a ragdoll body (mass from `ragdoll_mass_kg` via `game::crowd::Params`, layer `1 << 4`, mask 1).
- `height`: Full capsule length including both caps, like `CapsuleShape3D.height` (at least `2 * radius`).
- `RagdollPose`: A ragdoll's position, rotation and velocities.
- `Ragdolls`: Owns the shared capsule shape and creates, reads and removes ragdoll bodies in a `GameWorld`.
- `RULES`: Godot's default rigid-body damping (0.1 linear and angular), which the spectators were tuned with.
- `body_y`: Body origin height for a capsule standing on `ground`: the origin is the capsule centre.
- `head_y`: Top of a figure standing on `ground`; a car above it passes over the crowd.
- `spawn`: Adds an upright body at `pos` (origin = capsule centre), turned to `yaw` like the standing figure, with the given velocities and returns its id.

## `crates/physics/src/restore.rs`

- `restore_car`: The body is set to the recorded pose and cached velocity, then the suspension sync runs once so the impulses it applies and each wheel's old suspension length match the recording. Each wheel's damper wear is set before that sync, because the damper force depends on it.

## `crates/physics/src/drop_check.rs`

- `plane_height`: World height of the tilted plane at `x` (the heightfield is centred on the origin, 1 m cells).
- `build_heightfield_shape`: The tilted heightfield; building it touches no world, so it can run on a worker.
- `drop_box_states_on`: The box body's 13-float state after each of `ticks` steps, dropped onto `ground`.
- `drop_box_trace_on`: One SHA-256 per tick over the little-endian bytes of the box's state, on a prebuilt heightfield.

## `crates/physics/src/static_world.rs`

- `margin`: The convex radius for a shape, as Godot's Jolt build picks it: the default margin, shrunk for thin shapes.
- `GROUP_TREES`: A tile's compound is made of smaller compounds of this many trees, so felling one rebuilds one group instead of up to a whole tile (218 trees on Hafren). A contact's box number is group * `GROUP_TREES` + place in the group.
- `ids`: Tree index of each box currently in the group, in compound order.
- `Forest`: What never changes after loading, shared with the workers.
- `TreeJob`, `BuiltTrees`: One tile's shape to build on any thread, and the result. Its ticket lets `attach` ignore an answer that a felling, a `stand_all` or driving away made out of date.
- `trunk_widths`, `Trees::with_trunks`: A tree's solid trunk is a share (`tree_trunk_solid_share`) of its drawn width, which is its picture's width times the species' `tree_trunk_width_fracs`. `tree_collision_radius_m` is the least half width, and what a kind not listed gets.
- `Trees`: Tree hitboxes near the car, one static compound body per 100 m tile, built near the car and the camera's focus and dropped far from both (`update`).
- `Saplings::in_square`: The trees too short for a hitbox inside the square at `min`, as `props::Bush` records `radius` wide: the car drags through them like bushes. They are drawn as trees, so their `yaw` and `scale` mean nothing.
- `update`: Builds here and now the tiles within `collision_m` of any of `spots` and drops those past twice that from all of them. The game passes the camera's focus and the car, which are far apart while spectating or in the menu flyover. `request` and `attach` are the same with the shapes built elsewhere.
- `Trees::guard`: Builds here any tile within `GUARD_M` of the car that no worker has delivered yet, so no tree is ever driven through.
- `hit`: The tree a contact with static body `body`'s box number `sub` touched, and its size factor (1 at `full_height` and above).
- `standing_near`: Every standing tree with a hitbox within `reach` of a spot, and how far its trunk is.
- `fell`: Takes the tree's box out of its group and puts the tile's groups back together. False if the tree was already down: the car touches one tree at several contact points.
- `stand_all`: Forgets every felled tree and drops the tiles they stood in; the next `update` builds those near the car whole again.
- `Fences`: The level's stock fences and hedges as one static compound per 250 m chunk, all shapes built in `new` at load; `update` only adds and removes the bodies near the car and the camera's focus.
- `new`: `height` is the ground height; `road` gives (metres to the nearest road, its half width) there.
- `chunk`: The boxes of chunk `key`.

## `crates/physics/src/statics.rs`

- `StaticBody`: One static body: its boxes, already in world space.
- `rotated`: A 2D point turned by an angle, in f32 (Godot's `Vector2.rotated`, so placements match the baked ones).
- `building_floor`: The height a building's base stands at: a little below the lowest ground under its middle and corners. The drawn building (`viewer/layout.rs` `building_rows`) and its solid box both use it, so they can't part. The level editor lab repeats the sum in `rebuild3DBuildings`.
- `building`: A building's baked footprint: `height` is the tallest vertex of its mesh. `height_at` is the ground.
- `shop`: A shop's box: `bx` is the baked `[x0, x1, z0, z1, height]` in the shop's own frame, turned by `yaw` about its origin on the ground.
- `parked_car`: A for-sale car's box on a shop yard: `half` extents about `center`, turned `yaw` about y.
- `log_pile`: The solid box round a `props::LogPile`, which decides the size and place.
- `edge_wall`: The four slabs round the level, `size` metres on a side and centred on the origin, from below the lowest ground at the edge to well above the highest, so no car drives under or flies over it.
- `upright_boxes`: Ground points to the centres of boxes standing on them.
- `obstacle_parts`: An obstacle body of one shared box size standing on every point.
- `StaticBodies`: Every non-tree static body of the level, added to the Jolt world once at load.

## `crates/physics/src/sys.rs`

- `HEADER`: Each block is preceded by a 16-byte header holding (total size, alignment) so free needs no layout.

## `crates/physics/src/testing.rs`

- `CarConfig`: The per-car fields the fixture roster authors; tests copy one and override what they exercise.
- `wheel_hardpoints`: Wheel hardpoints (x, z) in the order FL, FR, RL, RR, with the origin on the body centre.
- `fixture_cars`: Four synthetic cars: light RWD, FWD hatch, heavy RWD coupe, AWD.
- `baseline_car`: The baseline synthetic car the flat-ground tests settle.
- `template`: A whole car setup to start synthetic cars from: the default config on the catalogue's first car, whose own numbers `synthetic_setup` replaces. Its suspension geometry, tyre trail and camber loss, and dampers are neutral, so a test that needs them sets its own.
- `synthetic_setup`: A car setup for a synthetic car: body, hull and wheel geometry come from `car`, every other tunable from `template`, so tests never name a catalogue car.

## `crates/physics/src/tree_fall.rs`

- `should_fell_sized`: True when a crash at `speed_mps` fells a tree of visual `size`; a non-positive threshold never fells.
- `plough_keep`: Fraction of the shed forward momentum a felled tree of `size` gives back to the car, in [0, 1].
- `plough_restore_velocity`: The linear velocity after ploughing through felled trees: returns `keep` of the horizontal shed velocity, never above `approach_speed`.
- `stopped_by`: `v` without the speed going into an obstacle that was touched in the same tick; `away` points from the obstacle to the car. It never slows the car more than the solver did (`post_vel`).

## `crates/physics/src/vehicle.rs`

- `(module)`: Godot's `VehicleBody3D` suspension (ray casts, springs, dampers, impulses) on the Jolt shim, which the handling was tuned with; the sync reads nothing from last tick except each wheel's old suspension length, so a restore re-runs it once. The friction and wheel-rotation half is a no-op for this game (friction slip, brake and engine force are all 0; the drivetrain applies the tyre forces) and is left out.
- `bump_start`: Compression, as a share of rest length, where the bump stop starts, and how many spring rates it adds at full compression (0 = none).
- `geometry`: This axle's suspension geometry (all 0 = neutral) and which side the wheel is on (+1 right, -1 left).
- `ride_compression`: How far the spring is compressed with the car standing still (`g / (4 × spring rate)`): authored geometry holds at this ride height.
- `travel_from_ride`: Suspension travel from ride height in metres, positive = bumped: what the geometry curves are a function of.
- `bump_force`: The progressive extra push near the end of travel, growing with the square of how far into the stop it is.
- `damper_wear`: Share of the damper's strength lost to crashes.
- `sync`: As Godot's `VehicleBody3D::_body_state_changed` after the rigid-body sync: caches the body's state, ray-casts every wheel and pushes the suspension impulses into the body.

## `crates/physics/src/wasm_stubs.rs`

- `__funcs_on_exit`: wasm-ld wraps every export in __wasm_call_ctors/__wasm_call_dtors; the dtors path calls through the function table before the module is set up. A browser module never exits, so nothing needs running. These replace the whole of libc's atexit.c, so that archive member is never linked (no duplicates).
- `_initialize`: With --entry=_initialize wasm-ld treats the module as a reactor and stops wrapping every export in __wasm_call_ctors/__wasm_call_dtors (which re-ran C++ static constructors on every call, in every worker).

## `crates/physics/src/world.rs`

- `set_name`: Names a body, so recorded contacts can say what the car touched.
- `pre_step`: As Godot's `JoltBody3D::_integrate_forces`, for every active dynamic body: damp the velocities, then add gravity as a force.

## `crates/physics/tests/car_behaviour.rs`

- `(module)`: Behaviour of the car on flat ground. Cars are synthetic (`physics::testing`) on the default config.
- `radiator_broken_by_a_wall`: Sends a settled car into a wall just beyond the side of it facing `toward`, at a multiple of `kmh_to_break_the_radiator`.
- `kmh_to_break_the_radiator`: The speed whose HP loss dents exactly `radiator_breaks_at_m` at the point of contact. The nose point sits a little off a real contact, so a real hit needs somewhat more.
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

## `crates/physics/tests/no_alloc.rs`

- `JOLT_MIN_ALIGN`: Jolt allocates through `sys::tappa_alloc`, which asks for at least 16-byte alignment, and its broad phase makes a tree node on most steps. Those are Jolt's own, so blocks aligned to 16 or more are not counted. Nothing the car code stores needs more than 8; a SIMD type that did would slip past the test.
- Not covered, because they are events rather than driving: felling a tree, streaming tree tiles, driving through a bush (`BushField::step` collects the bushes the car is in), and `impacts` growing until the game drains it.

## `crates/physics/tests/trees.rs`

- `row`: Three trees in the single 100 m tile, in a row along x at z = 0: two tall, then one too short for a hitbox.
