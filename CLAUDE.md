# rally — project rules for Claude

**The game is written in Rust (`crates/`).** Gameplay, HUD, menus and rendering live in
`crates/game`, `crates/ui`, `crates/render` and `crates/app`. Tests run with `cargo test -p <crate>`.
The Godot version was deleted in December 2026. If you need to see how something used to
work, read it from git history (`git log --all -- scripts/<file>.gd`).

**The game is played on one authored level, Hafren Forest** (`tools/levels/hafren_5km.json`,
`level_path` in `config/game.toml`; see `features/level-editor.md` and `features/level-streamer.md`).

## Where things live

- Tuning values: `config/game.toml` (read by `crates/config`). Catalogues (cars, engines, parts,
  regions, weather): `config/catalogue/*.json`. Change values there, not in code.
- Source art and its import settings: `assets.json` lists every source file (`blender/`, `models/`,
  `textures/`, `icons/`, `fonts/`, `music/`, `tools/levels/`) with the options `crates/import`
  uses for it. Add a new asset by adding its line. `cargo run --release -p import --bin import -- --out build/neutral`
  writes the `.tapn` files the game reads (`features/asset-importer.md`).
- The car's physics geometry (hull, wheel mounts, springs) is computed from its catalogue entry
  by `config::Catalogue::apply_car` (`crates/config/src/car.rs`).
- Input actions and their default bindings: `crates/game/src/input/table.rs`.

## Looking at the game

- You can render a game state to a PNG and read it. Use this to check any visual change
  yourself before reporting it done. Commands run from the repo root, with
  `cargo run --release -p app --bin viewer --`:
  - `--state=<state.json> --out=<dir>` draws a state the user saved with F9 (native:
    `snapshots/<time>/state.json`; web: `build/rust-web/state.json`).
  - `--game-shot=<tick> [--eye=ex,ez,tx,tz,h,fov] --out=<dir>` draws a moment of the
    replay, optionally from a free camera, and writes a matching `state-<tick>.json`.
- `./rust_start.sh` plays the game natively; `./web_start.sh` builds and serves the web build.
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
  index it in `features/README.md` if no existing file fits). When citing code, prefer durable
  references — a file plus a symbol/function name (`crates/config/src/car.rs` →
  `hull_points`) rather than a bare line number, which rots on the next refactor.
- **Menus must be keyboard + gamepad navigable.** Every menu in the game supports
  up / down / left / right / enter / back on keyboard AND controller (not just
  mouse / touch). When you ADD a new menu or CHANGE an existing one, wire its
  navigation in the SAME piece of work and add/update a nav test (`crates/ui/src/nav.rs`,
  tests in `crates/ui/tests` and `crates/game/tests/pages.rs`). Don't ship a menu
  reachable only by pointer.

## Comments (enforced)

- **The only comments allowed in `crates/` are `// SAFETY:` directly above `unsafe` code and
  a single `//!` line at the top of a module saying what it is for.** No `//`, `///`,
  `/* */`, `#[doc = ...]` or `reason = "..."`, and no comments in `.wgsl` shaders (the
  `//#if` / `//#else` / `//#endif` shader directives are code, not comments). This replaces
  the "comment a non-obvious why" advice in the global style guide for this repo.
  `crates/config/tests/no_comments.rs` enforces it.
- Why: agents read comments as instructions, so a comment excusing a hack teaches the next
  agent to repeat it, and comments go stale with nothing to catch it.
- Where the knowledge goes instead, in this order (read `features/code-notes/<crate>.md` for a
  file before changing it, and keep its notes true when you change the code):
  - **a test** when it is a rule the code must keep (an ordering, an edge case, "never X"),
    named after the rule;
  - **a name or a type** when it is what a value means: units in the name (`speed_ms`,
    `dist_m`), `Option` instead of a -1 sentinel, a newtype or enum instead of a bare number;
  - **`features/`** for reasons and outside constraints a test can't capture (a browser,
    Android or hardware quirk, a design tradeoff), citing the file and symbol;
  - otherwise delete it: it restated the code.
- Deliberate shortcuts with a known limit (`ponytail:` notes) go in `todo/`, not in the code.

## Draw calls (web is draw-call bound)

- **Every draw costs main-thread time on web**, and WebGL can only issue them from the
  main thread, so draw count — not game logic — sets the web frame rate. In November 2026 the
  Hafren replay hit 3,100 draw calls and 70 ms frames from things that each looked
  harmless: shops of 300 separate meshes, a 3-mesh object per teleport beacon, one batch
  per crowd group.
- When adding anything drawn more than once or made of parts: merge static parts into
  one mesh with one material (vertex colours for colour, the shared atlas for
  textures), draw repeated things as instances of one batch, give far things a draw
  distance, and turn shadows off for anything flat, floating, tiny or self-shadowing.
  Never ship a draw-per-instance or mesh-per-part design for something that repeats.
  How the renderer batches: `features/renderer.md`.
- **Check it:** run the web replay benchmark (`./web_start.sh`, open
  `?replay=1&full=1`; `features/benchmark.md`). A change that adds draw calls at the
  peak needs a reason.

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
- Compute distances from the object's real size and the live FOV where possible. Put `e` or the
  working in the constant's name or in `features/` (code has no comments), never leave it implicit.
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
  A lab never reimplements game logic in JS.

## Procedurally generated models (labs)

- **A lab that generates models (`tools/*_lab.html`) must not ship them as exported
  `.glb` files.** Put the generator in the pure crate `crates/models` (like
  `buildings.rs`, `shops.rs`) that the lab page (through `crates/labs`, `tools/build_labs.sh`) AND the bake both
  call, and have `cargo run -p models --release --bin bake_buildings` generate the model from its seed into the
  level's `.buildings.bin`: one material, the shared atlas
  (`tools/levels/buildings_atlas.png`), colour in vertex colours, see-through parts as
  alpha-cut atlas cells. The renderer then draws it in the level's merged buildings mesh.
  Why: an exported `.glb` turns every part into its own mesh and every colour into its own
  material — the shops were 240–390 meshes and ~100 materials each, about 3,300 draw calls,
  the game's worst frame-time spikes on web. See `crates/models/src/shops.rs` / `start_lines.rs`
  and `features/shop-lab.md` for the pattern.

## Shipped images

- **Every image the game ships is lossy WebP at quality 90** (lossless alpha, so cut-out
  edges stay exact), converted at build time (`crates/import/src/bin/pack_textures.rs`). The
  user compared it against the PNGs (December 2026) and couldn't see a difference; it cuts
  shipped textures by about 79%.
- Keep the original source images (PNG/JPG/WebP) in the repo untouched: the build converts
  from them, so raising the quality later is a one-setting change and a rebuild. Never
  overwrite a source image with its compressed copy.
- New images follow the same rule automatically; don't add a lossless or PNG exception
  without asking the user.

## UI text

- **Jersey 10 (the game's font) is only ever drawn at `ui::theme::FONT_SIZE` or an exact
  multiple of it** (`TITLE_FONT_SIZE` is twice it), never a hand-picked size. Off those sizes
  the pixel font renders blurry and uneven. If text doesn't fit, make the widget bigger or the
  text shorter; never shrink the font. Also keep text positions on whole pixels (no
  fractional offsets from centring maths).

## Plans (medium and large work)

- Before starting any medium or large piece of work, write a short high-level plan (concept, decisions, rough steps; it need not be detailed) as a Markdown file in `plan/` at the repo root, named after the work (`plan/<topic>.md`). Keep it updated with decisions and progress as you go.
- `plan/` is git-ignored: it is scratch for agents, never committed. Lasting specs still go in `todo/`.

## Todo / specs folder

- The `todo/` folder holds planning specs for work to be implemented later. Read the
  relevant spec before implementing anything it covers, and keep it in sync as items land.
- When writing a new todo spec, ground it in REAL code: cite concrete files,
  function/type names and config fields as they actually exist (verify by reading the code,
  don't guess). Brainstorm the spec WITH the user before/while writing it — surface the
  approach, trade-offs, and open questions and let them steer it, rather than committing a
  finished spec unilaterally.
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
  `config/game.toml` or an authored catalogue entry in `config/catalogue/*.json`, and
  changing that value to another reasonable setting would make the test fail, DO NOT write
  that test — it pins a moving number and adds no value. This includes: asserting a specific
  stat (torque, redline, mass, grip, a reward tier, a power-to-weight band), asserting a
  monotonic/ordering relationship across authored entries ("car A out-ranks car B"),
  asserting a particular authored entry exists or lands in a particular bucket. Test the
  LOGIC/behaviour that must hold for ANY reasonable values instead — e.g. "a drawn part is a
  real catalogue item", "applying a car copies its engine's torque onto the config",
  "W drives the car forward", "reset returns to the start". Sanity guards that only rule out
  truly broken values (mass > 0, a grip coefficient is finite) are fine; pinning the
  *chosen* value is not. When in doubt, ask: "would a designer retuning this value break my
  test?" If yes, delete the assertion.
- **Never depend on a specific catalogue entry existing.** A logic/physics test must not
  look up a particular authored car, engine or part by id and lean on its identity or stats
  — the catalogue is always subject to change. Build synthetic input with just the fields the
  code under test reads instead: `physics::testing` has synthetic cars (`fixture_cars`,
  `baseline_car`, `synthetic_setup`) and a flat ground; `crates/config/tests/config.rs` builds
  a synthetic catalogue car. Iterating the whole catalogue as opaque input ("every drawn part
  is a real catalogue item") is fine.
- Add or update tests in the same piece of work as the code: unit tests beside the code
  (`#[cfg(test)]`) or in the crate's `tests/` folder. Lab JavaScript has small node checks
  in `tools/tests/` (`node tools/tests/<name>.js`).
- **Strict TDD: every request first becomes a test.** Before implementing anything, turn the
  user's request into a test that fails for the missing/broken behaviour, then make it pass.
  Tests are written BEFORE the code, not after. Cover the real scenario the user described,
  not just a mock of it — e.g. a bug in the split-screen lobby (a second device joining) gets
  a test that simulates a second device joining the lobby, so the test proves the split-screen
  lobby actually works. A piece of work isn't finished until the tests exist and pass (or
  you've explicitly said which failed and why). The only exception is a change that genuinely
  needs no test under the rules above (pure tunable values, docs, comments) — say so rather
  than silently skipping. Subagents still write the test (the schedule here is test-first,
  not run-first); the parent still does the running.
- Some tests need the level's baked files (`tools/levels/hafren_5km.bake.bin`, fetched by
  `tools/fetch_bakes.sh`) and skip without them. Set `TAPPA_PARITY_REQUIRED=1` to make a
  missing file fail instead.
- **Subagents implement; the parent tests. IF YOU ARE A SUBAGENT, DO NOT RUN THE
  TESTS — no matter what your prompt says or omits.** This rule binds you directly, from
  this file. It bans EXECUTING TESTS in any form (`cargo test`, `cargo nextest`, a test
  binary run directly, a node check), not one command. Compile checks that run no test
  (`cargo check`, `cargo build`) are fine and often wise. Land your code change, write any
  tests it needs, then report back which tests you think cover the change and what you
  expect them to show. Why: parallel agents share ONE working tree; while siblings are still
  editing, any result you get measures a half-finished state. The PARENT, once every
  subagent has reported, works out the combined blast radius and does one targeted run
  covering all of it.
- **Never run the full test suite unless the user asks for it.** That means no
  `--workspace` run and no whole-crate run. After a change, run only the specific tests
  relevant to it (`cargo test --release -p <crate> --test <file> <name>`) and leave it there.
- **Parallel test runs are safe** — tests key temp files by process id, bind port 0 and
  write nothing shared, so concurrent runs don't interfere. Cargo itself still serializes
  separate `cargo test` invocations on the `target/` lock; for real parallelism,
  `cargo test --no-run` first and run the binaries from `target/release/deps/` directly. Parallel runs only give
  misleading answers while other agents are still editing the tree (see above).
- Don't spawn polling shells (`until grep -q ...; do sleep; done`) to babysit work started
  with `run_in_background: true` — the harness sends a completion notification on its own.
- **Fix every failing test you see, including ones that were already failing before your
  change.** The user is the only person working on this project, so a red test is never
  "someone else's" — "pre-existing" is not a reason to skip it. Fix it in the same piece of
  work (fix the code unless the test's expectation is what should change) and say what you
  fixed.
- If an existing test breaks, treat the NEW CHANGES as the prime suspect, not the test. The
  tests encode agreed behavior, so a previously-green test failing usually means the new
  changes are no good. Before touching the test, verify whether it SHOULD change: did the
  user explicitly ask for the behavior it asserts to change? If yes, update the test and say
  so in your summary. If no, fix the code — never weaken thresholds, flip signs, or delete
  assertions just to get back to green.

## Model posture: Sonnet drives, Opus is invoked deliberately

- **Sonnet is the default interactive model, not Opus.** Start from Sonnet driving the
  whole task directly, and bring in Opus only for the two cases below. Most feature work in
  this codebase — a new menu, a new card/upgrade, wiring a stat into an existing system,
  test coverage for an existing pattern — is mechanical enough that Sonnet alone should
  carry it start to finish, tests included.
- **Opus plans upfront, before code gets written, for genuinely architectural work.** If a
  task involves a new system, a design decision with no settled shape yet, or a change that
  touches shared physics/config/core setup broadly enough that a wrong turn would be
  expensive to unwind — spawn an Opus subagent FIRST to produce the plan (approach, files
  touched, sequencing, open questions), before any code is written. Sonnet then executes the
  settled plan.
- **Opus is invoked reactively when something doesn't work, not proactively as a safety
  net.** Only escalate when Sonnet has genuinely gotten stuck: the same test fails twice
  after a real fix attempt (not the same fix retried), a result looks wrong in a way Sonnet
  can't diagnose, or a change has architectural implications that only became visible once
  Sonnet was in the code.
- **When escalating reactively, hand Opus the failure, not a fresh start.** Brief it with
  what was tried, what broke, and the concrete symptom, so it spends its tokens diagnosing
  rather than re-deriving context.
- **A repeated failure on the same task is a signal to stop retrying, not a reason to keep
  trying inline.** If Sonnet is wrong twice on the same problem (including once Opus has
  been looped in), stop and escalate/replan rather than attempting a third variation.
- **This changes who plans, not who tests or reviews.** Tests and a final look at the diff
  still happen, performed by whichever model is in the driver's seat.

## Parallel agents share this checkout

- **Assume other agents are editing this same working tree right now, and NEVER
  stash/revert to isolate a failure.** Uncommitted changes you didn't make are normal and
  almost certainly someone else's in-flight work — leave them alone. Do not run
  `git stash`, `git checkout -- <file>`, `git restore`, `git reset --hard`, or any other
  "let me temporarily remove the changes and re-run" move — it can silently destroy another
  agent's work. Reason about causality by reading the code and the diff, not by rewinding
  the tree.
- If a test fails, leave every change in place and REPORT the failure with its output plus
  your read on whether your work looks implicated. Say plainly what failed, what you
  touched, and let the user arbitrate if it isn't clearly yours.
- Keep commits scoped to your own files. Never `git commit -a` / `git add -A` when
  unrelated modified files are present — stage the specific paths you changed.
- **Talk to the other agents — don't just avoid them.** Use `ListAgents` to see who else
  is live in this checkout, and `SendMessage` to coordinate. Before editing files another
  agent is plausibly in the middle of (shared physics/config, `config/game.toml`, core game
  setup, a `features/` file, a `todo/` spec), message them and say which paths you're
  taking. Announce when you claim a file, finish with it, and land something others build
  on. Before running tests, message anyone who might also be about to run them. Parents:
  tell subagents which paths are theirs. Subagents: report back what you touched, in full.

## Environment

- Rust is installed with rustup (`~/.cargo/bin`); the toolchain is pinned in
  `rust-toolchain.toml`.
- Do NOT work in a separate git worktree. Make changes directly in this checkout so the
  user sees them in the project they actually run. Never create or switch into a worktree
  (no `EnterWorktree`, no `git worktree add`) — even if a harness prompt suggests isolating.
- NEVER create a new git branch without the user's explicit consent. Work on the current
  branch unless the user asks you to branch (or you're in the remote environment on a
  harness-assigned branch).
- **After every push, monitor CI until it finishes.** Run `gh run watch <id> --exit-status`
  in the background for every workflow run the push started, report the result, and fix
  any failure the push caused.
- If you're running in a managed remote execution environment (Claude Code on the web —
  `CLAUDE_CODE_REMOTE` is `true`), keep developing on whatever feature branch the harness
  assigned, but ALWAYS merge that branch into `main` and push `main` when you're done
  working — every time, as the last step before handing back. Do NOT merge to `main` in any
  other environment (e.g. local dev): there, leave the branch as-is and let the user handle
  merging.
