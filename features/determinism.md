# Determinism (seeded random streams)

**Source:** `crates/gdcompat/src/lib.rs` (`Rng`, `fnv1a32`), `crates/gdcompat/src/streams.rs`
(`make_stream`), `crates/physics/src/drop_check.rs` and `crates/app/src/checks.rs` (the physics checks).

**Tests:** `crates/gdcompat/tests/world_stream.rs` (also pins the exact numbers `Rng` and `hash()` give,
worked out separately from Godot's algorithms), `crates/game/tests/world_systems.rs`
(`draw_is_deterministic_never_repeats_and_starts_at_first`), the `#[cfg(test)]` module in
`crates/gdcompat/src/lib.rs` (`rng_state_round_trip_reproduces`, `fnv_of_empty_is_offset_basis`),
`crates/engine_sim/src/engine.rs` (`snapshot_restore_round_trips_including_rng_state`),
`crates/physics/src/drop_check.rs` (`two_runs_hash_equal`).

The game draws no unseeded random numbers: no crate depends on `rand`, and every draw comes from a
seeded generator, so a replay with the same inputs draws exactly the same numbers. Most use
`gdcompat::Rng`, a bit-exact copy of Godot 4.6's PCG32 `RandomNumberGenerator`, kept because the
level data, seeds and `.rec` recordings were made with it; rally runs use their own small xorshift
generator (below).

- **`make_stream(game_seed, name, id)`** returns a generator seeded with
  `fnv1a32("<game_seed>/<name>/<id>")`; the same triple always draws the same numbers. Users:
  `render::emitters` (`dust_puffs`, `wheel_particles`, `engine_smoke`, `exhaust_flames`; the game's effects
  are seeded with `track_seed` in `viewer/effects.rs` `run_game_effects`), `game::audio::Audio::new` (`music`),
  `start_world_systems` (`weather`, seeded from the game seed), `cloud::sync` (`cloud_sync`, backoff
  jitter, seed 0). `physics::damage::Damage::new` builds its `dampers` stream the same
  way from the game seed.
- **The game seed** given to `Game::load` is the recording's `seed` (`game::replay::Recording`);
  a car swapped in later (`Game::swap_car`) uses `config/game.toml` `track_seed`.
- **`fnv1a32(text)`** is FNV-1a 32 over the UTF-8 bytes. `emitters::make_stream_raw` seeds each
  exhaust flame's frame images with it.
- **Fixed-seed generators** need no stream: `engine_sim::engine::Engine` (misfires; its `rng` starts at
  seed 0 and its state is saved and restored with the engine snapshot, `rng_state`), crowd groups
  (`crowd.rs`, seeded from the group's authored `seed`), spectators (`spectators.rs`).
- **Run randomness** (stage routes, card and weather draws, the flyover camera) comes from
  `world_systems::run::rng::Rng` (xorshift), seeded from `Game::run_seed`: `systems.run_seed` when
  set, else a mix of `systems.launch_seed`, the tick, run stats and money. The playable game sets
  `launch_seed` from the wall clock (`play/startup.rs` `start_play`), so each launch differs.

## Physics determinism checks

Jolt is built with its `deterministic` feature (`crates/physics/Cargo.toml`, on by default).
`physics::drop_check` drops a 1 m box onto a tilted 64×64 heightfield and hashes the body state every
tick (`drop_box_trace`). `viewer --check=<name>` (native) and `?check=<name>` (web,
`web/game/index.html` → `web.rs` `run_jolt_trace` / `run_jolt_worker` / `run_gpu_probe`) run the same
`checks::run`, so their JSON outputs can be diffed (`tools/web_check.mjs --expect=<native.json>`
drives headless Chromium for the web side):

| Check | Proves |
|---|---|
| `jolt` | two runs of the box drop hash the same, tick for tick |
| `jolt_worker` | a heightfield shape built on a worker thread (`platform::Workers::spawn`) gives the same trace as one built on the calling thread |
| `gpu` | the GPU culling probe (`render::Probe`) matches the CPU reference `render::cull_cpu` and draws pixels; on the GL path it passes trivially |

`crates/physics/tests/determinism_option.rs` measures how far the `deterministic` feature moves the box drop: run it
once with and once without the feature and the second run prints the largest position gap.

## Threads finishing on a wall-clock frame

A background job's result must not change game state on "whichever frame it finished": that frame
depends on CPU load, so two replays would diverge. A `platform::Workers` job whose result feeds the
simulation must be waited for at a fixed point (for example while loading), not taken on the frame
`Job::try_take` first returns it.
