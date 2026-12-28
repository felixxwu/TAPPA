# Simulation crates

**Source:** `crates/gdcompat`, `crates/synth`, `crates/level`, `crates/terrain`, `crates/engine_sim`, `crates/physics`, `tools/dep_guard.sh`, `clippy.toml`
**Tests:** `cargo test --release -p physics -p terrain -p gdcompat -p engine_sim -p synth -p level`

The headless simulation core the game (`crates/game`) drives each tick: numbers, the engine
sound, the level's terrain queries, ground chunks, the engine and drivetrain, and the Jolt
physics world. None of it touches a GPU, window or audio device. Tests sit beside each crate
(`#[cfg(test)]` modules plus `physics/tests/car_behaviour.rs`, `physics/tests/trees.rs`,
`terrain/tests/planner.rs`, `gdcompat/tests/world_stream.rs`).

## Guards

- `clippy.toml` bans `Instant::now`, `SystemTime::now` and `thread::sleep`: the sim is driven by
  ticks, never the wall clock. `cargo clippy` fails on them in every crate with
  `[lints] workspace = true`; `app`, `platform` and `bake` are exempt in their `Cargo.toml`.
- `tools/dep_guard.sh` fails if a headless crate (`assets`, the sim crates, `config`, `ui`,
  `game`) pulls in `wgpu`, `winit`, `cpal` or `web-sys`.

Neither runs in CI (`.github/workflows/deploy.yml`) today.

## gdcompat

Godot 4.6's RNG, scalar helpers and f32 maths types, bit for bit, because the level data,
seeds and replays were made with them (`crates/gdcompat/src/lib.rs`).

- `Rng`: PCG32 as Godot's `RandomPCG` (`seed`, `state` / `set_state`, `randi`, `randf`,
  `randf_range` in f32, `randi_range`); `fnv1a32` hashes stream names.
- `streams.rs`: `make_stream(game_seed, name, id)` (a seeded `Rng` per named stream) and
  `hash01` (the order-independent scatter hash); `hash.rs`: Godot's `hash()` for the values
  that seeded the level data.
- Scalars follow GDScript's f64 globals: `smoothstep`, `lerpf`, `move_toward`, `clampf`,
  `fposmod`, `wrapf`, `is_equal_approx`.
- `Vec3`, `Basis` (row-major like Godot), `Transform3D`, `Color` hold only the operations
  the game uses.

## synth

`crates/synth/src/lib.rs`: the engine sound generator (`Synth::new(&SynthConfig, mix_rate)`,
`fill`, `soft_clip`, `attenuation_db`). `SynthConfig` holds the `config::Config` fields it
reads, plus `firing_phases()`. Floats are `f64`, tables and output `f32`; transcendentals go
through `libm`; the noise table comes from `gdcompat::Rng`. `mix.rs` is the audio thread's
side: a latest-value `Slot` holding the engine state (`EngineFrame`), a command `ring` whose
`Cue`s (blow-off, nitrous) the `Mixer` takes once each so every cue fires on exactly one render. Details: [engine-audio.md](engine-audio.md).

## level

`crates/level`: the runtime terrain queries over the baked level (`assets::LevelBake`,
wrapped by `level::Bake`).

- `Bake` (`bake.rs`): `height`, `grid_height`, `cell`, `frame_texel`, `frame_tarmac`,
  `road_nearest`, `nearest_sample`, `surface_at`, `patch_distance`, `spawn_pose`, `road_pose`.
- `Roads` (`roads.rs`): road samples and gravel patches in spatial buckets (`nearest_sample`,
  `nearest`, `road_frame`, `patch_at`, `surface_at`, `road_pose`, `polygon_distance`).
  `Roads::new` takes plain arrays, so tests build a synthetic one.
- `ao.rs` (`Ao`): the ground's fake ambient occlusion round buildings, log piles and trees.
- Number rules (`vec.rs`): scalars are f64 and Vector2/3/4 components f32, rounded where the
  baked data expects. `looking_at` returns the identity for a zero or `up`-parallel target (a
  zero-length road segment hits this).

The road graph and sat-nav routes live in `game::world_systems::roads`.

## terrain

`crates/terrain`: pure ground-chunk building, no scheduling or scene.

- `Terrain::new(level::Bake, &level_json, Settings, Tuning)`; `job(Level, coord)` gives a
  `Job`; `heights(&job)`; `build(&job, mask)` returns a `Chunk` (heights, vertex arrays,
  stitch); `stitch`; `restitch(&mut Chunk, mask)`; `collision_tile(tile, &Chunk)` cuts a tile's collision samples
  from a built mesh's heights. `snow_at` / `snow` / `set_snow` are one level-wide on/off switch, not a map.
- `mesh.rs`: grid indices and skirts, tile samples, the stitch mask. `cover.rs`: the
  ground-cover raster (`decode_cover`, `rle_decode`), tints and bush shade.
  `placement.rs`: ground-cover placement (`placements`, `build_tuft`, `build_far_bush`).
- `planner.rs` (`Planner`): which chunks, near tiles, collision tiles and horizon blocks
  should exist round a focus point, and the jobs to build them; the game's streamer runs it
  ([level-streamer.md](level-streamer.md)).

## engine_sim

`crates/engine_sim`: the car's engine and drivetrain with no physics world.

- `config.rs` → `EngineConfig`: the `config::Config` fields the engine reads, plus
  `has_nitrous`, `has_supercharger_physics`, `has_forced_induction`.
- `engine.rs` → `Engine`: flywheel, clutch, gearbox and shift logic, limiter, misfire,
  turbo, supercharger and nitrous (`step`, `reset`,
  `set_rev_limit_scale`), and the pure helpers (`misfire_rate`, `boost_*`, `turbo_*`,
  `supercharger_*`). `snapshot()` / `restore()` keep the replay's key names. Its RNG is a
  `gdcompat::Rng` the caller seeds per car. See
  [engine-and-transmission.md](engine-and-transmission.md), [forced-induction.md](forced-induction.md).
- `drivetrain.rs` → `Drivetrain`: `step(&Chassis, &[WheelIn], Option<&dyn Surface>, delta,
  &Controls)` takes the body and per-wheel raycast results and returns `DriveOut` forces.
  `DrivetrainConfig::from_json` reads a config dump plus the weather grip table;
  `engine_config_from_json` does the same for `EngineConfig`. Accessors for the car:
  `front_axle_state`, `wheel_grip_usage`, `live_contacts` and others, plus `deep_snow_force`.
  See [drivetrain-and-tires.md](drivetrain-and-tires.md).
- `tire.rs`: the grip curves and surface multipliers. `surface.rs`: the `Surface` trait
  (implemented for `level::Bake`). `geometry.rs`: suspension geometry
  ([suspension-geometry.md](suspension-geometry.md)).

## physics

`crates/physics` wraps Jolt through a C++ shim (`cpp/shim.{h,cpp}`, `src/sys.rs`, `src/lib.rs`).

- `World::for_game` uses the settings the car's tuning was made with: 10 velocity / 2
  position steps, Baumgarte 0.2, slop and speculative distance 0.02, sleep after 0.5 s
  under 0.03 m/s. `add_body_ex` takes a `BodySpec` (layer and mask, mass, sleeping, linear
  cast, contact reports). Layer and mask are checked in the shim's contact validation, because
  Jolt object layers are only 16 bits.
- `world::GameWorld` adds the per-tick rules: damping `v *= max(1 − damp·dt, 0)` and gravity
  as a force, both before the Jolt update, for active bodies only.
- Shapes: `boxed`, `capsule`, `convex_hull`, `triangle_mesh`, `compound_boxes`, `heightfield`,
  `height_map`, `scaled`, `with_center_of_mass`, `transformed`. A perfectly flat height map
  gets a 1 m height range, because Jolt otherwise reads past the field's edge.
- Forces and queries: `add_force(_at)`, `add_torque`, `add_impulse(_at)`,
  `add_torque_impulse` (points are offsets from the body origin), `mass_state`, `cast_ray`
  (back faces hit), `contacts`, `contact_points`, `body_state`.

### The car

- `vehicle.rs`: raycast suspension (rays, springs, dampers, impulses).
- `car.rs` → `Car`: the per-tick driving logic on top of the drivetrain, damage and suspension
  (`spawn_from`, `tick`, `physics_process`, `after_step`, `reset_to`, `snapshot`): steering
  and assists, downforce, wind (`Wind`, `wind_magnitude`), deep-snow drag, tree contacts.
  The hull is the convex hull of the setup's body points (`config::car::hull_points`). See
  [car-physics.md](car-physics.md).
- `restore.rs` → `restore_car`: puts a car into a snapshot's state so a test or replay can
  run one tick from any recorded row.
- `damage.rs` → `Damage` / `DamageConfig`: HP, impacts, thermal and attrition; returns the HP
  lost instead of emitting signals ([damage.md](damage.md)); `restart_wear_luck` restarts the damper-wear random stream, so a retried stage wears the same. `tree_fall.rs`: felling and
  ploughing maths (`should_fell_sized`, `plough_keep`, `plough_restore_velocity`).
- `testing.rs`: synthetic cars (`fixture_cars`, `baseline_car`,
  `synthetic_setup` on `template()`) for `tests/car_behaviour.rs`.

### The level's bodies

- `static_world.rs`: `Trees` (one compound body per 100 m tile near the car, boxes from the
  bake's trees; hits feed `tree_fall`) and `Fences` (span boxes per chunk). Tiles are added and
  removed in sorted order, never `HashMap` order, because Jolt reuses freed body ids.
- `statics.rs`: buildings, shops, log piles, start lines, upright obstacles and
  the edge wall as box bodies (`StaticBodies`).
- `bushes.rs`: ground-cover bushes have no body; entering one above a minimum speed applies
  `soft_drag` and a yaw tug (`BushField`, `Bushes`).
- `ragdoll.rs`: knocked-over spectators, one dynamic capsule each (`Ragdolls`,
  `RagdollSpec`: layer `1 << 4`, mask 1). Angular damping is 0.1: with 1.0 the tumble died ten
  times too fast. `World::ragdolls_ignore(car)` keeps them off the car. See
  [spectators.md](spectators.md).
