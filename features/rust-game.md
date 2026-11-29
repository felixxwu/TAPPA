# Rust game (Phase 5)

The Phase 5 crates that replace the GDScript shell: `config` (+ `config_derive`), `ui`, `game`, on top of the Phase 4 sim crates
and `platform` / `render` / `app`. Plan and work packages: `todo/2026-11-29-phase-5-plan.md`. Parity rows live in
`todo/2026-11-28-parity-checklist.md`.

Each work package adds one `## <area>` section below (with Edit, never a full rewrite).

- `config`, `config_derive`: tunables (`GameConfig`), catalogues, car setup. Headless.
- `ui`: pages, widgets, focus, menu navigation. Headless.
- `game`: tick, events, profile, actions. Headless. `lib.rs` is owned by WP6.
- CI: job `game` in `.github/workflows/test.yml` exports from Godot, then runs `cargo test -p parity -p game -p ui -p config`
  with `TAPPA_PARITY_REQUIRED=1`. `tools/dep_guard.sh` keeps these crates free of GPU, window, audio and browser dependencies.

## input

`crates/game/src/input/` (WP7). Headless; no platform dependency, so device names cross the boundary as strings.

- `table.rs`: the 24 `[input]` actions (name, deadzone, default events, index consts like `ACCELERATE`), generated from
  `project.godot` by `tools/gen_input_actions.py`. Regenerate after changing `[input]`.
- `bindings.rs`: bindings live in Godot's numbering (keycodes, joypad button/axis indices) so saved `input_bindings` load
  unchanged. Tables: Godot keycode <-> DOM key code (`code_to_godot_key`), Godot button/axis <-> the Debug names of
  platform `PadButton`/`PadAxis` (stick Y is sign-flipped), `describe`, and the saved-dict form (`Dict`, `Bindings`; the
  profile layer converts to JSON).
- `remap.rs` (`Remap`, port of `input_remap.gd`): `events`, `rebind`, `reset_defaults`, `current_event`, `slot_for_event`;
  only `REBINDABLE` actions honour overrides; an unparseable saved slot becomes empty, like Godot.
- `actions.rs` (`Input`): feed `key` / `pad_button` / `pad_axis`; read `pressed`, `strength`; two edge latches,
  `take_tick_edges` (sim tick) and `take_frame_edges` (menus), so a tap shorter than a tick is still seen.
- Tests are in `bindings.rs`. `lib.rs` (WP6) must declare `pub mod input;`.

## game (WP6: skeleton and `Game::tick`)

`crates/game/src/`: `lib.rs` (`Game`: physics world, car, optional surface/trees/bushes, `events`, `replay`, `trace_state`), `tick.rs` (`Game::tick`, `Game::tick_replay`, `TickInput`, `ACTIONS`), `events.rs` (`GameEvent`, `same` = GDScript `==` so 100 equals 100.0), `trace.rs` (port of `benchmark/game_trace.gd`: `read`, `diff`, `audio_row`, `final_save`, `act` through the `ActHost` trait), `replay.rs` (`Recording::parse` decodes the Godot `store_var` `.rec` file, formats 1 and 2; `pose(i)`).

- `tick` order: pose feed (replay only, `Game.pose_feed`), `Car::tick`, (streamer: WP8, not yet), trace diff, `tick_no += 1`. A paused game skips all of it. Events are tagged with the tick that just ran; the first tick only sets the baseline snapshot, so it emits none (check against `goldens/events.jsonl.gz` when `parity/tests/events.rs` lands).
- `TickInput` is the 11-float row (10 strengths + just-pressed bitmask) and `.car()` hands it to `physics::car::CarInput` unchanged.
- Not here yet: `Config`/`Profile` (WP2 and later), input actions (WP7 owns `src/input/`), the streamer, world statics and crowd (WP8/9). `trace::TraceState` holds the non-car half of the snapshot until those systems fill it; `discovery_hash` (MD5) is supplied by the caller until `gdcompat` has md5.
- Tests: `crates/game/tests/game.rs` (W drives forward on flat ground, `Game::tick` equals `Car::tick` snapshot for snapshot, the event diff, `.rec` decoding). They need `car_setup.json` from the Godot exporters and skip without it.

## config (WP2: tunables, catalogues, car setup)

- `config/game.toml` is every `GameConfig.snapshot_values()` field at its default (grouped by the `# --- X ---` banners of `game_config.gd`); `config/catalogue/{cars,engines,weather,regions,tables}.json` are the authored tables as data (`tables` = `EngineLibrary.FIRING` and `GameConfig.TIRE_SURFACE_AXES`). Generated once by `godot --headless --path . --script res://tools/export_config.gd` (shared code in `tools/parity/config.gd`); regenerate, never hand-edit. Floats are written with enough digits to read back exact.
- `config::Config` is the flat name -> `Value` map (`Config::defaults()`, `get`/`f64`/`i64`/`bool`, `set`/`set_num` by name; an unknown name is `Err(UnknownField)` plus a debug assertion). `toml.rs` parses only the subset the exporter writes (no `toml` crate).
- `config::Catalogue::authored()` loads the JSON; `apply_engine` is `EngineLibrary.apply` and `apply_car(&mut cfg, &authored, index)` is the config half of `Car.apply_car`, returning a `CarSetup`. `CarSetup::to_json` is the `car_setup.json` shape and `physics::Car::spawn_from(gw, &CarSetup, ..)` spawns from it. The hull and wheel geometry (`wheels`, `body`) are not derived from the catalogue yet: `CarSetup::with_geometry` takes them from a Godot dump. Not ported: owned parts, tuning, engine swap (`apply_owned`).
- `config_derive`: `#[derive(Tunables)]` gives a struct `TUNABLES`, `get(name)` and `set(name, Value)` over `f64`/`i64`/`bool`/`String` fields (no `syn`).
- Tests: `crates/parity/tests/config.rs` (R8: the TOML equals Godot's defaults key for key and value for value; `apply_car` equals Godot's config for every catalogue car; the catalogue equals the live tables; synthetic car and derive checks). The parity ones need `build/parity/{config,catalogue}.json` from `tools/parity/config.gd`.

## app (WP11: frame loop and whole-game replay)

`crates/app/src/`: `game_loop.rs`, `present.rs`, plus the older `viewer.rs` (camera-only viewer, kept as `--viewer` / `?viewer=1`).

- `game_loop::Clock` is the fixed 60 Hz accumulator: whole ticks per frame, at most `MAX_TICKS_PER_FRAME` (8), a bigger backlog is dropped. `run_frame` runs the due ticks (none while `Sim::paused`, and the backlog is reset) then always calls `present`. `Sim` is implemented by `game::Game` (steps `tick_replay`) and by `PathSim` (camera path only, when no car setup loads).
- `game_loop::replay` is the benchmark loop (60 unsampled warm-up frames at tick 0, then timed frames). `replay_auto` loads `Game` from `GameFiles` (`benchmark/runs/hafren.rec`, `build/parity/car_setup.json`; on web `hafren.rec` and `car_setup.json` beside the page) and falls back to `PathSim`. The car is on a flat ground box with `pose_feed` on, so poses come from the recording until WP8/9 give it the level's colliders. `device.sim` in the report says which ran.
- `present::frame` draws the scene at a tick and shows it; the camera still comes from the recorded path (the game camera is WP10).
- The report is `Perf::report` (`rally-bench/1`): `scripts` (per `Perf::track` name: `game.tick`, `present`, `draw`, ms per frame), `frames.{scripts_ms,physics_ms,...}`, `draw_breakdown` at the draw-call peak.
- CLI: `viewer --replay [--viewer] [--rec=] [--car-setup=] [--ticks=N] [--fixed] [--software] [--out=] [--label=]`; web `?replay=1&full=1` (add `&viewer=1` for the camera-only replay). The page is `web/game/index.html`.
- Not done: an interactive window (needs the UI, input and camera WPs); `mobile.rs` is compile-only (reads `hafren.rec` and `car_setup.json` from the data folder). Unverified: the wasm build of the new code.
- Tests: `game_loop.rs` (cap at 8, short frames add up, pause stops ticks but not present, finished sim), `perf.rs` (report keys); CI step "Whole-game replay report" runs `--replay --ticks=600 --software` and checks the keys.

## camera (WP10)

`crates/game/src/camera/` (headless). `chase.rs` is `chase_camera.gd` as a pure step: `ChaseCamera::tick(&Target, LookInput, dt)` takes the car's transform, velocity, half length, nitrous and wheelspin (`None` for replay/ghost bodies) and leaves `transform` + `fov` for the renderer. `ChaseParams::from_config` reads the `chase_*`, `shake_*`, `follow_*` and `smoothing` fields. Free look is `look_by`, `mouse_motion`, `touch_*` and the stick in `LookInput` (`current: false` zeroes the swivel). The shake is deterministic sines, so it uses no RNG stream. `manager.rs` is `camera_manager.gd`: `ORDER`, `cycle`, `set_mode`, `activate_current(saved)` and `bonnet_view`; the caller persists `mode() as i64` under `SETTING_KEY`. Not here: the shop orbit camera and photo mode (WP20).

- Parity: `tools/parity/camera.gd` steps the real `chase_camera.gd` over a scripted drive (stop, crawl, speed ramp, slip, crash, teleport, nitrous, wheelspin, stick and mouse look, a bonnet window) in two config variants and writes `build/parity/camera.jsonl`. `crates/parity/tests/camera.rs` checks every tick (1e-4 m, 1e-5 basis). It does not use `camera_path.tapn`: that file holds poses only, no velocity, which the camera needs.
- Run the exporter: `godot --headless --path . res://tools/parity_export.tscn -- --only=camera`.

## world

Static scenery and the dynamic world, WP9. Physics side: `physics/src/statics.rs` builds `StaticBody`s (`building`, `shop`, `log_pile`, `edge_wall`, `obstacle_parts`) and `StaticBodies::add_to` puts them in `GodotWorld`; `physics/src/contacts.rs` fills `Car::snapshot`'s `last_contacts` when `record_contacts` is on (impulse is 0, the Jolt shim reports none; normals point from the other body into the car). Game side: `game/src/world.rs` `scenery(bake, level, buildings_bin)` collects everything solid except trees, fences and bushes; `log_piles.rs` reads the level's `logPiles`; `trees.rs` is the felling animation (`Felled::knock_down` / `step`, `fall_angle`, `topple_axis`; the collision box is removed by `physics::Trees::fell`); `crowd.rs` is `spectator_group.gd`'s steering (`Group::step`, force functions, `knock_launch`).

- R5: `tools/parity/crowd.gd` drives a real `SpectatorGroup` (stub car, road cells, three trees, narrow and wide path) and writes `build/parity/crowd.jsonl`; `crates/parity/tests/crowd.rs` replays it and holds every member within 1 mm per tick. Run the exporter: `godot --headless --path . res://tools/parity_export.tscn -- --only=crowd`.
- Gaps: ragdolls are not simulated (the shim has no capsule; only the launch maths is ported); the start-line concave mesh is not built; the EdgeWall is built but the streamer (WP8) does not add it yet; `scene_counts` waits on WP8 bushes.

## streamer

WP8: the streaming planner and ground-cover placement, ported from `level_streamer.gd` and `ground_cover.gd`.

- `crates/terrain/src/planner.rs` is the pure planner (`Planner`, `PlanSettings`): state is per-chunk, per-tile and per-horizon-block flags plus a priority queue of jobs, driven by a focus point, a velocity and a clock in µs. `plan` is `_plan` (rings, hysteresis, the collision block, the near-tile corridor with its hold time, restitching, `plan_horizon`); `apply_rings`, `rush_collision` / `guard_collision`, `cut_holes` / `cut_horizon` (via `run_due`), `budget_us`, `near_overdue` mirror their Godot namesakes. `complete(id)` is what `_attach` + `_collide` do to the state when a build lands; `settle` finishes the whole queue (what a golden replay's prefill does). Drops it makes are queued in `changes` for the owner to apply.
- `crates/terrain/src/placement.rs`: `placements` (tuft transforms, 12 floats each, per `<id>:<layer>`, near and far), `build_tuft`, `build_far_bush`.
- `crates/game/src/streamer.rs`: `Streamer` owns a `Planner` and an `Arc<Terrain>`. `tick` replans and returns `Work` items (`Send`; `Work::run(&Terrain)` builds the mesh), which the app runs on `platform::Workers`; `finish` takes a result at a tick boundary and attaches mesh, collision and recut holes. `settle` builds everything on the calling thread (replay mode waits). `edge_wall` is the four slabs round the level (`physics::statics::edge_wall`). `game` stays headless, so it never spawns threads itself.
- Parity: `tools/parity/planner.gd` -> `build/parity/planner.jsonl` (what exists after each replay sample with the car at rest) against `crates/parity/tests/planner.rs`; that file also holds the synthetic planner logic tests. `crates/parity/tests/cover.rs` checks placements (bit-exact except the ground height, which Godot reads from the live mesh grid) and tuft meshes (1e-4) against `level_geometry.tapn`.
- R4 runs with the car at rest (`vel = 0`, a `Node3D` focus), so the velocity corridor is covered by logic tests only.
