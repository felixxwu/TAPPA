# Rust simulation crates (Phase 4)

**Source:** `crates/gdcompat`, `crates/synth`, `crates/level`, `crates/terrain`, `crates/engine_sim`, `crates/parity`, `crates/physics`, `tools/parity_export.gd`, `tools/godot_ref.sh`, `tools/dep_guard.sh`, `clippy.toml`
**Tests:** `test_parity_export.gd`, `test_features_docs.gd`, `test_parity_checklist.gd` (Rust: `cargo test -p parity`)

Plain-Rust ports of the simulation core (plan: `todo/2026-11-29-phase-4-plan.md`). The tests that compared them with Godot's output were removed in December 2026, as the Rust game now goes its own way; `crates/parity` keeps the Rust-only tests (`car_behaviour`, `config`, `planner`, `world_stream`) and `parity::reference`, which finds the recorded `car_setup.json` that tests build synthetic cars from.

## Tools

- `tools/parity_export.tscn -- --only=<name> --out=build/parity` runs `tools/parity/<name>.gd` (`static func export(dir)`); an unknown name exits 1. Each work package adds its own module and never edits the dispatcher.
- `parity::reference(name)` returns `build/parity/<name>`; a missing file skips the test (`None`) unless `TAPPA_PARITY_REQUIRED` is set, in which case it panics.
- `tools/godot_ref.sh` fetches Godot 4.6.3's C++ sources into `build/godot_ref/` for line-by-line ports.
- `clippy.toml` bans `Instant::now`, `SystemTime::now` and `thread::sleep`; CI runs clippy with `-D clippy::disallowed_methods` over the sim crates. `tools/dep_guard.sh` keeps GPU, window, audio and browser crates out of them.

## gdcompat

Godot-exact RNG, scalar helpers and f32 math types (`crates/gdcompat/src/lib.rs`), ported from `build/godot_ref/`.

- `Rng`: PCG32 as `random_pcg.h` defines it (`seed`, `state` / `set_state`, `randi`, `randf`, `randf_range` in f32, `randi_range`); `fnv1a32` is `RngStreams.fnv1a32`.
- Scalars follow GDScript's f64 globals: `smoothstep`, `lerpf`, `move_toward`, `clampf`, `fposmod`, `wrapf`.
- `Vec3`, `Basis` (row-major like Godot), `Transform3D`, `Color::html` hold only the operations the ported scripts call; there is no `Quaternion` because none of them use it. Add an op by copying it from `build/godot_ref/core/math/`.

## synth

`crates/synth` ports `engine_audio_synth.gd` (`Synth::new(&SynthConfig, mix_rate)`, `fill`, `soft_clip`, `attenuation_db`) and the `engine_audio_feed.gd` latch (`Feed::publish` / `render`; the blow-off, nitrous-trigger and nitrous-empty cues are counters, so each fires on exactly one render). `SynthConfig` holds only the `GameConfig` fields `_init` reads, plus `firing_phases()` (`GameConfig.engine_firing_phases`). Floats are `f64` and the tables and output `f32`, as in GDScript; transcendentals go through `libm`. The noise table uses a private PCG32 (seed 1, Godot's default increment) in `synth`, because `gdcompat` was not ready; switch it to `gdcompat::Rng` when that lands. Single-threaded: no mutex, no worker thread.


## level

`crates/level`: the runtime terrain queries over `assets::LevelBake` (the reader stays in `assets`; `level::Bake` wraps it). Not ported: the bake-time road build, junctions. The sat-nav `route` / `route_ids` / `is_junction` live in `game::world_systems::deliveries` (graph over `Roads`).

- `Bake` (`bake.rs`) is `LevelBake`'s `height` / `grid_height` / `cell` / `frame_texel` / `frame_tarmac` / `road_nearest` / `nearest_sample` / `surface_at` / `patch_distance` / `spawn_pose` / `road_pose`.
- `Roads` (`roads.rs`) is the `LevelData` that `LevelBake._roads()` builds (`bucket_samples`, `bucket_patches`, `nearest_sample`, `nearest`, `road_frame` with no junctions, `patch_at`, `polygon_distance`, `surface_at`, `road_pose`). `Roads::new` takes the arrays, so tests build a synthetic one.
- Number rules (`vec.rs`): GDScript scalars are f64 and Vector2/3/4 components are f32, so each query rounds to f32 exactly where Godot does. `looking_at` returns the identity for a zero or `up`-parallel target, as Godot does after its error (a zero-length road segment hits this). Plain f32/f64 maths, not `gdcompat`.
- Unit tests (`cargo test -p level`) run on a tiny synthetic bake.

## terrain

`crates/terrain` ports the pure build path of `level_streamer.gd` (no planner, budgets, `_restitch`, upload or attach; those are Phase 5.1) and the cover reads of `ground_cover.gd`. Ground-cover placement (`placements`, `build_tuft`) is not ported.

- `Terrain::new(level::Bake, &level_json, Settings, Tuning)`: `Settings` is `LevelStreamer.Settings`' geometry fields (defaults copy it), `Tuning` the two `GameConfig` fields the colouring reads (`level_ao_bush_ground`, `snow_bank_width_m`; defaults copy `game_config.gd`, and nothing overrides them in the replay).
- `job(Level, coord)` gives a `Job` (origin as f32 like `Vector2`, size, stride, `n`, halo: 1 except far). `heights(&job)` is `_compute_heights`; `build(&job, mask)` is `_compute_arrays` + `_stitch` + `_finish_arrays` and returns `Chunk { heights, arrays (verts, colors, uvs, uv2s), stitch }`. `mask` only applies to near tiles. `snow_at`, `stitch`, `collision_tile(tile, Near | Mid)` (the samples `_collide_tile` cuts, plus stride and body position).
- Free functions (`mesh.rs`): `perimeter`, `edge_cell`, `indices_for`, `covered`, `tile_samples`, `stitch_mask(tile, near_coming)`, `mesh_height`. `cover.rs`: `decode_cover` (webp via `assets::level_json`, else rle or raw), `rle_decode`, `decode_biome`, `tints`, `bush_ids`, `cover_id`, `hash2`, `bush_shade`, `ground_multiplier`.
- Number rules: heights are f32, `bake.height` f64 as in GDScript, vertex maths in f32 through `gdcompat::Vec3` (normal, sun dot), colour maths through f64 as GDScript does; the stitch adds `w * delta` in f64 and rounds back to f32.
- Unit tests (`cargo test -p terrain`) run on a synthetic bake: stitch, stitch mask, `covered`, hole index counts and skirts, a fully covered chunk drawing nothing, snow, collision from near and mid grids.

## engine_sim

`crates/engine_sim`. Engine and drivetrain halves are landed.

- `config.rs` -> `EngineConfig`: the `GameConfig` fields `engine.gd` reads, as plain f64 / bool / `Vec<f64>` (defaults copy `game_config.gd`), plus `has_nitrous`, `has_supercharger_physics`, `has_forced_induction`.
- `engine.rs` -> `Engine`: a line-for-line port of `scripts/engine.gd` (`step`, killed / limiter / misfire / turbo / nitrous, shift logic, `rev_limit_scale` via `set_rev_limit_scale`, `reset`, `refresh_fitment`) and the pure statics (`misfire_rate`, `boost_*`, `turbo_*`, `supercharger_*`). Fields drop the GDScript underscore (`_torque_ramp` -> `torque_ramp`); `snapshot()` / `restore(&serde_json::Value)` keep the GDScript key names, so the golden's `drivetrain.engine` object restores directly. `rng_state` is read as `i64` and stored as `u64`.
- Randomness: a private `Pcg32` in `engine.rs` (Godot `RandomPCG` seed / `rand` / `randf` / `randf_range`, f32 maths for the float draws) because `gdcompat::Rng` was not there yet. Swap it for `gdcompat::Rng` when that lands. `Engine::new` seeds it with 0; the caller seeds it with `fnv1a32("{game_seed}/engine/{id}")` (`RngStreams.make`).
- `drivetrain.rs` -> `Drivetrain`: a port of `scripts/drivetrain.gd` with no physics world. `step(&Chassis, &[WheelIn], Option<&dyn Surface>, delta, &Controls)` takes the body and the per-wheel raycast results Godot reported and returns `DriveOut.forces` (`(force, offset)` pairs in `apply_force` order: long then lat per live wheel). Same f32 narrowing points as GDScript (`Vector2` slip, `fwd * impulse / delta`). `DrivetrainConfig::from_json` reads a `GameConfig` dump plus the per-condition weather grip table; `engine_config_from_json` does the same for `EngineConfig`. Accessors for car.rs: `front_axle_state`, `wheel_force_n`, `wheel_grip_usage`, `drive_wheelspin_excess`, `is_wheel_driven`, `front_axle_driven`, `driveline_omega`, `live_contacts`, and the free fn `deep_snow_force`.
- `tire.rs`: `grip_curve`, `grip_fraction`, `low_speed_grip_boost`, `load_factor`, `surface_mult` (snow and tarmac channels, exclusive), `surface_blend`. `surface.rs`: the `Surface` trait (`impl for level::Bake`) and `surface_tire_params`.
- Recording (the Godot half): `Drivetrain.on_step` is a static `Callable`, off by default; when set, `step()` calls it once at the end with `(drivetrain, [delta, throttle, brake, handbrake, declutch], snapshot before, snapshot after, [[force, offset], ...])`. `benchmark/parity_out.gd` (`ParityOut`) sets it; `benchmark/level_replay.gd --parity-out=<dir>` writes `car_setup.json` (config dump, drive mode, weather grip table, per-wheel hardpoint and `VehicleWheel3D` editor properties, body mass / inertia / shapes) and `drive.jsonl` (one row per step: tick, args, chassis basis / origin / velocities / mass, per-wheel contact, recorded `surface_at` weights, tile levels, live weather / snow / global grip, before, after, forces; floats at full precision). `ParityOut.setup_of(drivetrain)` builds the setup dict (also used by `tools/parity/car_setups.gd` for every catalogue car). `tools/parity/drive.gd` runs that replay headless (physics on the main thread, via a temporary `override.cfg`) and errors if a `ParityOut:` message appears.
- Tests live in `engine.rs` (`#[cfg(test)]`): ports of `test_engine_logic.gd` and the engine-only parts of `test_engine.gd` on a synthetic config.

## physics

`crates/physics` wraps Jolt (`cpp/shim.{h,cpp}`, `src/sys.rs`, `src/lib.rs`). The spike API (`World::new`, `add_body`, `Shape::heightfield`) is untouched; the Godot-matching API sits beside it.

- Godot-matching world: `World::new_godot` (Godot's `JoltSpace3D` settings: 10 velocity / 2 position steps, Baumgarte 0.2, slop and speculative distance 0.02, sleep 0.5 s at 0.03 m/s). `add_body_ex` takes a `BodySpec` (Godot layer and mask, mass override, sleeping, linear cast, contact reports). Layer and mask live in the body's user data and are checked in contact validation, because Jolt object layers are only 16 bits.
- Shapes: `Shape::height_map_godot` (what `JoltHeightMapShape3D` builds, reversed rows and the z flip), `scaled`, `with_center_of_mass` (an offset-centre-of-mass shape), `transformed`. A perfectly flat field gets a 1 m height range: without it Jolt 5.4 reads past the field's edge and asserts (`godot_height_field`).
- Forces: `add_force(_at)`, `add_torque`, `add_impulse(_at)`, `add_torque_impulse`; points are offsets from the body origin, as in Godot. `mass_state` gives local and world inverse inertia, inverse mass and centre of mass. `cast_ray` is Godot's `intersect_ray` (back faces hit). `contacts` lists what the last step found.
- `world::GodotWorld` adds Godot's own per-tick rules: damping `v *= max(1 - damp * dt, 0)` and gravity as a force, both before the Jolt update, for active bodies only.
- Known gaps: Godot's double-sided height map wrapper is not ported (it matters for body contacts only; rays already hit back faces). No sleeping scenario in the probe yet. `tools/godot_ref.sh` should also fetch the jolt double_sided, shape_3d, project_settings, direct_space_state and body/object/shaped_object files that were read for this.

## physics damage

- `damage.rs` -> `Damage` / `DamageConfig` / `DamageSnapshot`: whole port of `scripts/damage_model.gd` (state in f64 like GDScript floats; the wheel-toe RNG is gdcompat's `Rng`, seeded `fnv1a32("{game_seed}/damage/0")` like `RngStreams.make("damage")`). `DamageConfig` is a plain struct holding the `GameConfig` knobs it reads (script defaults, plus `gravity` = 9.8 since `project.godot` doesn't override it). Signals become return values: `register_deceleration` returns the HP lost (the caller emits the impact cue with the contact point), `gave_up_count` counts `gave_up` emissions. `snapshot` / `restore` mirror `DamageModel.snapshot()` (toe is an array in `WHEEL_NAMES` order, not a dict).
- `tree_fall.rs`: only `should_fell_sized`, `plough_keep`, `plough_restore_velocity` (with `TreeFallConfig`); the animation helpers stay Godot-side.
- `testing.rs`: data and builders only (`FlatGround`, `CarConfig`, `fixture_cars()` from `car_fixtures.gd`, `baseline_car()`), for the car port's behaviour tests.
- Tests (`#[cfg(test)]` in each file): behaviour ports of `test_damage_model.gd`, synthetic input, no pinned tuning values.
- Skipped from `test_damage_model.gd`: the `Save` profile setup/teardown (persistence is Godot-side); `damaged` signal payload assertions (no signals in Rust; the return value is checked instead); `has_signal("wrecked")` and `watch_signals` / `assert_signal_*` (replaced by `gave_up_count`); `test_thermal ... misfire_level(Config.data)` (uses the ambient config; ported against the synthetic one); `fell_speed_kmh`/`fall_angle` and the rest of `tree_fall.gd` (not ported). Not skipped but not run on the Mac: no Rust toolchain here, so these compile and run first in CI.
- Rust dependency added: `physics` now depends on `gdcompat` (`crates/physics/Cargo.toml`).

## physics car

`crates/physics/src/{vehicle,car,restore}.rs` port `VehicleBody3D` suspension and `scripts/car.gd` (`_timed_physics_process`, `_integrate_forces`, snapshot) onto the Jolt shim.

- Restore (`restore::restore_car`) sets the recorded pose and the node's cached velocity, then runs `Vehicle::sync` once: the true Jolt velocity is the cached one plus the suspension impulses.
- Hull is the convex hull of the 16 `points` that `benchmark/parity_out.gd` records from the car's convex shape into `car_setup.json` (`Shape::convex_hull`, convex radius `margin()`). Angular damp 0.1 is the Godot default (`Car` doc line).
- Wheel `position` tolerance is 5e-4: f32 quantisation at world coordinates around 1700.
- Damage uses `physics::damage::Damage` directly from `Car::after_step` (impact, regen, thermal).
- Static world (`physics/src/static_world.rs`): `Trees` (one compound body per 100 m tile within `level_tree_collision_m`, boxes from the bake `tree_xf`; `hit`/`fell` feed `tree_fall`, `Car::react_to_trees`) and `Fences` (fence and hedge span boxes per 250 m chunk, from the level JSON `fences`, bake height and road distance). `update` adds and removes tiles/chunks in sorted order, never `HashMap` order, because Jolt reuses freed body ids. Built from level data, not from Godot. Terrain tiles come from `terrain::collision_tile`. `Shape::compound_boxes` makes the compound; contacts carry `sub_a`/`sub_b` (the box ids).
- Bushes (`physics/src/bushes.rs`, `bush_field.gd`): ground-cover bushes have no body; a fresh entry above `bush_min_speed_kmh` gives a central soft-drag impulse and a yaw torque impulse between `physics_process` and the step (`Car::tick`'s `bushes`). Spots come from `terrain::cover::bush_spots` per 32 m cover tile, one `BushField` per bush layer, each remembering the bushes the car was inside. These were the unexplained jolts with no contacts (first at tick 1898).
- Wind (`car.rs` `Wind`, `wind_magnitude`, `Car::wind`, `wind_odometer`; `crosswind.gd`), deep-snow drag (`apply_deep_snow_drag`, uses the drivetrain's per-contact `road_weight`) and `Car::reset_to` (queued pose applied in `after_step`, like `_pending_reset`) are ported. `spawn` turns on wind when the setup's weather is `storm`; tests set `car.wind` directly. No golden tick has wind, snow or a reset, so these are covered by behaviour tests only.
- Behaviour tests: `crates/parity/tests/car_behaviour.rs` (28 tests, flat ground, a synthetic car from `physics::testing::synthetic_setup` that takes only the untuned config defaults from `build/parity/car_setup.json`; they skip when that file is missing). Ported from `test_car.gd` (settle, accelerate, lock, handbrake hold, reset, drag, downforce, spin assist, level assist, head-on HP, crosswind), `test_grip_servo_steering.gd` (the pure servo and friction-circle functions, standstill lock, centring, airborne direct input, steering while braking) and `test_car_snapshot.gd` (stable, JSON safe, restore round trip), plus deep snow.
- Skipped from the GDScript files: tests that read a catalogue car, the shop or `apply_car` (engine swaps, centre-of-mass from `weight_front`, wheel textures, brake bias, aero kits, `apply_owned`), `is_held`/throttling readouts and the engine and damage snapshot coverage checks (UI and GDScript-only API), roll-influence pitch and caster (Jolt-vs-tuning measurements), heading hold under a locked yaw axis, the zero-HP and misfire and rev-cap damage links (covered by `damage.rs`), the front-axle-state load weighting tests, slope climbing and reversing slip-angle tests (need terrain or tuned values), and the counter-steer rate tests.

- Ragdolls (`physics/src/ragdoll.rs`, for the spectator port): `Ragdolls::new(RagdollSpec::new(radius, height, mass))` builds one shared `Shape::capsule` (Godot `CapsuleShape3D` semantics: `height` is the full length with caps). `spawn(&mut GodotWorld, pos, lin_vel, ang_vel) -> id` adds an upright dynamic body (layer `1 << 4`, mask 1, `RigidBody3D` default damping 0.1 / 0.1 (Godot 4 `default_angular_damp` is 0.1, not 1.0; with 1.0 the tumble spin died ten times too fast and ragdolls ended metres off), no CCD, may sleep); `pos` is the capsule centre, use `body_y(ground)` (`SpectatorGroup.ragdoll_body_y`). `pose(gw, id)` gives position, rotation xyzw, velocities and `sleeping`; `remove` frees the body. The knock recipe maths is `knock_launch_velocity` and `knock_spin_scale` (random unit axis x `spectator_knock_spin` x scale is the caller's). Step them with `GodotWorld::step` like any dynamic body; a pool is unnecessary (create and remove are cheap). Ragdolls collide with the car unless `World::ragdolls_ignore(car.id)` is set (Godot gives each ragdoll a collision exception with the car); `Spectators::tick` sets it every tick.

