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
- Parity: `tools/parity/level_queries.gd` writes `level_queries.bin` (Godot's answers at a grid, road-side and patch-corner points on Hafren); `crates/parity/tests/level.rs` reads `tools/levels/hafren_5km.bake.bin` (from `tools/fetch_bakes.sh`) and requires `height` / `grid_height` / `frame_tarmac` / `nearest_sample` exact, the rest within 1 ulp of f32, and prints the count of 1-ulp cases.
- Unit tests (`cargo test -p level`) run on a tiny synthetic bake.

## terrain

Stub: pure chunk building.

## engine_sim

`crates/engine_sim`. The engine half is landed; the drivetrain half (WP7) is still to come in other files.

- `config.rs` -> `EngineConfig`: the `GameConfig` fields `engine.gd` reads, as plain f64 / bool / `Vec<f64>` (defaults copy `game_config.gd`), plus `has_nitrous`, `has_supercharger_physics`, `has_forced_induction`.
- `engine.rs` -> `Engine`: a line-for-line port of `scripts/engine.gd` (`step`, killed / limiter / misfire / turbo / nitrous, shift logic, `rev_limit_scale` via `set_rev_limit_scale`, `reset`, `refresh_fitment`) and the pure statics (`misfire_rate`, `boost_*`, `turbo_*`, `supercharger_*`). Fields drop the GDScript underscore (`_torque_ramp` -> `torque_ramp`); `snapshot()` / `restore(&serde_json::Value)` keep the GDScript key names, so the golden's `drivetrain.engine` object restores directly. `rng_state` is read as `i64` and stored as `u64`.
- Randomness: a private `Pcg32` in `engine.rs` (Godot `RandomPCG` seed / `rand` / `randf` / `randf_range`, f32 maths for the float draws) because `gdcompat::Rng` was not there yet. Swap it for `gdcompat::Rng` when that lands. `Engine::new` seeds it with 0; the caller seeds it with `fnv1a32("{game_seed}/engine/{id}")` (`RngStreams.make`).
- Tests live in `engine.rs` (`#[cfg(test)]`): ports of `test_engine_logic.gd` and the engine-only parts of `test_engine.gd` on a synthetic config. The golden row-200 engine round trip belongs in `crates/parity` (needs the gz reader).

## physics

`crates/physics` wraps Jolt (`cpp/shim.{h,cpp}`, `src/sys.rs`, `src/lib.rs`). The spike API (`World::new`, `add_body`, `Shape::heightfield`) is untouched; the Godot-matching API sits beside it.

- Godot-matching world: `World::new_godot` (Godot's `JoltSpace3D` settings: 10 velocity / 2 position steps, Baumgarte 0.2, slop and speculative distance 0.02, sleep 0.5 s at 0.03 m/s). `add_body_ex` takes a `BodySpec` (Godot layer and mask, mass override, sleeping, linear cast, contact reports). Layer and mask live in the body's user data and are checked in contact validation, because Jolt object layers are only 16 bits.
- Shapes: `Shape::height_map_godot` (what `JoltHeightMapShape3D` builds, reversed rows and the z flip), `scaled`, `with_center_of_mass` (an offset-centre-of-mass shape), `transformed`.
- Forces: `add_force(_at)`, `add_torque`, `add_impulse(_at)`, `add_torque_impulse`; points are offsets from the body origin, as in Godot. `mass_state` gives local and world inverse inertia, inverse mass and centre of mass. `cast_ray` is Godot's `intersect_ray` (back faces hit). `contacts` lists what the last step found.
- `world::GodotWorld` adds Godot's own per-tick rules: damping `v *= max(1 - damp * dt, 0)` and gravity as a force, both before the Jolt update, for active bodies only.
- Parity probe: `tools/parity/jolt_probe.gd` writes `build/parity/jolt_probe.json` (f32 bit patterns). `crates/parity/tests/jolt_probe.rs` checks R1 (a free box with custom centre of mass and scripted forces: per-tick restore within 1e-5, free run within 1e-3, inverse inertia within 1e-6) and R2 (2,000 wheel rays on real Hafren near and mid tiles cut with `LevelStreamer.tile_samples`: same hit or miss, point and normal within 1e-5).
- Known gaps: Godot's double-sided height map wrapper is not ported (it matters for body contacts only; rays already hit back faces). No sleeping scenario in the probe yet. `tools/godot_ref.sh` should also fetch the jolt double_sided, shape_3d, project_settings, direct_space_state and body/object/shaped_object files that were read for this.
