# rally — project rules for Claude

**The Rust version (`crates/`) is the game.** Make every gameplay, HUD, menu and
rendering change there (`crates/game`, `crates/app`, `crates/render`, …). The Godot
project (`scripts/`, `scenes/`, `project.godot`, `tests/headless/`) is kept only as a
read-only reference while porting and will be deleted soon: read it to see how
something used to work, but never edit it or run its tests unless the user explicitly
asks for the Godot version. `features/rust-game.md` maps each Godot file to its Rust
counterpart. Where the rules below name Godot files or `./run_tests.sh`, they apply
only when the user has asked for Godot work; for Rust, test with `cargo test -p <crate>`.

**The game is driven on one authored level, Hafren Forest** — `Scenes.WORLD`
(`level_view.tscn`, `LevelView`, `LevelStreamer`, `GameConfig.level_path`; see
`features/level-editor.md` and `features/level-streamer.md`). Every "enter the world" goes
to `Scenes.WORLD`. Earlier versions (a rally career, a run-based roguelike, a procedural
free-roam island with a generated-stage harness) are deleted; read them from git history
(`git log --all -- <path>`) if you need the background.

## Looking at the game

- You can render a game state to a PNG and read it. Use this to check any visual change
  yourself before reporting it done. Commands run from the repo root, with
  `cargo run --release -p app --bin viewer --`:
  - `--state=<state.json> --out=<dir>` draws a state the user saved with F9 (native:
    `snapshots/<time>/state.json`; web: `build/rust-web/state.json`).
  - `--game-shot=<tick> [--eye=ex,ez,tx,tz,h,fov] --out=<dir>` draws a moment of the
    replay, optionally from a free camera, and writes a matching `state-<tick>.json`.
- The native render doesn't prove the web build works: browsers reject some shaders that
  native accepts (e.g. `textureSample` inside a per-pixel branch). See
  `features/debug-tools.md` for what a saved state holds.

## Feature documentation

- The `features/` folder is the agent-oriented overview of how this project
  works — one file per feature area (car physics, drivetrain, engine, terrain,
  rendering, testing, etc.), indexed in `features/README.md`. Read it first to
  get oriented.
- Every time a feature is added or modified, update the relevant `features/`
  file(s) in the SAME piece of work — keep the docs in sync with the code, the
  same way tests are kept in sync.
- **`features/` is a self-correcting index — grow it and fix it as you use it.**
  Treat it as your first stop for "where does X live". If you go looking for how
  something works and `features/` doesn't cover it — or points you somewhere
  stale/wrong — then, in the SAME piece of work, add the missing entry or correct
  the wrong one after you've found the real answer (add a new `features/*.md` and
  index it in `features/README.md` if no existing file fits). The point is an
  ever-growing map that gets more accurate every time it's used, so don't just
  silently work around a gap — close it. When citing code, prefer durable
  references — a file plus a symbol/function name (`repair_reveal.gd` →
  `worth_showing`) rather than a bare line number, which rots on the next refactor.
- **Menus must be keyboard + gamepad navigable.** Every menu in the game supports
  up / down / left / right / enter / back on keyboard AND controller (not just
  mouse / touch). When you ADD a new menu or CHANGE an existing one, wire its
  navigation in the SAME piece of work and add/update a nav test — see
  `features/menu-navigation.md` for the how (the `MenuNav.attach`
  framework for flat widget lists). The diegetic 3D HQ and its
  `hq.gd._unhandled_input` spatial pattern are DELETED — every menu is a flat
  page now. Don't ship a menu reachable only by pointer.

## Draw calls (web is draw-call bound)

- **Every visible MeshInstance3D / MultiMeshInstance3D costs a draw call per surface,
  and another per surface if it casts a shadow.** WebGL can only issue them from the
  main thread, so they — not scripts — set the web frame rate. In November 2026 the
  Hafren replay hit 3,100 draw calls and 70 ms frames from things that each looked
  harmless: shops of 300 separate meshes, a 3-mesh node per teleport beacon, a
  MultiMesh per crowd group.
- When adding anything drawn more than once or made of parts: merge static parts into
  one mesh with one material (vertex colours for colour, the shared atlas for
  textures), draw repeated things from one MultiMesh shared across every copy, give
  far things a `visibility_range_end`, and turn shadows off for anything flat,
  floating, tiny or self-shadowing (`cast_shadow = SHADOW_CASTING_SETTING_OFF`).
  Never ship a node-per-instance or mesh-per-part design for something that repeats.
- **Check it:** run the web replay benchmark (`./start_web.sh`, open
  `?replay=1&full=1`; `features/benchmark.md`). Its report's `draw_breakdown` lists
  the on-screen meshes per node at the draw-call peak, and `frames[*].scripts_ms`
  attributes each slow frame. A change that adds draw calls at the peak needs a reason.

## Level of detail (mandatory)

**Everything that exists in the world has lower-detail versions (LODs), and rendering uses
them.** A new world object isn't finished without them; changing an object that lacks them
means adding them in the same piece of work. **Cars are the exception: they need no LODs**
(the player's car and the for-sale cars on shop yards alike).

- **Generated by code → the same generator emits the LODs.** It takes a detail level and
  returns a few low versions (drop small parts, fewer sides and segments, flat colour for
  geometric detail), from the same seed so silhouette and colours match. Hand-authored or
  scanned models get simplified meshes made at import or build time.
- **Switch distances come from maths, not taste.** At vertical FOV `f`, a 720 px tall frame
  and distance `d`, something `s` metres big covers `s × 360 / (d × tan(f/2))` pixels. At 65°
  that is `565 × s / d`.
  - Mesh LOD: let `e` be the largest error against full detail in metres (the biggest part
    dropped or surface moved). It may be used once `e` is under 1 px: `d ≥ 565 × e`
    (`e` = 5 cm → 28 m, 25 cm → 141 m, 1 m → 565 m).
  - Image LOD (the trees): each level halves the texture height, and `tree.wgsl` takes
    `level = round(log2(512 / pixels))`, where `pixels` is the object's on-screen height.
    A 22 m spruce swaps near 34, 69, 138, 276 and 550 m (`features/trees.md`, "Sheet
    swapping by distance").
- Compute distances from the object's real size and the live FOV where possible. State `e`
  or the working next to any fixed distance.
- **LODs must not add draw calls** (see above): one draw switches which triangles it covers.
  How each object does it: `features/renderer.md`, "Level of detail".

## Per-object stats in the P overlay (mandatory)

**Everything drawn on screen has a stats entry in the P key menu, in a list down the right
screen edge.** Each entry shows total count, count per LOD level (if it has LODs), tris and
draw calls. A new drawn object isn't finished without its entry; changing one that lacks it
means adding it in the same piece of work. This covers world objects, cars, effects, sky and
HUD alike. The overlay is `Perf` in `crates/app/src/shell.rs`, fed by
`crates/render/src/stats.rs` (see the P overlay entry in `features/rust-game.md`).

## Labs are written in Rust

- **As a rule of thumb every lab (`tools/*_lab.html`) is written in Rust.** Generation, game
  data and rules live in Rust crates, shared with the game, and reach the page through
  `crates/labs` (WASM, `tools/build_labs.sh`). The page's JavaScript is only UI and display.
  A lab never reimplements game logic in JS or reads the Godot project's files.

## Procedurally generated models (labs)

- **A lab that generates models (`tools/*_lab.html`) must not ship them as exported
  `.glb` files.** Put the generator in the pure crate `crates/models` (like
  `buildings.rs`, `shops.rs`) that the lab page (through `crates/labs`, `tools/build_labs.sh`) AND the bake both
  call, and have `cargo run -p models --release --bin bake_buildings` generate the model from its seed into the
  level's `.buildings.bin`: one material, the shared atlas
  (`tools/levels/buildings_atlas.png`), colour in vertex colours, see-through parts as
  alpha-cut atlas cells. `LevelBuildings` then draws it in the merged mesh (or, if it
  must show and hide at runtime, as its own single-surface mesh with the same
  material). Why: a `GLTFExporter` export turns every part into its own mesh and every
  colour into its own material — the shops were 240–390 meshes and ~100 materials
  each, about 3,300 draw calls, the game's worst frame-time spikes on web. See
  `crates/models/src/shops.rs` / `start_lines.rs` and `features/shop-lab.md` for the pattern.

## Shipped images

- **Every image the game ships is lossy WebP at quality 90** (lossless alpha, so cut-out
  edges stay exact), converted at import/build time. The user compared it against the PNGs
  (December 2026) and couldn't see a difference; it cuts shipped textures by about 79%.
- Keep the original source images (PNG/JPG/WebP) in the repo untouched: the build converts
  from them, so raising the quality later is a one-setting change and a rebuild. Never
  overwrite a source image with its compressed copy.
- New images follow the same rule automatically; don't add a lossless or PNG exception
  without asking the user.

## UI text

- **Jersey 10 (the game's font) is only ever drawn at 18 px or an exact multiple
  of it (36, 54, …)** — use `UITheme.FONT_SIZE` / `UITheme.TITLE_FONT_SIZE` or a
  multiple of `UITheme.FONT_SIZE`, never a hand-picked size like 11 or 14. Off
  those sizes the pixel font renders blurry and uneven. If text doesn't fit, make
  the widget bigger or the text shorter; never shrink the font. Also keep text
  positions on whole pixels (no fractional offsets from centring maths).

## Todo / specs folder

- The `todo/` folder holds planning specs for work to be implemented later
  (e.g. `todo/2026-11-27-rust-native-migration.md`). Read the relevant spec before
  implementing anything it covers, and keep it in sync as items land.
- When writing a new todo spec, ground it in REAL code: cite concrete files,
  line numbers, function/variable names, and config fields as they actually
  exist (verify by reading the code, don't guess). Brainstorm the spec WITH the
  user before/while writing it — surface the approach, trade-offs, and open
  questions and let them steer it, rather than committing a finished spec
  unilaterally.
- If a todo depends on other work (another spec, or a prerequisite feature),
  note that dependency explicitly in the spec file. Before implementing a todo
  that has dependencies, make sure the dependency is done first — implement it
  (or confirm it's already in place) before starting the dependent work.
- When you finish implementing items from a todo spec, ask the user whether
  to remove the completed points from the spec — and if EVERY item in a spec
  is done, ask whether to delete the whole `.md` file. Do not remove items or
  delete the file without checking first.

## Testing (mandatory)

- **Never test tunable/balance VALUES.** If a value is a tuning default in
  `GameConfig` (`scripts/game_config.gd`) or an authored data table ( the authored `CARS` / `ENGINES` / `REGIONS` /
  `CONDITIONS` / `CATALOGUE` / `KITS` tables in `CarLibrary` / `EngineLibrary` /
  `RegionLibrary` / `WeatherLibrary` / `BoostLibrary` / `LootRules`), and changing that value to another reasonable setting would
  make the test fail, DO NOT write that test — it pins a moving number and adds
  no value. This includes: asserting a specific stat (torque, redline, mass,
  grip, straightness, a reward tier, a power-to-weight band), asserting a
  monotonic/ordering relationship across authored entries ("tier 3 is twistier
  than tier 2", "car A out-ranks car B"), asserting a particular authored entry
  exists or lands in a particular bucket ("a tier-2 part exists", "rally X is in
  the car's band"), and asserting an exported enum's exact hint string. Test the
  LOGIC/behaviour that must hold for ANY reasonable values instead — e.g. "a
  drawn part is a real catalogue item", "the eligibility query excludes locked
  rallies", "applying a car copies its engine's torque onto the config",
  "W drives the car forward", "reset returns to the start". Sanity guards that
  only rule out truly broken values (mass > 0, a grip coefficient is finite) are
  fine; pinning the *chosen* value is not. When in doubt, ask: "would a designer
  retuning this value break my test?" If yes, delete the assertion.
- **Never depend on a specific catalogue entry existing.** A logic/physics test
  must not reach into `CarLibrary` / `EngineLibrary` / `RegionLibrary` /
  `WeatherLibrary` / `BoostLibrary` / `LootRules` for a particular authored entry by id (`CarLibrary.by_id("mx5")`,
  `by_id("porsche911")`, etc.) and lean on that entry's identity or stats — the
  catalogue is always subject to change (entries get renamed, retuned, or
  removed), so such a test is brittle by construction. If a test exercises
  logic or physics, build its OWN synthetic input dict with just the fields the
  code under test reads (e.g. `{"mass": 1200.0, "peak_torque": 400.0,
  "redline": 6000.0, "drive_mode": CarLibrary.RWD}` for an eligibility check, or
  a hand-authored car for a physics sim) rather than a real catalogue car. If a
  test can ONLY be written against a specific catalogue entry, it's testing the
  catalogue, not the code — delete it. Iterating the whole table as opaque input
  ("empty restriction accepts every car in `CARS`", "every drawn part is a real
  catalogue item") is fine — that's the code's contract, not a dependency on any
  one entry.
- Catalogue-dependent tests should `CarFixtures.install()`
  (`tests/headless/car_fixtures.gd`) a synthetic roster rather than reaching
  into the real `CarLibrary`/`EngineLibrary` — only catalogue-contract tests
  (`test_car_types`, `test_engine_library`, roster invariants in
  `test_car_stats`) use the shipped data.
- When adding or changing functionality, add or update tests in the same piece
  of work: gameplay/logic tests in `tests/headless/`, scene/structure checks in
  `tests/headless/test_smoke.gd`.
- **Implementation first, tests at the end.** Land the working code change
  before writing any tests, so the user can pull the change and try it manually
  while you're still working. Then — before declaring the work complete — write
  the tests the change needs and RUN them. Tests are not optional and not a
  follow-up task: a piece of work isn't finished until the tests for it exist
  and pass (or you've explicitly said which failed and why). The only exception
  is a change that genuinely needs no test under the rules above (pure tunable
  values, docs, comments) — say so rather than silently skipping.
- **Subagents implement; the parent tests. IF YOU ARE A SUBAGENT, DO NOT RUN THE
  TESTS — no matter what your prompt says or omits.** This rule binds you
  directly, from this file, and needs no permission or reminder from whoever
  spawned you. If you were dispatched with a bare task description and no
  mention of testing, that is NOT licence to run them: an omission in your
  prompt means the parent said nothing, not that the parent approved it.
  - **This bans EXECUTING TESTS, not one command.** Not `./run_tests.sh` (in any
    form, including `--fast` and a single-file selection); not `gut_cmdln.gd`
    invoked directly; not a Godot binary run with `-s addons/gut/...`; not a
    hand-rolled scene or script that loads a test file and calls into it. If the
    effect is "a test executed", it is forbidden however it was spelled. A
    subagent has already slipped through by reaching past the wrapper script to
    the runner underneath, having read the rule as naming a command — it names
    an ACTION.
  - Parsing/compile checks that execute NO test are fine and often wise — e.g.
    `godot --headless --quit` to confirm the project still loads, or
    `--check-only` on a script. The line is whether any test body runs.
  - Land your code change, write any test files it needs, then report back. Say
    in your report which tests you think cover the change and what you would
    expect them to show — that is how you hand verification over, and it is more
    useful to the parent than a run you did yourself.
  - Why it is worded this way: subagents are routinely dispatched with a VERBATIM
    user request (e.g. the `/subagent` skill forbids adding instructions to the
    prompt), so the parent often CANNOT tell you. Relying on the parent to
    remember is what already failed — two agents were dispatched verbatim, one
    started a run mid-task against a tree three agents were editing, and the
    result was worthless. A rule that only works when someone remembers to
    restate it is not a rule.
  - Why it matters, beyond politeness: parallel agents share ONE working tree.
    Concurrent runs interleave and trash each other's output, multiply the
    runtime, and violate the "never run concurrent test runs" rule below. Worse,
    while sibling agents are still editing, ANY result you get is measuring a
    half-finished state — so a green run is not evidence and a red one is not
    your bug. There is no version of this that is useful to you.
  - The PARENT's side: once every subagent has reported, work out the combined
    blast radius across all of them and do a single targeted run covering all of
    it before declaring the work complete. Restating the rule in the subagent's
    prompt is still good practice when you control the prompt — it is just no
    longer what the rule depends on.
- After any change, run the tests that are relevant to the work before
  declaring it complete — you do NOT need to run the entire suite after every
  prompt. Decide which tests cover what you touched and run just those (e.g.
  `./run_tests.sh --fast <name>` for the specific file(s)/script(s) affected).
  **This bullet is for the top-level agent only. If you are a subagent it does
  not apply to you — see the subagent rule above, which the `--fast` example
  here does not override.**
- When choosing which tests to run, be GENEROUS about the blast radius: think
  about everything the change could plausibly affect — direct callers, shared
  config/resources, physics or scene setup that depends on what you touched —
  and include those tests too, not just the one file you edited. When in doubt,
  pull a test in rather than leaving it out.
- **Targeted runs only mid-task; the full suite runs once, at the very end.**
  Never kick off a full `./run_tests.sh` mid-task — not after a
  wide-blast-radius change, not as a checkpoint between stages of a multi-stage
  piece of work. The full run takes ~8 minutes and stalls visible progress to
  re-verify things targeted runs already covered. On a long task it runs once,
  after the last stage, as the final pre-handoff check. If something seems to
  need whole-suite verification sooner, say so and let the user decide rather
  than starting one.
- The Godot project lives at the repository root — `project.godot`, `run_tests.sh`,
  `build_web.sh`, etc. are all directly in the repo root, so there's no subdirectory
  to `cd` into. Invoke the runners by path (`./run_tests.sh`) from the root.
- **Test runtime budget (~5 minutes).** The full suite should stay under about 5
  minutes; if a full run takes longer than that — or a run ever takes noticeably
  longer than expected — investigate and bring it back down before declaring the
  work complete, rather than shrugging it off or accepting the regression. The
  cost is CPU-bound (the runner uses `--fixed-fps 60`, so awaited frames are
  cheap); the usual culprits are loading the full Hafren level and a `before_each`
  re-instantiating a world per test where a shared `before_all` would do. Reach for
  the cheap patterns first: `SceneTestHelpers.add_level_world()` (`level_view.tscn`
  on a tiny flat synthetic level, well under a second), `sim_test.gd`'s cached
  settle/warm-restore for physics tests, and bare-logic tests (no scene) where
  possible. Reserve the real level for the few files that genuinely assert on it. See
  `features/testing.md` for the full cost model and the available levers.
  **When a full run does come in over ~5 minutes, invoke the
  `/optimise-test-suite` skill** (`.claude/skills/optimise-test-suite/`) rather
  than eyeballing it — it measures per-test cost from the JUnit timings, then cuts
  the runtime two ways: rewriting/combining the expensive tests, and deleting
  tests that add little or no robustness value. It acts on its own findings
  without asking, so it's the one-step answer to "the suite got slow".
- Don't start a test run while another `./run_tests.sh` is already in
  progress — wait for it to finish and use its result. Concurrent runs waste
  resources and produce confusing, interleaved output. Before launching any
  run (especially a backgrounded one), check with
  `pgrep -f run_tests.sh || pgrep -f gut_cmdln`. If a run seems hung (minutes
  past its usual time — the audio-mixer SIGSEGV flake can wedge a Godot
  process without exiting), `ps -eo pid,etime,command | grep run_tests` and
  kill the stale process and its Godot child rather than launching another
  alongside it. If concurrent runs did happen, treat the verification state
  as UNKNOWN and re-run cleanly — never report interleaved results as green.
- Don't spawn polling shells (`until grep -q ...; do sleep; done`) to babysit
  work started with `run_in_background: true` — the harness sends a completion
  notification on its own; watcher shells leak, match mid-stream output early,
  and turn partial output into false results. Launch the background command
  and simply move on until the notification arrives. If a genuine wait is
  unavoidable (external state the harness can't track), use ONE loop whose
  condition matches only a true terminal marker (`TESTS PASSED|TESTS FAILED`),
  and never a second watcher for the same task.
- **Fix every failing test you see, including ones that were already failing
  before your change.** The user is the only person working on this project, so a
  red test is never "someone else's" to leave alone — "pre-existing" is not a reason
  to skip it. Fix it in the same piece of work (by the rules below: fix the code
  unless the test's expectation is what should change) and say what you fixed.
- If an existing test breaks, treat the NEW CHANGES as the prime suspect, not
  the test. The tests encode agreed behavior (e.g. W drives the car forward,
  reset returns to start), so a previously-green test failing usually means
  the new changes are no good. Before touching the test, verify whether it
  SHOULD change: did the user explicitly ask for the behavior it asserts to
  change? If yes, update the test and say so in your summary. If no, fix the
  code — never weaken thresholds, flip signs, or delete assertions just to
  get back to green.

## Model posture: Sonnet drives, Opus is invoked deliberately

- **Sonnet is the default interactive model, not Opus.** Don't start from
  "Opus does everything and delegates the mechanical parts down" — that
  still bills Opus for planning, briefing, reading every report, and final
  review on every task, which adds up even when delegation itself is done
  well. Start from Sonnet driving the whole task directly, and bring in
  Opus only for the two cases below. Most feature work in this codebase —
  a new menu, a new card/upgrade, wiring a stat into an existing system,
  test coverage for an existing pattern — is mechanical enough that Sonnet
  alone should carry it start to finish, tests included.
- **Opus plans upfront, before code gets written, for genuinely
  architectural work.** If a task involves a new system, a design decision
  with no settled shape yet, or a change that touches shared
  physics/config/core scene setup broadly enough that a wrong turn would be
  expensive to unwind — spawn an Opus subagent FIRST to produce the plan
  (approach, files touched, sequencing, open questions), before any code is
  written. Planning upfront is cheap; discovering three files in that a
  Sonnet-authored approach doesn't work is not. Sonnet then executes the
  settled plan. This mirrors the old "brainstorm specs with the user"
  role — Opus still owns deciding the approach, just as a one-shot
  consult rather than as the thing driving every turn.
- **Opus is invoked reactively when something doesn't work, not
  proactively as a safety net.** For everything else, let Sonnet run the
  task, including its own testing and iteration. Only escalate to an Opus
  subagent when Sonnet has genuinely gotten stuck: the same test fails
  twice after a real fix attempt (not the same fix retried), a result
  looks wrong in a way Sonnet can't diagnose, or a change has architectural
  implications that only became visible once Sonnet was in the code (at
  that point treat it as the upfront-planning case, done retroactively).
  A confusing error message or an unfamiliar corner of the codebase is not
  by itself a reason to escalate — that's what Sonnet re-reading the
  relevant `features/*.md` file and retrying once is for.
- **When escalating reactively, hand Opus the failure, not a fresh start.**
  Brief the Opus subagent with what was tried, what broke, and the
  concrete symptom — not just the original task description — so it
  spends its tokens diagnosing rather than re-deriving context Sonnet
  already has. Once Opus proposes the fix, either have it apply the fix
  directly if it's small, or hand the fix back to Sonnet to implement and
  test if there's more mechanical work attached to it.
- **A repeated failure on the same task is a signal to stop retrying, not
  a reason to keep trying inline.** If Sonnet is wrong twice on the same
  problem (including once you've already looped in Opus reactively), stop
  and escalate/replan rather than attempting a third variation — the
  pattern from the old rules still holds: a bad attempt counts toward the
  threshold, a fixed/sharper brief on retry doesn't reset it for free.
- The testing rules still bind regardless of which model is driving: run
  the tests relevant to the change before declaring it complete.
- **This changes who plans, not who tests or reviews.** Sonnet driving the
  task doesn't mean skipping tests or a final look at the diff — those
  still happen, just performed by whichever model is currently in the
  driver's seat (Sonnet, unless Opus was invoked). The point of this
  section is to stop paying for an expensive model's involvement on tasks
  that don't need architectural judgment, not to relax the testing or
  review bar.

## Parallel agents share this checkout

- **Assume other agents are editing this same working tree right now, and NEVER
  stash/revert to isolate a failure.** Uncommitted changes you didn't make are
  normal and almost certainly someone else's in-flight work — leave them alone
  (don't revert, clean, or "tidy up" files outside the scope of your own task).
  Do not run `git stash`, `git checkout -- <file>`, `git restore`,
  `git reset --hard`, or any other "let me temporarily remove the changes and
  re-run to see if it was me" move — it can silently destroy another agent's
  work, and stash/restore races are not recoverable. Reason about causality by
  reading the code and the diff, not by rewinding the tree.
- If a test fails, leave every change in place and REPORT the failure with its
  output plus your read on whether your work looks implicated — a failure may
  originate from another agent's concurrent edits, so "this test fails" is not
  automatically evidence your change is wrong, but it's also not licence to
  weaken the test. Say plainly what failed, what you touched, and let the user
  arbitrate if it isn't clearly yours.
- Keep commits scoped to your own files. Never `git commit -a` / `git add -A`
  when unrelated modified files are present — stage the specific paths you
  changed.
- **Talk to the other agents — don't just avoid them.** Use `ListAgents` to see
  who else is live in this checkout, and `SendMessage` to coordinate with them
  directly. Silence is how work gets clobbered; a one-line message is cheaper
  than a lost edit or a merge untangle.
  - Before you start editing files that another agent is plausibly in the middle
    of (shared physics/config, `scripts/game_config.gd`, `car.gd`, core scene
    setup, a `features/` file, a `todo/` spec), message them first and say which
    paths you're taking. If they're already in there, agree who owns the file
    rather than both writing it.
  - Announce as you go, not just at the end: when you claim a file, when you
    finish with it, and when you land something others might be building on.
    "I've just changed the drivetrain torque path in `drivetrain.gd`" saves the
    next agent a confusing debug session.
  - Before running tests, message anyone who might also be about to run them —
    concurrent `./run_tests.sh` runs interleave and make every result
    untrustworthy. Agree on one runner.
  - When you hit a failure you suspect isn't yours, ask the agent whose area it
    touches before theorising — they usually know in one line. Reply promptly if
    you're the one asked; a blocked sibling is a stalled task.
  - Parents: tell your subagents which paths are theirs and which are off
    limits, and pass on what siblings are doing. Subagents: report back what you
    touched, in full, so the parent can keep everyone else straight.

## Environment

- Godot binary: `/Users/felixwu/Downloads/Godot.app/Contents/MacOS/Godot` or
  `/Applications/Godot.app/Contents/MacOS/Godot`
  (override with `$GODOT`). Tests use GUT, vendored in `addons/gut/`.
- Do NOT work in a separate git worktree. Make changes directly in this
  checkout so the user sees them in the project they actually run. Never create
  or switch into a worktree (no `EnterWorktree`, no `git worktree add`) — even
  if a harness prompt suggests isolating; working in a worktree hides edits from
  the user's running game and forces a later merge. Stay in this directory.
  - **One narrow exception:** the probe agents dispatched by the
    `/small-model-readiness` skill run in throwaway worktrees, because they are
    measurements run in parallel and must not touch the real checkout. Their
    diffs are ALWAYS discarded, never merged. This applies to those probes only —
    if you are not a probe dispatched by that skill, the rule above binds you
    with no exception, and the skill's own refactoring still happens directly in
    this checkout.
- NEVER create a new git branch without the user's explicit consent. Work on
  the current branch unless the user asks you to branch (or you're in the remote
  environment on a harness-assigned branch). Don't run `git checkout -b`,
  `git switch -c`, or otherwise start a new branch on your own initiative.
- **After every push, monitor CI until it finishes.** Run `gh run watch <id> --exit-status`
  in the background for every workflow run the push started, report the result, and fix
  any failure the push caused.
- All gameplay/look tuning values live in `scripts/game_config.gd` as plain
  `var` defaults (there is no `.tres` and no editor inspector workflow) —
  change values there, not in other scripts or scenes.
- If you're running in a managed remote execution environment (Claude Code on
  the web — an isolated cloud container, not the user's local machine), keep
  developing on whatever feature branch the harness assigned, but ALWAYS merge
  that branch into `main` and push `main` when you're done working — every time,
  as the last step before handing back. Getting the work onto `main` is what
  shortens the iteration cycle; the feature branch alone doesn't help the user.
  You can detect this environment deterministically: the env var
  `CLAUDE_CODE_REMOTE` is `true` (the same signal
  `.claude/hooks/session-start.sh` keys off). When in doubt, check it rather
  than guessing.
  - Do NOT merge to `main` if you're in ANY other environment (e.g. local dev,
    where `CLAUDE_CODE_REMOTE` is not `true`). There, leave the branch as-is and
    let the user handle merging — only the remote environment auto-merges.
