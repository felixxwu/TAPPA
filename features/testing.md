# Testing

**Runner:** `./run_tests.sh` (bash). Uses **GUT** (Godot Unit Test), vendored in
`addons/gut/`. Godot binary defaults to
`/Users/felixwu/Downloads/Godot.app/Contents/MacOS/Godot` (override with
`$GODOT`).

**Tests:** `tests/headless/test_smoke.gd`

**A second suite, `tests/emulator/`,** runs cloud save against the Firebase Auth and Firestore
emulators. `./run_tests.sh` leaves it out; `./run_tests.sh --emulator` runs it instead of
`tests/headless/`, and only inside `firebase emulators:exec` (see Commands). It runs without
`--fixed-fps`, because `HTTPRequest`'s timeout counts game time and a fixed-fps loop would time
real requests out almost at once. Details in [cloud-save.md](cloud-save.md) › Tests.

**CI** (`.github/workflows/test.yml`, on every PR to `main`) runs three jobs: `headless`
(`./run_tests.sh`), `emulator` (the suite above) and `replay-determinism`
(`./run_level_replay.sh --golden-check --full`: replays `benchmark/runs/hafren.rec` twice, the
second under CPU load, and fails if the per-tick traces differ; see [benchmark.md](benchmark.md)).

> Per CLAUDE.md: run `./run_tests.sh` in the **background**, wait for the
> completion notification, and never start a second run while one is active. All
> tests must pass before declaring work complete.

## Single headless pass — `tests/headless/`

GUT tests, no window. Use `tests/fixtures/test_track.tscn` (flat ground) for
deterministic physics. For per-test timing, run once with
`-gjunit_xml_file=user://test_results.xml` and read the `time` attributes (GUT has
no `-gtimes` flag; write to `user://`, since `test_results.xml` isn't gitignored).
Those `time` attributes cover **test bodies only** — `before_all` and script
loading are not attributed, and on the 2026-08 baseline that was ~170 s of a 655 s
run, so always reconcile the per-test sum against the wall-clock. The
`/optimise-test-suite` skill (`.claude/skills/optimise-test-suite/`) automates this
measure-then-cut loop; `CLAUDE.md` points at it whenever a full run exceeds ~5 min.

Before the pass the runner does a `Godot --headless --import` **warmup** to
rebuild the global class cache (`.godot/global_script_class_cache.cfg`). On a
cold start that cache isn't always populated when GUT compiles scripts, which
made cross-script `class_name` references (e.g. `CarLibrary`, `Drivetrain`)
intermittently fail to resolve. `scripts/car.gd` additionally `preload`s
`CarLibrary` as a const for the same reason.

| File | Covers |
|------|--------|
| `test_smoke.gd` | scene instantiates, 4 wheels, camera, HUD, shaders load |
| `test_render_smoke.gd` | rendering setup intact: environment, mesh shader materials, post-process shader, shader sources, clean frames |
| `test_car.gd` | launch, speed, steering, reset |
| `test_car_types.gd` | every CarLibrary entry: wheel placement, grounding, suspension, cornering, drives |
| `test_engine.gd` | idle, redline under load, shift through the clutch, reverse (needs the car) |
| `test_engine_logic.gd` | pure flywheel/gearbox logic on a bare `EngineSim` — limiter bounce, shift-speed table, auto-shift decisions (no scene) |
| `test_drivetrain.gd` | wheelspin, brake lockup, handbrake, parking brake |
| `test_drive_mode.gd` | RWD/AWD/FWD torque distribution |
| `test_config_applied.gd` | config → scene propagation |
| `test_engine_audio.gd` | synth firing phases, `fill()`, clamping |
| `test_engine_library.gd` | every `EngineLibrary` catalog entry loads and `apply()` writes the expected fields |
| `test_debug_arrows.gd` | force overlay updates |
| `test_level_stats.gd` | Hafren stats overlay toggles; tally counts only MultiMeshes in draw range |
| `test_hud.gd` | label updates |

### Keeping the suite fast

**Last full run (2026-10-22, after the free-roam pivot): 241 s** — 2380 tests, 177 scripts —
inside the ~5 minute budget. Re-measure with `/optimise-test-suite` (or a full
`./run_tests.sh` plus the JUnit XML) rather than reasoning from an old number; that skill's
§0 has the exact invocation. Per-test JUnit times cover test bodies only, so `before_all`
builds and script loading are invisible in them.

The known heavy files: the scene tests that load the flat level (`test_smoke.gd` and the
others on `add_level_world`, below) and the per-car physics sweeps (`test_car_types.gd`,
`test_car_library.gd`, `test_retune.gd`, `test_car.gd`, already on `SimTest`'s cached settle).

By default Godot's headless main loop is **paced to real time** at the tick
rate, so each `await get_tree().physics_frame` costs ~1/60 s of wall-clock
regardless of how trivial the scene is.

The runner removes that pacing with the **`--fixed-fps 60`** CLI flag (in
`run_tests.sh`'s `GUT_ARGS`). It advances the loop by a fixed 1/60 s delta each
iteration and runs at CPU speed instead of synchronising to real time — the
per-step physics delta is **unchanged**, so the sim is bit-for-bit identical to
a real-time run (verified: a 600-frame probe dropped from ~10 s to ~0.04 s wall
with the same 1/60 delta; `test_car.gd` went 28 s → 1.5 s, all assertions still
green). The flag value must equal `physics_ticks_per_second` (the default 60) so
exactly one physics tick fires per frame. This is unlike `Engine.time_scale` /
raising `physics_ticks_per_second`, which both change the per-step delta
(verified: `time_scale = 8` makes the delta 8× bigger) and so would alter the
physics the tuned assertions depend on; `Engine.max_fps` has no effect headless.

`--fixed-fps` only collapses time spent **awaiting frames** — genuine CPU work
is the remaining floor. The levers, in order of payoff:

- **Don't load a level you don't inspect.** Tests that only need a car on the ground
  instantiate the flat `res://tests/fixtures/test_track.tscn` directly (`test_debug_arrows.gd`,
  `test_turbo_fielding.gd`, `test_wheel_models.gd`, `test_retune.gd`, `test_car_library.gd`).
- **Use the flat level for the real game scene.** Tests that need the HUD, cameras, pause menu
  or `LevelView` itself call `SceneTestHelpers.add_level_world(parent)`: it writes a tiny flat
  level to `user://`, points `LevelView` at it and returns `Scenes.WORLD` once it has loaded.
  Free the scene and call `SceneTestHelpers.remove_level_world()` in teardown. Never load the
  real Hafren level in a test.
- **Load once per file, not per test.** Build the scene in `before_all` and free it in
  `after_all`, restoring per-test state in `before_each` (`test_hud.gd`, `test_config_applied.gd`,
  `test_smoke.gd`, `test_render_smoke.gd`). The cached-resting-pose variant of the idea
  (cold-settle once, then restore the `Transform3D` and re-stabilise in a handful of frames)
  lives in `sim_test.gd` → `setup_settled_car`, described in the next bullet.
- **Hand the authored config back in teardown.** `Config.data` is a single global
  that outlives the script that mutated it, so a file which installs a different
  baseline (`use_test_config()`) and never restores it silently
  re-tunes every LATER file that reads the *ambient* config. That is an
  order-dependent failure — green under `--fast <one file>`, red in a full run.
  The frozen physics baseline is the worst offender because it authors ~37
  properties against the shipped config's ~239, so everything it does not author
  falls back to the `GameConfig` script default (`com_height`,
  `wheel_roll_influence`, `wheel_friction_slip_rear`, `tire_load_sensitivity`, …)
  — enough to move where Godot's `VehicleWheel3D` solver actually settles a car
  and how the load splits front/rear. So **any file that installs a non-authored
  baseline calls `Config.reset()` in its teardown**: `sim_test.gd` (`after_all` —
  a subclass that defines its own `after_all` shadows it and must reset too),
  `test_drivetrain.gd`, `test_drive_mode.gd`. The contract
  is pinned by `test_config_isolation.gd` → `test_reset_restores_the_authored_baseline_after_a_swap`
  (and its non-vacuity partner), which compares field-for-field against a freshly
  loaded duplicate rather than pinning any value.
- **Settle once, not per test.** `tests/headless/sim_test.gd` is the base for
  physics-scene tests. It settles the baseline car **once**, caches the resting
  `Transform3D`, and on later setups restores that pose and stabilises in
  `RESTORE_FRAMES` (~10) instead of dropping from the 2.5 m spawn clearance and
  waiting `SETTLE_FRAMES` (150). It carries `class_name SimTest`, so tests can
  `extends SimTest` (the older `extends "res://tests/headless/sim_test.gd"` path
  form still resolves to the same base). `test_car.gd` / `test_engine.gd` extend
  it; `test_car_types.gd` keeps a per-car-index settled-pose cache via the same
  mechanism.

  **The warm restore must go through `car.gd`'s `reset_to`, never a bare
  `global_transform` write.** The physics server *discards* a plain
  `global_transform` assignment made outside the physics step — `reset_to` exists
  precisely because of that, and queues the pose for `_integrate_forces`, the
  authoritative write point (it also wakes the body, since a sleeping body never
  runs `_integrate_forces`, and zeroes the velocities, steering, wheel omegas and
  engine sim). The warm path originally wrote the transform directly, so whether
  the car actually moved to the cached pose depended on the frame phase
  `setup_settled_car` happened to be called from. **This is a flake generator, and
  a nasty one:** the car is still a settled car on flat ground either way, so
  almost every assertion still passes and only a pose-sensitive reading notices.
  It cost one — `test_grip_servo_steering.gd`'s climbing-FWD test read a yaw rate
  of ~1e-10 in one full-suite run while passing in isolation and on re-run. If a
  physics test ever fails only inside a full run, suspect the shared settle cache
  first.
- **Logic that doesn't need a scene** (flywheel/gearbox/clutch math) lives in
  `test_engine_logic.gd`, which builds a bare `EngineSim` and pays no settle
  cost at all. Reserve the physics fixture for behaviour that genuinely needs
  the car/driveline (idle under load, redline, shifting through the clutch).

- **Audio does not PLAY under headless.** Both AudioStreamPlayers gate their
  `play()` on `not Platform.is_headless()`: the `Music` autoload
  (`music_director.gd`), and the car's `EngineAudio` (`engine_audio.gd`). Godot's headless `AudioDriverDummy`
  still runs a mix thread, and a *playing* stream freed underneath it at engine
  teardown (`-gexit`) SIGSEGV'd in `AudioStreamPlaybackResampled::mix` — the
  ~1-in-3 crash-and-retry flake the runner used to absorb. Not playing means not
  mixed, so the crash is gone (and the per-frame engine-audio synthesis is
  skipped). Test the audio DSP/scheduling directly instead: `EngineAudioSynth`
  (`test_engine_audio.gd`), the `MusicDirector` schedule via `.new()` never added
  to the tree (`test_music_director.gd`) — never assert on a *playing* stream in a
  headless test.

- **A `Platform.is_headless()` gate must skip only the ANIMATION, never the
  final visible state — the audio gate above is the safe shape, and it is
  safe specifically because "not played" is genuinely the correct end state
  in both paths.** A deleted standings page got this wrong: it built its body
  nodes hidden and relied on a reveal coroutine to un-hide them, with the coroutine skipped
  headless — so headless saw the nodes while a real player saw a blank page whenever the
  reveal didn't finish. When a gate like this is unavoidable, prefer asserting
  `is_visible_in_tree()`, not mere node existence, and give the wait a seam a test can shorten
  rather than gating the logic.

### Test-catalogue seam — `CarFixtures`

`CarLibrary` and `EngineLibrary` expose the same small `Array[Dictionary]` seam so
tests don't have to reach into (and get broken by) the shipped catalogue:

- `all()` — returns the active roster (shipped `CARS`/`ENGINES` unless overridden).
- `override_for_test(list)` — swaps the active roster to `list` for the rest
  of the process.
- `reset()` — drops the override and falls back to the shipped const.

`CarFixtures` (cars and engines) is the fixture tests install.

The seam is **inert in production**: an empty/unset override is treated as
"no override" and every lookup falls straight back to the real shipped const,
so shipping code never sees a behavior change.

The seam and the stable-id lookups (`index_of`/`by_id`) are implemented once in
the shared `Registry` helper (`scripts/registry.gd`): each library owns a
`Registry.Seam` instance and delegates `all()`/`override_for_test()`/`reset()`
to it, while `index_of`/`by_id` call `Registry.index_of(all(), id)` /
`Registry.by_id(all(), id)`. `test_registry.gd` covers the helper directly with
synthetic entries. (Rally/upgrade gained the `override_for_test`/`reset` seam in
that refactor — previously only car/engine had it.)

`tests/headless/car_fixtures.gd` (`class_name CarFixtures`) is a synthetic
catalogue built on that seam — a stable, test-owned roster that can't be
broken by renaming, retuning, adding, or removing real cars/engines:

- **Cars:** `fx_light_rwd` (RWD roadster, nose-light), `fx_fwd_hatch` (FWD
  hatch, nose-heavy), `fx_rwd_coupe` (RWD coupe, tail-heavy, V8), `fx_awd`
  (AWD coupe, ~50-50). Together they span drive mode, weight bias, body size,
  and power-to-weight band — whatever axis a test needs to vary.
- **Engines:** `fx_i4` and `fx_v8`, reusing real `EngineLibrary` firing-layout
  keys (`i4`/`v8`) so `EngineLibrary.apply()` and the audio path still work
  against them.
- `CarFixtures.install()` calls `override_for_test()` on both libraries;
  `CarFixtures.restore()` calls `reset()` on both.

**Mandatory rule:** any test that calls `CarFixtures.install()` MUST call
`CarFixtures.restore()` in its `after_each`/`after_all` — an override left in
place leaks into every test file that runs after it in the same process.
Conversely, the catalogue-**contract** tests (`test_car_types.gd`,
`test_engine_library.gd`, and the roster-invariant cases in
`test_car_library.gd`) deliberately stay on the real, shipped catalogue —
their entire job is asserting every real entry is well-formed — and instead
call `CarLibrary.reset()` / `EngineLibrary.reset()` in `before_each` to guard
against a leaked override from an earlier file.

### Never let a `change_scene_to_file` escape

Under the headless runner a real scene change is **not** scoped to the test that
triggered it: the scene is instantiated into `/root`, nothing ever frees it, and it
shares the one `World3D` / physics space with every later test. A leaked `Scenes.WORLD`
makes a settling car land on its ground instead of the fixture ground (crooked
attitude, asymmetric wheel loads, never at rest) and makes camera pick rays hit it
first — silent, order-dependent failures that are green under `--fast <file>` and red in
a full run.

`Scenes.change_to` is the one place scene changes go through, so anything that routes via it is already inert under test:

- `Scenes.block_real_changes` — the backstop `save_sandbox_pre_hook.gd` arms for the whole run, which
  swallows every transition and records where it was headed
  (`Scenes.last_blocked_path`).

`tests/headless/test_world_isolation.gd` is the backstop: it fails if any
game scene is parked under `/root`, and it is named `world_*` so it sorts late enough
to see almost every polluter.

`tests/headless/upgrade_fixtures.gd` (`class_name UpgradeFixtures`) is the same pattern for
the effects table:

- **UpgradeFixtures:** now an **effect** table, not a catalogue — `UpgradeLibrary` stopped
  being a catalogue with the parts model (see
  [upgrade-catalogue.md](upgrade-catalogue.md)). One synthetic entry per effect shape the
  `apply` pipeline reads: the induction pair
  (`fx_turbo_small`/`fx_turbo_big`), `fx_supercharger`, `fx_gearbox` (the `set` op),
  `fx_aero` (`add`), `fx_tires` / `fx_snow_tires` (`mult`, one of them surface-dependent),
  `fx_lightweight` (`mass_mult < 1`) and `fx_ballast` (`mass_mult > 1`).
  `UpgradeFixtures.boosts([...])` builds the `boosts` list a test hands to a car dict, so a
  logic test never reaches into the real catalogue for an effect shape.
- The fixture owning its own ids, rather than re-exporting catalogue constants, is
  load-bearing: an earlier version re-exported the real engine-swap-token id and broke when
  that token was deleted.
- The seam mechanics for the catalogue libraries are covered by `test_catalogue_seam.gd`;
  `CarFixtures` keeps the `install()` / `restore()` contract and the **mandatory-restore**
  rule.

### Shared DX helpers (`save_test_helpers.gd`, `node_query.gd`)

Two additional test-only helpers factor out patterns the suite hand-rolls
repeatedly. They are **additive** — existing tests are not yet rewritten to use
them (adoption is deferred), but new tests should reach for them:

- `SaveTestHelpers` (`tests/headless/save_test_helpers.gd`) — `redirect(path)`
  points the `Save` autoload at a throwaway `user://` profile (enables saving,
  loads a fresh default) and `cleanup(path)` deletes it plus its `.bak`/`.tmp`
  siblings and restores `DEFAULT_PROFILE_PATH`, instead of each file spelling the dance
  out inline.

#### The profile sandbox (why a forgotten redirect is no longer fatal)

A headless run once **overwrote the developer's real `user://profile.json`** with a
blank default carrying synthetic fixture cars (`fx_light_rwd`): two test files granted
cars through the live `Save` autoload while it was still pointed at the real path, and `Save.save()` duly wrote it. Only the next
launch's cloud pull restored the career.

Per-test redirects are therefore backed by a **run-scoped sandbox**:

- `run_tests.sh` passes GUT `-gpre_run_script=tests/headless/save_sandbox_pre_hook.gd`,
  which sets `Save.test_sandbox_path` to a throwaway `user://` file.
- While that field is non-empty, `SaveManager.profile_path`'s setter remaps any
  assignment of `DEFAULT_PROFILE_PATH` onto it (`scripts/save_manager.gd` →
  `test_sandbox_path`). So an unredirected test — or one that "restores" the real
  path in teardown, which every save-redirect file does — cannot reach the player's
  profile. The field is empty in every real build, making the setter the identity
  function there.
- `-gpost_run_script=tests/headless/save_sandbox_post_hook.gd` compares the real
  file's mtime before/after the run and prints `PROFILE SANDBOX VIOLATION`, which is
  in `run_tests.sh`'s `TEST_ERROR_PATTERN` and fails the run.
- `test_save_sandbox.gd` covers the seam itself (remap, explicit-redirect wins, no
  sandbox = no remap) and that a live run is sandboxed.

Explicit `SaveTestHelpers.redirect` is still expected of any test that mutates the
profile — the sandbox is a backstop, and per-file isolation is what keeps tests from
reading each other's leftovers.

- `NodeQuery` (`tests/headless/node_query.gd`) — read-only tree queries for
  menu/UI tests: `first_of_type`/`all_of_type` (by class name),
  `button_with_text`, and `all_label_text`.

### No pixel-diff visual regression

The old golden pixel-diff test (`tests/visual/`, `tests/golden/`) was removed: a
full frame capture only works windowed (headless uses a dummy renderer that
can't read back pixels) and was chronically flaky and slow to regenerate.
`test_render_smoke.gd` covers the meaningful half — rendering setup integrity —
without pixels.

## Goldens — `goldens/`, outside GUT

Goldens are byte-for-byte change detectors for the Rust migration (`goldens/README.md` lists each file and the
command that checks it). They pin every tuned value, so they live outside `tests/headless/`, which forbids that.

- **Only `./bless.sh <car-step|events|scene-counts|menus|touch>` writes them.** Bless only for an intended
  behaviour change, never to make a Rust port pass. The commit that changes `goldens/` carries a `Bless:` line
  saying what changed and why; in Phases 1–3 an intended Godot change re-blesses in that one commit.
- **CI** (`.github/workflows/test.yml`): the `goldens` job reruns each mode with `--check` and uploads the logs
  (with the first differing line) as the `golden-diffs` artifact on failure; a golden not yet blessed is skipped
  with a notice. The `bless-guard` job fails any commit in the PR or push range that touches `goldens/` without a
  `Bless:` line.
- **Bless on CI's Linux image**, since floating point may differ elsewhere: run the Tests workflow by hand
  (Actions tab, `bless` = one golden or `all`). It skips the checks, writes the goldens and uploads them as the
  `goldens` artifact; review them, then commit them with a `Bless:` line.

## Neutral format check — `tools/neutral_check.sh`

Phase 2 parity, outside GUT. Godot exports the neutral files (`neutral_export.tscn`: `--bake`, `--assets`,
`--geometry`) and writes `build/neutral/godot.manifest`; `cargo test -p assets` and the `asset_check` binary
read them back into `rust.manifest`; the two must be equal line for line (the script prints the first 20
differing lines). It is local only now (the `neutral` and `game` parity CI jobs were removed); it needs no `xvfb`, exports its own `.bake.bin` from the fetched
`.bake.res` until one is published (`tools/publish_bake.sh`), and once published also `cmp`s the published bake
against the fresh export. On failure it uploads the manifests; it always uploads `Cargo.lock` as an artifact
(until it's committed). It also runs on pushes to `main` touching `crates/**` or the neutral export files.

## A test that parses but errors at runtime

The lesson worth keeping: **a test file that fails to PARSE is caught by the runner; one
that parses and errors at runtime is not** — it just fails, and a suite nobody has run in
full since a large deletion will be hiding several. Sweep with
`godot --headless --check-only --script <file>` for the first class, and an actual run for
the second.

## Commands

```bash
./run_tests.sh                       # full headless suite (with class-cache warmup)
./run_tests.sh --fast engine         # only files matching "engine" (quick iteration)
./run_tests.sh --fast menu_flow rally_flag   # multiple names -> one selection pass each
./run_tests.sh --fast "menu_flow rally_flag" # same, as one whitespace-separated string
firebase emulators:exec --only auth,firestore "./run_tests.sh --emulator"   # tests/emulator/ (needs firebase-tools + Java 21)
```

A `--fast` name that matches no test file fails the run rather than passing with nothing run.

Every run, `--fast` included, starts with `tools/compile_check.tscn`, the same check that gates a release in CI. It loads every script and scene, including `tools/` scripts that no test touches.

### Analysis scripts (not tests)

Some questions are measurements, not assertions — "how steep is the ground the car actually drives
on?" has no pass/fail, and a test that pinned a number would just be a tunable in disguise. Those
live in `tools/` and run standalone (`$GODOT --headless --path . -s tools/<script>.gd`).

Two traps worth knowing before writing another one:

- **`_initialize`, never `_init`.** `-s` compiles the script before the SceneTree exists, so the
  autoloads (`Config`, `PerfLog`, …) that `scripts/*.gd` reference at class scope are missing and
  the compile fails. Await a frame in `_initialize`, and `load()` the classes you need rather than
  naming their types — naming such a class at class scope drags the same problem back in.
- **Always `quit()`.** A SceneTree that finishes its work and does not quit idles forever, and the
  run has to be killed by hand. Put the `quit()` outside the body that can fail.

Performance benchmarking is **separate** from the test suite — it's an on-demand
investigation tool, not a pass/fail gate. See `run_level_replay.sh` /
`benchmark/level_replay.gd` (documented in [benchmark.md](benchmark.md)).

### Known engine flake: audio-thread SIGSEGV on teardown

The full headless suite intermittently crashes with **signal 11 (SIGSEGV)** —
backtrace `AudioStreamPlaybackResampled::mix` → `AudioServer::_mix_step` →
`AudioDriverDummy::thread_func`, error "The caller thread can't call
`propagate_notification()` … Use `call_deferred()`". It's a **Godot engine race**
between the dummy audio driver's mix thread and scene teardown while a
sample-based (resampled) `AudioStreamPlayer` is still playing — **not our code**:
it reproduces on clean `main` at ~1-in-3 full runs (measured 3/8), the same rate
as with local changes, and never in a single-file `--fast` run (audio state only
accumulates across the whole suite). There are **zero assertion failures** when
it hits.

`run_tests.sh` (`run_pass`) **auto-retries this specific case**: a crash exits by
*signal* and prints "Program crashed with signal", whereas a genuine test failure
exits cleanly through GUT (status 1) and a timeout is 124/137 — none of those are
retried, so the retry can never mask a real failure. Budget is
`TEST_CRASH_RETRIES` (default 2; a crash that persists past it still fails the
run). If you see a `retrying (n/2)` warning, that's this flake being absorbed.

## Invariant: never `play()` audio headless

**Any node that calls `play()` on an `AudioStreamPlayer` / `-2D` / `-3D` MUST first
guard on `Platform.is_headless()` and skip playback entirely.** This is a project-wide
rule, not a quirk of one file.

Why: Godot's headless `AudioDriverDummy` still runs a background mix thread. A
*playing* playback object (notably `AudioStreamGeneratorPlayback` and
`AudioStreamPlaybackPolyphonic`, both `AudioStreamPlaybackResampled`) is freed
underneath that thread at engine teardown (`-gexit`) — a use-after-free that SIGSEGVs
in `AudioStreamPlaybackResampled::mix`. It is **intermittent** (historically ~1 in 3
full runs before the existing guards landed), so the cost lands on whoever runs the
suite next, not on the author. A *stopped* player is never mixed, so simply not
calling `play()` is the whole fix; the bus graph and `AudioServer` calls are safe.

The shape to copy — build the stream, then return before `play()`:

```gdscript
if Platform.is_headless():
    return
play()
_playback = get_stream_playback() as AudioStreamGeneratorPlayback  # play() FIRST
```

Leaving the playback reference `null` makes every downstream path no-op through the
`if _playback == null: return` guard it already has, so the logic still runs and only
the mixing is skipped. Shipping builds are never headless.

Live examples: `scripts/audio.gd` (`_ready`), `scripts/engine_audio.gd` (`_ready`),
`scripts/music_director.gd` (`_ready`). For sound effects you should not be writing
this at all — call `Audio.play_beep(...)` and inherit the guard (`features/sfx.md`).

## Trap: assert on what the feature reported, not on the whole inventory

**Assert on what the feature itself reported** (e.g. a grant result saying what it granted)
rather than on a derived count — an inventory total, say — that any other grant path could
also move. It keeps the test pointed at the code under test instead of at the sum of
everything that ran.

## Trap: async work that outlives the node that started it

Async work that polls the callables it was handed *across its own `await` boundaries* (the
old track generator, since deleted, was the case that bit) — if their owner is freed while it
is still in flight, it calls a lambda whose owner is half-destroyed. The consequences are nastier than a
failed assertion — the corrupted return value aborts the **whole run** with no `Totals`
block, and since GUT's exit status is still 0 the run masquerades as a fast pass
(`run_tests.sh` only catches it via `TEST_ERROR_PATTERN`). It is timing-dependent, so it
reads as random CI death.

**A test that kicks off async work must settle or cancel that work before its nodes are
freed** — awaiting "a frame or two" is not the same as awaiting completion. A
dangling-callable guard inside the generator cannot save you: a lambda whose captured owner
has been freed reports `is_valid() == false`, indistinguishable from an unset `Callable()`.

## Rules of thumb (from CLAUDE.md)

- Add/update tests in the **same** piece of work as the feature change.
- If a previously-green test fails, suspect the **new code**, not the test.
  Only change a test if the user explicitly asked for the asserted behavior to
  change — never weaken thresholds/assertions to go green.

## One run at a time (`run_tests.sh`)

The runner takes an exclusive `flock` on `.godot/run_tests.lock` (via `perl`, since macOS ships no
`flock` command). A second invocation exits **3** with `error: another test run is already in
progress (pid N)`. It's a kernel lock, not a flag file, so it can't go stale: the OS releases it
when the script and every Godot child holding the inherited fd have exited — including on `kill -9`
or a crash. A wedged orphan Godot therefore keeps the lock until it's killed, which is correct (it's
still eating the CPU). The file's contents are just the holder's PID, for the message.

## Runner timeouts (`run_tests.sh`)

Two independent caps, both of which exist because a wedged headless Godot otherwise sits there for
tens of minutes eating CPU and looking like a hung agent:

| Env | Default | What it caps |
|-----|---------|--------------|
| `TEST_TIMEOUT` | 1800 s | wall clock for the whole run |
| `TEST_STALL` | 120 s | **per test**: no test output for this long = something is stuck |
| `WARMUP_TIMEOUT` | 300 s | the `--import` class-cache warmup |

**`TEST_STALL` is the useful one.** GUT streams a line per test as it starts, so a healthy run never
goes quiet for long; if the captured output stops growing, a test is wedged (an infinite layout/resize
loop, an await that never resolves). When it fires it **names the last test seen**, which is the thing
you actually want and which neither a wall-clock cap nor GUT itself will tell you:

```
error: no test output for 15s — a test is STUCK. Killing the run.
error: last test seen: test_this_one_hangs_on_purpose
```

Raise it (`TEST_STALL=300 ./run_tests.sh`) for a legitimately slow test rather than removing it.

**Note the wall-clock cap needs a `timeout` binary — and stock macOS has none.** It used to warn and
then run *uncapped*, which is exactly how the long hangs happened. There is now a pure-bash
`builtin_timeout` fallback, so the cap applies everywhere.

**One subtlety if you touch `run_pass`:** the Godot run must stay in the FOREGROUND so
`PIPESTATUS[0]` is its exit status. Backgrounding the pipeline and `wait`-ing returns *tee's* status
(always 0), which would report a failing run as passing.

## Script warnings fail whichever test loads the script first

The runner launches Godot with `-d`, and GUT records engine warnings as test errors. A GDScript
warning (a shadowed name, an unused parameter, a redundant `await`, a narrowing conversion…) in a
game script therefore fails **whichever test happens to compile that script first** — often an
unrelated one, and only in some run orders (a `--fast` selection, say), so a full run can be green
while a targeted run fails. `tools/warning_check.tscn` lists them all up front:

    godot --headless -d --path . res://tools/warning_check.tscn [-- --all]

It exits non-zero on any warning in `scripts/` (the `-d` flag matters: without it the compiler
raises none). Warnings in test and tool files don't fail tests; `--all` lists those too. Keep
`scripts/` at zero.
