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

- `tick` order is `tools/parity/tick_order.gd`'s (see "tick order" below). Events are tagged like `level_replay.gd` `_events_tick`: `trace_tick` reads and diffs at the START of tick i (so it reports what tick i-1 changed) and tags it i; tick 0 only sets the baseline. Then `run_script` runs the due `{tick, do, args}` steps through `trace::act` (`Game` implements `ActHost`: money, rally and wreck are real, the shop and delivery steps are no-ops until those systems land). A paused game skips all of it.
- `TickInput` is the 11-float row (10 strengths + just-pressed bitmask) and `.car()` hands it to `physics::car::CarInput` unchanged.
- `Profile` (`profile.rs`) owns money, owned cars and parts; empty until the shop, delivery and save work lands. `trace::read(&Profile, &TraceState)` builds the snapshot from it, so the trace never holds those fields itself; new save state goes in `Profile`, not `TraceState`.
- Save and cloud (WP16): `save.rs` ports `save_manager.gd` over the `Store` trait (`get/set/remove` of strings; `MemStore` in tests, the app adapts `platform::Storage`): `load_or_new` (primary, `.tmp`, `.bak`, default; `.corrupt.bak` / `.newer.bak` copies), `migrate` (schema 8 only, unknown keys kept), `sanitise`, `write_profile` (rolls `.bak`). `Profile.doc` is the whole profile JSON; Godot's signals are counters (`changes`, `flushes`, `replacements`). The legacy `money/cars/parts` fields that `trace` reads are NOT synced with `doc` yet. `cloud/` ports `scripts/cloud/*`: `Cloud::new(Rc<dyn Transport>, Rc<dyn Store>, Config)` where the app implements `Transport` over `platform::http` (`start(Req) -> Poller`); async logic (`auth.rs`, `sync.rs`, deletion in `mod.rs`) is polled once per `Cloud::tick(&mut Profile, now)` by a no-op-waker executor (`net.rs` `Tasks`), time is injected, there are no threads. UI results arrive as `Op<Out>` (`take`) and `Event`s (`take_events`). Emulators: `Config::with_emulators_from_env` reads the same `FIREBASE_*_EMULATOR_HOST` vars. Store builds add `linkDomain` and `iOSBundleId`/`androidPackageName` `tappa.game` to `sendOobCode` (`Config::link_domain` defaults to `tapparally.web.app`, unverified). Tests: `crates/game/tests/{cloud,save}.rs` (fake Firebase in memory), `crates/parity/tests/save_round_trip.rs` against `tools/parity/profile.gd`. Not ported: app-link handling and reading the code off the web page URL (the app passes it to `Cloud::boot`), `cloud_busy` UI (only `cloud/busy.rs` timing/text).
- Not here yet: settings/discovery in `Profile` (WP14-16), input actions (WP7 owns `src/input/`), the streamer, world statics and crowd (WP8/9). `trace::TraceState` holds the non-car half of the snapshot until those systems fill it; `discovery_hash` (MD5) is supplied by the caller until `gdcompat` has md5.
- Tests: `crates/game/tests/game.rs` (event tagging and scripted steps, `Game::load` on the real level, W drives forward on flat ground, `Game::tick` equals `Car::tick` snapshot for snapshot, the event diff, `.rec` decoding). They need `car_setup.json` from the Godot exporters and skip without it.

### Game::load and what Game owns

`load.rs`: `Game::load(&LevelFiles { bake, level, buildings }, Config, &CarSetup, Spawn, seed)` builds the whole game headless. `Game` then owns the physics world with the static scenery (`world::scenery`, incl. log piles and the edge wall) and the car (`Car::spawn_from`), `Streamer` (its ground meshes, plus the heightfield bodies it keeps in the world: `level.ground`, added and removed in sorted coordinate order), `Trees`, `Fences`, `Bushes` (cover tiles streamed in around the car), `trees::Felled`, `crowd` groups (empty: group placement is not ported, only `rallies::crowd_groups` centres), `ChaseCamera` + `CameraManager`, `Config` and `Profile`. The terrain `Surface` is `Terrain.bake`. `stream_world` runs once per tick; it builds up to 2 ground jobs on the tick thread (the app can later hand `Work` to `platform::Workers`), derives the planner clock from `tick_no` (never wall time), and calls `guard_collision`. The app's `load_game` uses it with `apply_car` + `with_geometry` from `car_setup.json`, spawned at the recording's first pose.

### tick order

Exporter: `godot --headless --path . res://tools/parity_export.tscn -- --only=tick_order` writes `build/parity/tick_order.json`, the live `level_view.tscn` nodes that run per physics tick in Godot's call order (priority, then tree order; consecutive nodes of one script collapse into one entry with a `count`). All priorities are 0 except the replay node (-100) and an input tail node (after everything). `Game::tick` has one method per entry, in this order; a WP that ports a system fills in its stub and must not move it:

1. replay node (-100): `trace_tick` (events), `run_script`, `feed_pose`
2. `level_view.gd` (`node_level_view`: delivery check, cargo mass, snow grip). Then `stream_world` and `Felled::step`: in Godot these are frame side (`level_streamer.gd` and `level_trees.gd` run in `_process`), so they are not nodes here.
3. `bush_field.gd` x N (`node_bush_fields`; the Rust bush step runs inside `Car::tick`)
4. `level_spectators.gd` (`node_spectators`), 5. `level_map.gd` (`node_level_map`)
6. `car.gd` (`node_car` = `Car::tick`), 7. `wheel_force_debug.gd` (debug only)
8. `chase_camera.gd`, 9. `wheel_particles.gd`, 10. `dust_puffs.gd`, 11. `engine_smoke.gd`, 12. `tire_marks.gd`, 13. `exhaust_flames.gd`, 14. `car_lamps.gd`, 15. `car_shadow.gd`, 16. `level_weather.gd`, 17. `road_recovery.gd`

`tire_marks` and `dust_puffs` are tick side; today `render::Effects` steps its own copies per frame.

## config (WP2: tunables, catalogues, car setup)

- `config/game.toml` is every `GameConfig.snapshot_values()` field at its default (grouped by the `# --- X ---` banners of `game_config.gd`); `config/catalogue/{cars,engines,weather,regions,tables}.json` are the authored tables as data (`tables` = `EngineLibrary.FIRING` and `GameConfig.TIRE_SURFACE_AXES`). Generated once by `godot --headless --path . --script res://tools/export_config.gd` (shared code in `tools/parity/config.gd`); regenerate, never hand-edit. Floats are written with enough digits to read back exact.
- `config::Config` is the flat name -> `Value` map (`Config::defaults()`, `get`/`f64`/`i64`/`bool`, `set`/`set_num` by name; an unknown name is `Err(UnknownField)` plus a debug assertion). `toml.rs` parses only the subset the exporter writes (no `toml` crate).
- `config::Catalogue::authored()` loads the JSON; `apply_engine` is `EngineLibrary.apply` and `apply_car(&mut cfg, &authored, index)` is the config half of `Car.apply_car`, returning a `CarSetup`. `CarSetup::to_json` is the `car_setup.json` shape and `physics::Car::spawn_from(gw, &CarSetup, ..)` spawns from it. The hull and wheel geometry (`wheels`, `body`) are not derived from the catalogue yet: `CarSetup::with_geometry` takes them from a Godot dump. Not ported: owned parts, tuning, engine swap (`apply_owned`).
- `config_derive`: `#[derive(Tunables)]` gives a struct `TUNABLES`, `get(name)` and `set(name, Value)` over `f64`/`i64`/`bool`/`String` fields (no `syn`).
- Tests: `crates/parity/tests/config.rs` (R8: the TOML equals Godot's defaults key for key and value for value; `apply_car` equals Godot's config for every catalogue car; the catalogue equals the live tables; synthetic car and derive checks). The parity ones need `build/parity/{config,catalogue}.json` from `tools/parity/config.gd`.

## app (WP11: frame loop and whole-game replay)

`crates/app/src/`: `game_loop.rs`, `present.rs`, plus the older `viewer.rs` (camera-only viewer, kept as `--viewer` / `?viewer=1`).

- `game_loop::Clock` is the fixed 60 Hz accumulator: whole ticks per frame, at most `MAX_TICKS_PER_FRAME` (8), a bigger backlog is dropped. `run_frame` runs the due ticks (none while `Sim::paused`, and the backlog is reset) then always calls `present`. `Sim` is implemented by `game::Game` (steps `tick_replay`) and by `PathSim` (camera path only, when no car setup loads).
- `game_loop::replay` is the benchmark loop (60 unsampled warm-up frames at tick 0, then timed frames). `replay_auto` loads `Game` from `GameFiles` (`benchmark/runs/hafren.rec`, `build/parity/car_setup.json`, `tools/levels/hafren_5km.{json,bake.bin,buildings.bin}`; on web `hafren.rec` and `car_setup.json` beside the page) and falls back to `PathSim`. The car is the recording's catalogue car on the real level (`Game::load`) with `pose_feed` on, so poses still come from the recording. `device.sim` in the report says which ran.
- `present::frame(gpu, world, game, target, tick, seconds, ui)` draws `Game` state when given one (`World::draw_game`: camera from `Game::view()`, car pose from `game.car.vehicle.transform`, ground from `game.streamer.chunks`, effects from successive car poses), else the recorded camera at `tick` (`--viewer`, `--shot`). After the scene and `Post` it calls `Renderer::draw_over` so `ui` draws at logical size (the UI pass has no content yet). `Sim::game()` hands the loop's `Game` to `present`. `viewer --game-shot=<ticks>` ticks a loaded game to each tick and writes `game-<tick>.png`.
- `Game::tick` steps `ChaseCamera` in `node_chase_camera` (after the car, as in Godot); `Game::view()` is the chase or bonnet camera's `View`. `Game.half_length` is the car hull's half length (the camera's follow distance). `Game::load` ticks the camera once so there is a view before tick 0.
- Gaps: grass tufts and trees still come from the level files around the camera (nearest recorded sample for tufts), not `Game`; wheel records for the effects are derived from pose differences, not the drivetrain; the camera has no look input; the bonnet camera ignores the car's own offset; the chase camera's first ticks swing round from its default direction.
- The report is `Perf::report` (`rally-bench/1`): `scripts` (per `Perf::track` name: `game.tick`, `present`, `draw`, ms per frame), `frames.{scripts_ms,physics_ms,...}`, `draw_breakdown` at the draw-call peak.
- CLI: `viewer --replay [--viewer] [--rec=] [--car-setup=] [--ticks=N] [--fixed] [--software] [--out=] [--label=]`; web `?replay=1&full=1` (add `&viewer=1` for the camera-only replay). The page is `web/game/index.html`.
- Play: `viewer --play [--frames=N] [--screenshot=file] [--autodrive] [--assets=] [--levels=]` (`play.rs`) opens a vsynced window (`platform::window::App`) and drives the real `Game` from `build/parity/car_setup.json` + `hafren.rec` (only for the car and spawn; the recording is dropped). Keys: W/Up throttle, S/Down brake, A/D or arrows steer, Space handbrake, R reset to road, Esc pause (the pause page is `Shell`); pad: left stick, triggers, West handbrake, North reset, Start pause. Each frame: `Clock` + `run_frame` (`Play` is the `Sim`, one `Game::tick(&TickInput)` per step), then `Shell::prepare`, `present::frame`, `Sound::frame`. The loading page shows two frames, then `Game::load` runs blocking and `World::settle_game` uploads the first chunks. Streaming: `Game::stream_out = Some(..)` makes `stream_world_at` queue `Work` instead of running it; `Player::pump_streaming` runs it on `Workers` and returns results through `Game::stream_done` (finished at the start of the next tick). `--frames` quits after N frames and prints ticks, speed and position (unattended check). No settings, photo mode, camera cycling or save yet.
- Not done: `mobile.rs` is compile-only (reads `hafren.rec` and `car_setup.json` from the data folder). Unverified: the wasm build of the new code.
- Tests: `game_loop.rs` (cap at 8, short frames add up, pause stops ticks but not present, finished sim), `perf.rs` (report keys); CI step "Whole-game replay report" runs `--replay --ticks=600 --software` and checks the keys.

## camera (WP10)

`crates/game/src/camera/` (headless). `chase.rs` is `chase_camera.gd` as a pure step: `ChaseCamera::tick(&Target, LookInput, dt)` takes the car's transform, velocity, half length, nitrous and wheelspin (`None` for replay/ghost bodies) and leaves `transform` + `fov` for the renderer. `ChaseParams::from_config` reads the `chase_*`, `shake_*`, `follow_*` and `smoothing` fields. Free look is `look_by`, `mouse_motion`, `touch_*` and the stick in `LookInput` (`current: false` zeroes the swivel). The shake is deterministic sines, so it uses no RNG stream. `manager.rs` is `camera_manager.gd`: `ORDER`, `cycle`, `set_mode`, `activate_current(saved)` and `bonnet_view`; the caller persists `mode() as i64` under `SETTING_KEY`. The shop orbit camera and photo mode are in `shell/` (below).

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

## World systems (WP19)

`crates/game/src/world_systems/`: `mod.rs` (`WorldSystems` state plus the `impl Game` node steps), `weather.rs` (pool parse, `draw`, `resolve`), `deliveries.rs` (cargo hash, `key`, road `graph`/`route`, `info`), `loot.rs` (part slots, `toggled`, engine-swap mass maths), `rallies.rs` (end variants, crowd group centres). Tests: `crates/game/tests/world_systems.rs` (pure logic on synthetic input).

- Tick stubs now filled in Godot's order: `node_level_view` (`tick_level_view`: heal at service points, `check_delivery`, cargo mass, `set_snow`), `node_car` then `after_car` (felled trees to `Felled::knock_down`, cargo loss from `Damage::impact_loss_total`, `gave_up_count` starts a wreck; the car is driverless after `wreck_page_delay_s`), `node_level_weather` (`tick_weather`: drive clock, hold slot, `show_weather` sets config, tyres, crosswind and the trace), `node_road_recovery` (stuck / off-road / void timers, `reset_to_road` action).
- State lives in `trace_state.{delivery, done, weather, weather_setting}` and `profile.{money, cars, parts}`, which is what `trace::diff` turns into events. `Game::load` sets `profile.money` to `level_start_money`, shows the configured weather, and points the chase camera along the car's facing.
- `Game::respawn` (last service point if wrecked, else the spawn teleport), `start_delivery_at`, `buy_part_at`, `buy_car_at` back the scripted `ActHost` steps (money is not deducted on that path, as in Godot).
- The edge wall needed no wiring: `world::scenery` bakes it and `Streamer::new` carries it.
- Not ported: crowd group placement and `node_spectators`, a body mass setter (only `vehicle.mass` changes with cargo), `away_from_dead_end` facing, `upgrade_library` effects, the `car_cargo` mesh, weather particles/looks, `deep_snow_drag`.

## Adaptive graphics and shell logic (WP20)

`crates/game/src/adaptive/` is `scripts/adaptive/*` without the scene: `Controller::feed(&Sample)` (`adaptive_controller.gd`) cuts or raises `Knob`s (`adaptive_knob.gd`; per-level `weights` replace the weight Callable) and the caller applies each move from `take_changes()` (replaces `apply`). Time is `Sample.now_s`; no clock. `Params::from_config` reads the `adaptive_*` fields. `level_knobs::build(&Config, &LevelInputs)` is the scene-free half of `level_knobs.gd` (levels, priors, weights, the fog rule); the `apply` bodies stay with the renderer. `to_dict`/`from_dict` keep the saved JSON shape; reading and writing `user://adaptive_graphics.json` and the `FrameSampler` timing are the caller's. Parity: `tools/parity/adaptive.gd` -> `crates/parity/tests/adaptive.rs` (closed loop: frame cost depends on the levels, levels must match every frame).

`crates/game/src/shell/` holds the other pure leftovers: `fps.rs` (`fps_setting.gd` default cap, `FrameSampler.budget_ms` / `cost_of`), `display.rs` (`DisplayStretch.logical_size`, `design_height_for`, `benchmark_window_size`, `safe_insets`, `safe_shift`), `update_check.rs` (`update_check.gd` parsing and decision, `Check::start(&dyn Transport, build)` fetches over the same `cloud::net::Transport` the app implements, so `game` never depends on `platform`), `photo.rs` (`PhotoCamera`: look, zoom, flight, range clamp, from `photo_mode.gd`) and `orbit.rs` (`Orbit`, the shop/teleport orbit camera from `level_view.gd`). Tests: `crates/game/tests/adaptive.rs`.

Left for the renderer/app: `CarPreviewCache`, `post_process_view`, `wheel_force_debug`, `PerfLog`/`Benchmark` plumbing, photo-mode input/legend/screenshot/touch controls, `WebFullscreen`, the safe-area node walk. `PhotoCamera::enter` copies Godot's `asin(basis.z.y)`, which gives the opposite sign to the pitch `_apply_look` builds; a Godot quirk, not fixed here.

## Audio (WP18)

`crates/game/src/audio/`: `Audio` (beeps, bus volumes, queued commands, the trace `audio` row), `music_director.rs` (`advance`, `seed_grid`, `tick`, `update_for_context`, `trace_state`), `schedule.rs`, `library.rs` (song table, track ids), `buses.rs`, `engine_feed.rs` (`EngineAudio::frame`, `synth_config`). Pure state: no threads, no device. `Game::audio` holds it; `trace_tick` moves `Audio::take_beeps` into the trace so beeps become `beep` events. The app calls `Audio::update(now, Context)` per frame and `Game::update_engine_audio(camera)`, then sends `take_commands()` and `take_engine_frame()` to the audio thread.

The audio thread side is `synth::mix` (`Slot` seqlock for the engine frame, `ring` SPSC command ring, `Mixer` rendering engine, beeps and music through the buses) driven by `platform::audio` (`open` = cpal on desktop, stub on web/Android/iOS; `detached` for tests; `decode_ogg` = lewton, run on `Workers`). Web needs an AudioWorklet running the same `Mixer`.

## ui crate (WP13)

- `crates/ui`: GPU-free. `theme.rs` (`ui_theme.gd`: palette, `px`, `BoxStyle`, `mark_selected`, `fit_body_scroll`), `stretch.rs` (`display_stretch.gd` statics), `text.rs` (`FontMetrics` from `assets::font`; sizes are a multiplier of 18 px, never a pixel size), `layout.rs` (`Tree` arena plus Godot's Control anchors, VBox/HBox, Margin, Panel, Center, Scroll, Label and Button min sizes, resolved to exact rects; `Tree::boxes` matches `menu_flow.gd` `boxes`), `nav.rs` (`Nav::attach/update/handle`, `input_blocked`, the modal list `Tree::modals`, scroll follow via `Tree::dirty_layout`, explicit focus rows `Opts::order`, `PageDef` + `verify_pages` for the "every registered page is navigable" check), `draw.rs` (`paint` -> `DrawList` of `Quad`s, scroll clipped on the CPU).
- R1: `tests/ui.rs` `map_action_row_resolves_to_godots_boxes` reproduces the 4 boxes of the level map's action row from `goldens/menus.jsonl.gz` step 0. Not yet checked: pages with ScrollContainer scrollbars, Label autowrap min sizes, button min sizes from the real theme (`theme/ui_theme.tres` margins are assumed to be `btn_box`'s), Label/Button text kerning.
- Hosts register pages as `PageDef`s and call `verify_pages` in a test; WP15 owns the pages themselves.

### hud (WP14: HUD, minimap, map, discovery)

`crates/game/src/hud/`, logic only (no GPU, no clock; callers pass `dt` / seconds) plus quad painting through `ui::DrawList`. `discovery.rs` = `level_discovery.gd` (`stamp`, `shown`, `fog_rgba`, `to_save` / `load_save`; the grid is byte-identical to Godot's, so `trace::discovered_count` and the MD5 of `grid` match); `codec.rs` (base64, zlib store writer, full inflate) backs the save. The save's `grid` string loads Godot's saves, but the Rust writer stores uncompressed blocks, so the string is NOT byte-equal to Godot's deflate output: add `flate2` to `game` and swap `zlib_store` if that is ever needed. `map.rs` = the pure helpers of `level_map.gd` (`MapView::{fit_zoom,to_screen,to_world,hovered}`, `known`, `nearest`, `reveal_at_car`, `box_of`, `place_names`; the road/tree painting and input handling are NOT ported). `minimap.rs` = `level_minimap.gd`'s bookkeeping (`home_rect`, `Minimap::refresh` decides redraw / shader values, `route_due`; `MinimapCfg` holds the `level_minimap_*` defaults until `config` has them). `route_arrow.rs` = `nearest_point`, `next_junction`, `ahead`, `needs_reroute`, `ARROW_MESH`. `banner.rs` = `level_banner.gd` as a timed band (`Banner::paint`). `dial.rs` = `hud_dial.gd` (`Dial::paint` draws arcs as chains of small squares). `hud.rs` = `hud.gd`'s logic (gear/boost/seed/grip texts, `corner_index`, gauge tints, `Hud::update_damage` for the rim pulse, impact flash and cooling warning). Not ported: `level_stats.gd`, the minimap/map render-to-texture, the speed/rpm debug label layout. Tests: `crates/game/tests/hud.rs`.

## Menu pages (WP15)

`crates/game/src/pages/` holds the menu pages on `ui::Tree` (see `features/menu-navigation.md`); `pages::registry()` feeds `verify_pages`.
