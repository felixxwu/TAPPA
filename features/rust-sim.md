# Rust simulation crates (Phase 4)

**Source:** `crates/gdcompat`, `crates/synth`, `crates/level`, `crates/terrain`, `crates/engine_sim`, `crates/parity`, `crates/physics`, `tools/parity_export.gd`, `tools/parity_check.sh`, `tools/godot_ref.sh`, `tools/dep_guard.sh`, `clippy.toml`
**Tests:** `test_parity_export.gd`, `test_features_docs.gd`, `test_parity_checklist.gd` (Rust: `cargo test -p parity`, run in the `neutral` CI job through `tools/parity_check.sh`)

Plain-Rust ports of the simulation core (plan: `todo/2026-11-29-phase-4-plan.md`). Each port is checked against what Godot itself computes: Godot writes `build/parity/` in CI on every run (a recording, never blessed), and the tests in `crates/parity/tests/` compare. The only blessed input is `goldens/car_step.jsonl.gz`.

## Harness

- `tools/parity_export.tscn -- --only=<name> --out=build/parity` runs `tools/parity/<name>.gd` (`static func export(dir)`); an unknown name exits 1. Each work package adds its own module and never edits the dispatcher.
- `tools/parity_check.sh` runs every exporter, then each `crates/parity/tests/*.rs` with `TAPPA_PARITY_REQUIRED=1`, and prints one `parity_check: <name> ok|FAILED` line per piece.
- `parity::reference(name)` returns `build/parity/<name>`; a missing file skips the test (`None`) unless `TAPPA_PARITY_REQUIRED` is set, in which case it panics.
- `tools/godot_ref.sh` fetches Godot 4.6.3's C++ sources into `build/godot_ref/` for line-by-line ports.
- `clippy.toml` bans `Instant::now`, `SystemTime::now` and `thread::sleep`; CI runs clippy with `-D clippy::disallowed_methods` over the sim crates. `tools/dep_guard.sh` keeps GPU, window, audio and browser crates out of them.
- CI: the `neutral` job runs `tools/parity_check.sh` and uploads `build/parity/`; `rust-web`, `rust-apple` and `rust-android` compile the sim crates only.

## gdcompat

Godot-exact RNG, scalar helpers and f32 math types (`crates/gdcompat/src/lib.rs`), ported from `build/godot_ref/`.

- `Rng`: PCG32 as `random_pcg.h` defines it (`seed`, `state` / `set_state`, `randi`, `randf`, `randf_range` in f32, `randi_range`); `fnv1a32` is `RngStreams.fnv1a32`.
- Scalars follow GDScript's f64 globals: `smoothstep`, `lerpf`, `move_toward`, `clampf`, `fposmod`, `wrapf`.
- `Vec3`, `Basis` (row-major like Godot), `Transform3D`, `Color::html` hold only the operations the ported scripts call; there is no `Quaternion` because none of them use it. Add an op by copying it from `build/godot_ref/core/math/`.
- Parity: `tools/parity/gdcompat.gd` writes `build/parity/gdcompat.jsonl` (one case per line, every number a hex bit pattern, inputs included) and `crates/parity/tests/gdcompat.rs` compares bit for bit. If a trig case (`baxis_angle`, `vrotated_*`) ever differs by an ulp between platforms, loosen only those.

## synth

`crates/synth` ports `engine_audio_synth.gd` (`Synth::new(&SynthConfig, mix_rate)`, `fill`, `soft_clip`, `attenuation_db`) and the `engine_audio_feed.gd` latch (`Feed::publish` / `render`; the blow-off, nitrous-trigger and nitrous-empty cues are counters, so each fires on exactly one render). `SynthConfig` holds only the `GameConfig` fields `_init` reads, plus `firing_phases()` (`GameConfig.engine_firing_phases`). Floats are `f64` and the tables and output `f32`, as in GDScript; transcendentals go through `libm`. The noise table uses a private PCG32 (seed 1, Godot's default increment) in `synth`, because `gdcompat` was not ready; switch it to `gdcompat::Rng` when that lands. Single-threaded: no mutex, no worker thread.

Parity: `tools/parity/synth.gd` expands `tools/parity/synth_cases.json` (idle, sweep with limiter, throttle and shift cuts, turbo with BOV and antilag, supercharger with gear whine, nitrous) and drives `EngineAudioSynth` through `EngineAudioFeed`. It writes `build/parity/synth.tapn`: a `u32` LE header length, a JSON header (f64 values as hex of their LE bytes, the resolved config, firing phases, expanded blocks, Godot's noise table), then mono `f32` LE samples. This file does not use the `.tapn` container of `features/neutral-format.md`. `crates/parity/tests/synth.rs` replays the blocks through `Feed` and requires a bit-identical noise table, equal firing phases and every sample within 1e-5, printing the worst difference per case.

## level

`crates/level`: the runtime terrain queries over `assets::LevelBake` (the reader stays in `assets`; `level::Bake` wraps it). Not ported: the bake-time road build, junctions and `route` (no Phase 4 consumer).

- `Bake` (`bake.rs`) is `LevelBake`'s `height` / `grid_height` / `cell` / `frame_texel` / `frame_tarmac` / `road_nearest` / `nearest_sample` / `surface_at` / `patch_distance` / `spawn_pose` / `road_pose`.
- `Roads` (`roads.rs`) is the `LevelData` that `LevelBake._roads()` builds (`bucket_samples`, `bucket_patches`, `nearest_sample`, `nearest`, `road_frame` with no junctions, `patch_at`, `polygon_distance`, `surface_at`, `road_pose`). `Roads::new` takes the arrays, so tests build a synthetic one.
- Number rules (`vec.rs`): GDScript scalars are f64 and Vector2/3/4 components are f32, so each query rounds to f32 exactly where Godot does. `looking_at` returns the identity for a zero or `up`-parallel target, as Godot does after its error (a zero-length road segment hits this). Plain f32/f64 maths, not `gdcompat`.
- Parity: `tools/parity/level_queries.gd` writes `level_queries.bin` (Godot's answers at a grid, road-side and patch-corner points on Hafren); `crates/parity/tests/level.rs` reads the Hafren bake (fetched by `tools/fetch_bakes.sh`) and requires `height` / `grid_height` / `frame_tarmac` / `nearest_sample` exact, the rest within 1 ulp of f32, and prints the count of 1-ulp cases.
- Unit tests (`cargo test -p level`) run on a tiny synthetic bake.

## terrain

`crates/terrain` ports the pure build path of `level_streamer.gd` (no planner, budgets, `_restitch`, upload or attach; those are Phase 5.1) and the cover reads of `ground_cover.gd`. Ground-cover placement (`placements`, `build_tuft`) is not ported.

- `Terrain::new(level::Bake, &level_json, Settings, Tuning)`: `Settings` is `LevelStreamer.Settings`' geometry fields (defaults copy it), `Tuning` the two `GameConfig` fields the colouring reads (`level_ao_bush_ground`, `snow_bank_width_m`; defaults copy `game_config.gd`, and nothing overrides them in the replay).
- `job(Level, coord)` gives a `Job` (origin as f32 like `Vector2`, size, stride, `n`, halo: 1 except far). `heights(&job)` is `_compute_heights`; `build(&job, mask)` is `_compute_arrays` + `_stitch` + `_finish_arrays` and returns `Chunk { heights, arrays (verts, colors, uvs, uv2s), stitch }`. `mask` only applies to near tiles. `snow_at`, `stitch`, `collision_tile(tile, Near | Mid)` (the samples `_collide_tile` cuts, plus stride and body position).
- Free functions (`mesh.rs`): `perimeter`, `edge_cell`, `indices_for`, `covered`, `coarse_mesh` (holes and skirts; `cells` replaces the bit mask for horizon blocks), `tile_samples`, `stitch_mask(tile, near_coming)`, `mesh_height`. `cover.rs`: `decode_cover` (webp via `assets::level_json`, else rle or raw), `rle_decode`, `decode_biome`, `tints`, `bush_ids`, `cover_id`, `hash2`, `bush_shade`, `ground_multiplier`.
- Number rules: heights are f32, `bake.height` f64 as in GDScript, vertex maths in f32 through `gdcompat::Vec3` (normal, sun dot), colour maths through f64 as GDScript does; the stitch adds `w * delta` in f64 and rounds back to f32.
- Parity: `crates/parity/tests/terrain.rs` rebuilds every chunk variant (level, coord, n, stitch mask) of `build/neutral/level_geometry.tapn` from the Hafren bake from `tools/fetch_bakes.sh` and `.json` and requires vertex, colour, uv and uv2 arrays bit-identical and the index lists equal. Skips when a file is missing (panics with `TAPPA_PARITY_REQUIRED`).
- Unit tests (`cargo test -p terrain`) run on a synthetic bake: stitch, stitch mask, `covered`, hole index counts and skirts, a fully covered chunk drawing nothing, snow, collision from near and mid grids.

## engine_sim

`crates/engine_sim`. Engine and drivetrain halves are landed.

- `config.rs` -> `EngineConfig`: the `GameConfig` fields `engine.gd` reads, as plain f64 / bool / `Vec<f64>` (defaults copy `game_config.gd`), plus `has_nitrous`, `has_supercharger_physics`, `has_forced_induction`.
- `engine.rs` -> `Engine`: a line-for-line port of `scripts/engine.gd` (`step`, killed / limiter / misfire / turbo / nitrous, shift logic, `rev_limit_scale` via `set_rev_limit_scale`, `reset`, `refresh_fitment`) and the pure statics (`misfire_rate`, `boost_*`, `turbo_*`, `supercharger_*`). Fields drop the GDScript underscore (`_torque_ramp` -> `torque_ramp`); `snapshot()` / `restore(&serde_json::Value)` keep the GDScript key names, so the golden's `drivetrain.engine` object restores directly. `rng_state` is read as `i64` and stored as `u64`.
- Randomness: a private `Pcg32` in `engine.rs` (Godot `RandomPCG` seed / `rand` / `randf` / `randf_range`, f32 maths for the float draws) because `gdcompat::Rng` was not there yet. Swap it for `gdcompat::Rng` when that lands. `Engine::new` seeds it with 0; the caller seeds it with `fnv1a32("{game_seed}/engine/{id}")` (`RngStreams.make`).
- `drivetrain.rs` -> `Drivetrain`: a port of `scripts/drivetrain.gd` with no physics world. `step(&Chassis, &[WheelIn], Option<&dyn Surface>, delta, &Controls)` takes the body and the per-wheel raycast results Godot reported and returns `DriveOut.forces` (`(force, offset)` pairs in `apply_force` order: long then lat per live wheel). Same f32 narrowing points as GDScript (`Vector2` slip, `fwd * impulse / delta`). `DrivetrainConfig::from_json` reads a `GameConfig` dump plus the per-condition weather grip table; `engine_config_from_json` does the same for `EngineConfig`. Accessors for car.rs: `front_axle_state`, `wheel_force_n`, `wheel_grip_usage`, `drive_wheelspin_excess`, `is_wheel_driven`, `front_axle_driven`, `driveline_omega`, `live_contacts`, and the free fn `deep_snow_force`.
- `tire.rs`: `grip_curve`, `grip_fraction`, `low_speed_grip_boost`, `load_factor`, `surface_mult` (snow and tarmac channels, exclusive), `surface_blend`. `surface.rs`: the `Surface` trait (`impl for level::Bake`) and `surface_tire_params`.
- Recording (the Godot half): `Drivetrain.on_step` is a static `Callable`, off by default; when set, `step()` calls it once at the end with `(drivetrain, [delta, throttle, brake, handbrake, declutch], snapshot before, snapshot after, [[force, offset], ...])`. `benchmark/parity_out.gd` (`ParityOut`) sets it; `benchmark/level_replay.gd --parity-out=<dir>` writes `car_setup.json` (config dump, drive mode, weather grip table, per-wheel hardpoint and `VehicleWheel3D` editor properties, body mass / inertia / shapes) and `drive.jsonl` (one row per step: tick, args, chassis basis / origin / velocities / mass, per-wheel contact, recorded `surface_at` weights, tile levels, live weather / snow / global grip, before, after, forces; floats at full precision). `tools/parity/drive.gd` runs that replay headless (physics on the main thread, via a temporary `override.cfg`) and errors if a `ParityOut:` message appears.
- Parity: `crates/parity/tests/drive.rs` restores each row's "before", steps with the recorded surface weights, and compares "after" (f64, relative 1e-9) and the forces (f32, relative 1e-5). Skips when `build/parity/car_setup.json` or `drive.jsonl` is missing (panics with `TAPPA_PARITY_REQUIRED`).
- Tests live in `engine.rs` (`#[cfg(test)]`): ports of `test_engine_logic.gd` and the engine-only parts of `test_engine.gd` on a synthetic config. The golden row-200 engine round trip belongs in `crates/parity` (needs the gz reader).

## physics

`crates/physics` wraps Jolt (`cpp/shim.{h,cpp}`, `src/sys.rs`, `src/lib.rs`). The spike API (`World::new`, `add_body`, `Shape::heightfield`) is untouched; the Godot-matching API sits beside it.

- Godot-matching world: `World::new_godot` (Godot's `JoltSpace3D` settings: 10 velocity / 2 position steps, Baumgarte 0.2, slop and speculative distance 0.02, sleep 0.5 s at 0.03 m/s). `add_body_ex` takes a `BodySpec` (Godot layer and mask, mass override, sleeping, linear cast, contact reports). Layer and mask live in the body's user data and are checked in contact validation, because Jolt object layers are only 16 bits.
- Shapes: `Shape::height_map_godot` (what `JoltHeightMapShape3D` builds, reversed rows and the z flip), `scaled`, `with_center_of_mass` (an offset-centre-of-mass shape), `transformed`.
- Forces: `add_force(_at)`, `add_torque`, `add_impulse(_at)`, `add_torque_impulse`; points are offsets from the body origin, as in Godot. `mass_state` gives local and world inverse inertia, inverse mass and centre of mass. `cast_ray` is Godot's `intersect_ray` (back faces hit). `contacts` lists what the last step found.
- `world::GodotWorld` adds Godot's own per-tick rules: damping `v *= max(1 - damp * dt, 0)` and gravity as a force, both before the Jolt update, for active bodies only.
- Parity probe: `tools/parity/jolt_probe.gd` writes `build/parity/jolt_probe.json` (f32 bit patterns). `crates/parity/tests/jolt_probe.rs` checks R1 (a free box with custom centre of mass and scripted forces: per-tick restore within 1e-5, free run within 1e-3, inverse inertia within 1e-6) and R2 (2,000 wheel rays on real Hafren near and mid tiles cut with `LevelStreamer.tile_samples`: same hit or miss, point and normal within 1e-5).
- Known gaps: Godot's double-sided height map wrapper is not ported (it matters for body contacts only; rays already hit back faces). No sleeping scenario in the probe yet. `tools/godot_ref.sh` should also fetch the jolt double_sided, shape_3d, project_settings, direct_space_state and body/object/shaped_object files that were read for this.

## physics damage

- `damage.rs` -> `Damage` / `DamageConfig` / `DamageSnapshot`: whole port of `scripts/damage_model.gd` (state in f64 like GDScript floats; the wheel-toe RNG is gdcompat's `Rng`, seeded `fnv1a32("{game_seed}/damage/0")` like `RngStreams.make("damage")`). `DamageConfig` is a plain struct holding the `GameConfig` knobs it reads (script defaults, plus `gravity` = 9.8 since `project.godot` doesn't override it). Signals become return values: `register_deceleration` returns the HP lost (the caller emits the impact cue with the contact point), `gave_up_count` counts `gave_up` emissions. `snapshot` / `restore` mirror `DamageModel.snapshot()` (toe is an array in `WHEEL_NAMES` order, not a dict).
- `tree_fall.rs`: only `should_fell_sized`, `plough_keep`, `plough_restore_velocity` (with `TreeFallConfig`); the animation helpers stay Godot-side.
- `testing.rs`: data and builders only (`FlatGround`, `CarConfig`, `fixture_cars()` from `car_fixtures.gd`, `baseline_car()`), for the car port's behaviour tests.
- Tests (`#[cfg(test)]` in each file): behaviour ports of `test_damage_model.gd`, synthetic input, no pinned tuning values.
- Skipped from `test_damage_model.gd`: the `Save` profile setup/teardown (persistence is Godot-side); `damaged` signal payload assertions (no signals in Rust; the return value is checked instead); `has_signal("wrecked")` and `watch_signals` / `assert_signal_*` (replaced by `gave_up_count`); `test_thermal ... misfire_level(Config.data)` (uses the ambient config; ported against the synthetic one); `fell_speed_kmh`/`fall_angle` and the rest of `tree_fall.gd` (not ported). Not skipped but not run on the Mac: no Rust toolchain here, so these compile and run first in CI.
- Rust dependency added: `physics` now depends on `gdcompat` (`crates/physics/Cargo.toml`).

## physics car

`crates/physics/src/{vehicle,car,restore}.rs` port `VehicleBody3D` suspension and `scripts/car.gd` (`_timed_physics_process`, `_integrate_forces`, snapshot) onto the Jolt shim. `crates/parity/tests/car_step.rs` restores golden row i, runs one Rust tick, and compares with row i+1 (first failing tick and a max|delta| table are printed).

- Restore (`restore::restore_car`) sets the golden pose and the node's cached velocity, then runs `Vehicle::sync` once: the true Jolt velocity is the cached one plus the suspension impulses.
- Hull is the convex hull of the 16 `points` that `benchmark/parity_out.gd` records from the car's convex shape into `car_setup.json` (`Shape::convex_hull`, convex radius `margin()`). Angular damp 0.1 is the Godot default (`Car` doc line).
- Wheel `position` tolerance is 5e-4: f32 quantisation at world coordinates around 1700.
- Damage uses `physics::damage::Damage` directly from `Car::after_step` (impact, regen, thermal).
- Static world (`physics/src/static_world.rs`): `Trees` (one compound body per 100 m tile within `level_tree_collision_m`, boxes from the bake `tree_xf`; `hit`/`fell` feed `tree_fall`, `Car::react_to_trees`) and `Fences` (fence and hedge span boxes per 250 m chunk, from the level JSON `fences`, bake height and road distance). Built from level data, not from Godot. Terrain tiles come from `terrain::collision_tile`. `Shape::compound_boxes` makes the compound; contacts carry `sub_a`/`sub_b` (the box ids).
- Export: `tools/parity/collision.gd` writes `build/parity/collision.jsonl` (every static body within 60 m at each recording sample every 50 m: shape type, dimensions, `xf`, layer). `crates/parity/tests/collision.rs` checks tree and fence boxes against it (centres, half extents, yaw). Not yet built in Rust: buildings and shops, log piles (`LogPile*`), EdgeWall.
- Bushes (`physics/src/bushes.rs`, `bush_field.gd`): ground-cover bushes have no body; a fresh entry above `bush_min_speed_kmh` gives a central soft-drag impulse and a yaw torque impulse between `physics_process` and the step (`Car::tick`'s `bushes`). Spots come from `terrain::cover::bush_spots` per 32 m cover tile, one `BushField` per bush layer, each remembering the bushes the car was inside. These were the unexplained jolts with no contacts (first at tick 1898).
- `car_step` passes the whole golden (2201 ticks). A tick whose next golden row lists `last_contacts` gets 10x tolerances (plan §6 decision 8); the tree hit at tick 1949 needs it for `basis` (8e-5). Gaps: `last_contacts`, wind, `reset_to`, wheel rotation and friction (zeroed in this game), deep-snow drag, Godot's double-sided height map wrapper (no golden tick needs it).
- `drive.jsonl` is a local re-run and leaves the golden's path after about tick 800 (metres apart by 1250), so its `tile_levels` no longer describe the golden's tiles; `car_step` then falls back to near tiles, which happens to pass this golden. Record the tile levels into the golden (or re-run drive.jsonl on the golden's platform) before trusting it on another drive.
