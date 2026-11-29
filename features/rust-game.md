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
